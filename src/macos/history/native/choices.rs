//! Native ballots and interactive cards. Only presentation data crosses the ABI.
use super::{App, FfiStr, Row, history_rows};
use crate::model::{Action, Content, Dialog, InteractiveAction, Message};
use crate::ui::{conversation, polls};
use history_rows::Choice;
use std::hash::{Hash, Hasher};

const FIRST: i32 = 5000;

pub(super) fn fingerprint(key: u64, app: &App, writable: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (key, app.is_connected(), writable, app.contacts.len()).hash(&mut h);
    for pending in [&app.poll_voting, &app.interactive_sending] {
        pending.len().hash(&mut h);
        for entry in pending {
            entry.hash(&mut h);
        }
    }
    h.finish()
}

// HistorySharedCard consumes a heading (11–16), optional note (17) and
// actionable rows (18–20). The vCard and map target always stay in Rust.
fn info(kind: u8, label: String, detail: Option<String>) -> Choice {
    Choice {
        kind,
        label,
        hint: detail.unwrap_or_default(),
        ..Default::default()
    }
}
fn button(kind: u8, label: String, code: i32) -> Choice {
    Choice {
        kind,
        label,
        enabled: true,
        code,
        ..Default::default()
    }
}

pub(super) fn list(app: &App, m: &Message, writable: bool) -> Box<[Choice]> {
    let label = |key| crate::i18n::gettext(app.locale, key).into_owned();
    let connected = app.is_connected();
    let mut rows = Vec::new();
    let code = |index| {
        i32::try_from(index)
            .ok()
            .and_then(|i| FIRST.checked_add(i))
            .unwrap_or_default()
    };
    match &m.content {
        Content::Contact {
            display_name,
            vcard,
        } => {
            let contact = crate::shared_card::shared_contact_details(vcard, display_name);
            let name = contact.as_ref().map_or(display_name, |c| &c.name);
            rows.push(info(
                11,
                name.clone(),
                contact
                    .as_ref()
                    .map(crate::shared_card::shared_contact_number),
            ));
            if let Some(account) = contact.and_then(|c| c.account) {
                rows.push(button(18, label("Chat"), 38));
                if !app
                    .contacts
                    .contains_key(&format!("{account}@s.whatsapp.net"))
                {
                    rows.push(button(19, label("Add"), 39));
                }
            }
        }
        Content::Location {
            latitude,
            longitude,
            name,
            address,
        } => {
            let spot = crate::geo::Spot {
                latitude: *latitude,
                longitude: *longitude,
            };
            rows.push(info(
                12,
                name.clone().unwrap_or_else(|| label("Location")),
                Some(address.clone().unwrap_or_else(|| spot.text())),
            ));
            rows.push(button(20, label("Open in a map"), 40));
        }
        Content::LiveLocation { .. } => {
            let (title, detail, note) =
                crate::shared_card::live_text(app.locale, m, crate::util::now());
            rows.push(info(12, title, detail));
            if let Some(note) = note {
                rows.push(info(17, note, None));
            }
            rows.push(button(20, label("Open in a map"), 40));
        }
        Content::StickerPack {
            name,
            publisher,
            count,
            caption,
        } => {
            rows.push(info(
                13,
                name.clone(),
                Some(crate::shared_card::pack_detail(
                    app.locale, publisher, *count,
                )),
            ));
            if let Some(caption) = caption {
                rows.push(info(17, caption.clone(), None));
            }
            rows.push(button(20, label("View stickers"), 41));
        }
        Content::PhoneOnly {
            live_location: true,
            ..
        } => rows.push(info(
            16,
            label("Live location"),
            Some(label("Open WhatsApp on your phone to follow it.")),
        )),
        Content::PhoneOnly {
            view_once, once, ..
        } => rows.push(info(
            14,
            crate::shared_card::phone_text(app.locale, *view_once, *once),
            None,
        )),
        // Not a kind we cannot show: it is still being asked for.
        Content::Unsupported { what } if what.starts_with("Waiting for this message") => {
            rows.push(info(
                15,
                crate::model::unsupported_kind(app.locale, what).into_owned(),
                None,
            ));
        }
        Content::Unsupported { what } => rows.push(info(
            15,
            label("Unsupported: {what}")
                .replace("{what}", &crate::model::unsupported_kind(app.locale, what)),
            None,
        )),
        Content::Poll { options, state, .. } => {
            let pending = !app.poll_voting.is_empty()
                && app.poll_voting.contains(&(m.chat.clone(), m.id.clone()));
            let refresh = connected && state.refresh_needed && !state.refreshing;
            rows.push(Choice {
                kind: 1,
                label: if state.selectable == 1 {
                    label("Select one answer")
                } else {
                    label("Select answers")
                },
                code: if refresh { 36 } else { 0 },
                enabled: refresh,
                ..Choice::default()
            });
            for (i, option) in options.iter().enumerate() {
                rows.push(Choice {
                    kind: 2,
                    label: option.clone(),
                    enabled: connected && state.can_vote && !pending,
                    selected: state.selected.contains(&i),
                    count: state.counts.get(i).copied().unwrap_or_default(),
                    voters: state.voters,
                    code: code(i),
                    ..Choice::default()
                });
            }
            rows.push(Choice {
                kind: 3,
                label: polls::vote_detail(app.locale, state, pending).into_owned(),
                ..Choice::default()
            });
            if !state.can_vote || !connected {
                rows.push(Choice {
                    kind: 3,
                    label: if state.can_vote {
                        label("Reconnect to vote")
                    } else {
                        label("Voting key unavailable · use your phone")
                    },
                    ..Choice::default()
                });
            }
            rows.push(Choice {
                kind: 4,
                label: label("Show votes"),
                enabled: state.voters > 0,
                code: 37,
                ..Choice::default()
            });
        }
        Content::Interactive { card: Some(c), .. } => {
            for (i, b) in c.buttons.iter().enumerate() {
                let reason = conversation::interactive_blocker(
                    m,
                    b,
                    connected,
                    writable,
                    &app.interactive_sending,
                );
                let kind = if b.url.is_some() {
                    5
                } else {
                    match b.action {
                        InteractiveAction::Reply => 6,
                        InteractiveAction::Copy(_) => 7,
                        InteractiveAction::Select(_) => 8,
                        InteractiveAction::Unavailable => 9,
                    }
                };
                rows.push(Choice {
                    kind,
                    label: b.label.clone(),
                    enabled: reason.is_none(),
                    hint: reason.map(|r| r.said(app.locale)).unwrap_or_default(),
                    code: code(i),
                    ..Choice::default()
                });
            }
            if c.needs_phone {
                rows.push(Choice {
                    kind: 10,
                    label: label("More content in WhatsApp Web or on your phone"),
                    ..Choice::default()
                });
            }
        }
        _ => {}
    }
    rows.into_boxed_slice()
}

