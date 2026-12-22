//! MCP Events for the tunnel: subscriptions to `message.created` and the
//! bounded queue of webhooks they produce. Everything here lives on the main
//! thread, which alone resolves grants. A delivery task gets a destination,
//! keys and a finished body, never an account.
use super::*;
use crate::model::Message;
use ring::{aead, rand::SecureRandom};
use serde::{Deserialize, Serialize};
use tokio::task::AbortHandle;
use tools::EVENTS;
use webhook::Failure;

const NAME: &str = "message.created";
/// Fired by hand to try the whole path without any message. Shipped builds do
/// not offer it.
const PING: &str = "test.ping";
pub(super) const TESTING: bool = cfg!(any(test, feature = "demo"));
const SUBSCRIPTIONS: usize = 32;
const QUEUE: usize = 512;
const REFERENCES: usize = 1024;
const CONCURRENT: usize = 4;
const ATTEMPTS: u32 = 10;
/// News older than this wakes nobody, whether it waited here or arrived late.
const STALE: i64 = 3600;
const DAY: i64 = 86400;
const LIFETIME: i64 = 7 * DAY;
const SHORTEST: i64 = 300;
/// How long a replaced secret keeps signing beside the new one.
const ROTATION: i64 = 600;
const VERIFIED: i64 = 3600;

#[derive(Serialize, Deserialize, Default)]
struct Store {
    subscriptions: Vec<Subscription>,
    queue: VecDeque<Delivery>,
    /// Handles of announced messages, so they resolve after a restart.
    references: VecDeque<(String, String)>,
    /// Subscriptions the owner stopped, until they would have expired. Their
    /// client would otherwise renew them by itself.
    stopped: Vec<(String, i64)>,
    last: Option<i64>,
    dropped: u64,
}
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
struct Filter {
    account: Option<String>,
    chat: Option<String>,
    chat_type: Option<String>,
    #[serde(default)]
    mentions: bool,
}
#[derive(Serialize, Deserialize)]
struct Subscription {
    id: String,
    client: String,
    name: String,
    url: String,
    secret: String,
    /// The secret before this one and until when it also signs.
    old: Option<(String, i64)>,
    filter: Filter,
    expires: i64,
}
#[derive(Serialize, Deserialize)]
struct Delivery {
    id: String,
    subscription: String,
    account: String,
    chat: String,
    message: String,
    /// When the message was sent.
    at: i64,
    queued: i64,
    attempts: u32,
    /// When to try next, in Unix milliseconds.
    due: i64,
}
type Outcome = (String, Result<(), Failure>);
#[derive(Default)]
pub(super) struct Events {
    store: Store,
    loaded: bool,
    dirty: bool,
    key: Option<[u8; 32]>,
    pub(super) http: Option<reqwest::Client>,
    flying: HashMap<String, AbortHandle>,
    results: Option<(mpsc::Sender<Outcome>, mpsc::Receiver<Outcome>)>,
    /// Callbacks that answered a challenge, by client and address.
    verified: HashMap<(String, String), i64>,
    challenges: VecDeque<i64>,
    error: Option<&'static str>,
    pub changed: bool,
}

fn millis() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
fn iso(seconds: i64) -> Option<String> {
    Some(jiff::Timestamp::from_second(seconds).ok()?.to_string())
}
fn failed(code: i32, message: &str, data: Value) -> Value {
    json!({"error":{"code":code,"message":message,"data":data}})
}
fn invalid(field: &str) -> Value {
    failed(-32602, "Invalid params", json!({"field":field}))
}
fn forbidden() -> Value {
    failed(-32012, "Forbidden", Value::Null)
}
fn callback_error(reason: &str) -> Value {
    failed(-32015, "CallbackEndpointError", json!({"reason":reason}))
}
fn kind(chat: &Chat) -> &'static str {
    match chat.kind {
        ChatKind::Direct => "direct",
        ChatKind::Group => "group",
        ChatKind::Broadcast => "channel",
    }
}
/// Doubles from two seconds up to five minutes, and spreads retries out.
fn backoff(attempts: u32) -> i64 {
    let full = (2000i64 << attempts.saturating_sub(1).min(8)).min(300_000);
    let mut byte = [0];
    let _ = ring::rand::SystemRandom::new().fill(&mut byte);
    full / 2 + full / 2 * i64::from(byte[0]) / 255
}

