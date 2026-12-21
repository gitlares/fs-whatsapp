//! The dialogs `macos::sheet` draws as system sheets: what each one says
//! (`spec`) and what its answers do (`apply`). The words and actions come from
//! the same builders as the egui dialogs (`dialogs::confirm_of`, the forward
//! rules), so the two cannot drift apart; the egui versions stay the reference
//! in headless fixtures.
//!
//! The group steps share New chat's dialog. Their stage and the poll's
//! answer count are part of the sheet identity, so stale rows cannot act
//! on a newly laid out form.

use super::dialogs::{self, Confirm};
use crate::app::App;
use crate::i18n::{gettext, ngettext};
use crate::macos::sheet::{self, Button, Check, Event, Field, Picker, Role, Row, Spec};
use crate::model::{Action, Dialog};

/// Whether `dialog` is one the sheet draws.
pub(crate) fn native(dialog: &Dialog) -> bool {
    matches!(
        dialog,
        Dialog::ConfirmUnlink
            | Dialog::ConfirmRemoveAccount(_)
            | Dialog::ConfirmClearMediaCache(_)
            | Dialog::ConfirmDeleteChat(_)
            | Dialog::ConfirmClearChat(_)
            | Dialog::ConfirmBlock { .. }
            | Dialog::ConfirmDeleteMessage { .. }
            | Dialog::ConfirmDeleteSelection { .. }
            | Dialog::ConfirmRemoveStickerPack { .. }
            | Dialog::ConfirmStartOver
            | Dialog::ConfirmResetInviteLink(_)
            | Dialog::ConfirmRemoveMember { .. }
            | Dialog::ConfirmJoinCallLink { .. }
            | Dialog::ConfirmLockChat(_)
            | Dialog::ConfirmLeaveGroup(_)
            | Dialog::UnlockLockedChats
            | Dialog::CreatePoll(_)
            | Dialog::PollResults { .. }
            | Dialog::SendLocation(_)
            | Dialog::BlockedContacts
            | Dialog::MessageInfo { .. }
            | Dialog::ExportChat { .. }
            | Dialog::PairWithPhone
            | Dialog::NewContact
            | Dialog::Forward { .. }
    )
}

/// Whether the egui dialog should leave `app.dialog` to the sheet this frame.
pub fn drawn_natively(app: &App) -> bool {
    app.window_attached
        && app
            .dialog
            .as_ref()
            .is_some_and(|dialog| native(dialog) || super::new_group::active(app, dialog))
}

fn cancel(locale: crate::i18n::Locale) -> Button {
    Button::new(gettext(locale, "Cancel"), Role::Cancel)
}

/// What the open dialog says, when the sheet draws it. A locked app shows
/// only its lock screen.
pub fn sheet_spec(app: &mut App) -> Option<Spec> {
    if app.app_lock.is_locked() {
        return None;
    }
    spec(app)
}

fn sheet_key(app: &App, dialog: &Dialog) -> String {
    if super::new_group::active(app, dialog)
        && let Some(draft) = app.new_group.as_ref()
    {
        return format!("{dialog:?}:{:?}", draft.stage);
    }
    if let Dialog::CreatePoll(chat) = dialog {
        return format!("poll:{chat}:{}", app.poll_draft.options.len());
    }
    // Changing an export option must not replace the sheet or drop keyboard focus.
    if let Dialog::ExportChat { chat, .. } = dialog {
        return format!("export:{chat}");
    }
    format!("{dialog:?}")
}

