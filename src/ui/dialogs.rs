//! Dialog policy, confirmation actions and contact/forward filters.
//! AppKit owns the sheets. The window drains their events before applying actions.

use crate::app::App;
use crate::model::{Action, Dialog};

pub fn show(app: &mut App) {
    super::native_dialogs::apply(app);
    if (app.dialog == Some(Dialog::JoinGroup) && app.invite.is_none())
        || (matches!(app.dialog, Some(Dialog::AddGroupMembers(_))) && app.new_group.is_none())
    {
        app.actions.push(Action::CloseDialog);
    }
}

/// The people New chat and New call offer, by name: the contacts and the
/// one-to-one chats, without ourselves or a locked chat, matching `needle`
/// (a `search_key`) by name or number.
pub(super) fn contact_choices(app: &App, needle: &str) -> Vec<crate::model::Contact> {
    let mut contacts = app.contacts.clone();
    for chat in &app.chats {
        if chat.kind == crate::model::ChatKind::Direct {
            contacts
                .entry(chat.id.clone())
                .or_insert_with(|| crate::model::Contact {
                    id: chat.id.clone(),
                    full_name: Some(app.chat_title(chat)),
                    ..Default::default()
                });
        }
    }
    let mut contacts: Vec<_> = contacts
        .into_values()
        .filter(|contact| {
            crate::model::phone_of(&contact.id).is_some()
                && app.me.as_deref() != Some(contact.id.as_str())
                && !app.chat(&contact.id).is_some_and(|chat| chat.locked)
                && (needle.is_empty()
                    || crate::util::search_matches(
                        &crate::util::search_key(&app.display_name(&contact.id)),
                        needle,
                    )
                    || crate::model::phone_of(&contact.id)
                        .is_some_and(|phone| phone.contains(needle)))
        })
        .collect();
    contacts.sort_by_key(|contact| crate::util::search_key(&app.display_name(&contact.id)));
    contacts
}

/// The chats of an open picker in the order it opened with: a message that
/// arrives meanwhile must not move the rows under the pointer.
pub(super) fn in_opening_order(app: &App, chats: &mut [&crate::model::Chat]) {
    let place: std::collections::HashMap<_, _> = app
        .picker_order
        .iter()
        .enumerate()
        .map(|(place, id)| (id.as_str(), place))
        .collect();
    chats.sort_by_key(|chat| {
        (
            place.get(chat.id.as_str()).copied().unwrap_or(usize::MAX),
            std::cmp::Reverse(chat.last_activity),
        )
    });
}

/// The strip of people or chats a picker has so far, each removable.
pub(super) fn chosen(app: &App, ids: &[String]) -> crate::macos::sheet::Chosen {
    crate::macos::sheet::Chosen {
        hint: crate::i18n::gettext(app.locale, "Your selection appears here").into_owned(),
        items: ids
            .iter()
            .map(|id| {
                let title = if app.me.as_ref() == Some(id) {
                    app.self_title()
                } else {
                    app.chat_title_of(id)
                };
                crate::macos::sheet::Chip {
                    id: id.clone(),
                    remove: crate::i18n::gettext(app.locale, "Remove {name}")
                        .replace("{name}", &title),
                    title,
                }
            })
            .collect(),
    }
}

/// Whether the forward search `needle` (a `search_key`) finds a chat by
/// its title, ignoring case and accents, or by its number.
pub(super) fn forward_matches(title: &str, phone: Option<&str>, needle: &str) -> bool {
    needle.is_empty()
        || crate::util::search_key(title).contains(needle)
        || phone.is_some_and(|phone| phone.contains(needle))
}

/// Uses the model's send permissions to reject unavailable forwarding
/// destinations. Locked chats stay out of the picker, which would otherwise
/// list them outside the locked folder.
pub(crate) fn forwardable(chat: &crate::model::Chat) -> bool {
    chat.can_send() && !chat.locked
}

/// Formats the localized singular or plural selected-message count.
fn selected_message_count(locale: crate::i18n::Locale, count: usize) -> String {
    crate::i18n::ngettext(
        locale,
        "{count} selected message",
        "{count} selected messages",
        count as u32,
    )
    .replace("{count}", &count.to_string())
}

