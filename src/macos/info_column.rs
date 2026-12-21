//! The info panel's overview as one native scrolling column
//! (`info_column.m`). `ui::info::native` describes the page as JSON items with
//! ids and applies a click as the actions its id stands for; `ui::info` still
//! draws the pane's header and reserves the column's rectangle; AppKit draws
//! and scrolls the page. Headless fixtures, the demo with `FS_WHATS_EGUI_INFO`,
//! an overlaid panel and every state the column has no control for (an editor
//! open, a group's admin rows, a community's section) keep the egui page,
//! which stays the reference.
use egui::{Context, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, collections::HashSet, ffi::c_void};

type Notify = extern "C" fn(*const u8, usize);

unsafe extern "C" {
    fn fs_info_column(
        host: *mut c_void,
        json: *const u8,
        len: usize,
        rect: *const f64,
        clip: *const f64,
        ppp: f64,
        hidden: bool,
        notify: Notify,
    ) -> bool;
    fn fs_info_column_image(key: *const std::ffi::c_char, bytes: *const u8, len: usize);
    fn fs_info_column_forget();
    fn fs_info_column_remove();
    #[cfg(feature = "demo")]
    fn fs_info_column_probe(
        step: i32,
        target: *const std::ffi::c_char,
        out: *mut u8,
        cap: usize,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_info_column_snapshot(
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
        host: *mut c_void,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_info_column_free(rgba: *mut u8);
}

/// One frame of the column: the page, where it goes, and the pictures it
/// names that AppKit has not been given yet.
pub struct Frame {
    pub rect: Rect,
    pub clip: Rect,
    pub hidden: bool,
    pub json: String,
    /// Identifies the page's subject, so a new one starts at the top.
    pub key: String,
    pub images: Vec<(String, Vec<u8>)>,
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    events: Vec<String>,
    pending: Option<Frame>,
    exists: bool,
    host: usize,
    key: String,
    sent: HashSet<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn bridge() -> egui::Id {
    egui::Id::unique("native-info-bridge")
}

/// Only live windows can host AppKit. Headless fixtures keep the egui page.
pub fn begin(ctx: &Context) {
    // The demo can draw the egui page, to compare it with AppKit's.
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_INFO").is_some() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether this window can host the column at all.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

pub(crate) fn take_events() -> Vec<String> {
    with(|state| std::mem::take(&mut state.events))
}

/// Queues an event as the column would, for tests.
#[cfg(test)]
pub(crate) fn inject(id: &str) {
    with(|state| state.events.push(id.to_owned()));
}

extern "C" fn notify(id: *const u8, len: usize) {
    if id.is_null() {
        return;
    }
    // SAFETY: AppKit keeps the string alive for this call only.
    let id = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(id, len) }).into_owned();
    with(|state| {
        state.events.push(id);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

/// Hands the column this frame's page.
pub(crate) fn submit(frame: Frame) {
    with(|state| state.pending = Some(frame));
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or removes the column to match this frame.
pub fn sync(ctx: &Context, frame: &eframe::Frame, covered: bool) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    with(|state| state.host = view as usize);
    let Some(pending) = with(|state| state.pending.take().filter(|_| !covered)) else {
        if with(|state| state.exists) {
            // SAFETY: takes the column this module added off the window.
            unsafe { fs_info_column_remove() };
            with(|state| {
                state.exists = false;
                state.sent.clear();
                state.key.clear();
            });
        }
        return;
    };
    if with(|state| state.key != pending.key) {
        // SAFETY: drops the pictures of the page that went.
        unsafe { fs_info_column_forget() };
        with(|state| {
            state.sent.clear();
            state.key.clone_from(&pending.key);
        });
    }
    for (key, bytes) in &pending.images {
        if with(|state| state.sent.insert(key.clone()))
            && let Ok(name) = std::ffi::CString::new(key.as_str())
        {
            // SAFETY: AppKit copies the bytes during the call.
            unsafe { fs_info_column_image(name.as_ptr(), bytes.as_ptr(), bytes.len()) };
        }
    }
    let area = |rect: Rect| {
        [
            f64::from(rect.left()),
            f64::from(rect.top()),
            f64::from(rect.width()),
            f64::from(rect.height()),
        ]
    };
    let (rect, clip) = (area(pending.rect), area(pending.clip));
    // SAFETY: eframe owns the main-thread NSView. AppKit copies the page
    // during the call and retains only the static callback.
    let up = unsafe {
        fs_info_column(
            view,
            pending.json.as_ptr(),
            pending.json.len(),
            rect.as_ptr(),
            clip.as_ptr(),
            f64::from(ctx.pixels_per_point()),
            pending.hidden,
            notify,
        )
    };
    let created = with(|state| {
        let created = up && !state.exists;
        state.exists = up;
        created
    });
    if created {
        ctx.request_repaint();
    }
}

/// Takes the column off the window before it goes.
pub fn close() {
    if with(|state| state.exists) && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: takes the column this module added off the window.
        unsafe { fs_info_column_remove() };
    }
    STATE.take();
}

/// Drives the column's own controls for the demo's checks and says what it
/// found. Never used by default.
#[cfg(feature = "demo")]
pub fn probe(step: i32, target: &str) -> String {
    let mut out = [0u8; 300];
    let target = std::ffi::CString::new(target).unwrap_or_default();
    // SAFETY: the buffer is as long as the capacity says.
    unsafe { fs_info_column_probe(step, target.as_ptr(), out.as_mut_ptr(), out.len()) };
    let end = out.iter().position(|&byte| byte == 0).unwrap_or(out.len());
    String::from_utf8_lossy(&out[..end]).into_owned()
}

/// The column as drawn, at the window's pixel scale with its origin in the
/// window's pixels. For the demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Option<(image::RgbaImage, i64, i64)> {
    let host = with(|state| state.host);
    if host == 0 {
        return None;
    }
    let (mut pixels, mut width, mut height, mut x, mut y) = (std::ptr::null_mut(), 0, 0, 0, 0);
    // SAFETY: the pointers name locals; the buffer is freed below.
    let drawn = unsafe {
        fs_info_column_snapshot(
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
    unsafe { fs_info_column_free(pixels) };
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

    #[test]
    fn a_click_waits_for_the_next_frame() {
        close();
        notify(b"act:1".as_ptr(), 5);
        notify(std::ptr::null(), 0);
        assert_eq!(take_events(), vec!["act:1".to_owned()]);
        assert!(take_events().is_empty());
        close();
    }

    #[test]
    fn a_headless_window_hosts_no_column() {
        assert!(!hosted(&Context::default()));
    }
}