fn spec(app: &mut App) -> Option<Spec> {
    let dialog = app.dialog.clone()?;
    let locale = app.locale;
    if let Some(confirm) = dialogs::confirm_of(app, &dialog) {
        let role = if confirm.destructive {
            Role::Destructive
        } else {
            Role::Primary
        };
        return Some(Spec {
            key: format!("{dialog:?}"),
            title: confirm.heading,
            paragraphs: confirm.body,
            buttons: vec![
                Button::new(confirm.button, role).enabled(dialogs::confirm_enabled(app, &dialog)),
                cancel(locale),
            ],
            ..Spec::default()
        });
    }
    let key = sheet_key(app, &dialog);
    if super::new_group::active(app, &dialog) {
        return super::new_group::spec(app, key);
    }
    Some(match dialog {
        Dialog::CreatePoll(_) => super::polls::create(app, key),
        Dialog::PollResults { chat, message } => super::polls::results(app, key, &chat, &message),
        Dialog::SendLocation(_) => super::locations::spec(app, key),
        Dialog::BlockedContacts => super::blocking::spec(app, key),
        Dialog::MessageInfo {chat, message} => super::message_info::spec(app, key, &chat, &message),
        Dialog::ExportChat {chat, include_media} => super::chat_export::spec(app, key, &chat, include_media),
        Dialog::ConfirmLockChat(_) => Spec {
            key,
            title: gettext(locale, "Lock this chat?").into_owned(),
            paragraphs: vec![gettext(
                locale,
                "This moves the chat to the Locked tab, hiding it from the normal chat list, search, unread badges, and notifications. The lock status also syncs to your phone. Open Locked with a separate local FS Whats code to read it.",
            )
            .into_owned()],
            buttons: vec![
                Button::new(gettext(locale, "Lock chat"), Role::Primary),
                cancel(locale),
            ],
            ..Spec::default()
        },
        Dialog::ConfirmLeaveGroup(id) => {
            let chat = app.chat(&id);
            let archived = chat.is_some_and(|chat| chat.archived);
            let channel = chat.is_some_and(crate::model::Chat::is_channel);
            let mut buttons = vec![Button::new(
                if channel {
                    gettext(locale, "Leave channel")
                } else {
                    gettext(locale, "Leave group")
                },
                Role::Destructive,
            )];
            if !archived {
                buttons.push(Button::new(
                    if channel {
                        gettext(locale, "Leave channel and archive")
                    } else {
                        gettext(locale, "Leave group and archive")
                    },
                    Role::Normal,
                ));
            }
            buttons.push(cancel(locale));
            Spec {
                key,
                title: if channel {
                    gettext(locale, "Leave this channel?")
                } else {
                    gettext(locale, "Leave this group?")
                }
                .into_owned(),
                paragraphs: vec![gettext(
                    locale,
                    "You will not receive new messages. The local history stays on this computer.",
                )
                .into_owned()],
                buttons,
                ..Spec::default()
            }
        }
        Dialog::UnlockLockedChats => {
            let setup = app.settings.chat_lock_code_hash.is_none();
            let generation = sheet::generation();
            let field = |id: &str, placeholder: String| Field {
                id: id.into(),
                placeholder,
                secure: true,
                generation,
                ..Field::default()
            };
            let mut fields = vec![field("code", gettext(locale, "Local code").into_owned())];
            if setup {
                fields.push(field(
                    "confirm",
                    gettext(locale, "Confirm code").into_owned(),
                ));
            }
            Spec {
                key,
                title: if setup {
                    gettext(locale, "Set up locked chats")
                } else {
                    gettext(locale, "Locked chats")
                }
                .into_owned(),
                paragraphs: vec![if setup {
                    gettext(
                        locale,
                        "Choose a local code to open the Locked tab. It is separate from your phone's code. This hides chats in FS Whats, it does not add another encryption layer.",
                    )
                } else {
                    gettext(
                        locale,
                        "Enter your local FS Whats code. Leaving the Locked tab or closing the window locks it again.",
                    )
                }
                .into_owned()],
                error: app.chat_lock_error.then(|| {
                    gettext(locale, "That code did not match. Try again.").into_owned()
                }),
                fields,
                buttons: vec![
                    Button::new(
                        if setup {
                            gettext(locale, "Set code and open")
                        } else {
                            gettext(locale, "Open locked chats")
                        },
                        Role::Primary,
                    )
                    .enabled(lock_ready(app, setup)),
                    cancel(locale),
                ],
                ..Spec::default()
            }
        }
        Dialog::PairWithPhone => Spec {
            key,
            title: gettext(locale, "Link with a phone number").into_owned(),
            paragraphs: vec![gettext(
                locale,
                "Enter the WhatsApp phone number with its country code. Do not include a plus sign or leading zero. You will get a code to enter on the phone.",
            )
            .into_owned()],
            fields: vec![Field {
                id: "phone".into(),
                placeholder: "15551234567".into(),
                initial: app.pair_phone.clone(),
                prefix: "+".into(),
                ..Field::default()
            }],
            buttons: vec![
                Button::new(gettext(locale, "Get a code"), Role::Primary)
                    .enabled(pair_ready(&app.pair_phone)),
                cancel(locale),
            ],
            ..Spec::default()
        },
        Dialog::NewContact => {
            let named = contact_named(app);
            let ready = contact_ready(app);
            Spec {
                key,
                title: gettext(locale, "New contact").into_owned(),
                paragraphs: vec![gettext(
                    locale,
                    "Enter a phone number with its country code. Add a name to save the contact, or leave it blank to message the number without saving it. WhatsApp uses the first name as the display name.",
                )
                .into_owned()],
                fields: vec![
                    Field {
                        id: "1phone".into(),
                        placeholder: "+1 555 123 4567".into(),
                        initial: app.new_contact_phone.clone(),
                        ..Field::default()
                    },
                    Field {
                        id: "2first".into(),
                        placeholder: gettext(locale, "First name").into_owned(),
                        initial: app.new_contact_name.clone(),
                        ..Field::default()
                    },
                    Field {
                        id: "3last".into(),
                        placeholder: gettext(locale, "Surname").into_owned(),
                        initial: app.new_contact_last.clone(),
                        ..Field::default()
                    },
                ],
                checks: vec![Check {
                    id: "to_phone".into(),
                    title: gettext(locale, "Also save to your phone's contacts").into_owned(),
                    value: app.new_contact_to_phone,
                    enabled: named,
                }],
                busy: app
                    .new_contact_pending
                    .then(|| gettext(locale, "Checking the number…").into_owned()),
                buttons: vec![
                    Button::new(
                        gettext(locale, "Save contact"),
                        if named { Role::Primary } else { Role::Normal },
                    )
                    .enabled(ready),
                    Button::new(
                        gettext(locale, "Message"),
                        if named { Role::Normal } else { Role::Primary },
                    )
                    .enabled(ready),
                    cancel(locale),
                ],
                ..Spec::default()
            }
        }
        Dialog::Forward { messages, .. } => forward_spec(app, key, &messages),
        _ => return None,
    })
}

