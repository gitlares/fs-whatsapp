//! Picker layout, search and actions. AppKit owns the live panel and its scroll view.
use super::conversation;
use crate::{
    app::App,
    emoji,
    i18n::gettext,
    macos::emoji_panel::{self as native, Event, Move},
    model::{Action, Dialog, PickerTab, StickerPack, StickerShelf},
};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const WIDTH: f32 = 420.;
const HEIGHT: f32 = 400.;

const FRAME_INSET: f32 = 11.;
const CELL: f32 = 40.;
const COLUMNS: usize = 10;

thread_local! {
    static PANEL: RefCell<Option<[f32;4]>> = const { RefCell::new(None) };
    static PLAY: RefCell<Option<(native::Target,crate::animation::Playback,u64)>> = const { RefCell::new(None) };
}

#[cfg(any(test, feature = "demo"))]
pub(crate) fn bounds() -> Option<[f32; 4]> {
    PANEL.with_borrow(|r| *r)
}

#[cfg(test)]
pub(crate) fn resident(seed: Option<&Path>) -> usize {
    PLAY.with_borrow_mut(|p| p.as_mut().map_or(0, |(_, player, _)| player.resident(seed)))
}

pub(crate) fn with_playback(f: impl FnOnce(&crate::animation::Playback)) {
    PLAY.with_borrow(|p| {
        if let Some((_, player, _)) = p {
            f(player)
        }
    });
}

fn composer_picker_rect([left, top, right, _]: [f32; 4], x: f32, composer_top: f32) -> [f32; 4] {
    let w = WIDTH + FRAME_INSET * 2.;
    let x = x.clamp(left + 8., (right - w - 8.).max(left + 8.));
    let bottom = composer_top - 10.;
    let h = (bottom - top - 8.).clamp(0., HEIGHT + FRAME_INSET * 2.);
    [x, bottom - h, w, h]
}
fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}
fn place_picker(
    [left, top, right, bottom]: [f32; 4],
    anchor: Option<[f32; 4]>,
    w: f32,
    h: f32,
) -> [f32; 2] {
    let clamp = |p: f32, lo: f32, hi: f32| p.clamp(lo + 8., (hi - 8.).max(lo + 8.));
    let (x, y) = if let Some([x, y, _, b]) = anchor {
        (
            x,
            if y - h - 10. >= top + 8. {
                y - h - 10.
            } else {
                b + 10.
            },
        )
    } else {
        ((left + right - w) / 2., (top + bottom - h) / 2.)
    };
    [clamp(x, left, right - w), clamp(y, top, bottom - h)]
}

pub fn show(
    app: &mut App,
    screen: [f32; 4],
    composer_top: Option<f32>,
    blocked: bool,
    pressed: Option<[f32; 2]>,
) {
    let reacting = app.reaction_target.is_some();
    let tab = if reacting {
        Some(PickerTab::Emoji)
    } else {
        app.picker
    };
    if tab == Some(PickerTab::Emoji) && !reacting {
        if app.picker_recent.is_none() {
            app.picker_recent = Some(app.settings.recent_emoji.clone());
        }
    } else {
        app.picker_recent = None;
    }
    let covered = app.dialog.is_some()
        || app.app_lock.is_locked()
        || (blocked && !(reacting && app.reaction_beside_menu))
        || app.media_overlay_up();
    if covered || !matches!(tab, Some(PickerTab::Gifs | PickerTab::Stickers)) {
        PLAY.take();
    }
    let Some(tab) = tab else {
        PANEL.take();
        native::withdraw();
        return;
    };
    let (rect, anchor, summary) = if let Some((chat, id)) = &app.reaction_target {
        let anchor = app.reaction_anchor;
        let width = anchor.map_or(WIDTH, |a| (screen[2] - a[2] - 32.).clamp(260., WIDTH)) + 20.;
        let height = HEIGHT + 20.;
        let [x, y] = if let Some(a) = anchor
            && a[2] + width + 16. <= screen[2]
        {
            [
                a[2] + 8.,
                a[1].clamp(
                    screen[1] + 8.,
                    (screen[3] - height - 8.).max(screen[1] + 8.),
                ),
            ]
        } else {
            place_picker(screen, anchor, width, height)
        };
        let Some(message) = app.conversations.get(chat).and_then(|c| c.message(id)) else {
            app.actions.push(Action::ClosePicker);
            return;
        };
        let summary: String = message
            .content
            .summary_in(app.locale)
            .chars()
            .take(180)
            .collect();
        (
            [x, y, width, height],
            anchor.map(|[l, t, r, b]| [l, t, r - l, b - t]),
            Some(format!("{}: {summary}", app.display_name(&message.sender))),
        )
    } else {
        let Some(a) = app.picker_anchor else { return };
        (
            composer_picker_rect(
                screen,
                a.left(),
                composer_top.unwrap_or(a.top()).min(a.top()),
            ),
            Some([a.left(), a.top(), a.width(), a.height()]),
            None,
        )
    };
    PANEL.set(Some(rect));
    if covered {
        native::withdraw();
        return;
    }
    if let Some(pos) = pressed {
        if !contains(rect, pos) && !anchor.is_some_and(|a| contains(a, pos)) {
            app.actions.push(Action::ClosePicker);
            return;
        }
        #[cfg(any(test, feature = "demo"))]
        if contains(rect, pos) {
            fixture_press(app, tab, rect, pos);
        }
    }
    if tab == PickerTab::Emoji {
        native_emoji(app, rect, summary)
    } else {
        media(app, rect, tab)
    }
}

