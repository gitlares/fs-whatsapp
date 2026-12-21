//! Native settings document, scroll view, search field and forms.
//! AppKit borrows the page and its strings only for each synchronous call.
use crate::macos::WindowHost;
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
    title: FfiStr,
    signature: u64,
    rows: *const FfiRow,
    count: usize,
}

type Notify = extern "C" fn(i32, i32, i32, i32, i64, *const u8, usize);

unsafe extern "C" {
    fn fs_settings(host: *mut c_void, slot: i32, frame: *const FfiFrame, notify: Notify) -> bool;
    fn fs_settings_page(
        host: *mut c_void,
        rect: *const f64,
        data: FfiStr,
        tile: FfiStr,
        notify: Notify,
    );
    fn fs_settings_preview(pixels: *const u32, width: usize, height: usize);
    fn fs_settings_finish();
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
    Picture {
        path: String,
    },
    Meter {
        percent: u8,
    },
    Logo,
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
    pub enter: bool,
    pub limit: i32,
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
            enter: false,
            limit: 0,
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
    Enter,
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
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Default)]
struct State {
    events: Vec<Event>,
    pending: [Option<Frame>; SLOTS],
    page: Option<([f32; 4], serde_json::Value)>,
    host: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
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
        4 => Change::Enter,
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
        super::wake_process();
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
                        Kind::Picture { path } => {
                            out.kind = 5;
                            out.text = FfiStr::of(path);
                        }
                        Kind::Meter { percent } => {
                            out.kind = 6;
                            out.selected = i32::from(*percent);
                        }
                        Kind::Logo => out.kind = 7,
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
                            out.on = u8::from(ctl.enter);
                            out.selected = ctl.limit;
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

/// The signature of a set of rows, as the view redraws on a change of it.
pub(crate) fn signature(rows: &[Row]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rows.hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn begin(rect: [f32; 4], data: serde_json::Value) {
    with(|state| {
        state.pending.fill_with(|| None);
        state.page = Some((rect, data));
    });
}

#[cfg(test)]
pub(crate) fn inspect<R>(
    read: impl FnOnce(Option<&serde_json::Value>, &[Option<Frame>]) -> R,
) -> R {
    with(|state| read(state.page.as_ref().map(|(_, v)| v), &state.pending))
}

#[cfg(test)]
pub(crate) fn press_button(title: &str) {
    let event = inspect(|_, cards| {
        for frame in cards.iter().flatten() {
            for (row, settings) in frame.rows.iter().enumerate() {
                for (ctl, control) in settings.ctls.iter().enumerate() {
                    if control.enabled
                        && matches!(&control.kind, Kind::Button { title: text } if text == title)
                    {
                        assert!(control.access.contains(title));
                        return Event {
                            slot: frame.slot,
                            row,
                            ctl,
                            change: Change::Index(0),
                        };
                    }
                }
            }
        }
        panic!("missing enabled settings button {title}")
    });
    with(|state| state.events.push(event));
}

/// Build the entire scroll document before making a requested field first responder.
pub fn sync(app: &crate::app::App, ppp: f32, host: WindowHost<'_>) {
    let Some(view) = host.view() else { return };
    let Some((rect, meta)) = with(|state| state.page.take()) else {
        if with(|state| state.host != 0) {
            close();
        }
        return;
    };
    with(|state| state.host = view as usize);
    let area = rect.map(|n| f64::from(n * ppp));
    let data = meta.to_string();
    let png = include_bytes!("../../assets/wallpaper.png");
    let tile = FfiStr {
        ptr: png.as_ptr(),
        len: png.len(),
    };
    // SAFETY: AppKit receives a valid window on the main thread and only
    // borrows the rectangle, metadata and row pointers while synchronizing.
    unsafe { fs_settings_page(view, area.as_ptr(), FfiStr::of(&data), tile, notify) };
    if meta["preview"]["image"].is_string()
        && let Some(image) = app.wallpaper_image.preview_pixels()
    {
        let [width, height] = image.size;
        if width.checked_mul(height) == Some(image.words.len()) {
            // SAFETY: the page copies these premultiplied RGBA pixels before returning.
            unsafe { fs_settings_preview(image.words.as_ptr(), width, height) };
        }
    }
    for slot in 0..SLOTS {
        let Some(pending) = with(|state| state.pending[slot].take()) else {
            // SAFETY: null means the slot is absent from this document.
            unsafe { fs_settings(view, slot as i32, std::ptr::null(), notify) };
            continue;
        };
        let ffi = ffi(&pending.rows);
        let frame = FfiFrame {
            title: FfiStr::of(&pending.title),
            signature: signature(&pending.rows),
            rows: ffi.rows.as_ptr(),
            count: ffi.rows.len(),
        };
        // SAFETY: the rows and UTF-8 strings outlive this call.
        unsafe { fs_settings(view, slot as i32, &raw const frame, notify) };
    }
    // SAFETY: completes the synchronous main-thread layout begun above.
    unsafe { fs_settings_finish() };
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
