//! Signed deliveries to a callback supplied by an agent. The destination is
//! never trusted: HTTPS only, public addresses only, checked as each
//! connection is made, and no redirects or proxies. Nothing here is logged.
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::hmac;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

/// The most a delivery may weigh.
pub(super) const BODY_LIMIT: usize = 256 * 1024;
const ANSWER_LIMIT: usize = 4096;
const TIMEOUT: Duration = Duration::from_secs(10);
/// Shorter than the time a caller waits for its answer.
const DOWNLOAD: Duration = Duration::from_secs(40);
const PRIVATE: &str = "address_not_public";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Failure {
    pub reason: &'static str,
    /// Whether the same event may be tried again.
    pub retry: bool,
    pub after: Option<Duration>,
}
impl Failure {
    const fn new(reason: &'static str, retry: bool) -> Self {
        Self {
            reason,
            retry,
            after: None,
        }
    }
}

/// The signing key in a `whsec_` secret of 24 to 64 bytes.
pub(super) fn key(secret: &str) -> Option<Vec<u8>> {
    let key = STANDARD.decode(secret.strip_prefix("whsec_")?).ok()?;
    (24..=64).contains(&key.len()).then_some(key)
}

/// One Standard Webhooks signature per key, so a rotated secret overlaps.
pub(super) fn sign(keys: &[Vec<u8>], id: &str, timestamp: i64, body: &[u8]) -> String {
    let mut signed = format!("{id}.{timestamp}.").into_bytes();
    signed.extend_from_slice(body);
    keys.iter()
        .map(|key| {
            let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), &signed);
            format!("v1,{}", STANDARD.encode(tag.as_ref()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Tests and the offline demo reach a receiver on this Mac as `lab.test`, a
/// name that never resolves. Shipped builds have no such exception.
#[cfg(any(test, feature = "demo"))]
fn lab(url: &reqwest::Url) -> Option<reqwest::Url> {
    (url.host_str() == Some("lab.test")).then(|| {
        let mut local = reqwest::Url::parse("http://127.0.0.1").unwrap();
        let _ = local.set_port(url.port());
        local.set_path(url.path());
        local
    })
}
#[cfg(not(any(test, feature = "demo")))]
fn lab(_: &reqwest::Url) -> Option<reqwest::Url> {
    None
}

/// A callback that may be contacted, going by its text. Addresses behind the
/// name are checked by `Public` on each connection.
pub(super) fn allowed(text: &str) -> Option<reqwest::Url> {
    (text.len() <= 2048).then(|| secure(text)).flatten()
}
fn secure(text: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(text).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    if lab(&url).is_some() {
        return Some(url);
    }
    let named = host.contains('.')
        && !host.starts_with('[')
        && host.parse::<IpAddr>().is_err()
        && ![".localhost", ".local", ".internal", ".home.arpa", ".test"]
            .iter()
            .any(|suffix| host.ends_with(suffix));
    (named && url.port_or_known_default() == Some(443)).then_some(url)
}

pub(super) fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => public_v4(ip),
            None => public_v6(ip),
        },
    }
}
fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || a == 0
        // Multicast, reserved and broadcast.
        || a >= 224
        || (a == 100 && b & 0xc0 == 64)
        || (a == 198 && b & 0xfe == 18)
        || matches!(
            (a, b, c),
            (192, 0, 0) | (192, 0, 2) | (192, 88, 99) | (198, 51, 100) | (203, 0, 113)
        ))
}
fn public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    // Global unicast without protocol, documentation and 6to4 ranges.
    a & 0xe000 == 0x2000
        && !(a == 0x2001 && b < 0x200)
        && !(a == 0x2001 && b == 0xdb8)
        && a != 0x2002
        && !(a == 0x3fff && b < 0x1000)
}