impl Filter {
    fn parse(args: &Value) -> Result<Self, Value> {
        let mut filter = Self::default();
        let empty = serde_json::Map::new();
        let args = match args {
            Value::Null => &empty,
            Value::Object(map) => map,
            _ => return Err(invalid("arguments")),
        };
        for (key, value) in args {
            if key == "mentions_only" {
                filter.mentions = value.as_bool().ok_or_else(|| invalid(key))?;
                continue;
            }
            let text = value
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 100)
                .ok_or_else(|| invalid(key))?;
            let slot = match key.as_str() {
                "account" => &mut filter.account,
                "chat" => &mut filter.chat,
                "chat_type" if matches!(text, "direct" | "group" | "channel") => {
                    &mut filter.chat_type
                }
                _ => return Err(invalid("arguments")),
            };
            *slot = Some(text.to_owned());
        }
        Ok(filter)
    }
    /// The same text however the caller ordered its arguments.
    fn canonical(&self) -> String {
        json!([self.account, self.chat, self.chat_type, self.mentions]).to_string()
    }
    fn matches(&self, account: &str, chat: &str, kind: &str) -> bool {
        let fits = |wanted: &Option<String>, value| wanted.as_deref().is_none_or(|w| w == value);
        fits(&self.account, account) && fits(&self.chat, chat) && fits(&self.chat_type, kind)
    }
    /// Whether the client's grants still cover something this asks for.
    fn permitted(&self, app: &App, cl: &Client) -> bool {
        app.accounts.iter().any(|a| {
            let Some(acct) = cl.account(a) else {
                return false;
            };
            if self.account.as_ref().is_some_and(|id| *id != acct) {
                return false;
            }
            match &self.chat {
                Some(chat) => target(a, cl, &acct, chat, EVENTS).is_some(),
                None => cl.scopes.iter().any(|g| {
                    g.account == acct
                        && g.caps.contains(EVENTS)
                        && (g.excluded.is_some() || !g.chats.is_empty())
                }),
            }
        })
    }
}

impl Events {
    fn removed(&mut self, keep: impl Fn(&Subscription) -> bool) {
        let before = self.store.subscriptions.len();
        self.store.subscriptions.retain(keep);
        if self.store.subscriptions.len() == before {
            return;
        }
        let ids: Vec<_> = self.store.subscriptions.iter().map(|s| &s.id).collect();
        self.store
            .queue
            .retain(|d| ids.iter().any(|id| **id == d.subscription));
        self.land();
        self.dirty = true;
        self.changed = true;
    }
    /// Stops the deliveries under way whose event is no longer queued.
    fn land(&mut self) {
        let queue = &self.store.queue;
        self.flying.retain(|id, task| {
            let keep = queue.iter().any(|d| d.id == *id);
            if !keep {
                task.abort();
            }
            keep
        });
    }
    /// The app locked or the tunnel stopped. Nothing leaves until it returns.
    pub fn suspend(&mut self) {
        for (_, task) in self.flying.drain() {
            task.abort();
        }
        self.results = None;
        self.verified.clear();
    }
    pub fn revoke(&mut self, client: &str) {
        self.removed(|s| s.client != client);
        self.verified.retain(|(id, _), _| id != client);
    }
    pub fn cancel(&mut self, id: &str) {
        self.removed(|s| s.id != id);
    }
    pub fn stop(&mut self, id: &str) {
        let now = crate::util::now();
        let stopped = &mut self.store.stopped;
        stopped.retain(|(_, until)| *until > now);
        if let Some(s) = self.store.subscriptions.iter().find(|s| s.id == id) {
            stopped.push((s.id.clone(), s.expires));
        }
        self.cancel(id);
    }
    pub fn count(&self, client: &str) -> usize {
        let subscriptions = self.store.subscriptions.iter();
        subscriptions.filter(|s| s.client == client).count()
    }
    pub fn message(&self, handle: &str) -> Option<&(String, String)> {
        let mut references = self.store.references.iter().rev();
        references.find(|(key, _)| key == handle)
    }

