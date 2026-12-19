//! Settings sections as native macOS forms (`settings.m`): inset grouped cards
//! whose rows hold AppKit's own switches, pop-up buttons, text fields, buttons
//! and steppers. `ui::settings` still describes every row, owns every value
//! and applies every change as the egui rows did; it lays the page out and
//! scrolls it, reserves each card's rectangle (the height AppKit measures for
//! the width) and says where the card is and how much of it shows. Headless
//! fixtures, the demo with `FS_WHATS_EGUI_SETTINGS`, and sections whose rows
//! have no native form keep egui's rows, which stay the reference.
use egui::{Context, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

/// Cards a page can hold: one per section.
pub(crate) const SLOTS: usize = 12;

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
}

#[repr(C)]
struct FfiCtl {
    kind: u8,
    on: u8,
    enabled: u8,
    secure: u8,
    selected: i32,
    epoch: u32,
    text: FfiStr,
    hint: FfiStr,
    access: FfiStr,
    items: *const FfiStr,
    item_count: usize,
    width: f64,
}

#[repr(C)]
struct FfiRow {
    title: FfiStr,
    desc: FfiStr,
    vertical: u8,
    note: u8,
    ctls: *const FfiCtl,
    ctl_count: usize,
}

#[repr(C)]
struct FfiFrame {
    rect: [f64; 4],
    clip: [f64; 4],
    signature: u64,
    ppp: f64,
    hidden: u8,
    rows: *const FfiRow,
    count: usize,
}

type Notify = extern "C" fn(i32, i32, i32, i32, i64, *const u8, usize);

unsafe extern "C" {
    fn fs_settings(host: *mut c_void, slot: i32, frame: *const FfiFrame, notify: Notify) -> bool;
    fn fs_settings_measure(rows: *const FfiRow, count: usize, width: f64) -> f64;
    fn fs_settings_remove(host: *mut c_void);
    #[cfg(feature = "demo")]
    fn fs_settings_probe(step: i32, out: *mut u8, cap: usize) -> bool;
    #[cfg(feature = "demo")]
    fn fs_settings_snapshot(
        slot: i32,
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
        host: *mut c_void,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_settings_free(rgba: *mut u8);
}

/// What one control is.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) enum Kind {
    Switch {
        on: bool,
    },
    Popup {
        items: Vec<String>,
        selected: i32,
    },
    Text {
        value: String,
        hint: String,
        secure: bool,
    },
    Button {
        title: String,
    },
    /// A value read beside up and down arrows.
    Stepper {
        text: String,
    },
}

/// One control at the right of a row.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Ctl {
    pub kind: Kind,
    pub enabled: bool,
    /// Changes when the view must set the text anew, even in a secure field.
    pub epoch: u32,
    /// What a screen reader calls it, when not the row's title.
    pub access: String,
    /// Points, for pop-up buttons and text fields.
    pub width: u32,
}

impl Ctl {
    pub fn new(kind: Kind) -> Self {
        let width = match kind {
            Kind::Popup { .. } => 200,
            Kind::Text { .. } => 220,
            _ => 0,
        };
        Self {
            kind,
            enabled: true,
            epoch: 0,
            access: String::new(),
            width,
        }
    }

    pub fn width(mut self, width: u32) -> Self {
        self.width = width;
        self
    }

