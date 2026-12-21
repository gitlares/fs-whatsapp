//! Calls as the history shows them: the entry a call leaves among a chat's
//! messages, and the Calls tab, laid out as WhatsApp's: the call history in
//! the list pane (or the new-call list over it), and beside it the open chat
//! or, with none open, the way to start a call.
//!
//! Both read the same entries, which come from WhatsApp's own records (the
//! phone's call log and the call-log messages in history) and from the calls
//! FS Whats took part in.

use super::native_pages::{self as pages, Page, avatar_row, icon};
use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext};
use crate::macos::chat_list::{ListEvent, Row, Run, extra, kind};
use crate::model::{Action, CallFilter, CallStatus, Content, Message};
use crate::theme::Icon;

/// One call, as its entry reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Whether this account placed the call.
    pub from_me: bool,
    pub video: bool,
    pub status: CallStatus,
    /// Seconds the call was up.
    pub duration: u64,
    pub group: bool,
    /// How many people were on a group call, this account counted once, from the entry's own
    /// record; `None` for a one-to-one call and for a group call whose record never named who
    /// took part. The Calls page's history row is where it is drawn.
    pub participants: Option<u32>,
}

impl Entry {
    /// The entry of a call message, if it is one.
    pub fn of(message: &Message) -> Option<Self> {
        match message.content {
            Content::Call {
                video,
                status,
                duration,
                group,
                participants,
            } => Some(Self {
                from_me: message.from_me,
                video,
                status,
                duration,
                group,
                participants,
            }),
            _ => None,
        }
    }

    /// One glyph for the state: the arrow says which way an answered call
    /// went, the camera what it carried, and a call that never connected has
    /// the missed or the slashed handset.
    pub fn icon(&self) -> Icon {
        match self.status {
            CallStatus::Missed | CallStatus::NoAnswer => Icon::PhoneMissed,
            CallStatus::Declined
            | CallStatus::DeclinedElsewhere
            | CallStatus::Busy
            | CallStatus::Failed
            | CallStatus::ConnectionLost => Icon::PhoneOff,
            CallStatus::Answered | CallStatus::AnsweredElsewhere => {
                if self.video {
                    Icon::Video
                } else if self.from_me {
                    Icon::PhoneOutgoing
                } else {
                    Icon::PhoneIncoming
                }
            }
        }
    }

    /// Whether this was a call to us that nobody took.
    pub fn missed(&self) -> bool {
        self.status == CallStatus::Missed && !self.from_me
    }

    /// The history's glyph: which way the call went, and a missed call's
    /// own. What it carried shows in its title and its call-back button.
    pub fn direction_icon(&self) -> Icon {
        if self.missed() {
            Icon::PhoneMissed
        } else if self.from_me {
            Icon::PhoneOutgoing
        } else {
            Icon::PhoneIncoming
        }
    }

    /// What the call was: "Missed voice call", "Video call", "Group voice call".
    pub fn title(&self, locale: Locale) -> String {
        let text = match (self.missed(), self.group, self.video) {
            (true, false, false) => gettext(locale, "Missed voice call"),
            (true, false, true) => gettext(locale, "Missed video call"),
            (true, true, false) => gettext(locale, "Missed group voice call"),
            (true, true, true) => gettext(locale, "Missed group video call"),
            (false, false, false) => gettext(locale, "Voice call"),
            (false, false, true) => gettext(locale, "Video call"),
            (false, true, false) => gettext(locale, "Group voice call"),
            (false, true, true) => gettext(locale, "Group video call"),
        };
        text.into_owned()
    }

    /// How it went: its length when it was up, else what became of it. A
    /// missed call says it in its title.
    pub fn detail(&self, locale: Locale) -> Option<String> {
        let text = match self.status {
            CallStatus::Answered if self.duration > 0 => {
                return Some(crate::util::call_length(locale, self.duration));
            }
            CallStatus::Answered | CallStatus::Missed => return None,
            CallStatus::AnsweredElsewhere => gettext(locale, "Answered on another device"),
            CallStatus::Declined => gettext(locale, "Declined"),
            CallStatus::DeclinedElsewhere => gettext(locale, "Declined on another device"),
            CallStatus::Busy => gettext(locale, "Busy"),
            CallStatus::Failed => gettext(locale, "Could not connect"),
            CallStatus::NoAnswer => gettext(locale, "No answer"),
            CallStatus::ConnectionLost => gettext(locale, "Connection lost"),
        };
        Some(text.into_owned())
    }
}