    pub fn seal(&self, key: &[u8; 32]) -> Option<Vec<u8>> {
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).ok()?);
        let mut nonce = [0; 12];
        ring::rand::SystemRandom::new().fill(&mut nonce).ok()?;
        let mut data = serde_json::to_vec(&self.store).ok()?;
        key.seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(b"fs-whats-events-1"),
            &mut data,
        )
        .ok()?;
        Some([&nonce[..], &data].concat())
    }
    pub fn unseal(&mut self, key: &[u8; 32], sealed: &[u8]) -> Option<()> {
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).ok()?);
        let (nonce, data) = sealed.split_at_checked(12)?;
        let mut data = data.to_vec();
        let data = key
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(nonce).ok()?,
                aead::Aad::from(b"fs-whats-events-1"),
                &mut data,
            )
            .ok()?;
        self.store = serde_json::from_slice(data).ok()?;
        self.loaded = true;
        Some(())
    }
    /// Reads what an earlier run left. The key never leaves the Keychain, so
    /// callbacks and secrets are unreadable in the file itself.
    pub fn load(&mut self, app: &App) -> anyhow::Result<()> {
        if std::mem::replace(&mut self.loaded, true) || !native::keeps(app) {
            return Ok(());
        }
        let entry = access::keychain(native::key_name(app, "events"))?;
        let stored = match entry.get_secret() {
            Ok(key) => Some(key),
            Err(keyring_core::Error::NoEntry) => None,
            Err(error) => {
                self.loaded = false;
                return Err(error.into());
            }
        };
        let key: [u8; 32] = match stored.and_then(|k| k.try_into().ok()) {
            Some(key) => key,
            None => {
                let mut key = [0; 32];
                ring::rand::SystemRandom::new()
                    .fill(&mut key)
                    .map_err(|_| anyhow::anyhow!("system randomness"))?;
                entry.set_secret(&key)?;
                key
            }
        };
        self.key = Some(key);
        if let Ok(sealed) = std::fs::read(Self::file(app)) {
            let _ = self.unseal(&key, &sealed);
        }
        Ok(())
    }
    fn file(app: &App) -> std::path::PathBuf {
        #[cfg(feature = "demo")]
        if let Some(folder) = std::env::var_os("FS_WHATS_DEMO_STATE") {
            return std::path::PathBuf::from(folder).join("agent-events");
        }
        app.dirs.state.join("agent-events")
    }
    pub fn erase(app: &App) {
        app.files.flush(Duration::from_secs(2));
        let _ = std::fs::remove_file(Self::file(app));
    }
    fn save(&mut self, app: &App) {
        if !std::mem::take(&mut self.dirty) || !native::keeps(app) {
            return;
        }
        if let Some(sealed) = self.key.as_ref().and_then(|key| self.seal(key)) {
            app.files.write_or(
                &Self::file(app),
                sealed,
                fastframe_file::Access::Private,
                || log::warn!("could not save agent events"),
            );
        }
    }

    pub fn summary(&self, settings: &Settings, app: &App) -> Value {
        let subscriptions: Vec<_> = self
            .store
            .subscriptions
            .iter()
            .map(|s| {
                let chat = s.filter.chat.as_ref().and_then(|chat| {
                    let cl = client(settings, &s.client)?;
                    app.accounts.iter().find_map(|a| {
                        let acct = cl.account(a)?;
                        Some(target(a, cl, &acct, chat, EVENTS)?.name.clone())
                    })
                });
                let account = s.filter.account.as_ref().and_then(|id| {
                    let cl = client(settings, &s.client)?;
                    account(app, cl, id)?.me_name.clone()
                });
                let pending = self.store.queue.iter();
                json!({"id":s.id,"test":s.name==PING,"chat":chat,"account":account,"type":s.filter.chat_type,"mentions":s.filter.mentions,
                    "expires":s.expires,
                    "pending":pending.filter(|d|d.subscription==s.id).count()})
            })
            .collect();
        json!({"subscriptions":subscriptions,"pending":self.store.queue.len(),
            "last":self.store.last,"dropped":self.store.dropped,"error":self.error})
    }
}

