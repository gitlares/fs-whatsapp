//! The active chat. Rust owns the messages and resolves commands. AppKit owns
//! the transcript, header, composer and transient rows surrounding it.

use crate::{
    app::{App, LinkPreviewState},
    i18n::gettext,
    macos::{
        WindowHost, composer,
        header::{self as native_header, Kind},
        history,
    },
    markup,
    model::{Action, Chat, ChatActivity, ChatId, Content, Delivery, Dialog, Message, PickerTab},
    theme::{self, Color32, Icon, Palette},
};
#[cfg(test)]
use crate::{
    model::{Media, MediaState},
    shared_card::{SharedContact, shared_contact_details, shared_contact_number},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::Path,
    time::Duration,
};

mod accessories;
mod editor;
use accessories::Accessories;
use editor::compose;
#[cfg(test)]
use editor::native_edit;

pub(crate) const HEADER_ROW: f32 = 44.;
const HEADER_HEIGHT: f32 = HEADER_ROW + 16.;
const COMPOSER_SIZE: f32 = 14.5;
pub(crate) const COMPOSER_TEXT_GAP: f32 = 6.;
pub(crate) const STRIP_GAP: f32 = 3.;

#[derive(Default)]
struct Draft {
    owner: Option<u64>,
    selected: Option<(usize, usize)>,
    focused: bool,
}
thread_local! {
    static DRAFT: RefCell<Draft> = RefCell::default();
    static VISIBLE: Cell<Option<[f32;4]>> = const {Cell::new(None)};
    static CAPSULE: Cell<Option<[f32;4]>> = const {Cell::new(None)};
}
pub fn bounds() -> Option<[f32; 4]> {
    CAPSULE.get()
}
pub fn visible() -> Option<[f32; 4]> {
    VISIBLE.get()
}
pub fn select(start: usize, end: usize) {
    DRAFT.with_borrow_mut(|d| d.selected = Some((start, end)));
}
pub fn selection() -> Option<(usize, usize)> {
    DRAFT.with_borrow(|d| d.selected)
}
pub fn cursor() -> Option<usize> {
    selection().map(|(_, end)| end)
}
pub fn focus(active: bool) {
    DRAFT.with_borrow_mut(|d| d.focused = active);
}
pub fn focused() -> bool {
    DRAFT.with_borrow(|d| d.focused)
}

pub fn plan_history(app: &mut App) {
    VISIBLE.set(None);
    CAPSULE.set(None);
    accessories::begin();
    history::decide(app, |delay| app.process_waker().wake_after(delay));
}
pub fn sync_history(app: &mut App, ppp: f32, zoom: f32, host: WindowHost<'_>) {
    let wake = app.process_waker();
    let viewport = history::Viewport {
        visible: visible(),
        composer_top: bounds().map(|r| r[1]),
        pixels_per_point: ppp,
        zoom,
        popup: false,
        modal: app.dialog.is_some(),
        cutouts: Vec::new(),
    };
    history::sync(app, viewport, host, |delay| wake.wake_after(delay));
}
pub fn sync_composer(app: &App, ppp: f32, host: WindowHost<'_>) {
    let current = app.accounts.get(app.active).is_some()
        && DRAFT.with_borrow(|d| d.owner == Some(app.composer_owner_key()));
    composer::sync(
        app,
        ppp,
        !current,
        focused() && !app.messages_focused,
        selection(),
        host,
    );
    accessories::sync(app, host, ppp);
}

#[cfg(test)]
pub(crate) fn transcript_fixture(_app: &mut App) -> impl Fn(&mut App, bool) + use<> {
    |app, _| show(app, [352., 0., 744., 781.])
}

pub fn show(app: &mut App, rect: [f32; 4]) {
    VISIBLE.set(None);
    CAPSULE.set(None);
    let [x, y, w, h] = rect;
    let mut bars = Accessories::new(app);
    let Some(chat) = app.current_chat().cloned() else {
        if app.voice_elsewhere().is_some() {
            app.voice_bar = Some([x, y, w, super::voice_bar::HEIGHT]);
        }
        bars.empty(rect, app);
        bars.finish();
        return;
    };
    let generation = app.composer_owner_key();
    DRAFT.with_borrow_mut(|d| {
        if d.owner != Some(generation) {
            *d = Draft {
                owner: Some(generation),
                ..Default::default()
            };
        }
    });
    let mut top = y + HEADER_HEIGHT;
    if app.voice_elsewhere().is_some() {
        app.voice_bar = Some([x, top, w, super::voice_bar::HEIGHT]);
        top += super::voice_bar::HEIGHT;
    }
    top += bars.pins(app, &chat, [x, top, w, 44.]);
    header(app, &chat, rect, &mut bars);
    let under = top - y;
    history::band(history::Band {
        rect: [x, y, w, under + 24.],
        ease: 24. + under * 0.35,
        veil: app
            .palette
            .vibrant_header(app.palette.chat)
            .to_srgba_unmultiplied(),
    });
    let mut bottom = y + h;
    let review = if reviewing_attachments(app, &chat) {
        bottom -= 68.;
        Some(super::attachment_preview::bar(
            app,
            [x, bottom, w, 68.],
            app.settings.zoom,
        ))
    } else {
        None
    };
    bottom -= 8.;
    let field = compose(
        app,
        &chat,
        &mut bars,
        [x + 8., top, (w - 16.).max(0.), (bottom - top).max(0.)],
        review,
    );
    bars.finish();
    if review.is_some() {
        super::attachment_preview::stage([x, top, w, (field - top).max(0.)], app);
        return;
    }
    let fallback = app.focus_composer && !chat.can_send() && app.dialog.is_none();
    if fallback {
        app.focus_composer = false;
    }
    let take = std::mem::take(&mut app.focus_messages) || fallback;
    if take {
        app.messages_focused = true;
        focus(false);
    }
    let reveal = std::mem::take(&mut app.reveal_cursor);
    let cursor = app
        .messages_focused
        .then(|| current_message(app, &chat.id))
        .flatten();
    history::keyboard_cursor(cursor, reveal || take);
    VISIBLE.set(Some([x, top, w, (field - top).max(1.)]));
    // Keep scrolling under the glass, but never through a reply,
    // an upload, an autocomplete list or the selection controls.
    let end = bounds()
        .filter(|r| (r[1] - field).abs() < 2.)
        .map(|r| r[1] + r[3]);
    history::reserve(app, &chat.id, under, end);
}

fn header(app: &mut App, chat: &Chat, [x, y, w, _]: [f32; 4], bars: &mut Accessories) {
    let palette = app.palette;
    let title = app.chat_title(chat);
    history::list_label(crate::a11y::messages_list_label(
        app.locale,
        &title,
        chat.is_group(),
    ));
    let (mut subtitle, color) = subtitle(app, chat);
    if subtitle == title {
        subtitle.clear();
    }
    let dots = super::chats::label_dots(app, chat);
    let two_lines = !subtitle.is_empty() || !dots.is_empty();
    let call_here = app.call_live_here(&chat.id);
    let calls =
        callable(chat, app.me.as_deref()) && (call_here || !app.blocklist.contains(&chat.id));
    let community = app.community_of_chat(chat).cloned();
    let buttons =
        2. + if calls {
            if call_here { 1. } else { 2. }
        } else {
            0.
        } + if community.is_some() { 1. } else { 0. };
    let folded = !header_fits(w - 28., buttons, true) && !call_here;
    let buttons = if folded { 1. } else { buttons };
    let media = header_fits(w - 28., buttons + 1., true);
    let notes = header_fits(w - 28., buttons + 2., true);
    let buttons = buttons + f32::from(media) + f32::from(notes);
    let chip_width = name_width(w - 28. - controls_width(buttons, true) - 64.) + 28.;
    let height = if two_lines { 39. } else { 32. };
    history::chip(history::Chip {
        glass: [x + 62., y + 30. - height / 2., chip_width, height],
        avatar: [x + 14., y + 10., 40., 40.],
        title: title.clone(),
        subtitle,
        picture: app.avatar(&chat.id).map(|p| p.display().to_string()),
        initials: crate::util::initials(&title),
        fill: palette
            .avatar(crate::util::hue(&chat.id))
            .to_srgba_unmultiplied(),
        text: palette.text.to_srgba_unmultiplied(),
        sub: color.to_srgba_unmultiplied(),
        radius: 12.,
        two_lines,
        badge: chat.disappearing_timer().is_some(),
        dots: dots.iter().take(3).map(|(_, c)| *c).collect(),
    });
    let locale = app.locale;
    let mut right = x + w - 16.;
    let mut button = |kind, icon: Icon, ink: Color32, tip: String| {
        let rect = [right - 36., y + 12., 36., 36.];
        right -= 48.;
        let pressed = native_header::place(native_header::Button {
            kind,
            rect,
            focus: false,
            color: ink.to_srgba_unmultiplied(),
            hover: palette.text.to_srgba_unmultiplied(),
            tooltip: tip,
            icon: icon.bytes(),
        });
        (pressed && bars.same_chat(), rect)
    };
    let accent = |active| {
        if active {
            palette.accent
        } else {
            palette.secondary
        }
    };
    let label = |s| gettext(locale, s).into_owned();
    let searching = app.chat_search_visible();
    let media_active = app.info.as_ref().is_some_and(|info| {
        info.chat == chat.id && matches!(info.view, crate::model::InfoView::Media(_))
    });
    let notes_active = app
        .info
        .as_ref()
        .is_some_and(|info| info.chat == chat.id && info.view == crate::model::InfoView::Notes);
    let notes_action = if notes_active {
        Action::CloseInfo
    } else {
        Action::OpenNotes {
            chat: chat.id.clone(),
            message: None,
        }
    };
    let search_action = if searching {
        Action::CloseChatSearch
    } else {
        Action::OpenChatSearch
    };
    let (more, anchor) = button(Kind::More, Icon::Ellipsis, palette.secondary, label("More"));
    if calls && !folded {
        let (icon, tint, tip, action) = if call_here {
            (
                Icon::PhoneOff,
                palette.danger,
                "Hang up",
                Action::HangupCall,
            )
        } else {
            (
                Icon::Phone,
                palette.secondary,
                "Voice call",
                Action::StartCall(chat.id.clone()),
            )
        };
        if button(Kind::Call, icon, tint, label(tip)).0 {
            app.actions.push(action);
        }
        if !call_here
            && button(
                Kind::Video,
                Icon::Video,
                palette.secondary,
                label("Video call"),
            )
            .0
        {
            app.actions.push(Action::StartVideoCall(chat.id.clone()));
        }
    }
    if !folded {
        if button(
            Kind::Search,
            Icon::Search,
            accent(searching),
            format!(
                "{} ({})",
                label("Search messages"),
                super::keys::label("Ctrl+F")
            ),
        )
        .0
        {
            app.actions.push(search_action.clone());
        }
        if let Some(comm) = &community {
            let (open, rect) = button(
                Kind::Community,
                Icon::Users,
                palette.secondary,
                label("Community: {name}").replace("{name}", &comm.name),
            );
            if open {
                super::communities::switcher_popup(app, comm, &chat.id, rect);
            }
        }
    }
    if media
        && button(
            Kind::Media,
            Icon::Image,
            accent(media_active),
            label("Media, links and docs"),
        )
        .0
    {
        toggle_chat_media(app, chat, media_active);
    }
    if notes
        && button(
            Kind::Notes,
            Icon::StickyNote,
            accent(notes_active),
            label("Private notes"),
        )
        .0
    {
        app.actions.push(notes_action.clone());
    }
    #[cfg(feature = "demo")]
    let more = more || app.open_header_menu.as_deref() == Some(&chat.id);
    if more {
        bars.more(
            app,
            chat,
            anchor,
            (!notes).then_some(notes_action),
            (!media).then_some(media_active),
            folded.then_some(search_action),
            calls,
        );
    }
}

