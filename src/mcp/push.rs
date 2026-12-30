//! One bounded queue per stdio session. Permissions and resumable inbox
//! cursors belong to the signed launcher, subscriptions to a single socket.
use super::{Value, json};
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::mpsc;

pub(super) const MAX_SESSIONS: usize = 32;
struct Peer {
    client: String,
    id: u64,
    accounts: HashSet<String>,
    tx: mpsc::Sender<String>,
}

#[derive(Default, Clone)]
pub(super) struct Push(Arc<Mutex<Vec<Peer>>>);

pub(super) struct Events {
    pub id: u64,
    rx: mpsc::Receiver<String>,
}

impl Events {
    pub async fn next_notification(&mut self) -> Option<String> {
        let message = self.rx.recv().await?;
        // Closing the sender on revocation also invalidates buffered notices.
        (!self.rx.is_closed()).then_some(message)
    }
}

impl Push {
    pub fn open(&self, client: String) -> Option<Events> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut peers = self.0.lock().unwrap();
        peers.retain(|p| !p.tx.is_closed());
        if peers.len() >= MAX_SESSIONS {
            return None;
        }
        let (tx, rx) = mpsc::channel(32);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        peers.push(Peer {
            client,
            id,
            accounts: HashSet::new(),
            tx,
        });
        Some(Events { id, rx })
    }
    pub fn subscribe(&self, client: &str, id: u64, account: &str, enabled: bool) -> bool {
        let mut peers = self.0.lock().unwrap();
        let Some(peer) = peers
            .iter_mut()
            .find(|p| p.client == client && p.id == id && !p.tx.is_closed())
        else {
            return false;
        };
        if enabled {
            peer.accounts.insert(account.to_owned());
        } else {
            peer.accounts.remove(account);
        }
        true
    }
    pub fn subscribed(&self, client: &str, session: Option<u64>, account: &str) -> bool {
        self.0.lock().unwrap().iter().any(|p| {
            p.client == client
                && session.is_none_or(|id| id == p.id)
                && !p.tx.is_closed()
                && p.accounts.contains(account)
        })
    }
    pub fn live(&self, client: &str, id: u64) -> bool {
        self.0
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.id == id && p.client == client && !p.tx.is_closed())
    }
    pub fn connected(&self, client: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.client == client && !p.tx.is_closed())
    }
    pub fn close(&self, client: &str) {
        self.0.lock().unwrap().retain(|p| p.client != client);
    }
    pub fn notify(&self, client: &str, account: &str) {
        let mut notice = None;
        self.0.lock().unwrap().retain(|p| {
            if p.tx.is_closed() {
                return false;
            }
            if p.client != client || !p.accounts.contains(account) {
                return true;
            }
            let message = notice.get_or_insert_with(|| {
                json!({"jsonrpc":"2.0","method":"notifications/resources/updated",
                    "params":{"uri":uri(account)}})
                .to_string()
            });
            // A slow session reconnects using its cursor. Other sessions keep running.
            p.tx.try_send(message.clone()).is_ok()
        });
    }
}

const PREFIX: &str = "fswhats://inbox/";
pub fn uri(account: &str) -> String {
    format!("{PREFIX}{account}")
}
pub fn account(args: &Value) -> Option<&str> {
    args["uri"]
        .as_str()?
        .strip_prefix(PREFIX)
        .filter(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[test]
fn sessions_subscribe_independently_and_only_the_slow_one_is_dropped() {
    let push = Push::default();
    let mut a = push.open("client".into()).unwrap();
    let mut b = push.open("client".into()).unwrap();
    assert!(!push.subscribe("other", a.id, "inbox", true));
    assert!(push.subscribe("client", a.id, "inbox", true));
    push.notify("client", "inbox");
    assert!(a.rx.try_recv().is_ok());
    assert!(b.rx.try_recv().is_err());
    assert!(push.subscribe("client", b.id, "inbox", true));
    assert!(push.subscribe("client", a.id, "inbox", false));
    push.notify("client", "inbox");
    assert!(a.rx.try_recv().is_err());
    assert!(b.rx.try_recv().is_ok());
    assert!(push.subscribe("client", a.id, "inbox", true));
    for _ in 0..33 {
        push.notify("client", "inbox");
        assert!(b.rx.try_recv().is_ok());
    }
    assert!(!push.live("client", a.id));
    assert!(push.live("client", b.id));
    push.close("client");
    assert!(!push.connected("client"));
}
