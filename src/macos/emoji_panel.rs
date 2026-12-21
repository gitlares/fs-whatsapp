//! The emoji picker's panel as AppKit (`emoji_panel.m`): the system's Liquid
//! Glass holding a search field, the grid of emoji rows, the category bar and
//! the Emoji, GIF and Stickers switch. Rust still owns the rows, the recent
//! emoji, the selection and every action: `ui::picker` describes the panel each
//! frame as plain data and turns what comes back (a pick, typing, keys, a
//! category, a tab) into the same actions. For GIFs and stickers, AppKit
//! reports the visible range, Rust supplies the decoded frames, and AppKit
//! copies only those pixels during the call. Offline tests use the same events.
use crate::macos::WindowHost;
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

use super::chat_list::FfiStr;

#[repr(C)]
struct FfiRow {
    header: u8,
    text: FfiStr,
    first: i64,
}

#[repr(C)]
struct FfiCat {
    glyph: FfiStr,
    tip: FfiStr,
    key: FfiStr,
}

#[repr(C)]
struct Tile {
    index: usize,
    pixels: *const u32,
    w: usize,
    h: usize,
}

#[repr(C)]
struct FfiFrame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    ppp: f64,
    hidden: u8,
    focus: u8,
    set_offset: u8,
    offset: f64,
    rows: *const FfiRow,
    row_count: usize,
    selected: i64,
    query: FfiStr,
    hint: FfiStr,
    label: FfiStr,
    cats: *const FfiCat,
    cat_count: usize,
    cat_current: i64,
    tabs: [FfiStr; 3],
    tab: i64,
    text: [u8; 4],
    secondary: [u8; 4],
    accent: [u8; 4],
    columns: usize,
    reaction: u8,
    title: FfiStr,
    summary: FfiStr,
    close: FfiStr,
    media: FfiStr,
    images: *const Tile,
    count: usize,
    reset: u8,
}

#[repr(C)]
#[derive(Default)]
struct FfiState {
    offset: f64,
    exists: u8,
    searching: u8,
    first: usize,
    end: usize,
    hover: usize,
}

type Notify = extern "C" fn(i32, *const u8, usize, f64);

unsafe extern "C" {
    fn fs_emoji_panel(
        view: *mut c_void,
        frame: *const FfiFrame,
        state: *mut FfiState,
        notify: Notify,
    ) -> bool;
    fn fs_emoji_panel_remove(view: *mut c_void);
    fn fs_emoji_system_draws(text: *const u8, len: usize) -> bool;
    #[cfg(feature = "demo")]
    fn fs_emoji_panel_snapshot(
        view: *mut c_void,
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_emoji_panel_free(rgba: *mut u8);
}

/// Separates the emoji of one row in the text AppKit is handed.
pub(crate) const SEPARATOR: char = '\u{1f}';

/// One row of the grid: a heading, or up to ten emoji from index `first` on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Row {
    pub header: bool,
    /// The heading, or the row's emoji joined by [`SEPARATOR`].
    pub text: String,
    pub first: i64,
}

/// A category button: its glyph, its tooltip and the English name a jump uses.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Category {
    pub glyph: String,
    pub tip: String,
    pub key: String,
}

/// A queued pick belongs to the account, chat and message that drew it.
/// These identifiers never cross the AppKit boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub tab: u8,
    pub revision: u64,
    pub account: crate::model::AccountId,
    pub chat: Option<String>,
    pub message: Option<String>,
}

pub(crate) struct Reaction {
    pub title: String,
    pub summary: String,
    pub close: String,
}

/// What one frame asks of the panel.
pub(crate) struct Frame {
    pub media: String,
    pub pictures: Vec<(usize, std::sync::Arc<crate::model::RgbaImage>)>,
    pub target: Target,
    pub columns: usize,
    pub reaction: Option<Reaction>,
    /// The glass's outer rectangle, in logical points.
    pub rect: [f32; 4],
    pub hidden: bool,
    pub focus: bool,
    pub offset: Option<f32>,
    pub rows: Vec<Row>,
    pub selected: i64,
    pub query: String,
    pub hint: String,
    pub label: String,
    pub categories: Vec<Category>,
    pub category: i64,
    pub tabs: [String; 3],
    pub tab: i64,
    pub text: [u8; 4],
    pub secondary: [u8; 4],
    pub accent: [u8; 4],
}

