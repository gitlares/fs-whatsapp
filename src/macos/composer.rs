//! The message composer as AppKit's own text view inside a system Liquid Glass
//! capsule (`composer.m`). Rust stays the source of truth: `App::composer` is
//! the draft, egui's `TextEdit` state for `composer_id()` keeps the caret and
//! selection (so every action that reads or moves the caret works as before),
//! and the native view reports each edit, selection and key through
//! `notify`. egui still lays the capsule out, keeps the Tab stops, the hover
//! and the clicks of the buttons (the glass lets the pointer through
//! everywhere but the text), and applies the actions. AppKit draws the text,
//! the placeholder, the buttons' pictures and the glass.
//!
//! Headless fixtures, macOS before 26, the demo with `FS_WHATS_EGUI_COMPOSER`
//! and any frame where a popup or dialog may draw over the composer keep
//! egui's editor, which stays the reference.
use crate::app::App;
use egui::{Color32, Context, Event, Id, Key, Modifiers, RawInput, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, ffi::c_void};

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
    ctx: Option<Context>,
    host: usize,
    edit: Option<Edit>,
    keys: Vec<Event>,
    inserts: Vec<String>,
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
    /// A suggestion list is showing: its keys cross to egui.
    suggestions: bool,
    live: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn key() -> Id {
    Id::unique("native-composer")
}

/// The keys of the native text that egui owns, by the number it sends.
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
                    let modifiers = Modifiers {
                        shift: b & 1 != 0,
                        ctrl: b & 2 != 0,
                        alt: b & 4 != 0,
                        mac_cmd: b & 8 != 0,
                        command: b & 8 != 0,
                    };
                    for pressed in [true, false] {
                        state.keys.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
            }
            4 => state.focus_gained = true,
            5 => state.focus_lost = true,
            6 => state.paste = true,
            7 => state.used = Some((a as f32 / 1000.0, b as f32 / 1000.0)),
            9 => state.formats.push(a.clamp(0, 3) as u8),
            _ => return,
        }
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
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
    let (_, clusters) = crate::emoji::editor_job(text, &egui::TextFormat::default());
    for (first, count, _) in clusters {
        let (start, end) = (
            first.min(utf16_at.len() - 1),
            (first + count).min(utf16_at.len() - 1),
        );
        spans.push(FfiSpan {
            start: utf16_at[start] as u64,
            len: (utf16_at[end] - utf16_at[start]) as u64,
            flags: EMOJI_FLAG,
        });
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

/// The live window hosts AppKit from its first frame. Headless tests draw
/// egui's editor, and the demo can keep it, to compare.
pub fn begin(ctx: &Context) {
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_COMPOSER").is_some() {
        return;
    }
    ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key(), || true);
    });
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
        // Suggestion lists set it again each frame they draw.
        state.suggestions = false;
    });
}

/// Feeds the native text's keys, a paste of a picture or a file, and the
/// letter that moved focus from the chat list into the composer.
pub fn input(ctx: &Context, input: &mut RawInput) {
    with(|state| {
        if !state.live {
            state.keys.clear();
            state.paste = false;
            return;
        }
        input.events.append(&mut state.keys);
        if std::mem::take(&mut state.paste) {
            // `take_drops_and_pastes` finds the picture or files itself.
            input.events.push(Event::Paste(String::new()));
        }
        if ctx.memory(|memory| memory.has_focus(crate::ui::conversation::composer_id())) {
            let mut kept = Vec::new();
            for event in std::mem::take(&mut input.events) {
                match event {
                    Event::Text(text) => state.inserts.push(text),
                    other => kept.push(other),
                }
            }
            input.events = kept;
        }
    });
}

/// The transcript shares the native host even when a sheet covers the editor.
pub(super) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(key()).unwrap_or(false))
}

