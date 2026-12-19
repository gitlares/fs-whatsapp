//! SPIKE: the message history as one AppKit text view (`history.m`), behind
//! `FS_WHATS_NATIVE_HISTORY_SPIKE=1` in the demo build and for a text-only
//! chat. egui still lays the screen out and reserves the transcript's rectangle
//! (the one `App::selection_view` already tracks); AppKit draws the bubbles and
//! scrolls, anchored at the bottom, and selects across rows. The rows are plain
//! data: Rust hands the newest ones first and older ones when AppKit asks.
//! Nothing here runs without the `demo` feature, and the default behaviour is
//! untouched.

/// Synthetic, deterministic chat content shared by the native spike and the
/// egui baseline (`--demo-page history-spike`), so both draw the same text.
#[cfg(feature = "demo")]
pub mod synthetic {
    /// Messages in the whole synthetic chat.
    pub const TOTAL: usize = 5_000;
    /// Seconds between two messages.
    const STEP: i64 = 540;

    const WORDS: &[&str] = &[
        "hola",
        "vale",
        "mañana",
        "reunión",
        "revisamos",
        "el",
        "diseño",
        "con",
        "calma",
        "gracias",
        "enviado",
        "llego",
        "tarde",
        "foto",
        "archivo",
        "perfecto",
        "no",
        "sé",
        "si",
        "podemos",
        "ver",
        "lo",
        "después",
        "café",
        "trabajo",
        "proyecto",
        "cambio",
        "versión",
        "pronto",
        "ok",
        "😀",
        "claro",
        "te",
        "aviso",
        "luego",
        "semana",
        "próxima",
        "listo",
        "dime",
        "algo",
    ];

    fn hash(mut x: u64) -> u64 {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// Message `index` of the chat (0 is the oldest): who sent it, when, what.
    pub fn message(index: usize, now: i64) -> (bool, i64, String) {
        let h = hash(index as u64);
        let own = h & 1 == 1;
        let long = (h >> 8) % 10;
        let count = match long {
            0..=4 => 1 + (h >> 16) % 4,
            5..=8 => 6 + (h >> 16) % 14,
            _ => 24 + (h >> 16) % 40,
        };
        let mut text = String::new();
        for word in 0..count {
            if word > 0 {
                text.push(' ');
            }
            text.push_str(WORDS[(hash(h ^ word) % WORDS.len() as u64) as usize]);
        }
        if (h >> 40).is_multiple_of(23) {
            text.push_str("\nsegunda línea del mensaje");
        }
        let age = (TOTAL - index) as i64 * STEP + (h >> 50) as i64 % 120;
        (own, now - age, text)
    }
}

#[cfg(feature = "demo")]
mod native {
    use super::synthetic;
    use crate::app::App;
    use crate::macos::chat_list::FfiStr;
    use crate::model::Page;
    use egui::{Color32, Context};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{cell::Cell, cell::RefCell, ffi::c_void};

    /// Rows handed over first, the newest ones.
    const FIRST: usize = 4_000;
    /// Rows handed over each time AppKit asks for older ones.
    const CHUNK: usize = 500;

    #[repr(C)]
    struct FfiItem {
        text: FfiStr,
        ts: i64,
        from_me: u8,
    }

    #[repr(C)]
    struct FfiFrame {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        ppp: f64,
        inset_top: f64,
        inset_bottom: f64,
        hidden: u8,
        reset: u8,
        chip: FfiChip,
        holes: *const FfiHole,
        hole_count: usize,
        append: *const FfiItem,
        append_count: usize,
        prepend: *const FfiItem,
        prepend_count: usize,
        background: [u8; 4],
        bubble_in: [u8; 4],
        bubble_out: [u8; 4],
        text: [u8; 4],
        dim: [u8; 4],
        pill: [u8; 4],
        pill_text: [u8; 4],
    }

    #[repr(C)]
    struct FfiChip {
        shown: u8,
        glass: [f64; 4],
        avatar: [f64; 4],
        radius: f64,
        title: FfiStr,
        subtitle: FfiStr,
        picture: FfiStr,
        initials: FfiStr,
        fill: [u8; 4],
        text: [u8; 4],
        sub: [u8; 4],
        on_avatar: [u8; 4],
    }

    #[repr(C)]
    struct FfiHole {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        radius: f64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct FfiState {
        offset: f64,
        max_offset: f64,
        messages: i64,
        at_bottom: u8,
        exists: u8,
    }

    type Notify = extern "C" fn(i32, i64);

    unsafe extern "C" {
        fn fs_history(
            view: *mut c_void,
            frame: *const FfiFrame,
            state: *mut FfiState,
            notify: Notify,
        ) -> bool;
        fn fs_history_remove(view: *mut c_void);
    }

