//! OpenAI's Secure MCP Tunnel for an MCP server that lives in this process.
//!
//! Follows the published wire protocol (`docs/protocol.md` in
//! openai/tunnel-client, wire version 2026-08-25): long-poll for commands, hand
//! each one to a [`Handler`] and post its answer. Connections only go out, no
//! local port opens and no helper process runs.
//!
//! The optional `wrong-cluster-v1` routing correction is not implemented and
//! so not advertised, which keeps the service on its ordinary behaviour. A
//! process that uses rustls without a default provider installs one first.
use anyhow::ensure;
use rand::RngExt;
use reqwest::{
    StatusCode,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, Semaphore},
    task::{JoinHandle, JoinSet},
    time::{sleep, timeout, timeout_at},
};

/// Where the service is, unless a test stands in for it.
pub const OPENAI: &str = "https://api.openai.com";
const PROTOCOL: &str = "2026-08-25";
const TOKEN: HeaderName = HeaderName::from_static("x-tunnel-shard-token");
/// Requests answered at once.
const WORKERS: usize = 8;
const WAIT: Duration = Duration::from_secs(30);
/// The first poll after a change answers soon, so the state shown is real.
const PROBE: Duration = Duration::from_secs(1);
const SLOWEST: Duration = Duration::from_secs(60);
/// For a command that names no deadline of its own.
const DEADLINE: Duration = Duration::from_secs(120);
const BATCH_LIMIT: usize = 4 * 1024 * 1024;

/// Answers MCP requests. `None` is for notifications, which have no answer.
pub trait Handler: Send + Sync + 'static {
    fn call(&self, request: Value) -> impl Future<Output = Option<Value>> + Send;
}
pub struct Config<'a> {
    pub id: &'a str,
    /// A runtime key with Tunnels Read and Use. Kept in memory only.
    pub key: &'a str,
    /// What the service sees as this client's name and version.
    pub name: &'a str,
    pub version: &'a str,
    /// [`OPENAI`]. Any other address may use plain HTTP, for tests.
    pub base: &'a str,
}

/// Whether `id` has one of the two published shapes.
pub fn valid_id(id: &str) -> bool {
    let plain = |s: &str, n| {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    id.strip_prefix("tunnel_").is_some_and(|rest| {
        plain(rest, 32)
            || rest
                .split_once('_')
                .is_some_and(|(space, id)| plain(space, 4) && plain(id, 32))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Nothing is known yet.
    Starting,
    /// The last poll was accepted by OpenAI.
    Ready,
    /// Not reachable now. It keeps trying, ever more slowly.
    Waiting,
    /// OpenAI refused the key or the tunnel. Only the owner can fix that.
    Refused,
}
impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Waiting => "waiting",
            Self::Refused => "refused",
        }
    }
}

struct Shared<H> {
    handler: H,
    http: reqwest::Client,
    poll: String,
    response: String,
    status: Arc<Status>,
}
struct Status {
    phase: Mutex<(Phase, Option<String>)>,
    retry: Notify,
    changed: Box<dyn Fn() + Send + Sync>,
}
/// A running tunnel. Dropping it closes every connection.
pub struct Tunnel {
    status: Arc<Status>,
    task: JoinHandle<()>,
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        // Ends the poll and every answer under way with it.
        self.task.abort();
    }
}

