//! AppKit sheet snapshots and responses. Live windows use the same actions
//! and account state as the headless keyboard and layout fixtures.
//!
//! The group steps share New chat's dialog. Their stage and the poll's
//! answer count are part of the sheet identity, so stale rows cannot act
//! on a newly laid out form.

use super::dialogs::{self, Confirm};
use crate::app::App;
use crate::i18n::{gettext, ngettext};
use crate::macos::sheet::{self, Button, Check, Event, Field, Picker, Role, Row, Spec};
use crate::model::{Action, Content, Dialog, InteractiveAction, InviteState};

/// Whether `dialog` is one the sheet draws.
pub(crate) fn native(dialog: &Dialog) -> bool {
    matches!(
        dialog,
        Dialog::StickerMaker
            | Dialog::StickerPack
            | Dialog::NewChat
            | Dialog::About
            | Dialog::Shortcuts
            | Dialog::JoinGroup
            | Dialog::InteractiveList { .. }
            | Dialog::ConfirmUnlink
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
            | Dialog::Schedule { .. }
            | Dialog::SendContacts(_)
            | Dialog::ShareContact(_)
            | Dialog::BlockedContacts
            | Dialog::MessageInfo { .. }
            | Dialog::ExportChat { .. }
            | Dialog::PairWithPhone
            | Dialog::NewContact
            | Dialog::Forward { .. }
    )
}

/// Whether AppKit owns this dialog in the current window.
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
    if matches!(dialog, Dialog::StickerMaker) {
        let draft = app
            .sticker_draft
            .as_ref()
            .map(|d| (&d.source, d.width, d.height));
        return format!(
            "make:{}",
            fingerprint((&app.core.id, &app.open_chat, draft))
        );
    }
    if matches!(dialog, Dialog::StickerPack) {
        let pack = app.sticker_preview.as_ref().map(|(p, _)| &p.dir);
        return format!("stickers:{}", fingerprint((&app.core.id, pack)));
    }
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
    // The invite changes controls when it finishes loading. Never send the
    // invitation code to the sheet. A stale click must not join another group.
    if matches!(dialog, Dialog::JoinGroup) {
        let invite = app
            .invite
            .as_ref()
            .map(|i| (&i.code, std::mem::discriminant(&i.state)));
        return format!("join:{}", fingerprint((&app.core.id, invite)));
    }
    if matches!(dialog, Dialog::NewChat | Dialog::InteractiveList { .. }) {
        return format!("{}:{dialog:?}", fingerprint(&app.core.id));
    }
    format!("{dialog:?}")
}

