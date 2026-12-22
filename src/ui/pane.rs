//! In-chat search, native result rows and calendar. The window provides
//! the common inspector transition and the native query field.
use crate::app::App;
use crate::i18n::gettext;
use crate::macos::WindowHost;
use crate::model::{Action, ChatKind, Delivery, Message};
use crate::util;
use jiff::civil::Date;
use serde_json::{Value, json};
use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

const LEAD: usize = 18;

struct Placement {
    rect: [f32; 4],
    clip: [f32; 4],
    revision: u64,
    subject: u64,
}

thread_local! {
    static PLACE: Cell<Option<Placement>> = const { Cell::new(None) };
    static CLICK: Cell<Option<(u64, i32)>> = const { Cell::new(None) };
    static MOUNTED: Cell<bool> = const { Cell::new(false) };
}

// Do not resolve a deferred row click against another search or account.
fn subject(app: &App) -> u64 {
    let mut hash = DefaultHasher::new();
    (&app.account().id, &app.open_chat).hash(&mut hash);
    hash.finish()
}

fn revision(app: &App) -> u64 {
    let mut h = DefaultHasher::new();
    (
        &app.account().id,
        &app.open_chat,
        &app.chat_search,
        app.chat_search_day,
        app.chat_search_calendar,
        app.chat_search_month,
    )
        .hash(&mut h);
    for hit in &app.chat_search_hits {
        hit.id.hash(&mut h);
    }
    h.finish()
}

pub(super) fn prepare(
    app: &mut App,
    rect: [f32; 4],
    clip: [f32; 4],
    overlay: bool,
    [up, down, enter]: [bool; 3],
) {
    if let Some((owner, code)) = CLICK.take()
        && owner == revision(app)
    {
        command(app, code, overlay);
    }
    let count = app.chat_search_hits.len();
    if count > 0 && !app.chat_search_calendar {
        if down {
            app.chat_search_selected = Some(
                app.chat_search_selected
                    .map_or(0, |i| (i + 1).min(count - 1)),
            );
        }
        if up {
            app.chat_search_selected = app.chat_search_selected.map(|i| i.saturating_sub(1));
        }
        if enter {
            command(
                app,
                1000 + app.chat_search_selected.unwrap_or(0).min(count - 1) as i32,
                overlay,
            );
        }
    }
    if app.window_attached {
        PLACE.set(Some(Placement {
            rect,
            clip,
            revision: revision(app),
            subject: subject(app),
        }));
    }
}

pub(crate) fn command(app: &mut App, code: i32, overlay: bool) {
    match code {
        1 => app.actions.push(Action::CloseChatSearch),
        2 | 4 => {
            app.chat_search_calendar = code == 4 || !app.chat_search_calendar;
            if app.chat_search_calendar {
                app.chat_search_month = app.chat_search_day.unwrap_or_else(util::today);
            }
        }
        3 => app.actions.push(Action::SetChatSearchDay(None)),
        5 => app.chat_search_calendar = false,
        6 | 7 if app.chat_search_calendar => {
            let next = month_step(app.chat_search_month, if code == 6 { -1 } else { 1 });
            if next <= util::today() {
                app.chat_search_month = next;
            }
        }
        101..=131 if app.chat_search_calendar => {
            let m = app.chat_search_month;
            if let Ok(date) = Date::new(m.year(), m.month(), (code - 100) as i8)
                && date <= util::today()
            {
                let next = (app.chat_search_day != Some(date)).then_some(date);
                app.actions.push(Action::SetChatSearchDay(next));
            }
        }
        1000.. => {
            let index = (code - 1000) as usize;
            if let Some(hit) = app.chat_search_hits.get(index) {
                app.actions.push(Action::OpenMessage {
                    chat: hit.chat.clone(),
                    message: hit.id.clone(),
                });
                app.chat_search_selected = Some(index);
                if overlay {
                    app.chat_search_open = false;
                    app.chat_search_calendar = false;
                }
            }
        }
        _ => {}
    }
}

