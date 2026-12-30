use super::*;
use keyring_core::api::CredentialStoreApi;
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub fn random() -> String {
    let mut buf = [0; 32];
    SystemRandom::new()
        .fill(&mut buf)
        .expect("system randomness");
    hex(&buf)
}
pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[derive(Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default)]
    pub tunnel: super::tunnel::Config,
    pub enabled: bool,
    #[serde(default)]
    pub seen: VecDeque<String>,
    pub clients: Vec<Client>,
    pub model: Option<std::path::PathBuf>,
}
#[derive(Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub name: String,
    pub remote: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<String>,
    pub scopes: Vec<Grant>,
    #[serde(skip)]
    pub secret: String,
}
#[derive(Serialize, Deserialize)]
pub struct Grant {
    pub account: String,
    pub chats: HashSet<String>,
    // None preserves the original fixed allowlist. Never reinterpret old grants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<HashSet<String>>,
    // Only the last digits are needed to identify a future exception in the owner UI.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub phone_hints: HashMap<String, String>,
    pub caps: HashSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<media::SelectedFile>,
}

pub(super) fn keychain(name: &str) -> keyring_core::Result<keyring_core::Entry> {
    apple_native_keyring_store::keychain::Store::new()?.build(
        "com.gitlares.fswhats.mcp",
        name,
        None,
    )
}

impl Client {
    pub fn entry(&self) -> keyring_core::Result<keyring_core::Entry> {
        keychain(&self.id)
    }
    /// The client that arrives through the owner's tunnel.
    pub fn tunnel(&self) -> bool {
        self.launcher.as_deref() == Some(super::tunnel::LAUNCHER)
    }
    pub fn handle(&self, parts: &[&str]) -> String {
        let mut h =
            hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes()));
        for part in parts {
            h.update(&(part.len() as u64).to_be_bytes());
            h.update(part.as_bytes());
        }
        hex(h.sign().as_ref())
    }
    pub fn account(&self, a: &Account) -> Option<String> {
        let me = a.me.as_deref().filter(|s| !s.is_empty())?;
        if matches!(
            a.link,
            crate::backend::LinkStatus::LoggedOut
                | crate::backend::LinkStatus::Unlinked { .. }
                | crate::backend::LinkStatus::Failed(_)
        ) {
            return None;
        }
        Some(self.handle(&["account", a.id.as_str(), me]))
    }
    pub fn chat(&self, account: &str, c: &Chat) -> String {
        self.handle(&["chat", account, &c.id])
    }
    pub fn allows(&self, account: &str, chat: &str, cap: &str) -> bool {
        self.scopes.iter().any(|g| {
            g.account == account
                && match &g.excluded {
                    Some(excluded) => g.chats.is_empty() && !excluded.contains(chat),
                    None => g.chats.contains(chat),
                }
                && (cap.is_empty() || g.caps.contains(cap))
        })
    }
    // A subscription can start before the first eligible conversation exists.
    pub fn follows_new_chats(&self, account: &str) -> bool {
        self.scopes.iter().any(|g| {
            g.account == account
                && g.excluded.is_some()
                && g.chats.is_empty()
                && g.caps.contains("monitor")
        })
    }
    pub fn eligible(&self, account: &str, c: &Chat, cap: &str) -> bool {
        !c.locked && self.allows(account, &self.chat(account, c), cap)
    }
}

// Keep meeting dates and times usable without making an exception for
// arbitrary strings of digits. Validate the entire candidate, including year.
fn meeting_time(seq: &str) -> bool {
    let mut words = seq
        .trim_end_matches(['.', ',', '!', '?', ';', ' '])
        .split_whitespace();
    let Some(date) = words.next() else {
        return false;
    };
    let mut parts = date.split(['/', '-']);
    let (Some(a), Some(month), Some(b), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (year, day) = if a.len() == 4 { (a, b) } else { (b, a) };
    if year.len() != 4
        || month.len() > 2
        || day.len() > 2
        || !date
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'/'))
    {
        return false;
    }
    let (Ok(year @ 1900..=2100), Ok(month), Ok(day)) =
        (year.parse::<i16>(), month.parse::<i8>(), day.parse::<i8>())
    else {
        return false;
    };
    if jiff::civil::Date::new(year, month, day).is_err() {
        return false;
    }
    match words.next() {
        None => true,
        Some(time) => {
            words.next().is_none()
                && time.len() == 5
                && time.contains(':')
                && time.parse::<jiff::civil::Time>().is_ok()
        }
    }
}

// An authorized number is returned only in the explicit contact field.
// Redact number-like runs even across spaces, punctuation and invisible characters.
pub fn mask(text: &str) -> String {
    let mut out = String::new();
    let mut seq = String::new();
    let mut digits = 0;
    let flush = |out: &mut String, s: &mut String, n: &mut usize| {
        if *n >= 6 && !meeting_time(s) {
            out.push_str("[phone]");
            if s.ends_with(' ') {
                out.push(' ')
            }
        } else {
            out.push_str(s)
        }
        *n = 0;
        s.clear();
    };
    for ch in text.chars().take(4096) {
        if ch.is_numeric() {
            digits += 1;
            seq.push(ch)
        } else if ch == '+' || (!seq.is_empty() && !ch.is_alphabetic()) {
            seq.push(ch)
        } else {
            flush(&mut out, &mut seq, &mut digits);
            out.push(ch)
        }
    }
    flush(&mut out, &mut seq, &mut digits);
    out
}

pub fn describe(c: &Chat, a: &Account, client: &Client, account: &str) -> Value {
    let handle = client.chat(account, c);
    let mut row = json!({"chat":handle,"name":mask(&c.name),"kind":c.kind});
    if client.allows(account, &handle, "discover") {
        row["unread"] = json!(c.unread);
        row["marked_unread"] = json!(c.marked_unread);
        row["last_activity"] = json!(c.last_activity);
    }
    if client.allows(account, &handle, "contacts.read") && c.kind == crate::model::ChatKind::Direct
    {
        let person = a.contacts.get(&c.id);
        row["contact"] = json!({"phone":c.phone().filter(|p|!p.is_empty()).map(|p|format!("+{p}")),
            "full_name":person.and_then(|p|p.full_name.as_deref()).map(mask),
            "first_name":person.and_then(|p|p.first_name.as_deref()).map(mask),
            "push_name":person.and_then(|p|p.push_name.as_deref()).map(mask),
            "saved":person.is_some_and(|p|p.saved)});
    }
    row
}
