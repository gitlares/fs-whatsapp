//! Chat header controls. All geometry is in logical window points. AppKit
//! owns the glass buttons, accessibility and pointer input. Clicks are
//! consumed by kind during layout and expire at the end of the frame.
use super::{WindowHost, pack, unpack};
use crate::{app::App, theme};
use std::{cell::RefCell, ffi::c_void};

/// The buttons the header can offer. The number crosses to AppKit and back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum Kind {
    More = 1,
    Call = 2,
    Video = 3,
    Search = 4,
    Community = 5,
    Media = 6,
    Notes = 7,
}

/// How wide the glass under each button is, in points.
pub(crate) const GLASS: f32 = 36.0;
pub(crate) const ICON: f32 = 18.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct FfiStr {
    ptr: *const u8,
    len: usize,
}

impl FfiStr {
    fn of(bytes: &[u8]) -> Self {
        Self {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

#[repr(C)]
struct FfiItem {
    id: u8,
    focus: u8,
    rect: [f64; 4],
    color: [u8; 4],
    hover: [u8; 4],
    tooltip: FfiStr,
    icon: FfiStr,
}

#[repr(C)]
struct FfiFrame {
    ppp: f64,
    glass: f64,
    icon: f64,
    ring: [u8; 4],
    ring_width: f64,
}

type Notify = extern "C" fn(i32);

unsafe extern "C" {
    fn fs_header(
        view: *mut c_void,
        frame: *const FfiFrame,
        items: *const FfiItem,
        count: usize,
        notify: Notify,
    ) -> bool;
    fn fs_header_remove(view: *mut c_void);
}

pub(crate) struct Button {
    pub kind: Kind,
    pub rect: [f32; 4],
    pub focus: bool,
    pub color: [u8; 4],
    pub hover: [u8; 4],
    pub tooltip: String,
    pub icon: &'static [u8],
}

#[derive(Default)]
struct State {
    // Each bit represents a button that was pressed at least once.
    clicks: u32,
    buttons: Vec<Button>,
    host: usize,
    active: bool,
    failed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

extern "C" fn notify(id: i32) {
    if let Some(bit) = 1u32.checked_shl(id as u32) {
        with(|state| state.clicks |= bit);
        super::wake_process();
    }
}

pub fn begin() {
    with(|state| {
        state.buttons.clear();
        state.active = !state.failed;
    });
}

#[cfg(test)]
pub(crate) fn available() -> bool {
    with(|state| state.active)
}

/// Queue the layout for AppKit and take its pending click, if any.
pub(crate) fn place(button: Button) -> bool {
    with(|state| {
        let bit = 1 << button.kind as u8;
        let pressed = state.clicks & bit != 0;
        state.clicks &= !bit;
        state.buttons.push(button);
        pressed
    })
}

pub fn sync(app: &App, ppp: f32, covered: bool, host: WindowHost<'_>) {
    let mut specs = with(|state| {
        state.active = false;
        state.clicks = 0;
        std::mem::take(&mut state.buttons)
    });
    let Some(view) = host.view() else { return };
    with(|state| state.host = view as usize);
    let ready = app.dialog.is_none()
        && !app.app_lock.is_locked()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !covered;
    if !ready || specs.is_empty() {
        // SAFETY: only removes the strip when there is one.
        unsafe { fs_header_remove(view) };
        return;
    }
    let call = FfiFrame {
        ppp: f64::from(ppp),
        glass: f64::from(GLASS),
        icon: f64::from(ICON),
        ring: app.palette.accent.to_srgba_unmultiplied(),
        ring_width: f64::from(theme::FOCUS_STROKE_WIDTH),
    };
    let items: Vec<FfiItem> = specs
        .iter()
        .map(|spec| FfiItem {
            id: spec.kind as u8,
            focus: u8::from(spec.focus),
            rect: unpack(pack(spec.rect)),
            color: spec.color,
            hover: spec.hover,
            tooltip: FfiStr::of(spec.tooltip.as_bytes()),
            icon: FfiStr::of(spec.icon),
        })
        .collect();
    // SAFETY: AppKit copies the labels and icons before returning and
    // retains only the static callback.
    let ok = unsafe { fs_header(view, &raw const call, items.as_ptr(), items.len(), notify) };
    specs.clear();
    with(|state| {
        state.buttons = specs;
        state.failed = !ok;
    });
    if !ok {
        // SAFETY: do not leave partially installed targets after a decoding failure.
        unsafe { fs_header_remove(view) };
        super::wake_process();
    }
}

/// Release the old window's repaint handle and the view before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_header_remove(host as *mut c_void) };
    }
    STATE.take();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_survive_the_hundredths_they_cross_in() {
        let rect = [8.0, -3.25, 30.0, 30.5];
        assert_eq!(unpack(pack(rect)), [8.0, -3.25, 30.0, 30.5]);
    }

    #[test]
    fn a_click_waits_for_the_next_frame_and_is_only_delivered_once() {
        let button = |kind| Button {
            kind,
            rect: [0.; 4],
            focus: false,
            color: [0; 4],
            hover: [0; 4],
            tooltip: String::new(),
            icon: &[],
        };
        close();
        notify(Kind::Video as i32);
        notify(Kind::Search as i32);
        begin();
        assert!(!place(button(Kind::More)));
        assert!(place(button(Kind::Video)));
        assert!(!place(button(Kind::Video)));
        assert!(place(button(Kind::Search)));
        close();
        assert!(!available());
    }
}