impl State {
    /// Queues one event per matching subscription for a new incoming message.
    pub(super) fn announce(&mut self, a: &Account, c: &Chat, message: &Message) {
        let now = crate::util::now();
        if self.tunnel.is_none() || message.from_me || now - message.timestamp > STALE {
            return;
        }
        let ours: Vec<_> = [a.me.as_deref(), a.me_lid.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let named = message
            .mentions
            .iter()
            .any(|m| crate::mentions::names_us(m, &ours))
            || (message.quoted.as_ref()).is_some_and(|q| ours.contains(&q.sender.as_str()));
        let events = &mut self.events;
        // A message already announced is a duplicate. One message may still
        // match several subscriptions, so new handles are filed afterwards.
        let mut fresh = Vec::new();
        for s in &events.store.subscriptions {
            let Some(cl) = client(&self.settings, &s.client) else {
                continue;
            };
            let Some(acct) = cl.account(a) else { continue };
            let chat = cl.chat(&acct, c);
            if s.expires <= now
                || s.name != NAME
                || c.locked
                || (s.filter.mentions && !named)
                || !s.filter.matches(&acct, &chat, kind(c))
                || !cl.allows(&acct, &chat, EVENTS)
            {
                continue;
            }
            let handle = cl.handle(&["message", &acct, &chat, &message.id]);
            // The same message always makes the same event.
            let id = format!("evt_{}", &cl.handle(&["event", &s.id, &handle])[..40]);
            let mut references = events.store.references.iter();
            if references.any(|(key, _)| *key == handle) {
                continue;
            }
            if !fresh.iter().any(|(key, _)| *key == handle) {
                fresh.push((handle.clone(), message.id.clone()));
            }
            events.store.queue.push_back(Delivery {
                id,
                subscription: s.id.clone(),
                account: acct,
                chat,
                message: handle,
                at: message.timestamp,
                queued: now,
                attempts: 0,
                due: 0,
            });
            events.dirty = true;
        }
        events.store.references.extend(fresh);
        while events.store.references.len() > REFERENCES {
            events.store.references.pop_front();
        }
        while events.store.queue.len() > QUEUE {
            events.store.queue.pop_front();
            events.store.dropped += 1;
            events.error = Some("queue_full");
            events.changed = true;
        }
    }

    /// Sends a test event to whoever subscribed to it, and says how many did.
    pub(super) fn ping(&mut self, app: &App) -> usize {
        let now = crate::util::now();
        let events = &mut self.events;
        let mut sent = 0;
        for s in &events.store.subscriptions {
            let Some(cl) = client(&self.settings, &s.client) else {
                continue;
            };
            let mut accounts = app.accounts.iter().filter_map(|a| cl.account(a));
            let Some(account) = accounts.next() else {
                continue;
            };
            if s.name != PING || s.expires <= now || !s.filter.permitted(app, cl) {
                continue;
            }
            sent += 1;
            events.store.queue.push_back(Delivery {
                id: format!("evt_{}", &random()[..40]),
                subscription: s.id.clone(),
                account,
                chat: String::new(),
                message: random()[..12].to_owned(),
                at: now,
                queued: now,
                attempts: 0,
                due: 0,
            });
            events.dirty = true;
        }
        sent
    }
    /// Settles finished deliveries and starts the ones that are due.
    pub(super) fn pump(&mut self, app: &App) {
        if self.tunnel.is_none() || self.events.store.subscriptions.is_empty() {
            self.events.save(app);
            return;
        }
        let now = crate::util::now();
        while let Some((id, outcome)) = self
            .events
            .results
            .as_ref()
            .and_then(|(_, rx)| rx.try_recv().ok())
        {
            self.events.settle(&id, outcome, now);
        }
        let expired = |s: &Subscription| s.expires <= now;
        if self.events.store.subscriptions.iter().any(expired) {
            self.events.removed(|s| !expired(s));
        }
        for s in &mut self.events.store.subscriptions {
            if s.old.as_ref().is_some_and(|(_, until)| *until <= now) {
                s.old = None;
                self.events.dirty = true;
            }
        }
        let clock = millis();
        while self.events.flying.len() < CONCURRENT {
            let events = &self.events;
            let Some(i) = events
                .store
                .queue
                .iter()
                .position(|d| d.due <= clock && !events.flying.contains_key(&d.id))
            else {
                break;
            };
            if self.launch(app, i, now).is_none() {
                self.events.store.queue.remove(i);
                self.events.dirty = true;
                self.events.changed = true;
            }
        }
        let next = self
            .events
            .store
            .queue
            .iter()
            .filter(|d| !self.events.flying.contains_key(&d.id) && d.due > clock)
            .map(|d| d.due - clock)
            .chain(
                self.events
                    .store
                    .subscriptions
                    .iter()
                    .map(|s| (s.expires - now) * 1000),
            )
            .min();
        if let Some(wait) = next {
            app.process_waker()
                .wake_after(Duration::from_millis(wait.max(1) as u64));
        }
        self.events.save(app);
    }
    /// `None` drops an event that may no longer leave.
    fn launch(&mut self, app: &App, i: usize, now: i64) -> Option<()> {
        let d = &self.events.store.queue[i];
        let mut subscriptions = self.events.store.subscriptions.iter();
        let s = subscriptions.find(|s| s.id == d.subscription)?;
        // The owner may have excluded, locked or revoked it since it was queued.
        let cl = client(&self.settings, &s.client)?;
        let a = account(app, cl, &d.account)?;
        let data = if s.name == PING {
            json!({"ping":d.message})
        } else {
            let c = target(a, cl, &d.account, &d.chat, EVENTS)?;
            json!({"account":d.account,"chat":d.chat,"message":d.message,
                "is_group":c.kind == ChatKind::Group})
        };
        if now - d.queued > STALE {
            return None;
        }
        let mut keys = vec![webhook::key(&s.secret)?];
        keys.extend(s.old.as_ref().and_then(|(old, _)| webhook::key(old)));
        let body = json!({"eventId":d.id,"name":s.name,"timestamp":iso(d.at)?,"cursor":null,
            "data":data})
        .to_string()
        .into_bytes();
        if self.events.http.is_none() {
            self.events.http = webhook::client();
        }
        let http = self.events.http.clone()?;
        let (tx, _) = self.events.results.get_or_insert_with(mpsc::channel);
        let (tx, wake) = (tx.clone(), app.process_waker());
        let (id, url, subscription) = (d.id.clone(), s.url.clone(), s.id.clone());
        let runtime = &self.server.as_ref()?.runtime;
        let task = runtime.spawn(async move {
            let sent = webhook::post(&http, &url, &subscription, &keys, &id, body).await;
            let _ = tx.send((id, sent.map(drop)));
            wake.wake();
        });
        self.events
            .flying
            .insert(self.events.store.queue[i].id.clone(), task.abort_handle());
        Some(())
    }

    pub(super) fn event_call(&mut self, app: &App, p: &mut Pending) -> Option<Value> {
        let cl = client(&self.settings, &p.call.client)?;
        let params = &p.call.args;
        let covered = Filter::default().permitted(app, cl);
        if p.call.tool == "events/list" {
            let mut events = vec![];
            if covered {
                events.push(definition());
                if TESTING {
                    events.push(ping_definition());
                }
            }
            return Some(json!({"result":{"events":events}}));
        }
        let names = [NAME, PING].into_iter().take(if TESTING { 2 } else { 1 });
        let Some(name) = names.into_iter().find(|n| params["name"] == *n) else {
            return Some(failed(-32011, "NotFound", json!({"kind":"event"})));
        };
        let filter = match Filter::parse(&params["arguments"]) {
            Ok(filter) => filter,
            Err(error) => return Some(error),
        };
        if name == PING && filter != Filter::default() {
            return Some(invalid("arguments"));
        }
        let delivery = &params["delivery"];
        if delivery.get("mode").is_some_and(|mode| mode != "webhook") {
            return Some(failed(
                -32014,
                "Unsupported",
                json!({"feature":"deliveryMode"}),
            ));
        }
        let url = field(delivery, "url");
        let id = format!(
            "sub_{}",
            &cl.handle(&["subscription", url, name, &filter.canonical()])[..32]
        );
        if p.call.tool == "events/unsubscribe" {
            // Another client's subscription has another id, so it is not found.
            self.events.cancel(&id);
            return Some(json!({"result":{}}));
        }
        let now = crate::util::now();
        let lifetime = match params.get("ttlMs") {
            None | Some(Value::Null) => LIFETIME,
            Some(ms) => match ms.as_i64().filter(|ms| *ms > 0) {
                Some(ms) => (ms / 1000).clamp(SHORTEST, LIFETIME),
                None => return Some(invalid("ttlMs")),
            },
        };
        let secret = field(delivery, "secret");
        let Some(key) = webhook::key(secret) else {
            return Some(invalid("delivery.secret"));
        };
        if webhook::allowed(url).is_none() {
            return Some(invalid("delivery.url"));
        }
        if !filter.permitted(app, cl) {
            return Some(forbidden());
        }
        let owner = (cl.id.clone(), url.to_owned());
        let events = &mut self.events;
        let mut stopped = events.store.stopped.iter();
        if stopped.any(|(stopped, until)| *stopped == id && *until > now) {
            return Some(forbidden());
        }
        let known = events.store.subscriptions.iter().position(|s| s.id == id);
        if known.is_none() && events.store.subscriptions.len() >= SUBSCRIPTIONS {
            return Some(failed(
                -32013,
                "ResourceExhausted",
                json!({"limit":"subscriptions","max":SUBSCRIPTIONS}),
            ));
        }
        match &p.verify {
            Some(rx) => match rx.try_recv() {
                Ok(Ok(())) => {
                    events.verified.retain(|_, until| *until > now);
                    events.verified.insert(owner, now + VERIFIED);
                }
                Ok(Err(failure)) => return Some(callback_error(failure.reason)),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => return Some(callback_error("timeout")),
            },
            None if events
                .verified
                .get(&owner)
                .is_none_or(|until| *until <= now) =>
            {
                // Bounded, so that nobody is flooded with challenges.
                events.challenges.retain(|at| now - at < 60);
                if events.challenges.len() >= 12 {
                    return Some(failed(
                        -32013,
                        "ResourceExhausted",
                        json!({"limit":"verifications"}),
                    ));
                }
                events.challenges.push_back(now);
                if events.http.is_none() {
                    events.http = webhook::client();
                }
                let (Some(http), Some(server)) = (events.http.clone(), &self.server) else {
                    return Some(callback_error("connection_refused"));
                };
                let (tx, rx) = mpsc::sync_channel(1);
                let (url, wake) = (url.to_owned(), app.process_waker());
                server.runtime.spawn(async move {
                    let _ = tx.send(webhook::verify(&http, &url, &id, key).await);
                    wake.wake();
                });
                p.verify = Some(rx);
                return None;
            }
            None => {}
        }
        let expires = now + lifetime;
        match known {
            Some(i) => {
                let s = &mut events.store.subscriptions[i];
                if s.secret != secret {
                    let old = std::mem::replace(&mut s.secret, secret.to_owned());
                    s.old = Some((old, now + ROTATION));
                }
                s.expires = expires;
            }
            None => events.store.subscriptions.push(Subscription {
                id: id.clone(),
                client: cl.id.clone(),
                name: name.to_owned(),
                url: url.to_owned(),
                secret: secret.to_owned(),
                old: None,
                filter,
                expires,
            }),
        }
        events.dirty = true;
        events.changed = true;
        Some(
            json!({"result":{"id":id,"refreshBefore":iso(expires),"cursor":null,
            "truncated":false}}),
        )
    }
    /// Grants changed: drops what they no longer cover.
    pub(super) fn prune_events(&mut self, app: &App) {
        let lost: Vec<_> = self
            .events
            .store
            .subscriptions
            .iter()
            .filter(|s| {
                client(&self.settings, &s.client).is_none_or(|cl| !s.filter.permitted(app, cl))
            })
            .map(|s| s.id.clone())
            .collect();
        self.events.removed(|s| !lost.contains(&s.id));
        let settings = &self.settings;
        let events = &mut self.events;
        let owners: HashMap<_, _> = events
            .store
            .subscriptions
            .iter()
            .map(|s| (s.id.clone(), s.client.clone()))
            .collect();
        let before = events.store.queue.len();
        events.store.queue.retain(|d| {
            owners
                .get(&d.subscription)
                .and_then(|id| client(settings, id))
                .is_some_and(|cl| d.chat.is_empty() || cl.allows(&d.account, &d.chat, EVENTS))
        });
        events.dirty |= events.store.queue.len() != before;
        events.land();
    }
}
impl Events {
    fn settle(&mut self, id: &str, outcome: Result<(), Failure>, now: i64) {
        self.flying.remove(id);
        let Some(i) = self.store.queue.iter().position(|d| d.id == id) else {
            return;
        };
        self.dirty = true;
        self.changed = true;
        match outcome {
            Ok(()) => {
                self.store.queue.remove(i);
                self.store.last = Some(now);
                self.error = None;
            }
            Err(failure) => {
                self.error = Some(failure.reason);
                let d = &mut self.store.queue[i];
                d.attempts += 1;
                if failure.retry && d.attempts < ATTEMPTS {
                    let asked = failure
                        .after
                        .map_or(0, |t| t.as_millis().min(300_000) as i64);
                    d.due = millis() + backoff(d.attempts).max(asked);
                } else {
                    self.store.queue.remove(i);
                    self.store.dropped += 1;
                }
            }
        }
    }
}

fn ping_definition() -> Value {
    json!({
        "name":PING,
        "description":"A connection test the owner sends from FS Whats. Holds no WhatsApp data.",
        "delivery":["webhook"],
        "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
        "payloadSchema":{"type":"object","additionalProperties":false,"required":["ping"],
            "properties":{"ping":{"type":"string","description":"A new code for each test."}}}
    })
}
fn definition() -> Value {
    let handle = |text: &str| json!({"type":"string","description":text});
    json!({
        "name":NAME,
        "description":"A new WhatsApp message arrived from someone else in an authorized chat. Carries only references: call get_message to read it. Own messages, history and reads never produce events.",
        "delivery":["webhook"],
        "inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "account":handle("Only this account, as returned by list_accounts. Omit for every authorized account."),
            "chat":handle("Only this chat, as returned by list_chats. Omit for every authorized chat."),
            "chat_type":{"type":"string","enum":["direct","group","channel"],
                "description":"Only chats of this type. Omit for all."},
            "mentions_only":{"type":"boolean",
                "description":"Only messages that mention the owner or everyone, or reply to the owner."}}},
        "payloadSchema":{"type":"object","additionalProperties":false,
            "required":["account","chat","message","is_group"],"properties":{
            "account":handle("Account reference for get_message."),
            "chat":handle("Chat reference for get_message."),
            "message":handle("Message reference for get_message."),
            "is_group":{"type":"boolean"}}}
    })
}

#[cfg(test)]
impl Events {
    pub(super) fn queued(&self) -> usize {
        self.store.queue.len()
    }
    pub(super) fn references(&self) -> usize {
        self.store.references.len()
    }
    pub(super) fn dropped(&self) -> u64 {
        self.store.dropped
    }
    pub(super) fn attempts(&self) -> u32 {
        self.store.queue.front().map_or(0, |d| d.attempts)
    }
    /// Lets a waiting retry go now.
    pub(super) fn hurry(&mut self) {
        for d in &mut self.store.queue {
            d.due = 0;
        }
    }
    pub(super) fn expire(&mut self) {
        for s in &mut self.store.subscriptions {
            s.expires = 0;
        }
    }
    pub(super) fn forget_verification(&mut self) {
        self.verified.clear();
    }
}

#[test]
fn retries_spread_out_and_stay_bounded() {
    let mut total = 0;
    for attempt in 1..ATTEMPTS {
        let wait = backoff(attempt);
        let full = (2000i64 << (attempt - 1)).min(300_000);
        assert!((full / 2..=full).contains(&wait), "{attempt}: {wait}");
        total += full;
    }
    assert!(total <= 15 * 60_000, "{total}");
}
