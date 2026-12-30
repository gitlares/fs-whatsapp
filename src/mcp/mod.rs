//! Local, optional MCP endpoint. Only the main thread resolves grants and
//! account identity. Network tasks never receive a WhatsApp backend handle.
mod access;
mod events;
#[cfg(test)]
mod events_tests;
mod native;
mod push;
mod server;
pub(crate) mod stdio;
#[cfg(test)]
mod tests;
mod tools;
mod tunnel;
mod webhook;
pub(crate) use native::open;
mod media;
pub mod upload;

use crate::{
    account::Account,
    app::App,
    backend::Command,
    model::{Chat, ChatKind, Message},
};
use access::{Client, Settings, describe, mask, random};
use fs_whats_core::agent::{Job, Output, Query};
use serde_json::{Value, json};
use server::Call;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const DENIED: &str = "Unavailable or not authorized";
type ResultValue = Result<Value, &'static str>;

#[derive(Default)]
pub(crate) struct State {
    settings: Settings,
    loaded: bool,
    server: Option<server::Server>,
    connection: Option<stdio::Prompt>,
    pending: Vec<Pending>,
    transfers: HashMap<u64, upload::Transfer>,
    streams: HashMap<(String, String), Stream>,
    handles: VecDeque<(String, String)>,
    proposals: VecDeque<Proposal>,
    groups: u64,
    events: events::Events,
    tunnel: Option<tunnel::Tunnel>,
    /// Kept from the owner's tunnel approval so that it stays open.
    tunnel_request: Option<tokio::sync::oneshot::Receiver<Result<Value, &'static str>>>,
    tunnel_failed: bool,
    /// The demo has no Keychain. Its key is typed for one run.
    demo_key: Option<String>,
    #[cfg(feature = "demo")]
    demo_pings: Arc<std::sync::atomic::AtomicU32>,

    failed: bool,
    save_failed: Arc<AtomicBool>,
    panel: bool,
    /// The owner asked for the panel, so it comes to the front.
    front: bool,
    editing: Option<String>,
    ui_key: String,
    #[cfg(any(test, feature = "demo"))]
    demo_runtime: Option<tokio::runtime::Runtime>,
    #[cfg(any(test, feature = "demo"))]
    demo_db: HashMap<String, crate::archive::Archive>,
}
#[derive(Default)]
struct Stream {
    last_poll: Option<Instant>,
    revision: u64,
    events: VecDeque<(String, String)>,
}
struct Proposal {
    id: String,
    client: String,
    account: String,
    chat: String,
    tool: String,
    request: String,
    status: &'static str,
    deadline: Instant,
}
struct Pending {
    call: Call,
    deadline: Instant,
    waiting_on: Option<u64>,
    current: Option<(String, mpsc::Receiver<Option<Output>>)>,
    file: Option<mpsc::Receiver<ResultValue>>,
    /// Held until the worker finishes uploading, including time in the queue.
    slot: Option<tokio::sync::SemaphorePermit<'static>>,
    /// A remote file or local attachment being prepared for sending.
    upload: Option<mpsc::Receiver<Result<crate::outgoing::Attachment, String>>>,
    task: Option<tokio::task::AbortHandle>,
    /// Whether WhatsApp was asked for a picture.
    asked: bool,
    checked: Vec<String>,
    /// A group WhatsApp is creating, by its request number.
    group: Option<u64>,
    /// The challenge sent to a callback before a subscription starts.
    verify: Option<mpsc::Receiver<Result<(), webhook::Failure>>>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}