#[cfg(any(test, feature = "demo"))]
fn fixture_press(app: &mut App, tab: PickerTab, [x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) {
    let (x, y) = (px - x, py - y);
    if (10. ..48.).contains(&y) && app.reaction_target.is_none() {
        app.picker_focus = true;
    } else if y >= h - 45. && app.reaction_target.is_none() {
        native::fixture_event(Event::Tab(
            ((x - w / 2. + 114.) / 76.).clamp(0., 2.) as usize
        ));
    } else if tab == PickerTab::Stickers && (50. ..88.).contains(&y) {
        native::fixture_event(Event::Media(9, String::new(), ((x - 10.) / 36.) as usize));
    } else if tab == PickerTab::Stickers && y >= 88. {
        native::fixture_event(Event::Media(8, String::new(), ((x - 10.) / 84.) as usize));
    } else if tab == PickerTab::Gifs && y >= h - 70. && app.gif_next_offset.is_some() {
        native::fixture_event(Event::Media(15, String::new(), 0));
    } else if tab == PickerTab::Gifs && y >= 50. {
        native::fixture_event(Event::Media(8, String::new(), ((x - 10.) / 140.) as usize));
    }
}
enum Row {
    Header(&'static str),
    Emoji {
        first: usize,
        values: Vec<&'static str>,
    },
}

/// Both the composer and reactions use one AppKit panel. A reaction
/// replaces the tab switch with a heading and a message summary.
fn native_emoji(app: &mut App, rect: [f32; 4], summary: Option<String>) {
    let reacting = summary.is_some();
    let recent_label = if reacting {
        "Frequently Used"
    } else {
        "Recent"
    };
    let columns = if reacting {
        ((rect[2] - 2.0 * FRAME_INSET - 6.0) / CELL)
            .floor()
            .max(1.0) as usize
    } else {
        COLUMNS
    };
    let target = native::Target {
        tab: 0,
        revision: 0,
        account: app.account().id.clone(),
        chat: app
            .reaction_target
            .as_ref()
            .map(|(chat, _)| chat.clone())
            .or_else(|| app.open_chat.clone()),
        message: app.reaction_target.as_ref().map(|(_, id)| id.clone()),
    };
    let palette = app.palette;
    let locale = app.locale;
    let newly_opened = app.picker_focus;
    let events = native::take_events(&target);
    let mut query_changed = false;
    for event in &events {
        match event {
            Event::Query(query) if *query != app.picker_search => {
                app.picker_search = query.clone();
                app.emoji_selected = 0;
                query_changed = true;
            }
            Event::Jump(label) => {
                app.picker_search.clear();
                app.emoji_selected = 0;
                app.emoji_jump = category_entries(true, recent_label)
                    .map(|(_, _, key)| key)
                    .find(|key| key == label);
            }
            Event::Tab(index) if !reacting => {
                let tab = [PickerTab::Emoji, PickerTab::Gifs, PickerTab::Stickers]
                    .get(*index)
                    .copied();
                if let Some(tab) = tab.filter(|tab| Some(*tab) != app.picker) {
                    app.actions.push(Action::TogglePicker(tab));
                }
            }
            _ => {}
        }
    }
    let frequent: Vec<_>;
    let recent = if reacting {
        frequent = app
            .settings
            .reaction_emoji
            .iter()
            .map(|(e, _)| e.clone())
            .collect();
        &frequent
    } else {
        app.picker_recent
            .as_ref()
            .unwrap_or(&app.settings.recent_emoji)
    };
    let rows = rows_for(&app.picker_search, recent, columns, recent_label);
    let has_recent = header_row(&rows, recent_label).is_some()
        || (!app.picker_search.trim().is_empty()
            && recent
                .iter()
                .any(|emoji| emoji::lookup_pickable(emoji).is_some()));
    // Look up only actual selections rather than duplicating every cell.
    let count = rows
        .iter()
        .rev()
        .find_map(|row| match row {
            Row::Emoji { first, values } => Some(*first + values.len()),
            Row::Header(_) => None,
        })
        .unwrap_or(0);
    let cell = |index: usize| {
        rows.iter().find_map(|row| match row {
            Row::Emoji { first, values } => values.get(index.checked_sub(*first)?).copied(),
            Row::Header(_) => None,
        })
    };
    let mut choice = None;
    let mut movement = false;
    for event in &events {
        match event {
            Event::Key(Move::Enter) => {
                choice = cell(app.emoji_selected);
                break;
            }
            Event::Key(Move::Escape) => {
                app.actions.push(Action::ClosePicker);
                return;
            }
            Event::Key(key) => {
                app.emoji_selected = move_emoji_selection(app.emoji_selected, count, columns, *key);
                movement = true;
            }
            Event::Pick(emoji, index) => {
                if let Some(value) = cell(*index).filter(|value| *value == emoji.as_str()) {
                    app.emoji_selected = *index;
                    choice = Some(value);
                    break;
                }
            }
            _ => {}
        }
    }
    if let Some(emoji) = choice {
        if let Some((chat, message)) = &app.reaction_target {
            let Some(row) = app.conversations.get(chat).and_then(|c| c.message(message)) else {
                app.actions.push(Action::ClosePicker);
                return;
            };
            let action = Action::React {
                chat: chat.clone(),
                message: message.clone(),
                emoji: conversation::reaction_choice(conversation::own_reaction(row), emoji),
            };
            app.actions.push(action);
            return;
        }
        app.actions.push(Action::InsertEmoji(emoji.to_owned()));
    }
    app.emoji_selected = app.emoji_selected.min(count.saturating_sub(1));
    // The grid's scroll: a category's jump, a new query, or the selection's row.
    let grid_height = (rect[3] - FRAME_INSET * 2.0 - 44.0 - 40.0 - 34.0 - 6.0).max(0.0);
    let offset = native::offset();
    let jump = resolve_jump(app.emoji_jump.take(), &rows);
    let scroll_target = if let Some(row) = jump.and_then(|label| header_row(&rows, label)) {
        Some(row as f32 * CELL)
    } else if newly_opened || query_changed {
        Some(0.0)
    } else if movement
        && let Some(row) = rows.iter().position(|row| match row {
            Row::Header(_) => false,
            Row::Emoji { first, values } => {
                (*first..*first + values.len()).contains(&app.emoji_selected)
            }
        })
    {
        let top = row as f32 * CELL;
        let bottom = top + CELL;
        Some(if top < offset {
            top
        } else if bottom > offset + grid_height {
            bottom - grid_height
        } else {
            offset
        })
    } else {
        None
    };
    let categories: Vec<_> = category_entries(has_recent, recent_label).collect();
    let visible = visible_label_at(&rows, offset, &app.picker_search);
    let current = visible
        .filter(|label| categories.iter().any(|&(_, _, tab)| tab == *label))
        .or_else(|| {
            app.picker_search
                .is_empty()
                .then(|| categories.first().map(|&(_, _, label)| label))
                .flatten()
        });
    let current = current
        .and_then(|label| categories.iter().position(|&(_, _, tab)| tab == label))
        .map_or(-1, |index| index as i64);
    let hint = gettext(locale, "Search emoji").into_owned();
    // The search field keeps the keyboard it has, and takes it as the picker
    // opens, until the composer asks for it back.
    let focus = (app.picker_focus || native::searching()) && !app.focus_composer;
    app.picker_focus = false;
    native::submit(native::Frame {
        target,
        columns,
        reaction: summary.map(|summary| native::Reaction {
            title: gettext(locale, "React to message").into_owned(),
            summary,
            close: gettext(locale, "Close reactions").into_owned(),
        }),
        rect,
        media: String::new(),
        pictures: vec![],
        hidden: false,
        focus,
        offset: scroll_target,
        rows: rows
            .iter()
            .map(|row| match row {
                Row::Header(label) => native::Row {
                    header: true,
                    text: section_name(locale, label).into_owned(),
                    first: 0,
                },
                Row::Emoji { first, values } => native::Row {
                    header: false,
                    text: values.join(&native::SEPARATOR.to_string()),
                    first: *first as i64,
                },
            })
            .collect(),
        selected: app.emoji_selected as i64,
        query: app.picker_search.clone(),
        label: hint.clone(),
        hint,
        categories: categories
            .iter()
            .map(|&(_, glyph, label)| native::Category {
                glyph: glyph.to_owned(),
                tip: section_name(locale, label).into_owned(),
                key: label.to_owned(),
            })
            .collect(),
        category: current,
        tabs: [
            gettext(locale, "Emoji").into_owned(),
            gettext(locale, "GIF").into_owned(),
            gettext(locale, "Stickers").into_owned(),
        ],
        tab: 0,
        text: palette.text.to_srgba_unmultiplied(),
        secondary: palette.secondary.to_srgba_unmultiplied(),
        accent: palette.accent.to_srgba_unmultiplied(),
    });
}

/// The heading the grid has scrolled to, as `emoji_grid` reads it off its rows.
fn visible_label_at(rows: &[Row], offset: f32, query: &str) -> Option<&'static str> {
    if !query.trim().is_empty() {
        return None;
    }
    let index = (offset / CELL).floor().max(0.0) as usize;
    rows.iter()
        .take(index.saturating_add(1).min(rows.len()))
        .rev()
        .find_map(|row| match row {
            Row::Header(label) => Some(*label),
            Row::Emoji { .. } => None,
        })
}

fn group_name(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys & Emotion",
        emojis::Group::PeopleAndBody => "People & Body",
        emojis::Group::AnimalsAndNature => "Animals & Nature",
        emojis::Group::FoodAndDrink => "Food & Drink",
        emojis::Group::TravelAndPlaces => "Travel & Places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

/// What an emoji grid's sections are called in the reader's language. The
/// grid, its tabs, the scroll memory and the keyboard all name a section by
/// its English words, which never change under them; this is where each is
/// said, once for the heading and once for a tab's tooltip.
fn section_name(locale: crate::i18n::Locale, name: &'static str) -> std::borrow::Cow<'static, str> {
    use crate::i18n::gettext;
    match name {
        "Recent" => gettext(locale, "Recent"),
        "Frequently Used" => gettext(locale, "Frequently Used"),
        "Nothing matches" => gettext(locale, "Nothing matches"),
        "Smileys & Emotion" => gettext(locale, "Smileys & Emotion"),
        "People & Body" => gettext(locale, "People & Body"),
        "Animals & Nature" => gettext(locale, "Animals & Nature"),
        "Food & Drink" => gettext(locale, "Food & Drink"),
        "Travel & Places" => gettext(locale, "Travel & Places"),
        "Activities" => gettext(locale, "Activities"),
        "Objects" => gettext(locale, "Objects"),
        "Symbols" => gettext(locale, "Symbols"),
        "Flags" => gettext(locale, "Flags"),
        other => other.into(),
    }
}

fn usable_recent(recent: &[String]) -> Vec<&'static str> {
    recent
        .iter()
        .filter_map(|emoji| emoji::lookup_pickable(emoji).map(|emoji| emoji.as_str()))
        .collect()
}

/// About as many emoji as an opening picker shows: ten columns of eight
/// rows, with a row to spare.
#[cfg(test)]
const FIRST_PAGE: usize = 90;

/// Reuse the exact rows the fallback grid will draw. Native panels
/// never need to allocate these textures.
#[cfg(test)]
fn first_page(rows: &[Row]) -> impl Iterator<Item = &'static str> + '_ {
    let cells = rows.iter().flat_map(|row| match row {
        Row::Header(_) => [].iter().copied(),
        Row::Emoji { values, .. } => values.iter().copied(),
    });
    CATEGORIES
        .iter()
        .map(|(_, icon, _)| *icon)
        .chain(cells.take(FIRST_PAGE))
}

/// An emoji's English search keywords from Unicode CLDR, lower case and
/// separated by " | ", or nothing for an emoji CLDR does not annotate.
/// `scripts/update-emoji-keywords.py` regenerates the data.
fn keywords(emoji: &emojis::Emoji) -> &'static str {
    static KEYWORDS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        // The data names each emoji without its presentation selectors.
        let by_plain: HashMap<&str, &str> = include_str!("../../assets/emoji/keywords-en.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        emojis::iter()
            .filter_map(|emoji| {
                let plain = crate::sticker_search::plain(emoji.as_str());
                Some((emoji.as_str(), *by_plain.get(plain.as_str())?))
            })
            .collect()
    });
    KEYWORDS.get(emoji.as_str()).copied().unwrap_or_default()
}