/// What the panel sent back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// An emoji, and its place in the grid.
    Pick(String, usize),
    Query(String),
    Key(Move),
    Jump(String),
    Tab(usize),
    Focus(bool),
    Media(i32, String, usize),
}

/// A key the search field hands over: the grid's arrows, Enter and Escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
}

#[derive(Default)]
struct State {
    events: Vec<Event>,
    pending: Option<Frame>,
    visible: Option<Target>,
    viewport: Option<(usize, usize, Option<usize>)>,
    #[cfg(any(test, feature = "demo"))]
    fixture: Vec<Event>,
    last_hash: Option<u64>,
    exists: bool,
    offset: f32,
    host: usize,
    searching: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Where the grid is scrolled to, in points.
pub(crate) fn offset() -> f32 {
    with(|state| state.offset)
}

/// Whether the panel's search field has the keyboard.
pub(crate) fn searching() -> bool {
    with(|state| {
        #[cfg(any(test, feature = "demo"))]
        if state.host == 0 {
            return state.pending.as_ref().is_some_and(|p| p.focus);
        }
        state.searching
    })
}

#[cfg(test)]
pub(crate) fn media_spec() -> Option<serde_json::Value> {
    with(|s| serde_json::from_str(&s.pending.as_ref()?.media).ok())
}

pub(crate) fn submit(frame: Frame) {
    with(|state| state.pending = Some(frame));
}

pub(crate) fn withdraw() {
    with(|s| {
        s.pending = None;
        s.visible = None;
        s.events.clear();
        s.viewport = None;
        #[cfg(any(test, feature = "demo"))]
        s.fixture.clear();
    });
}
pub(crate) fn viewport() -> (usize, usize, Option<usize>) {
    with(|s| s.viewport.unwrap_or((0, 25, None)))
}
#[cfg(any(test, feature = "demo"))]
pub(crate) fn fixture_event(e: Event) {
    with(|s| s.fixture.push(e));
}

pub(crate) fn take_events(target: &Target) -> Vec<Event> {
    with(|state| {
        #[cfg(any(test, feature = "demo"))]
        if !state.fixture.is_empty() {
            return std::mem::take(&mut state.fixture);
        }
        if state.visible.as_ref() != Some(target) {
            state.events.clear();
            return Vec::new();
        }
        std::mem::take(&mut state.events)
    })
}

extern "C" fn notify(kind: i32, text: *const u8, len: usize, a: f64) {
    let text = || {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(text, len) }).into_owned()
    };
    let event = match kind {
        1 => Event::Pick(text(), a.max(0.0) as usize),
        2 => Event::Query(text()),
        3 => Event::Key(match a as i32 {
            1 => Move::Up,
            2 => Move::Down,
            3 => Move::Left,
            4 => Move::Right,
            5 => Move::Enter,
            6 => Move::Escape,
            _ => return,
        }),
        4 => Event::Jump(text()),
        5 => Event::Tab(a.max(0.0) as usize),
        6 => Event::Focus(true),
        7 => Event::Focus(false),
        8..=26 => Event::Media(kind, text(), a.max(0.) as usize),
        27 => {
            super::wake_process();
            return;
        }
        _ => return,
    };
    with(|state| {
        if let Event::Focus(focused) = &event {
            state.searching = *focused;
        }
        state.events.push(event);
        super::wake_process();
    });
}

fn hash_of(frame: &Frame) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.rows.hash(&mut hasher);
    frame.categories.hash(&mut hasher);
    frame.tabs.hash(&mut hasher);
    hasher.finish()
}

/// Whether the system's Apple Color Emoji draws `text` as one picture.
pub(crate) fn system_draws(text: &str) -> bool {
    // SAFETY: the pointer and length name `text`, which outlives the call.
    unsafe { fs_emoji_system_draws(text.as_ptr(), text.len()) }
}