fn result(app: &App, hit: &Message) -> Value {
    let query = app.chat_search.trim();
    let stamp = util::chat_stamp(app.locale, hit.timestamp);
    // The preview comes from the line the query matched: the archive searches
    // the whole text, so a hit on a later line would otherwise preview a first
    // line the query is nowhere in.
    let line = hit
        .text_matching(query)
        .unwrap_or_else(|| hit.summary_in(app.locale));
    let line = app.preview_line(&line, hit);
    let (snippet, found) = snippet(&line, query);
    let who = if hit.from_me {
        None
    } else if ChatKind::from_id(&hit.chat) == ChatKind::Group {
        let sender = app.display_name_or(&hit.sender, hit.sender_name.as_deref());
        Some(
            sender
                .split_whitespace()
                .next()
                .unwrap_or(&sender)
                .to_owned(),
        )
    } else {
        None
    };

    let prefix = if hit.from_me {
        match hit.status {
            Delivery::Pending => "◷ ",
            Delivery::Sent => "✓ ",
            Delivery::Delivered | Delivery::Read | Delivery::Played => "✓✓ ",
            Delivery::Failed => "⚠ ",
            Delivery::None => "",
        }
        .to_owned()
    } else {
        who.map(|name| format!("{name}: ")).unwrap_or_default()
    };
    let matched = found.map(|r| {
        [
            prefix.encode_utf16().count() + snippet[..r.start].encode_utf16().count(),
            snippet[r].encode_utf16().count(),
        ]
    });
    json!({
        "stamp": stamp,
        "text": format!("{prefix}{snippet}"),
        "range": matched,
        "read": hit.from_me && matches!(hit.status, Delivery::Read | Delivery::Played)
    })
}

fn calendar(app: &App) -> Value {
    let month = app.chat_search_month.first_of_month();
    let today = util::today();
    let days = (1..=month.days_in_month())
        .filter_map(|day| {
            let date = Date::new(month.year(), month.month(), day).ok()?;
            Some(json!({
                "name": util::long_date(app.locale, date),
                "future": date > today,
                "today": date == today,
                "selected": Some(date) == app.chat_search_day
            }))
        })
        .collect::<Vec<_>>();
    json!({
        "title": util::month_heading(app.locale, month),
        "prev": gettext(app.locale, "Previous month"),
        "next": gettext(app.locale, "Next month"),
        "latest": month >= today.first_of_month(),
        "headings": util::weekday_headings(app.locale),
        "lead": month.weekday().to_monday_zero_offset(),
        "days": days
    })
}

fn snapshot(app: &App, revision: u64) -> Value {
    let locale = app.locale;
    let blank = app.chat_search.trim().is_empty() && app.chat_search_day.is_none();
    let rows = app
        .chat_search_hits
        .iter()
        .filter(|_| !blank)
        .map(|hit| result(app, hit))
        .collect::<Vec<_>>();
    let hint = if blank {
        let title = app
            .current_chat()
            .map(|chat| app.chat_title(chat))
            .unwrap_or_default();
        gettext(locale, "Search messages with {}").replace("{}", &title)
    } else if rows.is_empty() && !app.chat_search_pending {
        format!(
            "{}\n{}",
            gettext(locale, "No messages found"),
            gettext(locale, "Try another word or pick a different day.")
        )
    } else {
        String::new()
    };
    let footer = app.chat_search_truncated.then(|| {
        gettext(
            locale,
            "Only the newest {} matches are listed. Narrow the search or pick a day.",
        )
        .replace("{}", &rows.len().to_string())
    });
    json!({
        "revision": revision.to_string(),
        "title": gettext(locale, "Search messages"),
        "panel":app.palette.panel.to_srgba_unmultiplied(),
        "ink":app.palette.text.to_srgba_unmultiplied(),
        "secondary":app.palette.secondary.to_srgba_unmultiplied(),
        "surface":app.palette.surface.to_srgba_unmultiplied(),
        "accent":app.palette.accent.to_srgba_unmultiplied(),
        "query":app.chat_search,
        "placeholder":gettext(locale,"Search"),
        "clearQuery":gettext(locale,"Clear search"),
        "subject":subject(app).to_string(),
        "close": gettext(locale, "Close search"),
        "filter": gettext(locale, "Filter by date"),
        "clear": gettext(locale, "Clear the day filter"),
        "day": app.chat_search_day.map(|day| util::short_date(locale, day)),
        "calendar": app.chat_search_calendar.then(|| calendar(app)),
        "hint": hint,
        "loading": !blank && rows.is_empty() && app.chat_search_pending,
        "footer": footer,
        "rows": rows,
        "selection": app.chat_search_selected
    })
}

unsafe extern "C" {
    fn fs_chat_results(
        host: *mut std::ffi::c_void,
        ppp: f32,
        rect: *const f32,
        clip: *const f32,
        data: *const u8,
        len: usize,
        wake: extern "C" fn(),
        edit: extern "C" fn(*const u8, usize, i32),
        focus: bool,
    ) -> i32;
}

