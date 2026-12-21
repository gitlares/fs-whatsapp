//! The main chat list as an AppKit table. Rust still owns the chats, the
//! selection, the focus and every action: egui reserves the list's rectangle,
//! describes the rows near the ones on screen, and AppKit draws them in
//! reused row views and scrolls them. Clicks and keys come back as events that
//! `ui::chats` turns into the same `Action`s the egui rows pushed.
use crate::app::App;
use crate::ui::chats::ChatMenu;
use egui::{Context, Event, Id, Key, Modifiers, Pos2, RawInput, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
    ops::Range,
};

/// Rows described beyond the ones on screen, each way.
pub(crate) const MARGIN: usize = 24;
/// The room left before the native table asks for the next rows.
const REFRESH_AT: usize = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct FfiStr {
    ptr: *const u8,
    len: usize,
}

impl FfiStr {
    pub(super) const EMPTY: Self = Self {
        ptr: std::ptr::null(),
        len: 0,
    };

    pub(super) fn of(text: &str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }
}

#[repr(C)]
struct FfiRun {
    text: FfiStr,
    weight: u8,
    rgba: [u8; 4],
}

#[repr(C)]
struct FfiDot {
    name: FfiStr,
    rgba: [u8; 4],
}

#[repr(C)]
struct FfiRow {
    id: FfiStr,
    title: FfiStr,
    stamp: FfiStr,
    tooltip: FfiStr,
    access: FfiStr,
    picture: FfiStr,
    initials: FfiStr,
    badge_text: FfiStr,
    community: FfiStr,
    runs: *const FfiRun,
    run_count: usize,
    dots: *const FfiDot,
    dot_count: usize,
    avatar_fill: [u8; 4],
    name_rgba: [u8; 4],
    stamp_rgba: [u8; 4],
    community_rgba: [u8; 4],
    tick_rgba: [u8; 4],
    placeholder: u8,
    flags: u8,
    badge: u8,
    tick: u8,
    button_tip: FfiStr,
    tail: FfiStr,
    ring: [u8; 4],
    glyph_rgba: [u8; 4],
    tail_rgba: [u8; 4],
    button_rgba: [u8; 4],
    button_hover_rgba: [u8; 4],
    kind: u8,
    extra: u8,
    glyph: u8,
    button: u8,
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
    row_start: usize,
    total: usize,
    selected: FfiStr,
    style: Style,
    icons: [FfiStr; ICONS],
    label: FfiStr,
}

#[repr(C)]
#[derive(Default)]
struct FfiState {
    offset: f64,
    first: i64,
    count: i64,
    responder: u8,
    exists: u8,
}

type Notify = extern "C" fn(i32, *const u8, usize, f64, f64);

unsafe extern "C" {
    fn fs_chat_list(
        view: *mut c_void,
        frame: *const FfiFrame,
        state: *mut FfiState,
        notify: Notify,
    ) -> bool;
    fn fs_chat_list_remove(view: *mut c_void);
    #[cfg(feature = "demo")]
    fn fs_chat_list_snapshot(
        view: *mut c_void,
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_chat_list_free(rgba: *mut u8);
}

/// How many icons the table is handed, as `FSIconCount` in `chat_list.h`.
pub(crate) const ICONS: usize = 13;

/// A page row's kind: a hairline or a link line (0 is a chat or call-like row).
pub(crate) mod kind {
    pub const DIVIDER: u8 = 1;
    pub const LINK: u8 = 2;
}

/// A page row's extra bits, as `FSExtra*` in `chat_list.h`.
pub(crate) mod extra {
    pub const RING: u8 = 1;
    pub const NAME_MEDIUM: u8 = 2;
    pub const NAME_LARGE: u8 = 4;
    pub const CHEVRON: u8 = 8;
}

/// Row flag bits, as `FSRow*` in `chat_list.h`.
pub(crate) mod flag {
    pub const DISAPPEARING: u8 = 1;
    pub const NAME_BOLD: u8 = 2;
    pub const BADGE_MUTED: u8 = 4;
    pub const MENTION: u8 = 8;
    pub const MUTED: u8 = 16;
    pub const PINNED: u8 = 32;
    pub const TICK_SLOT: u8 = 64;
    pub const COMMUNITY: u8 = 128;
}

/// One piece of a row's preview line, in one weight and colour.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Run {
    pub text: String,
    /// 0 regular, 1 medium, 2 semibold.
    pub weight: u8,
    pub rgba: [u8; 4],
}

