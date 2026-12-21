//! Blocking controls shared by the contact panel, menus and privacy dialog.

use crate::app::App;
use crate::i18n::gettext;
use crate::macos::sheet::{Button, Picker, Role, Row, Spec};
use crate::model::{Action, Dialog};

pub(super) fn label(app: &App, chat: &str) -> std::borrow::Cow<'static, str> {
    if app.blocklist.contains(chat) {
        gettext(app.locale, "Unblock contact")
    } else {
        gettext(app.locale, "Block contact")
    }
}

pub(super) fn confirm(chat: &str, blocked: bool, from_list: bool) -> Action {
    Action::ShowDialog(Dialog::ConfirmBlock {
        chat: chat.into(),
        blocked,
        from_list,
    })
}

pub(super) struct Control {
    pub text: std::borrow::Cow<'static, str>,
    pub enabled: bool,
    pub action: Action,
}

pub(super) fn control(app: &App, chat: &str) -> Option<Control> {
    crate::blocking::eligible(chat, app.me.as_deref(), app.me_lid.as_deref()).then(|| Control {
        text: label(app, chat),
        enabled: app.is_connected() && app.blocklist.editable(),
        action: confirm(chat, !app.blocklist.contains(chat), false),
    })
}

fn hidden(app: &App, chat: &str) -> bool {
    app.chat(chat).is_some_and(|chat| chat.locked) && !app.locked_folder_open()
}

pub(super) fn name(app: &App, chat: &str) -> String {
    if hidden(app, chat) {
        gettext(app.locale, "Locked chat").into_owned()
    } else {
        app.chat_title_of(chat)
    }
}

pub(super) fn spec(app: &mut App, key: String) -> Spec {
    let locale = app.locale;
    let mut ids: Vec<_> = app.blocklist.ids.iter().flatten().cloned().collect();
    ids.sort_by_cached_key(|id| crate::util::search_key(&name(app, id)));
    let enabled = app.is_connected() && app.blocklist.editable();
    let rows = ids
        .into_iter()
        .map(|id| {
            let private = hidden(app, &id);
            Row {
                title: name(app, &id),
                seed: if private { "locked".into() } else { id.clone() },
                avatar: (!private)
                    .then(|| app.avatar(&id))
                    .flatten()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                id,
                enabled,
                ..Row::default()
            }
        })
        .collect();
    Spec {
        key,
        title: gettext(locale, "Blocked contacts").into_owned(),
        picker: Some(Picker {
            rows,
            action: gettext(locale, "Unblock").into_owned(),
            empty: if app.blocklist.ids.is_some() {
                gettext(locale, "No blocked contacts").into_owned()
            } else {
                String::new()
            },
            ..Picker::default()
        }),
        busy: (app.blocklist.loading || app.blocklist.pending)
            .then(|| gettext(locale, "Loading…").into_owned()),
        error: app
            .blocklist
            .failed
            .then(|| gettext(locale, "Could not load blocked contacts.").into_owned()),
        note: (!app.is_connected()).then(|| {
            gettext(locale, "Connect to WhatsApp to block or unblock contacts.").into_owned()
        }),
        buttons: vec![
            Button::new(gettext(locale, "Close"), Role::Cancel),
            Button::new(gettext(locale, "Try again"), Role::Normal)
                .enabled(app.blocklist.failed && app.is_connected()),
        ],
        ..Spec::default()
    }
}