const PIN_BAR_WIDTH: f32 = 3.0;
const PIN_BAR_GAP: f32 = 2.0;

/// Which pin the line shows: the one it showed last, or the newest pin when
/// that one is gone. `rows` is newest first.
fn shown_pin(rows: &[crate::archive::Pinned], cursor: Option<&str>) -> usize {
    cursor
        .and_then(|id| rows.iter().position(|row| row.id == id))
        .unwrap_or(0)
}

/// The pin a click leaves on the line: the next older one, back to the
/// newest after the oldest, so repeated clicks walk every pin.
fn next_pin(rows: usize, shown: usize) -> usize {
    if rows == 0 { 0 } else { (shown + 1) % rows }
}

/// Where each segment of the pin count bar goes, top to bottom, for `count`
/// pins in a bar `height` tall. The newest pin is the bottom segment, as on
/// WhatsApp.
fn pin_bar_segments(top: f32, height: f32, count: usize) -> Vec<(f32, f32)> {
    let count = count.max(1);
    let gaps = PIN_BAR_GAP * (count - 1) as f32;
    let segment = ((height - gaps) / count as f32).max(1.0);
    (0..count)
        .map(|index| {
            let start = top + (segment + PIN_BAR_GAP) * index as f32;
            (start, start + segment)
        })
        .collect()
}

/// How wide the round glass under each of a vibrant header's buttons is.
const BUTTON_GLASS: f32 = crate::macos::header::GLASS;
/// How wide `buttons` of the chat header are together.
fn controls_width(buttons: f32, vibrant: bool) -> f32 {
    if vibrant {
        buttons * 36.0 + (buttons - 0.5) * BUTTON_GAP + (BUTTON_GLASS - 30.0)
    } else {
        // Each button and the spacing beside it.
        buttons * 44.0
    }
}

/// Whether a header `width` wide holds the avatar, a readable name and
/// `buttons`.
fn header_fits(width: f32, buttons: f32, vibrant: bool) -> bool {
    const AVATAR: f32 = 40.0 + 14.0;
    const NAME: f32 = 140.0;
    width >= AVATAR + NAME + controls_width(buttons, vibrant)
}

/// The space between two of a vibrant header's buttons, beyond their glass.
const BUTTON_GAP: f32 = 10.0;

/// The right inset and breathing room before Search belong to the name,
/// even if a group's member list could fill the entire window.
fn name_width(available: f32) -> f32 {
    (available - 14.0 - BUTTON_GAP).clamp(1.0, 320.0)
}

fn toggle_chat_media(app: &mut App, chat: &Chat, active: bool) {
    if active {
        app.actions.push(Action::CloseInfo);
    } else {
        // Both actions run after this frame. Reuse the panel and its listing
        // without ever drawing the overview or loading a second album.
        app.actions.push(Action::OpenInfo(chat.id.clone()));
        app.actions
            .push(Action::ShowInfo(crate::model::InfoView::Media(
                crate::model::MediaTab::Media,
            )));
    }
}

/// What the header says of `names` doing `activity` in a group. Filled in
/// one pass, so that a name which reads like a placeholder of the sentence
/// goes in as it is.
fn group_activity_line(
    locale: crate::i18n::Locale,
    activity: ChatActivity,
    names: &[&str],
) -> Option<String> {
    match (activity, names) {
        (_, []) => None,
        (ChatActivity::RecordingAudio, [one]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{name} is recording audio…"),
            &[("name", *one)],
        )),
        (ChatActivity::RecordingAudio, [rest @ .., last]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{names} and {last} are recording audio…"),
            &[("names", &rest.join(", ")), ("last", *last)],
        )),
        (_, [one]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{name} is typing…"),
            &[("name", *one)],
        )),
        (_, [rest @ .., last]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{names} and {last} are typing…"),
            &[("names", &rest.join(", ")), ("last", *last)],
        )),
    }
}

/// Chat-header subtitle.
fn subtitle(app: &App, chat: &Chat) -> (String, Color32) {
    let palette = app.palette;
    let typing = app.typing_in(&chat.id);
    if !typing.is_empty() {
        let activity = typing[0].2;
        let text = if chat.is_group() {
            let describe = |activity| {
                let names: Vec<&str> = typing
                    .iter()
                    .filter(|(_, _, other)| *other == activity)
                    .map(|(_, name, _)| name.as_str())
                    .collect();
                group_activity_line(app.locale, activity, &names)
            };
            [ChatActivity::Typing, ChatActivity::RecordingAudio]
                .into_iter()
                .filter_map(describe)
                .collect::<Vec<_>>()
                .join(" · ")
        } else if activity == ChatActivity::RecordingAudio {
            crate::i18n::gettext(app.locale, "recording audio…").into_owned()
        } else {
            crate::i18n::gettext(app.locale, "typing…").into_owned()
        };
        return (text, palette.accent);
    }
    if chat.is_group() {
        if app.is_community_announcements(chat) {
            return (
                crate::i18n::gettext(app.locale, "Announcements").into_owned(),
                palette.secondary,
            );
        }
        let names = app.participant_names(chat);
        if let Some(community) = app.community_of_chat(chat) {
            let line = if names.is_empty() {
                community.name.clone()
            } else {
                format!("{} · {names}", community.name)
            };
            return (line, palette.secondary);
        }
        return (
            if names.is_empty() {
                crate::i18n::gettext(app.locale, "Group").into_owned()
            } else {
                names
            },
            palette.secondary,
        );
    }
    if let Some(presence) = app.presence.get(&chat.id) {
        if presence.online {
            return ("online".to_owned(), palette.accent);
        }
        if let Some(seen) = presence.last_seen {
            return (crate::util::last_seen(app.locale, seen), palette.secondary);
        }
    }
    match chat.phone() {
        Some(phone) if !app.is_saved_contact(&chat.id) => {
            (crate::util::phone(phone), palette.secondary)
        }
        _ => (String::new(), palette.secondary),
    }
}

/// Byte position of a freshly typed standalone trigger immediately before
/// the text cursor. Colons inside times and URLs, and `@` inside addresses,
/// remain ordinary text.
fn standalone_trigger(text: &str, cursor: usize, trigger: char) -> Option<usize> {
    let cursor = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let (at, found) = text[..cursor].char_indices().next_back()?;
    if found != trigger {
        return None;
    }
    (at == 0
        || text[..at]
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_alphanumeric()))
    .then_some(at)
}

/// Active mention query from its `@` through the current text cursor.
fn active_mention(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(start.checked_add(1)?..end)?;
    (!query.contains(['@', '\n'])).then_some((end, query))
}

/// Exact typed faces take precedence over shortcode search. A lowercase one
/// waits for the space after it, so :d can still become :dog.
fn typed_face(text: &str, cursor: usize) -> Option<Action> {
    use unicode_segmentation::UnicodeSegmentation;
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    if text[end..].starts_with(char::is_alphanumeric) {
        return None;
    }
    let before = &text[..end];
    let (before, spaced) = before
        .strip_suffix(' ')
        .map_or((before, false), |face| (face, true));
    let end = before.len();
    let start = before
        .len()
        .checked_sub(3)
        .filter(|&i| before.is_char_boundary(i) && before[i..].starts_with(":-"))
        .or_else(|| before.len().checked_sub(2))?;
    let face = before.get(start..)?;
    let emoji = match face {
        ":d" | ":-d" if spaced => "😀",
        ":p" | ":-p" if spaced => "😛",
        ":o" | ":-o" if spaced => "😮",
        // Already offered when it was typed, and perhaps undone since.
        _ if spaced => return None,
        ":D" | ":-D" => "😀",
        ":)" | ":-)" => "🙂",
        ":(" | ":-(" => "🙁",
        ":P" | ":-P" => "😛",
        ":O" | ":-O" => "😮",
        ":*" | ":-*" => "😘",
        _ => return None,
    };
    if let Some(prev) = before[..start].graphemes(true).next_back()
        && (prev == ":" || prev.starts_with(char::is_alphanumeric))
        && crate::emoji::lookup(prev).is_none()
    {
        return None;
    }
    Some(Action::InsertEmojiCompletion {
        emoji: emoji.to_owned(),
        start,
        end,
    })
}

/// A whole shortcode closed by its second colon, such as `:joy:`, becomes its
/// emoji at once, as in the phone's keyboard, without picking it from the
/// suggestions. Times and URLs keep their colons: the name must be a real
/// shortcode and must not follow a letter or digit.
fn closed_shortcode(text: &str, cursor: usize) -> Option<Action> {
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let before = text[..end].strip_suffix(':')?;
    let start = before.rfind(':')?;
    let query = &before[start + 1..];
    if query.is_empty()
        || !query
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        || before[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    {
        return None;
    }
    let emoji =
        crate::emoji::catalogue().find(|emoji| emoji.shortcodes().any(|code| code == query))?;
    Some(Action::InsertEmojiCompletion {
        emoji: emoji.as_str().to_owned(),
        start,
        end,
    })
}

/// Active emoji query from its `:` through the current text cursor. Spaces
/// and punctuation end autocomplete without changing what the user typed.
fn active_emoji(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let after = start.checked_add(1)?;
    if text.get(start..after) != Some(":") {
        return None;
    }
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(after..end)?;
    query
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '+'))
        .then_some((end, query))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmojiSuggestion {
    emoji: &'static str,
    shortcode: String,
    name: &'static str,
}

fn emoji_match_score(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let name = emoji.name();
    let shortcodes = emoji.shortcodes();
    if shortcodes.clone().any(|code| code == query) {
        Some(0)
    } else if shortcodes.clone().any(|code| code.starts_with(query)) {
        Some(1)
    } else if name == query {
        Some(2)
    } else if name.starts_with(query)
        || name
            .split([' ', '-', '_'])
            .any(|word| word.starts_with(query))
    {
        Some(3)
    } else if shortcodes.clone().any(|code| code.contains(query)) {
        Some(4)
    } else if name.contains(query) {
        Some(5)
    } else {
        None
    }
}

fn emoji_suggestion(emoji: &'static emojis::Emoji) -> EmojiSuggestion {
    let shortcode = emoji
        .shortcode()
        .map_or_else(|| emoji.name().replace([' ', '-'], "_"), str::to_owned);
    EmojiSuggestion {
        emoji: emoji.as_str(),
        shortcode: format!(":{shortcode}:"),
        name: emoji.name(),
    }
}

/// Completions for `:query`. `emojis::iter` yields each emoji once, and a
/// skin-tone-capable one such as 👍 reports `Some(SkinTone::Default)`.
fn emoji_candidates(app: &App, query: &str) -> Vec<EmojiSuggestion> {
    const LIMIT: usize = 6;
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    if query.is_empty() {
        let recent = app
            .settings
            .recent_emoji
            .iter()
            .filter_map(|emoji| crate::emoji::lookup(emoji))
            .chain(crate::emoji::catalogue())
            .filter(|emoji| seen.insert(emoji.as_str()))
            .take(LIMIT)
            .map(emoji_suggestion)
            .collect();
        return recent;
    }

    let mut found: Vec<_> = crate::emoji::catalogue()
        .enumerate()
        .filter_map(|(order, emoji)| {
            emoji_match_score(emoji, &query).map(|score| (score, order, emoji))
        })
        .collect();
    found.sort_by_key(|(score, order, _)| (*score, *order));
    found
        .into_iter()
        .filter(|(_, _, emoji)| seen.insert(emoji.as_str()))
        .take(LIMIT)
        .map(|(_, _, emoji)| emoji_suggestion(emoji))
        .collect()
}