impl Tunnel {
    /// `changed` runs on a worker thread whenever [`Tunnel::phase`] changes.
    pub fn start(
        runtime: &tokio::runtime::Handle,
        config: &Config,
        handler: impl Handler,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> anyhow::Result<Self> {
        ensure!(valid_id(config.id) && !config.key.is_empty(), "incomplete");
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", config.key))?;
        authorization.set_sensitive(true);
        let instance = format!("{:032x}", rand::rng().random::<u128>());
        let mut headers = HeaderMap::new();
        headers.insert("authorization", authorization);
        for (name, value) in [
            ("x-tunnel-client-name", config.name),
            ("x-tunnel-client-version", config.version),
            ("x-tunnel-client-wire-protocol-version", PROTOCOL),
            ("x-tunnel-client-instance-id", &instance),
            // Requests are served by this very process.
            (
                "x-tunnel-mcp-server-info",
                r#"{"version":1,"channels":[{"name":"main","proc_affinity":true}]}"#,
            ),
        ] {
            headers.insert(name, HeaderValue::from_str(value)?);
        }
        let http = reqwest::Client::builder()
            .user_agent(format!("{}-tunnel", config.name))
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(config.base == OPENAI)
            .connect_timeout(Duration::from_secs(10))
            .tcp_keepalive(Duration::from_secs(20))
            .build()?;
        let status = Arc::new(Status {
            phase: Mutex::new((Phase::Starting, None)),
            retry: Notify::new(),
            changed: Box::new(changed),
        });
        let url = |end| format!("{}/v1/tunnels/{}/{end}", config.base, config.id);
        let shared = Arc::new(Shared {
            handler,
            http,
            poll: url("poll"),
            response: url("response"),
            status: status.clone(),
        });
        Ok(Self {
            task: runtime.spawn(run(shared)),
            status,
        })
    }
    pub fn alive(&self) -> bool {
        !self.task.is_finished()
    }
    /// The state, and a short code from the service when it is not ready.
    pub fn phase(&self) -> (Phase, Option<String>) {
        self.status.phase.lock().unwrap().clone()
    }
    /// The owner asked, the machine woke up or its network changed: connects
    /// anew at once instead of waiting for an old connection to time out.
    pub fn retry(&self) {
        self.status.retry.notify_one();
    }
}

enum Trouble {
    /// Try later, no sooner than the service asked.
    Later(String, Duration),
    Refused(String),
}
impl Status {
    fn set(&self, phase: Phase, detail: Option<String>) {
        let mut now = self.phase.lock().unwrap();
        if now.0 != phase || now.1 != detail {
            *now = (phase, detail);
            drop(now);
            (self.changed)();
        }
    }
}

async fn run<H: Handler>(shared: Arc<Shared<H>>) {
    let status = shared.status.clone();
    let workers = Arc::new(Semaphore::new(WORKERS));
    let mut tasks = JoinSet::new();
    // Routing hint from the service, kept only in memory.
    let mut hint: Option<HeaderValue> = None;
    let mut failures = 0u32;
    let mut wait = PROBE;
    loop {
        while tasks.try_join_next().is_some() {}
        // With every worker busy, new requests wait at OpenAI and not here.
        let free = match workers.acquire().await {
            Ok(permit) => {
                drop(permit);
                workers.available_permits().max(1)
            }
            Err(_) => return,
        };
        let polled = tokio::select! {
            polled = poll(&shared, hint.as_ref(), free, wait) => polled,
            () = status.retry.notified() => {
                hint = None;
                failures = 0;
                wait = PROBE;
                continue;
            }
        };
        let trouble = match polled {
            Ok((received, fresh, commands)) => {
                failures = 0;
                wait = WAIT;
                hint = fresh.or(hint);
                status.set(Phase::Ready, None);
                for command in commands {
                    let (shared, workers) = (shared.clone(), workers.clone());
                    tasks.spawn(async move {
                        let deadline = received + lifetime(&command["response_timeout"]);
                        let _permit = workers.acquire().await;
                        // A timeout still polls its work once, so one already past
                        // its deadline is dropped here.
                        if Instant::now() < deadline {
                            let _ = timeout_at(deadline.into(), serve(&shared, &command)).await;
                        }
                    });
                }
                continue;
            }
            Err(trouble) => trouble,
        };
        failures += 1;
        wait = PROBE;
        // A route that keeps failing is asked for again.
        if failures.is_multiple_of(3) {
            hint = None;
        }
        let pause = match trouble {
            Trouble::Later(reason, least) => {
                // One lost poll is common and says nothing.
                if failures > 1 || status.phase.lock().unwrap().0 != Phase::Ready {
                    status.set(Phase::Waiting, Some(reason));
                }
                backoff(failures).max(least)
            }
            Trouble::Refused(reason) => {
                status.set(Phase::Refused, Some(reason));
                status.retry.notified().await;
                failures = 0;
                continue;
            }
        };
        tokio::select! {
            () = sleep(pause) => {}
            () = status.retry.notified() => failures = 0,
        }
    }
}
/// From half a second up to a minute, spread so that clients do not align.
fn backoff(failures: u32) -> Duration {
    let full = Duration::from_millis(500 << failures.min(7)).min(SLOWEST);
    full.mul_f64(rand::rng().random_range(0.5..1.0))
}
/// One integer and one unit. Anything else means there is no such deadline.
fn lifetime(value: &Value) -> Duration {
    let parse = || {
        let text = value.as_str()?;
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let (number, unit) = text.split_at(digits);
        let n: u64 = number.parse().ok()?;
        Some(match unit {
            "ns" => Duration::from_nanos(n),
            "us" => Duration::from_micros(n),
            "ms" => Duration::from_millis(n),
            "s" => Duration::from_secs(n),
            "m" => Duration::from_secs(n.checked_mul(60)?),
            "h" => Duration::from_secs(n.checked_mul(3600)?),
            _ => return None,
        })
    };
    // Nothing here takes longer, so a distant deadline needs no more.
    parse().map_or(DEADLINE, |d: Duration| d.min(DEADLINE))
}
fn after(headers: &HeaderMap) -> Duration {
    let seconds = headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok()?.trim().parse().ok());
    Duration::from_secs(seconds.unwrap_or(0)).min(SLOWEST)
}
/// Exactly one, in visible ASCII without commas. It is never looked into.
fn token(headers: &HeaderMap) -> Option<HeaderValue> {
    let mut values = headers.get_all(TOKEN).iter();
    let value = values.next().filter(|_| values.next().is_none())?;
    let plain = |b: &u8| (0x21..=0x7e).contains(b) && *b != b',';
    ((1..=4096).contains(&value.len()) && value.as_bytes().iter().all(plain)).then(|| value.clone())
}
async fn body(mut response: reqwest::Response, limit: usize) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if all.len() + chunk.len() > limit {
            return None;
        }
        all.extend_from_slice(&chunk);
    }
    Some(all)
}
/// The service's own short code. Longer text could quote what was sent.
fn code(answer: &Value, status: StatusCode) -> String {
    answer["error"]["code"]
        .as_str()
        .filter(|code| {
            (1..=64).contains(&code.len())
                && code
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        .map_or_else(|| format!("http_{}", status.as_u16()), str::to_owned)
}

type Polled = (Instant, Option<HeaderValue>, Vec<Value>);
async fn poll<H>(
    shared: &Shared<H>,
    hint: Option<&HeaderValue>,
    limit: usize,
    wait: Duration,
) -> Result<Polled, Trouble> {
    let later = |reason: &str| Trouble::Later(reason.to_owned(), Duration::ZERO);
    let mut request = shared.http.get(format!(
        "{}?limit={limit}&timeout_ms={}",
        shared.poll,
        wait.as_millis()
    ));
    if let Some(hint) = hint {
        request = request.header(TOKEN, hint);
    }
    let asked = async {
        let response = request.send().await.map_err(|_| later("offline"))?;
        let received = Instant::now();
        let (status, headers) = (response.status(), response.headers().clone());
        if status == StatusCode::NO_CONTENT {
            return Ok((received, token(&headers), vec![]));
        }
        let limit = if status.is_success() {
            BATCH_LIMIT
        } else {
            64 * 1024
        };
        let bytes = body(response, limit).await;
        let answer: Option<Value> = bytes.and_then(|b| serde_json::from_slice(&b).ok());
        if status == StatusCode::OK {
            let mut answer = answer.ok_or_else(|| later("bad_answer"))?;
            return match answer["commands"].take() {
                Value::Array(commands) => Ok((received, token(&headers), commands)),
                _ => Err(later("bad_answer")),
            };
        }
        let code = code(&answer.unwrap_or_default(), status);
        Err(match status.as_u16() {
            400 | 401 | 403 | 404 => Trouble::Refused(code),
            _ => Trouble::Later(code, after(&headers)),
        })
    };
    timeout(wait + Duration::from_secs(15), asked)
        .await
        .unwrap_or_else(|_| Err(later("offline")))
}

async fn serve<H: Handler>(shared: &Shared<H>, command: &Value) {
    let Some(answer) = answer(shared, command).await else {
        return;
    };
    let Ok(shard) = HeaderValue::from_str(command["shard_token"].as_str().unwrap_or_default())
    else {
        return;
    };
    let Ok(payload) = serde_json::to_vec(&answer) else {
        return;
    };
    // The caller drops this at the command's own deadline.
    for attempt in 1.. {
        let sent = shared
            .http
            .post(&shared.response)
            .header("content-type", "application/json")
            .header(TOKEN, &shard)
            .timeout(Duration::from_secs(20))
            .body(payload.clone())
            .send()
            .await;
        let least = match &sent {
            Ok(r) if matches!(r.status().as_u16(), 408 | 429 | 502..=504) => after(r.headers()),
            // Accepted, already settled or refused for good.
            Ok(_) => return,
            Err(_) => Duration::ZERO,
        };
        sleep(backoff(attempt).max(least)).await;
    }
}
/// `None` leaves a command this version does not know unanswered.
async fn answer<H: Handler>(shared: &Shared<H>, command: &Value) -> Option<Value> {
    let mut answer = json!({"request_id":command["request_id"].as_str()?});
    if let Some(channel) = command["channel"].as_str() {
        answer["channel"] = json!(channel);
    }
    match command["command_type"].as_str() {
        Some("jsonrpc") => {}
        // Nothing is kept per session.
        Some("session_termination") => {
            answer["resp_type"] = json!("session_termination_response");
            answer["resp_code"] = json!(204);
            return Some(answer);
        }
        _ => {
            log::warn!("unsupported tunnel command type");
            return None;
        }
    }
    let request = &command["jsonrpc"];
    let id = request.get("id").cloned();
    let reply = if command["channel"].as_str().is_some_and(|c| c != "main") {
        refusal(&id, -32601, "Unknown channel")
    } else {
        let reply = shared.handler.call(request.clone()).await;
        reply.or_else(|| refusal(&id, -32603, "Unavailable"))
    };
    match reply {
        Some(reply) => {
            answer["resp_type"] = json!("jsonrpc_response");
            answer["resp_code"] = json!(200);
            answer["resp_headers"] = json!({"Content-Type":["application/json"]});
            answer["resp_json"] = reply;
        }
        None => {
            answer["resp_type"] = json!("notify_ack");
            answer["resp_code"] = json!(202);
        }
    }
    Some(answer)
}
/// Notifications have no answer to refuse.
fn refusal(id: &Option<Value>, code: i32, message: &str) -> Option<Value> {
    let id = id.as_ref()?;
    Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_ids_follow_the_published_format() {
        let id = "0123456789abcdef0123456789abcdef";
        assert!(valid_id(&format!("tunnel_{id}")));
        assert!(valid_id(&format!("tunnel_ab12_{id}")));
        for bad in ["", "tunnel_", "tunnel_abc", "tunnel_x/../y"] {
            assert!(!valid_id(bad));
        }
        assert!(!valid_id(&format!("tunnel_{}", id.to_uppercase())));
        assert!(!valid_id(id));
    }
    #[test]
    fn deadlines_follow_the_published_grammar() {
        for (text, wanted) in [
            ("30s", Duration::from_secs(30)),
            ("4500ms", Duration::from_millis(4500)),
            ("0s", Duration::ZERO),
            ("1m", Duration::from_secs(60)),
        ] {
            assert_eq!(lifetime(&json!(text)), wanted);
        }
        for bad in [
            json!("4.5s"),
            json!("-1s"),
            json!("1m30s"),
            json!(" 1s"),
            json!("30d"),
            json!("999999999999999999999999h"),
            json!(30),
            Value::Null,
        ] {
            assert_eq!(lifetime(&bad), DEADLINE);
        }
    }
    #[test]
    fn routing_hints_and_codes_are_checked() {
        let mut headers = HeaderMap::new();
        assert!(token(&headers).is_none());
        headers.insert(TOKEN, HeaderValue::from_static("opaque-1"));
        assert_eq!(token(&headers).unwrap(), "opaque-1");
        headers.append(TOKEN, HeaderValue::from_static("opaque-2"));
        assert!(token(&headers).is_none());
        headers.insert(TOKEN, HeaderValue::from_static("a,b"));
        assert!(token(&headers).is_none());
        let named = |c: &str| code(&json!({"error":{"code":c}}), StatusCode::FORBIDDEN);
        assert_eq!(named("tunnel_use_forbidden"), "tunnel_use_forbidden");
        assert_eq!(named("Bearer sk-secret"), "http_403");
    }
    #[test]
    fn retries_slow_down_to_a_minute() {
        for failures in 1..40 {
            let full = Duration::from_millis(500 << failures.min(7)).min(SLOWEST);
            let wait = backoff(failures);
            assert!(wait >= full / 2 && wait <= full);
        }
    }
}
