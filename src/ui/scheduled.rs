//! Messages written for later: the sheet that writes or changes one, and the
//! page beside the rail with what is waiting and what became of the rest.
use super::calls::Empty;
use super::native_pages::{Page, avatar_row};
use crate::app::App;
use crate::i18n::gettext;
use crate::macos::chat_list::{ListEvent, Row, Run, extra, flag};
use crate::macos::sheet::{Button, Field, Role, Spec};
use crate::model::{Action, Delivery, Dialog, Scheduled, ScheduledOp, ScheduledState};
use crate::theme::Icon;

/// Which of them the page lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Waiting,
    Sent,
    Missed,
}

impl Filter {
    pub const EVERY: [Self; 4] = [Self::All, Self::Waiting, Self::Sent, Self::Missed];

    pub fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Waiting => "waiting",
            Self::Sent => "sent",
            Self::Missed => "missed",
        }
    }

    pub fn label(self, locale: crate::i18n::Locale) -> String {
        match self {
            Self::All => gettext(locale, "All"),
            Self::Waiting => gettext(locale, "Waiting"),
            Self::Sent => gettext(locale, "Sent"),
            Self::Missed => gettext(locale, "Missed"),
        }
        .into_owned()
    }

    /// Whatever did not go out is under Missed, a failed send included.
    fn admits(self, state: &ScheduledState) -> bool {
        match self {
            Self::All => true,
            Self::Waiting => *state == ScheduledState::Waiting,
            Self::Missed => mark(state) == 4,
            Self::Sent => *state != ScheduledState::Waiting && mark(state) != 4,
        }
    }
}

/// A chip of the page; a second click on the lit one shows everything again.
pub(super) fn choose(app: &mut App, key: &str) {
    if let Some(filter) = Filter::EVERY.into_iter().find(|f| f.key() == key) {
        app.schedules.filter = if app.schedules.filter == filter {
            Filter::All
        } else {
            filter
        };
    }
}

/// What an account knows of its scheduled messages.
#[derive(Default)]
pub struct Schedules {
    pub items: Vec<Scheduled>,
    pub search: String,
    pub filter: Filter,
    /// The one in the sheet, with names instead of numbers in its mentions.
    pub draft: Option<Scheduled>,
}

/// An hour from now, on the next five minutes.
fn suggested(now: i64) -> i64 {
    (now + 3600 + 299) / 300 * 300
}

fn shown(app: &App, item: &Scheduled) -> String {
    let mut text = item.text.clone();
    for id in &item.mentions {
        if let Some(user) = id.split('@').next() {
            text = text.replace(&format!("@{user}"), &format!("@{}", app.mention_name(id)));
        }
    }
    text
}

/// Fills the draft as the sheet opens: the composer's words, or a saved one.
pub(crate) fn open(app: &mut App, chat: &str, id: Option<i64>) {
    let now = crate::util::now();
    let saved = id.and_then(|id| app.schedules.items.iter().find(|i| i.id == Some(id)));
    let draft = match saved {
        Some(item) => Scheduled {
            text: shown(app, item),
            due: if item.due > now {
                item.due
            } else {
                suggested(now)
            },
            ..item.clone()
        },
        None => Scheduled {
            id: None,
            chat: chat.to_owned(),
            text: app.composer.clone(),
            mentions: Vec::new(),
            due: suggested(now),
            state: ScheduledState::Waiting,
            message: None,
        },
    };
    app.schedules.draft = Some(draft);
}

/// Chats whose messages may be listed now.
fn listed(app: &App) -> impl Iterator<Item = &Scheduled> {
    app.schedules.items.iter().filter(|item| {
        app.locked_folder_open() || !app.chat(&item.chat).is_some_and(|chat| chat.locked)
    })
}

/// What became of it in words, for those that did not go out.
fn trouble(app: &App, state: &ScheduledState) -> Option<String> {
    let text = match state {
        ScheduledState::Missed => gettext(app.locale, "Missed"),
        ScheduledState::Refused => gettext(app.locale, "Not allowed"),
        ScheduledState::Sent(None | Some(Delivery::Failed)) => gettext(app.locale, "Not sent"),
        _ => return None,
    };
    Some(text.into_owned())
}