fn fingerprint(value: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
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
        Dialog::StickerMaker => maker(app, key),
        Dialog::StickerPack => sticker_pack(app, key),
        Dialog::NewChat => new_chat(app, key),
        Dialog::JoinGroup => invite(app, key)?,
        Dialog::InteractiveList { chat, message, button } => choices(app, key, &chat, &message, button),
        Dialog::Shortcuts => Spec {
            key,
            title: gettext(locale, "Keyboard shortcuts").into_owned(),
            checks: vec![Check {
                id: "hints".into(),
                title: gettext(locale, "Show shortcut hints under the message box").into_owned(),
                value: app.settings.show_shortcut_hints,
                enabled: true,
            }],
            picker: Some(Picker {
                rows: super::keys::SHORTCUTS.iter().map(|(keys, what)| Row {
                    title: super::keys::label(keys),
                    subtitle: super::keys::does(locale, what).into_owned(),
                    ..Row::default()
                }).collect(),
                ..Picker::default()
            }),
            buttons: vec![Button::new(gettext(locale, "Close"), Role::Cancel)],
            ..Spec::default()
        },
        Dialog::About => Spec {
            key,
            title: "FS Whats".into(),
            paragraphs: vec![
                gettext(locale, "Version {version}").replace("{version}", env!("CARGO_PKG_VERSION")),
                "FS Whats · Daniel Lares".into(),
                "ZapFast · Carmine Paolino (MIT)".into(),
                gettext(locale, "A native WhatsApp client built with Swift, AppKit, Rust and whatsapp-rust. Messages are end-to-end encrypted on this device.").into_owned(),
                gettext(locale, "This is an unofficial client. Using it may be against WhatsApp's terms of service and could get an account suspended.").into_owned(),
            ],
            buttons: vec![
                Button::new(gettext(locale, "Close"), Role::Cancel),
                Button::new(gettext(locale, "Source code"), Role::Normal),
                Button::new("fastframe", Role::Normal),
                Button::new("whatsapp-rust", Role::Normal),
                Button::new(gettext(locale, "Built with love by {name}").replace("{name}", "Daniel Lares"), Role::Normal),
            ],
            ..Spec::default()
        },
        Dialog::CreatePoll(_) => super::polls::create(app, key),
        Dialog::PollResults { chat, message } => super::polls::results(app, key, &chat, &message),
        Dialog::SendLocation(_) => super::locations::spec(app, key),
        Dialog::Schedule { chat, .. } => super::scheduled::edit(app, key, &chat),
        Dialog::SendContacts(_) | Dialog::ShareContact(_) => {
            super::share_contact::spec(app, key, &dialog)
        }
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

fn sticker_pack(app: &App, key: String) -> Spec {
    let locale = app.locale;
    let Some((pack, publisher)) = &app.sticker_preview else {
        return Spec {
            key,
            title: gettext(locale, "Sticker pack").into_owned(),
            busy: Some(gettext(locale, "Downloading the pack…").into_owned()),
            buttons: vec![cancel(locale)],
            ..Spec::default()
        };
    };
    Spec {
        key,
        title: pack.name.clone(),
        paragraphs: (!publisher.trim().is_empty())
            .then(|| publisher.clone())
            .into_iter()
            .collect(),
        stickers: pack
            .stickers
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        buttons: vec![
            Button::new(gettext(locale, "Add to my stickers"), Role::Primary)
                .enabled(!pack.stickers.is_empty()),
            Button::new(gettext(locale, "Close"), Role::Cancel),
        ],
        ..Spec::default()
    }
}

fn maker(app: &App, key: String) -> Spec {
    let locale = app.locale;
    let mut spec = Spec {
        key,
        title: gettext(locale, "Make a sticker").into_owned(),
        buttons: vec![cancel(locale)],
        ..Spec::default()
    };
    let Some(draft) = &app.sticker_draft else {
        return spec;
    };
    let crop = draft.crop;
    spec.maker = Some(sheet::StickerMaker {
        source: draft.source.to_string_lossy().into_owned(),
        width: draft.width,
        height: draft.height,
        crop: [crop.x, crop.y, crop.side],
        size_label: gettext(locale, "Size").into_owned(),
    });
    if draft.transparent {
        spec.checks.push(Check {
            id: "transparent".into(),
            title: gettext(locale, "Keep the transparent background").into_owned(),
            value: draft.keep_transparent,
            enabled: true,
        });
    }
    spec.fields.push(Field {
        id: "emojis".into(),
        placeholder: gettext(locale, "Emojis that describe it, like 😂 or ❤️").into_owned(),
        initial: draft.emojis.clone(),
        ..Field::default()
    });
    let send = app.open_chat.is_some();
    spec.buttons.insert(
        0,
        Button::new(
            gettext(locale, "Add to favorites"),
            if send { Role::Normal } else { Role::Primary },
        ),
    );
    if send {
        spec.buttons
            .insert(0, Button::new(gettext(locale, "Send"), Role::Primary));
    }
    spec
}

fn invite(app: &App, key: String) -> Option<Spec> {
    let locale = app.locale;
    let mut sheet = Spec {
        key,
        title: gettext(locale, "Group invite").into_owned(),
        buttons: vec![cancel(locale)],
        ..Spec::default()
    };
    let state = &app.invite.as_ref()?.state;
    match state {
        InviteState::Loading => {
            sheet.busy = Some(gettext(locale, "Looking up the group…").into_owned())
        }
        InviteState::Failed(error) => sheet.error = Some(error.clone()),
        InviteState::Ready(info) | InviteState::Joining(info) => {
            let member = app.chat(&info.id).is_some();
            let joining = matches!(state, InviteState::Joining(_));
            sheet.title = info.subject.clone();
            sheet.paragraphs.push(
                ngettext(locale, "{} member", "{} members", info.members as u32)
                    .replace("{}", &info.members.to_string()),
            );
            if let Some(description) = &info.description {
                sheet.paragraphs.push(description.clone());
            }
            if info.approval && !member {
                sheet.paragraphs.push(
                    gettext(
                        locale,
                        "An admin must approve your request before you join.",
                    )
                    .into_owned(),
                );
            }
            let title = match (joining, member, info.approval) {
                (true, _, _) => gettext(locale, "Joining…"),
                (_, true, _) => gettext(locale, "Open chat"),
                (_, false, true) => gettext(locale, "Request to join"),
                _ => gettext(locale, "Join group"),
            };
            sheet
                .buttons
                .insert(0, Button::new(title, Role::Primary).enabled(!joining));
        }
    }
    Some(sheet)
}

fn new_chat(app: &App, key: String) -> Spec {
    let locale = app.locale;
    let needle = crate::util::search_key(app.new_chat_search.trim());
    let contacts = dialogs::contact_choices(app, &needle);
    let first = !needle.is_empty() && !contacts.is_empty();
    let mut rows = Vec::with_capacity(contacts.len() + 1);
    let mut append = |id: String, title: String, subtitle: String, checked| {
        rows.push(Row {
            avatar: app
                .avatars
                .get(&id)
                .and_then(Option::as_ref)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            seed: id.clone(),
            id,
            title,
            subtitle,
            enabled: true,
            checked,
        });
    };
    if let Some(me) = app.me.as_ref().filter(|_| app.offers_self(&needle)) {
        append(
            me.clone(),
            app.self_title(),
            gettext(locale, "Message yourself").into_owned(),
            false,
        );
    }
    for (i, contact) in contacts.into_iter().enumerate() {
        let name = app.display_name(&contact.id);
        let phone = crate::model::phone_of(&contact.id)
            .map(crate::util::phone)
            .unwrap_or_default();
        append(contact.id, name, phone, first && i == 0);
    }
    Spec {
        key,
        title: gettext(locale, "New chat").into_owned(),
        picker: Some(Picker {
            placeholder: gettext(locale, "Search contacts").into_owned(),
            search: app.new_chat_search.clone(),
            empty: gettext(locale, "No matching contacts").into_owned(),
            rows,
            ..Picker::default()
        }),
        buttons: vec![
            Button::new(gettext(locale, "Open chat"), Role::Primary).enabled(first),
            Button::new(gettext(locale, "New group"), Role::Normal),
            Button::new(gettext(locale, "Add contact"), Role::Normal),
            cancel(locale),
        ],
        ..Spec::default()
    }
}

/// Resolve against the current, unlocked contacts even if the list changed
/// between presenting the row and receiving the click.
fn start_chat(app: &mut App, selected: Option<&str>) {
    let needle = crate::util::search_key(app.new_chat_search.trim());
    if selected.is_some() && selected == app.me.as_deref() && app.offers_self(&needle) {
        app.actions.push(Action::MessageYourself);
    } else if (selected.is_some() || !needle.is_empty())
        && let Some(c) = dialogs::contact_choices(app, &needle)
            .into_iter()
            .find(|c| selected.is_none_or(|id| id == c.id))
    {
        app.actions.push(Action::StartChat {
            name: app.display_name(&c.id),
            id: c.id,
            dismiss_dialog: true,
        });
    }
}

fn choices(app: &App, key: String, chat: &str, message: &str, button: usize) -> Spec {
    let locale = app.locale;
    let mut sheet = Spec {
        key,
        title: gettext(locale, "Choose an option").into_owned(),
        buttons: vec![Button::new(gettext(locale, "Close"), Role::Cancel)],
        ..Spec::default()
    };
    let source = app.conversations.get(chat).and_then(|c| c.message(message));
    let selected = source.and_then(|row| match &row.content {
        Content::Interactive {
            card: Some(card), ..
        } => card.buttons.get(button),
        _ => None,
    });
    let Some((label, InteractiveAction::Select(options))) = selected.map(|b| (&b.label, &b.action))
    else {
        sheet.error = Some(gettext(locale, "This list is no longer available.").into_owned());
        return sheet;
    };
    sheet.title = label.clone();
    let available = source.is_some_and(|row| !row.from_me && !row.edited)
        && app.chat(chat).is_some_and(|c| c.can_send());
    if !available {
        sheet.error =
            Some(gettext(locale, "This list can no longer receive replies.").into_owned());
    } else if app
        .interactive_sending
        .contains(&(chat.to_owned(), message.to_owned()))
    {
        sheet.busy = Some(gettext(locale, "Sending reply…").into_owned());
    } else if !app.link.is_connected() {
        sheet.error = Some(gettext(locale, "Connect to WhatsApp to reply").into_owned());
    }
    let enabled = sheet.error.is_none() && sheet.busy.is_none();
    sheet.picker = Some(Picker {
        action: gettext(locale, "Select").into_owned(),
        rows: options
            .iter()
            .enumerate()
            .map(|(i, o)| Row {
                id: format!("{i}:{}", fingerprint(o)),
                title: if o.section.is_empty() {
                    o.title.clone()
                } else {
                    format!("{} · {}", o.section, o.title)
                },
                subtitle: o.description.clone(),
                enabled,
                ..Row::default()
            })
            .collect(),
        ..Picker::default()
    });
    sheet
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
        let recipients = app.forward_recipients.clone();
        let rows = recipients
            .into_iter()
            .map(|id| Row {
                title: app.chat_title_of(&id),
                avatar: app
                    .avatar(&id)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                seed: id.clone(),
                enabled: true,
                id,
                ..Row::default()
            })
            .collect();
        return Spec {
            key: format!("{key}review"),
            title,
            paragraphs: vec![gettext(locale, "Forward to these chats?").into_owned()],
            picker: Some(Picker {
                action: gettext(locale, "Remove").into_owned(),
                rows,
                ..Picker::default()
            }),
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
        .collect();
    dialogs::in_opening_order(app, &mut chats);
    let chats: Vec<_> = chats.into_iter().cloned().collect();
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
            chosen: Some(dialogs::chosen(app, &app.forward_recipients)),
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

/// The picker's main button: Review for two or more, otherwise
/// Forward, with what it does.
fn forward_label(app: &App) -> (String, Action) {
    if app.forward_recipients.len() > 1 {
        (
            gettext(app.locale, "Review").into_owned(),
            Action::ReviewForward,
        )
    } else {
        (
            gettext(app.locale, "Forward").into_owned(),
            Action::ConfirmForward,
        )
    }
}

/// Resolve sheet events against the dialog that is still open.
pub fn apply(app: &mut App) {
    for event in sheet::take_events() {
        if app.app_lock.is_locked() {
            return;
        }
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

/// Keep the draft in Rust in sync with the current sheet.
fn mirror(app: &mut App, dialog: &Dialog, event: &Event) {
    let field = |id: &str| event.fields.get(id).cloned();
    match dialog {
        Dialog::Schedule { .. } => {
            let (text, due) = (field("text"), field("due"));
            super::scheduled::mirror(app, text, due);
        }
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
        Dialog::StickerMaker => {
            if let Some(draft) = &mut app.sticker_draft {
                if let Some(tags) = field("emojis") {
                    draft.emojis = tags;
                }
                if draft.transparent
                    && let Some(&keep) = event.checks.get("transparent")
                {
                    draft.keep_transparent = keep;
                }
                if let Some([x, y, side]) = event.crop {
                    let min_side = (draft.width.min(draft.height) / 8).max(1);
                    draft.crop = crate::model::StickerCrop {
                        x,
                        y,
                        side: side.max(min_side),
                    }
                    .clamped(draft.width, draft.height);
                }
            }
        }
        Dialog::NewChat => app.new_chat_search = event.search.clone(),
        Dialog::Forward { .. } => app.forward_search = event.search.clone(),
        Dialog::SendContacts(_) | Dialog::ShareContact(_) => {
            app.share_search = event.search.clone();
        }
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
    if matches!(dialog, Dialog::Shortcuts)
        && event.kind == "change"
        && let Some(&enabled) = event.checks.get("hints")
    {
        app.actions.push(Action::SetShortcutHints(enabled));
        return;
    }
    mirror(app, dialog, event);
    match event.kind.as_str() {
        // Escape, Command+. and a sheet closed from outside.
        "cancel" | "close" => app.actions.push(Action::CloseDialog),
        "toggle" => {
            if let Dialog::InteractiveList {
                chat,
                message,
                button,
            } = dialog
            {
                // The option might have changed, been withdrawn or become
                // unavailable while AppKit was handling the click.
                let sheet = choices(app, String::new(), chat, message, *button);
                if let Some(index) = sheet
                    .picker
                    .as_ref()
                    .and_then(|p| p.rows.iter().position(|r| r.enabled && r.id == event.row))
                    && !app
                        .actions
                        .iter()
                        .any(|a| matches!(a, Action::ReplyInteractive { .. }))
                {
                    app.actions.push(Action::ReplyInteractive {
                        chat: chat.clone(),
                        message: message.clone(),
                        button: *button,
                        choice: Some(index),
                    });
                    app.actions.push(Action::CloseDialog);
                }
            } else if matches!(dialog, Dialog::NewChat) {
                start_chat(app, Some(&event.row));
            } else if matches!(dialog, Dialog::BlockedContacts)
                && app.is_connected()
                && app.blocklist.editable()
                && app.blocklist.contains(&event.row)
            {
                app.actions
                    .push(super::blocking::confirm(&event.row, false, true));
            } else if matches!(dialog, Dialog::Forward { .. }) {
                app.actions
                    .push(Action::ToggleForwardRecipient(event.row.clone()));
            } else if matches!(dialog, Dialog::SendContacts(_) | Dialog::ShareContact(_)) {
                app.actions.push(Action::ToggleShare(event.row.clone()));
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
        Dialog::StickerPack
            if index == 0
                && app
                    .sticker_preview
                    .as_ref()
                    .is_some_and(|(p, _)| !p.stickers.is_empty()) =>
        {
            app.actions.push(Action::AddStickerPack);
        }
        Dialog::StickerMaker
            if app.sticker_draft.is_some() && index <= usize::from(app.open_chat.is_some()) =>
        {
            app.actions.push(Action::MakeSticker {
                send: index == 0 && app.open_chat.is_some(),
            });
        }
        Dialog::About if (1..=4).contains(&index) => {
            let urls = [
                env!("CARGO_PKG_REPOSITORY"),
                "https://fastframe.dev",
                "https://github.com/oxidezap/whatsapp-rust",
                super::widgets::AUTHOR_URL,
            ];
            app.actions
                .push(Action::OpenUrl(urls[index - 1].to_owned()));
        }
        Dialog::JoinGroup
            if index == 0
                && app
                    .invite
                    .as_ref()
                    .is_some_and(|i| matches!(i.state, InviteState::Ready(_))) =>
        {
            app.actions.push(Action::JoinGroup);
        }
        Dialog::NewChat => match index {
            0 => start_chat(app, None),
            1 => app.actions.push(Action::StartNewGroup),
            2 => app.actions.push(Action::ShowDialog(Dialog::NewContact)),
            _ => app.actions.push(Action::CloseDialog),
        },
        Dialog::SendLocation(chat) => super::locations::press(app, chat, index),
        Dialog::Schedule { .. } => super::scheduled::press_edit(app, index),
        Dialog::SendContacts(_) | Dialog::ShareContact(_) => {
            super::share_contact::press(app, dialog, index);
        }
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
                // Clear the fields once the code is taken.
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
    fn a_confirmation_sheet_carries_the_prompt_and_actions() {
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
    fn the_buttons_of_a_confirmation_queue_the_expected_actions() {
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
        let ready = spec(&mut app).unwrap();
        assert!(ready.buttons[0].enabled);
        assert!(
            ready
                .fields
                .iter()
                .all(|field| field.secure && field.initial.is_empty()),
            "the sheet must never echo typed codes back to AppKit"
        );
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
    fn the_forward_picker_toggles_and_reviews_the_selection() {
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
    fn the_forward_list_keeps_its_order_and_shows_who_was_chosen() {
        let (mut app, _dir) = app();
        app.chats = ["a", "b", "c"]
            .into_iter()
            .enumerate()
            .map(|(at, name)| {
                let mut chat =
                    crate::model::Chat::new(format!("{name}@s.whatsapp.net"), name.to_uppercase());
                chat.last_activity = 10 - at as i64;
                chat
            })
            .collect();
        let host = crate::app::NativeHost::default();
        app.actions.push(Action::ShowDialog(Dialog::Forward {
            chat: "a@s.whatsapp.net".into(),
            messages: vec!["m1".into()],
        }));
        app.apply_actions(&host);
        let titles = |app: &mut App| -> Vec<String> {
            let rows = spec(app).unwrap().picker.unwrap().rows;
            rows.into_iter().map(|row| row.title).collect()
        };
        assert_eq!(titles(&mut app), ["A", "B", "C"]);
        app.chats[2].last_activity = 99;
        assert_eq!(
            titles(&mut app),
            ["A", "B", "C"],
            "a new message moves nobody"
        );

        for id in ["c@s.whatsapp.net", "a@s.whatsapp.net"] {
            app.actions.push(Action::ToggleForwardRecipient(id.into()));
        }
        app.apply_actions(&host);
        // A search that hides them leaves them in the strip.
        app.forward_search = "b".into();
        let picker = spec(&mut app).unwrap().picker.unwrap();
        assert_eq!(picker.rows.len(), 1);
        let chips = picker.chosen.unwrap().items;
        assert_eq!(
            chips
                .iter()
                .map(|chip| chip.title.as_str())
                .collect::<Vec<_>>(),
            ["C", "A"]
        );

        // The confirmation takes people out, down to nobody, and adds none.
        app.actions.push(Action::ReviewForward);
        app.actions
            .push(Action::ToggleForwardRecipient("b@s.whatsapp.net".into()));
        app.actions
            .push(Action::ToggleForwardRecipient("c@s.whatsapp.net".into()));
        app.apply_actions(&host);
        assert!(app.forward_reviewing);
        assert_eq!(titles(&mut app), ["A"]);
        app.actions
            .push(Action::ToggleForwardRecipient("a@s.whatsapp.net".into()));
        app.apply_actions(&host);
        assert!(!app.forward_reviewing && app.forward_recipients.is_empty());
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
    fn sticker_sheet_crops_in_source_pixels_and_binds_send_to_the_original_chat() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::StickerMaker);
        app.open_chat = Some("original".into());
        app.sticker_draft = Some(crate::model::StickerDraft {
            source: "offline.png".into(),
            width: 320,
            height: 160,
            transparent: true,
            keep_transparent: true,
            crop: crate::model::StickerCrop::centered(320, 160),
            emojis: String::new(),
        });
        let sheet = spec(&mut app).unwrap();
        assert_eq!(sheet.maker.unwrap().crop, [80, 0, 160]);
        let mut edit = event(&sheet.key, "change");
        edit.crop = Some([999, 999, 0]);
        edit.fields.insert("emojis".into(), "🦆".into());
        edit.checks.insert("transparent".into(), false);
        sheet::inject(edit);
        apply(&mut app);
        let d = app.sticker_draft.as_ref().unwrap();
        assert_eq!((d.crop.x, d.crop.y, d.crop.side), (300, 140, 20));
        assert!(!d.keep_transparent);
        assert_eq!(d.emojis, "🦆");
        sheet::inject(event(&sheet.key, "button"));
        app.open_chat = None;
        apply(&mut app);
        assert!(app.actions.is_empty());
        let favorite = spec(&mut app).unwrap();
        assert_eq!(favorite.buttons.len(), 2);
        sheet::inject(event(&favorite.key, "button"));
        apply(&mut app);
        assert_eq!(app.actions, [Action::MakeSticker { send: false }]);
    }

    #[test]
    fn downloaded_pack_replaces_the_spinner_and_ignores_a_late_click() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::StickerPack);
        let loading = spec(&mut app).unwrap();
        assert!(loading.busy.is_some());
        assert_eq!(loading.buttons.len(), 1);
        app.sticker_preview = Some((
            crate::model::StickerPack {
                name: "Ducks".into(),
                dir: "sample".into(),
                stickers: vec!["ducks.webp".into()],
                local: false,
            },
            "Creator".into(),
        ));
        let ready = spec(&mut app).unwrap();
        assert_ne!(ready.key, loading.key);
        assert_eq!(ready.stickers, ["ducks.webp"]);
        assert_eq!(ready.paragraphs, ["Creator"]);
        sheet::inject(event(&loading.key, "button"));
        apply(&mut app);
        assert!(app.actions.is_empty());
        sheet::inject(event(&ready.key, "button"));
        apply(&mut app);
        assert_eq!(app.actions, [Action::AddStickerPack]);
    }

    #[test]
    fn only_live_windows_have_sheets() {
        let (mut app, _dir) = app();
        assert!(!native(&Dialog::Labels));
        for dialog in [
            Dialog::StickerMaker,
            Dialog::StickerPack,
            Dialog::Shortcuts,
            Dialog::About,
            Dialog::NewChat,
            Dialog::InteractiveList {
                chat: "c".into(),
                message: "m".into(),
                button: 0,
            },
        ] {
            assert!(native(&dialog));
            app.dialog = Some(dialog);
            assert!(spec(&mut app).is_some());
            assert!(!drawn_natively(&app));
        }
    }

    #[test]
    fn shortcut_sheet_updates_the_hint_and_about_keeps_its_links() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::Shortcuts);
        let shortcuts = spec(&mut app).unwrap();
        assert_eq!(
            shortcuts.picker.unwrap().rows.len(),
            crate::ui::keys::SHORTCUTS.len()
        );
        let enabled = !app.settings.show_shortcut_hints;
        let mut toggle = event(&shortcuts.key, "change");
        toggle.checks.insert("hints".into(), enabled);
        sheet::inject(toggle);
        apply(&mut app);
        assert_eq!(app.actions, [Action::SetShortcutHints(enabled)]);
        app.actions.clear();
        app.dialog = Some(Dialog::About);
        let mut source = event(&spec(&mut app).unwrap().key, "button");
        source.index = 1;
        sheet::inject(source);
        apply(&mut app);
        assert_eq!(
            app.actions,
            [Action::OpenUrl(env!("CARGO_PKG_REPOSITORY").to_owned())]
        );
    }

    #[test]
    fn stale_invite_and_new_chat_rows_do_not_act_on_other_targets() {
        let (mut app, _dir) = app();
        app.dialog = Some(Dialog::JoinGroup);
        app.invite = Some(crate::model::GroupInvite {
            code: "demo-code".into(),
            state: InviteState::Loading,
        });
        let loading = spec(&mut app).unwrap();
        assert!(loading.busy.is_some());
        assert!(!loading.key.contains("demo-code"));
        app.invite.as_mut().unwrap().state = InviteState::Ready(crate::model::InviteInfo {
            id: "group@g.us".into(),
            subject: "Book club".into(),
            members: 4,
            approval: true,
            description: None,
        });
        let ready = spec(&mut app).unwrap();
        assert_ne!(loading.key, ready.key);
        sheet::inject(event(&loading.key, "button"));
        apply(&mut app);
        assert!(app.actions.is_empty());
        sheet::inject(event(&ready.key, "button"));
        apply(&mut app);
        assert_eq!(app.actions, [Action::JoinGroup]);
        app.actions.clear();
        app.dialog = Some(Dialog::NewChat);
        let new_chat = spec(&mut app).unwrap();
        let mut stale = event(&new_chat.key, "toggle");
        stale.row = "missing@s.whatsapp.net".into();
        sheet::inject(stale);
        apply(&mut app);
        assert!(app.actions.is_empty());
        let mut group = event(&new_chat.key, "button");
        group.index = 1;
        sheet::inject(group);
        apply(&mut app);
        assert_eq!(app.actions, [Action::StartNewGroup]);
    }
}