/// One local label a chat wears: its colour and name, drawn as a dot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Dot {
    pub name: String,
    pub rgba: [u8; 4],
}

/// Everything a chat row shows. The plain data AppKit draws from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Row {
    pub id: String,
    pub title: String,
    pub stamp: String,
    /// The whole last message, when the row cuts it short.
    pub tooltip: String,
    /// What VoiceOver reads: the title and the unread state.
    pub access: String,
    pub picture: String,
    pub initials: String,
    pub badge_text: String,
    pub community: String,
    pub runs: Vec<Run>,
    /// The labels the chat wears, in the manager's order. The row draws three.
    pub dots: Vec<Dot>,
    pub avatar_fill: [u8; 4],
    pub name_rgba: [u8; 4],
    pub stamp_rgba: [u8; 4],
    pub community_rgba: [u8; 4],
    pub tick_rgba: [u8; 4],
    /// 0 initials, 1 group icon, 2 person icon.
    pub placeholder: u8,
    pub flags: u8,
    /// 0 none, 1 count, 2 empty dot.
    pub badge: u8,
    /// 0 none, 1 clock, 2 one tick, 3 two ticks, 4 failed.
    pub tick: u8,
    /// The trailing button's tooltip, and the end of the line kept whole when
    /// the line is cut (page rows).
    pub button_tip: String,
    pub tail: String,
    pub ring: [u8; 4],
    pub glyph_rgba: [u8; 4],
    pub tail_rgba: [u8; 4],
    pub button_rgba: [u8; 4],
    pub button_hover_rgba: [u8; 4],
    /// See [`kind`].
    pub kind: u8,
    /// See [`extra`].
    pub extra: u8,
    /// The line's leading icon: 0 none, else the icon's index plus one.
    pub glyph: u8,
    /// The trailing button's icon, the same way.
    pub button: u8,
}

/// The colours a row paints with besides its own.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Style {
    pub accent: [u8; 4],
    pub on_accent: [u8; 4],
    pub dim: [u8; 4],
    pub text: [u8; 4],
    pub surface: [u8; 4],
    pub selected_fill: [u8; 4],
    pub hover_fill: [u8; 4],
    pub selected_edge: [u8; 4],
    pub hover_edge: [u8; 4],
    pub shadow: [u8; 4],
    pub vibrant: u8,
}

/// What one frame asks of the table.
pub(crate) struct Frame {
    pub rect: Rect,
    /// Laid out but not shown: egui draws the list this frame.
    pub hidden: bool,
    pub focus: bool,
    pub offset: Option<f32>,
    pub rows: Vec<Row>,
    pub start: usize,
    pub total: usize,
    pub selected: String,
    pub style: Style,
    pub icons: [&'static [u8]; ICONS],
    pub label: String,
    /// Which list this is (see `Page`): each keeps its own scroll position.
    pub page: u8,
}

/// What the table sent back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ListEvent {
    Open(String),
    Menu(String, Pos2),
    Step(i32),
    Home,
    End,
    Page(i32),
    Enter,
    Text(String),
    Focus(bool),
    Moved,
    /// The row's trailing button.
    Button(String),
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    events: Vec<ListEvent>,
    keys: Vec<Event>,
    pending: Option<Frame>,
    last_hash: Option<u64>,
    exists: bool,
    shown: bool,
    first: usize,
    count: usize,
    offset: f32,
    responder: bool,
    /// The scroll position egui hands back after drawing the rows itself.
    egui_offset: Option<f32>,
    /// Set after a native frame: egui's rows start from the table's offset.
    handoff: bool,
    window: Range<usize>,
    typed: Option<Typed>,
    keep_focus: u8,
    menu: Option<MenuRequest>,
    host: usize,
    /// The list shown last and where each list was scrolled to.
    page: u8,
    offsets: std::collections::HashMap<u8, f32>,
}