fn lock_ready(app: &App, setup: bool) -> bool {
    !app.chat_lock_entry.trim().is_empty()
        && (!setup || app.chat_lock_entry.trim() == app.chat_lock_confirm.trim())
}

fn pair_ready(phone: &str) -> bool {
    phone.chars().filter(char::is_ascii_digit).count() >= 7
}

fn contact_named(app: &App) -> bool {
    !app.new_contact_name.trim().is_empty() || !app.new_contact_last.trim().is_empty()
}

fn contact_ready(app: &App) -> bool {
    // A leading plus, spaces, hyphens and brackets are formatting; anything
    // else (an extension, a letter) would change the number, so it is refused.
    let digits =
        crate::util::international_phone_with_default(&app.new_contact_phone, app.home_region())
            .unwrap_or_default();
    !digits.is_empty() && !app.new_contact_pending
}

fn forward_spec(app: &mut App, key: String, messages: &[String]) -> Spec {
    let locale = app.locale;
    let title = if messages.len() == 1 {
        gettext(locale, "Forward message").into_owned()
    } else {
        ngettext(
            locale,
            "Forward {count} message",
            "Forward {count} messages",
            messages.len() as u32,
        )
        .replace("{count}", &messages.len().to_string())
    };
    if app.forward_reviewing {
        let mut paragraphs = vec![gettext(locale, "Forward to these chats?").into_owned()];
        for id in &app.forward_recipients {
            if let Some(chat) = app.chat(id) {
                paragraphs.push(app.chat_title(chat));
            }
        }
        return Spec {
            key: format!("{key}review"),
            title,
            paragraphs,
            buttons: vec![
                Button::new(gettext(locale, "Forward"), Role::Primary),
                Button::new(gettext(locale, "Back"), Role::Normal),
                cancel(locale),
            ],
            ..Spec::default()
        };
    }
    let needle = crate::util::search_key(app.forward_search.trim());
    let mut chats: Vec<_> = app
        .chats
        .iter()
        .filter(|chat| dialogs::forwardable(chat) && !app.blocklist.contains(&chat.id))
        .filter(|chat| dialogs::forward_matches(&app.chat_title(chat), chat.phone(), &needle))
        .cloned()
        .collect();
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.last_activity));
    let full = app.forward_limit > 1 && app.forward_recipients.len() >= app.forward_limit;
    let rows: Vec<Row> = chats
        .iter()
        .map(|chat| {
            let selected = app.forward_recipients.contains(&chat.id);
            Row {
                id: chat.id.clone(),
                title: app.chat_title(chat),
                subtitle: String::new(),
                avatar: app
                    .avatar(&chat.id)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                seed: chat.id.clone(),
                checked: selected,
                enabled: !full || selected,
            }
        })
        .collect();
    let count = app.forward_recipients.len();
    let counted = ngettext(
        locale,
        "{count} recipient selected",
        "{count} recipients selected",
        count as u32,
    )
    .replace("{count}", &count.to_string());
    let limit = if app.forward_limit == 1 {
        Some(
            gettext(
                locale,
                "Messages forwarded many times can be sent to one chat at a time",
            )
            .into_owned(),
        )
    } else if full {
        Some(
            ngettext(
                locale,
                "You can forward to up to {count} chat",
                "You can forward to up to {count} chats",
                app.forward_limit as u32,
            )
            .replace("{count}", &app.forward_limit.to_string()),
        )
    } else {
        None
    };
    let (label, _) = forward_label(app);
    Spec {
        key,
        title,
        note: Some(match limit {
            Some(limit) => format!("{counted}\n{limit}"),
            None => counted,
        }),
        picker: Some(Picker {
            action: String::new(),
            clear_on_pick: false,
            placeholder: gettext(locale, "Search chats").into_owned(),
            search: app.forward_search.clone(),
            rows,
            empty: gettext(locale, "No writable chats found").into_owned(),
        }),
        buttons: vec![
            Button::new(label, Role::Primary).enabled(count > 0),
            cancel(locale),
        ],
        ..Spec::default()
    }
}

