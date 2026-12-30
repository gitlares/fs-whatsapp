//! A stdio subprocess only moves bytes. The running app owns authentication,
//! grants, subscriptions and the shared JSON-RPC dispatcher.
use super::{Value, json, random, server::Endpoint};
use anyhow::{Context, ensure};
use std::{
    io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileTypeExt, PermissionsExt},
            net::UnixStream as Socket,
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::oneshot,
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const SOCKET: &str = "mcp.sock";
const LIMIT: u64 = 32768;
pub(super) const APPROVAL_SECONDS: u64 = 300;

pub(super) struct Prompt {
    pub id: String,
    pub name: String,
    pub launcher: String,
    pub approval: oneshot::Sender<Result<Value, &'static str>>,
}
pub(super) enum Event {
    /// Asks whether this launcher already has a grant.
    Known(String, oneshot::Sender<Option<String>>),
    Request(Prompt),
    /// Files the approved grant for the launcher and answers with its client id.
    Register(Value, oneshot::Sender<String>, String),
}
unsafe extern "C" {
    fn fs_mcp_peer(fd: i32, out: *mut std::ffi::c_char, capacity: usize) -> bool;
}

pub(super) fn same_build(fd: i32) -> bool {
    // SAFETY: the caller owns a live socket and requests verification only.
    unsafe { fs_mcp_peer(fd, std::ptr::null_mut(), 0) }
}

pub fn run(runtime: &Path) -> anyhow::Result<()> {
    let mut stream = Socket::connect(runtime.join(SOCKET))
        .context("Open and unlock FS Whats and enable Agents and MCP")?;
    ensure!(same_build(stream.as_raw_fd()), "Different FS Whats build");
    let mut input = stream.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut input);
        let _ = input.shutdown(std::net::Shutdown::Write);
    });
    let bytes = io::copy(&mut stream, &mut io::stdout().lock())?;
    ensure!(
        bytes > 0,
        "MCP disconnected before initialization. Check that FS Whats is unlocked, the launcher is signed, and the connection was approved."
    );
    Ok(())
}

pub(super) struct Listener {
    task: JoinHandle<()>,
    path: PathBuf,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.path);
    }
}
impl Listener {
    pub fn alive(&self) -> bool {
        !self.task.is_finished()
    }
    pub fn start(dir: &Path, endpoint: Arc<Endpoint>) -> io::Result<Self> {
        let path = dir.join(SOCKET);
        // Only the instance holding the application lock starts this listener.
        if let Ok(meta) = path.symlink_metadata() {
            if !meta.file_type().is_socket() || Socket::connect(&path).is_ok() {
                return Err(io::ErrorKind::AddrInUse.into());
            }
            std::fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        if let Err(err) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
            let _ = std::fs::remove_file(&path);
            return Err(err);
        }
        let task = tokio::spawn(async move {
            let mut sessions = JoinSet::new();
            loop {
                tokio::select! {
                    Some(_)=sessions.join_next(),if !sessions.is_empty()=>{},
                    accepted=listener.accept(),if sessions.len()<super::push::MAX_SESSIONS=>{
                        let Ok((stream,_))=accepted else{break};
                        let endpoint=endpoint.clone();
                        sessions.spawn(async move{
                            let Ok((stream,Some(launcher)))=tokio::task::spawn_blocking(move||{
                                let launcher = verified_launcher(&stream);
                                (stream,launcher)
                            }).await else{return};
                            let _=session(stream,endpoint.clone(),launcher).await;
                            // Release any pending upload even if the window is idle.
                            endpoint.wake.wake();
                        });
                    }
                }
            }
        });
        Ok(Self { task, path })
    }
}

fn verified_launcher(stream: &UnixStream) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the socket and entire output buffer live through the call.
    let valid = unsafe { fs_mcp_peer(stream.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
    let name = std::ffi::CStr::from_bytes_until_nul(&buf)
        .ok()?
        .to_str()
        .ok()?;
    (valid
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)))
    .then(|| name.to_owned())
}

async fn read_frame(
    reader: &mut (impl AsyncBufReadExt + Unpin),
    line: &mut Vec<u8>,
    images: bool,
    slot: &mut Option<tokio::sync::SemaphorePermit<'static>>,
) -> anyhow::Result<bool> {
    // read_until keeps partial data when a notification wins the select.
    static LARGE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    loop {
        let max = if slot.is_some() {
            LIMIT + super::tools::ENCODED_LIMIT as u64
        } else {
            LIMIT
        };
        let left = max + 1 - line.len() as u64;
        if reader.take(left).read_until(10, line).await? == 0 {
            return Ok(false);
        }
        if line.last() == Some(&10) {
            return Ok(true);
        }
        ensure!(
            images && slot.is_none() && line.len() as u64 > LIMIT,
            "Invalid frame"
        );
        // At most one large frame across all local clients, including pending calls.
        *slot = Some(LARGE.try_acquire()?);
    }
}