/// Calls that share one history row: consecutive calls with the same chat
/// that went the same way and ended alike, as WhatsApp folds them into one
/// row with a count. `calls` runs newest first, and so do the rows; each
/// row's first call is its newest.
pub fn rows(calls: &[Message]) -> Vec<Vec<&Message>> {
    let mut rows: Vec<Vec<&Message>> = Vec::new();
    for message in calls {
        let Some(entry) = Entry::of(message) else {
            continue;
        };
        let joins = rows.last().and_then(|row| row.last()).is_some_and(|last| {
            Entry::of(last).is_some_and(|before| {
                last.chat == message.chat
                    && before.from_me == entry.from_me
                    && before.missed() == entry.missed()
                    && before.group == entry.group
            })
        });
        match rows.last_mut() {
            Some(row) if joins => row.push(message),
            _ => rows.push(vec![message]),
        }
    }
    rows
}

/// The calls the Calls tab lists: a locked chat's stay out while its folder
/// is closed.
fn visible_calls(app: &App) -> Vec<Message> {
    app.call_log
        .iter()
        .filter(|message| {
            app.chat(&message.chat)
                .is_none_or(|chat| !chat.locked || app.locked_folder_open())
        })
        .cloned()
        .collect()
}

/// The name a row of the history goes by: its chat's, or "Call link" for
/// the calls joined through one, which belong to no chat.
fn row_name(app: &App, chat: &str) -> String {
    if chat == crate::model::CALL_LINK_CHAT {
        gettext(app.locale, "Call link").into_owned()
    } else {
        app.display_name(chat)
    }
}

/// Whether `id`'s name or number matches `needle`, a `search_key`.
fn matches(app: &App, id: &str, needle: &str) -> bool {
    needle.is_empty()
        || crate::util::search_key(&row_name(app, id)).contains(needle)
        || crate::model::phone_of(id).is_some_and(|phone| phone.contains(needle))
}

pub(super) struct Empty {
    pub icon: Icon,
    pub title: String,
    pub body: String,
}

pub(super) fn list(app: &mut App) -> Result<Page, Empty> {
    if app.new_call {
        return Ok(new_call_list(app));
    }
    let calls = visible_calls(app);
    if calls.is_empty() {
        let (title, body) = if app.call_log_loaded {
            (
                gettext(app.locale, "No calls yet"),
                gettext(
                    app.locale,
                    "Calls from your phone's call log and the ones you make here appear here.",
                ),
            )
        } else {
            (
                gettext(app.locale, "Loading…"),
                gettext(app.locale, "Reading this account's calls."),
            )
        };

        return Err(Empty {
            icon: Icon::Phone,
            title: title.into_owned(),
            body: body.into_owned(),
        });
    }
    // The chip picks rows after they fold, so a row reads as it does
    // under All.
    let missed_only = app.call_filter == CallFilter::Missed;
    let shown =
        |row: &Vec<&Message>| !missed_only || Entry::of(row[0]).is_some_and(|entry| entry.missed());
    let folded = rows(&calls);
    if !folded.iter().any(shown) {
        return Err(Empty {
            icon: Icon::PhoneMissed,
            title: gettext(app.locale, "No missed calls").into_owned(),
            body: gettext(app.locale, "Choose All to see every call.").into_owned(),
        });
    }
    let needle = crate::util::search_key(app.calls_search.trim());
    let mut rows: Vec<_> = folded
        .into_iter()
        .filter_map(|row| {
            if shown(&row) && matches(app, &row[0].chat, &needle) {
                native_row(app, &row)
            } else {
                None
            }
        })
        .collect();
    if rows.is_empty() {
        rows.push(heading(
            app,
            "none",
            gettext(app.locale, "No matching calls").into_owned(),
            false,
        ));
    }
    let selected = match (&app.picked_call, app.call_picked()) {
        (Some((chat, id)), true) => native_id(chat, id),
        _ => String::new(),
    };
    Ok(Page {
        kind: pages::CALLS,
        rows,
        selected,
        label: gettext(app.locale, "Calls").into_owned(),
    })
}

/// The id a history row has in the AppKit table: its newest call.
fn native_id(chat: &str, message: &str) -> String {
    format!("{chat}\u{1f}{message}")
}