/// How many members the mention list shows before it scrolls.
const MENTION_ROWS: usize = 5;

/// The scroll offset that brings row `selected` into a list showing `visible`
/// rows of `row_height`, moving as little as it can from `offset`.
#[cfg(test)]
fn reveal_row(selected: usize, visible: usize, row_height: f32, offset: f32) -> f32 {
    let top = selected as f32 * row_height;
    let bottom = top + row_height;
    let height = visible as f32 * row_height;
    if top < offset {
        top
    } else if bottom > offset + height {
        bottom - height
    } else {
        offset
    }
}

/// Review only while the composer can send its staged files.
fn reviewing_attachments(app: &App, chat: &Chat) -> bool {
    !app.pending.is_empty()
        && chat.can_send()
        && app.selection.is_none()
        && app.editing.is_none()
        && app.recording.is_none()
}

/// What the last keystroke typed, for the suggestion triggers.
#[derive(Clone, Copy, Default)]
struct EditKeys {
    typed_colon: bool,
    typed_at: bool,
    face_key: bool,
}

/// What follows an edit of the composer: the
/// typing presence, the suggestion triggers (a typed face, a closed
/// shortcode, `:` and `@`) and dropping a trigger the caret has left.
fn after_edit(app: &mut App, chat: &Chat, changed: bool, cursor: usize, keys: EditKeys) {
    let EditKeys {
        typed_colon,
        typed_at,
        face_key,
    } = keys;
    if changed {
        app.actions.push(Action::Composing {
            chat: chat.id.clone(),
            composing: true,
        });
        if face_key && let Some(face) = typed_face(&app.composer, cursor) {
            app.actions.push(face);
        } else if typed_colon && let Some(closed) = closed_shortcode(&app.composer, cursor) {
            app.actions.push(closed);
        } else if typed_colon && let Some(at) = standalone_trigger(&app.composer, cursor, ':') {
            app.picker = None;
            app.emoji_start = Some(at);
            app.emoji_selected = 0;
            app.mention_start = None;
        } else if typed_at
            && chat.is_group()
            && !chat.participants.is_empty()
            && let Some(at) = standalone_trigger(&app.composer, cursor, '@')
        {
            app.emoji_start = None;
            app.mention_start = Some(at);
            app.mention_selected = 0;
        } else if app.emoji_start.is_some() {
            app.emoji_selected = 0;
        }
    }
    if app.emoji_start.is_some() && active_emoji(&app.composer, app.emoji_start, cursor).is_none() {
        app.emoji_start = None;
    }
    if app.mention_start.is_some()
        && active_mention(&app.composer, app.mention_start, cursor).is_none()
    {
        app.mention_start = None;
    }
}

fn album_id(message: &Message) -> Option<&str> {
    match &message.content {
        Content::Image { media, .. }
        | Content::Video {
            media, note: false, ..
        } => media.album.as_deref(),
        _ => None,
    }
}

/// The fewest pictures in a row that draw as an album without being marked
/// as one, as the phone groups them.
const LOOSE_ALBUM_MIN: usize = 4;

/// The longest pause between two consecutive loose pictures that still keeps
/// them in one album. A longer one marks the end of a batch, as the phone
/// splits them.
const LOOSE_ALBUM_GAP: i64 = 2 * 60;

/// Whether a message can join a run of pictures no album id ties together:
/// a plain photo, with nothing of its own to say beside the picture.
fn loose_picture(message: &Message) -> bool {
    matches!(
        &message.content,
        Content::Image { caption: None, media, .. } if media.album.is_none()
    ) && message.quoted.is_none()
}

/// The run of at least [`LOOSE_ALBUM_MIN`] loose pictures holding `index`:
/// consecutive, from one sender, on one day, each following the previous one
/// within [`LOOSE_ALBUM_GAP`].
fn loose_run(messages: &[Message], index: usize) -> Option<std::ops::Range<usize>> {
    messages
        .get(index)
        .filter(|message| loose_picture(message))?;
    let joins = |earlier: &Message, later: &Message| {
        loose_picture(earlier)
            && loose_picture(later)
            && later.from_me == earlier.from_me
            && later.sender == earlier.sender
            && crate::util::day_key(later.timestamp) == crate::util::day_key(earlier.timestamp)
            && later.timestamp.abs_diff(earlier.timestamp) <= LOOSE_ALBUM_GAP as u64
    };
    let mut start = index;
    while let Some(earlier) = start.checked_sub(1).and_then(|before| messages.get(before)) {
        if !joins(earlier, &messages[start]) {
            break;
        }
        start -= 1;
    }
    let mut end = index + 1;
    while let Some(later) = messages.get(end) {
        if !joins(&messages[end - 1], later) {
            break;
        }
        end += 1;
    }
    let run = start..end;
    (run.len() >= LOOSE_ALBUM_MIN).then_some(run)
}

/// Whether the message at `index` is drawn in the album row of the one
/// before it, as the list draws albums outside a selection: it then has no
/// row of its own.
fn album_continues(messages: &[Message], index: usize) -> bool {
    let Some(previous) = index.checked_sub(1).and_then(|before| messages.get(before)) else {
        return false;
    };
    let message = &messages[index];
    if loose_run(messages, index).is_some_and(|run| run.start < index) {
        return true;
    }
    album_id(message).is_some()
        && album_id(previous) == album_id(message)
        && previous.from_me == message.from_me
        && previous.sender == message.sender
        && crate::util::day_key(previous.timestamp) == crate::util::day_key(message.timestamp)
}

/// Resolve the keyboard target without allocating a row index for the
/// whole conversation on each frame. An album acts on its first message.
pub(super) fn current_message<'a>(app: &'a App, chat: &str) -> Option<&'a str> {
    let messages = &app.conversations.get(chat)?.messages;
    let mut index = app
        .message_cursor
        .get(chat)
        .and_then(|id| messages.iter().rposition(|message| &message.id == id))
        .or(messages.len().checked_sub(1))?;
    if !app.selecting_in(chat) {
        while album_continues(messages, index) {
            index -= 1;
        }
    }
    Some(&messages[index].id)
}

/// The index of the first message of each row the message list draws: the
/// list's items, which its cursor steps through. Every message has its own
/// row, except an album's items outside a selection, which share their
/// first item's.
pub fn row_starts(messages: &[Message], selecting: bool) -> Vec<usize> {
    (0..messages.len())
        .filter(|&index| selecting || !album_continues(messages, index))
        .collect()
}

/// Which of `starts`' rows draws the message at `index`.
pub fn row_of(starts: &[usize], index: usize) -> usize {
    match starts.binary_search(&index) {
        Ok(row) => row,
        Err(row) => row.saturating_sub(1),
    }
}

/// The consecutive messages belonging to the album beginning at `start`.
/// A single marked item is rendered normally because there is nothing to group.
pub(crate) fn album_run(messages: &[Message], start: usize) -> Option<&[Message]> {
    let first = messages.get(start)?;
    if let Some(run) = loose_run(messages, start) {
        return (run.start == start).then(|| &messages[run]);
    }
    let album = album_id(first)?;
    let mut end = start + 1;
    while let Some(message) = messages.get(end) {
        if album_id(message) != Some(album)
            || message.from_me != first.from_me
            || message.sender != first.sender
            || crate::util::day_key(message.timestamp) != crate::util::day_key(first.timestamp)
        {
            break;
        }
        end += 1;
    }
    (end > start + 1).then_some(&messages[start..end])
}

/// The pins the line under the header shows: one that has run out its seven
/// days leaves, whether or not a refresh has reached this window yet.
fn live_pins(rows: &[crate::archive::Pinned], now: i64) -> Vec<crate::archive::Pinned> {
    rows.iter()
        .filter(|row| row.expires_at > now)
        .cloned()
        .collect()
}

/// Incoming messages carry their sender's picture and name in groups only,
/// as on WhatsApp.
#[cfg(test)]
fn shows_sender_pictures(chat: &Chat) -> bool {
    chat.is_group()
}

pub(crate) fn open_reaction_picker_action(chat: &str, message: &str, from_list: bool) -> Action {
    Action::OpenReactionPicker {
        chat: chat.to_owned(),
        message: message.to_owned(),
        beside_menu: false,
        from_list,
    }
}

/// The message the unread divider sits before: the `count`-th incoming row
/// from the end. Rows FS Whats filed for itself (a call entry, a timer notice)
/// are never counted as unread, so counting one here would put the divider on
/// the wrong row.
pub(crate) fn unread_divider_message(messages: &[Message], count: u32) -> Option<&Message> {
    messages
        .iter()
        .rev()
        .filter(|message| !message.from_me && !crate::model::local_message_id(&message.id))
        .nth(count.saturating_sub(1) as usize)
}

