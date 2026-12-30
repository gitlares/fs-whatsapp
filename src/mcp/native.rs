//! The panel sends only owner actions. Its private selection handles are
//! unrelated to the server's per-client handles.
use super::*;
use access::Grant;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char},
};
thread_local! {static EVENTS:RefCell<Vec<Value>>=const{RefCell::new(Vec::new())};}
pub(crate) fn open() {
    EVENTS.with_borrow_mut(|q| q.push(json!({"op":"open"})));
}
/// An event as Swift or the system would report it.
#[cfg(test)]
pub(super) fn report(v: Value) {
    EVENTS.with_borrow_mut(|q| q.push(v));
}
type Callback = extern "C" fn(*const c_char);
unsafe extern "C" {
    fn fs_agents_panel(data: *const c_char, callback: Callback);
    fn fs_agents_close();
}
extern "C" fn event(data: *const c_char) {
    if data.is_null() {
        return;
    }
    // SAFETY: Swift owns the NUL-terminated JSON throughout this synchronous callback.
    if let Ok(v) = serde_json::from_slice::<Value>(unsafe { CStr::from_ptr(data) }.to_bytes()) {
        EVENTS.with_borrow_mut(|q| q.push(v));
        crate::macos::wake_process();
    }
}
#[cfg(test)]
thread_local! {static SHOWN:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
#[cfg(test)]
pub(super) fn shown() -> usize {
    SHOWN.get()
}
fn send(v: Value) {
    #[cfg(test)]
    SHOWN.set(SHOWN.get() + 1);
    if cfg!(test) {
        return;
    }
    let Ok(data) = CString::new(v.to_string()) else {
        return;
    };
    // SAFETY: only called on the main thread. Swift copies the JSON immediately.
    unsafe { fs_agents_panel(data.as_ptr(), event) }
}
pub(super) fn demo(app: &App) -> bool {
    app.accounts.iter().all(|a| a.backend.runtime().is_none())
}
/// Webhooks and the tunnel connect directly. An owner who set a proxy expects
/// nothing to go around it, so both stay off.
fn proxied() -> bool {
    crate::proxy::for_whatsapp().is_some()
}
/// The offline demo with synthetic chats, joined to a real tunnel to try it.
fn live_demo() -> bool {
    cfg!(feature = "demo") && std::env::var_os("FS_WHATS_DEMO_TUNNEL").is_some()
}
fn control_plane() -> String {
    #[cfg(feature = "demo")]
    if let Ok(base) = std::env::var("FS_WHATS_DEMO_CONTROL_PLANE") {
        return base;
    }
    tunnel::OPENAI.to_owned()
}
/// Whether anything outlives this run. Of the demos, only the live one does.
pub(super) fn keeps(app: &App) -> bool {
    !demo(app) || live_demo()
}
/// The live demo has its own secrets and never touches the owner's.
pub(super) fn key_name(app: &App, name: &'static str) -> &'static str {
    match name {
        _ if !demo(app) => name,
        "tunnel" => "tunnel-demo",
        "events" => "events-demo",
        _ => "client-demo",
    }
}
/// The tunnel reconnects when the Mac wakes up or changes network.
fn watch(on: bool) {
    thread_local! {static WATCHING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
    unsafe extern "C" {
        fn fs_reconnect_watch(changed: Option<extern "C" fn()>);
    }
    extern "C" fn changed() {
        EVENTS.with_borrow_mut(|q| q.push(json!({"op":"reconnect"})));
        crate::macos::wake_process();
    }
    if cfg!(test) || WATCHING.replace(on) == on {
        return;
    }
    // SAFETY: only called on the main thread, where Swift also calls back.
    unsafe { fs_reconnect_watch(on.then_some(changed)) }
}
impl Proposal {
    pub(super) fn valid(&self, s: &Settings, app: &App) -> bool {
        if app.app_lock.is_locked() || !s.enabled {
            return false;
        }
        let Some(cl) = client(s, &self.client) else {
            return false;
        };
        let Some(a) = account(app, cl, &self.account) else {
            return false;
        };
        target(
            a,
            cl,
            &self.account,
            &self.chat,
            tools::cap(&self.tool).unwrap_or("invalid"),
        )
        .is_some_and(|c| match self.tool.as_str() {
            "propose_block_contact" | "propose_unblock_contact" => block_target(a, c),
            _ => false,
        })
    }
}
impl State {
    pub(super) fn configure(&mut self, app: &App) -> anyhow::Result<()> {
        if !self.settings.enabled {
            self.reset();
            return Ok(());
        }
        if let Some(s) = &self.server
            && s.alive()
        {
            s.update(&self.settings.clients);
            return Ok(());
        }
        let handle = app.accounts.iter().find_map(|a| a.backend.runtime());
        #[cfg(any(test, feature = "demo"))]
        let mut handle = handle;
        #[cfg(any(test, feature = "demo"))]
        if handle.is_none() {
            if self.demo_runtime.is_none() {
                self.demo_runtime = Some(
                    tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(1)
                        .enable_all()
                        .build()?,
                );
            }
            handle = self.demo_runtime.as_ref().map(|r| r.handle().clone());
        }
        self.server = Some(server::Server::start(
            &handle.ok_or_else(|| anyhow::anyhow!("offline"))?,
            &self.settings.clients,
            app.process_waker(),
            (!demo(app)).then_some(app.dirs.runtime.as_path()),
        )?);
        Ok(())
    }
    fn save(&self, app: &App) -> anyhow::Result<()> {
        Self::save_settings(&self.settings, app, &self.save_failed)
    }
    pub(super) fn save_settings(
        settings: &Settings,
        app: &App,
        failed: &Arc<AtomicBool>,
    ) -> anyhow::Result<()> {
        if !demo(app) {
            let failed = failed.clone();
            let wake = app.process_waker();
            app.files.write_or(
                &app.dirs.config.join("agents.json"),
                serde_json::to_vec(settings)?,
                fastframe_file::Access::Private,
                move || {
                    failed.store(true, Ordering::Release);
                    wake.wake()
                },
            );
        }
        Ok(())
    }
    fn unlock_clients(&mut self, app: &App) -> anyhow::Result<()> {
        if !demo(app) {
            for c in &mut self.settings.clients {
                if c.secret.is_empty() {
                    c.secret = String::from_utf8(c.entry()?.get_secret()?)?;
                    anyhow::ensure!(c.secret.len() == 64, "bad secret");
                }
            }
        }
        Ok(())
    }
    fn owner(&self) -> Client {
        Client {
            id: String::new(),
            name: String::new(),
            launcher: None,
            remote: false,
            secret: self.ui_key.clone(),
            scopes: vec![],
        }
    }
    pub(super) fn register(
        &mut self,
        app: &App,
        v: &Value,
        launcher: String,
    ) -> anyhow::Result<String> {
        let base = field(v, "name").trim();
        let base = if base.is_empty() { "Agente" } else { base };
        let unique = (1..=33)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{} ({n})", base.chars().take(58).collect::<String>())
                }
            })
            .find(|name| !self.settings.clients.iter().any(|c| c.name == *name))
            .ok_or_else(|| anyhow::anyhow!("too many clients"))?;
        let name = unique.as_str();
        anyhow::ensure!(
            !name.is_empty()
                && name.chars().count() <= 64
                && self.settings.clients.len() < 32
                && !self.settings.clients.iter().any(|c| c.name == name),
            "invalid name"
        );
        let mut cl = Client {
            id: random(),
            secret: random(),
            name: name.into(),
            launcher: Some(launcher),
            remote: v["remote"] == true,
            scopes: vec![],
        };
        // What the tunnel reads goes to a remote model by definition.
        anyhow::ensure!(cl.remote || !cl.tunnel(), "remote use not accepted");
        cl.scopes = self.parse_grants(app, &cl, v)?;
        if !demo(app) {
            cl.entry()?.set_secret(cl.secret.as_bytes())?;
        }
        let id = cl.id.clone();
        self.settings.clients.push(cl);
        if let Err(e) = self.save(app) {
            if let Some(cl) = self.settings.clients.pop()
                && !demo(app)
            {
                let _ = cl.entry()?.delete_credential();
            }
            return Err(e);
        }
        if let Some(s) = &self.server {
            s.update(&self.settings.clients)
        }
        Ok(id)
    }
    fn parse_grants(&self, app: &App, cl: &Client, v: &Value) -> anyhow::Result<Vec<Grant>> {
        let owner = self.owner();
        let mut scopes = Vec::<Grant>::new();
        let grants = v["grants"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("missing scope"))?;
        for value in grants {
            let a = account(app, &owner, field(value, "account"))
                .ok_or_else(|| anyhow::anyhow!("account changed"))?;
            let acct = cl.account(a).unwrap();
            let mut grant = Grant {
                account: acct.clone(),
                excluded: (value["future"] == true).then(Default::default),
                chats: Default::default(),
                caps: Default::default(),
                phone_hints: HashMap::new(),
                files: vec![],
            };
            let raw = value["chats"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("missing chats"))?;
            let ids: std::collections::HashSet<_> = raw.iter().filter_map(Value::as_str).collect();
            anyhow::ensure!(
                ids.len() == raw.len() && !scopes.iter().any(|g| g.account == acct),
                "invalid scope"
            );
            let mut matched = 0;
            for c in &a.chats {
                let listed = ids.contains(owner.chat(field(value, "account"), c).as_str());
                matched += usize::from(listed);
                if let Some(excluded) = &mut grant.excluded {
                    if listed || c.locked {
                        excluded.insert(cl.chat(&acct, c));
                    }
                } else if listed && !c.locked {
                    grant.chats.insert(cl.chat(&acct, c));
                }
            }
            if let Some(excluded) = &mut grant.excluded {
                // A chat may have disappeared since the previous edit. Preserve
                // exclusions without a visible row unless explicitly removed.
                if let Some(previous) = cl.scopes.iter().find(|g| g.account == acct)
                    && let Some(old) = &previous.excluded
                {
                    // Only an exception the owner actually saw and removed can
                    // become eligible. The first message may arrive mid-edit.
                    let restored: std::collections::HashSet<_> = value["restored"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let restored_keys: std::collections::HashSet<_> = a
                        .chats
                        .iter()
                        .filter(|c| {
                            !c.locked
                                && restored
                                    .contains(owner.chat(field(value, "account"), c).as_str())
                        })
                        .map(|c| cl.chat(&acct, c))
                        .collect();
                    for key in old.difference(&restored_keys) {
                        if previous.phone_hints.contains_key(key)
                            && value["removed"].as_array().is_some_and(|removed| {
                                removed
                                    .iter()
                                    .any(|v| v == &owner.handle(&["exception", key]))
                            })
                        {
                            continue;
                        }
                        excluded.insert(key.clone());
                        if let Some(hint) = previous.phone_hints.get(key) {
                            grant.phone_hints.insert(key.clone(), hint.clone());
                        }
                    }
                }
                for number in value["numbers"].as_array().into_iter().flatten() {
                    let digits = number.as_str().unwrap_or_default();
                    anyhow::ensure!(
                        (7..=15).contains(&digits.len())
                            && digits.bytes().all(|d| d.is_ascii_digit())
                            && !digits.starts_with('0'),
                        "invalid phone"
                    );
                    let key = cl.handle(&["chat", &acct, &format!("{digits}@s.whatsapp.net")]);
                    excluded.insert(key.clone());
                    grant
                        .phone_hints
                        .insert(key, digits[digits.len() - 4..].to_owned());
                }
            }
            for cap in value["caps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let supported = if cl.tunnel() {
                    !matches!(cap, tools::IMAGES | tools::LOCAL_FILES | tools::UPLOADS)
                } else {
                    !tools::REMOTE.contains(&cap)
                };
                if supported && tools::CAPS.contains(&cap) {
                    grant.caps.insert(cap.to_owned());
                }
            }
            anyhow::ensure!(
                !grant.caps.is_empty()
                    && matched == ids.len()
                    && (grant.excluded.is_some()
                        || (!grant.chats.is_empty() && grant.chats.len() == ids.len())),
                "changed scope"
            );
            if grant.caps.contains(tools::LOCAL_FILES) {
                if let Some(files) = value["files"].as_array() {
                    anyhow::ensure!(files.len() <= 32, "Choose at most 32 files");
                    for path in files {
                        let path = path
                            .as_str()
                            .ok_or_else(|| anyhow::anyhow!("Invalid selection"))?;
                        grant
                            .files
                            .push(media::SelectedFile::select(path).map_err(anyhow::Error::msg)?);
                    }
                } else if let Some(old) = cl
                    .scopes
                    .iter()
                    .find(|g| g.account == acct && g.caps.contains(tools::LOCAL_FILES))
                {
                    grant.files.clone_from(&old.files);
                }
            }
            scopes.push(grant);
        }
        anyhow::ensure!(!scopes.is_empty(), "empty");
        Ok(scopes)
    }
    pub(super) fn editor(&self, app: &App, id: &str) -> Option<Value> {
        let cl = client(&self.settings, id)?;
        let owner = self.owner();
        let mut grants = vec![];
        for grant in &cl.scopes {
            let a = account(app, cl, &grant.account)?;
            let acct = owner.account(a)?;
            let mut chats = vec![];
            let mut hints = grant.phone_hints.clone();
            for chat in &a.chats {
                let key = cl.chat(&grant.account, chat);
                hints.remove(&key);
                if !chat.locked
                    && grant
                        .excluded
                        .as_ref()
                        .unwrap_or(&grant.chats)
                        .contains(&key)
                {
                    chats.push(owner.chat(&acct, chat));
                }
            }
            let numbers: Vec<_> = hints
                .into_iter()
                .map(|(key, hint)| json!({"id":owner.handle(&["exception",&key]), "hint":hint}))
                .collect();
            grants.push(json!({"account":acct,"future":grant.excluded.is_some(),"caps":grant.caps,"selectedFiles":grant.files.iter().map(|f| f.name()).collect::<Vec<_>>(),"chats":chats,"numbers":numbers}));
        }
        Some(
            json!({"id":id, "name":cl.name,"remote":cl.remote,"tunnel":cl.tunnel(),"grants":grants}),
        )
    }
    pub(super) fn update_grants(&mut self, app: &App, id: &str, v: &Value) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.editing.as_deref() == Some(id) && self.connection.is_none(),
            "stale editor"
        );
        let cl = client(&self.settings, id).ok_or_else(|| anyhow::anyhow!("missing client"))?;
        anyhow::ensure!(
            cl.scopes
                .iter()
                .all(|g| account(app, cl, &g.account).is_some()),
            "account offline"
        );
        anyhow::ensure!(
            v["remote"] == true || !cl.tunnel(),
            "remote use not accepted"
        );
        let scopes = self.parse_grants(app, cl, v)?;
        let cl = self
            .settings
            .clients
            .iter_mut()
            .find(|c| c.id == id)
            .unwrap();
        let old_scopes = std::mem::replace(&mut cl.scopes, scopes);
        let old_remote = std::mem::replace(&mut cl.remote, v["remote"] == true);
        if let Err(e) = Self::save_settings(&self.settings, app, &self.save_failed) {
            let cl = self
                .settings
                .clients
                .iter_mut()
                .find(|c| c.id == id)
                .unwrap();
            cl.scopes = old_scopes;
            cl.remote = old_remote;
            return Err(e);
        }
        self.editing = None;
        self.pending.retain(|p| p.call.client != id);
        self.transfers.retain(|_, t| t.client != id);
        self.streams.retain(|(key, _), _| key != id);
        if let Some(s) = &self.server {
            s.update(&self.settings.clients);
            s.push.close(id);
        }
        self.proposals.retain(|p| p.client != id);
        self.prune_events(app);
        Ok(())
    }
    pub(super) fn revoke(&mut self, app: &App, id: &str) -> anyhow::Result<()> {
        let Some(i) = self.settings.clients.iter().position(|c| c.id == id) else {
            return Ok(());
        };
        let old = self.settings.clients.remove(i);
        self.pending.retain(|p| p.call.client != id);
        self.transfers.retain(|_, t| t.client != id);
        self.streams.retain(|(key, _), _| key != id);
        if let Some(s) = &self.server {
            s.push.close(id);
        }
        self.proposals.retain(|p| p.client != id);
        self.handles.clear();
        self.events.revoke(id);
        if self.tunnel.as_ref().is_some_and(|t| t.client == id) {
            self.tunnel = None;
            self.events.suspend();
        }
        if let Some(s) = &self.server {
            s.update(&self.settings.clients);
        }
        let saved = self.save(app);
        if !demo(app) {
            old.entry()?.delete_credential()?;
        }
        saved
    }
    pub(super) fn controls(&mut self, app: &App, locked: bool) {
        if !self.loaded {
            self.loaded = true;
            if !demo(app)
                && let Ok(data) = std::fs::read(app.dirs.config.join("agents.json"))
            {
                self.settings = serde_json::from_slice(&data).unwrap_or_default();
            }
            #[cfg(feature = "demo")]
            if live_demo() {
                self.demo_tunnel(app);
            }
        }
        let events = EVENTS.with_borrow_mut(std::mem::take);
        if locked {
            if self.panel {
                // SAFETY: AppKit main thread, close any private review.
                if !cfg!(test) {
                    unsafe { fs_agents_close() }
                }
                self.panel = false;
            }
            if self.server.is_some() {
                self.reset();
            }
            return;
        }
        // The owner already closed the panel. A status update must not show it
        // again before its close event has its turn below.
        let closed = events.iter().rposition(|v| {
            v["op"] == "close"
                && self
                    .connection
                    .as_ref()
                    .is_none_or(|p| p.id == field(v, "id"))
        });
        if closed.is_some() {
            self.panel = false;
        }
        if self.server.as_ref().is_some_and(|s| !s.alive()) {
            self.reset();
        }
        if self.settings.enabled && self.server.is_none() && !self.failed {
            self.failed = self
                .unlock_clients(app)
                .and_then(|_| self.configure(app))
                .is_err();
        }
        self.sync_tunnel(app);
        if self.save_failed.swap(false, Ordering::AcqRel) {
            self.reset();
            self.settings.enabled = false;
            self.present(
                app,
                "Could not save permissions. Check disk space before restarting.",
            );
        }
        if self
            .connection
            .as_ref()
            .is_some_and(|p| p.approval.is_closed())
        {
            self.connection = None;
            if self.panel {
                self.present(app, "The connection request expired.");
            }
        }
        while let Some(request) = self
            .server
            .as_mut()
            .and_then(|s| s.connections.try_recv().ok())
        {
            match request {
                stdio::Event::Request(p)
                    if self.connection.is_none() && !p.approval.is_closed() =>
                {
                    self.editing = None;
                    self.connection = Some(p);
                    self.present(app, "");
                    app.process_waker()
                        .wake_after(Duration::from_secs(stdio::APPROVAL_SECONDS + 1));
                }
                stdio::Event::Request(p) => {
                    let _ = p.approval.send(Err(
                        "Another approval is open in FS Whats. Finish it first and retry.",
                    ));
                }
                stdio::Event::Known(launcher, tx) if !tx.is_closed() => {
                    let existing = self
                        .settings
                        .clients
                        .iter()
                        .find(|cl| cl.launcher.as_ref() == Some(&launcher));
                    let _ = tx.send(existing.map(|cl| cl.id.clone()));
                }
                stdio::Event::Register(v, tx, launcher) if !tx.is_closed() => {
                    if self
                        .settings
                        .clients
                        .iter()
                        .any(|cl| cl.launcher.as_ref() == Some(&launcher))
                    {
                        continue;
                    }
                    let result = self.register(app, &v, launcher);
                    let status = match result {
                        Ok(id) => {
                            if tx.send(id).is_ok() {
                                "Agent connected."
                            } else {
                                if let Some(id) = self.settings.clients.last().map(|c| c.id.clone())
                                {
                                    let _ = self.revoke(app, &id);
                                }
                                "The connection request expired."
                            }
                        }
                        Err(_) => "Could not connect. Check the account and permissions.",
                    };
                    if self.panel {
                        self.present(app, status);
                    }
                }
                _ => {}
            }
        }
        #[cfg(feature = "demo")]
        if self.demo_pings.swap(0, Ordering::AcqRel) > 0 {
            self.ping(app);
        }
        for (i, v) in events.into_iter().enumerate() {
            let id = field(&v, "id");
            let mut status = "";
            match field(&v, "op") {
                "close" => {
                    if self.connection.as_ref().is_some_and(|p| p.id != id) {
                        continue;
                    }
                    if let Some(p) = self.connection.take() {
                        let _ = p.approval.send(Err(
                            "Approval window closed. Retry and select Connect in FS Whats.",
                        ));
                    }
                    self.editing = None;
                    self.panel = false;
                    continue;
                }
                "open" => self.front = true,
                "refresh" => {}
                "enable" => {
                    self.settings.enabled = v["value"] == true;
                    self.failed = (if self.settings.enabled {
                        self.unlock_clients(app)
                    } else {
                        Ok(())
                    })
                    .and_then(|_| self.configure(app))
                    .is_err();
                    if self.failed {
                        self.settings.enabled = false
                    }
                    if self.save(app).is_err() {
                        status = "Could not save settings";
                        self.settings.enabled = false;
                        self.reset();
                    }
                }
                "connect" | "deny" => {
                    if self.connection.as_ref().is_none_or(|p| p.id != id) {
                        continue;
                    }
                    if let Some(p) = self.connection.take() {
                        if v["op"] == "connect" && p.launcher == tunnel::LAUNCHER {
                            if self.register(app, &v, p.launcher.clone()).is_err() {
                                self.connection = Some(p);
                                status =
                                    "Check the permissions and accept that OpenAI processes them.";
                            } else {
                                self.tunnel_request = None;
                                self.settings.tunnel.person = None;
                                status = "ChatGPT can now use the chats you chose.";
                            }
                        } else if v["op"] == "connect" {
                            if self.parse_grants(app, &self.owner(), &v).is_err() {
                                self.connection = Some(p);
                                self.present(app, "Check the permissions and accounts first.");
                                continue;
                            }
                            status = if p.approval.send(Ok(v)).is_ok() {
                                "Approved. Waiting for the agent…"
                            } else {
                                "The agent stopped waiting. Start it again."
                            };
                        } else {
                            let _ = p.approval.send(Err("Declined in FS Whats."));
                            status = "Not connected.";
                        }
                    }
                }
                "edit" if self.connection.is_none() => {
                    if self.unlock_clients(app).is_ok() && self.editor(app, id).is_some() {
                        self.editing = Some(id.to_owned());
                    } else {
                        status = "Could not load the permissions. Check Keychain Access and the linked accounts.";
                    }
                }
                "cancel_edit" if self.editing.as_deref() == Some(id) => self.editing = None,
                "save" if self.connection.is_none() => {
                    status = match self.update_grants(app, id, &v) {
                        Ok(()) => "Permissions saved.",
                        Err(_) => "Not saved. Check the accounts and permissions.",
                    };
                }
                "revoke" => {
                    if self.revoke(app, id).is_err() {
                        status = "Check Keychain and disk permissions."
                    }
                }
                "model" => {
                    self.settings.model = Some(field(&v, "path").into());
                    if self.save(app).is_err() {
                        status = "Could not save model path."
                    }
                }
                "tunnel_save" => status = self.save_tunnel(app, &v),
                "tunnel" => {
                    self.settings.tunnel.enabled = v["value"] == true;
                    self.tunnel_failed = false;
                    if self.save(app).is_err() {
                        self.settings.tunnel.enabled = false;
                        status = "Could not save settings";
                    }
                    self.sync_tunnel(app);
                }
                "tunnel_forget" => status = self.forget_tunnel(app),
                "tunnel_check" | "reconnect" => {
                    self.tunnel_failed = false;
                    if let Some(t) = &self.tunnel {
                        t.retry();
                    }
                    // The system reports a reconnection, not the owner. It
                    // never opens the panel.
                    if v["op"] == "reconnect" && !self.panel {
                        continue;
                    }
                }
                "tunnel_access" if self.connection.is_none() => {
                    let existing = self.settings.clients.iter().find(|c| c.tunnel());
                    if let Some(id) = existing.map(|c| c.id.clone()) {
                        if self.unlock_clients(app).is_ok() && self.editor(app, &id).is_some() {
                            self.editing = Some(id);
                        } else {
                            status = "Could not load the permissions. Check Keychain Access and the linked accounts.";
                        }
                    } else {
                        let (approval, kept) = tokio::sync::oneshot::channel();
                        self.tunnel_request = Some(kept);
                        self.editing = None;
                        self.connection = Some(stdio::Prompt {
                            id: random(),
                            name: "ChatGPT".into(),
                            launcher: tunnel::LAUNCHER.into(),
                            approval,
                        });
                    }
                }
                "tunnel_ping" if events::TESTING => {
                    status = if self.ping(app) == 0 {
                        "Nothing listens to test.ping. Ask ChatGPT to subscribe first."
                    } else {
                        "Test sent."
                    };
                    self.pump(app);
                }
                "unsubscribe" => self.events.stop(id),
                "approve" | "reject" => self.resolve(app, id, v["op"] == "approve"),
                _ => continue,
            }
            if closed.is_none_or(|at| i > at) {
                self.present(app, status)
            }
        }
    }
    /// Runs the tunnel exactly while the owner has it on, configured and
    /// authorized, and MCP itself is available.
    fn sync_tunnel(&mut self, app: &App) {
        if self.tunnel.as_ref().is_some_and(|t| !t.alive()) {
            self.tunnel = None;
            self.events.suspend();
        }
        let config = &self.settings.tunnel;
        let owner = self.settings.clients.iter().find(|c| c.tunnel());
        let wanted = config.enabled
            && config.keyed
            && !proxied()
            && !self.tunnel_failed
            && self.server.is_some();
        let Some(id) = owner.filter(|_| wanted).map(|c| c.id.clone()) else {
            if self.tunnel.take().is_some() {
                self.events.suspend();
            }
            watch(false);
            return;
        };
        watch(true);
        if self.tunnel.is_none() {
            match self.start_tunnel(app, id) {
                Ok(tunnel) => self.tunnel = Some(tunnel),
                Err(_) => self.tunnel_failed = true,
            }
        }
        let changed = std::mem::take(&mut self.events.changed);
        let Some(t) = &mut self.tunnel else { return };
        let person = t.person();
        let state = (t.phase().0, t.used().0 > 0);
        let news = t.shown.replace(state) != Some(state) || changed;
        if person != self.settings.tunnel.person {
            // Whoever comes first after the approval keeps the tunnel.
            self.settings.tunnel.person = person;
            let _ = self.save(app);
        }
        if news && self.panel && self.connection.is_none() && self.editing.is_none() {
            self.present(app, "");
        }
    }
    fn start_tunnel(&mut self, app: &App, client: String) -> anyhow::Result<tunnel::Tunnel> {
        self.unlock_clients(app)?;
        self.events.load(app)?;
        let key = match &self.demo_key {
            Some(key) => key.clone(),
            None => String::from_utf8(access::keychain(key_name(app, "tunnel"))?.get_secret()?)?,
        };
        let server = self.server.as_ref().ok_or_else(|| anyhow::anyhow!("off"))?;
        tunnel::Tunnel::start(
            &server.runtime,
            server.endpoint.clone(),
            self::client(&self.settings, &client).ok_or_else(|| anyhow::anyhow!("revoked"))?,
            &self.settings.tunnel,
            key.trim(),
            &control_plane(),
            app.process_waker(),
        )
    }
    fn save_tunnel(&mut self, app: &App, v: &Value) -> &'static str {
        let mut config = self.settings.tunnel.clone();
        config.id = field(v, "tunnel").trim().to_owned();
        if !tunnel::valid_id(&config.id) {
            return "That tunnel ID is not valid. Copy all of it from OpenAI Platform.";
        }
        let key = field(v, "key").trim();
        if !key.is_empty() {
            if key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
                return "That API key is not valid.";
            }
            if demo(app) && !live_demo() {
                self.demo_key = Some(key.to_owned());
            } else if access::keychain(key_name(app, "tunnel"))
                .and_then(|e| e.set_secret(key.as_bytes()))
                .is_err()
            {
                return "Could not save the key in your Keychain.";
            }
            config.keyed = true;
        }
        self.settings.tunnel = config;
        self.tunnel = None;
        self.tunnel_failed = false;
        self.events.suspend();
        if self.save(app).is_err() {
            return "Could not save settings";
        }
        "Saved."
    }
    /// Disconnects ChatGPT and leaves nothing of the connection on this Mac.
    pub(super) fn forget_tunnel(&mut self, app: &App) -> &'static str {
        self.tunnel = None;
        self.tunnel_failed = false;
        self.demo_key = None;
        let ours = self.settings.clients.iter().filter(|c| c.tunnel());
        for id in ours.map(|c| c.id.clone()).collect::<Vec<_>>() {
            if self.revoke(app, &id).is_err() {
                return "Could not remove ChatGPT's permissions.";
            }
        }
        let mut gone = true;
        if keeps(app) {
            for name in ["tunnel", "events"] {
                let deleted =
                    access::keychain(key_name(app, name)).and_then(|e| e.delete_credential());
                gone &= matches!(deleted, Ok(()) | Err(keyring_core::Error::NoEntry));
            }
            events::Events::erase(app);
        }
        self.events = events::Events::default();
        self.settings.tunnel = tunnel::Config::default();
        if self.save(app).is_err() {
            return "Could not save settings";
        }
        if gone {
            "ChatGPT disconnected. The key and alerts were deleted."
        } else {
            "ChatGPT disconnected, but the key could not be deleted. Delete it in Keychain Access."
        }
    }
    pub(super) fn resolve(&mut self, app: &App, id: &str, approved: bool) {
        let Some(p) = self
            .proposals
            .iter_mut()
            .find(|p| p.id == id && p.status == "pending")
        else {
            return;
        };
        if Instant::now() >= p.deadline || !p.valid(&self.settings, app) {
            p.status = "expired";
        } else if !approved {
            p.status = "rejected";
        } else {
            let cl = client(&self.settings, &p.client).unwrap();
            let a = account(app, cl, &p.account).unwrap();
            let c = target(a, cl, &p.account, &p.chat, "contacts.block").unwrap();
            let blocked = p.tool == "propose_block_contact";
            if !a.blocklist.editable() || a.blocklist.failed {
                a.backend.send(Command::FetchBlocklist);
                if self.panel {
                    self.present(app, "Updating blocked contacts. Review the request again.");
                }
                return;
            }
            if a.blocklist.contains(&c.id) == blocked {
                p.status = "unchanged";
            } else {
                p.status = "queued";
                a.backend.send(Command::SetBlocked {
                    chat: c.id.clone(),
                    blocked,
                });
            }
        }
    }
    pub(super) fn present(&mut self, app: &App, status: &str) {
        if self.ui_key.is_empty() {
            self.ui_key = random()
        }
        self.panel = true;
        let owner = self.owner();
        let accounts:Vec<_>=app.accounts.iter().filter_map(|a|{
            let id=owner.account(a)?;
            let chats:Vec<_>=a.chats.iter().filter(|c|!c.locked).map(|c|json!({"id":owner.chat(&id,c),"name":c.name,"phone":c.phone()})).collect();
            Some(json!({"id":id,"name":a.me_name,"phone":a.me.as_deref().and_then(crate::model::phone_of),"chats":chats}))
        }).collect();
        let clients: Vec<_> = self
            .settings
            .clients
            .iter()
            .map(|c| {
                let mut listening = 0;
                let mut last_poll = None;
                let mut monitored = 0;
                for grant in c.scopes.iter().filter(|g| g.caps.contains("monitor")) {
                    monitored += 1;
                    let Some(stream) = self.streams.get(&(c.id.clone(), grant.account.clone()))
                    else {
                        continue;
                    };
                    if self.server.as_ref().is_some_and(|s|s.push.subscribed(&c.id,None,&grant.account)) {
                        listening += 1;
                    }
                    last_poll = last_poll.max(stream.last_poll);
                }
                json!({"id":c.id,"name":c.name,"retired":c.launcher.is_none(),"tunnel":c.tunnel(),"events":self.events.count(&c.id),"remote":c.remote,"accounts":c.scopes.len(),
                    "listening":listening,"monitored":monitored,
                    "lastPoll":last_poll.map(|t|t.elapsed().as_secs())})
            })
            .collect();
        let pending:Vec<_>=self.proposals.iter().filter(|p|p.status=="pending").filter_map(|p|{
            let cl=client(&self.settings,&p.client)?;
            let a=account(app,cl,&p.account)?;
            let c=target(a,cl,&p.account,&p.chat,tools::cap(&p.tool)?)?;
            Some(json!({"id":p.id,"agent":cl.name,"account":a.me_name,"number":a.me.as_deref().and_then(crate::model::phone_of),"target":c.name,"phone":c.phone(),"tool":p.tool}))
        }).collect();
        send(
            json!({"tunnel":self.tunnel_summary(app),"editor":self.editing.as_deref().and_then(|id|self.editor(app,id)),"clients":clients,"accounts":accounts,"capabilities":tools::CAPS,
            "running":self.server.is_some(),"model":self.settings.model.as_ref().and_then(|m|m.file_name()?.to_str()),
            "error":if self.failed{"Could not open the Keychain or start agent access."}else{status},
            "connection":self.connection.as_ref().map(|p|json!({"id":p.id,"name":p.name,"launcher":p.launcher,"tunnel":p.launcher==tunnel::LAUNCHER})),
            "front":std::mem::take(&mut self.front),"pending":pending,"demo":demo(app)}),
        );
    }
    fn tunnel_summary(&self, app: &App) -> Value {
        let config = &self.settings.tunnel;
        let owner = self.settings.clients.iter().find(|c| c.tunnel());
        let (phase, detail) = match &self.tunnel {
            Some(t) => {
                let (phase, detail) = t.phase();
                (phase.name(), detail)
            }
            None if self.tunnel_failed => ("failed", None),
            None if config.enabled && proxied() => ("proxy", None),
            None => ("off", None),
        };
        let mut summary = self.events.summary(&self.settings, app);
        summary["enabled"] = json!(config.enabled);
        summary["id"] = json!(config.id);
        summary["keyed"] = json!(config.keyed);
        summary["testing"] = json!(events::TESTING);
        let used = self.tunnel.as_ref().map(tunnel::Tunnel::used);
        summary["used"] = json!(used.map(|u| u.0).filter(|at| *at > 0));
        summary["stranger"] = json!(used.is_some_and(|u| u.1 > 0));
        summary["authorized"] = json!(owner.is_some());
        summary["announces"] =
            json!(owner.is_some_and(|c| c.scopes.iter().any(|g| g.caps.contains(tools::EVENTS))));
        summary["phase"] = json!(phase);
        summary["detail"] = json!(detail);
        summary
    }
    /// Grants the sample chats to the tunnel and watches a folder for orders:
    /// a file named `ping`, or `message-<n>` holding the text that arrives in
    /// sample chat n.
    #[cfg(feature = "demo")]
    fn demo_tunnel(&mut self, app: &App) {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let keyed = access::keychain(key_name(app, "tunnel")).is_ok_and(|e| e.get_secret().is_ok());
        // The same between runs, so that references and subscriptions survive.
        let secret = access::keychain(key_name(app, "client"))
            .ok()
            .and_then(|entry| {
                let kept = entry
                    .get_secret()
                    .ok()
                    .and_then(|s| String::from_utf8(s).ok());
                kept.or_else(|| {
                    let new = random();
                    entry.set_secret(new.as_bytes()).ok().map(|()| new)
                })
            });
        self.settings.enabled = true;
        self.settings.tunnel = tunnel::Config {
            enabled: true,
            id: var("FS_WHATS_DEMO_TUNNEL"),
            keyed,
            person: None,
        };
        let mut cl = Client {
            id: "demo-tunnel".into(),
            name: "ChatGPT".into(),
            remote: true,
            launcher: Some(tunnel::LAUNCHER.into()),
            scopes: vec![],
            secret: secret.unwrap_or_else(random),
        };
        for a in &app.accounts {
            let Some(account) = cl.account(a) else {
                continue;
            };
            cl.scopes.push(Grant {
                account,
                chats: Default::default(),
                excluded: Some(Default::default()),
                phone_hints: HashMap::new(),
                files: vec![],
                caps: ["discover", "read", "search", "monitor", tools::EVENTS]
                    .map(str::to_owned)
                    .into(),
            });
        }
        self.settings.clients.push(cl);
        let folder = std::path::PathBuf::from(var("FS_WHATS_DEMO_ORDERS"));
        if folder.as_os_str().is_empty() {
            return;
        }
        let (pings, wake) = (self.demo_pings.clone(), app.process_waker());
        let events = app.backend.demo_sender();
        let chats: Vec<_> = app.chats.iter().map(|c| c.id.clone()).collect();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(20));
                for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
                    if name.starts_with('.') || std::fs::remove_file(entry.path()).is_err() {
                        continue;
                    }
                    let chat = name
                        .strip_prefix("message-")
                        .and_then(|n| chats.get(n.split('-').next()?.parse::<usize>().ok()?));
                    if name == "ping" {
                        pings.fetch_add(1, Ordering::AcqRel);
                    } else if let (Some(chat), Some(events)) = (chat, &events) {
                        let message = crate::demo::arriving(chat, &text);
                        for event in crate::demo::arrival(message) {
                            let _ = events.send(event);
                        }
                    }
                    wake.wake();
                }
            }
        });
    }
    #[cfg(any(test, feature = "demo"))]
    pub(super) fn demo_job(&mut self, a: &Account, job: Job) -> Result<(), &'static str> {
        let key = a.id.as_str().to_owned();
        if !self.demo_db.contains_key(&key) {
            let db = crate::archive::Archive::demo_with_labels(&a.labels).map_err(|_| DENIED)?;
            for c in &a.chats {
                db.upsert_chat(c).map_err(|_| DENIED)?;
                db.set_chat_labels(&c.id, &c.labels).map_err(|_| DENIED)?;
            }
            for conv in a.conversations.values() {
                for m in &conv.messages {
                    db.insert_message(m, None).map_err(|_| DENIED)?;
                }
            }
            self.demo_db.insert(key.clone(), db);
        }
        // A message that arrived since is read like any other.
        let db = &self.demo_db[&key];
        for m in a.conversations.values().flat_map(|c| &c.messages) {
            if db.message(&m.chat, &m.id).ok().flatten().is_none() {
                db.insert_message(m, None).map_err(|_| DENIED)?;
            }
        }
        job.run(db, true);
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn owner_event(value: Value) {
    EVENTS.with_borrow_mut(|q| q.push(value));
}