/// Whether the composer may be AppKit's this frame: the window hosts it, and
/// nothing draws over it.
pub(crate) fn usable(app: &App, ctx: &Context) -> bool {
    hosted(ctx)
        && app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && app.reaction_target.is_none()
        && !app.dropping
        && !egui::Popup::is_any_open(ctx)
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
pub(crate) fn take_edit(app: &App) -> Option<Edit> {
    with(|state| {
        let mut edit = state.edit.take()?;
        if !state.live {
            return None;
        }
        if state.known != app.composer {
            return None;
        }
        // A selection report that already carries other text is an edit.
        edit.changed |= edit.text != state.known;
        state.known.clone_from(&edit.text);
        let from = chars_before(&edit.text, edit.start);
        let to = chars_before(&edit.text, edit.start + edit.len);
        state.selection = Some((from, to));
        Some(edit)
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

/// Where the caret and selection stand, which egui's text state holds for
/// every action that reads them.
pub(crate) fn store_selection(ctx: &Context, id: Id, from: usize, to: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(from),
            egui::text::CCursor::new(to),
        )));
    egui::TextEdit::store_state(ctx, id, state);
}

/// A button the capsule draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ButtonSpec {
    pub rect: Rect,
    pub ink: Color32,
    pub fill: Color32,
    pub circle: bool,
    pub ring: bool,
    pub size: f32,
    pub tooltip: String,
    pub icon: &'static [u8],
}

/// Where and how this frame's capsule is drawn.
#[derive(Clone)]
pub(crate) struct Placement {
    pub pill: Rect,
    pub text: Rect,
    pub inset: f32,
    pub radius: f32,
    pub font: f32,
    pub hint: String,
    pub label: String,
    pub menu: [String; 4],
    pub ink: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub enter_sends: bool,
    pub generation: u64,
    pub ring_width: f32,
}

pub(crate) fn describe_button(ctx: &Context, spec: ButtonSpec) {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<ButtonSpec>>(key().with("buttons"))
            .push(spec)
    });
}