/// Formats localized deletion guidance for direct or selected messages and the chosen scope.
fn deletion_body(locale: crate::i18n::Locale, for_everyone: bool, count: Option<usize>) -> String {
    match (for_everyone, count) {
        (false, None) => crate::i18n::gettext(locale, "This removes the message from your phone and linked devices. Other people keep their copy. Connect to WhatsApp to delete it. This cannot be undone.").into_owned(),
        (true, None) => crate::i18n::gettext(locale, "Everyone in this chat will see \"This message was deleted\" instead. It cannot be undone.").into_owned(),
        (false, Some(_)) => crate::i18n::gettext(locale, "This removes these messages from your phone and linked devices. Other people keep their copy. Connect to WhatsApp to delete them. This cannot be undone.").into_owned(),
        (true, Some(count)) => crate::i18n::ngettext(locale, "Everyone in this chat will see \"This message was deleted\" in place of the selected message. This cannot be undone.", "Everyone in this chat will see \"This message was deleted\" in place of the selected messages. This cannot be undone.", count as u32).into_owned(),
    }
}

/// A confirmation: the question, what it does (the first paragraph in the
/// text colour, any after it as a smaller note), Cancel, and one button that
/// queues `actions`. The offline probes and the native sheet both read it, so the
/// words and the actions cannot drift apart.
pub(crate) struct Confirm {
    pub heading: String,
    pub body: Vec<String>,
    pub button: String,
    pub actions: Vec<Action>,
    /// Whether the button also closes the dialog. Actions that end it
    /// themselves (a reset link, a removed member) leave it to them.
    pub close: bool,
    /// Red, and Return does not press it: a stray key must not destroy anything.
    pub destructive: bool,
}

impl Confirm {
    fn new(heading: String, body: Vec<String>, button: String, actions: Vec<Action>) -> Self {
        Self {
            heading,
            body,
            button,
            actions,
            close: true,
            destructive: true,
        }
    }
}