/// The picker's main button: Review recipients for two or more, otherwise
/// Forward, with what it does.
fn forward_label(app: &App) -> (String, Action) {
    if app.forward_recipients.len() > 1 {
        (
            gettext(app.locale, "Review recipients").into_owned(),
            Action::ReviewForward,
        )
    } else {
        (
            gettext(app.locale, "Forward").into_owned(),
            Action::ConfirmForward,
        )
    }
}

/// Applies what the sheet reported, as the egui dialog's clicks would have.
pub fn apply(app: &mut App) {
    for event in sheet::take_events() {
        let Some(dialog) = app.dialog.clone() else {
            continue;
        };
        // The picker's key changes while it reviews; any other sheet that is
        // gone sends nothing the current dialog should hear.
        let current = sheet_key(app, &dialog);
        let sent = event.key.as_str();
        if !(native(&dialog) || super::new_group::active(app, &dialog))
            || (sent != current && sent != format!("{current}review"))
        {
            continue;
        }
        answer(app, &dialog, &event);
    }
}

/// Copies what the person typed into the fields the egui dialog edits, so
/// that the actions and the egui fallback read the same state.
fn mirror(app: &mut App, dialog: &Dialog, event: &Event) {
    let field = |id: &str| event.fields.get(id).cloned();
    match dialog {
        Dialog::SendLocation(_) => {
            if let Some(location) = field("location") {
                app.location_draft = location.chars().take(2048).collect();
            }
        }
        Dialog::UnlockLockedChats => {
            if let Some(code) = field("code") {
                app.chat_lock_entry = code;
            }
            if let Some(code) = field("confirm") {
                app.chat_lock_confirm = code;
            }
        }
        Dialog::PairWithPhone => {
            if let Some(phone) = field("phone") {
                app.pair_phone = phone;
            }
        }
        Dialog::NewContact => {
            if let Some(phone) = field("1phone") {
                app.new_contact_phone = phone;
            }
            if let Some(first) = field("2first") {
                app.new_contact_name = first;
            }
            if let Some(last) = field("3last") {
                app.new_contact_last = last;
            }
            if let Some(&to_phone) = event.checks.get("to_phone") {
                app.new_contact_to_phone = to_phone;
            }
        }
        Dialog::Forward { .. } => app.forward_search = event.search.clone(),
        _ => {}
    }
}

pub(super) fn answer(app: &mut App, dialog: &Dialog, event: &Event) {
    if super::new_group::active(app, dialog) {
        super::new_group::answer(app, event);
        return;
    }
    if let Dialog::CreatePoll(chat) = dialog {
        super::polls::answer(app, chat, event);
        return;
    }
    if let Dialog::ExportChat {
        chat,
        include_media,
    } = dialog
    {
        let selected = event.checks.get("media").copied().unwrap_or(*include_media);
        match event.kind.as_str() {
            "change" if selected != *include_media && app.chat_export.is_none() => {
                app.actions.push(Action::ShowDialog(Dialog::ExportChat {
                    chat: chat.clone(),
                    include_media: selected,
                }));
            }
            "button" if event.index == 0 => {
                if app.chat_export.is_none() && app.chat(chat).is_some_and(|chat| !chat.locked) {
                    app.actions.push(Action::ExportChat {
                        chat: chat.clone(),
                        include_media: selected,
                    });
                }
            }
            "cancel" | "close" | "button" => app.actions.push(Action::CloseDialog),
            _ => {}
        }
        return;
    }
    mirror(app, dialog, event);
    match event.kind.as_str() {
        // Escape, Command+. and a sheet closed from outside.
        "cancel" | "close" => app.actions.push(Action::CloseDialog),
        "toggle" => {
            if matches!(dialog, Dialog::BlockedContacts)
                && app.is_connected()
                && app.blocklist.editable()
                && app.blocklist.contains(&event.row)
            {
                app.actions
                    .push(super::blocking::confirm(&event.row, false, true));
            } else if matches!(dialog, Dialog::Forward { .. }) {
                app.actions
                    .push(Action::ToggleForwardRecipient(event.row.clone()));
            }
        }
        "button" => press(app, dialog, event.index),
        // Typing and searching only mirror the state above.
        _ => {}
    }
}