    #[derive(Default)]
    struct State {
        host: usize,
        /// The oldest synthetic message handed over so far.
        lowest: Option<usize>,
        now: i64,
        ctx: Option<Context>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
        static HOLES: RefCell<Vec<(egui::Rect, f32)>> = const { RefCell::new(Vec::new()) };
        static CHIP: RefCell<Option<super::Chip>> = const { RefCell::new(None) };
        static UNDER: Cell<f32> = const { Cell::new(0.0) };
        static COVERING: Cell<bool> = const { Cell::new(false) };
        static WANTS_OLDER: Cell<bool> = const { Cell::new(false) };
    }

    extern "C" fn notify(kind: i32, _value: i64) {
        if kind == 1 {
            WANTS_OLDER.set(true);
            if let Some(ctx) = STATE.with_borrow(|state| state.ctx.clone()) {
                ctx.request_repaint();
            }
        }
    }

    /// The header's title chip, which the native history draws as system glass
    /// over the messages. Registered each frame, taken by `sync`.
    pub fn chip(chip: super::Chip) {
        CHIP.with_borrow_mut(|slot| *slot = Some(chip));
    }

    /// A rectangle egui draws itself (the header's title, the hint under the
    /// composer): the native history leaves it uncovered, and the wallpaper and
    /// egui's own drawing show there. Registered each frame, taken by `sync`.
    pub fn hole(rect: egui::Rect, radius: f32) {
        if COVERING.get() {
            HOLES.with_borrow_mut(|holes| holes.push((rect, radius)));
        }
    }

    /// The header's height, which the transcript scrolls under on a vibrant window.
    pub fn note_under(height: f32) {
        UNDER.set(height);
    }

    /// Whether the native history is drawing over the transcript this frame.
    pub fn covering() -> bool {
        COVERING.get()
    }

    fn enabled() -> bool {
        std::env::var_os("FS_WHATS_NATIVE_HISTORY_SPIKE").is_some_and(|value| value == "1")
    }

    fn rgba(color: Color32) -> [u8; 4] {
        color.to_srgba_unmultiplied()
    }

    fn items(range: std::ops::Range<usize>, now: i64) -> Vec<(bool, i64, String)> {
        range.map(|index| synthetic::message(index, now)).collect()
    }

    fn ffi(rows: &[(bool, i64, String)]) -> Vec<FfiItem> {
        rows.iter()
            .map(|(own, ts, text)| FfiItem {
                text: FfiStr::of(text),
                ts: *ts,
                from_me: u8::from(*own),
            })
            .collect()
    }

