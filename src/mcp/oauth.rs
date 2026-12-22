//! OAuth for local public clients. The browser only carries a short-lived code.
//! The native owner panel is the only place where grants can be constructed.
use super::{
    Value, field,
    http::{Reply, reply},
    json, random,
};
use crate::backend::Waker;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::{BodyExt, Limited};
use hyper::{Method, Request, body::Incoming};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};
use url::Url;

pub(super) const APPROVAL_SECONDS: u64 = 300;

pub(super) struct Prompt {
    pub id: String,
    pub name: String,
    pub redirect: String,
    pub approval: oneshot::Sender<Result<Value, &'static str>>,
}
pub(super) enum Event {
    Request(Prompt),
    Local(String, oneshot::Sender<Option<String>>),
    Exchange(Value, oneshot::Sender<String>, Option<String>),
}
struct Registration {
    name: String,
    redirects: Vec<String>,
    expires: Instant,
}
struct Code {
    expires: Instant,
    client: String,
    redirect: String,
    challenge: String,
    grants: Value,
}
#[derive(Default)]
struct Store {
    clients: HashMap<String, Registration>,
    codes: HashMap<String, Code>,
}
pub(super) struct Flow {
    store: Mutex<Store>,
    events: mpsc::Sender<Event>,
}
fn callback(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
        && url.port().is_some_and(|p| p > 0)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.query().is_none()
        && raw.len() <= 512)
        .then_some(url)
}
fn form(bytes: &[u8]) -> Option<Value> {
    let mut fields = serde_json::Map::new();
    for (key, value) in url::form_urlencoded::parse(bytes) {
        if fields
            .insert(key.into_owned(), Value::String(value.into_owned()))
            .is_some()
        {
            return None;
        }
    }
    Some(Value::Object(fields))
}
fn error(reason: &str) -> Reply {
    reply(400, json!({"error":reason}))
}
fn redirect(url: Url) -> Reply {
    let mut response = reply(303, Value::Null);
    response
        .headers_mut()
        .insert("location", url.as_str().parse().unwrap());
    response
        .headers_mut()
        .insert("referrer-policy", "no-referrer".parse().unwrap());
    response
}
impl Flow {
    pub fn new(events: mpsc::Sender<Event>) -> Self {
        Self {
            events,
            store: Mutex::default(),
        }
    }
    fn register(&self, v: Value) -> Reply {
        let Some(uris) = v["redirect_uris"].as_array() else {
            return error("invalid_redirect_uri");
        };
        if uris.is_empty()
            || uris.len() > 8
            || uris.iter().any(|u| u.as_str().and_then(callback).is_none())
        {
            return error("invalid_redirect_uri");
        }
        if !matches!(field(&v, "token_endpoint_auth_method"), "none" | "") {
            return error("invalid_client_metadata");
        }
        let name = field(&v, "client_name").trim();
        let name = if !name.is_empty()
            && name.chars().count() <= 48
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
        {
            name
        } else {
            "Agente local"
        };
        let mut store = self.store.lock().unwrap();
        store.clients.retain(|_, c| c.expires > Instant::now());
        if store.clients.len() >= 32 {
            return reply(429, Value::Null);
        }
        let id = random();
        store.clients.insert(
            id.clone(),
            Registration {
                name: name.into(),
                redirects: uris
                    .iter()
                    .map(|u| u.as_str().unwrap().to_owned())
                    .collect(),
                expires: Instant::now() + Duration::from_secs(600),
            },
        );
        reply(
            201,
            json!({"client_id":id,"client_name":name,"redirect_uris":uris,"token_endpoint_auth_method":"none","grant_types":["authorization_code"],"response_types":["code"]}),
        )
    }
    async fn authorize(&self, q: Value, wake: &Waker) -> Reply {
        let client = field(&q, "client_id");
        let uri = field(&q, "redirect_uri");
        let Some(mut url) = callback(uri) else {
            return error("invalid_request");
        };
        let challenge = field(&q, "code_challenge");
        if field(&q, "response_type") != "code"
            || field(&q, "code_challenge_method") != "S256"
            || !matches!(URL_SAFE_NO_PAD.decode(challenge),Ok(bytes) if bytes.len()==32)
            || field(&q, "state").len() > 1024
        {
            return error("invalid_request");
        }
        let name = {
            let store = self.store.lock().unwrap();
            let Some(c) = store
                .clients
                .get(client)
                .filter(|c| c.expires > Instant::now() && c.redirects.iter().any(|r| r == uri))
            else {
                return error("invalid_client");
            };
            c.name.clone()
        };
        let (approval, rx) = oneshot::channel();
        if self
            .events
            .try_send(Event::Request(Prompt {
                id: random(),
                name: name.clone(),
                redirect: uri.to_owned(),
                approval,
            }))
            .is_err()
        {
            return reply(429, Value::Null);
        }
        wake.wake();
        if let Some(state) = q["state"].as_str() {
            url.query_pairs_mut().append_pair("state", state);
        }
        let decision = timeout(Duration::from_secs(APPROVAL_SECONDS), rx).await;
        wake.wake();
        let mut grants = match decision {
            Ok(Ok(Ok(grants))) => grants,
            result => {
                let reason = match result {
                    Err(_) => {
                        "Approval timed out. Retry and approve in FS Whats within five minutes."
                    }
                    Ok(Ok(Err(reason))) => reason,
                    _ => "FS Whats closed the approval. Retry from your MCP client.",
                };
                url.query_pairs_mut()
                    .append_pair("error", "access_denied")
                    .append_pair("error_description", reason);
                return redirect(url);
            }
        };
        {
            let mut store = self.store.lock().unwrap();
            store.codes.retain(|_, c| c.expires > Instant::now());
            if store.codes.len() >= 8 {
                return reply(429, Value::Null);
            }
            grants["name"] = Value::String(name);
            let code = random();
            store.codes.insert(
                code.clone(),
                Code {
                    expires: Instant::now() + Duration::from_secs(60),
                    client: client.into(),
                    redirect: uri.into(),
                    challenge: challenge.into(),
                    grants,
                },
            );
            url.query_pairs_mut().append_pair("code", &code);
        }
        redirect(url)
    }
    async fn exchange(&self, q: Value, wake: &Waker) -> Reply {
        let code = self.store.lock().unwrap().codes.remove(field(&q, "code"));
        let Some(code) = code else {
            return error("invalid_grant");
        };
        let verifier = field(&q, "code_verifier");
        if code.expires <= Instant::now()
            || field(&q, "client_id") != code.client
            || field(&q, "redirect_uri") != code.redirect
            || field(&q, "grant_type") != "authorization_code"
            || !(43..=128).contains(&verifier.len())
            || !verifier
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c))
            || URL_SAFE_NO_PAD.encode(ring::digest::digest(
                &ring::digest::SHA256,
                verifier.as_bytes(),
            )) != code.challenge
        {
            return error("invalid_grant");
        }
        let (tx, rx) = oneshot::channel();
        if self
            .events
            .try_send(Event::Exchange(code.grants, tx, None))
            .is_err()
        {
            return reply(429, Value::Null);
        }
        wake.wake();
        match timeout(Duration::from_secs(25), rx).await {
            Ok(Ok(token)) => reply(200, json!({"access_token":token,"token_type":"Bearer"})),
            _ => error("invalid_grant"),
        }
    }
    pub async fn respond(&self, req: Request<Incoming>, authority: &str, wake: &Waker) -> Reply {
        let issuer = format!("http://{authority}");
        let resource = format!("{issuer}/mcp");
        let path = req.uri().path();
        if req.method() == Method::GET {
            return match path {
                "/.well-known/oauth-protected-resource/mcp"
                | "/.well-known/oauth-protected-resource" => reply(
                    200,
                    json!({"resource":resource,"authorization_servers":[issuer],"bearer_methods_supported":["header"]}),
                ),
                "/.well-known/oauth-authorization-server" => reply(
                    200,
                    json!({
                        "issuer":issuer,"registration_endpoint":format!("{issuer}/register"),
                        "authorization_endpoint":format!("{issuer}/authorize"),"token_endpoint":format!("{issuer}/token"),
                        "response_types_supported":["code"],"grant_types_supported":["authorization_code"],
                        "code_challenge_methods_supported":["S256"],"token_endpoint_auth_methods_supported":["none"]
                    }),
                ),
                "/authorize" => {
                    let Some(q) = form(req.uri().query().unwrap_or("").as_bytes()) else {
                        return error("invalid_request");
                    };
                    if q.get("resource").is_some_and(|r| r != &resource) {
                        return error("invalid_target");
                    }
                    self.authorize(q, wake).await
                }
                _ => reply(404, Value::Null),
            };
        }
        if req.method() != Method::POST
            || req.uri().query().is_some()
            || !matches!(path, "/register" | "/token")
        {
            return reply(404, Value::Null);
        }
        let register = path == "/register";
        let ct = if register {
            "application/json"
        } else {
            "application/x-www-form-urlencoded"
        };
        if req
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .and_then(|v| v.split(';').next())
            != Some(ct)
        {
            return reply(415, Value::Null);
        }
        let Ok(Ok(body)) = timeout(
            Duration::from_secs(5),
            Limited::new(req.into_body(), 8192).collect(),
        )
        .await
        else {
            return reply(413, Value::Null);
        };
        let bytes = body.to_bytes();
        if register {
            return self.register(serde_json::from_slice(&bytes).unwrap_or_default());
        }
        let Some(q) = form(&bytes) else {
            return error("invalid_request");
        };
        if q.get("resource").is_some_and(|r| r != &resource) {
            return error("invalid_target");
        }
        self.exchange(q, wake).await
    }
}

#[cfg(test)]
#[test]
fn only_local_callbacks_and_unambiguous_parameters() {
    assert!(callback("http://127.0.0.1:54321/callback").is_some());
    assert!(callback("http://[::1]:54321/callback").is_some());
    for invalid in [
        "http://127.0.0.1.example.org:5678/",
        "http://localhost@outside.example:4567/",
        "http://127.0.0.1:3456/?code=value",
        "http://localhost:1234/#fragment",
        "http://localhost/",
    ] {
        assert!(callback(invalid).is_none());
    }
    assert!(form(b"code=1&%63ode=2").is_none());
}
