//! Domain types of the account's runtime state: nothing here draws or
//! knows about a window.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::backend::{Backend, LinkStatus};
use crate::model::{
    AccountId, Chat, ChatActivity, ChatId, Contact, Delivery, Label, MediaState, Message, PAGE,
    Scroll, StatusUpdate,
};
use crate::paths::AccountDirs;

/// Loaded chat history and paging state.
#[derive(Default)]
pub struct Conversation {
    pub messages: Vec<Message>,
    /// Whether the local archive has no earlier messages.
    pub complete: bool,
    pub loading_older: bool,
    /// Whether the initial page was requested.
    pub requested: bool,
    /// Whether a phone history request is active.
    pub fetching_phone: bool,
    /// Whether the active phone request is the reader's own (see
    /// [`crate::backend::Command::FetchOlder`]).
    pub phone_explicit: bool,
    /// Whether phone history is exhausted or unavailable.
    pub phone_exhausted: bool,
    /// Last phone response time for request throttling.
    pub phone_answered: Option<Instant>,
    /// Consecutive empty phone responses used for backoff.
    pub phone_misses: u32,
    /// Whether messages arrived after the latest phone request.
    pub phone_delivered: bool,
    /// The height each row last took, keyed by message id, so the transcript
    /// can skip rows far from the viewport instead of laying them out.
    pub(crate) rows: HashMap<String, RowHeight>,
    /// The keyboard page, Home, or End scroll under way in the message list.
    pub(crate) key_scroll: Option<KeyScroll>,
    /// The message that was first when older history was asked for, so the
    /// transcript can keep it where the reader was looking when the page
    /// lands rather than jumping up to the new rows above it.
    pub(crate) keep_place: Option<String>,
    /// Whether the reader moved the transcript themselves (wheel, trackpad,
    /// scroll bar, keys, a drag at its edge) since it last stuck to the end.
    /// Only then is reaching its top their ask for older messages: the unread
    /// divider also leaves the view near the top of a short chat (#1375).
    pub(crate) reader_moved: bool,
}

/// A keyboard scroll the message list eases through, one instant step per
/// frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KeyScroll {
    pub kind: Scroll,
    /// For PgUp/PgDn, the signed `scroll_with_delta` distance still to cover.
    pub remaining: f32,
    /// `ui.input().time` when it started.
    start: f64,
    duration: f32,
    /// The eased progress already applied, from 0 to 1.
    progress: f32,
}

impl KeyScroll {
    pub fn new(kind: Scroll, remaining: f32, start: f64, duration: f32) -> Self {
        Self {
            kind,
            remaining,
            start,
            duration,
            progress: 0.0,
        }
    }

    /// Advances the easing to `now` and returns the share of the distance
    /// still to cover that this frame moves: all of it once time is up. A
    /// pass redone in the same frame gets 0.
    pub fn advance(&mut self, now: f64) -> f32 {
        let t = ((now - self.start) / f64::from(self.duration)).clamp(0.0, 1.0) as f32;
        if t >= 1.0 || self.progress >= 1.0 {
            self.progress = 1.0;
            return 1.0;
        }
        // Ease out: a scroll a held key restarts still moves at once.
        let eased = cubic_out(t);
        let fraction = (eased - self.progress) / (1.0 - self.progress);
        self.progress = eased;
        fraction
    }

    pub fn done(&self) -> bool {
        self.progress >= 1.0
    }
}

/// A transcript row's height as last laid out or estimated.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowHeight {
    pub height: f32,
    /// The frame pass the row was last laid out in; `None` for an estimate.
    pub pass: Option<u64>,
}

