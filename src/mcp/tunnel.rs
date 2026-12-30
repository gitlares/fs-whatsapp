//! Gives OpenAI's tunnel to the shared dispatcher, for the one person who
//! owns this FS Whats.
use super::{Client, Value, access::hex, json, server::Endpoint};
use crate::backend::Waker;
pub(super) use fs_mcp_tunnel::{OPENAI, Phase, valid_id};
use ring::hmac;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};

/// The launcher recorded for the tunnel's client. A verified launcher never
/// holds a colon, so no signed app can take its place.
pub(super) const LAUNCHER: &str = "openai:tunnel";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub(super) struct Config {
    pub enabled: bool,
    pub id: String,
    /// Whether the Keychain holds an API key.
    pub keyed: bool,
    /// Who used the tunnel first after the owner authorized it, as a keyed
    /// hash. Anyone else in the same workspace is refused.
    pub person: Option<String>,
}

struct Visits {
    endpoint: Arc<Endpoint>,
    client: String,
    /// Hashes whoever asks, with a key only this Mac has.
    secret: hmac::Key,
    person: Mutex<Option<String>>,
    used: AtomicI64,
    refused: AtomicI64,
    wake: Waker,
}
struct Handler(Arc<Visits>);
impl fs_mcp_tunnel::Handler for Handler {
    async fn call(&self, request: Value) -> Option<Value> {
        let visits = &self.0;
        let now = crate::util::now();
        if !visits.recognizes(&request) {
            visits.refused.store(now, Ordering::Relaxed);
            visits.wake.wake();
            let id = request.get("id")?;
            return Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32012,
                "message":"This FS Whats belongs to another person"}}));
        }
        let method = request["method"].as_str().unwrap_or_default();
        if method == "tools/call" || method.starts_with("events/") {
            visits.used.store(now, Ordering::Relaxed);
        }
        let client = visits.client.clone();
        visits.endpoint.dispatch(client, request, true, None).await
    }
}
impl Visits {
    /// Whether the person behind a request is the one this tunnel serves.
    fn recognizes(&self, request: &Value) -> bool {
        let subject = request["params"]["_meta"]["openai/subject"].as_str();
        let Some(subject) = subject.filter(|s| !s.is_empty() && s.len() <= 512) else {
            return true;
        };
        let tag = hex(hmac::sign(&self.secret, subject.as_bytes()).as_ref());
        *self.person.lock().unwrap().get_or_insert(tag.clone()) == tag
    }
}

pub(super) struct Tunnel {
    pub client: String,
    pub shown: Option<(Phase, bool)>,
    visits: Arc<Visits>,
    inner: fs_mcp_tunnel::Tunnel,
}
impl Tunnel {
    pub fn start(
        runtime: &tokio::runtime::Handle,
        endpoint: Arc<Endpoint>,
        client: &Client,
        config: &Config,
        key: &str,
        base: &str,
        wake: Waker,
    ) -> anyhow::Result<Self> {
        let visits = Arc::new(Visits {
            endpoint,
            client: client.id.clone(),
            secret: hmac::Key::new(hmac::HMAC_SHA256, client.secret.as_bytes()),
            person: Mutex::new(config.person.clone()),
            used: AtomicI64::new(0),
            refused: AtomicI64::new(0),
            wake: wake.clone(),
        });
        crate::proxy::https_ready();
        let inner = fs_mcp_tunnel::Tunnel::start(
            runtime,
            &fs_mcp_tunnel::Config {
                id: &config.id,
                key,
                name: "fs-whats",
                version: env!("CARGO_PKG_VERSION"),
                base,
            },
            Handler(visits.clone()),
            move || wake.wake(),
        )?;
        Ok(Self {
            client: client.id.clone(),
            shown: None,
            visits,
            inner,
        })
    }
    pub fn alive(&self) -> bool {
        self.inner.alive()
    }
    pub fn phase(&self) -> (Phase, Option<String>) {
        self.inner.phase()
    }
    pub fn retry(&self) {
        self.inner.retry();
    }
    pub fn person(&self) -> Option<String> {
        self.visits.person.lock().unwrap().clone()
    }
    /// When ChatGPT last asked for something, and when someone else did.
    pub fn used(&self) -> (i64, i64) {
        let at = |time: &AtomicI64| time.load(Ordering::Relaxed);
        (at(&self.visits.used), at(&self.visits.refused))
    }
}