async fn known(ep: &Endpoint, launcher: &str) -> anyhow::Result<Option<String>> {
    let (tx, rx) = oneshot::channel();
    ep.events
        .try_send(Event::Known(launcher.to_owned(), tx))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
    ep.wake.wake();
    Ok(rx.await?)
}

async fn pair(ep: &Endpoint, launcher: String) -> anyhow::Result<String> {
    if let Some(id) = known(ep, &launcher).await? {
        return Ok(id);
    }
    // Clients often start multiple sessions at once. Once the first has
    // paired, a second socket for the same verified launcher reuses its grant.
    let _pairing = ep.pairing.lock().await;
    if let Some(id) = known(ep, &launcher).await? {
        return Ok(id);
    }
    let name = format!(
        "stdio · {}",
        launcher
            .split_once("/")
            .map_or("", |(_, id)| id)
            .chars()
            .take(52)
            .collect::<String>()
    );
    let (approval, rx) = oneshot::channel();
    ep.events
        .try_send(Event::Request(Prompt {
            id: random(),
            name: name.clone(),
            launcher: launcher.clone(),
            approval,
        }))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
    ep.wake.wake();
    let mut grants = rx.await?.map_err(anyhow::Error::msg)?;
    grants["name"] = Value::String(name);
    let (tx, rx) = oneshot::channel();
    ep.events
        .try_send(Event::Register(grants, tx, launcher))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
    ep.wake.wake();
    Ok(rx.await?)
}

pub(super) async fn session(
    stream: UnixStream,
    ep: Arc<Endpoint>,
    launcher: String,
) -> anyhow::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut line = Vec::new();
    let mut calls = JoinSet::new();
    let mut slot = None;
    let mut link: Option<(String, super::push::Events)> = None;
    loop {
        tokio::select! {
            result=read_frame(&mut read,&mut line,link.as_ref().is_some_and(|(id,_)|ep.accepts_images(id)),&mut slot),if calls.len()<8=>{
                if !result? {return Ok(())}
                let parsed=serde_json::from_slice::<Value>(&line);
                let large=slot.take();
                if large.is_some(){line=Vec::new()}else{line.clear()}
                let Ok(req)=parsed else{
                    write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32700,\"message\":\"Invalid JSON\"}}\n").await?;
                    continue;
                };
                if large.is_some(){
                    let data=&req["params"]["arguments"]["image_base64"];
                    ensure!(req["method"]=="tools/call" && req["params"]["name"]=="send_media" && data.is_string(),"Invalid large frame");
                }
                if link.is_none(){
                    // Newer clients probe with other methods first. They learn nothing
                    // here, and only initialize asks the owner.
                    if req["method"].is_string() && req["method"]!="initialize"{
                        if !req["id"].is_null(){
                            let reply=json!({"jsonrpc":"2.0","id":req["id"],"error":{"code":-32601,"message":"Initialize first"}});
                            write.write_all(format!("{reply}\n").as_bytes()).await?;
                        }
                        continue;
                    }
                    ensure!(req["method"]=="initialize" && req["jsonrpc"]=="2.0" && (req["id"].is_string()||req["id"].is_i64()),"Expected initialize");
                    // A client may time out before the owner responds. Drop the approval
                    // on EOF instead of keeping a stale request open for five minutes.
                    let approval=timeout(Duration::from_secs(APPROVAL_SECONDS),pair(&ep,launcher.clone()));
                    tokio::pin!(approval);
                    let id=tokio::select!{
                        result=&mut approval=>result??,
                        incoming=read.fill_buf()=>{
                            if incoming?.is_empty(){return Ok(())}
                            approval.await??
                        }
                    };
                    ensure!(ep.active(&id),"Revoked");
                    let events=ep.push.open(id.clone()).context("Too many open sessions")?;
                    link=Some((id,events));
                }
                let client=link.as_ref().unwrap().0.clone();
                let session=link.as_ref().unwrap().1.id;
                ensure!(ep.active(&client),"Revoked");
                let ep=ep.clone();
                calls.spawn(async move{let _guard=large;ep.dispatch(client,req,false,Some(session)).await});
            }
            Some(reply)=calls.join_next(),if !calls.is_empty()=>{
                ensure!(ep.active(&link.as_ref().unwrap().0),"Revoked");
                if let Some(reply)=reply?{
                    write.write_all(format!("{reply}\n").as_bytes()).await?;
                }
            }
            message=async{link.as_mut().unwrap().1.next_notification().await},if link.is_some()=>{
                let Some(message)=message else{return Ok(())};
                write.write_all(message.as_bytes()).await?;
                write.write_all(b"\n").await?;
            }
        }
    }
}

#[test]
fn same_build_is_verified_on_both_ends_of_a_private_socket() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("s");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let client = Socket::connect(&path).unwrap();
    let (server, _) = listener.accept().unwrap();
    for (side, socket) in [("server", &server), ("client", &client)] {
        // SAFETY: live socket; verification only, no output buffer.
        assert!(
            unsafe { fs_mcp_peer(socket.as_raw_fd(), std::ptr::null_mut(), 0) },
            "{side}"
        );
    }
}
