//! One linked WhatsApp number inside the process.
//!
//! The window's [`crate::app::App`] owns a list of these. Views draw the
//! active account through `App`'s `Deref`. Each account has its own backend
//! thread, archive, and folders.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use crate::app::AttachmentDraft;
use crate::backend::{Backend, Waker};
use crate::domain::AccountCore;
use crate::model::{AccountId, ChatFilter, ChatId, Message, PollDraft};
use crate::paths::{AccountDirs, AppDirs};
use crate::settings::AccountSettings;

/// One WhatsApp account's runtime state.
pub struct Account {
    /// The domain state, free of any drawing type (see [`AccountCore`]).
    pub(crate) core: AccountCore,
    #[cfg(any(test, feature = "demo"))]
    pub(crate) demo_archive: Option<Box<crate::archive::Archive>>,
    pub open_chat: Option<ChatId>,
    pub scroll_chat_into_view: Option<ChatId>,
    /// Whether the open chat had a draft when opened. Keep its list priority
    /// stable while the reader types, clears, or sends that draft.
    pub(crate) open_draft_priority: bool,
    /// The staged previews still own renderer textures.
    pub(crate) attachment_drafts: HashMap<ChatId, AttachmentDraft>,
    pub search: String,
    pub search_selected: Option<ChatId>,
    pub search_hits: Vec<Message>,
    /// When the text last typed into the chat list's search is scanned for.
    /// Waiting out the typing makes a word cost one scan, not one per letter.
    pub search_due: Option<Instant>,
    /// Normalized forms of the names and previews the chat list's search
    /// compares, keyed by the text they came from. Normalizing ICU text costs
    /// microseconds, and repeating it for every chat on every frame made the
    /// whole window slow for as long as the search was open.
    pub search_keys: RefCell<HashMap<String, String>>,
    pub sticker_link: String,
    pub poll_draft: PollDraft,
    /// What the location dialog has to read, cleared when it opens.
    pub location_draft: String,
    pub schedules: crate::ui::scheduled::Schedules,
    /// The contact sheets: the search, and the people or chats checked.
    pub share_search: String,
    pub share_picked: Vec<String>,
    pub contact_edit: Option<(String, String)>,
    pub new_contact_phone: String,
    pub new_contact_name: String,
    pub new_contact_last: String,
    pub(crate) new_contact_dialog_request: Option<u64>,
    /// The group being put together in the New chat dialog, if any.
    pub new_group: Option<crate::new_group::Draft>,
    pub pair_phone: String,
    pub show_archived: bool,
    pub chat_filter: ChatFilter,
    /// The chip the Calls page's history shows.
    pub call_filter: crate::model::CallFilter,
    pub show_starred: bool,
    /// A starred row asked to reply: the quote starts once the message it
    /// points at is loaded, because the composer drops a quote whose message
    /// has not arrived yet.
    pub reply_when_loaded: Option<(ChatId, String)>,
    /// The call history row last picked on the Calls page, whose chat shows
    /// beside the list: its chat and its first call.
    pub picked_call: Option<(ChatId, String)>,
    /// Whether the new-call list covers the call history.
    pub new_call: bool,
    /// What the Calls list's search field holds.
    pub calls_search: String,
    /// What the new-call list's search field holds.
    pub new_call_search: String,
    /// The poster whose statuses the viewer shows, and where in them it is.
    pub status_viewer: Option<ChatId>,
    pub status_index: usize,
    /// Whether the composer for a new status is open, with its text,
    /// background, and picked picture and caption.
    pub status_composing: bool,
    pub status_text: String,
    pub status_background: u32,
    pub status_image: Option<PathBuf>,
    pub status_caption: String,
    /// The picture pick asking now: only its answer fills the draft.
    pub status_pick_token: u64,
    /// The community currently selected in the Communities tab.
    pub selected_community: Option<ChatId>,
    /// Search text in the Communities tab.
    pub communities_search: String,
}

impl std::ops::Deref for Account {
    type Target = AccountCore;
    fn deref(&self) -> &AccountCore {
        &self.core
    }
}

impl std::ops::DerefMut for Account {
    fn deref_mut(&mut self) -> &mut AccountCore {
        &mut self.core
    }
}

pub use crate::domain::StatusDraft;

impl Account {
    /// The composer's status draft as it is now.
    pub fn status_draft(&self) -> StatusDraft {
        StatusDraft {
            text: self.status_text.clone(),
            background: self.status_background,
            image: self.status_image.clone(),
            caption: self.status_caption.clone(),
        }
    }

    /// Forgets the status composer's draft once its post is answered.
    pub fn clear_status_draft(&mut self) {
        self.status_text.clear();
        self.status_image = None;
        self.status_caption.clear();
    }