fn press(app: &mut App, dialog: &Dialog, index: usize) {
    if let Some(confirm) = dialogs::confirm_of(app, dialog) {
        press_confirm(app, dialog, &confirm, index);
        return;
    }
    match dialog {
        Dialog::SendLocation(chat) => super::locations::press(app, chat, index),
        Dialog::BlockedContacts if index == 1 => {
            if app.blocklist.failed && app.is_connected() {
                app.actions.push(Action::FetchBlocklist);
            }
        }
        Dialog::ConfirmLockChat(id) if index == 0 => {
            app.actions.push(Action::SetLocked(id.clone(), true));
            app.actions.push(Action::CloseDialog);
            if app.settings.chat_lock_code_hash.is_none() {
                app.actions.push(Action::OpenLockedFolder);
            }
        }
        Dialog::ConfirmLeaveGroup(id) => {
            let archived = app.chat(id).is_some_and(|chat| chat.archived);
            let last = if archived { 1 } else { 2 };
            if index == 0 || (index == 1 && !archived) {
                app.actions.push(Action::LeaveGroup {
                    chat: id.clone(),
                    archive: index == 1,
                });
            } else if index == last {
                app.actions.push(Action::CloseDialog);
            }
        }
        Dialog::UnlockLockedChats if index == 0 => {
            let setup = app.settings.chat_lock_code_hash.is_none();
            if lock_ready(app, setup) {
                let code = std::mem::take(&mut app.chat_lock_entry);
                app.chat_lock_confirm.clear();
                // The fields empty, as the egui ones do once the code is taken.
                sheet::reset_fields();
                app.actions.push(if setup {
                    Action::CreateChatLockCode(code)
                } else {
                    Action::UnlockLockedFolder(code)
                });
            }
        }
        Dialog::PairWithPhone if index == 0 => {
            if pair_ready(&app.pair_phone) {
                app.actions
                    .push(Action::PairWithPhone(app.pair_phone.clone()));
            }
        }
        Dialog::NewContact if index < 2 => {
            if contact_ready(app) {
                // Save contact keeps the typed names; Message opens the chat
                // without saving anyone.
                app.actions.push(if index == 0 {
                    Action::NewContact {
                        phone: app.new_contact_phone.clone(),
                        first: app.new_contact_name.trim().to_owned(),
                        last: app.new_contact_last.trim().to_owned(),
                        to_phone: Some(app.new_contact_to_phone),
                    }
                } else {
                    Action::NewContact {
                        phone: app.new_contact_phone.clone(),
                        first: String::new(),
                        last: String::new(),
                        to_phone: None,
                    }
                });
            }
        }
        Dialog::Forward { .. } => {
            if app.forward_reviewing {
                match index {
                    0 => app.actions.push(Action::ConfirmForward),
                    1 => app.actions.push(Action::BackToForwardSelection),
                    _ => app.actions.push(Action::CloseDialog),
                }
            } else if index == 0 {
                if !app.forward_recipients.is_empty() {
                    app.actions.push(forward_label(app).1);
                }
            } else {
                app.actions.push(Action::CloseDialog);
            }
        }
        // The last button of every sheet is Cancel.
        _ => app.actions.push(Action::CloseDialog),
    }
}