/// Copies whole selected messages, including rows outside the viewport, in
/// conversation order rather than the order in which they were selected.
pub(super) fn selected_text(app: &App) -> Option<String> {
    let (chat, selected) = app.selection.as_ref()?;
    if app.open_chat.as_ref() != Some(chat) {
        return None;
    }
    let conversation = app.conversations.get(chat)?;
    let selected: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let lines: Vec<String> = conversation
        .messages
        .iter()
        .filter(|message| selected.contains(message.id.as_str()))
        .map(|message| {
            let text = match &message.content {
                Content::Text { text, .. } | Content::Interactive { text, .. } => text.as_str(),
                Content::Image { caption, .. }
                | Content::Video { caption, .. }
                | Content::Document { caption, .. }
                | Content::StickerPack { caption, .. } => caption.as_deref().unwrap_or_default(),
                _ => "",
            };
            let mentions: Vec<markup::Mention> = message
                .mentions
                .iter()
                .map(|mention| markup::Mention {
                    user: mention.user.clone(),
                    name: mention_names(&mention.id),
                })
                .collect();
            let body = markup::plain(text, &mentions);
            let mut row = message_copy_row(message, body, &names_or, &mention_names);
            // Content without a transcript marker still needs a useful label.
            if row.body.is_empty() && row.marker.is_none() {
                row.body = message.content.full_summary();
            }
            row.line(&row.body)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Builds shared transcript metadata for drawn text and whole-message exports.
fn message_copy_row(
    message: &Message,
    body: String,
    names_or: &dyn Fn(&str, Option<&str>) -> String,
    mention_names: &dyn Fn(&str) -> String,
) -> crate::transcript::Row {
    let who = if message.from_me {
        mention_names(&message.sender)
    } else {
        names_or(&message.sender, message.sender_name.as_deref())
    };
    let marker = match &message.content {
        Content::Image { .. } => Some("[photo]".to_owned()),
        Content::Video { gif: true, .. } => Some("[GIF]".to_owned()),
        Content::Video { .. } => Some("[video]".to_owned()),
        Content::Audio {
            voice_note: true,
            seconds,
            ..
        } => Some(match seconds {
            Some(seconds) => format!("[voice message, {}]", crate::util::duration(*seconds)),
            None => "[voice message]".to_owned(),
        }),
        Content::Audio { .. } => Some("[audio]".to_owned()),
        Content::Document { file_name, .. } => Some(format!("[document: {file_name}]")),
        Content::Sticker { .. } => Some("[sticker]".to_owned()),
        Content::Location { .. } => Some("[location]".to_owned()),
        Content::LiveLocation { ended, .. } => Some(
            if *ended {
                "[live location ended]"
            } else {
                "[live location]"
            }
            .to_owned(),
        ),
        Content::Contact { display_name, .. } => Some(format!("[contact: {display_name}]")),
        Content::StickerPack { name, .. } => Some(format!("[sticker pack: {name}]")),
        Content::Poll { question, .. } => Some(format!("[poll: {question}]")),
        Content::Interactive {
            card: Some(card), ..
        } if card.image.is_some() || card.carousel.iter().any(|card| card.image.is_some()) => {
            Some("[photo]".to_owned())
        }
        _ => None,
    };
    let reactions = if message.reactions.is_empty() {
        String::new()
    } else {
        let listed: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| format!("{} {}", reaction.emoji, names_or(&reaction.sender, None)))
            .collect();
        format!(" ({})", listed.join(", "))
    };
    let quote = message.quoted.as_ref().map(|quoted| {
        let name = quoted
            .sender_name
            .clone()
            .unwrap_or_else(|| names_or(&quoted.sender, None));
        let mentions: Vec<markup::Mention> = quoted
            .mentions
            .iter()
            .map(|mention| markup::Mention {
                user: mention.user.clone(),
                name: mention_names(&mention.id),
            })
            .collect();
        let summary = markup::plain(&quoted.summary, &mentions);
        let short: String = summary.chars().take(48).collect();
        let cut = if summary.chars().count() > 48 {
            "…"
        } else {
            ""
        };
        format!("(replying to {name}: \"{short}{cut}\")")
    });
    crate::transcript::Row {
        header: format!("[{}] {}: ", crate::util::copy_stamp(message.timestamp), who),
        body,
        marker,
        reactions,
        quote,
    }
}

/// Selection-scroll distance based on pointer proximity to the view edge.
pub fn edge_scroll(pointer: f32, top: f32, bottom: f32) -> f32 {
    const EDGE: f32 = 36.0;
    const PACE: f32 = 0.3;
    if pointer < top + EDGE {
        -(top + EDGE - pointer).min(EDGE * 1.5) * PACE
    } else if pointer > bottom - EDGE {
        (pointer - (bottom - EDGE)).min(EDGE * 1.5) * PACE
    } else {
        0.0
    }
}

/// Whether a chat's header offers to call it: a person's chat calls them, a
/// group's starts a call in the group while group calls are on
/// (`calls::GROUP_CALLS_ENABLED`). Never the chat with ourselves, a channel or
/// a broadcast list.
pub(crate) fn callable(chat: &crate::model::Chat, me: Option<&str>) -> bool {
    match chat.kind {
        crate::model::ChatKind::Direct => me != Some(chat.id.as_str()),
        crate::model::ChatKind::Group => crate::calls::group_calls_enabled(),
        _ => false,
    }
}

pub(crate) fn can_call_back(kind: crate::model::ChatKind, group: bool) -> bool {
    match kind {
        crate::model::ChatKind::Group => crate::calls::group_calls_enabled(),
        crate::model::ChatKind::Direct => !group,
        _ => false,
    }
}

pub(crate) fn speed_action(chat: &Chat, speed: f32) -> Action {
    if chat.voice_speed.is_some() {
        Action::SetChatVoiceSpeed {
            chat: chat.id.clone(),
            speed: Some(speed),
        }
    } else {
        Action::SetVoiceSpeed(speed)
    }
}

pub(crate) fn last_of_run(messages: &[Message], index: usize) -> bool {
    let message = &messages[index];
    messages.get(index + 1).is_none_or(|next| {
        !same_run(message, next)
            || crate::util::day_key(message.timestamp) != crate::util::day_key(next.timestamp)
    })
}

/// Whether `next` continues the run `message` belongs to: the same side,
/// and in a group the same sender.
fn same_run(message: &Message, next: &Message) -> bool {
    !matches!(message.content, Content::DisappearingTimer { .. })
        && !matches!(next.content, Content::DisappearingTimer { .. })
        && message.from_me == next.from_me
        && (message.from_me || message.sender == next.sender)
}

pub(crate) fn preferred_quote_name(
    quoted: &crate::model::Quoted,
    resolved: String,
    direct: bool,
    chat_name: &str,
) -> String {
    if !direct {
        return resolved;
    }
    let name = resolved.strip_prefix('~').unwrap_or(&resolved);
    if crate::model::is_number_only(name) {
        for candidate in [chat_name, quoted.sender_name.as_deref().unwrap_or_default()] {
            let candidate = candidate.trim().trim_start_matches('~');
            if !candidate.is_empty() && !crate::model::is_number_only(candidate) {
                return candidate.to_owned();
            }
        }
    }
    resolved
}

pub(crate) fn loaded_quote_preview<'a>(
    loaded: &'a [Message],
    chat: &str,
    locale: crate::i18n::Locale,
    quoted: &'a crate::model::Quoted,
) -> std::borrow::Cow<'a, str> {
    if !quoted.summary.is_empty()
        && !quoted.summary.contains('\n')
        && quoted.chat.as_ref().is_none_or(|id| id == chat)
        && let Some(source) = loaded
            .iter()
            .rev()
            .take(128)
            .find(|row| row.id == quoted.id && row.sender == quoted.sender)
        && !source.edited
    {
        let text = match &source.content {
            Content::Interactive {
                card: Some(card), ..
            } => &card.body,
            Content::Text { text, .. } => text,
            _ => return quoted.summary_in(locale),
        };
        if text.lines().next() == Some(&quoted.summary) {
            // Bound the work before parsing markup, even on a very long line.
            let end = text
                .char_indices()
                .nth(384)
                .map_or(text.len(), |(at, _)| at);
            let preview = &text[..end];
            let end = preview.match_indices('\n').nth(2).map_or(end, |(at, _)| at);
            return preview[..end].trim_end().into();
        }
    }
    quoted.summary_in(locale)
}

pub(crate) fn quote_tint(
    palette: &Palette,
    bubble: Color32,
    mine: bool,
    direct: bool,
    sender: &str,
) -> Color32 {
    theme::readable_on(
        bubble,
        if mine {
            palette.accent
        } else if direct {
            if palette.dark {
                Color32::from_rgb(255, 117, 144)
            } else {
                Color32::from_rgb(218, 0, 55)
            }
        } else {
            palette.sender(crate::util::hue(sender))
        },
        palette.text,
        3.0,
    )
}

/// A DM read receipt is not visible in WhatsApp when our account has read
/// receipts off. Keep the archived status intact, but match that display here.
pub(super) fn display_delivery(
    status: Delivery,
    from_me: bool,
    chat_kind: crate::model::ChatKind,
    account_receipts_off: bool,
) -> Delivery {
    if account_receipts_off
        && chat_kind == crate::model::ChatKind::Direct
        && from_me
        && status == Delivery::Read
    {
        Delivery::Delivered
    } else {
        status
    }
}

/// Groups most-used emoji first; stable ties preserve their first-seen order.
pub(crate) fn reaction_groups(message: &Message) -> Vec<(&str, Vec<&crate::model::Reaction>)> {
    let mut groups: Vec<(&str, Vec<&crate::model::Reaction>)> = Vec::new();
    for reaction in &message.reactions {
        if let Some((_, people)) = groups
            .iter_mut()
            .find(|(emoji, _)| *emoji == reaction.emoji)
        {
            people.push(reaction);
        } else {
            groups.push((&reaction.emoji, vec![reaction]));
        }
    }
    groups.sort_by_key(|(_, people)| std::cmp::Reverse(people.len()));
    groups
}

#[cfg(test)]
const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// Our existing reaction to a message.
pub(crate) fn own_reaction(message: &Message) -> Option<&str> {
    message
        .reactions
        .iter()
        .find(|reaction| reaction.from_me)
        .map(|reaction| reaction.emoji.as_str())
}

/// Emoji to send for a reaction choice: empty string removes our current one.
pub(crate) fn reaction_choice(current: Option<&str>, emoji: &str) -> String {
    if current == Some(emoji) {
        String::new()
    } else {
        emoji.to_owned()
    }
}

/// Quick reactions plus our current reaction when needed.
#[cfg(test)]
fn quick_reactions<'a>(message: &'a Message, preferred: &'a [(String, u32)]) -> Vec<&'a str> {
    let mut list = Vec::new();
    for emoji in preferred
        .iter()
        .map(|(emoji, _)| emoji.as_str())
        .chain(QUICK_REACTIONS.iter().copied())
    {
        if crate::emoji::lookup(emoji).is_some() && !list.contains(&emoji) {
            list.push(emoji);
        }
        if list.len() == QUICK_REACTIONS.len() {
            break;
        }
    }
    if let Some(mine) = own_reaction(message)
        && !list.contains(&mine)
    {
        list.push(mine);
    }
    list
}

/// The file the menu's viewer item would open, when the message has one to
/// show.
///
/// The album decides what belongs in the viewer: a sticker, a GIF or a card's
/// image is not in it, so none of them offers the item. The recorded path has
/// to still be a file: a path the archive kept after the file was deleted or
/// moved elsewhere would open a viewer with nothing to show, and the click
/// would fall back to opening a file that is not there.
pub(crate) fn viewer_file(message: &Message) -> Option<&Path> {
    message.content.gallery_kind()?;
    message
        .content
        .media()
        .and_then(|media| media.path.as_deref())
        .filter(|path| crate::image_preview::can_view(path) && path.is_file())
}

/// Checks every selected message's revoke eligibility with one scan of loaded history.
pub(crate) fn selection_can_revoke(messages: &[Message], selected: &[String], now: i64) -> bool {
    if selected.is_empty() {
        return false;
    }
    let mut remaining: std::collections::HashSet<&str> =
        selected.iter().map(String::as_str).collect();
    for message in messages {
        if remaining.remove(message.id.as_str()) {
            if !message.from_me
                || matches!(
                    message.content,
                    Content::Revoked | Content::DisappearingTimer { .. }
                )
                || now - message.timestamp > crate::app::REVOKE_WINDOW.as_secs() as i64
            {
                return false;
            }
            if remaining.is_empty() {
                return true;
            }
        }
    }
    false
}

/// The address copied by "Copy link". Phone links already have "Copy number";
/// email links drop their `mailto:` scheme.
pub(crate) fn copyable_link(url: &str) -> Option<&str> {
    if url.len() >= 4 && url[..4].eq_ignore_ascii_case("tel:") {
        None
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("mailto:") {
        Some(&url[7..])
    } else {
        Some(url)
    }
}

pub(crate) fn can_reply(content: &Content) -> bool {
    !matches!(content, Content::Revoked | Content::Call { .. })
}

/// The message menu's Forward: the forward dialog for this one message.
pub(crate) fn forward_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::Forward {
        chat: chat.to_owned(),
        messages: vec![message.to_owned()],
    })
}

/// The message menu's "Delete for me": its confirmation, never the deletion.
pub(crate) fn delete_for_me_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::ConfirmDeleteMessage {
        chat: chat.to_owned(),
        message: message.to_owned(),
        for_everyone: false,
    })
}