/// The chat and message a table row's id names.
pub(super) fn split_native_id(id: &str) -> Option<(&str, &str)> {
    id.split_once('\u{1f}')
}

/// Whether a history row has a button to call back the same way: a person's
/// call, and a group's while group calls are on. A call joined through a link
/// has no chat to call, and a call among several people with no group none.
fn callable(entry: &Entry, chat: &str) -> bool {
    let group_chat = crate::model::ChatKind::from_id(chat) == crate::model::ChatKind::Group
        && crate::calls::group_calls_enabled();
    chat != crate::model::CALL_LINK_CHAT && (!entry.group || group_chat)
}

/// A folded row for AppKit, keyed by its most recent call.
fn native_row(app: &mut App, row: &[&Message]) -> Option<crate::macos::chat_list::Row> {
    use crate::ui::native_pages::glyph_of;
    let message = row[0];
    let entry = Entry::of(message)?;
    let palette = app.palette;
    let locale = app.locale;
    let link = message.chat == crate::model::CALL_LINK_CHAT;
    let name = row_name(app, &message.chat);
    let picture = if link {
        None
    } else {
        app.avatar(&message.chat)
    };
    let mut label = name.clone();
    if row.len() > 1 {
        label = format!("{label} ({})", row.len());
    }
    let summary = summary(&entry, locale);
    let (kind, detail) = summary_parts(&entry, locale);
    let stamp = crate::util::chat_stamp(locale, message.timestamp);
    let mut out = avatar_row(
        &palette,
        native_id(&message.chat, &message.id),
        &name,
        &message.chat,
        picture,
    );
    out.title = label.clone();
    if link {
        out.picture.clear();
        out.initials.clear();
        out.placeholder = 4;
        out.avatar_fill = palette.surface_active.to_srgba_unmultiplied();
    }
    out.access = format!("{label}, {summary}, {stamp}");
    out.stamp = stamp;
    out.stamp_rgba = palette.dim.to_srgba_unmultiplied();
    // A missed call's name is red, as on the phone.
    out.name_rgba = (if entry.missed() {
        palette.danger
    } else {
        palette.text
    })
    .to_srgba_unmultiplied();
    out.extra = extra::NAME_MEDIUM | extra::NAME_LARGE;
    out.glyph = glyph_of(entry.direction_icon());
    out.glyph_rgba = (if entry.status.is_bad() {
        palette.danger
    } else {
        palette.accent
    })
    .to_srgba_unmultiplied();
    let secondary = palette.secondary.to_srgba_unmultiplied();
    // Right-to-left text stays one line, laid out in its own order.
    let rtl = summary.chars().any(crate::bidi::is_strong_rtl);
    match detail.filter(|_| !rtl) {
        Some(detail) => {
            out.runs.push(crate::macos::chat_list::Run {
                text: kind,
                weight: 0,
                rgba: secondary,
            });
            out.tail = format!("· {detail}");
            out.tail_rgba = secondary;
        }
        None => out.runs.push(crate::macos::chat_list::Run {
            text: summary,
            weight: 0,
            rgba: secondary,
        }),
    }
    if callable(&entry, &message.chat) {
        let (button, tip) = if entry.video {
            (icon::VIDEO, gettext(locale, "Video call"))
        } else {
            (icon::PHONE, gettext(locale, "Voice call"))
        };
        out.button = button + 1;
        out.button_tip = tip.into_owned();
        out.button_rgba = secondary;
        out.button_hover_rgba = palette.text.to_srgba_unmultiplied();
    }
    Some(out)
}

/// Never call from a click on a contact's name or an obsolete button.
pub(super) fn activate(page: &Page, event: ListEvent, actions: &mut Vec<Action>) {
    let id = match &event {
        ListEvent::Button(id) | ListEvent::Voice(id) | ListEvent::Open(id) => id,
        _ => return,
    };
    let Some(row) = page.rows.iter().find(|row| row.id == *id) else {
        return;
    };
    let Some((chat, message)) = split_native_id(id) else {
        return;
    };
    if row.kind == kind::CONTACT {
        let action = match event {
            ListEvent::Voice(_) => Action::StartCall(chat.to_owned()),
            ListEvent::Button(_) => Action::StartVideoCall(chat.to_owned()),
            _ => return,
        };
        actions.extend([action, Action::ShowNewCall(false)]);
        return;
    }
    if chat == crate::model::CALL_LINK_CHAT {
        return;
    }
    match event {
        ListEvent::Open(_) => actions.push(Action::PickCall {
            chat: chat.to_owned(),
            message: message.to_owned(),
        }),
        ListEvent::Button(_) if row.button == icon::VIDEO + 1 => {
            actions.push(Action::StartVideoCall(chat.to_owned()))
        }
        ListEvent::Button(_) if row.button == icon::PHONE + 1 => {
            actions.push(Action::StartCall(chat.to_owned()))
        }
        _ => {}
    }
}