pub fn sync(app: &mut App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let place = PLACE.take();
    let Some(view) = host.view() else { return };
    let mut page = place.filter(|p| {
        app.accounts.get(app.active).is_some()
            && !popup
            && !app.app_lock.is_locked()
            && !app.media_overlay_up()
            && !app.call_screen_up()
            && app.dialog.is_none()
            && !app.dropping
            && app.chat_search_visible()
            && subject(app) == p.subject
    });
    let mut focus = false;
    if let Some(placement) = page.as_mut() {
        placement.revision = revision(app);
        crate::macos::chat_search::mount(app);
        focus = std::mem::take(&mut app.focus_chat_search);
    } else {
        crate::macos::chat_search::close();
        CLICK.set(None);
        if !MOUNTED.get() {
            return;
        }
    }
    MOUNTED.set(page.is_some());
    let bytes = page
        .as_ref()
        .and_then(|p| serde_json::to_vec(&snapshot(app, p.revision)).ok())
        .unwrap_or_default();
    let rect = page.as_ref().map_or([0.; 4], |p| p.rect);
    let clip = page.as_ref().map_or([0.; 4], |p| p.clip);
    // SAFETY: Swift copies borrowed data before returning. Only the static wake
    // callback outlives the call. Handle clicks during the next inspector layout.
    let code = unsafe {
        fs_chat_results(
            view,
            ppp,
            rect.as_ptr(),
            clip.as_ptr(),
            bytes.as_ptr(),
            bytes.len(),
            crate::macos::wake_process,
            crate::macos::chat_search::notify,
            focus,
        )
    };
    if code > 0
        && let Some(p) = page
    {
        CLICK.set(Some((p.revision, code)));
        crate::macos::wake_process();
    }
}

fn month_step(month: Date, direction: i32) -> Date {
    let (year, number) = if direction < 0 {
        if month.month() == 1 {
            (month.year() - 1, 12)
        } else {
            (month.year(), month.month() - 1)
        }
    } else if month.month() == 12 {
        (month.year() + 1, 1)
    } else {
        (month.year(), month.month() + 1)
    };
    Date::new(year, number, 1).unwrap_or(month)
}

/// The part of `line` a one-line preview shows, and where `query` sits in
/// it. A match deep in a long line keeps a little context before it behind
/// an ellipsis, so it is not cut off at the end.
fn snippet(line: &str, query: &str) -> (String, Option<Range<usize>>) {
    let Some(found) = find_ignoring_case(line, query) else {
        return (line.to_owned(), None);
    };
    let before = line[..found.start].chars().count();
    if before <= LEAD {
        return (line.to_owned(), Some(found));
    }
    // Start at a word within the lead when there is one.
    let skip = before - LEAD;
    let mut start = line
        .char_indices()
        .nth(skip)
        .map_or(found.start, |(index, _)| index);
    if let Some(space) = line[start..found.start].find(char::is_whitespace) {
        start += space;
    }
    let kept = line[start..].trim_start();
    let start = line.len() - kept.len();
    let ellipsis = '…'.len_utf8();
    let found = found.start - start + ellipsis..found.end - start + ellipsis;
    (format!("…{kept}"), Some(found))
}