/// A letter typed in the list, on its way to the message field.
struct Typed {
    text: String,
    focus_seen: bool,
    waited: u8,
}

struct MenuRequest {
    token: u64,
    menu: ChatMenu,
    selection: Option<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// The egui id the list holds keyboard focus under, for Tab and the arrows.
pub(crate) fn focus_id() -> Id {
    Id::unique("native-chat-list")
}

fn bridge() -> Id {
    focus_id().with("bridge")
}

/// Only live windows can host AppKit. Headless fixtures keep the egui rows.
pub fn begin(ctx: &Context) {
    // The demo can draw the egui rows, to compare them with the table's.
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_LIST").is_some() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether this window can host the table at all.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

/// Whether the table exists, so that a frame can leave the rows to it.
pub(crate) fn ready() -> bool {
    with(|state| state.exists)
}

/// The rows on screen last time: the first and how many.
pub(crate) fn visible() -> (usize, usize) {
    with(|state| (state.first, state.count))
}

pub(crate) fn offset() -> f32 {
    with(|state| state.offset)
}

/// Rows to describe around the ones on screen, kept while they still cover
/// them with room to spare so that scrolling does not rebuild them each frame.
pub(crate) fn window(first: usize, count: usize, total: usize) -> Range<usize> {
    let previous = with(|state| state.window.clone());
    let next = next_window(&previous, first, count, total);
    with(|state| state.window = next.clone());
    next
}

pub(crate) fn next_window(
    previous: &Range<usize>,
    first: usize,
    count: usize,
    total: usize,
) -> Range<usize> {
    let end = (first + count).min(total);
    let covers = previous.end <= total
        && (previous.start == 0 || previous.start + REFRESH_AT + 4 <= first)
        && (previous.end == total || end + REFRESH_AT + 4 <= previous.end)
        && previous.start <= first
        && end <= previous.end;
    if covers {
        previous.clone()
    } else {
        first.saturating_sub(MARGIN)..(end + MARGIN).min(total)
    }
}

/// Hands the table this frame's rows, or nothing to hide it.
pub(crate) fn submit(mut frame: Frame) {
    with(|state| {
        if frame.page != state.page {
            // Another list takes the table: each returns to where it was left.
            let left = state.offset;
            state.offsets.insert(state.page, left);
            frame.offset = Some(state.offsets.get(&frame.page).copied().unwrap_or(0.0));
            state.page = frame.page;
            state.last_hash = None;
        }
        state.pending = Some(frame);
    });
}

pub(crate) fn take_events() -> Vec<ListEvent> {
    with(|state| std::mem::take(&mut state.events))
}

/// Egui's rows start where the table stopped, once, after native frames.
pub(crate) fn offset_for_egui() -> Option<f32> {
    with(|state| std::mem::take(&mut state.handoff).then_some(state.offset))
}

/// What egui's own rows were scrolled to, for the table's next frame.
pub(crate) fn remember_egui_offset(offset: f32) {
    with(|state| state.egui_offset = Some(offset));
}

pub(crate) fn take_egui_offset() -> Option<f32> {
    with(|state| state.egui_offset.take())
}

/// A native frame took place: the next egui one picks its offset up.
pub(crate) fn mark_native() {
    with(|state| state.handoff = true);
}

pub(crate) fn begin_menu(menu: ChatMenu) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    with(|state| {
        state.menu = Some(MenuRequest {
            token,
            menu,
            selection: None,
        })
    });
    token
}

pub(crate) fn present_menu(ctx: &Context, mut menu: ChatMenu, at: Pos2) {
    if objc2::MainThreadMarker::new().is_none() || tracking_menu() {
        return;
    }
    let items = std::mem::take(&mut menu.items);
    let token = begin_menu(menu);
    let scale = ctx.zoom_factor();
    crate::swift_bridge::chat_menu_host().present(
        token,
        items,
        (at.x * scale).into(),
        (at.y * scale).into(),
    );
}

pub(crate) fn tracking_menu() -> bool {
    with(|state| state.menu.is_some())
}

pub(crate) fn finish_menu(token: u64, index: Option<u32>) {
    with(|state| {
        let Some(request) = state.menu.as_mut() else {
            return;
        };
        if request.token != token || request.selection.is_some() {
            return;
        }
        if let Some(index) = index {
            request.selection = Some(index as usize);
        } else {
            state.menu = None;
        }
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

pub(crate) fn apply_menu(app: &mut App) {
    let ready = with(|state| {
        let request = state.menu.as_ref()?;
        if app.accounts.get(app.active).is_none()
            || !request.menu.belongs_to(&app.core.id)
            || app.app_lock.is_locked()
            || app.dialog.is_some()
            || app.call_screen_up()
            || app.media_overlay_up()
        {
            state.menu = None;
            return None;
        }
        let index = request.selection?;
        Some((state.menu.take()?.menu, index))
    });
    if let Some((menu, index)) = ready {
        menu.apply(app, index);
    }
}

/// A letter is on its way from the list to the message field.
pub(crate) fn type_later(text: String) {
    with(|state| {
        state.typed = Some(Typed {
            text,
            focus_seen: false,
            waited: 0,
        })
    });
}

/// The next frame keeps focus on the list although a chat opened.
pub(crate) fn keep_focus() {
    with(|state| state.keep_focus = 4);
}

/// Whether the list keeps focus this frame, counting the frames down while
/// the open chat's request for the message field is still pending.
pub(crate) fn keeping_focus(composer_pending: bool) -> bool {
    with(|state| {
        if state.keep_focus == 0 {
            return false;
        }
        if composer_pending {
            state.keep_focus = 0;
            return true;
        }
        state.keep_focus -= 1;
        false
    })
}

extern "C" fn notify(kind: i32, text: *const u8, len: usize, a: f64, b: f64) {
    let text = || {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
        let bytes = unsafe { std::slice::from_raw_parts(text, len) };
        String::from_utf8_lossy(bytes).into_owned()
    };
    with(|state| {
        let event = match kind {
            1 => ListEvent::Open(text()),
            2 => ListEvent::Menu(text(), Pos2::new(a as f32, b as f32)),
            3 => ListEvent::Step(a as i32),
            4 => ListEvent::Home,
            5 => ListEvent::End,
            6 => ListEvent::Page(a as i32),
            7 => ListEvent::Enter,
            8 => ListEvent::Text(text()),
            11 => ListEvent::Focus(true),
            12 => ListEvent::Focus(false),
            13 => ListEvent::Moved,
            15 => ListEvent::Button(text()),
            9 | 10 | 14 => {
                let key = if kind == 14 { Key::Escape } else { Key::Tab };
                let modifiers = Modifiers {
                    shift: kind == 10,
                    ..Default::default()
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
                if let Some(ctx) = &state.ctx {
                    ctx.request_repaint();
                }
                return;
            }
            _ => return,
        };
        state.events.push(event);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

/// Feeds Tab and Escape from the table through the shortcuts egui owns, and
/// types the letter that moved focus from the list into the message field.
pub fn input(app: &App, input: &mut RawInput) {
    with(|state| {
        input.events.append(&mut state.keys);
        let mut done = false;
        if let Some(typed) = &mut state.typed {
            if app.focus_composer {
                typed.focus_seen = true;
            } else if typed.focus_seen {
                input
                    .events
                    .push(Event::Text(std::mem::take(&mut typed.text)));
                done = true;
            }
            typed.waited += 1;
            done |= typed.waited > 12;
            if !done && let Some(ctx) = &state.ctx {
                ctx.request_repaint();
            }
        }
        if done {
            state.typed = None;
        }
    });
}

fn hash_of(frame: &Frame) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.rows.hash(&mut hasher);
    frame.start.hash(&mut hasher);
    frame.total.hash(&mut hasher);
    frame.style.hash(&mut hasher);
    frame.label.hash(&mut hasher);
    frame.page.hash(&mut hasher);
    hasher.finish()
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or hides the table to match this frame.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    let available = app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !egui::Popup::is_any_open(ctx);
    let pending = with(|state| {
        state.host = view as usize;
        state.pending.take()
    });
    let mut state_out = FfiState::default();
    let Some(mut pending) = pending.filter(|_| available || !with(|s| s.exists)) else {
        // SAFETY: a null frame only hides the table.
        if with(|state| state.exists) {
            unsafe { fs_chat_list(view, std::ptr::null(), &raw mut state_out, notify) };
            let shown = with(|state| std::mem::take(&mut state.shown));
            if shown {
                with(|state| state.handoff = true);
            }
            with(|state| {
                state.offset = state_out.offset as f32;
                state.responder = false;
            });
        }
        return;
    };
    if !available {
        pending.hidden = true;
    }
    let hash = hash_of(&pending);
    let resend = with(|state| state.last_hash != Some(hash));
    let ffi_runs: Vec<Vec<FfiRun>> = if resend {
        pending
            .rows
            .iter()
            .map(|row| {
                row.runs
                    .iter()
                    .map(|run| FfiRun {
                        text: FfiStr::of(&run.text),
                        weight: run.weight,
                        rgba: run.rgba,
                    })
                    .collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    let ffi_dots: Vec<Vec<FfiDot>> = if resend {
        pending
            .rows
            .iter()
            .map(|row| {
                row.dots
                    .iter()
                    .map(|dot| FfiDot {
                        name: FfiStr::of(&dot.name),
                        rgba: dot.rgba,
                    })
                    .collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    let ffi_rows: Vec<FfiRow> = if resend {
        pending
            .rows
            .iter()
            .zip(ffi_runs.iter().zip(&ffi_dots))
            .map(|(row, (runs, dots))| FfiRow {
                id: FfiStr::of(&row.id),
                title: FfiStr::of(&row.title),
                stamp: FfiStr::of(&row.stamp),
                tooltip: FfiStr::of(&row.tooltip),
                access: FfiStr::of(&row.access),
                picture: FfiStr::of(&row.picture),
                initials: FfiStr::of(&row.initials),
                badge_text: FfiStr::of(&row.badge_text),
                community: FfiStr::of(&row.community),
                runs: runs.as_ptr(),
                run_count: runs.len(),
                dots: dots.as_ptr(),
                dot_count: dots.len(),
                avatar_fill: row.avatar_fill,
                name_rgba: row.name_rgba,
                stamp_rgba: row.stamp_rgba,
                community_rgba: row.community_rgba,
                tick_rgba: row.tick_rgba,
                placeholder: row.placeholder,
                flags: row.flags,
                badge: row.badge,
                tick: row.tick,
                button_tip: FfiStr::of(&row.button_tip),
                tail: FfiStr::of(&row.tail),
                ring: row.ring,
                glyph_rgba: row.glyph_rgba,
                tail_rgba: row.tail_rgba,
                button_rgba: row.button_rgba,
                button_hover_rgba: row.button_hover_rgba,
                kind: row.kind,
                extra: row.extra,
                glyph: row.glyph,
                button: row.button,
            })
            .collect()
    } else {
        Vec::new()
    };
    let ppp = ctx.pixels_per_point();
    let icons = pending.icons.map(FfiStr::of_bytes);
    let call = FfiFrame {
        x: f64::from(pending.rect.left()),
        y: f64::from(pending.rect.top()),
        w: f64::from(pending.rect.width()),
        h: f64::from(pending.rect.height()),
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
        row_start: pending.start,
        total: pending.total,
        selected: FfiStr::of(&pending.selected),
        style: pending.style,
        icons,
        label: FfiStr::of(&pending.label),
    };
    // SAFETY: eframe owns the main-thread NSView. AppKit copies every string
    // and row during the call and retains only the static callback.
    let ok = unsafe { fs_chat_list(view, &raw const call, &raw mut state_out, notify) };
    let created = with(|state| {
        let created = ok && !state.exists;
        state.exists = ok;
        if ok && resend {
            state.last_hash = Some(hash);
        }
        let shown = ok && !pending.hidden;
        if state.shown && !shown {
            state.handoff = true;
        }
        state.shown = shown;
        if ok {
            state.first = state_out.first.max(0) as usize;
            state.count = state_out.count.max(0) as usize;
            state.offset = state_out.offset as f32;
            state.responder = state_out.responder != 0;
        }
        created
    });
    if created {
        // The first frame had to draw the rows itself; the next leaves them.
        ctx.request_repaint();
    }
}

impl FfiStr {
    fn of_bytes(bytes: &'static [u8]) -> Self {
        if bytes.is_empty() {
            return Self::EMPTY;
        }
        Self {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

/// Release the old window's repaint handle and the table before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_chat_list_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// The table as drawn, premultiplied RGBA at the window's pixel scale, with its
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
        fs_chat_list_snapshot(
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
    unsafe { fs_chat_list_free(pixels) };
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

/// Where the arrows, Home, End and the page keys take the open chat in the
/// list's order: `None` leaves it as it is.
pub(crate) fn target(
    order: &[String],
    current: Option<&str>,
    event: &ListEvent,
    page: usize,
) -> Option<usize> {
    if order.is_empty() {
        return None;
    }
    let at = current.and_then(|current| order.iter().position(|chat| chat == current));
    let last = order.len() - 1;
    let next = match (event, at) {
        (ListEvent::Home, _) => 0,
        (ListEvent::End, _) => last,
        (ListEvent::Step(_), None) | (ListEvent::Page(_), None) => 0,
        (ListEvent::Step(rows), Some(at)) => at.saturating_add_signed(*rows as isize).min(last),
        (ListEvent::Page(direction), Some(at)) => at
            .saturating_add_signed(*direction as isize * page.max(1) as isize)
            .min(last),
        _ => return None,
    };
    (Some(next) != at).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Vec<String> {
        (0..30).map(|n| format!("chat-{n}")).collect()
    }

    #[test]
    fn arrows_walk_the_open_chat_and_stop_at_the_ends() {
        let order = order();
        let step =
            |current: Option<&str>, rows: i32| target(&order, current, &ListEvent::Step(rows), 8);
        assert_eq!(step(Some("chat-3"), 1), Some(4));
        assert_eq!(step(Some("chat-3"), -1), Some(2));
        assert_eq!(step(Some("chat-0"), -1), None);
        assert_eq!(step(Some("chat-29"), 1), None);
        // Nothing open: the first row, either way.
        assert_eq!(step(None, 1), Some(0));
        assert_eq!(step(None, -1), Some(0));
        assert_eq!(step(Some("gone"), 1), Some(0));
        assert_eq!(target(&order, None, &ListEvent::Step(1), 8), Some(0));
        assert_eq!(target(&[], None, &ListEvent::Step(1), 8), None);
    }

    #[test]
    fn home_end_and_pages_move_by_the_visible_rows() {
        let order = order();
        let go = |current: &str, event: ListEvent| target(&order, Some(current), &event, 8);
        assert_eq!(go("chat-12", ListEvent::Home), Some(0));
        assert_eq!(go("chat-12", ListEvent::End), Some(29));
        assert_eq!(go("chat-12", ListEvent::Page(1)), Some(20));
        assert_eq!(go("chat-12", ListEvent::Page(-1)), Some(4));
        assert_eq!(go("chat-25", ListEvent::Page(1)), Some(29));
        assert_eq!(go("chat-2", ListEvent::Page(-1)), Some(0));
        assert_eq!(go("chat-0", ListEvent::Home), None);
        assert_eq!(go("chat-29", ListEvent::End), None);
        // A window showing no rows still moves by one.
        assert_eq!(
            target(&order, Some("chat-5"), &ListEvent::Page(1), 0),
            Some(6)
        );
        assert_eq!(go("chat-5", ListEvent::Enter), None);
    }

    #[test]
    fn the_loaded_window_follows_the_scroll_without_churning() {
        let total = 400;
        let first = next_window(&(0..0), 0, 12, total);
        assert_eq!(first, 0..(12 + MARGIN));
        // A little scrolling keeps the same rows.
        assert_eq!(next_window(&first, 3, 12, total), first);
        // Reaching its edge loads the next ones around the view.
        let moved = next_window(&first, 40, 12, total);
        assert_eq!(moved, (40 - MARGIN)..(52 + MARGIN));
        assert!(moved.start <= 40 && moved.end >= 52);
        // A short list is loaded whole and stays that way.
        let all = next_window(&(0..0), 0, 12, 20);
        assert_eq!(all, 0..20);
        assert_eq!(next_window(&all, 4, 12, 20), all);
        // Fewer chats than before drop the stale window.
        assert_eq!(next_window(&(0..60), 0, 12, 20), 0..20);
    }

    #[test]
    fn rows_that_differ_hash_apart_and_equal_rows_do_not() {
        let mut a = Row {
            id: "a".into(),
            title: "Ana".into(),
            ..Default::default()
        };
        let frame = |row: &Row| Frame {
            rect: Rect::NOTHING,
            hidden: false,
            focus: false,
            offset: None,
            rows: vec![row.clone()],
            start: 0,
            total: 1,
            selected: String::new(),
            style: Style::default(),
            icons: [&[]; ICONS],
            label: String::new(),
            page: 0,
        };
        let before = hash_of(&frame(&a));
        assert_eq!(before, hash_of(&frame(&a)));
        a.badge = 1;
        assert_ne!(before, hash_of(&frame(&a)));
    }

    #[test]
    fn a_chat_menu_selection_is_bound_to_one_request_and_account() {
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let chat = crate::model::Chat::new("fixture@g.us".into(), "Fixture".into());
        app.chats.push(chat.clone());
        let request = |app: &App| begin_menu(crate::ui::chats::chat_menu(app, &chat));
        let old = request(&app);
        let current = request(&app);
        finish_menu(old, Some(0));
        apply_menu(&mut app);
        assert!(app.actions.is_empty());
        finish_menu(current, None);
        finish_menu(current, Some(0));
        apply_menu(&mut app);
        assert!(!tracking_menu());
        assert!(app.actions.is_empty());
        let other = request(&app);
        app.core.id = crate::model::AccountId("other".into());
        finish_menu(other, Some(0));
        apply_menu(&mut app);
        assert!(app.actions.is_empty());
        let token = request(&app);
        crate::swift_bridge::chat_menu_emit(token, Some(0));
        finish_menu(token, Some(1));
        apply_menu(&mut app);
        apply_menu(&mut app);
        assert_eq!(app.actions, [crate::model::Action::MarkUnread(chat.id)]);
        close();
    }

    #[test]
    fn a_typed_letter_waits_for_the_message_field_to_take_focus() {
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        type_later("é".into());
        let mut frame = RawInput::default();
        // Focus not asked for yet.
        app.focus_composer = false;
        input(&app, &mut frame);
        assert!(frame.events.is_empty());
        // The request is pending: still waiting for the field.
        app.focus_composer = true;
        input(&app, &mut frame);
        assert!(frame.events.is_empty());
        // The field took focus: the letter goes in once.
        app.focus_composer = false;
        input(&app, &mut frame);
        assert_eq!(frame.events, vec![Event::Text("é".into())]);
        let mut later = RawInput::default();
        input(&app, &mut later);
        assert!(later.events.is_empty());
        close();
    }

    #[test]
    fn keeping_focus_expires_when_no_chat_asks_for_the_field() {
        close();
        keep_focus();
        assert!(keeping_focus(true));
        assert!(!keeping_focus(true));
        keep_focus();
        for _ in 0..4 {
            assert!(!keeping_focus(false));
        }
        assert!(!keeping_focus(true));
    }

    #[test]
    fn tab_and_escape_from_the_table_reach_egui_as_key_presses() {
        close();
        notify(9, std::ptr::null(), 0, 0.0, 0.0);
        notify(10, std::ptr::null(), 0, 0.0, 0.0);
        notify(14, std::ptr::null(), 0, 0.0, 0.0);
        notify(8, "x".as_ptr(), 1, 0.0, 0.0);
        notify(1, "chat-7".as_ptr(), 6, 0.0, 0.0);
        let keys = with(|state| std::mem::take(&mut state.keys));
        let seen: Vec<_> = keys
            .iter()
            .filter_map(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, modifiers.shift)),
                _ => None,
            })
            .collect();
        assert_eq!(
            seen,
            [(Key::Tab, false), (Key::Tab, true), (Key::Escape, false)]
        );
        assert_eq!(
            take_events(),
            vec![
                ListEvent::Text("x".into()),
                ListEvent::Open("chat-7".into())
            ]
        );
        close();
    }
}