/// The mark before the line, as a chat row's: a clock while it waits, then the
/// ticks of its message.
fn mark(state: &ScheduledState) -> u8 {
    match state {
        ScheduledState::Waiting | ScheduledState::Sent(Some(Delivery::Pending)) => 1,
        ScheduledState::Sent(Some(Delivery::Sent | Delivery::None)) => 2,
        ScheduledState::Sent(Some(Delivery::Delivered | Delivery::Read | Delivery::Played)) => 3,
        _ => 4,
    }
}

/// How it stands, for VoiceOver.
fn standing(app: &App, state: &ScheduledState) -> String {
    trouble(app, state).unwrap_or_else(|| {
        match state {
            ScheduledState::Waiting => gettext(app.locale, "Waiting"),
            ScheduledState::Sent(Some(Delivery::Pending)) => gettext(app.locale, "Sending"),
            ScheduledState::Sent(Some(Delivery::Delivered)) => gettext(app.locale, "Delivered"),
            ScheduledState::Sent(Some(Delivery::Read | Delivery::Played)) => {
                gettext(app.locale, "Read")
            }
            _ => gettext(app.locale, "Sent"),
        }
        .into_owned()
    })
}

pub(super) fn list(app: &mut App) -> Result<Page, Empty> {
    let needle = crate::util::search_key(app.schedules.search.trim());
    let filter = app.schedules.filter;
    let items: Vec<_> = listed(app)
        .filter(|item| filter.admits(&item.state))
        .filter(|item| {
            needle.is_empty()
                || crate::util::search_key(&shown(app, item)).contains(&needle)
                || crate::util::search_key(&app.chat_title_of(&item.chat)).contains(&needle)
        })
        .cloned()
        .collect();
    if items.is_empty() && listed(app).next().is_some() {
        return Err(Empty {
            icon: Icon::Calendar,
            title: gettext(app.locale, "No matches").into_owned(),
            body: gettext(app.locale, "Try another word, or choose All.").into_owned(),
        });
    }
    if items.is_empty() {
        return Err(Empty {
            icon: Icon::Calendar,
            title: gettext(app.locale, "Nothing scheduled").into_owned(),
            body: gettext(
                app.locale,
                "In a chat, choose Schedule message in the plus menu to write one for later.",
            )
            .into_owned(),
        });
    }
    let rows = items.iter().map(|item| row(app, item)).collect();
    Ok(Page {
        kind: super::native_pages::SCHEDULED,
        rows,
        selected: String::new(),
        label: gettext(app.locale, "Scheduled messages").into_owned(),
    })
}

fn row(app: &mut App, item: &Scheduled) -> Row {
    let palette = app.palette;
    let name = app.chat_title_of(&item.chat);
    let picture = app.avatar(&item.chat);
    let id = item.id.unwrap_or_default().to_string();
    let mut row = avatar_row(&palette, id, &name, &item.chat, picture);
    let text = shown(app, item);
    let line = text.replace(['\n', '\r'], " ");
    row.stamp = crate::util::due_stamp(app.locale, item.due);
    row.access = format!(
        "{name}, {}, {}, {line}",
        standing(app, &item.state),
        row.stamp
    );
    row.tooltip = text;
    let waiting = item.state == ScheduledState::Waiting;
    row.stamp_rgba = (if waiting { palette.accent } else { palette.dim }).to_srgba_unmultiplied();
    row.extra = extra::NAME_MEDIUM;
    row.flags |= flag::TICK_SLOT;
    row.tick = mark(&item.state);
    let read = matches!(
        item.state,
        ScheduledState::Sent(Some(Delivery::Read | Delivery::Played))
    );
    let trouble = trouble(app, &item.state);
    row.tick_rgba = (if trouble.is_some() {
        palette.danger
    } else if read {
        palette.read
    } else {
        palette.dim
    })
    .to_srgba_unmultiplied();
    if let Some(words) = trouble {
        row.runs.push(Run {
            text: format!("{words} · "),
            weight: 0,
            rgba: palette.danger.to_srgba_unmultiplied(),
        });
    }
    row.runs.push(Run {
        text: line,
        weight: 0,
        rgba: palette.secondary.to_srgba_unmultiplied(),
    });
    row
}