    /// Called after layout: hosts, moves or hides the history over the
    /// transcript's rectangle.
    pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
        if !enabled() || objc2::MainThreadMarker::new().is_none() {
            return;
        }
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return;
        };
        let view = handle.ns_view.as_ptr();
        let rect = *app
            .selection_view
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let available = app.accounts.get(app.active).is_some()
            && app.page == Page::Chats
            && app.open_chat.is_some()
            && !app.app_lock.is_locked()
            && app.dialog.is_none()
            && !app.call_screen_up()
            && !egui::Popup::is_any_open(ctx);
        COVERING.set(available && rect.is_some());
        let Some(rect) = rect else {
            return;
        };
        let (first, now) = STATE.with_borrow_mut(|state| {
            state.host = view as usize;
            if state.ctx.is_none() {
                state.ctx = Some(ctx.clone());
                state.now = crate::util::now();
            }
            (state.lowest.is_none(), state.now)
        });
        let older = WANTS_OLDER.replace(false);
        let lowest = STATE.with_borrow(|state| state.lowest);
        let (reset, append, prepend) = if first {
            (
                true,
                items(synthetic::TOTAL - FIRST..synthetic::TOTAL, now),
                Vec::new(),
            )
        } else if let (true, Some(lowest)) = (older, lowest.filter(|lowest| *lowest > 0)) {
            let from = lowest.saturating_sub(CHUNK);
            (false, Vec::new(), items(from..lowest, now))
        } else {
            (false, Vec::new(), Vec::new())
        };
        if first {
            STATE.with_borrow_mut(|state| state.lowest = Some(synthetic::TOTAL - FIRST));
        } else if !prepend.is_empty() {
            let from = lowest.unwrap_or(0).saturating_sub(CHUNK);
            STATE.with_borrow_mut(|state| state.lowest = Some(from));
        }
        let holes: Vec<FfiHole> = HOLES
            .with_borrow_mut(std::mem::take)
            .iter()
            .map(|(rect, radius)| FfiHole {
                x: f64::from(rect.min.x),
                y: f64::from(rect.min.y),
                w: f64::from(rect.width()),
                h: f64::from(rect.height()),
                radius: f64::from(*radius),
            })
            .collect();
        let chip_data = CHIP.with_borrow_mut(Option::take);
        let rect4 = |rect: egui::Rect| {
            [
                f64::from(rect.min.x),
                f64::from(rect.min.y),
                f64::from(rect.width()),
                f64::from(rect.height()),
            ]
        };
        let chip = match &chip_data {
            Some(data) => FfiChip {
                shown: 1,
                glass: rect4(data.glass),
                avatar: rect4(data.avatar),
                radius: f64::from(data.radius),
                title: FfiStr::of(&data.title),
                subtitle: FfiStr::of(&data.subtitle),
                picture: data.picture.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
                initials: FfiStr::of(&data.initials),
                fill: rgba(data.fill),
                text: rgba(data.text),
                sub: rgba(data.sub),
                on_avatar: [255, 255, 255, 255],
            },
            None => FfiChip {
                shown: 0,
                glass: [0.0; 4],
                avatar: [0.0; 4],
                radius: 0.0,
                title: FfiStr::EMPTY,
                subtitle: FfiStr::EMPTY,
                picture: FfiStr::EMPTY,
                initials: FfiStr::EMPTY,
                fill: [0; 4],
                text: [0; 4],
                sub: [0; 4],
                on_avatar: [0; 4],
            },
        };
        let palette = &app.palette;
        let (append_items, prepend_items) = (ffi(&append), ffi(&prepend));
        // Out under the header above and the composer below.
        let under = UNDER.get().max(0.0);
        let bottom = (ctx.content_rect().bottom() - rect.max.y).max(0.0);
        let frame = FfiFrame {
            x: f64::from(rect.min.x),
            y: f64::from(rect.min.y - under),
            w: f64::from(rect.width()),
            h: f64::from(rect.height() + under + bottom),
            inset_top: f64::from(under),
            inset_bottom: f64::from(bottom),
            ppp: f64::from(ctx.pixels_per_point()),
            hidden: u8::from(!available),
            reset: u8::from(reset),
            chip,
            holes: holes.as_ptr(),
            hole_count: holes.len(),
            append: append_items.as_ptr(),
            append_count: append_items.len(),
            prepend: prepend_items.as_ptr(),
            prepend_count: prepend_items.len(),
            background: rgba(palette.chat),
            bubble_in: rgba(palette.bubble_in),
            bubble_out: rgba(palette.bubble_out),
            text: rgba(palette.text),
            dim: rgba(palette.secondary),
            pill: rgba(palette.surface),
            pill_text: rgba(palette.secondary),
        };
        let mut state = FfiState::default();
        // SAFETY: the pointers name locals that outlive the call, and the view
        // is the live window's content view.
        unsafe { fs_history(view, &raw const frame, &raw mut state, notify) };
    }

    /// Releases the view before the window goes.
    pub fn close() {
        let host = STATE.with_borrow_mut(std::mem::take);
        if host.host != 0 && objc2::MainThreadMarker::new().is_some() {
            // SAFETY: the view lives as long as the window being closed.
            unsafe { fs_history_remove(host.host as *mut c_void) };
        }
    }
}

#[cfg(feature = "demo")]
pub use native::{chip, close, covering, hole, note_under, sync};

/// What the native title chip shows (plain data, egui points).
#[cfg(feature = "demo")]
pub struct Chip {
    pub glass: egui::Rect,
    pub avatar: egui::Rect,
    pub title: String,
    pub subtitle: String,
    pub picture: Option<String>,
    pub initials: String,
    pub fill: egui::Color32,
    pub text: egui::Color32,
    pub sub: egui::Color32,
    pub radius: f32,
    pub two_lines: bool,
}

/// Without the demo feature there is no spike.
#[cfg(not(feature = "demo"))]
pub fn sync(_app: &crate::app::App, _ctx: &egui::Context, _frame: &eframe::Frame) {}

/// Without the demo feature there is no spike.
#[cfg(not(feature = "demo"))]
pub fn close() {}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::synthetic;

    #[test]
    fn the_synthetic_chat_is_deterministic_ordered_and_mixed() {
        let now = 1_800_000_000;
        let all: Vec<_> = (0..synthetic::TOTAL)
            .map(|index| synthetic::message(index, now))
            .collect();
        assert_eq!(
            all,
            (0..synthetic::TOTAL)
                .map(|i| synthetic::message(i, now))
                .collect::<Vec<_>>()
        );
        assert!(all.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert!(all.iter().all(|row| row.1 <= now));
        assert!(all.iter().any(|row| row.0) && all.iter().any(|row| !row.0));
        let lengths: std::collections::BTreeSet<_> =
            all.iter().map(|row| row.2.len() / 40).collect();
        assert!(lengths.len() > 5, "message heights must vary");
    }
}
