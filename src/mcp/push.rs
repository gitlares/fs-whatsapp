//! One authenticated, bounded SSE connection per client. Only opaque resource
//! URIs cross this channel. Resource reads recheck the current chat grants.
use super::{Value, json};
use hyper::body::{Body, Bytes, Frame};
use std::{
    collections::HashMap,
    convert::Infallible,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{sync::mpsc, time::Interval};

#[derive(Default, Clone)]
pub(super) struct Push(Arc<Mutex<HashMap<String, mpsc::Sender<String>>>>);

pub(super) struct Events {
    rx: mpsc::Receiver<String>,
    heartbeat: Interval,
}

impl Events {
    pub async fn next_notification(&mut self) -> Option<String> {
        let message = self.rx.recv().await?;
        (!self.rx.is_closed()).then_some(message)
    }
}

impl Body for Events {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        // Closing the sender on revocation also invalidates buffered notices.
        if self.rx.is_closed() {
            return Poll::Ready(None);
        }
        let data = match self.rx.poll_recv(cx) {
            Poll::Ready(None) => return Poll::Ready(None),
            Poll::Ready(Some(message)) => {
                Bytes::from(format!("event: message\ndata: {message}\n\n"))
            }
            Poll::Pending if self.heartbeat.poll_tick(cx).is_ready() => {
                Bytes::from_static(b": connected\n\n")
            }
            Poll::Pending => return Poll::Pending,
        };
        Poll::Ready(Some(Ok(Frame::data(data))))
    }
}

impl Push {
    pub fn open(&self, client: String) -> Option<Events> {
        let mut streams = self.0.lock().unwrap();
        streams.retain(|_, tx| !tx.is_closed());
        // Reserve HTTP capacity for actual tool calls and OAuth.
        if streams.len() >= 8 || streams.contains_key(&client) {
            return None;
        }
        let (tx, rx) = mpsc::channel(32);
        streams.insert(client, tx);
        Some(Events {
            rx,
            heartbeat: tokio::time::interval(Duration::from_secs(45)),
        })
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