/// The message menu's "Delete for everyone": its confirmation, never the
/// deletion.
pub(crate) fn delete_for_everyone_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::ConfirmDeleteMessage {
        chat: chat.to_owned(),
        message: message.to_owned(),
        for_everyone: true,
    })
}

/// Why the message menu offers no "Delete for everyone" for a message.
/// WhatsApp deletes only our own messages for everyone, once, and only
/// within its time limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RevokeBlocker {
    NotOurs,
    Deleted,
    TooOld,
}

impl RevokeBlocker {
    #[cfg(test)]
    const ALL: [Self; 3] = [Self::NotOurs, Self::Deleted, Self::TooOld];

    /// The reason, translated, as Shift+Delete says it.
    fn said(self, locale: crate::i18n::Locale) -> String {
        use crate::i18n::gettext;
        match self {
            Self::NotOurs => gettext(locale, "Only messages you sent"),
            Self::Deleted => gettext(locale, "This message was deleted"),
            Self::TooOld => gettext(locale, "The time limit has passed"),
        }
        .into_owned()
    }
}

/// Why `message` cannot be deleted for everyone at `now`, or None when the
/// message menu offers "Delete for everyone" for it.
pub(crate) fn revoke_blocker(message: &Message, now: i64) -> Option<RevokeBlocker> {
    if !message.from_me {
        Some(RevokeBlocker::NotOurs)
    } else if matches!(message.content, Content::Revoked) {
        Some(RevokeBlocker::Deleted)
    } else if now - message.timestamp > crate::app::REVOKE_WINDOW.as_secs() as i64 {
        Some(RevokeBlocker::TooOld)
    } else {
        None
    }
}

/// What Shift+Delete says on a message the menu offers no "Delete for
/// everyone" for: the item's name and why, as the keyboard menu names an
/// unavailable entry.
pub(crate) fn revoke_refusal_said(locale: crate::i18n::Locale, blocker: RevokeBlocker) -> String {
    crate::a11y::fill(
        &crate::i18n::gettext(locale, "{option}, unavailable: {reason}"),
        &[
            (
                "option",
                &crate::i18n::gettext(locale, "Delete for everyone"),
            ),
            ("reason", &blocker.said(locale)),
        ],
    )
}

/// What the menu's "Copy text" copies, before mentions are resolved: the
/// text or caption, a location's coordinates or a contact's card.
fn copyable_text(content: &Content) -> Option<String> {
    match content {
        Content::Text { text, .. } | Content::Interactive { text, .. } => Some(text.clone()),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => caption.clone(),
        Content::Location {
            latitude,
            longitude,
            ..
        }
        | Content::LiveLocation {
            latitude,
            longitude,
            ..
        } => Some(format!("{latitude},{longitude}")),
        Content::Contact { vcard, .. } => Some(vcard.clone()),
        _ => None,
    }
}

/// What C copies from the focused message: what the menu's first copy item
/// copies, its text, or else a downloaded picture. "Copy message ID", a
/// debugging aid, does not count; a message with neither copies nothing.
pub(crate) fn copy_key_action(
    message: &Message,
    mention_names: &dyn Fn(&str) -> String,
) -> Option<Action> {
    if let Some(text) = copyable_text(&message.content) {
        let mentions = mentions_named(message, mention_names);
        return Some(Action::CopyText(markup::plain(&text, &mentions)));
    }
    match &message.content {
        Content::Image { media, .. } => media.path.clone().map(Action::CopyImage),
        _ => None,
    }
}

/// What clicking a quote does: the list moves to the replied message, which
/// it brings into view, loading older history when needed. A private reply
/// quotes a message of another chat, which opens at it.
pub(crate) fn quote_jump_action(quoted: &crate::model::Quoted) -> Action {
    match &quoted.chat {
        Some(chat) => Action::OpenMessage {
            chat: chat.clone(),
            message: quoted.id.clone(),
        },
        None => Action::ScrollTo(quoted.id.clone()),
    }
}

/// The quote's jump from the keys: the same, except that in the same chat
/// the list keeps its place until the replied message is there to move to.
pub(crate) fn quote_key_action(quoted: &crate::model::Quoted) -> Action {
    match &quoted.chat {
        Some(_) => quote_jump_action(quoted),
        None => Action::GoToReplied(quoted.id.clone()),
    }
}

fn mentions_named(
    message: &Message,
    mention_names: &dyn Fn(&str) -> String,
) -> Vec<markup::Mention> {
    message
        .mentions
        .iter()
        .map(|mention| markup::Mention {
            user: mention.user.clone(),
            name: mention_names(&mention.id),
        })
        .collect()
}

/// Match the displayed button state and recheck availability on dispatch.
pub(crate) fn interactive_blocker(
    message: &Message,
    button: &crate::model::InteractiveButton,
    connected: bool,
    writable: bool,
    pending: &HashSet<(ChatId, String)>,
) -> Option<ButtonBlocker> {
    use crate::model::InteractiveAction;
    if button.url.is_some() || matches!(button.action, InteractiveAction::Copy(_)) {
        return None;
    }
    if matches!(button.action, InteractiveAction::Unavailable) {
        return Some(ButtonBlocker::Elsewhere);
    }
    if !pending.is_empty() && pending.contains(&(message.chat.clone(), message.id.clone())) {
        Some(ButtonBlocker::Sending)
    } else if !connected {
        Some(ButtonBlocker::Offline)
    } else if !writable {
        Some(ButtonBlocker::ReadOnly)
    } else if message.from_me {
        Some(ButtonBlocker::OwnMessage)
    } else if message.edited {
        Some(ButtonBlocker::Elsewhere)
    } else {
        None
    }
}

/// Why a card's button is unavailable. Each reason has its English words
/// and, in its own match arm, their translation, so a new reason cannot go
/// untranslated: the hover text and a screen reader both read the latter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonBlocker {
    Sending,
    Offline,
    ReadOnly,
    OwnMessage,
    Elsewhere,
}

impl ButtonBlocker {
    #[cfg(test)]
    const ALL: [Self; 5] = [
        Self::Sending,
        Self::Offline,
        Self::ReadOnly,
        Self::OwnMessage,
        Self::Elsewhere,
    ];

    /// Its English words, which a test checks every translation against.
    #[cfg(test)]
    fn shown(self) -> &'static str {
        match self {
            Self::Sending => "Sending reply…",
            Self::Offline => "Connect to WhatsApp to reply",
            Self::ReadOnly => "This conversation is read-only",
            Self::OwnMessage => "Reply options are for the recipient",
            Self::Elsewhere => "Open this option in WhatsApp Web or on your phone",
        }
    }

    /// As the bubble's hover text shows it and the keyboard menu speaks it,
    /// translated.
    pub(crate) fn said(self, locale: crate::i18n::Locale) -> String {
        use crate::i18n::gettext;
        match self {
            Self::Sending => gettext(locale, "Sending reply…"),
            Self::Offline => gettext(locale, "Connect to WhatsApp to reply"),
            Self::ReadOnly => gettext(locale, "This conversation is read-only"),
            Self::OwnMessage => gettext(locale, "Reply options are for the recipient"),
            Self::Elsewhere => gettext(locale, "Open this option in WhatsApp Web or on your phone"),
        }
        .into_owned()
    }
}

/// What using an interactive button does, for a click and for the message
/// menu alike. `None` for a button with nothing to do here.
pub(crate) fn interactive_action(
    message: &Message,
    index: usize,
    button: &crate::model::InteractiveButton,
) -> Option<Action> {
    use crate::model::InteractiveAction;
    if let Some(url) = &button.url {
        return Some(Action::OpenUrl(url.clone()));
    }
    match &button.action {
        InteractiveAction::Reply => Some(Action::ReplyInteractive {
            chat: message.chat.clone(),
            message: message.id.clone(),
            button: index,
            choice: None,
        }),
        InteractiveAction::Copy(code) => Some(Action::CopyText(code.clone())),
        InteractiveAction::Select(_) => {
            Some(Action::ShowDialog(crate::model::Dialog::InteractiveList {
                chat: message.chat.clone(),
                message: message.id.clone(),
                button: index,
            }))
        }
        InteractiveAction::Unavailable => None,
    }
}

/// A document's page count as its bubble and the media panel show it. Files
/// without pages, such as archives, arrive from some phones with a count of 0
/// and show none, as on the phone.
pub(super) fn page_count(locale: crate::i18n::Locale, pages: Option<u32>) -> Option<String> {
    pages.filter(|&pages| pages > 0).map(|pages| {
        crate::i18n::ngettext(locale, "{} page", "{} pages", pages)
            .replace("{}", &pages.to_string())
    })
}

/// Plays or stops an audio sticker's sound, fetching it first. A playing
/// sound stops rather than pauses, so the next click starts it, and the
/// picture, from the beginning together. A sound paused in the voice bar
/// starts over too, since its picture does.
pub(crate) fn sound_action(
    chat: &str,
    message: &str,
    audio: &crate::model::Motion,
    state: crate::audio::State,
) -> Action {
    match &audio.path {
        Some(_) if matches!(state, crate::audio::State::Playing) => Action::StopVoice,
        Some(path) => Action::SeekVoice {
            message: message.to_owned(),
            path: path.clone(),
            fraction: 0.0,
        },
        None => Action::ToggleMotion {
            chat: chat.to_owned(),
            message: message.to_owned(),
        },
    }
}

pub(crate) fn attachment_name(content: &Content, path: &Path) -> String {
    let name = match content {
        Content::Document { file_name, .. } if !file_name.trim().is_empty() => file_name.clone(),
        _ => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "attachment".to_owned()),
    };
    crate::safety::plain_file_name(&name).replace(['/', '\\'], "_")
}
#[cfg(test)]
mod tests {

    #[test]
    fn a_typing_name_that_reads_like_a_placeholder_goes_in_as_it_is() {
        use super::{ChatActivity, group_activity_line};
        let english = crate::i18n::Locale::English;
        let line = |activity, names: &[&str]| group_activity_line(english, activity, names);
        assert_eq!(
            line(
                ChatActivity::Typing,
                &["Ada {last}", "Grace {names}", "{last} Hopper"]
            ),
            Some("Ada {last}, Grace {names} and {last} Hopper are typing…".into())
        );
        assert_eq!(
            line(ChatActivity::RecordingAudio, &["Ada {name}"]),
            Some("Ada {name} is recording audio…".into())
        );
        assert_eq!(line(ChatActivity::Typing, &[]), None);
    }

    /// Glass buttons leave the name no room in a narrow header (#626).
    #[test]
    fn a_vibrant_header_folds_its_buttons_rather_than_cover_the_name() {
        assert_eq!(super::name_width(1000.0), 320.0);
        assert!(super::name_width(180.0) + 14.0 <= 170.0);
        assert!(super::controls_width(4.0, true) > super::controls_width(4.0, false));
        assert!(super::header_fits(500.0, 4.0, true));
        assert!(!super::header_fits(360.0, 4.0, true));
        // Folded, More alone leaves the name room.
        assert!(super::header_fits(280.0, 1.0, true));
    }

    /// The plain header beside an info panel: four buttons take about 164
    /// points there, and counting less slid the name under Search.
    #[test]
    fn a_plain_header_folds_its_buttons_beside_the_info_panel() {
        assert!(!super::header_fits(353.0, 4.0, false));
        assert!(super::header_fits(353.0, 1.0, false));
        assert!(super::header_fits(500.0, 4.0, false));
    }