fn rows_for(
    query: &str,
    recent: &[String],
    columns: usize,
    recent_label: &'static str,
) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut next = 0;
    let mut chunk = |rows: &mut Vec<Row>, list: Vec<&'static str>| {
        for part in list.chunks(columns) {
            let first = next;
            next += part.len();
            rows.push(Row::Emoji {
                first,
                values: part.to_vec(),
            });
        }
    };
    if !query.is_empty() {
        // Every word of the query must be in the name, a shortcode or a
        // keyword: CLDR lists the words of a phrase as separate keywords.
        let mut found: Vec<(bool, &'static str)> = emoji::catalogue()
            .filter_map(|emoji| {
                let name = emoji.name().to_lowercase();
                let named = |word: &str| {
                    name.contains(word)
                        || emoji
                            .shortcodes()
                            .any(|code| code.to_lowercase().contains(word))
                };
                let keywords = keywords(emoji);
                let mut words = query.split_whitespace();
                let by_name = words.clone().all(named);
                let found = by_name || words.all(|word| named(word) || keywords.contains(word));
                found.then_some((by_name, emoji.as_str()))
            })
            .collect();
        // Matches by name stay first, in the order they had before keywords.
        found.sort_by_key(|(by_name, _)| !by_name);
        let found: Vec<&'static str> = found.into_iter().map(|(_, emoji)| emoji).collect();
        if found.is_empty() {
            rows.push(Row::Header("Nothing matches"));
        } else {
            chunk(&mut rows, found);
        }
        return rows;
    }
    let recent = usable_recent(recent);
    if !recent.is_empty() {
        rows.push(Row::Header(recent_label));
        chunk(&mut rows, recent);
    }
    for group in emojis::Group::iter() {
        rows.push(Row::Header(group_name(group)));
        chunk(
            &mut rows,
            group
                .emojis()
                .filter(|emoji| emoji::pickable(emoji))
                .map(|emoji| emoji.as_str())
                .collect(),
        );
    }
    rows
}