/// The connection goes to the very addresses checked here, so a name cannot
/// change between the check and the connection.
struct Public;
impl reqwest::dns::Resolve for Public {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if found.is_empty() || !found.iter().all(|a| public(a.ip())) {
                return Err(PRIVATE.into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(super) fn client() -> Option<reqwest::Client> {
    crate::proxy::https_ready();
    reqwest::Client::builder()
        .user_agent("fs-whats-events")
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .dns_resolver(Arc::new(Public))
        .https_only(!cfg!(any(test, feature = "demo")))
        .connect_timeout(Duration::from_secs(5))
        .timeout(TIMEOUT)
        .pool_idle_timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(2)
        .build()
        .ok()
}

fn unreachable(error: &reqwest::Error) -> Failure {
    let mut text = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(cause) = source {
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    if text.contains(PRIVATE) {
        Failure::new(PRIVATE, false)
    } else if error.is_timeout() {
        Failure::new("timeout", true)
    } else if text.contains("ertificate") || text.contains("TLS") {
        Failure::new("tls_error", true)
    } else {
        Failure::new("connection_refused", true)
    }
}

fn refused(status: u16, after: Option<Duration>) -> Failure {
    let (reason, retry) = match status {
        300..=399 => ("redirect_refused", false),
        // The receiver wants neither this event nor a repeat.
        410 => ("http_410", false),
        413 => ("http_413", false),
        408 | 425 | 429 => ("http_4xx", true),
        400..=499 => ("http_4xx", false),
        _ => ("http_5xx", true),
    };
    Failure {
        reason,
        retry,
        after,
    }
}

/// Posts one signed body. A 2xx answers with the start of the response.
pub(super) async fn post(
    client: &reqwest::Client,
    url: &str,
    subscription: &str,
    keys: &[Vec<u8>],
    id: &str,
    body: Vec<u8>,
) -> Result<Vec<u8>, Failure> {
    if body.len() > BODY_LIMIT {
        return Err(Failure::new("too_large", false));
    }
    let url = allowed(url).ok_or(Failure::new(PRIVATE, false))?;
    let url = lab(&url).unwrap_or(url);
    // Every attempt is signed anew, with its own time.
    let timestamp = jiff::Timestamp::now().as_second();
    let signature = sign(keys, id, timestamp, &body);
    let mut response = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("webhook-id", id)
        .header("webhook-timestamp", timestamp.to_string())
        .header("webhook-signature", signature)
        .header("X-MCP-Subscription-Id", subscription)
        .body(body)
        .send()
        .await
        .map_err(|e| unreachable(&e))?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse().ok())
            .map(Duration::from_secs);
        return Err(refused(status, after));
    }
    let mut answer = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        answer.extend_from_slice(&chunk);
        if answer.len() > ANSWER_LIMIT {
            answer.truncate(ANSWER_LIMIT);
            break;
        }
    }
    Ok(answer)
}

/// Where ChatGPT keeps the files it hands to a tool. Other names under the same
/// domain serve pages made by third parties.
fn stored(host: &str) -> bool {
    let Some(name) = host.strip_suffix(".oaiusercontent.com") else {
        return false;
    };
    name == "files"
        || name.strip_prefix("sdmntpr").is_some_and(|region| {
            !region.is_empty() && region.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// Downloads a file ChatGPT handed over, under the same rules as a callback:
/// public HTTPS, no redirects, no proxies and nothing logged.
pub(super) async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let limit = crate::outgoing::LIMIT;
    let url = secure(url).ok_or("ChatGPT gave no valid download link for the file")?;
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let local = lab(&url);
    if local.is_none() && !stored(&host) {
        return Err(format!(
            "Files from {host} are not accepted, only from ChatGPT"
        ));
    }
    let failed = |error: reqwest::Error| {
        format!(
            "The file could not be downloaded: {}",
            unreachable(&error).reason
        )
    };
    let mut response = client
        .get(local.unwrap_or(url))
        .timeout(DOWNLOAD)
        .send()
        .await
        .map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(format!(
            "The file's link answered {status}. It may have expired"
        ));
    }
    let large = || "The file exceeds 64 MiB".to_owned();
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if bytes.len() + chunk.len() > limit {
            return Err(large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Confirms that the callback expects these deliveries.
pub(super) async fn verify(
    client: &reqwest::Client,
    url: &str,
    subscription: &str,
    key: Vec<u8>,
) -> Result<(), Failure> {
    let challenge = super::random();
    let id = format!("msg_verification_{}", &super::random()[..32]);
    let body = serde_json::json!({"type":"verification","challenge":challenge}).to_string();
    let answer = post(client, url, subscription, &[key], &id, body.into_bytes()).await?;
    let echoed = serde_json::from_slice::<serde_json::Value>(&answer).unwrap_or_default();
    // Comparing tags takes the same time wherever the texts differ.
    let once = hmac::Key::new(hmac::HMAC_SHA256, super::random().as_bytes());
    let tag = hmac::sign(
        &once,
        echoed["challenge"].as_str().unwrap_or_default().as_bytes(),
    );
    hmac::verify(&once, challenge.as_bytes(), tag.as_ref())
        .map_err(|_| Failure::new("challenge_failed", false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_match_the_standard_webhooks_vector() {
        let key = key("whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw").unwrap();
        let signed = |keys: &[Vec<u8>], body: &[u8]| {
            sign(keys, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1614265330, body)
        };
        let body = br#"{"test": 2432232314}"#;
        let expected = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";
        assert_eq!(signed(std::slice::from_ref(&key), body), expected);
        assert_ne!(signed(std::slice::from_ref(&key), b"{}"), expected);
        let other = vec![7; 24];
        assert_ne!(signed(std::slice::from_ref(&other), body), expected);
        // Both keys sign while a secret rotates.
        let both = signed(&[key, other], body);
        assert_eq!(both.split(' ').count(), 2);
        assert!(both.starts_with(expected));
    }
    #[test]
    fn secrets_must_hold_24_to_64_bytes() {
        for (length, valid) in [(23, false), (24, true), (64, true), (65, false)] {
            let secret = format!("whsec_{}", STANDARD.encode(vec![1; length]));
            assert_eq!(key(&secret).is_some(), valid, "{length}");
        }
        assert!(key("MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw").is_none());
        assert!(key("whsec_not base64").is_none());
    }
    #[test]
    fn only_public_https_names_are_accepted() {
        assert!(allowed("https://receiver.example.com/mcp-events/one?a=b").is_some());
        for url in [
            "http://receiver.example.com/a",
            "https://user:pass@receiver.example.com/a",
            "https://receiver.example.com/a#b",
            "https://receiver.example.com:8443/a",
            "https://localhost/a",
            "https://localhost./a",
            "https://mac.local/a",
            "https://service.internal/a",
            "https://intranet/a",
            "https://127.0.0.1/a",
            "https://2130706433/a",
            "https://0x7f.1/a",
            "https://8.8.8.8/a",
            "https://[::1]/a",
            "https://[2606:4700::1]/a",
            "ftp://receiver.example.com/a",
            "file:///etc/hosts",
            "",
        ] {
            assert!(allowed(url).is_none(), "{url}");
        }
    }
    #[test]
    fn files_come_only_from_chatgpt_storage() {
        for host in ["files", "sdmntprwestus", "sdmntpreastus2"] {
            assert!(stored(&format!("{host}.oaiusercontent.com")), "{host}");
        }
        for host in [
            "oaiusercontent.com",
            "sdmntpr.oaiusercontent.com",
            "app.web-sandbox.oaiusercontent.com",
            "a.sdmntprwestus.oaiusercontent.com",
            "files.oaiusercontent.com.example.com",
            "filesoaiusercontent.com",
            "example.com",
        ] {
            assert!(!stored(host), "{host}");
        }
    }
    #[test]
    fn private_and_reserved_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.9",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2001:db8::1",
            "2001::1",
            "2002:7f00:1::1",
            "3fff::1",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "104.18.0.1", "2606:4700::1111"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
    }
    #[tokio::test]
    async fn names_that_lead_to_this_mac_are_refused_when_connecting() {
        use reqwest::dns::Resolve;
        // What a rebinding name would answer at delivery time.
        assert!(Public.resolve("localhost".parse().unwrap()).await.is_err());
        let failed = client()
            .unwrap()
            .get("http://localhost:9/")
            .send()
            .await
            .unwrap_err();
        assert_eq!(unreachable(&failed), Failure::new(PRIVATE, false));
    }
    #[test]
    fn permanent_answers_are_not_retried() {
        for status in [301, 307, 400, 401, 403, 404, 410, 413] {
            assert!(!refused(status, None).retry, "{status}");
        }
        for status in [408, 425, 429, 500, 502, 503, 504] {
            assert!(refused(status, None).retry, "{status}");
        }
    }
}
