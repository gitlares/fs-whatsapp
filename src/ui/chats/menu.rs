//! A snapshot for one native tracking session. Only titles, decoration and
//! row indices cross the bridge. Keep the chat and the commands in Rust.
use crate::app::App;
use crate::i18n::gettext;
use crate::model::{AccountId, Action, Chat, ChatId, Dialog};
use crate::settings::NotificationSound;
use crate::swift_bridge::ChatMenuItem;
use crate::ui::{blocking, labels};

enum Choice {
    None,
    Read(bool),
    Pin(bool),
    Favorite(bool),
    Archive(bool),
    Leave,
    Mute(Option<i64>),
    Sound(Option<NotificationSound>),
    PickSound,
    Speed(Option<f32>),
    Label(String),
    Manage,
    Lock(bool),
    Copy,
    Info,
    Block(bool),
    Clear,
    Delete,
}

pub(crate) struct ChatMenu {
    account: AccountId,
    chat: ChatId,
    pub(crate) items: Vec<ChatMenuItem>,
    choices: Vec<Choice>,
}

impl ChatMenu {
    fn add(
        &mut self,
        parent: Option<u32>,
        title: &str,
        symbol: &str,
        choice: Choice,
    ) -> &mut ChatMenuItem {
        self.choices.push(choice);
        self.items.push(ChatMenuItem {
            title: title.into(),
            symbol: symbol.into(),
            parent,
            enabled: true,
            ..Default::default()
        });
        self.items.last_mut().unwrap()
    }

    fn submenu(&mut self, title: &str, symbol: &str) -> u32 {
        let index = self.items.len() as u32;
        self.add(None, title, symbol, Choice::None);
        index
    }

    pub(crate) fn belongs_to(&self, account: &AccountId) -> bool {
        self.account == *account
    }

    pub(crate) fn apply(mut self, app: &mut App, index: usize) {
        if !self.belongs_to(&app.core.id) || app.app_lock.is_locked() || index >= self.choices.len()
        {
            return;
        }
        let id = self.chat;
        let Some(chat) = app.chat(&id) else { return };
        if chat.locked && !app.locked_folder_open() {
            return;
        }
        let action = match self.choices.swap_remove(index) {
            Choice::Read(true) => Action::MarkRead(id),
            Choice::Read(false) => Action::MarkUnread(id),
            Choice::Pin(on) => Action::SetPinned(id, on),
            Choice::Favorite(on) if !chat.is_channel() => Action::SetFavorite(id, on),
            Choice::Archive(on) => Action::SetArchived(id, on),
            Choice::Leave if chat.can_leave(&app.our_ids()) => {
                Action::ShowDialog(Dialog::ConfirmLeaveGroup(id))
            }
            Choice::Mute(until) => Action::SetMuted(id, until),
            Choice::Sound(sound) => Action::SetChatSound { chat: id, sound },
            Choice::PickSound => Action::PickChatSound(id),
            Choice::Speed(speed) => Action::SetChatVoiceSpeed { chat: id, speed },
            Choice::Label(label) => {
                labels::toggle_label(app, id, &label);
                return;
            }
            Choice::Manage => Action::ShowDialog(Dialog::Labels),
            Choice::Lock(true) => Action::ShowDialog(Dialog::ConfirmLockChat(id)),
            Choice::Lock(false) => Action::SetLocked(id, false),
            Choice::Copy => {
                let Some(phone) = chat.phone() else { return };
                Action::CopyText(format!("+{phone}"))
            }
            Choice::Info => {
                app.actions.push(Action::OpenChat(id.clone()));
                Action::OpenInfo(id)
            }
            Choice::Block(on)
                if app.is_connected()
                    && app.blocklist.editable()
                    && crate::blocking::eligible(&id, app.me.as_deref(), app.me_lid.as_deref()) =>
            {
                blocking::confirm(&id, on, false)
            }
            Choice::Clear if app.is_connected() => Action::ShowDialog(Dialog::ConfirmClearChat(id)),
            Choice::Delete if app.is_connected() => {
                Action::ShowDialog(Dialog::ConfirmDeleteChat(id))
            }
            _ => return,
        };
        app.actions.push(action);
    }
}