    /// Creates isolated chat, draft and backend state for one linked account.
    pub fn new(
        id: AccountId,
        dirs: AccountDirs,
        settings: AccountSettings,
        backend: Backend,
    ) -> Self {
        let open_chat = settings.last_chat.clone();
        let chat_filter = match settings
            .list_filter
            .as_deref()
            .and_then(crate::model::ListFilter::parse)
        {
            Some(crate::model::ListFilter::Chip(chip)) => chip,
            _ => ChatFilter::All,
        };
        let call_filter = crate::model::CallFilter::parse(settings.call_filter.as_deref());
        Self {
            core: AccountCore::new(id, dirs, settings, backend),
            #[cfg(any(test, feature = "demo"))]
            demo_archive: None,
            open_chat,
            scroll_chat_into_view: None,
            open_draft_priority: false,
            attachment_drafts: HashMap::new(),
            search: String::new(),
            search_selected: None,
            search_hits: Vec::new(),
            search_due: None,
            search_keys: RefCell::new(HashMap::new()),
            sticker_link: String::new(),
            poll_draft: Default::default(),
            location_draft: String::new(),
            schedules: Default::default(),
            share_search: String::new(),
            share_picked: Vec::new(),
            contact_edit: None,
            new_contact_phone: String::new(),
            new_contact_name: String::new(),
            new_contact_last: String::new(),
            new_contact_dialog_request: None,
            new_group: None,
            pair_phone: String::new(),
            show_archived: false,
            chat_filter,
            call_filter,
            show_starred: false,
            reply_when_loaded: None,
            picked_call: None,
            new_call: false,
            calls_search: String::new(),
            new_call_search: String::new(),
            status_viewer: None,
            status_index: 0,
            status_composing: false,
            status_text: String::new(),
            status_background: crate::ui::updates::BACKGROUNDS[0],
            status_image: None,
            status_caption: String::new(),
            status_pick_token: 0,
            selected_community: None,
            communities_search: String::new(),
        }
    }

    /// Opens a live account from disk, migrating older global fields onto account 1.
    pub fn spawn(
        app_dirs: &AppDirs,
        id: AccountId,
        legacy: &crate::settings::Settings,
        waker: &Waker,
    ) -> std::io::Result<Self> {
        let dirs = app_dirs.account(&id);
        dirs.ensure()?;
        let path = dirs.settings_file();
        let mut settings = if path.exists() {
            AccountSettings::load(&path)
        } else if id.as_str() == "1" {
            // Only `App::new` spawns account 1 (an added account is numbered
            // 2 or higher), before the window's thread is marked, so this
            // write may wait for the disk and still fail the start.
            let migrated = crate::settings::account_from_legacy(legacy);
            migrated.save(&path)?;
            migrated
        } else {
            AccountSettings::default()
        };
        resolve_wallpaper_path(&dirs, &mut settings);
        // The worker's own words start in the interface's language, read the
        // same way the window reads it: no command can reach it that early.
        let locale = crate::i18n::resolve(legacy.interface_language);
        let backend = Backend::spawn(dirs.clone(), locale, waker.clone());
        Ok(Self::new(id, dirs, settings, backend))
    }

    pub fn detached(
        app_dirs: &AppDirs,
        id: AccountId,
        settings: AccountSettings,
    ) -> std::io::Result<(Self, std::sync::mpsc::Sender<crate::backend::Event>)> {
        let dirs = app_dirs.account(&id);
        dirs.ensure()?;
        let (backend, events) = Backend::detached();
        Ok((Self::new(id, dirs, settings, backend), events))
    }

    /// The name the switcher shows: the profile name, else the number,
    /// else "Account" and its number here.
    pub fn display_label(&self, locale: crate::i18n::Locale) -> String {
        if let Some(name) = self
            .me_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
        {
            return name.trim().to_owned();
        }
        if let Some(phone) = self.phone() {
            return phone;
        }
        crate::i18n::gettext(locale, "Account {id}").replace("{id}", self.id.as_str())
    }

    /// Our phone number, formatted, once WhatsApp has told us.
    pub fn phone(&self) -> Option<String> {
        let me = self.me.as_deref()?;
        crate::model::phone_of(me).map(crate::util::phone)
    }
}

fn resolve_wallpaper_path(dirs: &AccountDirs, settings: &mut AccountSettings) {
    if settings
        .wallpaper_image
        .as_ref()
        .is_some_and(|path| path.exists())
    {
        return;
    }
    for extension in ["jpg", "png", "webp", "gif"] {
        let path = dirs.wallpaper_file(extension);
        if path.exists() {
            settings.wallpaper_image = Some(path);
            return;
        }
    }
    if settings
        .wallpaper_image
        .as_ref()
        .is_some_and(|path| !path.exists())
    {
        settings.wallpaper_image = None;
    }
}