/// The confirmation `dialog` asks, when it is one of the plain ones. Callers
/// pass the app's own state; the text is translated here.
pub(crate) fn confirm_of(app: &App, dialog: &Dialog) -> Option<Confirm> {
    use crate::i18n::gettext;
    let locale = app.locale;
    let chat_name = |id: &str| {
        app.chat(id).map_or_else(
            || gettext(locale, "this chat").into_owned(),
            |chat| chat.name.clone(),
        )
    };
    Some(match dialog {
        Dialog::ConfirmStartOver => Confirm::new(
            gettext(locale, "Start over?").into_owned(),
            vec![
                gettext(locale, "FS Whats keeps your unreadable archive as a separate file, creates a new one, and asks you to link again. Linking again brings back recent history from your phone. Afterwards, remove the old FS Whats entry under Linked devices on your phone.").into_owned(),
                gettext(locale, "If you can restore the original keyring instead, choose Cancel and Try again: nothing is lost that way.").into_owned(),
            ],
            gettext(locale, "Start over").into_owned(),
            vec![Action::StartOverArchive],
        ),
        Dialog::ConfirmUnlink => Confirm::new(
            gettext(locale, "Unlink this computer?").into_owned(),
            vec![gettext(locale, "This removes the device from WhatsApp and deletes the chats stored here. You can link again with a new code.").into_owned()],
            gettext(locale, "Unlink").into_owned(),
            vec![Action::Unlink],
        ),
        Dialog::ConfirmClearMediaCache(id) => {
            let account = app
                .accounts
                .iter()
                .find(|account| account.id == *id)
                .map(|account| account.display_label(locale))
                .unwrap_or_default();
            Confirm::new(
                gettext(locale, "Clear the media cache?").into_owned(),
                vec![
                    gettext(locale, "This deletes the photos, videos, stickers and files {account} downloaded to this computer. Messages stay, and attachments download again when you open them, while WhatsApp still has them.").into_owned()
                        .replace("{account}", &account),
                    gettext(locale, "Files in a download folder you chose are kept.").into_owned(),
                ],
                gettext(locale, "Clear").into_owned(),
                vec![Action::ClearMediaCache(id.clone())],
            )
        }
        Dialog::ConfirmRemoveAccount(id) => Confirm::new(
            gettext(locale, "Remove this account?").into_owned(),
            vec![gettext(locale, "This unlinks the number on this computer and deletes its local chats. Other accounts stay.").into_owned()],
            gettext(locale, "Remove").into_owned(),
            vec![Action::RemoveAccount(id.clone())],
        ),
        Dialog::ConfirmDeleteChat(id) => Confirm::new(
            gettext(locale, "Delete chat?").into_owned(),
            vec![gettext(locale, "This deletes your chat with {name}, including all messages, on this computer and on your phone. It cannot be undone.").into_owned()
                .replace("{name}", &chat_name(id))],
            gettext(locale, "Delete").into_owned(),
            vec![Action::DeleteChat(id.clone())],
        ),
        Dialog::ConfirmClearChat(id) => Confirm::new(
            gettext(locale, "Clear chat?").into_owned(),
            vec![gettext(locale, "This clears every message in your chat with {name}, including downloaded media, on this computer and on your phone. The chat itself stays. It cannot be undone.").into_owned()
                .replace("{name}", &chat_name(id))],
            gettext(locale, "Clear chat").into_owned(),
            vec![Action::ClearChat(id.clone())],
        ),
        Dialog::ConfirmBlock { chat, blocked, .. } => {
            let name = super::blocking::name(app, chat);
            Confirm::new(
                if *blocked {
                    gettext(locale, "Block contact?").into_owned()
                } else {
                    gettext(locale, "Unblock contact?").into_owned()
                },
                vec![if *blocked {
                    gettext(locale, "Block {name}? You will no longer receive their direct messages or calls. This keeps your chat history.").into_owned()
                } else {
                    gettext(locale, "Unblock {name}? You will be able to exchange messages and calls again.").into_owned()
                }
                .replace("{name}", &name)],
                if *blocked { gettext(locale, "Block").into_owned() } else { gettext(locale, "Unblock").into_owned() },
                vec![Action::SetBlocked {
                    chat: chat.clone(),
                    blocked: *blocked,
                }],
            )
        }
        Dialog::ConfirmDeleteMessage {
            chat,
            message,
            for_everyone,
        } => delete_confirm(
            locale,
            chat,
            std::slice::from_ref(message),
            *for_everyone,
            false,
        ),
        Dialog::ConfirmDeleteSelection {
            chat,
            messages,
            for_everyone,
        } => delete_confirm(locale, chat, messages, *for_everyone, true),
        Dialog::ConfirmRemoveStickerPack { name, dir } => Confirm::new(
            gettext(locale, "Remove sticker pack?").into_owned(),
            vec![gettext(locale, "This deletes \"{name}\" and its stickers from this computer. To use it again, import it again.").into_owned()
                .replace("{name}", name)],
            gettext(locale, "Remove").into_owned(),
            vec![Action::DeleteStickerPack(dir.clone())],
        ),
        Dialog::ConfirmResetInviteLink(chat) => Confirm {
            close: false,
            ..Confirm::new(
                gettext(locale, "Reset the invite link?").into_owned(),
                vec![gettext(locale, "The current link will stop working, and nobody can join with it any more. A new link replaces it.").into_owned()],
                gettext(locale, "Reset link").into_owned(),
                vec![Action::ResetInviteLink(chat.clone())],
            )
        },
        Dialog::ConfirmJoinCallLink { token, video } => Confirm {
            close: false,
            destructive: false,
            ..Confirm::new(
                gettext(locale, "Join the call?").into_owned(),
                vec![if *video {
                    gettext(locale, "This link joins a video call. Your microphone and camera turn on as you join.").into_owned()
                } else {
                    gettext(locale, "This link joins a voice call. Your microphone turns on as you join.").into_owned()
                }],
                gettext(locale, "Join").into_owned(),
                vec![Action::JoinCallLink {
                    token: token.clone(),
                    video: *video,
                }],
            )
        },
        Dialog::ConfirmRemoveMember { chat, member } => {
            let name = app.display_name(member);
            let group = app
                .chat(chat)
                .map(|chat| app.chat_title(chat))
                .unwrap_or_default();
            Confirm {
                close: false,
                ..Confirm::new(
                    gettext(locale, "Remove from the group?").into_owned(),
                    vec![gettext(locale, "{name} will no longer receive messages from {group}. You can add them again later.").into_owned()
                        .replace("{name}", &name)
                        .replace("{group}", &group)],
                    gettext(locale, "Remove").into_owned(),
                    vec![Action::ChangeGroupMember {
                        chat: chat.clone(),
                        member: member.clone(),
                        change: crate::group_admin::MemberChange::Remove,
                    }],
                )
            }
        }
        _ => return None,
    })
}

