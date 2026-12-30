//! A signed stdio session can request a one-use byte transfer. Only the
//! caller opens its input. The helper takes stdin, never a path or a chat.
//! Receiving bytes alone cannot send anything: the original session must
//! repeat send_media, which rechecks all grants and the request ID.
use super::*;
use anyhow::ensure;
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{fs::PermissionsExt, net::UnixStream},
    },
    path::{Path, PathBuf},
};
use tokio::sync::SemaphorePermit;

const TTL: Duration = Duration::from_secs(300);
const FAILED: &str = "Upload failed or expired. Nothing sent.";
type Ready = (crate::outgoing::Attachment, SemaphorePermit<'static>);
struct SocketPath(PathBuf);
impl Drop for SocketPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn path(dir: &Path, token: &str) -> PathBuf {
    dir.join(format!("u{}", &token[..8]))
}

pub fn supply(dir: &Path, token: &str) -> anyhow::Result<()> {
    ensure!(
        token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid transfer"
    );
    // SAFETY: dup gives us a new owned descriptor or returns an error.
    let fd = unsafe { libc::dup(io::stdin().as_raw_fd()) };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: fd is a newly duplicated descriptor, now owned solely by input.
    let input = unsafe { File::from_raw_fd(fd) };
    supply_file(dir, token, input)
}

fn supply_file(dir: &Path, token: &str, mut input: File) -> anyhow::Result<()> {
    let meta = input.metadata()?;
    ensure!(
        meta.is_file(),
        "Redirect a readable file to standard input with <"
    );
    ensure!(
        (1..=media::DOCUMENT_MAX).contains(&meta.len()),
        "Use a nonempty file up to 2 GB"
    );
    let mut socket = UnixStream::connect(path(dir, token))?;
    ensure!(
        stdio::same_build(socket.as_raw_fd()),
        "Different FS Whats build"
    );
    socket.set_read_timeout(Some(TTL))?;
    socket.set_write_timeout(Some(TTL))?;
    socket.write_all(token.as_bytes())?;
    socket.write_all(&meta.len().to_be_bytes())?;
    let mut ack = [0];
    socket.read_exact(&mut ack)?;
    ensure!(
        ack == [1],
        "Upload refused. Check file size and permission or retry when the current upload finishes."
    );
    let copied = io::copy(&mut (&mut input).take(meta.len()), &mut socket)?;
    let end = input.metadata()?;
    ensure!(
        copied == meta.len() && meta.len() == end.len() && meta.modified()? == end.modified()?,
        "File changed while reading"
    );
    socket.write_all(&[1])?;
    socket.read_exact(&mut ack)?;
    ensure!(ack == [1], "File not accepted. Nothing sent.");
    println!("Upload ready. Repeat the original send_media call with the same request_id.");
    Ok(())
}

pub(super) struct Transfer {
    pub client: String,
    session: u64,
    key: String,
    token: String,
    deadline: Instant,
    task: tokio::task::JoinHandle<()>,
    rx: mpsc::Receiver<Result<Ready, String>>,
    stop: Arc<AtomicBool>,
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.task.abort();
    }
}
impl Transfer {
    pub fn live(&self, push: &push::Push) -> bool {
        Instant::now() < self.deadline && push.live(&self.client, self.session)
    }
    pub fn prompt(&self) -> Value {
        json!({"status":"upload_required","upload_id":self.token,"expires_in_seconds":self.deadline.saturating_duration_since(Instant::now()).as_secs()})
    }
}