/// One that went out opens at its message beside the list, the rest in the
/// sheet that changes them.
pub(super) fn activate(app: &mut App, event: ListEvent) {
    let ListEvent::Open(row) = event else {
        return;
    };
    let Some(item) = listed(app)
        .find(|item| item.id.map(|id| id.to_string()).as_deref() == Some(row.as_str()))
        .cloned()
    else {
        return;
    };
    match (&item.state, item.message) {
        (ScheduledState::Sent(_), Some(message)) => app.actions.push(Action::OpenMessage {
            chat: item.chat,
            message,
        }),
        (ScheduledState::Sent(_), None) => {}
        _ => app.actions.push(Action::ShowDialog(Dialog::Schedule {
            chat: item.chat,
            id: item.id,
        })),
    }
}

fn problem(app: &App) -> Option<String> {
    let draft = app.schedules.draft.as_ref()?;
    (draft.due <= crate::util::now())
        .then(|| gettext(app.locale, "Choose a time that has not passed.").into_owned())
}

pub(super) fn edit(app: &App, key: String, chat: &str) -> Spec {
    let locale = app.locale;
    let Some(draft) = &app.schedules.draft else {
        return Spec {
            key,
            title: gettext(locale, "Schedule message").into_owned(),
            buttons: vec![Button::new(gettext(locale, "Close"), Role::Cancel)],
            ..Spec::default()
        };
    };
    let error = problem(app);
    let ready = !draft.text.trim().is_empty();
    let mut buttons = vec![
        Button::new(
            if draft.id.is_some() {
                gettext(locale, "Save")
            } else {
                gettext(locale, "Schedule")
            },
            Role::Primary,
        )
        .enabled(ready && error.is_none()),
        Button::new(gettext(locale, "Cancel"), Role::Cancel),
    ];
    if draft.id.is_some() {
        buttons.push(
            Button::new(gettext(locale, "Send now"), Role::Normal)
                .enabled(ready && app.link.is_connected()),
        );
        buttons.push(Button::new(gettext(locale, "Delete"), Role::Normal));
    }
    Spec {
        key,
        title: gettext(locale, "Message to {name}").replace("{name}", &app.chat_title_of(chat)),
        fields: vec![
            Field {
                id: "text".into(),
                placeholder: gettext(locale, "Message").into_owned(),
                initial: draft.text.clone(),
                multiline: true,
                ..Field::default()
            },
            Field {
                id: "due".into(),
                placeholder: gettext(locale, "Date and time").into_owned(),
                initial: draft.due.to_string(),
                date: true,
                ..Field::default()
            },
        ],
        error,
        note: Some(
            gettext(
                locale,
                "FS Whats must be running and your Mac awake at that time. If it is more than 10 minutes late, it is not sent and you are told.",
            )
            .into_owned(),
        ),
        buttons,
        ..Spec::default()
    }
}

pub(super) fn mirror(app: &mut App, text: Option<String>, due: Option<String>) {
    let Some(draft) = &mut app.schedules.draft else {
        return;
    };
    if let Some(text) = text {
        draft.text = text;
    }
    if let Some(due) = due.and_then(|due| due.parse::<i64>().ok()) {
        draft.due = due - due.rem_euclid(60);
    }
}