/// Category tabs under an emoji grid, WhatsApp-style. The first entry stands
/// for the grid's own recent section, whatever it is called there.
const CATEGORIES: &[(Option<emojis::Group>, &str, &str)] = &[
    (None, "🕒", "Frequently Used"),
    (
        Some(emojis::Group::SmileysAndEmotion),
        "😀",
        "Smileys & Emotion",
    ),
    (Some(emojis::Group::PeopleAndBody), "👋", "People & Body"),
    (
        Some(emojis::Group::AnimalsAndNature),
        "🐻",
        "Animals & Nature",
    ),
    (Some(emojis::Group::FoodAndDrink), "🍔", "Food & Drink"),
    (
        Some(emojis::Group::TravelAndPlaces),
        "🚗",
        "Travel & Places",
    ),
    (Some(emojis::Group::Activities), "⚽", "Activities"),
    (Some(emojis::Group::Objects), "💡", "Objects"),
    (Some(emojis::Group::Symbols), "🔣", "Symbols"),
    (Some(emojis::Group::Flags), "🏁", "Flags"),
];

fn category_entries(
    has_recent: bool,
    recent_label: &'static str,
) -> impl Iterator<Item = (Option<emojis::Group>, &'static str, &'static str)> {
    CATEGORIES
        .iter()
        .copied()
        .filter(move |(group, _, _)| group.is_some() || has_recent)
        .map(move |(group, glyph, label)| {
            (
                group,
                glyph,
                if group.is_none() { recent_label } else { label },
            )
        })
}

fn header_row(rows: &[Row], label: &str) -> Option<usize> {
    rows.iter().position(|row| match row {
        Row::Header(found) => *found == label,
        Row::Emoji { .. } => false,
    })
}

