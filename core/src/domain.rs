//! Domain types of the account's runtime state: nothing here draws or
//! knows about a window.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::backend::{Backend, LinkStatus};
#[cfg(any(test, feature = "test-support"))]
use crate::model::Scroll;
use crate::model::{
    AccountId, Chat, ChatActivity, ChatId, ComposerMention, Contact, Delivery, Label, MediaState,
    Message, PAGE, StatusUpdate, StickerPack,
};
use crate::paths::AccountDirs;
use crate::settings::AccountSettings;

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
    /// Only the windowless fixture caches egui geometry. The height each
    /// row last took, keyed by message id, so the transcript
    /// can skip rows far from the viewport instead of laying them out.
    #[cfg(any(test, feature = "test-support"))]
    pub rows: HashMap<String, RowHeight>,
    /// The keyboard page, Home, or End scroll under way in the message list.
    #[cfg(any(test, feature = "test-support"))]
    pub key_scroll: Option<KeyScroll>,
    /// The message that was first when older history was asked for, so the
    /// transcript can keep it where the reader was looking when the page
    /// lands rather than jumping up to the new rows above it.
    pub keep_place: Option<String>,
    /// Whether the reader moved the transcript themselves (wheel, trackpad,
    /// scroll bar, keys, a drag at its edge) since it last stuck to the end.
    /// Only then is reaching its top their ask for older messages: the unread
    /// divider also leaves the view near the top of a short chat (#1375).
    pub reader_moved: bool,
}

#[cfg(any(test, feature = "test-support"))]
/// A keyboard scroll the message list eases through, one instant step per
/// frame.
#[derive(Clone, Copy, Debug)]
pub struct KeyScroll {
    pub kind: Scroll,
    /// For PgUp/PgDn, the signed `scroll_with_delta` distance still to cover.
    pub remaining: f32,
    /// `ui.input().time` when it started.
    start: f64,
    duration: f32,
    /// The eased progress already applied, from 0 to 1.
    progress: f32,
}

#[cfg(any(test, feature = "test-support"))]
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

#[cfg(any(test, feature = "test-support"))]
/// A transcript row's height as last laid out or estimated.
#[derive(Clone, Copy, Debug)]
pub struct RowHeight {
    pub height: f32,
    /// The frame pass the row was last laid out in; `None` for an estimate.
    pub pass: Option<u64>,
}

