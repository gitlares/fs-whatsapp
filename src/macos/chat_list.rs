//! The main chat list as an AppKit table. Rust still owns the chats, the
//! selection, the focus and every action: Rust reserves the list's rectangle,
//! describes the rows near the ones on screen, and AppKit draws them in
//! reused row views and scrolls them. Clicks and keys come back as events that
//! `ui::chats` turns into the same `Action`s other pages use.
use super::ControlInput;
use crate::app::App;
use crate::macos::WindowHost;
use crate::ui::chats::ChatMenu;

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
    voice_tip: FfiStr,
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
    account_picture: FfiStr,
    account_name: FfiStr,
    account_fill: [u8; 4],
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
    headings: [usize; 3],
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
    pub const HEADING: u8 = 3;
    pub const CONTACT: u8 = 4;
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
    /// Voice button on a new-call contact, before its video button.
    pub voice_tip: String,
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
    pub account_picture: String,
    pub account_name: String,
    pub account_fill: [u8; 4],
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
    pub rect: [f32; 4],
    /// Laid out but not shown: the list is covered.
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
    /// Search section headings use one-based indices. Zero indicates an absent section.
    pub headings: [usize; 3],
}

/// What the table sent back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ListEvent {
    Open(String),
    Menu(String, [f32; 2]),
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
    Voice(String),
}

#[derive(Default)]
struct State {
    events: Vec<ListEvent>,
    keys: Vec<ControlInput>,
    pending: Option<Frame>,
    last_hash: Option<u64>,
    exists: bool,
    first: usize,
    count: usize,
    offset: f32,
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
    account: crate::model::AccountId,
    chat: Option<String>,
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

/// Whether the table exists, so that a frame can leave the rows to it.
#[cfg(feature = "demo")]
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
    let first = first.min(total.saturating_sub(count));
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
            frame
                .offset
                .get_or_insert_with(|| state.offsets.get(&frame.page).copied().unwrap_or(0.0));
            state.page = frame.page;
            state.last_hash = None;
        }
        state.pending = Some(frame);
    });
}