impl Conversation {
    pub(crate) fn merge(&mut self, incoming: Vec<Message>, older: bool) {
        // Prepend new older rows, but refresh duplicates too: on-demand
        // history can supply edits and phone ordering absent from our archive.
        // Live delivery is usually a single message. Don't clone every
        // historical id or re-sort an already ordered transcript for it.
        if incoming.len() == 1 {
            let message = incoming.into_iter().next().unwrap();
            if let Some(existing) = self.message_mut(&message.id) {
                let changed = (existing.timestamp, existing.history_order)
                    != (message.timestamp, message.history_order);
                Self::refresh(existing, message);
                if changed {
                    self.sort();
                }
            } else if !older
                && self.messages.last().is_none_or(|last| {
                    (last.timestamp, last.history_order.unwrap_or(i64::MAX))
                        <= (message.timestamp, message.history_order.unwrap_or(i64::MAX))
                })
            {
                self.messages.push(message);
            } else {
                self.messages.push(message);
                if older {
                    self.messages.rotate_right(1);
                }
                self.sort();
            }
            return;
        }
        if incoming.is_empty() {
            return;
        }
        let old_len = self.messages.len();
        // Index just the incoming page. Borrow its IDs until we have a
        // destination for every row, including duplicates within the page.
        let mut positions: HashMap<_, _> = incoming.iter().map(|m| (m.id.as_str(), None)).collect();
        for (index, existing) in self.messages.iter().enumerate() {
            if let Some(slot) = positions.get_mut(existing.id.as_str()) {
                *slot = Some(index);
            }
        }
        let mut added = 0;
        let mut targets = Vec::with_capacity(incoming.len());
        for message in &incoming {
            let slot = positions
                .get_mut(message.id.as_str())
                .expect("indexed above");
            targets.push(*slot.get_or_insert_with(|| {
                let index = old_len + added;
                added += 1;
                index
            }));
        }
        drop(positions);
        if old_len == 0 {
            self.messages.reserve_exact(added);
        } else {
            self.messages.reserve(added);
        }
        for (message, index) in incoming.into_iter().zip(targets) {
            if index == self.messages.len() {
                self.messages.push(message);
            } else {
                Self::refresh(&mut self.messages[index], message);
            }
        }
        if older {
            self.messages.rotate_right(added);
        }
        self.sort();
    }

    /// Keep a full recent page so reopening is instant. Earlier rows can
    /// be paged back from the local archive using the first retained id.
    pub(crate) fn trim_history(&mut self) {
        if !self.requested
            || self.loading_older
            || self.fetching_phone
            || self.messages.len() <= PAGE
        {
            return;
        }
        let mut cut = self.messages.len() - PAGE;
        // Do not split a timestamp across an archive page boundary.
        while cut > 0 && self.messages[cut - 1].timestamp == self.messages[cut].timestamp {
            cut -= 1;
        }
        if cut == 0
            || self.messages[..cut].iter().any(|m| {
                matches!(m.status, Delivery::Pending | Delivery::Failed)
                    || m.content
                        .media()
                        .is_some_and(|media| media.state != MediaState::Idle)
            })
        {
            return;
        }
        self.messages.drain(..cut);
        self.complete = false;
        self.keep_place = None;
        self.key_scroll = None;
    }

    fn refresh(existing: &mut Message, message: Message) {
        let mut old = std::mem::replace(existing, message);
        // Preserve downloads in progress and files absent from a refreshed row.
        if let (Some(previous), Some(media)) =
            (old.content.media_mut(), existing.content.media_mut())
            && media.path.is_none()
        {
            media.state = std::mem::take(&mut previous.state);
            media.path = previous.path.take();
        }
    }

    pub(crate) fn sort(&mut self) {
        self.messages
            .sort_by_key(|message| (message.timestamp, message.history_order.unwrap_or(i64::MAX)));
    }

    pub fn message_mut(&mut self, id: &str) -> Option<&mut Message> {
        self.messages.iter_mut().find(|message| message.id == id)
    }