pub(crate) fn chat_menu(app: &App, chat: &Chat) -> ChatMenu {
    let mut menu = ChatMenu {
        account: app.core.id.clone(),
        chat: chat.id.clone(),
        items: Vec::new(),
        choices: Vec::new(),
    };
    let locale = app.locale;
    if chat.looks_unread() {
        menu.add(
            None,
            &gettext(locale, "Mark as read"),
            "checkmark.message",
            Choice::Read(true),
        );
    } else {
        menu.add(
            None,
            &gettext(locale, "Mark as unread"),
            "message.badge",
            Choice::Read(false),
        );
    }
    let (title, icon) = if chat.pinned {
        (gettext(locale, "Unpin"), "pin.slash")
    } else {
        (gettext(locale, "Pin to top"), "pin")
    };
    menu.add(None, &title, icon, Choice::Pin(!chat.pinned));
    if !chat.is_channel() {
        let title = if chat.favorite {
            gettext(locale, "Remove from favorites")
        } else {
            gettext(locale, "Add to favorites")
        };
        menu.add(None, &title, "heart", Choice::Favorite(!chat.favorite));
    }
    let title = if chat.archived {
        gettext(locale, "Unarchive")
    } else {
        gettext(locale, "Archive")
    };
    menu.add(None, &title, "archivebox", Choice::Archive(!chat.archived));
    if chat.can_leave(&app.our_ids()) {
        let title = if chat.is_channel() {
            gettext(locale, "Leave channel")
        } else {
            gettext(locale, "Leave group")
        };
        menu.add(
            None,
            &title,
            "rectangle.portrait.and.arrow.right",
            Choice::Leave,
        );
    }
    let now = crate::util::now();
    if chat.muted(now) {
        menu.add(None, &gettext(locale, "Unmute"), "bell", Choice::Mute(None));
    } else {
        let mute = menu.submenu(&gettext(locale, "Mute"), "bell.slash");
        for (title, until) in [
            (gettext(locale, "8 hours"), now + 8 * 3600),
            (gettext(locale, "1 week"), now + 7 * 86400),
            (gettext(locale, "Always"), 0),
        ] {
            menu.add(Some(mute), &title, "", Choice::Mute(Some(until)));
        }
    }
    let sound = menu.submenu(&gettext(locale, "Notification sound"), "speaker.wave.2");
    for (value, title) in [
        (None, gettext(locale, "Default")),
        (Some(NotificationSound::Receive), "Fieltro".into()),
        (Some(NotificationSound::Alert), "Pidgin alert".into()),
        (
            Some(NotificationSound::System),
            gettext(locale, "System sound"),
        ),
        (Some(NotificationSound::None), gettext(locale, "No sound")),
    ] {
        let checked = chat.notification_sound == value;
        menu.add(Some(sound), &title, "", Choice::Sound(value))
            .checked = checked;
    }
    if let Some(NotificationSound::Custom(path)) = &chat.notification_sound {
        let name = path
            .file_name()
            .map_or_else(|| gettext(locale, "Custom"), |name| name.to_string_lossy());
        menu.add(Some(sound), &name, "", Choice::None).checked = true;
    }
    menu.add(
        Some(sound),
        &gettext(locale, "Choose a file…"),
        "",
        Choice::PickSound,
    );
    let speed = menu.submenu(&gettext(locale, "Voice message speed"), "play");
    let default = gettext(locale, "Default ({})")
        .replace("{}", &crate::audio::speed_label(app.settings.voice_speed));
    menu.add(Some(speed), &default, "", Choice::Speed(None))
        .checked = chat.voice_speed.is_none();
    for value in crate::audio::SPEEDS {
        menu.add(
            Some(speed),
            &crate::audio::speed_label(value),
            "",
            Choice::Speed(Some(value)),
        )
        .checked = chat.voice_speed == Some(value);
    }
    let tags = menu.submenu(&gettext(locale, "Labels"), "tag");
    for label in labels::menu_items(app, chat) {
        let item = menu.add(Some(tags), &label.name, "", Choice::Label(label.id));
        item.checked = label.worn;
        item.rgba = Some(label.rgba);
    }
    if !app.labels.is_empty() {
        menu.add(Some(tags), "", "", Choice::None);
    }
    menu.add(
        Some(tags),
        &gettext(locale, "New label…"),
        "plus",
        Choice::Manage,
    );
    menu.add(
        Some(tags),
        &gettext(locale, "Manage labels…"),
        "pencil",
        Choice::Manage,
    );
    let (title, icon) = if chat.locked {
        (gettext(locale, "Unlock chat"), "lock.open")
    } else {
        (gettext(locale, "Lock chat"), "lock")
    };
    menu.add(None, &title, icon, Choice::Lock(!chat.locked));
    menu.add(None, "", "", Choice::None);
    if chat.phone().is_some() {
        menu.add(
            None,
            &gettext(locale, "Copy number"),
            "doc.on.doc",
            Choice::Copy,
        );
    }
    menu.add(None, &gettext(locale, "Info"), "info.circle", Choice::Info);
    let connected = app.is_connected();
    if crate::blocking::eligible(&chat.id, app.me.as_deref(), app.me_lid.as_deref()) {
        let enabled = connected && app.blocklist.editable();
        let choice = if enabled {
            Choice::Block(!app.blocklist.contains(&chat.id))
        } else {
            Choice::None
        };
        menu.add(None, &blocking::label(app, &chat.id), "nosign", choice)
            .enabled = enabled;
    }
    menu.add(
        None,
        &gettext(locale, "Clear chat"),
        "eraser",
        if connected {
            Choice::Clear
        } else {
            Choice::None
        },
    )
    .enabled = connected;
    menu.add(
        None,
        &gettext(locale, "Delete chat"),
        "trash",
        if connected {
            Choice::Delete
        } else {
            Choice::None
        },
    )
    .enabled = connected;
    menu
}
