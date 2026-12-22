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
        .is_some_and(|c| self.tool != "propose_reply" || c.can_send())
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
            remote: false,
            secret: self.ui_key.clone(),
            scopes: vec![],
        }
    }
    pub(super) fn register(&mut self, app: &App, v: &Value) -> anyhow::Result<String> {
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
            remote: v["remote"] == true,
            scopes: vec![],
        };
        let owner = self.owner();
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
            };
            let raw = value["chats"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("missing chats"))?;
            let ids: std::collections::HashSet<_> = raw.iter().filter_map(Value::as_str).collect();
            anyhow::ensure!(
                ids.len() == raw.len() && !cl.scopes.iter().any(|g| g.account == acct),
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
            cl.scopes.push(grant);
        }
        anyhow::ensure!(!cl.scopes.is_empty(), "empty");
        if !demo(app) {
            cl.entry()?.set_secret(cl.secret.as_bytes())?;
        }
        let token = cl.token();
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
    pub(super) fn revoke(&mut self, app: &App, id: &str) -> anyhow::Result<()> {
        let Some(i) = self.settings.clients.iter().position(|c| c.id == id) else {
            return Ok(());
        };
        let old = self.settings.clients.remove(i);
        self.pending.retain(|p| p.call.client != id);
        self.streams.retain(|(key, _), _| key != id);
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
                    self.connection = Some(p);
                    self.present(app, None, "");
                    app.process_waker().wake_after(Duration::from_secs(121));
                }
                oauth::Event::Exchange(v, tx) if !tx.is_closed() => {
                    let result = self.register(app, &v);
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
                    self.connection = None;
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
                    if let Some(p) = self.connection.take()
                        && v["op"] == "connect"
                    {
                        let _ = p.approval.send(v);
                        status = "Esperando al cliente…";
                    }
                }
                "add" if self.connection.is_none() => match self.register(app, &v) {
                    Ok(t) => token = Some(t),
                    Err(_) => {
                        status =
                            "Revisa la selección de chats, los permisos y el acceso al Llavero."
                    }
                },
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
        } else if p.tool == "propose_reply" {
            let cl = client(&self.settings, &p.client).unwrap();
            let a = account(app, cl, &p.account).unwrap();
            let c = target(a, cl, &p.account, &p.chat, "draft").unwrap();
            p.status = "queued";
            a.backend.send(Command::SendText {
                chat: c.id.clone(),
                text: field(&p.args, "text").into(),
                quoting: None,
                mentions: vec![],
                preview: None,
            });
        }
        p.args = Value::Null;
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
            .map(|c| json!({"id":c.id,"name":c.name,"remote":c.remote,"accounts":c.scopes.len()}))
            .collect();
        let pending:Vec<_>=self.proposals.iter().filter(|p|p.status=="pending").filter_map(|p|{
            let cl=client(&self.settings,&p.client)?;
            let a=account(app,cl,&p.account)?;
            let c=target(a,cl,&p.account,&p.chat,tools::cap(&p.tool)?)?;
            Some(json!({"id":p.id,"agent":cl.name,"account":a.me_name,"number":a.me.as_deref().and_then(crate::model::phone_of),"target":c.name,"phone":c.phone(),"args":p.args,"tool":p.tool}))
        }).collect();
        send(
            json!({"clients":clients,"accounts":accounts,"capabilities":tools::CAPS,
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