    pub fn message(&self, id: &str) -> Option<&Message> {
        self.messages.iter().find(|message| message.id == id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Presence {
    pub online: bool,
    pub last_seen: Option<i64>,
}

/// The cubic ease-out curve (the same curve the interface's toolkit uses).
fn cubic_out(t: f32) -> f32 {
    let t = 1.0 - t;
    1.0 - t * t * t
}

/// One account's domain state: what the protocol and the archive say, with
/// no window and no drawing cache. [`crate::account::Account`] holds
/// one and dereferences to it, so readers keep writing `account.chats`.
pub struct AccountCore {
    pub chats: Vec<Chat>,
    pub contacts: HashMap<String, Contact>,
    pub conversations: HashMap<ChatId, Conversation>,
    pub drafts: HashMap<ChatId, String>,
    /// How far each downloading attachment has got, by chat and message, as
    /// the worker last said.
    pub download_progress: HashMap<ChatId, HashMap<String, u8>>,
    /// Files going out, oldest first, for the strip above the composer.
    pub uploads: Vec<crate::model::Upload>,
    pub labels: Vec<Label>,
    /// Starred messages, newest star first.
    pub starred: Vec<crate::archive::Starred>,
    /// Ids of the starred messages of each chat, for the mark in the
    /// conversation. Filled when a chat opens and on every confirmed star.
    pub stars: HashMap<ChatId, HashSet<String>>,
    /// Ids of each chat's pinned messages, for its menu and its bubble mark.
    pub pins: HashMap<ChatId, HashSet<String>>,
    /// Active pins of each chat, for the line under its header.
    pub chat_pins: HashMap<ChatId, Vec<crate::archive::Pinned>>,
    /// Chats this account may pin; WhatsApp Plus raises it once known.
    pub pin_limit: usize,
    pub id: AccountId,
    pub dirs: AccountDirs,
    pub backend: Backend,
    pub link: LinkStatus,
    pub syncing: bool,
    pub sync_percent: Option<u32>,
    pub me: Option<String>,
    pub me_lid: Option<String>,
    pub me_name: Option<String>,
    pub me_about: Option<String>,
    /// The phone's "Disable link previews", for this account.
    pub link_previews_disabled: bool,
    /// This account's media cache as last measured, for Settings. `None`
    /// until a measurement succeeds, so a failed one shows no numbers
    /// rather than zeroes.
    pub storage_stats: Option<crate::model::StorageStats>,
    /// The measurement being waited for; an older answer is dropped.
    pub storage_token: u64,
    /// Whether the media cache is being emptied.
    pub storage_clearing: bool,
    pub typing: HashMap<ChatId, Vec<(String, ChatActivity, Instant)>>,
    pub presence: HashMap<String, Presence>,
    pub account_receipts_off: bool,
    pub(crate) played_told: HashSet<String>,
    pub account_privacy: crate::privacy::Snapshot,
    pub blocklist: crate::blocking::Blocklist,
    pub(crate) reported_online: Option<bool>,
    pub poll_voting: HashSet<(ChatId, String)>,
    pub interactive_sending: HashSet<(ChatId, String)>,
    pub group_saving: HashSet<ChatId>,
    /// Chats whose disappearing-timer change is on its way to WhatsApp. The
    /// control stays disabled and the old timer stays visible until it lands.
    pub timer_saving: HashSet<ChatId>,
    /// The call entries the Calls page lists, newest first, once read.
    pub call_log: Vec<Message>,
    pub call_log_loaded: bool,
    /// The status updates the Updates page lists, newest first, once read.
    pub statuses: Vec<StatusUpdate>,
    pub statuses_loaded: bool,
    /// The video statuses already asked for when the viewer reached them,
    /// so a post drawn every frame asks once.
    pub status_videos_asked: std::collections::HashSet<String>,
    /// Participating WhatsApp Communities and their linked subgroups.
    pub communities: Vec<crate::model::CommunityInfo>,
    /// Whether a community refresh is currently in flight.
    pub communities_loading: bool,
    /// Subgroups whose join request is currently in flight.
    pub joining_subgroups: HashSet<ChatId>,
    // FIELDS
}

impl AccountCore {
    pub(crate) fn new(id: AccountId, dirs: AccountDirs, backend: Backend) -> Self {
        Self {
            chats: Vec::new(),
            contacts: HashMap::new(),
            conversations: HashMap::new(),
            drafts: HashMap::new(),
            download_progress: HashMap::new(),
            uploads: Vec::new(),
            labels: Vec::new(),
            starred: Vec::new(),
            stars: HashMap::new(),
            pins: HashMap::new(),
            chat_pins: HashMap::new(),
            pin_limit: crate::backend::PINNED_CHATS,
            id,
            dirs,
            backend,
            link: LinkStatus::Starting,
            syncing: false,
            sync_percent: None,
            me: None,
            me_lid: None,
            me_name: None,
            me_about: None,
            link_previews_disabled: false,
            storage_stats: None,
            storage_token: 0,
            storage_clearing: false,
            typing: HashMap::new(),
            presence: HashMap::new(),
            account_receipts_off: false,
            played_told: HashSet::new(),
            account_privacy: crate::privacy::Snapshot::default(),
            blocklist: Default::default(),
            reported_online: None,
            poll_voting: HashSet::new(),
            interactive_sending: HashSet::new(),
            group_saving: HashSet::new(),
            timer_saving: HashSet::new(),
            call_log: Vec::new(),
            call_log_loaded: false,
            statuses: Vec::new(),
            statuses_loaded: false,
            status_videos_asked: std::collections::HashSet::new(),
            communities: Vec::new(),
            communities_loading: false,
            joining_subgroups: HashSet::new(),
            // INITS
        }
    }
}