    use super::*;

    /// Each reason the keyboard menu speaks for an unavailable card button
    /// goes through gettext as its own literal, so extraction finds it and
    /// translators get it. No catalog translates them yet, and the template
    /// is regenerated on main, so this file's own gettext calls prove the
    /// literal. The test walks the same table the menu reads.
    #[test]
    fn unavailable_reasons_are_spoken_through_gettext() {
        const SOURCE: &str = include_str!("conversation.rs");
        let locale = crate::i18n::Locale::German;
        for blocker in ButtonBlocker::ALL {
            let shown = blocker.shown();
            let spoken = blocker.said(locale);
            assert_eq!(spoken, crate::i18n::gettext(locale, shown), "{blocker:?}");
            assert!(
                SOURCE.contains(&format!("gettext(locale, \"{shown}\")")),
                "{blocker:?}: {shown:?} is not a gettext literal"
            );
        }
    }

    /// "Delete for everyone" is for our own messages, not yet deleted, up to
    /// WhatsApp's time limit, as the menu has always offered it; each other
    /// case has its reason.
    #[test]
    fn delete_for_everyone_is_for_our_own_recent_messages() {
        let window = crate::app::REVOKE_WINDOW.as_secs() as i64;
        let ours = message(Content::text("Synthetic message"));
        assert_eq!(revoke_blocker(&ours, window), None, "at the limit");
        assert_eq!(
            revoke_blocker(&ours, window + 1),
            Some(RevokeBlocker::TooOld)
        );
        let theirs = Message {
            from_me: false,
            ..ours.clone()
        };
        assert_eq!(revoke_blocker(&theirs, 0), Some(RevokeBlocker::NotOurs));
        let deleted = Message {
            content: Content::Revoked,
            ..ours
        };
        assert_eq!(revoke_blocker(&deleted, 0), Some(RevokeBlocker::Deleted));
    }

    /// Each reason Shift+Delete gives goes through gettext as its own
    /// literal, so extraction finds it, and is said after the item's name as
    /// the keyboard menu names an unavailable entry.
    #[test]
    fn revoke_reasons_are_spoken_through_gettext() {
        const SOURCE: &str = include_str!("conversation.rs");
        let locale = crate::i18n::Locale::English;
        for blocker in RevokeBlocker::ALL {
            let reason = blocker.said(locale);
            assert!(
                SOURCE.contains(&format!("gettext(locale, \"{reason}\")")),
                "{blocker:?}: {reason:?} is not a gettext literal"
            );
            assert_eq!(
                revoke_refusal_said(locale, blocker),
                format!("Delete for everyone, unavailable: {reason}")
            );
        }
    }