pub(super) enum Step {
    Waiting(Value),
    Ready(Box<crate::outgoing::Attachment>, SemaphorePermit<'static>),
}

pub(super) fn step(
    transfers: &mut HashMap<u64, Transfer>,
    server: &server::Server,
    app: &App,
    call: &Call,
    client: &Client,
    images_only: bool,
) -> Result<Step, &'static str> {
    let session = call.session.ok_or(DENIED)?;
    if !server.push.live(&client.id, session) {
        return Err(DENIED);
    }
    let key = client.handle(&["attachment", &call.args.to_string()]);
    if let Some(existing) = transfers.get(&session)
        && existing.key == key
        && existing.live(&server.push)
    {
        match existing.rx.try_recv() {
            Ok(Ok((file, slot))) => {
                transfers.remove(&session);
                return Ok(Step::Ready(Box::new(file), slot));
            }
            Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                transfers.remove(&session);
                return Err(FAILED);
            }
            Err(mpsc::TryRecvError::Empty) => return Ok(Step::Waiting(existing.prompt())),
        }
    }
    let token = random();
    let socket = path(&app.dirs.runtime, &token);
    let _enter = server.runtime.enter();
    let listener = tokio::net::UnixListener::bind(&socket).map_err(|_| FAILED)?;
    let cleanup = SocketPath(socket);
    std::fs::set_permissions(&cleanup.0, std::fs::Permissions::from_mode(0o600))
        .map_err(|_| FAILED)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let proof = token.clone();
    let name = field(&call.args, "file")
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let gif = call.args["gif"] == true;
    let stop = Arc::<AtomicBool>::default();
    let cancelled = stop.clone();
    let task = server.runtime.spawn(async move {
        let _cleanup = cleanup;
        let Ok(Ok((stream, _))) = tokio::time::timeout(TTL, listener.accept()).await else {
            return;
        };
        let Ok(stream) = stream.into_std() else {
            return;
        };
        let _ = tokio::task::spawn_blocking(move || {
            if !stdio::same_build(stream.as_raw_fd()) || stream.set_nonblocking(false).is_err() {
                return;
            }
            let mut stream = stream;
            let result = receive(&mut stream, &proof, &name, gif, images_only, &cancelled);
            let ok = result.is_ok();
            if tx.send(result).is_ok() {
                let _ = stream.write_all(&[u8::from(ok)]);
            }
        })
        .await;
    });
    let transfer = Transfer {
        client: client.id.clone(),
        session,
        key,
        token,
        deadline: Instant::now() + TTL,
        rx,
        task,
        stop,
    };
    let prompt = transfer.prompt();
    transfers.insert(session, transfer);
    app.process_waker().wake_after(TTL);
    Ok(Step::Waiting(prompt))
}

fn receive(
    stream: &mut UnixStream,
    token: &str,
    name: &str,
    gif: bool,
    images_only: bool,
    cancel: &AtomicBool,
) -> Result<Ready, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|_| FAILED)?;
    let mut proof = [0; 64];
    stream.read_exact(&mut proof).map_err(|_| FAILED)?;
    if proof != token.as_bytes() || cancel.load(Ordering::Acquire) {
        return Err(FAILED.into());
    }
    let mut len = [0; 8];
    stream.read_exact(&mut len).map_err(|_| FAILED)?;
    let len = u64::from_be_bytes(len);
    let max = if images_only {
        tools::IMAGE_LIMIT as u64
    } else {
        media::DOCUMENT_MAX
    };
    if !(1..=max).contains(&len) {
        return Err(FAILED.into());
    }
    let slot = media::LOCAL_UPLOAD
        .try_acquire()
        .map_err(|_| media::BUSY_NOW)?;
    stream.write_all(&[1]).map_err(|_| FAILED)?;
    struct Input<'a> {
        socket: &'a mut UnixStream,
        cancel: &'a AtomicBool,
    }
    impl Read for Input<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.cancel.load(Ordering::Acquire) {
                return Err(io::Error::other("Cancelled"));
            }
            self.socket.read(buf)
        }
    }
    let mut source = Input {
        socket: stream,
        cancel,
    }
    .take(len);
    let result = if len > crate::outgoing::LIMIT as u64 {
        crate::outgoing::stream_document(&mut source, name).map_err(str::to_owned)?
    } else {
        let mut bytes = vec![0; len as usize];
        source.read_exact(&mut bytes).map_err(|_| FAILED)?;
        if images_only {
            media::image_bytes(bytes)?
        } else {
            crate::outgoing::prepare(bytes, name, "", gif).map_err(str::to_owned)?
        }
    };
    let mut end = [0];
    if source.limit() != 0
        || cancel.load(Ordering::Acquire)
        || stream.read_exact(&mut end).is_err()
        || end != [1]
    {
        return Err(FAILED.into());
    }
    Ok((result, slot))
}