pub(crate) fn place(ctx: &Context, placement: Placement) {
    ctx.data_mut(|data| data.insert_temp(key().with("placement"), placement));
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

fn rgba(color: Color32) -> [u8; 4] {
    color.to_srgba_unmultiplied()
}

fn rect4(rect: Rect) -> [f64; 4] {
    [rect.min.x, rect.min.y, rect.width(), rect.height()].map(f64::from)
}

/// Called after layout: shows, moves or removes the capsule.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    with(|state| state.host = view as usize);
    let (enabled, placement, buttons) = ctx.data_mut(|data| {
        (
            data.get_temp::<bool>(key()),
            {
                let placement = data.get_temp::<Placement>(key().with("placement"));
                data.remove::<Placement>(key().with("placement"));
                placement
            },
            data.remove_temp::<Vec<ButtonSpec>>(key().with("buttons"))
                .unwrap_or_default(),
        )
    });
    if enabled.is_none() {
        return;
    }
    let placement = placement.filter(|_| usable(app, ctx));
    let Some(place) = placement else {
        // SAFETY: only removes the capsule when there is one.
        unsafe { fs_composer_remove(view) };
        with(|state| {
            state.live = false;
            state.edit = None;
            state.keys.clear();
            state.inserts.clear();
            state.paste = false;
        });
        return;
    };
    let id = crate::ui::conversation::composer_id();
    let focus = ctx.memory(|memory| memory.has_focus(id));
    // The caret egui's state holds, when it is not what the text view has.
    let wanted = egui::TextEdit::load_state(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map(|range| {
            let (a, b) = (range.primary.index.0, range.secondary.index.0);
            (a.min(b), a.max(b))
        })
        .map(|(a, b)| {
            (
                a.min(app.composer.chars().count()),
                b.min(app.composer.chars().count()),
            )
        });
    let (suggestions, insert, push_selection) = with(|state| {
        // Another draft (a chat, an edit): its caret is set, at the end when
        // egui's state holds none that fits.
        let renewed = state.generation != Some(place.generation);
        state.generation = Some(place.generation);
        let end = app.composer.chars().count();
        let push = if renewed {
            Some(wanted.unwrap_or((end, end)))
        } else {
            wanted.filter(|wanted| state.selection != Some(*wanted))
        };
        if let Some(wanted) = push {
            state.selection = Some(wanted);
        }
        state.known.clone_from(&app.composer);
        (
            state.suggestions,
            std::mem::take(&mut state.inserts).concat(),
            push,
        )
    });
    let (sel_start, sel_len) = push_selection.map_or((0, 0), |(from, to)| {
        let start = units_before(&app.composer, from);
        (start, units_before(&app.composer, to) - start)
    });
    let call = FfiFrame {
        ppp: f64::from(ctx.pixels_per_point()),
        pill: rect4(place.pill),
        text: rect4(place.text),
        radius: f64::from(place.radius),
        font: f64::from(place.font),
        inset: f64::from(place.inset),
        emoji_scale: f64::from(crate::markup::EMOJI_SCALE),
        ring_width: f64::from(place.ring_width),
        ink: rgba(place.ink),
        dim: rgba(place.dim),
        accent: rgba(place.accent),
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
            rect: rect4(button.rect),
            ink: rgba(button.ink),
            fill: rgba(button.fill),
            circle: u8::from(button.circle),
            ring: u8::from(button.ring),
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
    with(|state| state.live = ok);
    if !ok {
        // No glass on this system: egui keeps the field for good.
        ctx.data_mut(|data| data.insert_temp(key(), false));
        ctx.request_repaint();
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

    pub fn focus_gained() {
        notify(4, std::ptr::null(), 0, 0, 0);
    }

    /// The capsule and text rectangles a frame described, and its buttons.
    pub fn described(ctx: &Context) -> Option<(Placement, Vec<ButtonSpec>)> {
        let placement = ctx.data(|data| data.get_temp::<Placement>(key().with("placement")))?;
        let buttons = ctx
            .data(|data| data.get_temp::<Vec<ButtonSpec>>(key().with("buttons")))
            .unwrap_or_default();
        Some((placement, buttons))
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
        assert!(
            spans.contains(&FfiSpan {
                start: 3,
                len: 2,
                flags: EMOJI_FLAG
            }) || crate::emoji::editor_job("😀", &egui::TextFormat::default())
                .1
                .is_empty()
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
        let moved = take_edit(&app).unwrap();
        assert!(!moved.changed);
        // Typing is, and reports the text AppKit holds (UTF-16 selection).
        let typed = "hola 😀";
        notify(0, typed.as_ptr(), typed.len(), 7, 0);
        notify(1, typed.as_ptr(), typed.len(), 7, 0);
        let edit = take_edit(&app).unwrap();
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
        close();
    }

    #[test]
    fn the_keys_that_cross_are_egui_shortcuts() {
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
        let mut raw = RawInput::default();
        input(&Context::default(), &mut raw);
        assert_eq!(raw.events.len(), 14);
        assert!(matches!(
            raw.events[10],
            Event::Key { key: Key::Tab, modifiers, pressed: true, .. } if modifiers.shift
        ));
        assert!(matches!(
            raw.events[12],
            Event::Key { key: Key::Enter, modifiers, pressed: true, .. } if modifiers.command
        ));
        close();
    }

    #[test]
    fn a_paste_of_a_picture_reaches_egui_as_a_paste_and_a_listed_letter_stays_in_the_text() {
        live();
        notify(6, std::ptr::null(), 0, 0, 0);
        let ctx = Context::default();
        let mut raw = RawInput::default();
        input(&ctx, &mut raw);
        assert!(matches!(raw.events.as_slice(), [Event::Paste(text)] if text.is_empty()));
        // The letter from the chat list goes to the text view, not to egui,
        // once the composer holds focus; elsewhere it stays egui's.
        let letter = || RawInput {
            events: vec![Event::Text("é".into())],
            ..Default::default()
        };
        let mut raw = letter();
        input(&ctx, &mut raw);
        assert_eq!(raw.events.len(), 1);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            ui.memory_mut(|memory| memory.request_focus(crate::ui::conversation::composer_id()));
        });
        output.textures_delta.clear();
        let mut raw = letter();
        input(&ctx, &mut raw);
        assert!(raw.events.is_empty());
        assert_eq!(
            with(|state| std::mem::take(&mut state.inserts)),
            vec!["é".to_owned()]
        );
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
        let ctx = Context::default();
        let root = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        // Headless fixtures never call `begin`, so egui's editor stays.
        assert!(!usable(&app, &ctx));
        begin(&ctx);
        assert!(
            ctx.data(|data| data.get_temp::<bool>(key()))
                .unwrap_or(false)
        );
        close();
    }
}