pub(crate) fn take_events() -> Vec<ListEvent> {
    with(|state| std::mem::take(&mut state.events))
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

pub(crate) fn present_menu(scale: f32, mut menu: ChatMenu, at: [f32; 2]) {
    if objc2::MainThreadMarker::new().is_none() || tracking_menu() {
        return;
    }
    let items = std::mem::take(&mut menu.items);
    let token = begin_menu(menu);
    crate::swift_bridge::chat_menu_host().present(
        token,
        items,
        (at[0] * scale).into(),
        (at[1] * scale).into(),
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
        super::wake_process();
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
pub(crate) fn type_later(app: &App, text: String) {
    with(|state| {
        if let Some(typed) = &mut state.typed
            && typed.account == app.core.id
            && typed.chat == app.open_chat
        {
            typed.text.push_str(&text);
            return;
        }
        state.typed = Some(Typed {
            account: app.core.id.clone(),
            chat: app.open_chat.clone(),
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
            2 => ListEvent::Menu(text(), [a as f32, b as f32]),
            3 => ListEvent::Step(a as i32),
            4 => ListEvent::Home,
            5 => ListEvent::End,
            6 => ListEvent::Page(a as i32),
            7 => ListEvent::Enter,
            8 => ListEvent::Text(text()),
            11 => ListEvent::Focus(true),
            12 => ListEvent::Focus(false),
            13 => {
                state.first = a as usize;
                state.count = b as usize;
                ListEvent::Moved
            }
            15 => ListEvent::Button(text()),
            16 => ListEvent::Voice(text()),
            14 => {
                state.keys.push(ControlInput::Escape);
                super::wake_process();
                return;
            }
            _ => return,
        };
        state.events.push(event);
        super::wake_process();
    });
}

/// Forwards Escape from the table to the window and
/// types the letter that moved focus from the list into the message field.
pub(crate) fn input(app: &App, mut deliver: impl FnMut(ControlInput)) {
    with(|state| {
        for key in state.keys.drain(..) {
            deliver(key);
        }
        let mut done = false;
        if let Some(typed) = &mut state.typed {
            if typed.account != app.core.id
                || typed.chat != app.open_chat
                || app.app_lock.is_locked()
                || app.dialog.is_some()
                || app.media_overlay_up()
                || app.call_screen_up()
            {
                state.typed = None;
                return;
            }
            if app.focus_composer {
                typed.focus_seen = true;
            } else if typed.focus_seen {
                deliver(ControlInput::Text(std::mem::take(&mut typed.text)));
                done = true;
            }
            typed.waited += 1;
            done |= typed.waited > 12;
            if !done {
                super::wake_process();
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
    frame.headings.hash(&mut hasher);
    hasher.finish()
}

/// Called after layout: shows, moves or hides the table to match this frame.
pub fn sync(app: &App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let Some(view) = host.view() else {
        return;
    };
    let available = app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !popup;
    let pending = with(|state| {
        state.host = view as usize;
        state.pending.take()
    });
    let mut state_out = FfiState::default();
    let Some(mut pending) = pending.filter(|_| available || !with(|s| s.exists)) else {
        // SAFETY: a null frame only hides the table.
        if with(|state| state.exists) {
            unsafe { fs_chat_list(view, std::ptr::null(), &raw mut state_out, notify) };
            with(|state| {
                state.offset = state_out.offset as f32;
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
                voice_tip: FfiStr::of(&row.voice_tip),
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
                account_picture: FfiStr::of(&row.account_picture),
                account_name: FfiStr::of(&row.account_name),
                account_fill: row.account_fill,
            })
            .collect()
    } else {
        Vec::new()
    };
    let icons = pending.icons.map(FfiStr::of_bytes);
    let call = FfiFrame {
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
        row_start: pending.start,
        total: pending.total,
        selected: FfiStr::of(&pending.selected),
        style: pending.style,
        icons,
        label: FfiStr::of(&pending.label),
        headings: pending.headings,
    };
    // SAFETY: host borrows the main-thread NSView. AppKit copies every string
    // and row during the call and retains only the static callback.
    let ok = unsafe { fs_chat_list(view, &raw const call, &raw mut state_out, notify) };
    let created = with(|state| {
        let created = ok && !state.exists;
        state.exists = ok;
        if ok && resend {
            state.last_hash = Some(hash);
        }
        if ok {
            state.first = state_out.first.max(0) as usize;
            state.count = state_out.count.max(0) as usize;
            state.offset = state_out.offset as f32;
        }
        created
    });
    if created {
        // The first frame now has a measured viewport and actual row count.
        super::wake_process();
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
            rect: [0.0; 4],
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
            headings: [0; 3],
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
    fn scrolling_rebuilds_only_the_requested_window_and_clamps_a_shorter_result_set() {
        close();
        notify(13, std::ptr::null(), 0, 760.0, 12.0);
        let (first, count) = visible();
        assert_eq!((first, count), (760, 12));
        let range = window(first, count, 4_000);
        assert!(range.contains(&760) && range.contains(&771));
        assert!(range.len() <= count + 2 * MARGIN);
        assert_eq!(window(first, count, 7), 0..7);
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
        type_later(&app, "é".into());
        let mut frame = Vec::new();
        // Focus not asked for yet.
        app.focus_composer = false;
        input(&app, |event| frame.push(event));
        assert!(frame.is_empty());
        // The request is pending: still waiting for the field.
        app.focus_composer = true;
        input(&app, |event| frame.push(event));
        assert!(frame.is_empty());
        // The field took focus: the letter goes in once.
        app.focus_composer = false;
        input(&app, |event| frame.push(event));
        assert_eq!(frame, vec![ControlInput::Text("é".into())]);
        let mut later = Vec::new();
        input(&app, |event| later.push(event));
        assert!(later.is_empty());
        close();
    }

    #[test]
    fn buffered_typing_is_never_inserted_in_another_conversation() {
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.open_chat = Some("first".into());
        type_later(&app, "a".into());
        type_later(&app, "b".into());
        assert_eq!(
            with(|state| state.typed.as_ref().unwrap().text.clone()),
            "ab"
        );
        app.focus_composer = true;
        input(&app, |_| panic!("pending focus"));
        app.focus_composer = false;
        app.open_chat = Some("second".into());
        input(&app, |_| panic!("stale input"));
        assert!(with(|state| state.typed.is_none()));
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
    fn escape_and_row_events_from_the_table_preserve_order() {
        close();
        notify(14, std::ptr::null(), 0, 0.0, 0.0);
        notify(8, "x".as_ptr(), 1, 0.0, 0.0);
        notify(1, "chat-7".as_ptr(), 6, 0.0, 0.0);
        let keys = with(|state| std::mem::take(&mut state.keys));
        assert_eq!(keys, [ControlInput::Escape]);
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