    pub fn epoch(mut self, epoch: u32) -> Self {
        self.epoch = epoch;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn access(mut self, access: impl Into<String>) -> Self {
        self.access = access.into();
        self
    }
}

/// One row of a card: text on the left, controls on the right.
#[derive(Clone, Debug, PartialEq, Hash, Default)]
pub(crate) struct Row {
    pub title: String,
    pub desc: String,
    /// Controls stack instead of sitting side by side.
    pub vertical: bool,
    /// Only text, across the card.
    pub note: bool,
    pub ctls: Vec<Ctl>,
}

/// What the person did to a control.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Switch(bool),
    /// An item picked, or a button pressed (a stepper's 0 is down, 1 is up).
    Index(usize),
    Text {
        value: String,
        finished: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Event {
    pub slot: usize,
    pub row: usize,
    pub ctl: usize,
    pub change: Change,
}

/// What one frame asks of a card.
pub(crate) struct Frame {
    pub slot: usize,
    pub rect: Rect,
    pub clip: Rect,
    /// Laid out but not shown: a dialog is over the page.
    pub hidden: bool,
    pub rows: Vec<Row>,
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    events: Vec<Event>,
    pending: [Option<Frame>; SLOTS],
    exists: [bool; SLOTS],
    host: usize,
    measured: Vec<((u64, u32), f32)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn bridge() -> egui::Id {
    egui::Id::unique("native-settings-bridge")
}

/// Only live windows can host AppKit. Headless fixtures keep the egui rows.
pub fn begin(ctx: &Context) {
    // The demo can draw the egui rows, to compare them with AppKit's.
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_SETTINGS").is_some() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether this window can host the forms at all.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

pub(crate) fn take_events() -> Vec<Event> {
    with(|state| std::mem::take(&mut state.events))
}

fn text(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
}

extern "C" fn notify(
    slot: i32,
    row: i32,
    ctl: i32,
    kind: i32,
    value: i64,
    string: *const u8,
    len: usize,
) {
    let change = match kind {
        0 => Change::Switch(value != 0),
        1 => Change::Index(value.max(0) as usize),
        2 | 3 => Change::Text {
            value: text(string, len),
            finished: kind == 3,
        },
        _ => return,
    };
    with(|state| {
        state.events.push(Event {
            slot: slot.max(0) as usize,
            row: row.max(0) as usize,
            ctl: ctl.max(0) as usize,
            change,
        });
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

/// Hands the card this frame's rows.
pub(crate) fn submit(frame: Frame) {
    with(|state| {
        let slot = frame.slot;
        state.pending[slot] = Some(frame);
    });
}

/// Owned C strings for one set of rows, alive for the call that reads them.
struct Ffi {
    rows: Vec<FfiRow>,
    // Kept so the pointers above stay valid.
    _ctls: Vec<Vec<FfiCtl>>,
    _items: Vec<Vec<Vec<FfiStr>>>,
}

fn ffi(rows: &[Row]) -> Ffi {
    let items: Vec<Vec<Vec<FfiStr>>> = rows
        .iter()
        .map(|row| {
            row.ctls
                .iter()
                .map(|ctl| match &ctl.kind {
                    Kind::Popup { items, .. } => {
                        items.iter().map(|item| FfiStr::of(item)).collect()
                    }
                    _ => Vec::new(),
                })
                .collect()
        })
        .collect();
    let empty = FfiStr::of("");
    let ctls: Vec<Vec<FfiCtl>> = rows
        .iter()
        .zip(&items)
        .map(|(row, row_items)| {
            row.ctls
                .iter()
                .zip(row_items)
                .map(|(ctl, ctl_items)| {
                    let mut out = FfiCtl {
                        kind: 0,
                        on: 0,
                        enabled: u8::from(ctl.enabled),
                        secure: 0,
                        selected: -1,
                        epoch: ctl.epoch,
                        text: empty,
                        hint: empty,
                        access: FfiStr::of(&ctl.access),
                        items: ctl_items.as_ptr(),
                        item_count: ctl_items.len(),
                        width: f64::from(ctl.width),
                    };
                    match &ctl.kind {
                        Kind::Switch { on } => {
                            out.kind = 0;
                            out.on = u8::from(*on);
                        }
                        Kind::Popup { selected, .. } => {
                            out.kind = 1;
                            out.selected = *selected;
                        }
                        Kind::Text {
                            value,
                            hint,
                            secure,
                        } => {
                            out.kind = 2;
                            out.text = FfiStr::of(value);
                            out.hint = FfiStr::of(hint);
                            out.secure = u8::from(*secure);
                        }
                        Kind::Button { title } => {
                            out.kind = 3;
                            out.text = FfiStr::of(title);
                        }
                        Kind::Stepper { text } => {
                            out.kind = 4;
                            out.text = FfiStr::of(text);
                        }
                    }
                    out
                })
                .collect()
        })
        .collect();
    let out_rows = rows
        .iter()
        .zip(&ctls)
        .map(|(row, row_ctls)| FfiRow {
            title: FfiStr::of(&row.title),
            desc: FfiStr::of(&row.desc),
            vertical: u8::from(row.vertical),
            note: u8::from(row.note),
            ctls: row_ctls.as_ptr(),
            ctl_count: row_ctls.len(),
        })
        .collect();
    Ffi {
        rows: out_rows,
        _ctls: ctls,
        _items: items,
    }
}

/// The points per AppKit point: egui's zoom over the window's backing scale.
pub(crate) fn scale(ctx: &Context) -> f32 {
    let native = ctx
        .input(|input| input.viewport().native_pixels_per_point)
        .unwrap_or_else(|| ctx.pixels_per_point());
    (ctx.pixels_per_point() / native.max(0.1)).max(0.1)
}

/// The signature of a set of rows, as the view redraws on a change of it.
pub(crate) fn signature(rows: &[Row]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rows.hash(&mut hasher);
    hasher.finish()
}

/// The height, in egui points, AppKit lays `rows` out at `width` egui points.
/// Equal rows at an equal width measure once.
pub(crate) fn measure(ctx: &Context, rows: &[Row], width: f32) -> f32 {
    let scale = scale(ctx);
    let key = (
        signature(rows),
        (width * 100.0) as u32 ^ (scale * 1000.0) as u32,
    );
    if let Some(height) = with(|state| {
        state
            .measured
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, height)| *height)
    }) {
        return height;
    }
    let height = if objc2::MainThreadMarker::new().is_some() {
        let ffi = ffi(rows);
        // SAFETY: the rows and the strings they point at outlive the call.
        let native = unsafe {
            fs_settings_measure(ffi.rows.as_ptr(), ffi.rows.len(), f64::from(width * scale))
        };
        native as f32 / scale
    } else {
        rows.len() as f32 * 44.0
    };
    with(|state| {
        if state.measured.len() > 64 {
            state.measured.clear();
        }
        state.measured.push((key, height));
    });
    height
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or hides the cards to match this frame.
pub fn sync(ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    with(|state| state.host = view as usize);
    for slot in 0..SLOTS {
        sync_slot(ctx, view, slot);
    }
}

fn sync_slot(ctx: &Context, view: *mut c_void, slot: usize) {
    let pending = with(|state| state.pending[slot].take());
    let Some(pending) = pending else {
        if with(|state| state.exists[slot]) {
            // SAFETY: a null frame only hides the card.
            unsafe { fs_settings(view, slot as i32, std::ptr::null(), notify) };
        }
        return;
    };
    let ffi = ffi(&pending.rows);
    let rect = |rect: Rect| {
        [
            f64::from(rect.left()),
            f64::from(rect.top()),
            f64::from(rect.width()),
            f64::from(rect.height()),
        ]
    };
    let mut signature = signature(&pending.rows);
    signature ^= u64::from(ctx.pixels_per_point().to_bits()) << 16;
    let call = FfiFrame {
        rect: rect(pending.rect),
        clip: rect(pending.clip),
        signature,
        ppp: f64::from(ctx.pixels_per_point()),
        hidden: u8::from(pending.hidden),
        rows: ffi.rows.as_ptr(),
        count: ffi.rows.len(),
    };
    // SAFETY: eframe owns the main-thread NSView. AppKit copies every string
    // during the call and retains only the static callback.
    let ok = unsafe { fs_settings(view, slot as i32, &raw const call, notify) };
    let created = with(|state| {
        let created = ok && !state.exists[slot];
        state.exists[slot] = ok;
        created
    });
    if created {
        ctx.request_repaint();
    }
}

/// Release the old window's repaint handle and the cards before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the views live as long as the window being closed.
        unsafe { fs_settings_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// Drives the cards' own controls for the demo's checks and says what it
/// found. Never used by default.
#[cfg(feature = "demo")]
pub fn probe(step: i32) -> String {
    let mut out = [0u8; 240];
    // SAFETY: the buffer is as long as the capacity says.
    unsafe { fs_settings_probe(step, out.as_mut_ptr(), out.len()) };
    let end = out.iter().position(|&byte| byte == 0).unwrap_or(out.len());
    String::from_utf8_lossy(&out[..end]).into_owned()
}

/// The cards as drawn, premultiplied RGBA at the window's pixel scale, with
/// their origin in the window's pixels. For the demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Vec<(image::RgbaImage, i64, i64)> {
    let host = with(|state| state.host);
    if host == 0 {
        return Vec::new();
    }
    (0..SLOTS as i32)
        .filter_map(|slot| {
            let (mut pixels, mut width, mut height, mut x, mut y) =
                (std::ptr::null_mut(), 0, 0, 0, 0);
            // SAFETY: the pointers name locals; the buffer is freed below.
            let drawn = unsafe {
                fs_settings_snapshot(
                    slot,
                    &raw mut pixels,
                    &raw mut width,
                    &raw mut height,
                    &raw mut x,
                    &raw mut y,
                    host as *mut c_void,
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
            unsafe { fs_settings_free(pixels) };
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
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(on: bool) -> Row {
        Row {
            title: "Enter sends".into(),
            ctls: vec![Ctl::new(Kind::Switch { on })],
            ..Row::default()
        }
    }

    #[test]
    fn a_changed_row_changes_the_signature() {
        assert_eq!(signature(&[row(true)]), signature(&[row(true)]));
        assert_ne!(signature(&[row(true)]), signature(&[row(false)]));
    }

    #[test]
    fn what_the_cards_send_waits_for_the_next_frame() {
        close();
        notify(1, 2, 0, 0, 1, std::ptr::null(), 0);
        notify(1, 3, 1, 1, 4, std::ptr::null(), 0);
        notify(2, 0, 0, 2, 0, b"abc".as_ptr(), 3);
        notify(2, 0, 0, 3, 0, b"abcd".as_ptr(), 4);
        notify(2, 0, 0, 9, 0, std::ptr::null(), 0);
        let events = take_events();
        assert_eq!(events.len(), 4);
        assert_eq!(
            events[0],
            Event {
                slot: 1,
                row: 2,
                ctl: 0,
                change: Change::Switch(true)
            }
        );
        assert_eq!(events[1].change, Change::Index(4));
        assert_eq!(
            events[3].change,
            Change::Text {
                value: "abcd".into(),
                finished: true
            }
        );
        assert!(take_events().is_empty());
        close();
    }

    #[test]
    fn items_and_text_reach_the_view_as_plain_strings() {
        let rows = vec![Row {
            title: "Language".into(),
            ctls: vec![Ctl::new(Kind::Popup {
                items: vec!["Auto".into(), "English".into()],
                selected: 1,
            })],
            ..Row::default()
        }];
        let out = ffi(&rows);
        assert_eq!(out.rows.len(), 1);
        // SAFETY: the rows point at storage `out` keeps alive.
        let ctl = unsafe { &*out.rows[0].ctls };
        assert_eq!((ctl.kind, ctl.selected, ctl.item_count), (1, 1, 2));
    }
}