/// Scroll target for a category tab. A stale Recent / Frequently Used jump
/// falls back to the first Unicode group when that header is absent.
fn resolve_jump(jump: Option<&'static str>, rows: &[Row]) -> Option<&'static str> {
    let label = jump?;
    if header_row(rows, label).is_some() {
        return Some(label);
    }
    emojis::Group::iter()
        .map(group_name)
        .find(|name| header_row(rows, name).is_some())
}

fn move_emoji_selection(selected: usize, count: usize, columns: usize, key: Move) -> usize {
    if count == 0 {
        return 0;
    }
    let selected = selected.min(count - 1);
    match key {
        Move::Left => selected.saturating_sub(1),
        Move::Right => (selected + 1).min(count - 1),
        Move::Up if selected >= columns => selected - columns,
        Move::Down if selected + columns < count => selected + columns,
        _ => selected,
    }
}

fn shelf_entries(packs: &[StickerPack]) -> Vec<StickerShelf> {
    let mut shelves = vec![
        StickerShelf::Recent,
        StickerShelf::Favorites,
        StickerShelf::Received,
    ];
    shelves.extend(
        packs
            .iter()
            .map(|pack| StickerShelf::Pack(pack.dir.clone())),
    );
    shelves.push(StickerShelf::Add);
    shelves
}

fn sticker_paths(app: &App) -> Vec<PathBuf> {
    if !app.sticker_search.trim().is_empty() {
        crate::sticker_search::search(
            &crate::sticker_search::Library {
                recent: &app.stickers,
                favorites: &app.stickers_saved,
                packs: &app.sticker_packs,
                received: &app.stickers_received,
                emojis: &app.sticker_emojis,
            },
            app.sticker_search.trim(),
        )
    } else {
        match &app.sticker_shelf {
            StickerShelf::Recent => app.stickers.clone(),
            StickerShelf::Favorites => app.stickers_saved.clone(),
            StickerShelf::Received => app.stickers_received.clone(),
            StickerShelf::Pack(_) => app
                .selected_pack()
                .map(|p| p.stickers.clone())
                .unwrap_or_default(),
            StickerShelf::Add => Vec::new(),
        }
    }
}
fn media(app: &mut App, rect: [f32; 4], tab: PickerTab) {
    use std::hash::{Hash, Hasher};
    let gif = tab == PickerTab::Gifs;
    let mut paths = if gif { Vec::new() } else { sticker_paths(app) };
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    if gif {
        for item in &app.gif_results {
            item.id.hash(&mut hash);
        }
    } else {
        paths.hash(&mut hash);
        app.sticker_shelf.hash(&mut hash);
        for pack in &app.sticker_packs {
            pack.dir.hash(&mut hash);
        }
    }
    let target = native::Target {
        account: app.account().id.clone(),
        chat: app.open_chat.clone(),
        message: None,
        tab: if gif { 1 } else { 2 },
        revision: hash.finish(),
    };
    let events = native::take_events(&target);
    let mut reset = app.picker_focus;
    for event in events {
        match event {
            Event::Tab(i) => {
                if let Some(t) = [PickerTab::Emoji, PickerTab::Gifs, PickerTab::Stickers].get(i)
                    && *t != tab
                {
                    app.actions.push(Action::TogglePicker(*t));
                    return;
                }
            }
            Event::Query(q) => {
                reset = true;
                if gif {
                    app.picker_search = q
                } else {
                    app.sticker_search = q;
                    paths = sticker_paths(app)
                }
            }
            Event::Key(Move::Escape) => {
                app.actions.push(Action::ClosePicker);
                return;
            }
            Event::Key(Move::Enter) if gif => {
                let q = app.picker_search.clone();
                if q.trim() != app.gif_query.trim() || app.gif_error.is_some() {
                    let a = if q.trim() == app.gif_query.trim() && app.gif_next_offset.is_some() {
                        Action::MoreGifs
                    } else {
                        Action::SearchGifs(q)
                    };
                    app.actions.push(a);
                }
            }
            Event::Media(code, text, i) => {
                if code == 13 && gif && !text.trim().is_empty() {
                    app.settings.giphy_key = text.trim().to_owned();
                    app.actions.push(Action::SettingsChanged);
                }
                if code == 11 && !gif {
                    app.sticker_pack_name = text;
                    continue;
                }
                if code == 12 && !gif {
                    app.sticker_link = text.clone();
                    if !crate::backend::sticker_import::looks_like_signal_url(
                        app.sticker_link.trim(),
                    ) {
                        continue;
                    }
                }
                let action = match code {
                    8 if gif => app.gif_results.get(i).cloned().map(Action::SendGif),
                    13 if gif && !app.settings.giphy_key.trim().is_empty() => {
                        Some(if app.gif_next_offset.is_some() {
                            Action::MoreGifs
                        } else {
                            Action::SearchGifs(app.gif_query.clone())
                        })
                    }
                    14 if gif => Some(Action::OpenUrl("https://developers.giphy.com/".into())),
                    15 if gif => Some(Action::MoreGifs),
                    _ if gif => None,
                    9 => shelf_entries(&app.sticker_packs)
                        .get(i)
                        .cloned()
                        .map(Action::SelectStickerShelf),
                    12 | 16 if !app.sticker_link.trim().is_empty() => {
                        Some(Action::ImportStickerUrl(app.sticker_link.trim().to_owned()))
                    }
                    17 => Some(Action::OpenUrl("https://signalstickers.org/".into())),
                    18 => Some(Action::PickStickerArchive),
                    19 if !app.sticker_pack_name.trim().is_empty() => {
                        Some(Action::CreateStickerPack(
                            std::mem::take(&mut app.sticker_pack_name).trim().to_owned(),
                        ))
                    }
                    20 => Some(Action::PickStickerPicture),
                    21 => app.selected_pack().map(|p| {
                        Action::ShowDialog(Dialog::ConfirmRemoveStickerPack {
                            name: p.name.clone(),
                            dir: p.dir.clone(),
                        })
                    }),
                    22 => app
                        .selected_pack()
                        .map(|p| Action::ShareStickerPack(p.dir.clone())),
                    _ if !reset => {
                        paths
                            .get(i)
                            .filter(|p| !is_lottie(p))
                            .and_then(|p| match code {
                                8 => Some(Action::SendSticker(p.clone())),
                                23 => Some(Action::SaveSticker(p.clone())),
                                24 => Some(Action::ForgetSticker(p.clone())),
                                25 => Some(Action::RemoveRecentSticker(p.clone())),
                                26 => {
                                    let pack = app
                                        .sticker_packs
                                        .get(text.parse::<usize>().ok()?)
                                        .filter(|p| p.local)?;
                                    Some(Action::SetStickerPack {
                                        pack: pack.dir.clone(),
                                        sticker: p.clone(),
                                        member: !pack_holds(pack, &content_hash(p)?),
                                    })
                                }
                                _ => None,
                            })
                    }
                    _ => None,
                };
                if let Some(action) = action {
                    if code == 9 {
                        app.sticker_search.clear();
                    }
                    app.actions.push(action);
                    if matches!(code, 8 | 9 | 21 | 22) {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    let locale = app.locale;
    let tr = |name: &'static str| gettext(locale, name).into_owned();
    let columns = if gif { 3 } else { 5 };
    let n = if gif {
        app.gif_results.len()
    } else {
        paths.len()
    };
    let shelves: Vec<_> = if gif {
        vec![]
    } else {
        shelf_entries(&app.sticker_packs)
    };
    let selected = shelves.iter().position(|s| s == &app.sticker_shelf);
    let search = !app.sticker_search.trim().is_empty();
    let pack = app.selected_pack().filter(|_| !gif && !search);
    let add = !gif && !search && app.sticker_shelf == StickerShelf::Add;
    let labels: Vec<_> = shelves
        .iter()
        .map(|s| match s {
            StickerShelf::Recent => tr("Recent"),
            StickerShelf::Favorites => tr("Favorites"),
            StickerShelf::Received => tr("Received"),
            StickerShelf::Add => tr("Add stickers"),
            StickerShelf::Pack(dir) => app
                .sticker_packs
                .iter()
                .find(|p| p.dir == *dir)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
        })
        .collect();
    let bad = gif
        && (app.settings.effective_giphy_key().is_none()
            || app.gif_error.as_ref().is_some_and(|e| e.bad_key));
    let status = if gif {
        if app.gif_pending {
            tr("Searching…")
        } else if let Some(e) = &app.gif_error {
            e.message.clone()
        } else if n == 0 {
            tr("Search for a GIF or browse trending results.")
        } else {
            String::new()
        }
    } else if add && app.sticker_import_pending {
        tr("Importing the pack…")
    } else if n > 0 || add {
        String::new()
    } else if search {
        tr("No stickers match your search.")
    } else {
        match app.sticker_shelf {
            StickerShelf::Recent if app.stickers_pending => tr("Loading your stickers…"),
            StickerShelf::Recent => tr("Stickers you send appear here."),
            StickerShelf::Favorites => tr(
                "Right-click any sticker to add it to your favorites. They stay in sync with your phone.",
            ),
            StickerShelf::Received => tr("Stickers people send you appear here."),
            _ => tr("Nothing here yet. Right-click any sticker to add it to this pack."),
        }
    };
    let more = if gif && !app.gif_pending && app.gif_next_offset.is_some() {
        if app.gif_error.is_some() {
            tr("Retry")
        } else {
            tr("Load more")
        }
    } else {
        String::new()
    };
    let mut spec = json!({"count":n,"status":status,"shelves":labels,"selected":selected,"pack":pack.map(|p|p.name.as_str()),"add":add,"key":bad,"more":more,
 "favorite":!search&&app.sticker_shelf==StickerShelf::Favorites,"recent":!search&&app.sticker_shelf==StickerShelf::Recent,
 "actions":[tr("Remove this pack"),tr("Send this pack to the chat"),tr("Add to favorites"),tr("Remove from favorites"),tr("Remove from recents")],
 "local":app.sticker_packs.iter().enumerate().filter(|(_,p)|p.local).map(|(i,p)|(i,&p.name)).collect::<Vec<_>>()});
    if add {
        spec["form"] = json!([
            tr("Import a pack"),
            tr("Paste a signal.art link"),
            tr("Find packs"),
            tr("Open file"),
            tr("Make your own"),
            tr("New pack…"),
            tr("Create pack"),
            tr("Make a sticker from a picture…"),
            app.sticker_link,
            app.sticker_pack_name
        ]);
    }
    let (first, end, hover) = native::viewport();
    let waker = app.process_waker();
    let mut pictures = Vec::new();
    let mut menus = std::collections::BTreeMap::new();
    let mut actions = Vec::new();
    PLAY.with_borrow_mut(|state| {
        if state.as_ref().is_none_or(|(last, _, _)| {
            last.account != target.account || last.chat != target.chat || last.tab != target.tab
        }) {
            *state = Some((target.clone(), Default::default(), 0));
        }
        let (_, player, pass) = state.as_mut().unwrap();
        *pass = pass.wrapping_add(1);
        for i in first..end.min(n) {
            let mut animate = app.window_focused && (gif || hover == Some(i));
            let path = if gif {
                let item = &app.gif_results[i];
                if !app.gif_pending
                    && item.animated.is_none()
                    && !app.gif_requested.contains(&item.id)
                    && let Some((url, extension)) = &item.animated_source
                {
                    actions.push(Action::FetchGifAnimation {
                        id: item.id.clone(),
                        url: url.clone(),
                        extension: extension.clone(),
                    });
                }
                item.animated.as_ref().or(item.still.as_ref())
            } else {
                let Some(p) = paths.get(i) else { continue };
                animate &= moves(p);
                if is_lottie(p) {
                    menus.insert(i, json!(false));
                } else if app.sticker_packs.iter().any(|p| p.local)
                    && let Some(hash) = content_hash(p)
                {
                    menus.insert(
                        i,
                        json!(
                            app.sticker_packs
                                .iter()
                                .enumerate()
                                .filter_map(|(j, p)| (p.local && pack_holds(p, &hash)).then_some(j))
                                .collect::<Vec<_>>()
                        ),
                    );
                }
                Some(p)
            };
            if let Some(path) = path {
                match player.frame(path, true, animate, *pass, |delay| waker.wake_after(delay)) {
                    crate::animation::Frame::Ready(pixels) => pictures.push((i, pixels)),
                    _ if gif => {
                        if let Some(still) = &app.gif_results[i].still
                            && still != path
                            && let crate::animation::Frame::Ready(pixels) =
                                player.frame(still, true, false, *pass, |delay| {
                                    waker.wake_after(delay)
                                })
                        {
                            pictures.push((i, pixels));
                        }
                    }
                    _ => {}
                }
            }
        }
    });
    spec["menus"] = json!(menus);
    let query = if gif {
        app.picker_search.clone()
    } else {
        app.sticker_search.clone()
    };
    let hint = if gif {
        tr("Search GIFs via GIPHY")
    } else {
        tr("Search by emoji, word, or pack")
    };
    let focus = (app.picker_focus || native::searching()) && !app.focus_composer;
    app.picker_focus = false;
    app.actions.extend(actions);
    native::submit(native::Frame {
        rect,
        target,
        columns,
        reaction: None,
        hidden: false,
        focus,
        offset: reset.then_some(0.),
        rows: vec![],
        selected: -1,
        query,
        hint: hint.clone(),
        label: hint,
        categories: vec![],
        category: -1,
        tabs: [tr("Emoji"), tr("GIF"), tr("Stickers")],
        tab: if gif { 1 } else { 2 },
        text: app.palette.text.to_srgba_unmultiplied(),
        secondary: app.palette.secondary.to_srgba_unmultiplied(),
        accent: app.palette.accent.to_srgba_unmultiplied(),
        media: spec.to_string(),
        pictures,
    });
}

fn is_lottie(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "was")
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl FileStamp {
    fn of(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(metadata) => FileStamp {
                len: metadata.len(),
                modified: metadata.modified().ok(),
            },
            Err(_) => FileStamp {
                len: 0,
                modified: None,
            },
        }
    }
}

/// A memoized motion probe: the animated flag plus the file stamp it was read
/// from.
#[derive(Clone, Debug, PartialEq)]
struct MotionEntry {
    animated: bool,
    stamp: FileStamp,
}

/// Caches one motion probe per sticker path, re-probing only when the file
/// changes on disk. Without this the picker opened and read every visible
/// sticker every frame, which made tiles flicker between empty and decoded
/// and, when a read failed, left tiles permanently blank.
#[derive(Clone, Default)]
struct MotionMemo(HashMap<PathBuf, MotionEntry>);

impl MotionMemo {
    /// Returns whether `path` moves, calling `probe` only when the cached
    /// result is missing or the file changed since it was last probed.
    ///
    /// A failed probe is not memoized: on Windows a sharing violation or a
    /// transient read error would otherwise be remembered as "still" and an
    /// animated sticker would stay misclassified until the file next changed.
    fn moves(&mut self, path: &Path, probe: impl FnOnce(&Path) -> Option<bool>) -> bool {
        let stamp = FileStamp::of(path);
        if let Some(entry) = self.0.get(path)
            && entry.stamp == stamp
        {
            return entry.animated;
        }
        let Some(animated) = probe(path) else {
            // Report "still" for this frame without caching the failure, so the
            // next frame retries instead of trusting a transient error.
            return false;
        };
        self.0
            .insert(path.to_path_buf(), MotionEntry { animated, stamp });
        animated
    }
}

thread_local! {
 static MOTION:RefCell<MotionMemo>=RefCell::new(MotionMemo::default());
 static HASH:RefCell<HashMap<PathBuf,(FileStamp,String)>>=RefCell::new(HashMap::new());
}
fn content_hash(path: &Path) -> Option<String> {
    HASH.with_borrow_mut(|cache| {
        let stamp = FileStamp::of(path);
        if let Some((known, h)) = cache.get(path)
            && *known == stamp
        {
            return Some(h.clone());
        }
        let h = crate::backend::sticker_store::content_hash(&std::fs::read(path).ok()?);
        if cache.len() >= 128 {
            cache.clear();
        }
        cache.insert(path.to_owned(), (stamp, h.clone()));
        Some(h)
    })
}
pub(crate) fn moves(path: &Path) -> bool {
    MOTION.with_borrow_mut(|m| {
        if m.0.len() >= 256 {
            m.0.clear();
        }
        m.moves(path, probe_motion)
    })
}
fn pack_holds(pack: &StickerPack, hash: &str) -> bool {
    pack.stickers
        .iter()
        .any(|path| path.file_stem().is_some_and(|stem| stem == hash))
}

fn probe_motion(path: &Path) -> Option<bool> {
    if path.extension().is_some_and(|extension| extension == "was") {
        return Some(true);
    }
    let mut head = [0u8; 64];
    let mut file = std::fs::File::open(path).ok()?;
    let read = std::io::Read::read(&mut file, &mut head).ok()?;
    Some(crate::animation::webp_moves(&head[..read]))
}

#[cfg(test)]
mod emoji_tests {
    use super::*;

    /// The pictures queued as a picker opens are what its first frame shows:
    /// the category tabs, then the recent emoji, then the first group.
    #[test]
    fn the_first_page_is_the_tabs_the_recent_emoji_then_the_first_group() {
        let recent = vec!["🎉".to_owned(), "not an emoji".to_owned()];
        let rows = rows_for("", &recent, COLUMNS, "Recent");
        let page: Vec<_> = first_page(&rows).collect();
        let tabs = CATEGORIES.len();
        let icons: Vec<&str> = CATEGORIES.iter().map(|(_, icon, _)| *icon).collect();
        assert_eq!(page[..tabs], icons[..]);
        assert_eq!(page[tabs], "🎉");
        assert_eq!(page[tabs + 1], "😀");
        assert_eq!(page.len(), tabs + FIRST_PAGE);
    }

    #[test]
    fn the_scrolled_heading_names_the_category_the_native_bar_lights() {
        let rows = rows_for("", &["👍".into()], COLUMNS, "Recent");
        // The first row is the Recent heading, the second its emoji.
        assert_eq!(visible_label_at(&rows, 0.0, ""), Some("Recent"));
        assert_eq!(visible_label_at(&rows, CELL, ""), Some("Recent"));
        let smileys = header_row(&rows, "Smileys & Emotion").unwrap();
        assert_eq!(
            visible_label_at(&rows, smileys as f32 * CELL, ""),
            Some("Smileys & Emotion")
        );
        // A search shows no category, and a short grid has none to read.
        assert_eq!(visible_label_at(&rows, 0.0, "crab"), None);
        assert_eq!(visible_label_at(&[], 400.0, ""), None);
    }

    #[test]
    fn the_native_grid_fits_the_column_count() {
        // Each row fits the native grid's width and cell size.
        assert_eq!(((WIDTH - 6.0) / CELL).floor() as usize, COLUMNS);
    }

    #[test]
    fn arrows_move_through_the_emoji_grid() {
        assert_eq!(move_emoji_selection(0, 25, 10, Move::Right), 1);
        assert_eq!(move_emoji_selection(1, 25, 10, Move::Down), 11);
        assert_eq!(move_emoji_selection(11, 25, 10, Move::Left), 10);
        assert_eq!(move_emoji_selection(10, 25, 10, Move::Up), 0);
        assert_eq!(move_emoji_selection(20, 25, 10, Move::Down), 20);
        assert_eq!(move_emoji_selection(24, 25, 10, Move::Right), 24);
    }

    fn found(query: &str) -> Vec<&'static str> {
        rows_for(query, &[], 8, "Recent")
            .iter()
            .filter_map(|row| match row {
                Row::Emoji { values, .. } => Some(values.as_slice()),
                Row::Header(_) => None,
            })
            .flatten()
            .copied()
            .collect()
    }

    #[test]
    fn search_finds_emoji_by_name_and_shortcode() {
        assert!(found("crab").contains(&"🦀"), "{:?}", found("crab"));
    }

    #[test]
    fn search_finds_emoji_by_keyword_after_those_it_names() {
        // Neither word is in the name or a shortcode of 😂.
        assert!(found("lol").contains(&"😂"));
        assert!(found("funny tear").contains(&"😂"));
        // 🤟 has "love" in its name; 😍, earlier in the list, only as a keyword.
        let love = found("love");
        let at = |emoji| love.iter().position(|found| *found == emoji).unwrap();
        assert!(at("🤟") < at("😍"), "{love:?}");
        assert!(found("zzzz").is_empty());
    }

    #[test]
    fn nearly_every_emoji_has_keywords() {
        let missing = emoji::catalogue()
            .filter(|emoji| keywords(emoji).is_empty())
            .count();
        assert!(missing < 20, "{missing} emoji without keywords");
    }

    #[test]
    fn empty_query_lists_recent_then_groups() {
        let rows = rows_for("", &["👍".into()], 8, "Frequently Used");
        assert!(matches!(rows.first(), Some(Row::Header("Frequently Used"))));
        assert!(
            rows.iter()
                .any(|row| matches!(row, Row::Header("Smileys & Emotion")))
        );
        assert!(rows.iter().any(|row| matches!(row, Row::Header("Flags"))));
    }

    #[test]
    fn empty_recent_omits_the_recent_header() {
        for recent in [Vec::new(), vec!["not-an-emoji".into()]] {
            let rows = rows_for("", &recent, 8, "Frequently Used");
            assert!(
                !rows.iter().any(|row| matches!(
                    row,
                    Row::Header("Frequently Used") | Row::Header("Recent")
                )),
                "{recent:?}"
            );
            assert!(
                matches!(rows.first(), Some(Row::Header("Smileys & Emotion"))),
                "{recent:?}"
            );
        }
    }

    /// Every section an emoji grid names is asked for by its own literal, so a
    /// catalog can translate it, and a language without the words keeps the
    /// English. Turkish has "Recent" in its catalog today.
    #[test]
    fn every_emoji_section_is_named_through_gettext() {
        let source = include_str!("picker.rs");
        let named = |name: &str| source.contains(&format!("gettext(locale, \"{name}\")"));
        for (_, _, label) in CATEGORIES {
            assert!(named(label), "{label:?} is not a gettext literal");
        }
        for label in ["Recent", "Nothing matches"] {
            assert!(named(label), "{label:?} is not a gettext literal");
        }
        assert_eq!(
            section_name(crate::i18n::Locale::Turkish, "Recent"),
            "Son kullanılanlar"
        );
        assert_eq!(
            section_name(crate::i18n::Locale::default(), "Flags"),
            "Flags"
        );
    }

    #[test]
    fn empty_recent_omits_the_frequently_used_tab() {
        let labels: Vec<&str> = category_entries(false, "Frequently Used")
            .map(|(_, _, label)| label)
            .collect();
        assert!(!labels.contains(&"Frequently Used"));
        assert_eq!(labels.first().copied(), Some("Smileys & Emotion"));
        let with_recent: Vec<&str> = category_entries(true, "Frequently Used")
            .map(|(_, _, label)| label)
            .collect();
        assert_eq!(with_recent.first().copied(), Some("Frequently Used"));
        assert_eq!(with_recent.len(), labels.len() + 1);
        // The composer names its recent section "Recent".
        let composer: Vec<&str> = category_entries(true, "Recent")
            .map(|(_, _, label)| label)
            .collect();
        assert_eq!(composer.first().copied(), Some("Recent"));
        assert_eq!(&composer[1..], &with_recent[1..]);
    }

    #[test]
    fn empty_recent_jump_falls_back_to_the_first_unicode_group() {
        let empty = rows_for("", &[], 8, "Frequently Used");
        assert_eq!(
            resolve_jump(Some("Frequently Used"), &empty),
            Some("Smileys & Emotion")
        );
        assert_eq!(
            resolve_jump(Some("Recent"), &rows_for("", &[], 8, "Recent")),
            Some("Smileys & Emotion")
        );
        assert_eq!(resolve_jump(Some("Flags"), &empty), Some("Flags"));
        assert_eq!(resolve_jump(None, &empty), None);
        let with_recent = rows_for("", &["👍".into()], 8, "Frequently Used");
        assert_eq!(
            resolve_jump(Some("Frequently Used"), &with_recent),
            Some("Frequently Used")
        );
    }

    #[test]
    fn picker_clears_the_whole_composer_even_when_the_draft_grows() {
        for top in [490., 390.] {
            let [x, y, w, h] = composer_picker_rect([0., 0., 600., 540.], 520., top);
            assert_eq!(y + h, top - 10.);
            assert!(y >= 8. && x + w <= 592. && h >= 350.);
        }
    }
    #[test]
    fn place_picker_keeps_the_framed_size_on_screen() {
        let [x, y] = place_picker(
            [0., 0., 500., 450.],
            Some([460., 10., 494., 44.]),
            440.,
            420.,
        );
        assert!(x >= 8. && x + 440. <= 492. && y >= 8. && y + 420. <= 442.);
    }
}
#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn sticker_motion_is_probed_once_until_the_file_changes() {
        let dir = std::env::temp_dir().join(format!("fs-whats-motion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates temporary directory");
        let path = dir.join("animated.webp");
        std::fs::write(&path, b"RIFF0000WEBPANIM").expect("writes animated header");
        let mut memo = MotionMemo::default();
        let reads = std::cell::Cell::new(0usize);
        let probe = |path: &Path| {
            reads.set(reads.get() + 1);
            probe_motion(path)
        };
        assert!(memo.moves(&path, probe), "animated header is detected");
        assert!(memo.moves(&path, probe), "the memo answers the next probe");
        assert_eq!(
            reads.get(),
            1,
            "an unchanged file must not be re-read per frame"
        );
        // A different-sized still header changes the file stamp, so the memo
        // re-probes instead of trusting a stale result.
        std::fs::write(&path, b"RIFF0000WEBPVP8X still").expect("writes a still header");
        assert!(!memo.moves(&path, probe), "a changed file is re-probed");
        assert_eq!(reads.get(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sticker_motion_is_served_from_the_picker_context() {
        let dir = std::env::temp_dir().join(format!("fs-whats-motion-ctx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates temporary directory");
        let path = dir.join("animated.webp");
        std::fs::write(&path, b"RIFF0000WEBPANIM").expect("writes animated header");

        assert!(moves(&path));
        assert!(moves(&path), "the picker memo survives frames");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_probe_is_retried_instead_of_memoized() {
        let dir =
            std::env::temp_dir().join(format!("fs-whats-motion-retry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("creates temporary directory");
        let path = dir.join("animated.webp");
        std::fs::write(&path, b"RIFF0000WEBPANIM").expect("writes animated header");
        let mut memo = MotionMemo::default();
        let reads = std::cell::Cell::new(0usize);
        // The first probe fails the way a sharing violation or a transient read
        // error does; the header is readable afterwards.
        let probe = |path: &Path| {
            reads.set(reads.get() + 1);
            if reads.get() == 1 {
                None
            } else {
                probe_motion(path)
            }
        };
        assert!(
            !memo.moves(&path, probe),
            "a failed probe reports the sticker as still for this frame"
        );
        assert!(
            memo.moves(&path, probe),
            "the failure is not memoized: the next frame re-probes and sees the animation"
        );
        assert_eq!(reads.get(), 2);
        assert!(memo.moves(&path, probe), "the successful probe is memoized");
        assert_eq!(reads.get(), 2, "a memoized success is not re-read");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    fn pack(name: &str, local: bool) -> StickerPack {
        StickerPack {
            name: name.into(),
            dir: PathBuf::from(format!("/packs/{name}")),
            stickers: Vec::new(),
            local,
        }
    }

    #[test]
    fn the_strip_holds_recent_favorites_received_every_pack_then_add() {
        let packs = vec![pack("Bom dia", true), pack("Frogs", false)];
        assert_eq!(
            shelf_entries(&packs),
            vec![
                StickerShelf::Recent,
                StickerShelf::Favorites,
                StickerShelf::Received,
                StickerShelf::Pack(PathBuf::from("/packs/Bom dia")),
                StickerShelf::Pack(PathBuf::from("/packs/Frogs")),
                StickerShelf::Add,
            ]
        );
    }

    #[test]
    fn a_local_pack_holds_a_sticker_by_its_content_hash() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("from-a-chat.webp");
        std::fs::write(&path, b"sun").expect("writes");

        let hash = content_hash(&path).expect("hashes");
        assert_eq!(hash, crate::backend::sticker_store::content_hash(b"sun"));
        let mut holder = pack("Bom dia", true);
        assert!(!pack_holds(&holder, &hash));
        holder
            .stickers
            .push(holder.dir.join(format!("{hash}.webp")));
        assert!(pack_holds(&holder, &hash));
        // A changed file is hashed again.
        std::fs::write(&path, b"moon!").expect("writes");
        assert_ne!(content_hash(&path).expect("hashes"), hash);
    }

    #[test]
    fn a_tab_opens_its_pack_and_the_pack_can_be_removed() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.sticker_packs = vec![pack("Bom dia", true), pack("Futebol", true)];
        let shelf = StickerShelf::Pack(PathBuf::from("/packs/Futebol"));
        native::fixture_event(Event::Media(9, String::new(), 4));
        media(&mut app, [0., 0., 442., 422.], PickerTab::Stickers);
        assert!(
            app.actions
                .contains(&Action::SelectStickerShelf(shelf.clone()))
        );
        app.sticker_shelf = shelf;
        native::fixture_event(Event::Media(21, String::new(), 0));
        media(&mut app, [0., 0., 442., 422.], PickerTab::Stickers);
        assert!(
            app.actions
                .contains(&Action::ShowDialog(Dialog::ConfirmRemoveStickerPack {
                    name: "Futebol".into(),
                    dir: PathBuf::from("/packs/Futebol")
                }))
        );
        native::withdraw();
    }
}