impl Pending {
    fn new(call: Call) -> Self {
        Self {
            call,
            deadline: Instant::now() + Duration::from_secs(25),
            waiting_on: None,
            current: None,
            slot: None,
            upload: None,
            task: None,
            asked: false,
            file: None,
            checked: vec![],
            group: None,
            verify: None,
            cancelled: Arc::default(),
        }
    }
    fn finish(&mut self, result: ResultValue) {
        let tx = std::mem::replace(&mut self.call.answer, tokio::sync::oneshot::channel().0);
        let _ = tx.send(result);
    }
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn client<'a>(settings: &'a Settings, id: &str) -> Option<&'a Client> {
    settings
        .clients
        .iter()
        .find(|c| c.id == id && !c.secret.is_empty())
}
fn account<'a>(app: &'a App, cl: &Client, id: &str) -> Option<&'a Account> {
    app.accounts
        .iter()
        .find(|a| cl.account(a).as_deref() == Some(id))
}
fn target<'a>(
    a: &'a Account,
    cl: &Client,
    acct: &str,
    handle: &str,
    cap: &str,
) -> Option<&'a Chat> {
    if !cl.allows(acct, handle, cap) {
        return None;
    }
    a.chats
        .iter()
        .find(|c| !c.locked && cl.chat(acct, c) == handle)
}
fn group_error(failure: crate::new_group::CreateFailure) -> &'static str {
    use crate::new_group::CreateFailure::*;
    match failure {
        Timeout => {
            "WhatsApp did not answer in time and may still create it. Check list_chats before trying again."
        }
        RateLimited => {
            "Too many groups were created recently. Try again later. Nothing was created."
        }
        Refused => {
            "WhatsApp does not allow this account to create groups now. Nothing was created."
        }
        Offline => "FS Whats is not connected to WhatsApp. Nothing was created.",
        _ => "WhatsApp did not create the group. Check the name and the members.",
    }
}
fn count(v: &Value) -> usize {
    v["limit"].as_u64().unwrap_or(20) as usize
}
fn offset(v: &Value) -> usize {
    v["offset"].as_u64().unwrap_or_default() as usize
}
impl State {
    fn remember(
        settings: &mut Settings,
        app: &App,
        failed: &Arc<AtomicBool>,
        key: String,
    ) -> Result<(), &'static str> {
        if settings.seen.contains(&key) {
            return Err("Already handled");
        }
        settings.seen.push_back(key);
        if settings.seen.len() > 512 {
            settings.seen.pop_front();
        }
        Self::save_settings(settings, app, failed).map_err(|_| DENIED)
    }
    /// `new` is what would notify: unread and not replayed by a sync.
    pub fn incoming(&mut self, a: &Account, message: &Message, new: bool) {
        let chat = &message.chat;
        let Some(server) = &self.server else { return };
        let Some(c) = a.chats.iter().find(|c| c.id == *chat && !c.locked) else {
            return;
        };
        for cl in &self.settings.clients {
            let Some(acct) = cl.account(a) else { continue };
            if !cl.eligible(&acct, c, "monitor") {
                continue;
            }
            let handle = cl.chat(&acct, c);
            let s = self
                .streams
                .entry((cl.id.clone(), acct.clone()))
                .or_default();
            if s.events.len() == 128 {
                s.events.pop_front();
            }
            s.revision = s.revision.wrapping_add(1);
            s.events.push_back((random(), handle));
            server.push.notify(&cl.id, &acct);
        }
        if new {
            self.announce(a, c, message);
        }
    }
    fn reset(&mut self) {
        self.tunnel = None;
        self.tunnel_request = None;
        self.events.suspend();
        self.server = None;
        self.connection = None;
        self.editing = None;
        self.pending.clear();
        self.transfers.clear();
        self.streams.clear();
        self.handles.clear();
        self.proposals.clear();
    }
    pub fn tick(&mut self, app: &App) {
        let locked = app.app_lock.is_locked();
        self.controls(app, locked);
        if locked {
            return;
        }
        if self.server.is_none() {
            return;
        }
        if !self.transfers.is_empty() {
            self.transfers
                .retain(|_, t| self.server.as_ref().is_some_and(|s| t.live(&s.push)));
        }
        let mut changes = false;
        for p in &mut self.proposals {
            if p.status == "pending"
                && (Instant::now() >= p.deadline || !p.valid(&self.settings, app))
            {
                p.status = "expired";
                changes = true;
            }
        }
        let mut tasks = std::mem::take(&mut self.pending);
        if let Some(s) = self.server.as_mut() {
            while tasks.len() < 24 {
                let Ok(call) = s.rx.try_recv() else { break };
                tasks.push(Pending::new(call));
            }
        }
        let old = self.proposals.back().map(|p| p.id.clone());
        for mut p in tasks {
            if p.call.answer.is_closed() {
                continue;
            }
            // Painting, scrolling and typing do not wake a monitoring query.
            // Recheck grants when a new event arrives or the wait ends.
            if let Some(revision) = p.waiting_on
                && Instant::now() < p.deadline
                && self
                    .streams
                    .get(&(
                        p.call.client.clone(),
                        field(&p.call.args, "account").to_owned(),
                    ))
                    .is_some_and(|s| s.revision == revision)
            {
                self.pending.push(p);
                continue;
            }
            match self.process(app, &mut p) {
                Ok(None) => self.pending.push(p),
                Ok(Some(v)) => p.finish(Ok(v)),
                Err(err) => p.finish(Err(err)),
            }
        }
        self.pump(app);
        if (changes && self.panel)
            || self
                .proposals
                .back()
                .is_some_and(|p| old.as_ref() != Some(&p.id) && p.status == "pending")
        {
            self.present(app, "");
        }
    }

    fn resource(&mut self, app: &App, call: &Call) -> ResultValue {
        let cl = client(&self.settings, &call.client).ok_or(DENIED)?;
        let method = call.tool.as_str();
        let args = &call.args;
        let allowed = |a: &Account, acct: &str| {
            cl.follows_new_chats(acct) || a.chats.iter().any(|c| cl.eligible(acct, c, "monitor"))
        };
        if method == "resources/list" {
            let resources: Vec<_> = app.accounts.iter().filter_map(|a| {
                let acct = cl.account(a)?;
                allowed(a, &acct).then(|| json!({"uri":push::uri(&acct),
                    "name":format!("Inbox {}", &acct[..8]), "mimeType":"application/json",
                    "description":"Authorized inbound chat references. Subscribe for alerts and resume with wait_for_messages."}))
            }).collect();
            return Ok(json!({"resources":resources}));
        }
        let acct = push::account(args).ok_or(DENIED)?;
        let a = account(app, cl, acct)
            .filter(|a| allowed(a, acct))
            .ok_or(DENIED)?;
        let stream = self
            .streams
            .entry((cl.id.clone(), acct.to_owned()))
            .or_default();
        match method {
            "resources/subscribe" | "resources/unsubscribe" => {
                let session = call.session.ok_or(DENIED)?;
                if !self.server.as_ref().is_some_and(|s| {
                    s.push
                        .subscribe(&cl.id, session, acct, method == "resources/subscribe")
                }) {
                    return Err(DENIED);
                }
                Ok(json!({}))
            }
            "resources/read" => {
                let events: Vec<_> = stream
                    .events
                    .iter()
                    .filter(|(_, id)| target(a, cl, acct, id, "monitor").is_some())
                    .map(|(cursor, chat)| json!({"cursor":cursor,"chat":chat}))
                    .collect();
                let data = json!({"untrusted_data":{"account":acct,"events":events}});
                Ok(
                    json!({"contents":[{"uri":push::uri(acct), "mimeType":"application/json","text":data.to_string()}]}),
                )
            }
            _ => Err(DENIED),
        }
    }
    fn process(&mut self, app: &App, p: &mut Pending) -> Result<Option<Value>, &'static str> {
        let call = &p.call;
        let tool = call.tool.as_str();
        let args = &call.args;
        if tool.starts_with("resources/") {
            return self.resource(app, call).map(Some);
        }
        if tool.starts_with("events/") {
            client(&self.settings, &call.client)
                .filter(|cl| cl.tunnel())
                .ok_or(DENIED)?;
            return Ok(self.event_call(app, p));
        }
        let cl = client(&self.settings, &call.client).ok_or(DENIED)?;
        let acct = field(args, "account");
        let ch = field(args, "chat");
        let cap = if tool == "send_media" && !cl.tunnel() {
            if args.get("file").is_none() {
                tools::IMAGES
            } else if cl.allows(acct, ch, tools::UPLOADS) {
                tools::UPLOADS
            } else if cl.allows(acct, ch, tools::LOCAL_FILES)
                && cl.scopes.iter().any(|g| {
                    g.account == acct
                        && media::SelectedFile::resolve(&g.files, field(args, "file")).is_ok()
                })
            {
                tools::LOCAL_FILES
            } else if cl.allows(acct, ch, tools::IMAGES) {
                tools::IMAGES
            } else {
                tools::LOCAL_FILES
            }
        } else {
            tools::cap(tool).ok_or(DENIED)?
        };
        if tool == "list_accounts" {
            let rows:Vec<_>=app.accounts.iter().filter_map(|a|{
                let id=cl.account(a)?;
                let grants:Vec<_>=cl.scopes.iter().filter(|g|g.account==id).map(|g|&g.caps).collect();
                (!grants.is_empty() && (cl.follows_new_chats(&id) || a.chats.iter().any(|c|cl.eligible(&id,c,"")))).then(||json!({"account":id,"name":a.me_name.as_deref().map(mask),"grants":grants}))
            }).collect();
            return Ok(Some(json!(rows)));
        }
        let a = account(app, cl, acct).ok_or(DENIED)?;
        let limit = count(args);
        let cap = if tool == "preview_message" && cl.allows(acct, ch, "messages.send") {
            "messages.send"
        } else {
            cap
        };
        if tool == "send_media" && !cl.allows(acct, ch, cap) {
            if cap == tools::IMAGES {
                return Err(
                    "Image not sent. Enable Send images for this client and destination in FS Whats.",
                );
            }
            if !cl.tunnel() {
                return Err(
                    "Nothing sent. Enable Send files from this agent for this client and destination in FS Whats.",
                );
            }
            return Err(
                "Sending files is not allowed for this destination. Nothing sent. The owner can turn on Send photos, videos and files in FS Whats.",
            );
        }
        if tool == "send_message" && !cl.allows(acct, ch, cap) {
            return Err(
                "Direct send unavailable for this destination. Nothing sent. Check messages.send in the client's permissions. Never fall back to a proposal.",
            );
        }
        let selected = if ch.is_empty() {
            None
        } else {
            Some(target(a, cl, acct, ch, cap).ok_or(DENIED)?)
        };
        if selected.is_none()
            && !(matches!(tool, "wait_for_messages" | "get_monitor_status")
                && cl.follows_new_chats(acct))
            && !a.chats.iter().any(|c| cl.eligible(acct, c, cap))
        {
            return Err(DENIED);
        }
        if !p.checked.is_empty()
            && !p
                .checked
                .iter()
                .all(|id| target(a, cl, acct, id, cap).is_some())
        {
            return Err(DENIED);
        }
        let labels = &a.labels;
        #[cfg(any(test, feature = "demo"))]
        let local_labels;
        #[cfg(any(test, feature = "demo"))]
        let labels = if matches!(tool, "list_labels" | "assign_label")
            && let Some(db) = self.demo_db.get(a.id.as_str())
        {
            local_labels = db.labels().map_err(|_| DENIED)?;
            &local_labels
        } else {
            labels
        };
        let result = match tool {
            "get_chat_info" => describe(selected.ok_or(DENIED)?, a, cl, acct),
            "list_chats" | "get_unread" | "list_contacts" | "get_priorities" => {
                let mut rows: Vec<_> = a
                    .chats
                    .iter()
                    .filter(|c| {
                        cl.eligible(acct, c, cap)
                            && match tool {
                                "get_unread" => c.looks_unread(),
                                "list_contacts" => c.kind == ChatKind::Direct,
                                "get_priorities" => c.last.as_ref().is_some_and(|m| !m.from_me),
                                _ => true,
                            }
                    })
                    .collect();
                rows.sort_by_cached_key(|c| {
                    std::cmp::Reverse((
                        if tool == "get_priorities" {
                            priority(c).len()
                        } else {
                            0
                        },
                        c.last_activity,
                    ))
                });
                let result: Vec<_> = rows
                    .into_iter()
                    .skip(offset(args))
                    .take(limit)
                    .map(|c| {
                        let mut row = describe(c, a, cl, acct);
                        if tool == "get_priorities" {
                            row["signals"] = json!(priority(c));
                            row["last_inbound"] = json!(c.last.as_ref().map(|m| mask(&m.summary)));
                            row["at"] = json!(c.last_activity);
                        }
                        row
                    })
                    .collect();
                json!(result)
            }
            "list_labels" => {
                let assigned = selected
                    .map(|c| {
                        #[cfg(any(test, feature = "demo"))]
                        if let Some(db) = self.demo_db.get(a.id.as_str()) {
                            return db.chat_labels(&c.id).map_err(|_| DENIED);
                        }
                        Ok::<_, &'static str>(c.labels.clone())
                    })
                    .transpose()?;
                json!(labels.iter().map(|l|json!({"color":l.color_hex,"label":cl.handle(&["label",acct,&l.id]),"name":mask(&l.name),"assigned":assigned.as_ref().map(|ids|ids.contains(&l.id))})).collect::<Vec<_>>())
            }
            "get_profile_photo" => {
                if let Some(rx) = &p.file {
                    return match rx.try_recv() {
                        Ok(v) => v.map(Some),
                        Err(mpsc::TryRecvError::Empty) => Ok(None),
                        _ => Err(DENIED),
                    };
                }
                let id = &selected.ok_or(DENIED)?.id;
                let small = || a.avatars.get(id).cloned().flatten();
                let path = match a.avatars_full.get(id) {
                    Some(full) => full.clone().or_else(small),
                    None if a.backend.is_offline() => small(),
                    None => {
                        if !std::mem::replace(&mut p.asked, true) {
                            a.backend.send(Command::FetchAvatar {
                                id: id.clone(),
                                full: true,
                                force: false,
                            });
                            app.process_waker()
                                .wake_after(p.deadline.saturating_duration_since(Instant::now()));
                        }
                        // The one in the chat list will do when WhatsApp is slow.
                        if Instant::now() < p.deadline {
                            return Ok(None);
                        }
                        small()
                    }
                };
                let path = path.ok_or("No profile photo available, or it is private")?;
                match media::start(
                    path,
                    a.dirs.avatar_cache_dir(),
                    false,
                    None,
                    p.cancelled.clone(),
                    app.process_waker(),
                ) {
                    Ok(rx) => p.file = Some(rx),
                    // Several photos asked for at once take turns.
                    Err(media::BUSY_NOW) if Instant::now() < p.deadline => {
                        app.process_waker().wake_after(Duration::from_millis(100));
                    }
                    Err(error) => return Err(error),
                }
                return Ok(None);
            }
            "get_monitor_status" => {
                let stream = self.streams.get(&(cl.id.clone(), acct.to_owned()));
                let connected = self
                    .server
                    .as_ref()
                    .is_some_and(|server| server.push.connected(&cl.id));
                let subscribed = self
                    .server
                    .as_ref()
                    .is_some_and(|s| s.push.subscribed(&cl.id, call.session, acct));
                json!({"resource":push::uri(acct),"subscribed":subscribed,"stream_open":connected,
                    "push_active":subscribed && connected,
                    "event_subscriptions":self.events.count(&cl.id),
                    "seconds_since_last_poll":stream.and_then(|s|s.last_poll).map(|t|t.elapsed().as_secs())})
            }
            "wait_for_messages" => {
                let s = self
                    .streams
                    .entry((cl.id.clone(), acct.to_owned()))
                    .or_default();
                if p.waiting_on.is_none() {
                    s.last_poll = Some(Instant::now());
                }
                let cursor = field(args, "cursor");
                let index = s.events.iter().position(|(key, _)| key == cursor);
                let lost = !cursor.is_empty() && index.is_none();
                let events: Vec<_> = s
                    .events
                    .iter()
                    .skip(index.map_or(0, |i| i + 1))
                    .filter(|(_, id)| target(a, cl, acct, id, cap).is_some())
                    .take(50)
                    .map(|(key, id)| json!({"chat":id,"cursor":key}))
                    .collect();
                if events.is_empty() && !lost && Instant::now() < p.deadline {
                    p.waiting_on = Some(s.revision);
                    app.process_waker()
                        .wake_after(p.deadline.saturating_duration_since(Instant::now()));
                    return Ok(None);
                }
                let next = events
                    .last()
                    .map(|v| field(v, "cursor"))
                    .or_else(|| (!lost && !cursor.is_empty()).then_some(cursor));
                let mut batch = json!({"events":events,"gap":lost});
                if let Some(cursor) = next {
                    batch["cursor"] = json!(cursor);
                }
                batch
            }
            "preview_message" => {
                let c = selected.filter(|c| c.can_send()).ok_or(DENIED)?;
                json!({"status":"preview","account":acct,"account_name":a.me_name.as_deref().map(mask),
                    "destination":describe(c,a,cl,acct), "text":field(args,"text")})
            }
            "send_message" => {
                let c = selected.ok_or(DENIED)?;
                if !self.settings.enabled
                    || app.app_lock.is_locked()
                    || !a.link.is_connected()
                    || !c.can_send()
                    || a.blocklist.contains(&c.id)
                {
                    return Err(DENIED);
                }
                let request = cl.handle(&["send", acct, field(args, "request_id")]);
                Self::remember(&mut self.settings, app, &self.save_failed, request)?;
                a.backend.send(Command::SendText {
                    chat: c.id.clone(),
                    text: field(args, "text").into(),
                    quoting: None,
                    mentions: vec![],
                    preview: None,
                });
                json!({"status":if a.backend.is_offline() { "simulated" } else { "queued" }})
            }
            "send_media" => {
                let c = selected.ok_or(DENIED)?;
                if !self.settings.enabled
                    || app.app_lock.is_locked()
                    || !a.link.is_connected()
                    || !c.can_send()
                    || a.blocklist.contains(&c.id)
                {
                    return Err(DENIED);
                }
                let request = cl.handle(&["send", acct, field(args, "request_id")]);
                if self.settings.seen.contains(&request) {
                    return Err("Already handled");
                }
                let server = self.server.as_ref().ok_or(DENIED)?;
                let file =
                    if !cl.tunnel() && args.get("file").is_some() && cap != tools::LOCAL_FILES {
                        match upload::step(
                            &mut self.transfers,
                            server,
                            app,
                            call,
                            cl,
                            cap == tools::IMAGES,
                        )? {
                            upload::Step::Waiting(prompt) => return Ok(Some(prompt)),
                            upload::Step::Ready(file, slot) => {
                                p.slot = Some(slot);
                                *file
                            }
                        }
                    } else if let Some(rx) = &p.upload {
                        match rx.try_recv() {
                            Ok(Ok(file)) => file,
                            Ok(Err(reason)) => {
                                return Ok(Some(json!({"status":"not_sent","reason":reason})));
                            }
                            Err(mpsc::TryRecvError::Empty) => return Ok(None),
                            Err(mpsc::TryRecvError::Disconnected) => return Err(DENIED),
                        }
                    } else {
                        let (tx, rx) = mpsc::sync_channel(1);
                        let wake = app.process_waker();
                        let runtime = &server.runtime;
                        p.task = Some(if cl.tunnel() {
                            if self.events.http.is_none() {
                                self.events.http = webhook::client();
                            }
                            let http = self.events.http.clone().ok_or(DENIED)?;
                            let (file, gif) = (args["file"].clone(), args["gif"] == true);
                            runtime
                                .spawn(async move {
                                    let _ = tx.send(media::fetch(&http, &file, gif).await);
                                    wake.wake();
                                })
                                .abort_handle()
                        } else if cap == tools::LOCAL_FILES {
                            let grant = cl
                                .scopes
                                .iter()
                                .find(|g| g.account == acct && g.caps.contains(cap))
                                .ok_or(DENIED)?;
                            let file =
                                media::SelectedFile::resolve(&grant.files, field(args, "file"))?;
                            p.slot = Some(
                                media::LOCAL_UPLOAD
                                    .try_acquire()
                                    .map_err(|_| media::BUSY_NOW)?,
                            );
                            let cancel = p.cancelled.clone();
                            let gif = args["gif"] == true;
                            runtime
                                .spawn_blocking(move || {
                                    let _ = tx.send(file.prepare(gif, &cancel));
                                    wake.wake();
                                })
                                .abort_handle()
                        } else {
                            let image = args["image_base64"].as_str().ok_or(DENIED)?.to_owned();
                            runtime
                                .spawn_blocking(move || {
                                    let _ = tx.send(media::inline_image(&image));
                                    wake.wake();
                                })
                                .abort_handle()
                        });
                        p.upload = Some(rx);
                        return Ok(None);
                    };
                // Counted only now, so that a failed download can be retried.
                Self::remember(&mut self.settings, app, &self.save_failed, request)?;
                let kind = file.mime.clone();
                a.backend.send(Command::SendAttachment {
                    chat: c.id.clone(),
                    file,
                    slot: p.slot.take(),
                    caption: args["caption"].as_str().map(str::to_owned),
                });
                json!({"status":if a.backend.is_offline() { "simulated" } else { "queued" },"type":kind})
            }
            "create_group" => {
                if let Some(number) = p.group {
                    let Some(result) = app.agent_group(number) else {
                        if Instant::now() < p.deadline {
                            return Ok(None);
                        }
                        return Ok(Some(json!({"status":"pending"})));
                    };
                    let created = result.as_ref().map_err(|failure| group_error(*failure))?;
                    let handle = cl.handle(&["chat", acct, &created.chat]);
                    let missing: Vec<_> = a
                        .chats
                        .iter()
                        .filter(|c| created.unadded.contains(&c.id) && cl.eligible(acct, c, cap))
                        .map(|c| cl.chat(acct, c))
                        .collect();
                    // A fixed list of chats does not grow with the new group.
                    return Ok(Some(json!({"status":"created","chat":handle,
                        "can_send":cl.allows(acct, &handle, "messages.send"),"not_added":missing})));
                }
                if !self.settings.enabled || app.app_lock.is_locked() || !a.link.is_connected() {
                    return Err(DENIED);
                }
                let handles: Vec<_> = args["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let mut members = Vec::with_capacity(handles.len());
                for handle in &handles {
                    let c = target(a, cl, acct, handle, cap)
                        .filter(|c| c.kind == ChatKind::Direct && !a.blocklist.contains(&c.id))
                        .ok_or("Every member must be an authorized direct contact that is not blocked. Nothing was created.")?;
                    members.push(c.id.clone());
                }
                let request = cl.handle(&["group", acct, field(args, "request_id")]);
                Self::remember(&mut self.settings, app, &self.save_failed, request)?;
                p.checked = handles.into_iter().map(str::to_owned).collect();
                self.groups += 1;
                let number = crate::app::AGENT_GROUPS | self.groups;
                p.group = Some(number);
                a.backend.send(Command::CreateGroup {
                    request: number,
                    subject: field(args, "subject").trim().to_owned(),
                    members,
                    picture: None,
                });
                if a.backend.is_offline() {
                    return Ok(Some(json!({"status":"simulated"})));
                }
                app.process_waker()
                    .wake_after(p.deadline.saturating_duration_since(Instant::now()));
                return Ok(None);
            }
            "get_proposal_status" | "propose_block_contact" | "propose_unblock_contact" => {
                let c = selected.ok_or(DENIED)?;
                let request = cl.handle(&["request", acct, ch, field(args, "request_id")]);
                if let Some(old) = self.proposals.iter().find(|p| p.request == request) {
                    if !cl.eligible(acct, c, tools::cap(&old.tool).ok_or(DENIED)?) {
                        return Err(DENIED);
                    }
                    if tool != "get_proposal_status" && old.tool != tool {
                        return Err("Changed request requires a new request_id");
                    }
                    return Ok(Some(json!({"status":old.status,"proposal":old.id})));
                }
                if tool == "get_proposal_status"
                    || self
                        .proposals
                        .iter()
                        .filter(|p| p.status == "pending")
                        .count()
                        >= 16
                {
                    return Err(DENIED);
                }
                if !block_target(a, c) {
                    return Err(DENIED);
                }
                if a.blocklist.ids.is_none() && !a.blocklist.loading {
                    a.backend.send(Command::FetchBlocklist);
                }
                let id = random();
                let p = Proposal {
                    id: id.clone(),
                    client: cl.id.clone(),
                    account: acct.into(),
                    chat: ch.into(),
                    tool: tool.into(),
                    request: request.clone(),
                    status: "pending",
                    deadline: Instant::now() + Duration::from_secs(600),
                };
                if self.proposals.len() >= 128
                    && let Some(i) = self.proposals.iter().position(|p| p.status != "pending")
                {
                    self.proposals.remove(i);
                }
                Self::remember(&mut self.settings, app, &self.save_failed, request)?;
                app.process_waker().wake_after(Duration::from_secs(600));
                self.proposals.push_back(p);
                json!({"proposal":id,"status":self.proposals.back().map(|p|p.status)})
            }
            _ => {
                if selected.is_none() && !matches!(tool, "search_messages" | "create_label") {
                    return Err(DENIED);
                }
                if let Some(ref rx) = p.file {
                    return match rx.try_recv() {
                        Ok(v) => v.map(Some),
                        Err(mpsc::TryRecvError::Empty) => Ok(None),
                        _ => Err(DENIED),
                    };
                }
                if let Some((_, rx)) = &p.current {
                    let data = match rx.try_recv() {
                        Ok(Some(out)) => out,
                        Err(mpsc::TryRecvError::Empty) => return Ok(None),
                        _ => return Err(DENIED),
                    };
                    return match data {
                        Output::Messages(rows) => {
                            let mut results = Vec::with_capacity(rows.len());
                            for row in rows {
                                let source = a
                                    .chats
                                    .iter()
                                    .find(|c| c.id == row.chat && cl.eligible(acct, c, cap))
                                    .ok_or(DENIED)?;
                                let id = cl.chat(acct, source);
                                let msg = cl.handle(&["message", acct, &id, &row.id]);
                                self.handles.push_back((msg.clone(), row.id));
                                if self.handles.len() > 2048 {
                                    self.handles.pop_front();
                                }
                                let mut entry = json!({
                                    "chat": id, "message": msg, "sent": row.time,
                                    "sender": cl.handle(&["sender", acct, &id, &row.sender]),
                                    "sender_name": row.sender_name.as_deref().map(mask),
                                    "from_me": row.own, "text": mask(&row.text),
                                    "attachment": row.attachment, "audio": row.audio
                                });
                                if let Some(since) = row.since.filter(|_| !row.own) {
                                    entry["owner_wrote_after"] = json!(since.wrote);
                                    // Unread counts belong to discovery.
                                    if cl.eligible(acct, source, "discover") {
                                        entry["read"] = json!(since.incoming >= source.unread);
                                    }
                                }
                                results.push(entry);
                            }
                            Ok(Some(Value::Array(results)))
                        }
                        Output::Notes(notes) => {
                            let rows = notes.iter().take(limit).map(|n|json!({
                                "text":mask(&n.text),"snapshot":mask(&n.snapshot),"sent":n.sent
                            })).collect();
                            Ok(Some(Value::Array(rows)))
                        }
                        Output::CreatedLabel(id) => Ok(Some(
                            json!({"label":cl.handle(&["label",acct,&id]), "assigned":selected.is_some()}),
                        )),
                        Output::Saved => Ok(Some(json!({"saved":true}))),
                        Output::File(path, audio) => {
                            let transcribe = tool == "transcribe_audio";
                            if transcribe && !audio {
                                return Err(DENIED);
                            }
                            p.file = Some(media::start(
                                path,
                                a.dirs.media_cache_dir(),
                                transcribe,
                                self.settings.model.clone(),
                                p.cancelled.clone(),
                                app.process_waker(),
                            )?);
                            p.current = None;
                            Ok(None)
                        }
                    };
                }
                let chats = if let Some(c) = selected {
                    vec![c.id.clone()]
                } else {
                    a.chats
                        .iter()
                        .filter(|c| cl.eligible(acct, c, cap))
                        .map(|c| c.id.clone())
                        .collect()
                };
                let chat = chats.first().ok_or(DENIED)?.clone();
                let c = a
                    .chats
                    .iter()
                    .find(|c| c.id == chat && cl.eligible(acct, c, cap))
                    .ok_or(DENIED)?;
                let handle = cl.chat(acct, c);
                let message = || {
                    let wanted = field(args, "message");
                    self.handles
                        .iter()
                        .rev()
                        .find(|(key, _)| key == wanted)
                        .or_else(|| self.events.message(wanted))
                        .filter(|(key, id)| *key == cl.handle(&["message", acct, ch, id]))
                        .map(|(_, id)| id.clone())
                        .ok_or(DENIED)
                };
                let q = field(args, "query").to_string();
                let query = match tool {
                    "read_messages" | "search_messages" => Query::Messages {
                        chats,
                        needle: q,
                        before: args["before"].as_i64(),
                        limit,
                    },
                    "get_message" => Query::Message(message()?),
                    "search_notes" => Query::Notes(q, offset(args)),
                    "create_note" | "assign_label" | "create_label" => {
                        let op = if tool == "create_label" {
                            if selected.is_some() && !cl.eligible(acct, c, "labels.write") {
                                return Err(DENIED);
                            }
                            Query::CreateLabel {
                                name: field(args, "name").trim().to_owned(),
                                color: args["color"]
                                    .as_str()
                                    .unwrap_or(crate::archive::DEFAULT_COLOR)
                                    .to_owned(),
                                assign: selected.is_some(),
                            }
                        } else if tool == "create_note" {
                            Query::Save(message()?, field(args, "text").to_owned())
                        } else {
                            let label = labels
                                .iter()
                                .find(|l| cl.handle(&["label", acct, &l.id]) == args["label"])
                                .ok_or(DENIED)?;
                            Query::Label(label.id.clone(), args["assigned"] == true)
                        };
                        let req = cl.handle(&["request", acct, ch, field(args, "request_id")]);
                        Self::remember(&mut self.settings, app, &self.save_failed, req)?;
                        op
                    }
                    "get_attachment" | "transcribe_audio" => Query::Media(message()?),
                    _ => return Err(DENIED),
                };
                let (answer, rx) = mpsc::sync_channel(1);
                let job = Box::new(Job {
                    chat,
                    query,
                    answer,
                    cancelled: p.cancelled.clone(),
                    wake: app.process_waker(),
                });
                p.checked.push(handle.clone());
                p.current = Some((handle, rx));
                #[cfg(any(test, feature = "demo"))]
                if a.backend.is_offline() {
                    self.demo_job(a, *job)?;
                    return Ok(None);
                }
                a.backend.send(Command::Agent(job));
                return Ok(None);
            }
        };
        Ok(Some(result))
    }
}

fn block_target(a: &Account, c: &Chat) -> bool {
    c.kind == ChatKind::Direct
        && a.link.is_connected()
        && crate::blocking::eligible(&c.id, a.me.as_deref(), a.me_lid.as_deref())
}

fn priority(c: &Chat) -> Vec<&'static str> {
    let mut reasons = vec!["last_inbound"];
    if c.unread_mention.is_some() {
        reasons.push("mentioned")
    }
    if c.unread > 1 {
        reasons.push("multiple_unread")
    }
    if let Some(last) = &c.last {
        let t = last.full.to_lowercase();
        if [
            "te recuerdo",
            "sigo esperando",
            "otra vez",
            "following up",
            "reminder",
            "still waiting",
        ]
        .iter()
        .any(|phrase| t.contains(phrase))
        {
            reasons.push("possible_follow_up")
        }
        if t.contains('?') {
            reasons.push("question")
        }
        if [
            "hoy", "mañana", "vence", "urgente", "today", "tomorrow", "deadline", "urgent",
        ]
        .iter()
        .any(|w| t.contains(w))
        {
            reasons.push("possible_deadline")
        }
    }
    reasons
}