pub(super) fn press_edit(app: &mut App, index: usize) {
    let saved = app.schedules.draft.as_ref().and_then(|draft| draft.id);
    match index {
        0 if problem(app).is_none() => app.actions.push(Action::SaveSchedule { now: false }),
        2 if saved.is_some() => app.actions.push(Action::SaveSchedule { now: true }),
        3 => {
            if let Some(id) = saved {
                app.actions.push(Action::Scheduled(ScheduledOp::Delete(id)));
                app.actions.push(Action::CloseDialog);
            }
        }
        1 => app.actions.push(Action::CloseDialog),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::NativeHost;
    use crate::backend::{Backend, Command};
    use crate::macos::sheet::Event;
    use crate::model::Chat;

    const ANA: &str = "15550100001@s.whatsapp.net";

    fn event(app: &mut App, kind: &str, index: usize, row: &str, fields: &[(&str, String)]) {
        let dialog = app.dialog.clone().unwrap();
        let event = Event {
            kind: kind.into(),
            index,
            row: row.into(),
            fields: fields
                .iter()
                .map(|(id, value)| ((*id).to_owned(), value.clone()))
                .collect(),
            ..Event::default()
        };
        crate::ui::native_dialogs::answer(app, &dialog, &event);
        app.apply_actions(&NativeHost::default());
    }

    #[test]
    fn a_message_is_scheduled_changed_sent_early_and_deleted() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        let (backend, mut commands, _events) = Backend::recording_with_events();
        app.backend = backend;
        app.link = crate::backend::LinkStatus::Connected;
        app.chats.push(Chat::new(ANA.into(), "Ana".into()));
        app.open_chat = Some(ANA.into());
        app.composer = "Happy birthday".into();
        let mut ops = move || -> Vec<ScheduledOp> {
            std::iter::from_fn(|| commands.try_recv().ok())
                .filter_map(|command| match command {
                    Command::Scheduled(op) => Some(op),
                    Command::SendText { .. } => panic!("nothing goes out from the window"),
                    _ => None,
                })
                .collect()
        };
        app.actions.push(Action::ShowDialog(Dialog::Schedule {
            chat: ANA.into(),
            id: None,
        }));
        app.apply_actions(&NativeHost::default());
        let words = ("text", "Happy birthday!".to_owned());
        event(
            &mut app,
            "change",
            0,
            "",
            &[words.clone(), ("due", "60".into())],
        );
        assert!(!edit(&app, String::new(), ANA).buttons[0].enabled, "past");
        event(
            &mut app,
            "button",
            0,
            "",
            &[words.clone(), ("due", "60".into())],
        );
        assert!(ops().is_empty());
        assert_eq!(app.composer, "Happy birthday", "still only a draft");
        let due = (crate::util::now() / 60 + 90) * 60;
        event(
            &mut app,
            "button",
            0,
            "",
            &[words, ("due", (due + 20).to_string())],
        );
        let Some(ScheduledOp::Save(mut item)) = ops().pop() else {
            panic!("not saved")
        };
        assert_eq!((item.text.as_str(), item.due), ("Happy birthday!", due));
        assert!(app.composer.is_empty() && app.dialog.is_none());

        item.id = Some(7);
        app.schedules.items = vec![item];
        app.actions
            .push(Action::Open(crate::model::Page::Scheduled));
        app.apply_actions(&NativeHost::default());
        assert_eq!(ops(), [ScheduledOp::List]);
        let rows = list(&mut app).ok().unwrap().rows;
        assert_eq!((rows.len(), rows[0].tick), (1, 1));
        let pick = |app: &mut App| {
            activate(app, ListEvent::Open("7".into()));
            app.apply_actions(&NativeHost::default());
        };
        pick(&mut app);
        assert!(matches!(
            app.dialog,
            Some(Dialog::Schedule { id: Some(7), .. })
        ));
        app.composer = "Something else".into();
        event(
            &mut app,
            "button",
            2,
            "",
            &[("text", "Now!".into()), ("due", due.to_string())],
        );
        assert!(matches!(&ops()[..], [ScheduledOp::Save(item)]
            if item.id == Some(7) && item.text == "Now!" && item.due <= crate::util::now()));
        assert_eq!(
            app.composer, "Something else",
            "another draft is left alone"
        );
        pick(&mut app);
        event(&mut app, "button", 3, "", &[]);
        assert!(ops().contains(&ScheduledOp::Delete(7)));
        assert_eq!(app.dialog, None);
        assert_eq!(app.page, crate::model::Page::Scheduled);

        let first = app.schedules.items[0].clone();
        app.schedules.items.push(Scheduled {
            id: Some(8),
            text: "Buenos días".into(),
            state: ScheduledState::Missed,
            ..first
        });
        let ids = |app: &mut App| -> Vec<String> {
            list(app).map_or_else(
                |_| Vec::new(),
                |page| page.rows.into_iter().map(|row| row.id).collect(),
            )
        };
        assert_eq!(ids(&mut app), ["7", "8"]);
        choose(&mut app, "missed");
        assert_eq!(ids(&mut app), ["8"]);
        choose(&mut app, "sent");
        assert!(ids(&mut app).is_empty());
        choose(&mut app, "sent");
        app.schedules.search = "DIAS".into();
        assert_eq!(ids(&mut app), ["8"]);
        app.schedules.search = "ana".into();
        assert_eq!(ids(&mut app), ["7", "8"]);
        app.schedules.search.clear();

        app.chats[0].locked = true;
        assert!(list(&mut app).is_err());
    }
}