    #[test]
    fn account_read_receipt_privacy_hides_read_ticks_only_in_outgoing_dms() {
        use crate::model::ChatKind;

        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, true),
            Delivery::Delivered
        );
        assert_eq!(
            display_delivery(Delivery::Played, true, ChatKind::Direct, true),
            Delivery::Played
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Group, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, false, ChatKind::Direct, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, false),
            Delivery::Read
        );
    }

    #[test]
    fn account_privacy_preserves_non_read_states_and_broadcasts() {
        use crate::model::ChatKind;
        for status in [
            Delivery::None,
            Delivery::Pending,
            Delivery::Sent,
            Delivery::Delivered,
            Delivery::Played,
            Delivery::Failed,
        ] {
            assert_eq!(
                display_delivery(status, true, ChatKind::Direct, true),
                status
            );
        }
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Broadcast, true),
            Delivery::Read
        );
    }

    #[test]
    fn batch_revoke_requires_every_selected_message_to_be_eligible() {
        let now = crate::util::now();
        let first = Message {
            id: "first".into(),
            chat: "synthetic-chat".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: now,
            history_order: None,
            content: Content::text("Synthetic message"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        let mut second = first.clone();
        second.id = "second".into();
        let selected = vec!["first".into(), "second".into()];
        assert!(selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = false;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = true;
        second.timestamp = now - crate::app::REVOKE_WINDOW.as_secs() as i64 - 1;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.timestamp = now;
        second.content = Content::Revoked;
        assert!(!selection_can_revoke(
            &[first.clone(), second],
            &selected,
            now
        ));
        assert!(!selection_can_revoke(&[first], &selected, now));
        assert!(!selection_can_revoke(&[], &[], now));
    }

    #[test]
    fn sender_pictures_show_in_groups_only() {
        let chat = |id: &str| Chat::new(id.into(), "Chat".into());
        assert!(shows_sender_pictures(&chat("120363012345678901@g.us")));
        assert!(!shows_sender_pictures(&chat("393331234567@s.whatsapp.net")));
        assert!(!shows_sender_pictures(&chat(
            "120363055566677788@newsletter"
        )));
    }

    fn contact(name: &str, number: &str, account: Option<&str>) -> Option<SharedContact> {
        Some(SharedContact {
            name: name.to_owned(),
            number: number.to_owned(),
            account: account.map(str::to_owned),
            first_name: None,
        })
    }

    #[test]
    fn a_shared_contact_keeps_the_first_name_of_its_card() {
        let first = |card: &str| {
            shared_contact_details(card, "Fallback")
                .expect("a contact")
                .first_name
        };
        // A first name of two words stays whole, as the card has it (#314).
        assert_eq!(
            first("BEGIN:VCARD\nN:;My Dih;;;\nFN:My Dih\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("My Dih")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;Mary;Ann;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Mary Ann")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Smith;Ada\\;Jo;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Ada;Jo")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:山田;太郎;;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("太郎")
        );
        // Without a structured first name nothing is known.
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;;;;\nTEL:+15550101234\nEND:VCARD"),
            None
        );
        assert_eq!(
            first("BEGIN:VCARD\nFN:Ada Lovelace\nTEL:+15550101234\nEND:VCARD"),
            None
        );
    }

    #[test]
    fn shared_contact_accepts_case_insensitive_vcard_property_names() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nversion:3.0\nitem1.fn:Case-insensitive name\nitem1.tel;type=cell;waid=1234567:+1 234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Case-insensitive name", "+1 234567", Some("1234567"))
        );
    }

    #[test]
    fn shared_contact_uses_first_valid_telephone_when_multiple_are_present() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Two numbers\nTEL;TYPE=HOME:+1111111\nTEL;TYPE=CELL:+2222222\nEND:VCARD",
                "Fallback",
            ),
            contact("Two numbers", "+1111111", Some("1111111"))
        );
    }

    #[test]
    fn shared_contact_prefers_lowest_vcard_tel_preference() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Preferred number\nTEL;TYPE=HOME:+1111111\nitem1.TEL;TYPE=CELL;PREF=2:+2222222\nTEL;TYPE=WORK;PREF=1:+3333333\nEND:VCARD",
                "Fallback",
            ),
            contact("Preferred number", "+3333333", Some("3333333"))
        );
    }

    #[test]
    fn shared_contact_prefers_vcard_name_and_reads_the_account_from_waid() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nVERSION:3.0\nFN:Alice Example\nitem1.TEL;waid=15550101234:+1 (555) 010-1234\nEND:VCARD",
                "Contact from sender",
            ),
            contact("Alice Example", "+1 (555) 010-1234", Some("15550101234"))
        );
    }

    #[test]
    fn a_contact_card_shows_the_number_its_buttons_use() {
        let shown = |card: &str| {
            shared_contact_number(&shared_contact_details(card, "Fallback").expect("a contact"))
        };
        // A card whose waid is not its written number shows the waid one,
        // since Chat and Add go there.
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Bank Support
TEL;waid=447700900123:+1 800 555 0100
END:VCARD"
            ),
            crate::util::phone("447700900123")
        );
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Alice
TEL:+15550101234
END:VCARD"
            ),
            crate::util::phone("15550101234")
        );
        // Without an account the card's own number is all there is.
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Local
TEL:555 0101
END:VCARD"
            ),
            "555 0101"
        );
    }

    #[test]
    fn a_local_number_names_no_account_and_stays_readable() {
        // Without a country code the digits are not a WhatsApp account.
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Local\nTEL;TYPE=CELL:0171 1234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Local", "0171 1234567", None)
        );
    }

    #[test]
    fn shared_contact_without_vcard_name_uses_message_name_and_rejects_missing_phone() {
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nTEL:+1234567\nEND:VCARD", "Shared person"),
            contact("Shared person", "+1234567", Some("1234567"))
        );
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nFN:No phone\nEND:VCARD", "Fallback"),
            None
        );
    }

    #[test]
    fn shared_contact_details_use_the_first_vcard_when_multiple_contacts_are_shared() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Alice\nTEL:+15550101234\nEND:VCARD\nBEGIN:VCARD\nFN:Bob\nTEL:+15550105678\nEND:VCARD",
                "Several contacts",
            ),
            contact("Alice", "+15550101234", Some("15550101234"))
        );
    }

    #[test]
    fn saved_attachments_suggest_a_plain_file_name() {
        let document = |file_name: &str| Content::Document {
            media: media(None, None),
            file_name: file_name.into(),
            caption: None,
            pages: None,
        };
        let cached = Path::new("/cache/media/abc123.pdf");
        assert_eq!(attachment_name(&document("Notes.pdf"), cached), "Notes.pdf");
        assert_eq!(
            attachment_name(&document("../../.bashrc"), cached),
            ".._.._.bashrc"
        );
        assert_eq!(
            attachment_name(&document("invoice\u{202E}fdp.scr"), cached),
            "invoice_fdp.scr"
        );
        assert_eq!(attachment_name(&document("  "), cached), "abc123.pdf");
    }

    /// Builds synthetic attachment metadata for media-state and album regression tests.
    fn media(w: Option<u32>, h: Option<u32>) -> Media {
        Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: w,
            height: h,
            album: None,
            path: None,
            state: MediaState::Idle,
        }
    }

    /// Builds a synthetic picture belonging to a specified protocol album.
    fn album_picture(id: &str, album: Option<&str>, sender: &str) -> Message {
        let mut attachment = media(Some(640), Some(480));
        attachment.album = album.map(str::to_owned);
        Message {
            id: id.into(),
            chat: "chat@example".into(),
            sender: sender.into(),
            sender_name: None,
            from_me: false,
            timestamp: 1,
            history_order: None,
            content: Content::Image {
                motion: None,
                caption: None,
                media: attachment,
            },
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    /// Checks that consecutive compatible media sharing an album parent are displayed together.
    #[test]
    fn consecutive_items_with_the_same_protocol_album_are_grouped() {
        let messages = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "alice"),
            album_picture("three", Some("album-2"), "alice"),
        ];
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages, 2).is_none());
    }

    /// A protocol album splits at the local day boundary even when its identity stays the same.
    #[test]
    fn album_runs_stop_at_the_local_calendar_day_boundary() {
        let (_, midnight) = crate::util::day_bounds(jiff::civil::date(2026, 9, 20)).unwrap();
        let mut messages: Vec<_> = ["one", "two", "three", "four"]
            .iter()
            .map(|id| album_picture(id, Some("album-1"), "alice"))
            .collect();
        for (message, offset) in messages.iter_mut().zip([-2, -1, 1, 2]) {
            message.timestamp = midnight + offset;
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert_eq!(album_run(&messages, 2).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages[1..3], 0).is_none());
    }

    /// The phone groups a run of pictures that carry no album id (#733).
    #[test]
    fn four_pictures_in_a_row_group_without_an_album_id() {
        let mut messages: Vec<_> = ["one", "two", "three", "four", "five"]
            .iter()
            .map(|id| album_picture(id, None, "alice"))
            .collect();
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(5));
        assert!(album_run(&messages, 1).is_none(), "drawn with the first");
        assert!(album_continues(&messages, 3));
        assert!(!album_continues(&messages, 0));
        assert_eq!(row_starts(&messages, false), [0]);
        assert_eq!(row_starts(&messages, true).len(), 5);
        // Three are not enough, and a caption stands alone.
        assert!(album_run(&messages[..3], 0).is_none());
        if let Content::Image { caption, .. } = &mut messages[2].content {
            *caption = Some("Look".into());
        }
        assert!(album_run(&messages, 0).is_none());
        assert_eq!(row_starts(&messages, false).len(), 5);
    }

    /// A pause between batches of loose pictures keeps them apart (#1068),
    /// even when both batches fall on the same day.
    #[test]
    fn loose_pictures_split_when_the_sender_pauses() {
        let base = 1_700_000_000;
        let mut messages: Vec<_> = [
            "one", "two", "three", "four", "five", "six", "seven", "eight",
        ]
        .iter()
        .map(|id| album_picture(id, None, "alice"))
        .collect();
        for (message, offset) in messages.iter_mut().zip([0, 10, 20, 30, 600, 610, 620, 630]) {
            message.timestamp = base + offset;
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(4));
        assert_eq!(album_run(&messages, 4).map(<[Message]>::len), Some(4));
        assert!(album_run(&messages, 3).is_none());
        assert_eq!(row_starts(&messages, false), [0, 4]);
        assert!(album_continues(&messages, 5));
        assert!(!album_continues(&messages, 4));
    }

    /// A batch with no real pause stays one album, however slowly it arrives.
    #[test]
    fn loose_pictures_stay_together_without_a_pause() {
        let base = 1_700_000_000;
        let mut messages: Vec<_> = ["one", "two", "three", "four", "five"]
            .iter()
            .map(|id| album_picture(id, None, "alice"))
            .collect();
        for (index, message) in messages.iter_mut().enumerate() {
            message.timestamp = base + index as i64 * (LOOSE_ALBUM_GAP - 1);
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(5));
        assert_eq!(row_starts(&messages, false), [0]);
    }

    /// Checks that grouping never combines unrelated pictures or messages from different senders.
    #[test]
    fn unrelated_or_different_sender_pictures_are_not_grouped() {
        let unrelated = vec![
            album_picture("one", None, "alice"),
            album_picture("two", None, "alice"),
        ];
        assert!(album_run(&unrelated, 0).is_none());
        let senders = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "bob"),
        ];
        assert!(album_run(&senders, 0).is_none());
    }

    fn message(content: Content) -> Message {
        Message {
            id: "m1".into(),
            chat: "peer@s.whatsapp.net".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: 0,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            history_order: None,
        }
    }

    #[test]
    fn the_unread_divider_skips_rows_that_are_not_counted() {
        let incoming = |id: &str, content: Content| {
            let mut row = message(content);
            row.id = id.into();
            row.from_me = false;
            row
        };
        let rows = vec![
            incoming("old", Content::text("old")),
            incoming(
                "fs-whats-timer-1",
                Content::DisappearingTimer { seconds: 86_400 },
            ),
            incoming(
                "fs-whats-call-1",
                Content::Call {
                    video: false,
                    status: crate::model::CallStatus::Missed,
                    duration: 0,
                    group: false,
                    participants: None,
                },
            ),
            incoming("newest", Content::text("newest")),
        ];
        assert_eq!(unread_divider_message(&rows, 1).unwrap().id, "newest");
        // Neither local row is counted, so the second real message is chosen.
        assert_eq!(unread_divider_message(&rows, 2).unwrap().id, "old");
    }

    #[test]
    fn timer_notices_break_message_runs_on_both_sides() {
        for from_me in [false, true] {
            let text = Message {
                from_me,
                ..message(Content::text("Hello"))
            };
            let notice = Message {
                content: Content::DisappearingTimer { seconds: 86_400 },
                ..text.clone()
            };
            assert!(same_run(&text, &text));
            assert!(!same_run(&text, &notice));
            assert!(!same_run(&notice, &text));
            assert!(!same_run(&notice, &notice));
            let rows = [text.clone(), notice, text];
            assert!(last_of_run(&rows, 0));
            assert!(last_of_run(&rows, 1));
            assert!(last_of_run(&rows, 2));
        }
    }

    #[test]
    fn the_viewer_item_needs_a_file_that_is_still_here() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |path: &Path| {
            message(Content::Image {
                media: Media {
                    path: Some(path.to_path_buf()),
                    ..media(None, None)
                },
                caption: None,
                motion: None,
            })
        };

        let photo = dir.path().join("photo.png");
        std::fs::write(&photo, b"jpeg").unwrap();
        let downloaded = picture(&photo);
        assert_eq!(viewer_file(&downloaded), Some(photo.as_path()));

        let deleted = dir.path().join("deleted.png");
        let gone = picture(&deleted);
        assert_eq!(
            viewer_file(&gone),
            None,
            "a path with no file offers nothing"
        );

        // A GIF plays inline as an animation, so the album leaves it out.
        let animation = dir.path().join("animation.gif");
        std::fs::write(&animation, b"gif").unwrap();
        let inline = picture(&animation);
        assert_eq!(viewer_file(&inline), None);

        // Neither does a message whose file was never downloaded.
        let pending = message(Content::Image {
            media: media(None, None),
            caption: None,
            motion: None,
        });
        assert_eq!(viewer_file(&pending), None);
    }

    #[test]
    fn reaction_affordance_action_targets_the_message_it_belongs_to() {
        let action = open_reaction_picker_action("chat@example", "message-42", false);
        assert!(matches!(
            action,
            Action::OpenReactionPicker { chat, message, beside_menu: false, from_list: false }
                if chat == "chat@example" && message == "message-42"
        ));
    }

    fn pinned(chat: &str, id: &str) -> crate::archive::Pinned {
        crate::archive::Pinned {
            chat: chat.to_owned(),
            id: id.to_owned(),
            pinned_at: 1,
            expires_at: i64::MAX,
            text: format!("message {id}"),
            from_me: false,
            sent_at: 1,
            pinner: crate::archive::Pinner {
                by_me: true,
                sender: String::new(),
            },
        }
    }

    #[test]
    fn an_expired_pin_leaves_the_line_under_the_header() {
        let mut gone = pinned("1@s.whatsapp.net", "m2");
        gone.expires_at = 1_000;
        let mut live = pinned("1@s.whatsapp.net", "m1");
        live.expires_at = 2_000;

        let rows = live_pins(&[gone, live.clone()], 1_500);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "m1");
        assert!(
            live_pins(&[live], 2_000).is_empty(),
            "the moment it runs out, it leaves"
        );
    }

    #[test]
    fn the_pin_line_shows_the_newest_pin_and_a_click_walks_the_rest() {
        let rows = vec![
            pinned("1@s.whatsapp.net", "newest"),
            pinned("1@s.whatsapp.net", "middle"),
            pinned("1@s.whatsapp.net", "oldest"),
        ];
        // Nothing shown yet, or the shown pin gone: the newest.
        assert_eq!(shown_pin(&rows, None), 0);
        assert_eq!(shown_pin(&rows, Some("unpinned")), 0);
        assert_eq!(shown_pin(&rows, Some("middle")), 1);
        // Each click moves on to the next older pin and wraps to the newest.
        assert_eq!(next_pin(3, 0), 1);
        assert_eq!(next_pin(3, 1), 2);
        assert_eq!(next_pin(3, 2), 0);
        // One pin is its own next pin.
        assert_eq!(next_pin(1, 0), 0);
    }

    #[test]
    fn the_pin_bar_has_a_segment_per_pin_inside_the_line() {
        for count in 1..=3 {
            let segments = pin_bar_segments(10.0, 28.0, count);
            assert_eq!(segments.len(), count);
            assert!((segments[0].0 - 10.0).abs() < 0.01);
            assert!((segments[count - 1].1 - 38.0).abs() < 0.01, "{segments:?}");
            for pair in segments.windows(2) {
                assert!(pair[1].0 > pair[0].1, "segments do not touch: {segments:?}");
            }
        }
    }

    #[test]
    fn copyable_link_handles_web_email_and_phone_urls() {
        assert_eq!(
            copyable_link("https://example.com/path"),
            Some("https://example.com/path")
        );
        assert_eq!(
            copyable_link("mailto:hello@example.com"),
            Some("hello@example.com")
        );
        assert_eq!(
            copyable_link("MAILTO:hello@example.com"),
            Some("hello@example.com")
        );
        assert_eq!(copyable_link("tel:+15550109999"), None);
    }

    #[test]
    fn documents_without_pages_show_no_page_count() {
        let locale = crate::i18n::Locale::English;
        assert_eq!(page_count(locale, Some(0)), None, "an archive has no pages");
        assert_eq!(page_count(locale, None), None);
        assert_eq!(page_count(locale, Some(1)).as_deref(), Some("1 page"));
        assert_eq!(page_count(locale, Some(12)).as_deref(), Some("12 pages"));
    }

    #[test]
    fn composer_triggers_only_start_at_word_boundaries() {
        assert_eq!(standalone_trigger(":", 1, ':'), Some(0));
        assert_eq!(standalone_trigger("hello :", 7, ':'), Some(6));
        assert_eq!(standalone_trigger("hello @", 7, '@'), Some(6));
        assert_eq!(standalone_trigger("19:30", 3, ':'), None);
        assert_eq!(standalone_trigger("mail@example.com", 5, '@'), None);
    }

    #[test]
    fn keys_scroll_the_mention_list_to_the_chosen_member() {
        // Up from the first of eight members wraps to the last, below the
        // five rows in view.
        assert_eq!(reveal_row(7, 5, 38.0, 0.0), 3.0 * 38.0);
        // Down from the last wraps to the first, above them.
        assert_eq!(reveal_row(0, 5, 38.0, 3.0 * 38.0), 0.0);
        // A row already in view leaves the list where it is.
        assert_eq!(reveal_row(4, 5, 38.0, 2.0 * 38.0), 2.0 * 38.0);
        assert_eq!(reveal_row(2, 5, 38.0, 0.0), 0.0);
    }

    #[test]
    fn mention_query_runs_from_the_at_to_the_cursor() {
        assert_eq!(active_mention("hello @mi", Some(6), 9), Some((9, "mi")));
        assert_eq!(active_mention("hello @mi\n", Some(6), 10), None);
        assert_eq!(active_mention("hello @mi", Some(99), 9), None);
    }

    #[test]
    fn emoji_query_ends_at_spaces_and_punctuation() {
        assert_eq!(active_emoji("hello :gri", Some(6), 10), Some((10, "gri")));
        assert_eq!(
            active_emoji("hello :gri_ning", Some(6), 15),
            Some((15, "gri_ning"))
        );
        assert_eq!(active_emoji("hello :gri ", Some(6), 11), None);
        assert_eq!(active_emoji("hello :gri!", Some(6), 11), None);
        assert_eq!(active_emoji("hello gri", Some(6), 9), None);
    }

    /// A group chat with a member, for the triggers that need one.
    fn group_with_a_member() -> Chat {
        let mut chat = Chat::new("1234@g.us".into(), "Team".into());
        chat.kind = crate::model::ChatKind::Group;
        chat.participants = vec!["2@s.whatsapp.net".into()];
        chat
    }

    fn native_typing(
        app: &mut App,
        chat: &Chat,
        text: &str,
        caret: usize,
    ) -> Option<(bool, EditKeys, usize)> {
        crate::macos::composer::fixture::typed(text, caret);
        let edit = native_edit(app);
        if let Some((changed, keys, cursor)) = edit {
            after_edit(app, chat, changed, cursor, keys);
        }
        edit
    }

    fn headless() -> (tempfile::TempDir, App) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        (directory, app)
    }

    #[test]
    fn native_composer_reserves_the_transcript_and_switches_between_record_and_send() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        app.open_chat = Some(chat.id.clone());
        app.chats.push(chat.clone());
        let area = [352., 0., 744., 781.];
        composer::fixture::live("");
        for (text, last) in [("", 5), ("Hola", 4)] {
            composer::begin();
            native_header::begin();
            composer::fixture::typed(text, text.chars().count());
            show(&mut app, area);
            let (layout, buttons) = composer::fixture::described().unwrap();
            let [x, y, w, h] = layout.pill;
            assert_eq!(x, area[0] + 8.);
            assert_eq!(w, area[2] - 16.);
            assert_eq!(bounds(), Some(layout.pill));
            assert!(buttons.iter().all(|b| b.rect[0] >= x
                && b.rect[0] + b.rect[2] <= x + w
                && b.rect[1] >= y
                && b.rect[1] + b.rect[3] <= y + h));
            assert_eq!(
                buttons.iter().map(|b| b.action).collect::<Vec<_>>(),
                vec![1, 2, last]
            );
            let visible = visible().unwrap();
            assert!(visible[1] + visible[3] <= y);
        }
        app.selection = Some((chat.id, vec![]));
        composer::begin();
        show(&mut app, area);
        assert!(composer::fixture::described().is_none());
        composer::close();
        native_header::close();
        accessories::begin();
    }

    #[test]
    fn native_typing_reaches_the_draft_the_caret_and_the_presence() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("");
        let edit = native_typing(&mut app, &chat, "hola 😀 ñ", 8);
        assert_eq!(app.composer, "hola 😀 ñ");
        assert_eq!(
            edit.map(|(changed, _, caret)| (changed, caret)),
            Some((true, 8))
        );
        assert_eq!(cursor(), Some(8));
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::Composing {
                composing: true,
                ..
            }
        )));
        crate::macos::composer::close();
    }

    #[test]
    fn native_typing_opens_the_emoji_list_closes_shortcodes_and_turns_faces() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        native_typing(&mut app, &chat, "hola :", 6);
        assert_eq!(app.emoji_start, Some(5));
        // A colon closing a real shortcode becomes the emoji at once.
        crate::macos::composer::fixture::live("hola :joy");
        app.composer = "hola :joy".into();
        app.actions.clear();
        native_typing(&mut app, &chat, "hola :joy:", 10);
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::InsertEmojiCompletion { emoji, .. } if emoji == "😂"
        )));
        // A typed face too.
        crate::macos::composer::fixture::live("hola :");
        app.composer = "hola :".into();
        app.actions.clear();
        native_typing(&mut app, &chat, "hola :D", 7);
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::InsertEmojiCompletion { emoji, .. } if emoji == "😀"
        )));
        crate::macos::composer::close();
    }

    #[test]
    fn typed_faces_follow_punctuation_and_lowercase_ones_wait_for_a_space() {
        let face = |text: &str| match typed_face(text, text.chars().count()) {
            Some(Action::InsertEmojiCompletion { emoji, start, end }) => {
                Some((emoji, text[start..end].to_owned()))
            }
            _ => None,
        };
        let found = |emoji: &str, typed: &str| Some((emoji.to_owned(), typed.to_owned()));
        assert_eq!(face(":D"), found("😀", ":D"));
        assert_eq!(face("hola!:D"), found("😀", ":D"));
        assert_eq!(face("¿sí?:-("), found("🙁", ":-("));
        assert_eq!(face("😀:("), found("🙁", ":("));
        assert_eq!(face("hola :d "), found("😀", ":d"));
        assert_eq!(face(":-p "), found("😛", ":-p"));
        for text in [
            ":d", ":dog ", "hola :D ", "nota:(", "12:)", "::)", " ", "", "ñ ",
        ] {
            assert_eq!(face(text), None, "{text:?}");
        }
    }

    #[test]
    fn native_typing_opens_the_mention_list_in_a_group_only() {
        let (_dir, mut app) = headless();
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        native_typing(&mut app, &group_with_a_member(), "hola @", 6);
        assert_eq!(app.mention_start, Some(5));
        app.mention_start = None;
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        let plain = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        native_typing(&mut app, &plain, "hola @", 6);
        assert_eq!(app.mention_start, None);
        crate::macos::composer::close();
    }

    #[test]
    fn a_caret_move_is_not_an_edit_and_a_send_in_between_wins_over_a_late_edit() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("abc");
        app.composer = "abc".into();

        crate::macos::composer::fixture::moved("abc", 1);
        let (changed, _, caret) = native_edit(&mut app).unwrap();
        assert!(!changed);
        assert_eq!(caret, 1);
        after_edit(&mut app, &chat, changed, caret, EditKeys::default());
        assert!(app.actions.is_empty(), "no presence for a caret move");
        // The draft was sent (cleared) before the late keystroke arrived.
        app.composer.clear();
        crate::macos::composer::fixture::typed("abcd", 4);
        assert!(native_edit(&mut app).is_none());
        assert_eq!(app.composer, "");
        crate::macos::composer::close();
    }

    #[test]
    fn each_draft_has_its_own_owner_key_for_the_native_undo() {
        let (_dir, mut app) = headless();
        let first = app.composer_owner_key();
        assert_eq!(first, app.composer_owner_key());
        app.open_chat = Some("2@s.whatsapp.net".into());
        let second = app.composer_owner_key();
        assert_ne!(first, second);
        app.editing = Some("message".into());
        assert_ne!(second, app.composer_owner_key());
    }

    #[test]
    fn a_shortcode_closed_by_its_colon_becomes_its_emoji() {
        let joy = closed_shortcode("hola :joy:", 10).expect("a real shortcode");
        match joy {
            Action::InsertEmojiCompletion { emoji, start, end } => {
                assert_eq!(emoji, "😂");
                assert_eq!((start, end), (5, 10));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(closed_shortcode(":notarealemojiname:", 19).is_none());
        assert!(closed_shortcode("la hora es 12:30:", 17).is_none());
        assert!(closed_shortcode("http://a:joy:", 13).is_none());
        assert!(closed_shortcode("::", 2).is_none());
    }

    #[test]
    fn emoji_shortcodes_rank_ahead_of_name_matches() {
        let grinning = emojis::get("😀").expect("known emoji");
        assert_eq!(emoji_match_score(grinning, "grinning"), Some(0));
        assert_eq!(emoji_match_score(grinning, "grin"), Some(1));
        assert_eq!(emoji_match_score(grinning, "face"), Some(3));
        assert_eq!(emoji_match_score(grinning, "rocket"), None);
    }

    #[test]
    fn completion_offers_skin_tone_capable_emoji() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let offers = |query: &str, emoji: &str| {
            emoji_candidates(&app, query)
                .iter()
                .any(|suggestion| suggestion.emoji == emoji)
        };
        assert!(offers("pregnant", "🤰"));
        assert!(offers("thumbsup", "👍"));
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;
    use crate::model::{Delivery, Reaction};

    fn with_reactions(reactions: Vec<Reaction>) -> Message {
        Message {
            id: "m1".into(),
            chat: "a@s.whatsapp.net".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp: 0,
            content: Content::text("hi"),
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions,
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn reaction_groups_keep_every_person_and_rank_counts_with_stable_ties() {
        let message = with_reactions(vec![
            reaction(false, "❤️"),
            reaction(true, "👍"),
            reaction(false, "😂"),
            reaction(false, "👍"),
            reaction(false, "🙏"),
        ]);
        let groups = reaction_groups(&message);
        assert_eq!(
            groups
                .iter()
                .map(|(emoji, people)| (*emoji, people.len()))
                .collect::<Vec<_>>(),
            [("👍", 2), ("❤️", 1), ("😂", 1), ("🙏", 1)]
        );
        assert!(groups[0].1.iter().any(|reaction| reaction.from_me));
        assert_eq!(
            groups.iter().map(|(_, people)| people.len()).sum::<usize>(),
            5
        );
    }

    fn reaction(from_me: bool, emoji: &str) -> Reaction {
        Reaction {
            sender: if from_me { "me" } else { "them" }.into(),
            from_me,
            emoji: emoji.into(),
        }
    }

    /// The avatar Messages puts beside a run goes to its last message,
    /// bubble or not, and a run ends with another sender or another day.
    #[test]
    fn a_run_ends_with_its_last_message() {
        let from = |sender: &str, timestamp: i64| Message {
            sender: sender.into(),
            timestamp,
            ..with_reactions(Vec::new())
        };
        let run = [
            from("a", 0),
            from("a", 60),
            from("b", 120),
            from("b", 2 * 86_400),
        ];
        assert!(!last_of_run(&run, 0));
        assert!(last_of_run(&run, 1));
        // Another day starts another run, from the same sender too.
        assert!(last_of_run(&run, 2));
        assert!(last_of_run(&run, 3));
    }

    #[test]
    fn only_our_own_reaction_counts_as_chosen() {
        let message = with_reactions(vec![reaction(false, "😂"), reaction(true, "❤️")]);
        assert_eq!(own_reaction(&message), Some("❤️"));
        assert_eq!(quick_reactions(&message, &[]), QUICK_REACTIONS.to_vec());
        assert_eq!(
            own_reaction(&with_reactions(vec![reaction(false, "😂")])),
            None
        );
    }

    #[test]
    fn quick_reactions_start_with_preferences_and_fill_with_unique_defaults() {
        let message = with_reactions(Vec::new());
        let preferred = vec![("🦀".into(), 5), ("👍".into(), 2), ("invalid".into(), 1)];
        let quick = quick_reactions(&message, &preferred);
        assert_eq!(&quick[..2], &["🦀", "👍"]);
        assert_eq!(quick.len(), 6);
        assert_eq!(quick.iter().filter(|&&emoji| emoji == "👍").count(), 1);
    }

    #[test]
    fn an_unusual_reaction_of_ours_joins_the_quick_row() {
        let message = with_reactions(vec![reaction(true, "🦀")]);
        let quick = quick_reactions(&message, &[]);
        assert_eq!(quick.len(), QUICK_REACTIONS.len() + 1);
        assert_eq!(quick.last(), Some(&"🦀"));
    }

    #[test]
    fn reaction_choice_toggles_or_replaces_our_emoji() {
        assert_eq!(reaction_choice(None, "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("🦀"), "🦀"), "");
        assert_eq!(reaction_choice(Some("👍"), "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("❤️"), "❤️"), "");
    }

    #[test]
    fn another_senders_custom_reaction_is_kept_on_the_message() {
        let message = with_reactions(vec![reaction(false, "🏆")]);
        assert_eq!(own_reaction(&message), None);
        assert_eq!(message.reactions[0].emoji, "🏆");
        assert!(!message.reactions[0].from_me);
        assert_eq!(quick_reactions(&message, &[]), QUICK_REACTIONS.to_vec());
    }
}