fn press_confirm(app: &mut App, dialog: &Dialog, confirm: &Confirm, index: usize) {
    if index != 0 {
        app.actions.push(Action::CloseDialog);
        return;
    }
    if !dialogs::confirm_enabled(app, dialog) {
        return;
    }
    app.actions.extend(confirm.actions.iter().cloned());
    if confirm.close {
        app.actions.push(Action::CloseDialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    fn app() -> (App, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(AppDirs::under(directory.path()), Settings::default());
        (app, directory)
    }

    fn event(key: &str, kind: &str) -> Event {
        Event {
            kind: kind.into(),
            key: key.into(),
            ..Event::default()
        }
    }

    fn key(dialog: &Dialog) -> String {
        format!("{dialog:?}")
    }

    #[test]
    fn a_confirmation_sheet_carries_the_egui_words_and_actions() {
        let (mut app, _dir) = app();
        for dialog in [
            Dialog::ConfirmUnlink,
            Dialog::ConfirmStartOver,
            Dialog::ConfirmDeleteChat("a@s.whatsapp.net".into()),
            Dialog::ConfirmJoinCallLink {
                token: "t".into(),
                video: true,
            },
        ] {
            app.dialog = Some(dialog.clone());
            let spec = spec(&mut app).expect("a sheet");
            let confirm = dialogs::confirm_of(&app, &dialog).unwrap();
            assert_eq!(spec.title, confirm.heading);
            assert_eq!(spec.paragraphs, confirm.body);
            assert_eq!(spec.buttons.len(), 2);
            assert_eq!(spec.buttons[0].title, confirm.button);
            assert_eq!(spec.buttons[1].role, Role::Cancel);
            assert_eq!(
                spec.buttons[0].role,
                if confirm.destructive {
                    Role::Destructive
                } else {
                    Role::Primary
                }
            );
        }
    }

    #[test]
    fn the_buttons_of_a_confirmation_queue_what_the_egui_ones_did() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::ConfirmUnlink);
        let mut pressed = event(&key(&Dialog::ConfirmUnlink), "button");
        pressed.index = 0;
        sheet::inject(pressed);
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::Unlink, Action::CloseDialog]);
        app.actions.clear();
        let mut cancelled = event(&key(&Dialog::ConfirmUnlink), "button");
        cancelled.index = 1;
        sheet::inject(cancelled);
        sheet::inject(event(&key(&Dialog::ConfirmUnlink), "cancel"));
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::CloseDialog, Action::CloseDialog]);
    }

    #[test]
    fn a_confirmation_that_ends_the_dialog_itself_leaves_it_open() {
        let (mut app, _dir) = app();
        let dialog = Dialog::ConfirmResetInviteLink("g@g.us".into());
        app.dialog = Some(dialog.clone());
        let mut pressed = event(&key(&dialog), "button");
        pressed.index = 0;
        sheet::inject(pressed);
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::ResetInviteLink("g@g.us".into())]);
    }

    #[test]
    fn blocking_waits_for_the_phone_in_the_sheet_too() {
        let (mut app, _dir) = app();
        let dialog = Dialog::ConfirmBlock {
            chat: "a@s.whatsapp.net".into(),
            blocked: true,
            from_list: false,
        };
        app.dialog = Some(dialog.clone());
        let offline = spec(&mut app).unwrap();
        assert_eq!(
            offline.buttons[0].enabled,
            dialogs::confirm_enabled(&app, &dialog)
        );
        if !dialogs::confirm_enabled(&app, &dialog) {
            let mut pressed = event(&key(&dialog), "button");
            pressed.index = 0;
            sheet::inject(pressed);
            apply(&mut app);
            assert!(app.actions.is_empty(), "a disabled button does nothing");
        }
    }

    #[test]
    fn leaving_a_group_offers_archiving_only_while_it_is_not_archived() {
        let (mut app, _dir) = app();
        let dialog = Dialog::ConfirmLeaveGroup("g@g.us".into());
        app.dialog = Some(dialog.clone());
        let three = spec(&mut app).unwrap();
        assert_eq!(three.buttons.len(), 3);
        for (index, expected) in [
            (
                0,
                vec![Action::LeaveGroup {
                    chat: "g@g.us".into(),
                    archive: false,
                }],
            ),
            (
                1,
                vec![Action::LeaveGroup {
                    chat: "g@g.us".into(),
                    archive: true,
                }],
            ),
            (2, vec![Action::CloseDialog]),
        ] {
            app.actions.clear();
            let mut pressed = event(&key(&dialog), "button");
            pressed.index = index;
            sheet::inject(pressed);
            apply(&mut app);
            assert_eq!(app.actions, expected, "button {index}");
        }
    }

    #[test]
    fn the_locked_code_sheet_mirrors_the_fields_and_empties_them_on_submit() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::UnlockLockedChats);
        let setup = spec(&mut app).unwrap();
        assert_eq!(setup.fields.len(), 2, "no code yet: choose and confirm");
        assert!(!setup.buttons[0].enabled);
        let mut typed = event(&key(&Dialog::UnlockLockedChats), "change");
        typed.fields.insert("code".into(), "1234".into());
        typed.fields.insert("confirm".into(), "1234".into());
        sheet::inject(typed);
        apply(&mut app);
        assert!(spec(&mut app).unwrap().buttons[0].enabled);
        let before = sheet::generation();
        let mut pressed = event(&key(&Dialog::UnlockLockedChats), "button");
        pressed.index = 0;
        sheet::inject(pressed);
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::CreateChatLockCode("1234".into())]);
        assert!(app.chat_lock_entry.is_empty());
        assert_ne!(sheet::generation(), before, "the fields empty");
        // A mismatch stays disabled.
        app.chat_lock_entry = "1".into();
        app.chat_lock_confirm = "2".into();
        assert!(!spec(&mut app).unwrap().buttons[0].enabled);
    }

    #[test]
    fn the_phone_sheets_need_a_number_before_their_button_works() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::PairWithPhone);
        assert!(!spec(&mut app).unwrap().buttons[0].enabled);
        let mut typed = event(&key(&Dialog::PairWithPhone), "button");
        typed.fields.insert("phone".into(), "15551234567".into());
        typed.index = 0;
        sheet::inject(typed);
        apply(&mut app);
        assert_eq!(
            app.actions,
            vec![Action::PairWithPhone("15551234567".into())]
        );

        app.actions.clear();
        app.dialog = Some(Dialog::NewContact);
        let blank = spec(&mut app).unwrap();
        assert!(!blank.buttons[0].enabled && !blank.checks[0].enabled);
        let mut named = event(&key(&Dialog::NewContact), "button");
        named.index = 0;
        named
            .fields
            .insert("1phone".into(), "+1 555 123 4567".into());
        named.fields.insert("2first".into(), " Ana ".into());
        named.checks.insert("to_phone".into(), false);
        sheet::inject(named);
        apply(&mut app);
        assert_eq!(
            app.actions,
            vec![Action::NewContact {
                phone: "+1 555 123 4567".into(),
                first: "Ana".into(),
                last: String::new(),
                to_phone: Some(false),
            }]
        );
        app.actions.clear();
        let mut message = event(&key(&Dialog::NewContact), "button");
        message.index = 1;
        message
            .fields
            .insert("1phone".into(), "+1 555 123 4567".into());
        sheet::inject(message);
        apply(&mut app);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::NewContact {
                to_phone: None,
                first,
                ..
            }] if first.is_empty()
        ));
    }

    #[test]
    fn the_forward_picker_toggles_and_reviews_like_the_egui_one() {
        let (mut app, _dir) = app();
        let dialog = Dialog::Forward {
            chat: "a@s.whatsapp.net".into(),
            messages: vec!["m1".into()],
        };
        app.dialog = Some(dialog.clone());
        let picked = spec(&mut app).unwrap();
        assert!(picked.picker.is_some());
        assert!(!picked.buttons[0].enabled, "nobody chosen yet");
        let mut toggle = event(&key(&dialog), "toggle");
        toggle.row = "b@s.whatsapp.net".into();
        toggle.search = "ma".into();
        sheet::inject(toggle);
        apply(&mut app);
        assert_eq!(
            app.actions,
            vec![Action::ToggleForwardRecipient("b@s.whatsapp.net".into())]
        );
        assert_eq!(app.forward_search, "ma", "the search text is mirrored");
        app.actions.clear();
        app.forward_recipients = vec!["b@s.whatsapp.net".into()];
        let mut go = event(&key(&dialog), "button");
        go.index = 0;
        sheet::inject(go.clone());
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::ConfirmForward]);
        app.actions.clear();
        app.forward_recipients.push("c@s.whatsapp.net".into());
        sheet::inject(go);
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::ReviewForward]);
        // The review has Forward, Back and Cancel.
        app.actions.clear();
        app.forward_reviewing = true;
        let review = spec(&mut app).unwrap();
        assert_eq!(review.buttons.len(), 3);
        let mut back = event(&key(&dialog), "button");
        back.index = 1;
        sheet::inject(back);
        apply(&mut app);
        assert_eq!(app.actions, vec![Action::BackToForwardSelection]);
    }

    #[test]
    fn what_a_sheet_that_is_gone_sent_does_nothing() {
        let (mut app, _dir) = app();
        sheet::inject(event("x", "button"));
        apply(&mut app);
        assert!(app.actions.is_empty(), "no dialog is open");
        app.dialog = Some(Dialog::ConfirmUnlink);
        let mut stale = event("ConfirmDeleteChat(\"a\")", "button");
        stale.index = 0;
        sheet::inject(stale);
        apply(&mut app);
        assert!(app.actions.is_empty(), "another dialog's answer is dropped");
    }

    #[test]
    fn location_preview_and_action_read_the_same_validated_coordinates() {
        let (mut app, _dir) = app();
        let dialog = Dialog::SendLocation("a".into());
        app.dialog = Some(dialog.clone());
        let mut open = event(&key(&dialog), "button");
        open.index = 1;
        open.fields.insert("location".into(), "100, 12".into());
        sheet::inject(open.clone());
        apply(&mut app);
        assert!(app.actions.is_empty());
        assert!(!spec(&mut app).unwrap().buttons[1].enabled);
        open.fields.insert("location".into(), "20, -89".into());
        sheet::inject(open);
        apply(&mut app);
        let spot = crate::geo::spot("20, -89").unwrap();
        assert_eq!(spec(&mut app).unwrap().note, Some(spot.text()));
        assert_eq!(
            app.actions,
            vec![Action::OpenUrl(crate::geo::map_url(spot))]
        );
    }

    #[test]
    fn poll_sheet_preserves_edits_and_ignores_obsolete_answer_rows() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::CreatePoll("group".into()));
        let original = spec(&mut app).unwrap();
        assert_eq!(original.fields.len(), 3);
        let mut add = event(&original.key, "button");
        add.index = 1;
        add.fields.insert("question".into(), "Lunch?".into());
        add.fields.insert("0".into(), "Pizza".into());
        add.fields.insert("1".into(), "Pasta".into());
        add.checks.insert("multiple".into(), false);
        sheet::inject(add.clone());
        sheet::inject(add);
        apply(&mut app);
        assert_eq!(app.poll_draft.options.len(), 3);
        assert!(!app.poll_draft.multiple);
        let mut remove = event(&spec(&mut app).unwrap().key, "remove");
        remove.row = "2".into();
        sheet::inject(remove);
        apply(&mut app);
        assert_eq!(app.poll_draft.options, ["Pizza", "Pasta"]);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn a_missing_contact_cannot_be_unblocked_and_a_busy_export_cannot_restart() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::BlockedContacts);
        app.blocklist.ids = Some(Default::default());
        let mut stale = event(&spec(&mut app).unwrap().key, "toggle");
        stale.row = "gone".into();
        sheet::inject(stale);
        apply(&mut app);
        app.dialog = Some(Dialog::ExportChat {
            chat: "a".into(),
            include_media: false,
        });
        app.chat_export = Some((1, Default::default()));
        let progress = spec(&mut app).unwrap();
        assert!(!progress.checks[0].enabled && !progress.buttons[0].enabled);
        sheet::inject(event(&progress.key, "button"));
        apply(&mut app);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn group_selection_and_naming_are_separate_native_steps() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::NewChat);
        app.new_group = Some(Default::default());
        let choosing = spec(&mut app).unwrap();
        assert!(!choosing.buttons[0].enabled);
        assert!(choosing.picker.unwrap().clear_on_pick);
        let draft = app.new_group.as_mut().unwrap();
        draft.members.push("a".into());
        draft.advance();
        let naming = spec(&mut app).unwrap();
        assert_ne!(choosing.key, naming.key);
        assert!(!naming.buttons[0].enabled);
        sheet::inject(event(&choosing.key, "button"));
        let mut create = event(&naming.key, "button");
        create.fields.insert("subject".into(), "Book club".into());
        sheet::inject(create);
        apply(&mut app);
        assert_eq!(app.actions, [Action::CreateGroup]);
        assert_eq!(app.new_group.as_ref().unwrap().subject(), "Book club");
    }

    #[test]
    fn the_dialogs_that_stay_in_egui_have_no_sheet() {
        let (mut app, _dir) = app();
        for dialog in [
            Dialog::Shortcuts,
            Dialog::About,
            Dialog::NewChat,
            Dialog::StickerPack,
            Dialog::JoinGroup,
        ] {
            assert!(!native(&dialog), "{dialog:?}");
            app.dialog = Some(dialog);
            assert!(spec(&mut app).is_none());
        }
        // Headless fixtures cannot host a sheet at all.
        app.dialog = Some(Dialog::ConfirmUnlink);
        assert!(!drawn_natively(&app));
    }
}