/// Called after layout: shows, moves or hides the panel to match this frame.
pub fn sync(ppp: f32, host: WindowHost<'_>, covered: bool) {
    let Some(view) = host.view() else {
        return;
    };
    let pending = with(|state| {
        state.host = view as usize;
        state.pending.take().filter(|_| !covered)
    });
    let mut out = FfiState::default();
    let Some(pending) = pending else {
        with(|state| {
            state.visible = None;
            state.events.clear();
        });
        if with(|state| state.exists) {
            // SAFETY: a null frame only hides the panel.
            unsafe { fs_emoji_panel(view, std::ptr::null(), &raw mut out, notify) };
            with(|state| {
                state.offset = out.offset as f32;
                state.searching = false;
            });
        }
        return;
    };
    let hash = hash_of(&pending);
    let resend = with(|state| state.last_hash != Some(hash));
    let ffi_rows: Vec<FfiRow> = if resend {
        pending
            .rows
            .iter()
            .map(|row| FfiRow {
                header: u8::from(row.header),
                text: FfiStr::of(&row.text),
                first: row.first,
            })
            .collect()
    } else {
        Vec::new()
    };
    let ffi_cats: Vec<FfiCat> = pending
        .categories
        .iter()
        .map(|cat| FfiCat {
            glyph: FfiStr::of(&cat.glyph),
            tip: FfiStr::of(&cat.tip),
            key: FfiStr::of(&cat.key),
        })
        .collect();
    let images: Vec<Tile> = pending
        .pictures
        .iter()
        .map(|(index, image)| Tile {
            index: *index,
            pixels: image.words.as_ptr(),
            w: image.size[0],
            h: image.size[1],
        })
        .collect();
    let call = FfiFrame {
        media: FfiStr::of(&pending.media),
        images: images.as_ptr(),
        count: images.len(),
        reset: u8::from(with(|s| s.visible.as_ref() != Some(&pending.target))),
        x: f64::from(pending.rect[0]),
        y: f64::from(pending.rect[1]),
        w: f64::from(pending.rect[2]),
        h: f64::from(pending.rect[3]),
        ppp: f64::from(ppp),
        hidden: u8::from(pending.hidden),
        focus: u8::from(pending.focus),
        set_offset: u8::from(pending.offset.is_some()),
        offset: f64::from(pending.offset.unwrap_or(0.0)),
        rows: if resend {
            ffi_rows.as_ptr()
        } else {
            std::ptr::null()
        },
        row_count: ffi_rows.len(),
        selected: pending.selected,
        query: FfiStr::of(&pending.query),
        hint: FfiStr::of(&pending.hint),
        label: FfiStr::of(&pending.label),
        cats: ffi_cats.as_ptr(),
        cat_count: ffi_cats.len(),
        cat_current: pending.category,
        tabs: [
            FfiStr::of(&pending.tabs[0]),
            FfiStr::of(&pending.tabs[1]),
            FfiStr::of(&pending.tabs[2]),
        ],
        tab: pending.tab,
        text: pending.text,
        secondary: pending.secondary,
        accent: pending.accent,
        columns: pending.columns,
        reaction: u8::from(pending.reaction.is_some()),
        title: FfiStr::of(pending.reaction.as_ref().map_or("", |r| r.title.as_str())),
        summary: FfiStr::of(pending.reaction.as_ref().map_or("", |r| r.summary.as_str())),
        close: FfiStr::of(pending.reaction.as_ref().map_or("", |r| r.close.as_str())),
    };
    // SAFETY: host borrows the main-thread NSView. AppKit copies every string
    // and row during the call and retains only the static callback.
    let ok = unsafe { fs_emoji_panel(view, &raw const call, &raw mut out, notify) };
    let created = with(|state| {
        let created = ok && !state.exists;
        state.exists = ok;
        let next = if ok && pending.tab != 0 {
            Some((out.first, out.end, out.hover.checked_sub(1)))
        } else {
            None
        };
        let changed = state.viewport != next;
        state.viewport = next;
        state.visible = ok.then_some(pending.target);
        if ok && resend {
            state.last_hash = Some(hash);
        }
        if ok {
            state.offset = out.offset as f32;
            state.searching = out.searching != 0;
        }
        created || changed
    });
    if created {
        super::wake_process();
    }
}

