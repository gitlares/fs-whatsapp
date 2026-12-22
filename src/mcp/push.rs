//! One bounded queue of notices per connected client. Only opaque resource
//! URIs cross this channel. Resource reads recheck the current chat grants.
use super::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

#[derive(Default, Clone)]
pub(super) struct Push(Arc<Mutex<HashMap<String, mpsc::Sender<String>>>>);

pub(super) struct Events {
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
        let mut streams = self.0.lock().unwrap();
        streams.retain(|_, tx| !tx.is_closed());
        if streams.len() >= 8 || streams.contains_key(&client) {
            return None;
        }
        let (tx, rx) = mpsc::channel(32);
        streams.insert(client, tx);
        Some(Events { rx })
    }

    pub fn connected(&self, client: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .get(client)
            .is_some_and(|tx| !tx.is_closed())
    }

    pub fn close(&self, client: &str) {
        self.0.lock().unwrap().remove(client);
    }

    pub fn notify(&self, client: &str, account: &str) {
        let mut streams = self.0.lock().unwrap();
        let Some(tx) = streams.get(client) else {
            return;
        };
        let notification = json!({"jsonrpc":"2.0","method":"notifications/resources/updated",
            "params":{"uri":uri(account)}});
        if tx.try_send(notification.to_string()).is_err() {
            // A slow peer must reconnect and catch up via its account cursor.
            streams.remove(client);
        }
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