/// Where `needle` first appears in `text`, ignoring case and accents as
/// `util::search_key` does, as a byte range of `text`. Folding can change a
/// letter's length, so `text` is folded once, letter by letter, remembering
/// where each folded byte came from: ß compares as ss, so "WEISS" finds
/// "Weiß", and "voce" finds "Você". Accents written as separate marks stay
/// inside the range.
fn find_ignoring_case(text: &str, needle: &str) -> Option<Range<usize>> {
    // Trimmed after folding too: a query that starts with a lone accent folds
    // to one that starts with a space, which would start the match on it.
    let needle = crate::util::search_key(needle.trim());
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }
    let mut folded = String::with_capacity(text.len());
    // For each byte of `folded`, where its letter starts in `text`.
    let mut origin = Vec::with_capacity(text.len());
    for (at, letter) in text.char_indices() {
        if letter.is_ascii() {
            folded.push(letter.to_ascii_lowercase());
        } else {
            folded.push_str(&crate::util::search_key(letter.encode_utf8(&mut [0; 4])));
        }
        origin.resize(folded.len(), at);
    }
    // A match can begin or end inside a letter that folds to several, such as
    // the second s of a ß: "se" in "Straße", "weis" in "Weiß".
    let found = folded.find(needle)?;
    let after = found + needle.len();
    let last = origin[after - 1];
    let last_end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    // Letters that fold to nothing, such as separate marks, belong to the
    // letter before them, so the range runs to the next letter that does not.
    let end = origin[after..]
        .iter()
        .copied()
        .find(|&next| next >= last_end)
        .unwrap_or(text.len());
    Some(origin[found]..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_rejects_a_stale_click_and_clears_an_already_selected_day() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let day = Date::new(2024, 2, 29).unwrap();
        app.chat_search_day = Some(day);
        command(&mut app, 4, false);
        assert_eq!(calendar(&app)["days"][28]["selected"], true);

        CLICK.set(Some((revision(&app), 129)));
        app.chat_search = "another query".into();
        let before = app.actions.len();
        prepare(&mut app, [0.; 4], [0.; 4], false, [false; 3]);
        command(&mut app, 130, false);
        assert_eq!(app.actions.len(), before);
        command(&mut app, 129, false);
        assert!(matches!(
            app.actions.last(),
            Some(Action::SetChatSearchDay(None))
        ));
    }

    #[test]
    fn months_step_across_the_year_boundary() {
        let december = Date::new(2026, 12, 1).expect("a date");
        assert_eq!(month_step(december, 1).month(), 1);
        assert_eq!(month_step(december, 1).year(), 2027);
        let january = Date::new(2026, 1, 1).expect("a date");
        assert_eq!(month_step(january, -1).month(), 12);
        assert_eq!(month_step(january, -1).year(), 2025);
    }

    #[test]
    fn a_match_is_found_whatever_its_case_and_letters() {
        assert_eq!(find_ignoring_case("The Engine room", "engine"), Some(4..10));
        assert_eq!(find_ignoring_case("ÜBER alles", "über"), Some(0..5));
        assert_eq!(find_ignoring_case("Herr Weiß", "WEISS"), Some(5..10));
        assert_eq!(find_ignoring_case("Weiß", "weis"), Some(0..5));
        assert_eq!(find_ignoring_case("Straße", "se"), Some(4..7));
        assert_eq!(find_ignoring_case("STRASSE", "straße"), Some(0..7));
        // "İ" lowercases to two characters; the range still covers the
        // original letter.
        assert_eq!(find_ignoring_case("İstanbul", "i\u{307}s"), Some(0..3));
        assert_eq!(find_ignoring_case("مرحبا بالعالم", "بالعالم"), Some(11..25));
        assert_eq!(find_ignoring_case("nothing here", "engine"), None);
        assert_eq!(find_ignoring_case("anything", "  "), None);
    }

    #[test]
    fn a_match_is_found_whatever_its_accents() {
        assert_eq!(find_ignoring_case("Você vem?", "voce"), Some(0..5));
        assert_eq!(find_ignoring_case("na AÇÃO de hoje", "acao"), Some(3..9));
        assert_eq!(find_ignoring_case("um cafe", "café"), Some(3..7));
        // An accent written as its own mark stays with its letter.
        assert_eq!(find_ignoring_case("Cafe\u{301} aberto", "cafe"), Some(0..6));
        assert_eq!(find_ignoring_case("Ñandú", "nandu"), Some(0..7));
        // A lone accent finds nothing rather than every letter.
        assert_eq!(find_ignoring_case("Você", "\u{301}"), None);
        // A query that starts with one does not start the match on a space.
        assert_eq!(
            find_ignoring_case("The Engine room", "\u{301} engine"),
            Some(4..10)
        );
    }

    #[test]
    fn a_query_starting_with_a_lone_accent_previews_like_one_without() {
        let line = "We talked for a very long time about everything before the engine failed";
        assert_eq!(snippet(line, "\u{301} engine"), snippet(line, "engine"));
    }

    #[test]
    fn a_match_deep_in_a_long_line_keeps_a_little_context() {
        let line = "We talked for a very long time about everything before the engine failed";
        let (shown, found) = snippet(line, "engine");
        let found = found.expect("a match");
        assert!(shown.starts_with('…'), "{shown}");
        assert_eq!(&shown[found.clone()], "engine");
        let lead = shown[..found.start].chars().count();
        assert!(lead <= LEAD + 1, "{lead} characters before the match");
        assert_eq!(shown, "…before the engine failed", "from a word");
        // A match near the start shows the line as it is.
        assert_eq!(
            snippet("The engine failed", "engine"),
            ("The engine failed".to_owned(), Some(4..10))
        );
        // Emoji and right-to-left text keep their characters whole.
        let (shown, found) = snippet("🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉 party 🎉", "party");
        assert_eq!(&shown[found.expect("a match")], "party");
        let (shown, found) = snippet("שלום לכולם, היום נדבר הרבה מאוד על המנוע החדש", "המנוע");
        assert_eq!(&shown[found.expect("a match")], "המנוע");
    }
}