/// Release the old window's repaint handle and the panel before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_emoji_panel_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// The panel as drawn, premultiplied RGBA at the window's pixel scale, with its
/// origin in the window's pixels. For the demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Option<(image::RgbaImage, i64, i64)> {
    let host = with(|state| state.host);
    if host == 0 {
        return None;
    }
    let (mut pixels, mut width, mut height, mut x, mut y) = (std::ptr::null_mut(), 0, 0, 0, 0);
    // SAFETY: the pointers name locals; the buffer is freed below.
    let drawn = unsafe {
        fs_emoji_panel_snapshot(
            host as *mut c_void,
            &raw mut pixels,
            &raw mut width,
            &raw mut height,
            &raw mut x,
            &raw mut y,
        )
    };
    if !drawn || pixels.is_null() {
        return None;
    }
    // SAFETY: AppKit allocated width * height * 4 bytes.
    let mut bytes =
        unsafe { std::slice::from_raw_parts(pixels, width as usize * height as usize * 4) }
            .to_vec();
    // SAFETY: the buffer came from the call above.
    unsafe { fs_emoji_panel_free(pixels) };
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let image = image::RgbaImage::from_raw(width as u32, height as u32, bytes)?;
    Some((image, i64::from(x), i64::from(y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(message: Option<&str>) -> Target {
        Target {
            tab: 0,
            revision: 0,
            account: crate::model::AccountId("demo".into()),
            chat: Some("fixture".into()),
            message: message.map(String::from),
        }
    }

    #[test]
    fn picks_cannot_cross_message_or_account_boundaries() {
        close();
        with(|state| state.visible = Some(target(Some("m1"))));
        let mut other = target(Some("m1"));
        other.account.0 = "other".into();
        for next in [target(Some("m2")), target(None), other] {
            notify(1, "🦀".as_ptr(), "🦀".len(), 0.0);
            assert!(take_events(&next).is_empty());
            assert!(take_events(&target(Some("m1"))).is_empty());
        }
        close();
    }

    #[test]
    fn what_the_panel_sends_arrives_as_events_in_order() {
        close();
        with(|state| state.visible = Some(target(None)));
        notify(2, "co".as_ptr(), 2, 0.0);
        notify(3, std::ptr::null(), 0, 4.0);
        notify(3, std::ptr::null(), 0, 6.0);
        notify(3, std::ptr::null(), 0, 99.0);
        notify(1, "🦀".as_ptr(), "🦀".len(), 7.0);
        notify(4, "Flags".as_ptr(), 5, 0.0);
        notify(5, std::ptr::null(), 0, 2.0);
        notify(6, std::ptr::null(), 0, 0.0);
        notify(7, std::ptr::null(), 0, 0.0);
        assert_eq!(
            take_events(&target(None)),
            vec![
                Event::Query("co".into()),
                Event::Key(Move::Right),
                Event::Key(Move::Escape),
                Event::Pick("🦀".into(), 7),
                Event::Jump("Flags".into()),
                Event::Tab(2),
                Event::Focus(true),
                Event::Focus(false),
            ]
        );
        assert!(take_events(&target(None)).is_empty());
        close();
    }

    #[test]
    fn rows_hash_apart_only_when_their_content_differs() {
        let frame = |text: &str| Frame {
            target: target(None),
            media: String::new(),
            pictures: vec![],
            columns: 10,
            reaction: None,
            rect: [0.0; 4],
            hidden: false,
            focus: false,
            offset: None,
            rows: vec![Row {
                header: false,
                text: text.into(),
                first: 0,
            }],
            selected: 0,
            query: String::new(),
            hint: String::new(),
            label: String::new(),
            categories: Vec::new(),
            category: 0,
            tabs: Default::default(),
            tab: 0,
            text: [0; 4],
            secondary: [0; 4],
            accent: [0; 4],
        };
        assert_eq!(hash_of(&frame("😀")), hash_of(&frame("😀")));
        assert_ne!(hash_of(&frame("😀")), hash_of(&frame("😃")));
    }
}

#[cfg(test)]
mod system_font_tests {
    use super::system_draws;

    #[test]
    fn the_system_font_draws_common_emoji_but_not_unassigned_ones() {
        for emoji in [
            "\u{1F600}",
            "\u{2764}\u{FE0F}",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\u{1F1EA}\u{1F1F8}",
        ] {
            assert!(system_draws(emoji), "{emoji:?} should be drawn");
        }
        // Unassigned code points and a lone ZWJ are never one emoji picture.
        assert!(!system_draws("\u{10FFFD}"));
        assert!(!system_draws(""));
    }

    #[test]
    fn the_system_font_draws_nearly_every_offered_emoji() {
        let (mut total, mut missing) = (0, Vec::new());
        for emoji in emojis::iter().filter(|emoji| crate::emoji::offered(emoji)) {
            total += 1;
            if !system_draws(emoji.as_str()) {
                missing.push(emoji.as_str());
            }
        }
        eprintln!(
            "not drawn by the system: {} of {total}: {missing:?}",
            missing.len()
        );
        // Only emoji newer than the installed system may be left out.
        assert!(missing.len() * 20 < total, "too many rejected: {missing:?}");
    }
}
