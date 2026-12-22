//! AppKit text view inside a system Liquid Glass capsule. Rust keeps the
//! draft, its owner and the last confirmed native selection. UTF-16 offsets
//! live only at the AppKit boundary. The host supplies layout, shortcuts
//! and explicit changes to the selection.
use crate::app::App;
use crate::macos::WindowHost;
use std::{cell::RefCell, ffi::c_void};
use unicode_segmentation::UnicodeSegmentation;

#[repr(C)]
#[derive(Clone, Copy)]
struct FfiStr {
    ptr: *const u8,
    len: usize,
}

impl FfiStr {
    fn of(text: &str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }
    fn bytes(bytes: &[u8]) -> Self {
        Self {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

#[repr(C)]
struct FfiButton {
    rect: [f64; 4],
    ink: [u8; 4],
    fill: [u8; 4],
    circle: u8,
    ring: u8,
    action: u8,
    icon_size: f64,
    tooltip: FfiStr,
    icon: FfiStr,
}

#[repr(C)]
struct FfiFrame {
    ppp: f64,
    pill: [f64; 4],
    text: [f64; 4],
    radius: f64,
    font: f64,
    inset: f64,
    emoji_scale: f64,
    ring_width: f64,
    ink: [u8; 4],
    dim: [u8; 4],
    accent: [u8; 4],
    focus: u8,
    enter_sends: u8,
    suggestions: u8,
    set_selection: u8,
    generation: u64,
    sel_start: u64,
    sel_len: u64,
    hint: FfiStr,
    label: FfiStr,
    text_value: FfiStr,
    insert: FfiStr,
    menu: [FfiStr; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct FfiSpan {
    start: u64,
    len: u64,
    flags: u8,
}

/// The emoji bit of a span: the others are `markup::draft_flags`.
const EMOJI_FLAG: u8 = 32;

type Notify = extern "C" fn(i32, *const u8, usize, i64, i64);
type Spans = extern "C" fn(*const u8, usize, *mut FfiSpan, usize) -> usize;

unsafe extern "C" {
    fn fs_composer(
        view: *mut c_void,
        frame: *const FfiFrame,
        buttons: *const FfiButton,
        count: usize,
        notify: Notify,
        spans: Spans,
    ) -> bool;
    fn fs_composer_remove(view: *mut c_void);
    #[cfg(feature = "demo")]
    fn fs_composer_snapshot(
        view: *mut c_void,
        rgba: *mut *mut u8,
        w: *mut i32,
        h: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_composer_free(rgba: *mut u8);
    #[cfg(feature = "demo")]
    fn fs_composer_probe(view: *mut c_void, step: i32, out: *mut u8, cap: usize) -> i32;
}

/// A change the native text reported: its whole text and selection (UTF-16
/// units, as AppKit counts them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub text: String,
    pub start: usize,
    pub len: usize,
    /// The text was edited, not only the selection moved.
    pub changed: bool,
}

#[derive(Default)]
struct State {
    host: usize,
    edit: Option<Edit>,
    keys: Vec<KeyPress>,
    clicks: Vec<u8>,
    hosted: bool,
    failed: bool,
    placement: Option<Placement>,
    buttons: Vec<ButtonSpec>,
    inserts: String,
    paste: bool,
    focus_gained: bool,
    focus_lost: bool,
    formats: Vec<u8>,
    /// The text view's own content height and line height, in points.
    used: Option<(f32, f32)>,
    /// The draft the native view holds, as last given to it or received.
    known: String,
    /// The selection it holds, in characters.
    selection: Option<(usize, usize)>,
    /// The draft's owner (chat, edit) the native text was last given.
    generation: Option<u64>,
    /// A suggestion list is showing. Its shortcuts go to the window.
    suggestions: bool,
    live: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Key {
    ArrowUp,
    ArrowDown,
    Enter,
    Escape,
    Tab,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct KeyPress {
    pub key: Key,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub command: bool,
}

pub(crate) fn key_of(code: i64) -> Option<Key> {
    Some(match code {
        1 => Key::ArrowUp,
        2 => Key::ArrowDown,
        3 => Key::Enter,
        4 => Key::Escape,
        5 => Key::Tab,
        _ => return None,
    })
}

extern "C" fn notify(kind: i32, bytes: *const u8, len: usize, a: i64, b: i64) {
    let text = || {
        if bytes.is_null() {
            return String::new();
        }
        // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) }).into_owned()
    };
    with(|state| {
        match kind {
            0 | 1 => {
                let changed = kind == 0 || state.edit.as_ref().is_some_and(|edit| edit.changed);
                state.edit = Some(Edit {
                    text: text(),
                    start: a.max(0) as usize,
                    len: b.max(0) as usize,
                    changed,
                });
            }
            2 => {
                if let Some(key) = key_of(a) {
                    state.keys.push(KeyPress {
                        key,
                        shift: b & 1 != 0,
                        ctrl: b & 2 != 0,
                        alt: b & 4 != 0,
                        command: b & 8 != 0,
                    });
                }
            }
            4 => state.focus_gained = true,
            5 => state.focus_lost = true,
            6 => state.paste = true,
            7 => state.used = Some((a as f32 / 1000.0, b as f32 / 1000.0)),
            9 => state.formats.push(a.clamp(0, 3) as u8),
            10 => state.clicks.push(a as u8),
            _ => return,
        }
        super::wake_process();
    });
}

/// The styled runs of a draft for AppKit, in UTF-16 units: the formatting
/// marks and what they style (`markup::draft_runs`), and each emoji.
pub(crate) fn draft_spans(text: &str) -> Vec<FfiSpan> {
    let mut bytes_at = Vec::new();
    let mut utf16_at = Vec::new();
    let mut units = 0usize;
    for (byte, c) in text.char_indices() {
        bytes_at.push(byte);
        utf16_at.push(units);
        units += c.len_utf16();
    }
    bytes_at.push(text.len());
    utf16_at.push(units);
    let of_byte = |byte: usize| utf16_at[bytes_at.binary_search(&byte).unwrap_or_else(|at| at)];
    let mut spans: Vec<FfiSpan> = crate::markup::draft_runs(text)
        .into_iter()
        .map(|(range, flags)| {
            let start = of_byte(range.start);
            FfiSpan {
                start: start as u64,
                len: (of_byte(range.end) - start) as u64,
                flags,
            }
        })
        .collect();
    // Use the same Unicode catalogue as the picker without creating a
    // layout job or loading a font just to identify enlarged emoji spans.
    for (byte, cluster) in text.grapheme_indices(true) {
        if !cluster.is_ascii() && crate::emoji::lookup(cluster).is_some() {
            spans.push(FfiSpan {
                start: of_byte(byte) as u64,
                len: cluster.encode_utf16().count() as u64,
                flags: EMOJI_FLAG,
            });
        }
    }
    spans
}

extern "C" fn spans(bytes: *const u8, len: usize, out: *mut FfiSpan, cap: usize) -> usize {
    if bytes.is_null() {
        return 0;
    }
    // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
    let text = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) });
    let found = draft_spans(&text);
    for (index, span) in found.iter().take(cap).enumerate() {
        // SAFETY: `out` holds `cap` spans.
        unsafe { out.add(index).write(*span) };
    }
    found.len()
}

/// Characters of `text` before UTF-16 unit `unit`.
pub(crate) fn chars_before(text: &str, unit: usize) -> usize {
    let mut units = 0;
    for (count, c) in text.chars().enumerate() {
        if units >= unit {
            return count;
        }
        units += c.len_utf16();
    }
    text.chars().count()
}

/// UTF-16 units before character `index` of `text`.
pub(crate) fn units_before(text: &str, index: usize) -> usize {
    text.chars().take(index).map(char::len_utf16).sum()
}

/// What an edit inserted: the text between the shared start and end of the
/// old and new draft, which says which key was typed.
pub(crate) fn inserted<'a>(old: &str, new: &'a str) -> &'a str {
    let prefix = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    &new[prefix..new.len() - suffix]
}

pub fn begin() {
    with(|state| {
        state.hosted = !state.failed;
        state.suggestions = false;
        state.placement = None;
        state.buttons.clear();
    });
}

/// Whether the clipboard holds text that only comes with a picture of itself.
pub(crate) fn clipboard_is_text() -> bool {
    unsafe extern "C" {
        fn fs_clipboard_is_text() -> bool;
    }
    // SAFETY: AppKit reads the general pasteboard; nothing is borrowed.
    objc2::MainThreadMarker::new().is_some() && unsafe { fs_clipboard_is_text() }
}

/// Consume the native shortcuts and pending file/image paste once.
pub(crate) fn take_input() -> Option<(Vec<KeyPress>, bool)> {
    with(|state| {
        let keys = std::mem::take(&mut state.keys);
        let paste = std::mem::take(&mut state.paste);
        state.live.then_some((keys, paste))
    })
}

/// Key, paste and button events are only for the draft that emitted them.
pub(crate) fn take_clicks(generation: u64) -> Vec<u8> {
    with(|state| {
        if state
            .generation
            .is_some_and(|current| generation != current)
        {
            state.clicks.clear();
            state.keys.clear();
            state.paste = false;
            state.formats.clear();
            state.focus_gained = false;
            state.focus_lost = false;
        }
        std::mem::take(&mut state.clicks)
    })
}

/// Text typed in the chat list after focus moved into the composer.
pub(crate) fn insert(text: &str) {
    with(|state| state.inserts.push_str(text));
}

pub(super) fn hosted() -> bool {
    with(|state| state.hosted)
}

pub(crate) fn usable(app: &App, popup: bool) -> bool {
    hosted()
        && app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && app.reaction_target.is_none()
        && !app.dropping
        && !popup
}

/// The text view's own content height and line height, once it has laid out.
pub(crate) fn metrics() -> Option<(f32, f32)> {
    with(|state| state.used)
}

/// A suggestion list is showing: Enter, Tab and the arrows belong to it.
pub(crate) fn suggest() {
    with(|state| state.suggestions = true);
}

/// The edit AppKit reported since the last frame, unless Rust changed the
/// draft meanwhile (an action, a send, another chat), which then wins.
pub(crate) fn take_edit(app: &App) -> Option<(Edit, (usize, usize))> {
    with(|state| {
        let mut edit = state.edit.take()?;
        if !state.live {
            return None;
        }
        if state.known != app.composer
            || state
                .generation
                .is_some_and(|owner| owner != app.composer_owner_key())
        {
            return None;
        }
        // A selection report that already carries other text is an edit.
        edit.changed |= edit.text != state.known;
        state.known.clone_from(&edit.text);
        let from = chars_before(&edit.text, edit.start);
        let to = chars_before(&edit.text, edit.start + edit.len);
        state.selection = Some((from, to));
        Some((edit, (from, to)))
    })
}

/// Whether the person clicked into the text since the last frame, and
/// whether AppKit's focus went elsewhere.
pub(crate) fn take_focus() -> (bool, bool) {
    with(|state| {
        (
            std::mem::take(&mut state.focus_gained),
            std::mem::take(&mut state.focus_lost),
        )
    })
}

/// Format requests from the text's context menu: 0 bold, 1 italic, 2 strike, 3 mono.
pub(crate) fn take_formats() -> Vec<u8> {
    with(|state| std::mem::take(&mut state.formats))
}

/// A button the capsule draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ButtonSpec {
    pub rect: [f32; 4],
    pub ink: [u8; 4],
    pub fill: [u8; 4],
    pub circle: bool,
    pub ring: bool,
    pub action: u8,
    pub size: f32,
    pub tooltip: String,
    pub icon: &'static [u8],
}

/// Where and how this frame's capsule is drawn.
#[derive(Clone)]
pub(crate) struct Placement {
    pub pill: [f32; 4],
    pub text: [f32; 4],
    pub inset: f32,
    pub radius: f32,
    pub font: f32,
    pub hint: String,
    pub label: String,
    pub menu: [String; 4],
    pub ink: [u8; 4],
    pub dim: [u8; 4],
    pub accent: [u8; 4],
    pub enter_sends: bool,
    pub generation: u64,
    pub ring_width: f32,
}

pub(crate) fn describe_button(spec: ButtonSpec) {
    with(|state| state.buttons.push(spec));
}

pub(crate) fn place(placement: Placement) {
    with(|state| state.placement = Some(placement));
}

pub fn sync(
    app: &App,
    ppp: f32,
    popup: bool,
    focus: bool,
    wanted: Option<(usize, usize)>,
    host: WindowHost<'_>,
) {
    let Some(view) = host.view() else { return };
    let (placement, buttons) = with(|state| {
        state.host = view as usize;
        (state.placement.take(), std::mem::take(&mut state.buttons))
    });
    let placement = placement.filter(|_| usable(app, popup));
    let Some(place) = placement else {
        // SAFETY: only removes the capsule when there is one.
        unsafe { fs_composer_remove(view) };
        with(|state| {
            // Do not retain drafts, formatting requests or focus reports
            // after the owning text view has gone away.
            state.live = false;
            state.edit = None;
            state.keys.clear();
            state.clicks.clear();
            state.inserts.clear();
            state.paste = false;
            state.focus_gained = false;
            state.focus_lost = false;
            state.formats.clear();
            state.known.clear();
            state.selection = None;
            state.used = None;
            state.generation = None;
        });
        return;
    };
    let (suggestions, insert, push_selection) = with(|state| {
        // Another draft (a chat, an edit): its caret is set, at the end when
        // the window has no active selection.
        let renewed = !state.live || state.generation != Some(place.generation);
        state.generation = Some(place.generation);
        let end = app.composer.chars().count();
        let wanted = wanted.map(|(a, b)| (a.min(b).min(end), a.max(b).min(end)));
        let push = if renewed {
            Some(wanted.unwrap_or((end, end)))
        } else {
            wanted.filter(|wanted| state.selection != Some(*wanted))
        };
        if let Some(wanted) = push {
            state.selection = Some(wanted);
        }
        state.known.clone_from(&app.composer);
        (state.suggestions, std::mem::take(&mut state.inserts), push)
    });
    let (sel_start, sel_len) = push_selection.map_or((0, 0), |(from, to)| {
        let start = units_before(&app.composer, from);
        (start, units_before(&app.composer, to) - start)
    });
    let call = FfiFrame {
        ppp: f64::from(ppp),
        pill: place.pill.map(f64::from),
        text: place.text.map(f64::from),
        radius: f64::from(place.radius),
        font: f64::from(place.font),
        inset: f64::from(place.inset),
        emoji_scale: f64::from(crate::markup::EMOJI_SCALE),
        ring_width: f64::from(place.ring_width),
        ink: place.ink,
        dim: place.dim,
        accent: place.accent,
        focus: u8::from(focus),
        enter_sends: u8::from(place.enter_sends),
        suggestions: u8::from(suggestions),
        set_selection: u8::from(push_selection.is_some()),
        generation: place.generation,
        sel_start: sel_start as u64,
        sel_len: sel_len as u64,
        hint: FfiStr::of(&place.hint),
        label: FfiStr::of(&place.label),
        text_value: FfiStr::of(&app.composer),
        insert: FfiStr::of(&insert),
        menu: [
            FfiStr::of(&place.menu[0]),
            FfiStr::of(&place.menu[1]),
            FfiStr::of(&place.menu[2]),
            FfiStr::of(&place.menu[3]),
        ],
    };
    let items: Vec<FfiButton> = buttons
        .iter()
        .map(|button| FfiButton {
            rect: button.rect.map(f64::from),
            ink: button.ink,
            fill: button.fill,
            circle: u8::from(button.circle),
            ring: u8::from(button.ring),
            action: button.action,
            icon_size: f64::from(button.size),
            tooltip: FfiStr::of(&button.tooltip),
            icon: FfiStr::bytes(button.icon),
        })
        .collect();
    // SAFETY: the view belongs to this main-thread frame. AppKit copies every
    // string and picture during the call and keeps the static callbacks.
    let ok = unsafe {
        fs_composer(
            view,
            &raw const call,
            items.as_ptr(),
            items.len(),
            notify,
            spans,
        )
    };
    with(|state| {
        state.live = ok;
        state.failed = !ok;
    });
    if !ok {
        super::wake_process();
    }
}

/// Release the old window's repaint handle and the view before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_composer_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// The capsule as drawn (a cached capture flattens the system's glass, so it
/// shows the layout, not the material), with its origin in the window's
/// pixels. For the demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Option<(image::RgbaImage, i64, i64)> {
    let host = with(|state| state.host);
    if host == 0 {
        return None;
    }
    let (mut pixels, mut width, mut height, mut x, mut y) = (std::ptr::null_mut(), 0, 0, 0, 0);
    // SAFETY: the pointers name locals; the buffer is freed below.
    let drawn = unsafe {
        fs_composer_snapshot(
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
    unsafe { fs_composer_free(pixels) };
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

/// Drives the live capsule with synthetic events, for the demo's checks
/// (`FS_WHATS_COMPOSER_PROBE`). Returns what AppKit reports.
#[cfg(feature = "demo")]
pub fn probe(step: i32) -> String {
    let host = with(|state| state.host);
    if host == 0 {
        return "no window".into();
    }
    let mut out = vec![0u8; 1024];
    // SAFETY: AppKit writes at most `cap` bytes, NUL-terminated.
    unsafe { fs_composer_probe(host as *mut c_void, step, out.as_mut_ptr(), out.len()) };
    let end = out.iter().position(|b| *b == 0).unwrap_or(out.len());
    String::from_utf8_lossy(&out[..end]).into_owned()
}

/// What the conversation's tests need to stand in for the native text.
#[cfg(test)]
pub(crate) mod fixture {
    use super::*;

    /// A live capsule holding `known`.
    pub fn live(known: &str) {
        close();
        with(|state| {
            state.live = true;
            state.known = known.into();
        });
    }

    /// The native text now holds `text` with the caret after `chars` characters.
    pub fn typed(text: &str, chars: usize) {
        notify(
            0,
            text.as_ptr(),
            text.len(),
            units_before(text, chars) as i64,
            0,
        );
    }

    /// The caret moved, nothing was typed.
    pub fn moved(text: &str, chars: usize) {
        notify(
            1,
            text.as_ptr(),
            text.len(),
            units_before(text, chars) as i64,
            0,
        );
    }

    /// The capsule and text rectangles a frame described, and its buttons.
    pub fn described() -> Option<(Placement, Vec<ButtonSpec>)> {
        with(|state| Some((state.placement.clone()?, state.buttons.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live() {
        close();
        with(|state| state.live = true);
    }

    #[test]
    fn composer_clicks_and_send_keys_stay_with_the_draft_that_reported_them() {
        live();
        with(|state| state.generation = Some(3));
        notify(10, std::ptr::null(), 0, 2, 0);
        assert_eq!(take_clicks(3), vec![2]);
        assert!(take_clicks(3).is_empty());
        notify(10, std::ptr::null(), 0, 4, 0);
        notify(2, std::ptr::null(), 0, 3, 0);
        notify(6, std::ptr::null(), 0, 0, 0);
        assert!(take_clicks(4).is_empty());
        assert_eq!(take_input(), Some((vec![], false)));
        close();
    }

    #[test]
    fn utf16_offsets_follow_the_characters() {
        let text = "a🧑🏽‍💻é";
        assert_eq!(units_before(text, 0), 0);
        assert_eq!(units_before(text, 1), 1);
        assert_eq!(units_before(text, 2), 3);
        for index in [0, 1, 2, 3, 4, 5] {
            assert_eq!(chars_before(text, units_before(text, index)), index);
        }
        assert_eq!(chars_before(text, 999), text.chars().count());
    }

    #[test]
    fn what_was_typed_comes_from_the_difference_of_the_drafts() {
        assert_eq!(inserted("hola ", "hola :"), ":");
        assert_eq!(inserted("hola ", "hola @"), "@");
        assert_eq!(inserted("a b", "a :) b"), ":) ");
        assert_eq!(inserted("ab", "ab"), "");
        assert_eq!(inserted("é", "éé"), "é");
        assert_eq!(inserted("x😀y", "x😀zy"), "z");
    }

    #[test]
    fn the_draft_is_styled_with_its_marks_kept_and_emoji_enlarged() {
        use crate::markup::draft_flags::*;
        let spans = draft_spans("a *b* _c_ ~d~ `e`");
        let flags = |text: &str, at: usize| {
            spans
                .iter()
                .find(|span| span.start as usize <= at && at < (span.start + span.len) as usize)
                .map(|span| span.flags)
                .unwrap_or_else(|| panic!("{text} at {at} unstyled"))
        };
        // The marks keep their place in the text: offsets are the draft's own.
        assert_eq!(flags("*", 2), MARKER);
        assert_eq!(flags("b", 3), BOLD);
        assert_eq!(flags("*", 4), MARKER);
        assert_eq!(flags("c", 7), ITALIC);
        assert_eq!(flags("d", 11), STRIKE);
        assert_eq!(flags("e", 15), MONO);
        assert!(draft_spans("plain text").is_empty());
        // UTF-16: the emoji's two units come after "ab ".
        let spans = draft_spans("ab 😀 *x*");
        assert!(spans.contains(&FfiSpan {
            start: 3,
            len: 2,
            flags: EMOJI_FLAG
        }));
        // A joined emoji spans all its scalars but has a single style run.
        let joined = "👩🏽‍💻";
        assert_eq!(
            draft_spans(joined),
            [FfiSpan {
                start: 0,
                len: joined.encode_utf16().count() as u64,
                flags: EMOJI_FLAG,
            }]
        );
        // A paragraph in a right-to-left script keeps its offsets too.
        assert!(
            draft_spans("שלום *עולם*")
                .iter()
                .any(|span| span.flags == BOLD)
        );
    }

    #[test]
    fn the_native_text_reports_edits_selection_and_keys() {
        live();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.composer = "hola".into();
        with(|state| state.known = "hola".into());
        // A selection alone is not an edit.
        notify(1, b"hola".as_ptr(), 4, 4, 0);
        let (moved, _) = take_edit(&app).unwrap();
        assert!(!moved.changed);
        // Typing is, and reports the text AppKit holds (UTF-16 selection).
        let typed = "hola 😀";
        notify(0, typed.as_ptr(), typed.len(), 7, 0);
        notify(1, typed.as_ptr(), typed.len(), 7, 0);
        let (edit, selection) = take_edit(&app).unwrap();
        assert_eq!(selection, (6, 6));
        assert!(edit.changed);
        assert_eq!((edit.text.as_str(), edit.start), (typed, 7));
        assert_eq!(with(|state| state.selection), Some((6, 6)));
        close();
    }

    #[test]
    fn a_draft_changed_by_rust_wins_over_a_late_native_edit() {
        live();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.composer = String::new();
        with(|state| state.known = "x".into());
        notify(0, b"xy".as_ptr(), 2, 2, 0);
        // The draft was cleared by a send since the view last held "x".
        assert!(take_edit(&app).is_none());
        // Equal drafts in two chats must not let a delayed edit cross owners.
        with(|state| {
            state.known.clear();
            state.generation = Some(app.composer_owner_key().wrapping_add(1));
        });
        notify(0, b"x".as_ptr(), 1, 1, 0);
        assert!(take_edit(&app).is_none());
        close();
    }

    #[test]
    fn the_native_shortcuts_preserve_modifiers() {
        live();
        for (code, key) in [
            (1, Key::ArrowUp),
            (2, Key::ArrowDown),
            (3, Key::Enter),
            (4, Key::Escape),
            (5, Key::Tab),
        ] {
            notify(2, std::ptr::null(), 0, code, 0);
            assert_eq!(key_of(code), Some(key));
        }
        // Shift+Tab and Command+Enter keep their modifiers.
        notify(2, std::ptr::null(), 0, 5, 1);
        notify(2, std::ptr::null(), 0, 3, 8);
        let (keys, paste) = take_input().unwrap();
        assert_eq!(keys.len(), 7);
        assert!(!paste);
        assert!(keys[5].shift && keys[5].key == Key::Tab);
        assert!(keys[6].command && keys[6].key == Key::Enter);
        assert_eq!(take_input(), Some((vec![], false)));
        close();
    }

    #[test]
    fn a_paste_notification_is_consumed_only_once() {
        live();
        notify(6, std::ptr::null(), 0, 0, 0);
        assert_eq!(take_input(), Some((vec![], true)));
        assert_eq!(take_input(), Some((vec![], false)));
        close();
    }

    #[test]
    fn focus_and_height_reports_wait_for_the_next_frame() {
        live();
        notify(4, std::ptr::null(), 0, 0, 0);
        notify(7, std::ptr::null(), 0, 51_000, 17_500);
        notify(9, std::ptr::null(), 0, 2, 0);
        assert_eq!(take_focus(), (true, false));
        assert_eq!(take_focus(), (false, false));
        assert_eq!(metrics(), Some((51.0, 17.5)));
        assert_eq!(take_formats(), vec![2]);
        close();
    }

    #[test]
    fn nothing_is_hosted_without_a_live_window() {
        close();
        assert!(!hosted());
        begin();
        assert!(hosted());
        close();
    }
}