// A click can race an edit, a disconnect or an in-flight reply. Check both
// what was displayed and the capability of the current archive message.
pub(super) fn action(app: &App, chat: &str, row: &Row, code: i32) -> Option<Action> {
    let current = app.current_chat()?;
    if current.id != chat
        || app.dialog.is_some()
        || app.selection.is_some()
        || !row.choices.iter().any(|c| c.code == code && c.enabled)
    {
        return None;
    }
    let m = app.conversations.get(chat)?.message(&row.id)?;
    if history_rows::interaction_revision(m) != row.revision
        || !list(app, m, current.can_send())
            .iter()
            .any(|c| c.code == code && c.enabled)
    {
        return None;
    }
    let message = m.id.clone();
    match (&m.content, code) {
        (
            Content::Contact {
                display_name,
                vcard,
            },
            38 | 39,
        ) => {
            let c = crate::shared_card::shared_contact_details(vcard, display_name)?;
            let account = c.account?;
            if code == 38 {
                Some(Action::StartChat {
                    id: format!("{account}@s.whatsapp.net"),
                    name: c.name,
                    dismiss_dialog: true,
                })
            } else {
                let (first, last) = crate::util::editor_names(&c.name, c.first_name.as_deref());
                Some(Action::NewContact {
                    phone: format!("+{account}"),
                    first,
                    last,
                    to_phone: None,
                })
            }
        }
        (
            Content::Location {
                latitude,
                longitude,
                ..
            }
            | Content::LiveLocation {
                latitude,
                longitude,
                ..
            },
            40,
        ) => Some(Action::OpenUrl(crate::geo::map_url(crate::geo::Spot {
            latitude: *latitude,
            longitude: *longitude,
        }))),
        (Content::StickerPack { .. }, 41) => Some(Action::ViewStickerPack(message)),
        (Content::Poll { .. }, 36) => Some(Action::RefreshPoll {
            chat: chat.into(),
            message,
        }),
        (Content::Poll { .. }, 37) => Some(Action::ShowDialog(Dialog::PollResults {
            chat: chat.into(),
            message,
        })),
        (Content::Poll { options, state, .. }, FIRST..) => {
            let i = (code - FIRST) as usize;
            options.get(i)?;
            Some(Action::VotePoll {
                chat: chat.into(),
                message,
                choices: polls::selection_after_click(state, i)?,
            })
        }
        (Content::Interactive { card: Some(c), .. }, FIRST..) => {
            let i = (code - FIRST) as usize;
            conversation::interactive_action(m, i, c.buttons.get(i)?)
        }
        _ => None,
    }
}

#[repr(C)]
pub(super) struct FfiChoice {
    label: FfiStr,
    hint: FfiStr,
    kind: u8,
    enabled: u8,
    selected: u8,
    count: usize,
    voters: usize,
    code: i32,
}
pub(super) fn ffi(c: &Choice) -> FfiChoice {
    FfiChoice {
        label: FfiStr::of(&c.label),
        hint: FfiStr::of(&c.hint),
        kind: c.kind,
        enabled: c.enabled.into(),
        selected: c.selected.into(),
        count: c.count,
        voters: c.voters,
        code: c.code,
    }
}
