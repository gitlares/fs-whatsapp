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
fn send(v: Value) {
    if cfg!(test) {
        return;
    }
    let Ok(data) = CString::new(v.to_string()) else {
        return;
    };
    // SAFETY: only called on the main thread. Swift copies the JSON immediately.
    unsafe { fs_agents_panel(data.as_ptr(), event) }
}
fn demo(app: &App) -> bool {
    app.accounts.iter().all(|a| a.backend.runtime().is_none())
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
        self.server = Some(http::Server::start(
            &handle.ok_or_else(|| anyhow::anyhow!("offline"))?,
            &self.settings.clients,
            app.process_waker(),
            if demo(app) { 0 } else { PORT },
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
    pub(super) fn register(&mut self, app: &App, v: &Value) -> anyhow::Result<String> {
        self.register_client(app, v, None)
    }
    fn register_client(
        &mut self,
        app: &App,
        v: &Value,
        launcher: Option<String>,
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
            launcher,
            remote: v["remote"] == true,
            scopes: vec![],
        };
        cl.scopes = self.parse_grants(app, &cl, v)?;
        if !demo(app) {
            cl.entry()?.set_secret(cl.secret.as_bytes())?;
        }
        let token = if cl.launcher.is_some() {
            cl.id.clone()
        } else {
            cl.token()
        };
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
        Ok(token)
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
                if tools::CAPS.contains(&cap) {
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
            grants.push(json!({"account":acct,"future":grant.excluded.is_some(),"caps":grant.caps,"chats":chats,"numbers":numbers}));
        }
        Some(json!({"id":id, "name":cl.name,"remote":cl.remote,"grants":grants}))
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
        self.streams.retain(|(key, _), _| key != id);
        if let Some(s) = &self.server {
            s.push.close(id);
        }
        self.proposals.retain(|p| p.client != id);
        Ok(())
    }
    pub(super) fn revoke(&mut self, app: &App, id: &str) -> anyhow::Result<()> {
        let Some(i) = self.settings.clients.iter().position(|c| c.id == id) else {
            return Ok(());
        };
        let old = self.settings.clients.remove(i);
        self.pending.retain(|p| p.call.client != id);
        self.streams.retain(|(key, _), _| key != id);
        if let Some(s) = &self.server {
            s.push.close(id);
        }
        self.proposals.retain(|p| p.client != id);
        self.handles.clear();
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
        if self.server.as_ref().is_some_and(|s| !s.alive()) {
            self.reset();
        }
        if self.settings.enabled && self.server.is_none() && !self.failed {
            self.failed = self
                .unlock_clients(app)
                .and_then(|_| self.configure(app))
                .is_err();
        }
        if self.save_failed.swap(false, Ordering::AcqRel) {
            self.reset();
            self.settings.enabled = false;
            self.present(
                app,
                None,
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
                self.present(app, None, "La solicitud de conexión caducó.");
            }
        }
        while let Some(request) = self
            .server
            .as_mut()
            .and_then(|s| s.connections.try_recv().ok())
        {
            match request {
                oauth::Event::Request(p)
                    if self.connection.is_none() && !p.approval.is_closed() =>
                {
                    self.editing = None;
                    self.connection = Some(p);
                    self.present(app, None, "");
                    app.process_waker()
                        .wake_after(Duration::from_secs(oauth::APPROVAL_SECONDS + 1));
                }
                oauth::Event::Request(p) => {
                    let _ = p.approval.send(Err(
                        "Another approval is open in FS Whats. Finish it first and retry.",
                    ));
                }
                oauth::Event::Local(launcher, tx) if !tx.is_closed() => {
                    let existing = self
                        .settings
                        .clients
                        .iter()
                        .find(|cl| cl.launcher.as_ref() == Some(&launcher));
                    let _ = tx.send(existing.map(|cl| cl.id.clone()));
                }
                oauth::Event::Exchange(v, tx, launcher) if !tx.is_closed() => {
                    if launcher.is_some()
                        && self
                            .settings
                            .clients
                            .iter()
                            .any(|cl| cl.launcher == launcher)
                    {
                        continue;
                    }
                    let result = self.register_client(app, &v, launcher);
                    let status = match result {
                        Ok(token) => {
                            if tx.send(token).is_ok() {
                                "Agente conectado."
                            } else {
                                if let Some(id) = self.settings.clients.last().map(|c| c.id.clone())
                                {
                                    let _ = self.revoke(app, &id);
                                }
                                "La conexión caducó."
                            }
                        }
                        Err(_) => "No se pudo conectar. Revisa la cuenta y los permisos.",
                    };
                    if self.panel {
                        self.present(app, None, status);
                    }
                }
                _ => {}
            }
        }
        for v in events {
            let id = field(&v, "id");
            let mut token = None;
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
                "open" => {}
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
                        if v["op"] == "connect" {
                            if self.parse_grants(app, &self.owner(), &v).is_err() {
                                self.connection = Some(p);
                                self.present(
                                    app,
                                    None,
                                    "Revisa los permisos y las cuentas antes de conectar.",
                                );
                                continue;
                            }
                            status = if p.approval.send(Ok(v)).is_ok() {
                                "Autorizado. Esperando a que el agente complete la conexión…"
                            } else {
                                "El agente dejó de esperar. Vuelve a iniciar la conexión desde el agente."
                            };
                        } else {
                            let _ = p.approval.send(Err("Declined in FS Whats."));
                            status = "Conexión denegada.";
                        }
                    }
                }
                "edit" if self.connection.is_none() => {
                    if self.unlock_clients(app).is_ok() && self.editor(app, id).is_some() {
                        self.editing = Some(id.to_owned());
                    } else {
                        status = "No se pudieron cargar los permisos. Comprueba el Llavero y las cuentas vinculadas.";
                    }
                }
                "cancel_edit" if self.editing.as_deref() == Some(id) => self.editing = None,
                "save" if self.connection.is_none() => {
                    status = match self.update_grants(app, id, &v) {
                        Ok(()) => "Permisos guardados. La conexión sigue activa.",
                        Err(_) => "No se guardaron los cambios. Revisa las cuentas y los permisos.",
                    };
                }
                "add" if self.connection.is_none() && self.editing.is_none() => {
                    match self.register(app, &v) {
                        Ok(t) => token = Some(t),
                        Err(_) => {
                            status =
                                "Revisa la selección de chats, los permisos y el acceso al Llavero."
                        }
                    }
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
                "approve" | "reject" => self.resolve(app, id, v["op"] == "approve"),
                _ => continue,
            }
            self.present(app, token, status)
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
                    self.present(
                        app,
                        None,
                        "Actualizando los contactos bloqueados. Vuelve a revisar la solicitud.",
                    );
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
    pub(super) fn present(&mut self, app: &App, token: Option<String>, status: &str) {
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
                let push = self
                    .server
                    .as_ref()
                    .is_some_and(|s| s.push.connected(&c.id));
                let mut listening = 0;
                let mut last_poll = None;
                let mut monitored = 0;
                for grant in c.scopes.iter().filter(|g| g.caps.contains("monitor")) {
                    monitored += 1;
                    let Some(stream) = self.streams.get(&(c.id.clone(), grant.account.clone()))
                    else {
                        continue;
                    };
                    if push && stream.subscribed {
                        listening += 1;
                    }
                    last_poll = last_poll.max(stream.last_poll);
                }
                json!({"id":c.id,"name":c.name,"remote":c.remote,"accounts":c.scopes.len(),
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
            json!({"editor":self.editing.as_deref().and_then(|id|self.editor(app,id)),"clients":clients,"accounts":accounts,"capabilities":tools::CAPS,
            "port":self.server.as_ref().map(|s|s.port),"token":token,"model":self.settings.model.as_ref().and_then(|m|m.file_name()?.to_str()),
            "error":if self.failed{"Could not open Keychain or bind the MCP port."}else{status},
            "connection":self.connection.as_ref().map(|p|json!({"id":p.id,"name":p.name,"redirect":p.redirect})),
            "pending":pending,"demo":demo(app)}),
        );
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
        job.run(&self.demo_db[&key], true);
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn owner_event(value: Value) {
    EVENTS.with_borrow_mut(|q| q.push(value));
}