/// Deleting one message or the whole selection, for me or for everyone. A
/// confirmed selection ends.
fn delete_confirm(
    locale: crate::i18n::Locale,
    chat: &str,
    ids: &[String],
    for_everyone: bool,
    selection: bool,
) -> Confirm {
    let heading = if for_everyone {
        crate::i18n::gettext(locale, "Delete for everyone?")
    } else {
        crate::i18n::gettext(locale, "Delete for me?")
    };
    let body = deletion_body(locale, for_everyone, selection.then_some(ids.len()));
    let body = if selection && !ids.is_empty() {
        vec![selected_message_count(locale, ids.len()), body]
    } else {
        vec![body]
    };
    let mut actions: Vec<Action> = ids
        .iter()
        .map(|id| {
            let (chat, id) = (chat.to_owned(), id.clone());
            if for_everyone {
                Action::DeleteForEveryone { chat, id }
            } else {
                Action::DeleteForMe { chat, id }
            }
        })
        .collect();
    if selection {
        actions.push(Action::CancelSelection);
    }
    Confirm::new(
        heading.into_owned(),
        body,
        crate::i18n::gettext(locale, "Delete").into_owned(),
        actions,
    )
}

/// Whether the confirming button works: blocking waits for the phone.
pub(crate) fn confirm_enabled(app: &App, dialog: &Dialog) -> bool {
    !matches!(dialog, Dialog::ConfirmBlock { .. })
        || (app.is_connected() && app.blocklist.editable())
}

#[cfg(test)]
mod tests {
    #[test]
    fn forward_search_ignores_case_and_accents() {
        for query in ["debora", "DÉB", "De\u{301}bora"] {
            let needle = crate::util::search_key(query);
            assert!(super::forward_matches("Débora", None, &needle), "{query}");
            assert!(
                super::forward_matches("De\u{301}bora", None, &needle),
                "{query}"
            );
        }
        let needle = crate::util::search_key("5511");
        assert!(super::forward_matches(
            "Ada",
            Some("5511999990000"),
            &needle
        ));
        assert!(!super::forward_matches(
            "Ada",
            None,
            &crate::util::search_key("bob")
        ));
    }

    #[test]
    fn chinese_delete_body_is_neutral_for_one_or_multiple_selected_messages() {
        for count in [1, 2] {
            let body =
                super::deletion_body(crate::i18n::Locale::ChineseSimplified, false, Some(count));
            assert!(body.contains("手机和关联设备"), "{body}");
            assert!(body.contains("所选消息"), "{body}");
            assert!(!body.contains("这些消息"), "{body}");
        }
    }
    use crate::model::{Chat, ChatKind};

    #[test]
    fn locked_chats_are_not_forward_destinations() {
        let mut chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        chat.locked = true;

        assert!(!super::forwardable(&chat));

        chat.locked = false;
        assert!(super::forwardable(&chat));

        chat.kind = ChatKind::Broadcast;
        assert!(!super::forwardable(&chat));
    }
}

#[cfg(test)]
mod deletion_count_tests {
    #[test]
    fn confirmation_counts_include_a_single_selected_message() {
        assert_eq!(
            super::selected_message_count(crate::i18n::Locale::English, 1),
            "1 selected message"
        );
        assert_eq!(
            super::selected_message_count(crate::i18n::Locale::English, 2),
            "2 selected messages"
        );
        for (count, expected) in [
            (1, "1 сообщение выбрано"),
            (2, "2 сообщения выбрано"),
            (5, "5 сообщений выбрано"),
        ] {
            assert_eq!(
                super::selected_message_count(crate::i18n::Locale::Russian, count),
                expected
            );
        }
    }
}
