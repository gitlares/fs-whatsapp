//! Sending contacts: choose people for the open chat, or chats for one person.
use super::dialogs;
use crate::app::App;
use crate::i18n::gettext;
use crate::macos::sheet::{Button, Picker, Role, Row, Spec};
use crate::model::{Action, Dialog, FORWARD_LIMIT};

/// People to send, by name, our own number first. Locked chats stay out.
fn people(app: &App, needle: &str) -> Vec<(String, String)> {
    let me = app
        .me
        .clone()
        .filter(|me| crate::model::phone_of(me).is_some() && app.offers_self(needle))
        .map(|me| (me, app.self_title()));
    me.into_iter()
        .chain(
            dialogs::contact_choices(app, needle)
                .into_iter()
                .map(|contact| {
                    let name = app.display_name(&contact.id);
                    (contact.id, name)
                }),
        )
        .collect()
}

/// Chats a contact can go to, the latest first.
fn chats(app: &App, needle: &str) -> Vec<(String, String)> {
    let mut chats: Vec<_> = app
        .chats
        .iter()
        .filter(|chat| takes_contacts(app, &chat.id))
        .filter(|chat| dialogs::forward_matches(&app.chat_title(chat), chat.phone(), needle))
        .collect();
    dialogs::in_opening_order(app, &mut chats);
    chats
        .into_iter()
        .map(|chat| (chat.id.clone(), app.chat_title(chat)))
        .collect()
}

/// Rechecked when the contact is sent: a chat may have been locked or left
/// while the sheet was open.
pub(crate) fn takes_contacts(app: &App, id: &str) -> bool {
    app.chat(id).is_some_and(|chat| {
        dialogs::forwardable(chat) && !chat.is_channel() && !app.blocklist.contains(id)
    })
}

pub(super) fn spec(app: &App, key: String, dialog: &Dialog) -> Spec {
    let locale = app.locale;
    let needle = crate::util::search_key(app.share_search.trim());
    let picked = &app.share_picked;
    let (title, placeholder, empty, choices, full) = match dialog {
        Dialog::ShareContact(person) => (
            gettext(locale, "Share {name}").replace("{name}", &app.display_name(person)),
            gettext(locale, "Search chats"),
            gettext(locale, "No writable chats found"),
            chats(app, &needle),
            picked.len() >= FORWARD_LIMIT,
        ),
        _ => (
            gettext(locale, "Send contact").into_owned(),
            gettext(locale, "Search contacts"),
            gettext(locale, "No matching contacts"),
            people(app, &needle),
            false,
        ),
    };
    let sharing = matches!(dialog, Dialog::ShareContact(_));
    let rows = choices
        .into_iter()
        .map(|(id, title)| {
            let checked = picked.contains(&id);
            Row {
                subtitle: crate::model::phone_of(&id)
                    .filter(|_| !sharing)
                    .map(crate::util::phone)
                    .unwrap_or_default(),
                avatar: app
                    .avatars
                    .get(&id)
                    .and_then(Option::as_ref)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                seed: id.clone(),
                enabled: checked || !full,
                id,
                title,
                checked,
            }
        })
        .collect();
    Spec {
        key,
        title,
        note: Some(
            gettext(locale, "{count} selected").replace("{count}", &picked.len().to_string()),
        ),
        picker: Some(Picker {
            placeholder: placeholder.into_owned(),
            search: app.share_search.clone(),
            empty: empty.into_owned(),
            rows,
            chosen: Some(dialogs::chosen(app, picked)),
            ..Picker::default()
        }),
        buttons: vec![
            Button::new(gettext(locale, "Send"), Role::Primary)
                .enabled(!picked.is_empty() && app.is_connected()),
            Button::new(gettext(locale, "Cancel"), Role::Cancel),
        ],
        ..Spec::default()
    }
}

pub(super) fn press(app: &mut App, dialog: &Dialog, index: usize) {
    if index != 0 {
        app.actions.push(Action::CloseDialog);
        return;
    }
    if app.share_picked.is_empty() || !app.is_connected() {
        return;
    }
    let picked = app.share_picked.clone();
    let (chats, people, quoting) = match dialog {
        Dialog::SendContacts(chat) => (vec![chat.clone()], picked, app.reply_to.clone()),
        Dialog::ShareContact(person) => (picked, vec![person.clone()], None),
        _ => return,
    };
    app.actions.push(Action::SendContacts {
        chats,
        people,
        quoting,
    });
}

#[cfg(test)]
mod tests {
    use super::super::native_dialogs::{apply, sheet_spec};
    use crate::app::{App, NativeHost};
    use crate::backend::{Backend, Command};
    use crate::macos::sheet::{self, Event};
    use crate::model::{Action, Chat, Contact, Dialog};
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    const ANA: &str = "15550100001@s.whatsapp.net";
    const BEN: &str = "15550100002@s.whatsapp.net";

    fn event(app: &mut App, kind: &str, row: &str) {
        let key = sheet_spec(app).unwrap().key;
        sheet::inject(Event {
            kind: kind.into(),
            key,
            row: row.into(),
            ..Event::default()
        });
        apply(app);
        app.apply_actions(&NativeHost::default());
    }

    #[test]
    fn people_go_to_the_open_chat_and_one_person_goes_to_several() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(root.path()), Settings::default());
        let (backend, mut commands, _events) = Backend::recording_with_events();
        app.backend = backend;
        app.link = crate::backend::LinkStatus::Connected;
        for (id, name) in [(ANA, "Ana"), (BEN, "Ben")] {
            app.chats.push(Chat::new(id.into(), name.into()));
            app.contacts.insert(
                id.into(),
                Contact {
                    id: id.into(),
                    full_name: Some(name.into()),
                    ..Default::default()
                },
            );
        }
        let mut sent = move || -> Vec<(String, Vec<String>)> {
            std::iter::from_fn(|| commands.try_recv().ok())
                .filter_map(|command| match command {
                    Command::SendContacts { chat, people, .. } => Some((
                        chat,
                        people
                            .iter()
                            .map(|p| format!("{} {}", p.name, p.phone))
                            .collect(),
                    )),
                    _ => None,
                })
                .collect()
        };
        app.open_chat = Some(ANA.into());
        app.actions
            .push(Action::ShowDialog(Dialog::SendContacts(ANA.into())));
        app.apply_actions(&NativeHost::default());
        event(&mut app, "button", "");
        assert!(sent().is_empty(), "nothing is chosen yet");
        event(&mut app, "toggle", ANA);
        event(&mut app, "toggle", BEN);
        event(&mut app, "button", "");
        assert_eq!(
            sent(),
            [(
                ANA.into(),
                vec!["Ana 15550100001".into(), "Ben 15550100002".into()]
            )]
        );
        assert_eq!(app.dialog, None);

        app.actions
            .push(Action::ShowDialog(Dialog::ShareContact(ANA.into())));
        app.apply_actions(&NativeHost::default());
        assert!(app.share_picked.is_empty(), "the last choice is forgotten");
        event(&mut app, "toggle", ANA);
        event(&mut app, "toggle", BEN);
        // Locked while the sheet was open.
        app.chats.iter_mut().find(|c| c.id == ANA).unwrap().locked = true;
        event(&mut app, "button", "");
        assert_eq!(sent(), [(BEN.into(), vec!["Ana 15550100001".into()])]);
    }
}