impl Conversation {
    pub fn merge(&mut self, incoming: Vec<Message>, older: bool) {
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
    pub fn trim_history(&mut self) {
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
        #[cfg(any(test, feature = "test-support"))]
        {
            self.key_scroll = None;
        }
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

    pub fn sort(&mut self) {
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

#[cfg(any(test, feature = "test-support"))]
/// The cubic ease-out curve (the same curve the interface's toolkit uses).
fn cubic_out(t: f32) -> f32 {
    let t = 1.0 - t;
    1.0 - t * t * t
}

/// How old a remembered chat picture may be before opening the chat asks
/// WhatsApp for it again. A picture changed on the phone then shows without
/// waiting out the worker's day-long cache.
pub const AVATAR_REVALIDATE: Duration = Duration::from_secs(15 * 60);

/// A status draft as the composer holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusDraft {
    pub text: String,
    pub background: u32,
    pub image: Option<PathBuf>,
    pub caption: String,
}

/// One account's domain state: what the protocol and the archive say, with
/// no window and no drawing cache. `Account` holds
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
    pub played_told: HashSet<String>,
    pub account_privacy: crate::privacy::Snapshot,
    pub blocklist: crate::blocking::Blocklist,
    pub reported_online: Option<bool>,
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
    pub settings: AccountSettings,
    pub settings_dirty: bool,
    /// The background-history state last sent to this account's worker: the
    /// switch and the chat on screen.
    pub prefetch_sent: Option<(bool, Option<ChatId>)>,
    pub chat_export: Option<(u64, crate::archive::chat_export::Counts)>,
    pub chat_export_sequence: u64,
    pub chat_export_allowed_sent: Option<bool>,
    pub draft_mentions: HashMap<ChatId, Vec<ComposerMention>>,
    pub avatars: HashMap<String, Option<PathBuf>>,
    pub avatar_requests: HashSet<String>,
    pub avatars_full: HashMap<String, Option<PathBuf>>,
    pub avatar_full_requests: HashSet<String>,
    /// When each picture was last revalidated, by id and size, so opening a
    /// chat again within `AVATAR_REVALIDATE` does not ask WhatsApp again.
    pub avatar_revalidations: HashMap<(String, bool), Instant>,
    pub stickers: Vec<PathBuf>,
    pub stickers_received: Vec<PathBuf>,
    pub stickers_saved: Vec<PathBuf>,
    pub sticker_packs: Vec<StickerPack>,
    pub stickers_pending: bool,
    pub sticker_import_pending: bool,
    pub poll_creating: bool,
    pub new_contact_pending: bool,
    pub new_contact_sequence: u64,
    pub new_contact_request: Option<u64>,
    pub new_group_sequence: u64,
    /// Only the latest CreateGroup result can complete the pending request.
    pub new_group_request: Option<u64>,
    /// The post in flight, by its attempt number, with the draft it carries:
    /// kept until its answer, so a failed post leaves the draft to retry and
    /// a late answer to an older attempt changes nothing.
    pub status_posting: Option<(u64, StatusDraft)>,
    /// The last post attempt's number.
    pub status_attempt: u64,
}

impl AccountCore {
    pub fn new(
        id: AccountId,
        dirs: AccountDirs,
        settings: AccountSettings,
        backend: Backend,
    ) -> Self {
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
            settings,
            settings_dirty: false,
            prefetch_sent: None,
            chat_export: None,
            chat_export_sequence: 0,
            chat_export_allowed_sent: None,
            draft_mentions: HashMap::new(),
            avatars: HashMap::new(),
            avatar_requests: HashSet::new(),
            avatars_full: HashMap::new(),
            avatar_full_requests: HashSet::new(),
            avatar_revalidations: HashMap::new(),
            stickers: Vec::new(),
            stickers_received: Vec::new(),
            stickers_saved: Vec::new(),
            sticker_packs: Vec::new(),
            stickers_pending: false,
            sticker_import_pending: false,
            poll_creating: false,
            new_contact_pending: false,
            new_contact_sequence: 0,
            new_contact_request: None,
            new_group_sequence: 0,
            new_group_request: None,
            status_posting: None,
            status_attempt: 0,
        }
    }

    /// Whether the device has linked data, including while offline.
    pub fn is_linked(&self) -> bool {
        matches!(
            self.link,
            LinkStatus::Connected | LinkStatus::Connecting | LinkStatus::Disconnected { .. }
        ) || (!self.chats.is_empty() && !matches!(self.link, LinkStatus::LoggedOut))
    }

    /// The unread count: unarchived, unmuted, unlocked chats that look
    /// unread. WhatsApp counts chats here, not the messages inside them.
    pub fn unread_chat_count(&self) -> u32 {
        let now = crate::util::now();
        let chats = self
            .chats
            .iter()
            .filter(|chat| {
                !chat.archived && !chat.locked && !chat.muted(now) && chat.looks_unread()
            })
            .count();
        u32::try_from(chats).unwrap_or(u32::MAX)
    }

    /// Drop vanished files in both sizes, keeping known missing pictures.
    pub fn forget_missing_avatars(&mut self) {
        for pictures in [&mut self.avatars, &mut self.avatars_full] {
            pictures.retain(|_, path| path.as_ref().is_none_or(|path| path.is_file()));
        }
    }

    /// Returns or requests a cached profile picture from this account.
    pub fn avatar(&mut self, id: &str) -> Option<PathBuf> {
        if let Some(known) = self.avatars.get(id) {
            return known.clone();
        }
        if self.avatar_requests.insert(id.to_owned()) {
            self.backend.send(crate::backend::Command::FetchAvatar {
                id: id.to_owned(),
                full: false,
                force: false,
            });
        }
        None
    }

    /// Asks WhatsApp for a chat's picture again when the remembered copy is
    /// old, so a picture changed on the phone shows without waiting out the
    /// cache. A forced lookup shows the cached picture first, and opening the
    /// chat again within `AVATAR_REVALIDATE` does not ask again (#1062).
    pub fn revalidate_avatar(&mut self, id: &str, full: bool, now: Instant) {
        let remembered = if full {
            &self.avatars_full
        } else {
            &self.avatars
        };
        let age = remembered
            .get(id)
            .and_then(Option::as_ref)
            .and_then(|path| path.metadata().ok())
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.elapsed().ok());
        if age.is_some_and(|age| age < AVATAR_REVALIDATE) {
            return;
        }
        if self
            .avatar_revalidations
            .get(&(id.to_owned(), full))
            .is_some_and(|last| now.duration_since(*last) < AVATAR_REVALIDATE)
        {
            return;
        }
        self.avatar_revalidations.insert((id.to_owned(), full), now);
        let requests = if full {
            &mut self.avatar_full_requests
        } else {
            &mut self.avatar_requests
        };
        requests.insert(id.to_owned());
        self.backend.send(crate::backend::Command::FetchAvatar {
            id: id.to_owned(),
            full,
            force: true,
        });
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_dirty = true;
    }

    /// Hands the account's settings to the app's file writer.
    pub fn save_settings(&mut self, files: &fastframe_file::Writer) {
        self.settings_dirty = false;
        if let Err(error) = self.settings.save_to(files, &self.dirs.settings_file()) {
            log::warn!("could not save account settings: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Command;

    #[test]
    fn avatar_requests_are_deduplicated_per_account_without_a_window() {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path());
        for slot in ["1", "2"] {
            let id = AccountId(slot.into());
            let (backend, mut commands) = Backend::recording();
            let mut core = AccountCore::new(
                id.clone(),
                dirs.account(&id),
                AccountSettings::default(),
                backend,
            );
            for _ in 0..2 {
                assert_eq!(core.avatar("contact"), None);
            }
            assert!(matches!(commands.try_recv(), Ok(Command::FetchAvatar {
                id, full: false, force: false
            }) if id == "contact"));
            assert!(commands.try_recv().is_err());
        }
    }
}