/// What a call was and how it went, on one line: "Video call · 12 min 34 s", with how many
/// people were on a group call once its record says: "Group video call · 12 min 34 s ·
/// 4 participants".
fn summary(entry: &Entry, locale: Locale) -> String {
    let (title, detail) = summary_parts(entry, locale);
    match detail {
        Some(detail) => format!("{title} · {detail}"),
        None => title,
    }
}

/// [`summary`] in its two pieces: the call's kind, and how it went after the
/// separator, its length or outcome and, for a group call, how many were on it.
fn summary_parts(entry: &Entry, locale: Locale) -> (String, Option<String>) {
    let count = entry.participants.map(|count| participants(locale, count));
    let detail = match (entry.detail(locale), count) {
        (Some(detail), Some(count)) => Some(format!("{detail} · {count}")),
        (detail, count) => detail.or(count),
    };
    (entry.title(locale), detail)
}

/// How many people were on a call, in this language's own plural form.
fn participants(locale: Locale, count: u32) -> String {
    ngettext(locale, "{} participant", "{} participants", count).replace("{}", &count.to_string())
}

/// How many people the new-call list offers as frequently contacted.
const FREQUENT: usize = 3;

/// The people called most often, most first, from the call history; the
/// newer call breaks a tie. Groups and ourselves stay out.
pub fn frequent(calls: &[Message], me: Option<&str>) -> Vec<String> {
    let mut counts: Vec<(String, usize, i64)> = Vec::new();
    for message in calls {
        if !matches!(
            crate::model::ChatKind::from_id(&message.chat),
            crate::model::ChatKind::Direct
        ) || me == Some(message.chat.as_str())
            || message.chat == crate::model::CALL_LINK_CHAT
        {
            continue;
        }
        match counts.iter_mut().find(|(chat, ..)| *chat == message.chat) {
            Some((_, count, newest)) => {
                *count += 1;
                *newest = (*newest).max(message.timestamp);
            }
            None => counts.push((message.chat.clone(), 1, message.timestamp)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    counts
        .into_iter()
        .take(FREQUENT)
        .map(|(chat, ..)| chat)
        .collect()
}

/// WhatsApp's new-call list: the people called most often, then every
/// contact, each with a voice and a video button. A row alone starts
/// nothing, so a stray click never rings anyone.
fn new_call_list(app: &mut App) -> Page {
    let needle = crate::util::search_key(app.new_call_search.trim());
    let contacts = super::dialogs::contact_choices(app, &needle);
    let frequent: Vec<String> = if needle.is_empty() {
        let calls = visible_calls(app);
        frequent(&calls, app.me.as_deref())
            .into_iter()
            .filter(|chat| !app.chat(chat).is_some_and(|chat| chat.locked))
            .collect()
    } else {
        Vec::new()
    };

    let mut rows = Vec::with_capacity(frequent.len() + contacts.len() + 2);
    if !frequent.is_empty() {
        rows.push(heading(
            app,
            "frequent",
            gettext(app.locale, "Frequently contacted").into_owned(),
            true,
        ));
        for id in frequent {
            rows.push(contact(app, &id, "frequent"));
        }
    }
    let title = if contacts.is_empty() {
        gettext(app.locale, "No matching contacts")
    } else {
        gettext(app.locale, "All contacts")
    };
    rows.push(heading(
        app,
        "contacts",
        title.into_owned(),
        !contacts.is_empty(),
    ));
    for contact_choice in contacts {
        rows.push(contact(app, &contact_choice.id, "contacts"));
    }
    Page {
        kind: pages::NEW_CALL,
        rows,
        selected: String::new(),
        label: gettext(app.locale, "New call").into_owned(),
    }
}

fn heading(app: &App, id: &str, title: String, section: bool) -> Row {
    Row {
        id: id.to_owned(),
        kind: kind::HEADING,
        access: title.clone(),
        title,
        name_rgba: (if section {
            app.palette.accent
        } else {
            app.palette.secondary
        })
        .to_srgba_unmultiplied(),
        ..Default::default()
    }
}

fn contact(app: &mut App, id: &str, section: &str) -> Row {
    let name = app.display_name(id);
    let picture = app.avatar(id);
    // A queued call button must expire on account changes, even when the
    // same contact appears in both address books.
    let key = native_id(id, &format!("contact:{}:{section}", app.account().id));
    let mut row = avatar_row(&app.palette, key, &name, id, picture);
    row.kind = kind::CONTACT;
    row.extra = extra::NAME_MEDIUM | extra::NAME_LARGE;
    row.access = name.clone();
    if let Some(phone) = crate::model::phone_of(id).map(crate::util::phone) {
        row.access = format!("{name}, {phone}");
        row.runs.push(Run {
            text: phone,
            weight: 0,
            rgba: app.palette.dim.to_srgba_unmultiplied(),
        });
    }
    row.voice_tip = gettext(app.locale, "Voice call {name}").replace("{name}", &name);
    row.button_tip = gettext(app.locale, "Video call {name}").replace("{name}", &name);
    row.button_rgba = app.palette.secondary.to_srgba_unmultiplied();
    row
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::ui) const ADA: &str = "4917000000001@s.whatsapp.net";
    pub(in crate::ui) const GRACE: &str = "4917000000002@s.whatsapp.net";

    pub(in crate::ui) fn call(
        chat: &str,
        id: &str,
        from_me: bool,
        timestamp: i64,
        status: CallStatus,
    ) -> Message {
        Message {
            id: id.to_owned(),
            chat: chat.to_owned(),
            sender: chat.to_owned(),
            sender_name: None,
            from_me,
            timestamp,
            content: Content::Call {
                video: false,
                status,
                duration: 0,
                group: false,
                participants: None,
            },
            status: crate::model::Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn alike_calls_in_a_row_fold_into_one_history_row() {
        let log = [
            call(ADA, "1", false, 60, CallStatus::Missed),
            call(ADA, "2", false, 50, CallStatus::Missed),
            call(ADA, "3", false, 40, CallStatus::Answered),
            call(GRACE, "4", true, 30, CallStatus::Answered),
            call(ADA, "5", false, 20, CallStatus::Answered),
        ];
        let rows: Vec<Vec<&str>> = rows(&log)
            .iter()
            .map(|row| row.iter().map(|call| call.id.as_str()).collect())
            .collect();
        assert_eq!(rows, [vec!["1", "2"], vec!["3"], vec!["4"], vec!["5"]]);
    }

    #[test]
    fn the_new_call_list_offers_the_people_called_most() {
        let log = [
            call(GRACE, "1", true, 60, CallStatus::Answered),
            call(ADA, "2", false, 50, CallStatus::Missed),
            call(ADA, "3", false, 40, CallStatus::Answered),
            call(
                "120363000000000000@g.us",
                "4",
                false,
                30,
                CallStatus::Missed,
            ),
            call("me@s.whatsapp.net", "5", true, 20, CallStatus::Answered),
            call(
                crate::model::CALL_LINK_CHAT,
                "6",
                true,
                10,
                CallStatus::Answered,
            ),
        ];
        assert_eq!(frequent(&log, Some("me@s.whatsapp.net")), [ADA, GRACE]);
    }

    fn entry(from_me: bool, video: bool, status: CallStatus) -> Entry {
        Entry {
            from_me,
            video,
            status,
            duration: 0,
            group: false,
            participants: None,
        }
    }

    pub(in crate::ui) fn group_entry(chat: &str, id: &str, count: Option<u32>) -> Message {
        let mut message = call(chat, id, true, 60, CallStatus::Answered);
        message.content = Content::Call {
            video: true,
            status: CallStatus::Answered,
            duration: 754,
            group: true,
            participants: count,
        };
        message
    }

    /// The count is a plural message of its own, so one person reads as one and the rest as many,
    /// and it follows the call whether or not anyone answered.
    #[test]
    fn a_rows_count_reads_as_one_or_as_many() {
        let locale = Locale::default();
        let mut alone = entry(true, false, CallStatus::Answered);
        alone.group = true;
        alone.participants = Some(1);
        assert_eq!(summary(&alone, locale), "Group voice call · 1 participant");
        let many = Entry {
            participants: Some(12),
            ..alone
        };
        assert_eq!(summary(&many, locale), "Group voice call · 12 participants");
        let missed = Entry {
            from_me: false,
            status: CallStatus::Missed,
            participants: Some(3),
            ..alone
        };
        assert_eq!(
            summary(&missed, locale),
            "Missed group voice call · 3 participants",
            "the title already says it went unanswered, and the count still stands"
        );
    }

    /// A group call whose record names nobody, and one filed before a count was kept, reads as it
    /// did before there was one: the title, then how the call went.
    #[test]
    fn a_group_row_without_a_count_says_only_what_it_used_to() {
        let locale = Locale::default();
        let mut older = entry(true, true, CallStatus::Answered);
        older.group = true;
        older.duration = 754;
        assert_eq!(older.participants, None);
        assert_eq!(summary(&older, locale), "Group video call · 12 min 34 s");
    }

    #[test]
    fn the_states_a_reader_tells_apart_have_different_glyphs() {
        let glyphs = [
            entry(false, false, CallStatus::Answered).icon(),
            entry(true, false, CallStatus::Answered).icon(),
            entry(false, false, CallStatus::Missed).icon(),
            entry(false, false, CallStatus::Declined).icon(),
            entry(true, true, CallStatus::Answered).icon(),
        ];
        for (index, first) in glyphs.iter().enumerate() {
            for second in &glyphs[index + 1..] {
                assert_ne!(first, second);
            }
        }
    }

    #[test]
    fn an_entry_says_what_the_call_was_and_how_it_went() {
        let locale = Locale::default();
        let mut answered = entry(true, false, CallStatus::Answered);
        answered.duration = 221;
        assert_eq!(answered.title(locale), "Voice call");
        assert_eq!(answered.detail(locale).as_deref(), Some("3 min 41 s"));
        let missed = entry(false, true, CallStatus::Missed);
        assert_eq!(missed.title(locale), "Missed video call");
        assert_eq!(missed.detail(locale), None, "the title already says it");
        let refused = entry(true, false, CallStatus::NoAnswer);
        assert_eq!(refused.detail(locale).as_deref(), Some("No answer"));
    }

    /// The count comes off the message, so a row shows what the entry that was filed holds.
    #[test]
    fn a_row_reads_the_count_off_the_entry_it_lists() {
        let message = group_entry("120363000000000009@g.us", "g", Some(4));
        let entry = Entry::of(&message).expect("a call entry");
        assert_eq!(entry.participants, Some(4));
        assert!(entry.group);
        let one_to_one = call(ADA, "1", true, 60, CallStatus::Answered);
        assert_eq!(Entry::of(&one_to_one).unwrap().participants, None);
    }

    #[test]
    fn contacts_require_explicit_fresh_button_presses() {
        let id = native_id(ADA, "contact:1:frequent");
        let mut page = Page {
            kind: pages::NEW_CALL,
            rows: vec![Row {
                kind: kind::CONTACT,
                id: id.clone(),
                ..Default::default()
            }],
            selected: String::new(),
            label: String::new(),
        };
        let mut actions = Vec::new();
        activate(&page, ListEvent::Open(id.clone()), &mut actions);
        assert!(actions.is_empty());
        activate(&page, ListEvent::Voice(id.clone()), &mut actions);
        assert!(
            matches!(actions.as_slice(),[Action::StartCall(chat), Action::ShowNewCall(false)] if chat==ADA)
        );
        actions.clear();
        activate(&page, ListEvent::Button(id.clone()), &mut actions);
        assert!(
            matches!(actions.as_slice(),[Action::StartVideoCall(chat), Action::ShowNewCall(false)] if chat==ADA)
        );
        actions.clear();
        page.rows[0].id = native_id(ADA, "contact:2:frequent");
        activate(&page, ListEvent::Button(id.clone()), &mut actions);
        activate(&page, ListEvent::Voice(id.clone()), &mut actions);
        assert!(actions.is_empty());
        page.rows.clear();
        activate(&page, ListEvent::Button(id.clone()), &mut actions);
        activate(&page, ListEvent::Voice(id), &mut actions);
        assert!(actions.is_empty());
    }
}
