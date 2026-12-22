//! Per-window bridge for the native call screen and collapsed strip. Only
//! layout changes cross as JSON. Video frames share the worker's RGBA bytes.
use super::WindowHost;
use crate::{app::App, model::RgbaImage, ui::call::Surface};
use std::{cell::RefCell, ffi::c_void, sync::Arc};

type Pixels = Vec<Arc<RgbaImage>>;

#[derive(Default)]
struct State {
    pending: Option<(Surface, Pixels)>,
    current: Option<Surface>,
    host: usize,
    scale: f32,
    ticket: u64,
    input: Vec<(i32, i32)>,
}

thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

unsafe extern "C" {
    fn fs_call_show(
        host: *mut c_void,
        bytes: *const u8,
        length: usize,
        ppp: f64,
        ticket: u64,
        notify: extern "C" fn(u64, i32, i32),
    ) -> bool;
    fn fs_call_close();
    fn fs_call_video(
        index: usize,
        owner: *const c_void,
        bytes: *const u8,
        width: usize,
        height: usize,
        release: extern "C" fn(*const c_void),
    );
}

extern "C" fn notify(ticket: u64, id: i32, sub: i32) {
    STATE.with_borrow_mut(|s| {
        if s.ticket == ticket && s.current.is_some() {
            // Coalesce a burst for the same button, but keep distinct
            // controls (for example toggling mute and picking a microphone).
            if let Some(item) = s.input.iter_mut().find(|item| item.0 == id) {
                item.1 = sub;
            } else if s.input.len() < 12 {
                s.input.push((id, sub));
            }
        }
    });
    super::wake_process();
}

pub fn begin() {
    STATE.with_borrow_mut(|s| s.pending = None);
}

pub(crate) fn submit(app: &mut App, screen: Surface, pixels: Pixels) {
    STATE.with_borrow_mut(|s| {
        for (id, sub) in s.input.drain(..) {
            if let Some(previous) = &s.current
                && let Some(action) = screen.action(previous, app, id, sub)
            {
                app.actions.push(action);
            }
        }
        s.pending = Some((screen, pixels));
    })
}

// Called once for every frame sent to Swift, including rejected duplicates.
extern "C" fn release(owner: *const c_void) {
    // SAFETY: the image was handed over with Arc::into_raw below. The
    // provider returns that reference after its final reader has gone away.
    drop(unsafe { Arc::from_raw(owner.cast::<RgbaImage>()) });
}

pub fn sync(app: &App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let pending = STATE.with_borrow_mut(|s| s.pending.take());
    let Some(view) = host.view() else { return };
    let Some((screen, pixels)) = pending.filter(|(v, _)| {
        v.matches(app)
            && !popup
            && app.dialog.is_none()
            && !app.app_lock.is_locked()
            && (!v.strip || !app.media_overlay_up())
    }) else {
        close();
        return;
    };
    let change = STATE.with_borrow_mut(|s| {
        if s.current.as_ref() == Some(&screen) && s.host == view as usize && s.scale == ppp {
            return None;
        }
        if s.current
            .as_ref()
            .is_none_or(|old| !old.matches(app) || old.controls != screen.controls)
        {
            s.ticket = s.ticket.wrapping_add(1);
        }
        Some(s.ticket)
    });
    if let Some(ticket) = change {
        let Ok(data) = serde_json::to_vec(&screen) else {
            close();
            return;
        };
        // SAFETY: the main-thread host lives through this call and Swift
        // decodes the snapshot synchronously. Only the callback escapes.
        if !unsafe { fs_call_show(view, data.as_ptr(), data.len(), ppp.into(), ticket, notify) } {
            close();
            return;
        }
        STATE.with_borrow_mut(|s| {
            s.host = view as usize;
            s.current = Some(screen);
            s.scale = ppp;
        });
    }
    for (index, image) in pixels.into_iter().enumerate() {
        let [w, h] = image.size;
        if w == 0 || h == 0 || w.checked_mul(h) != Some(image.words.len()) {
            continue;
        }
        let bytes = image.words.as_ptr().cast();
        let owner = Arc::into_raw(image).cast();
        // SAFETY: validated premultiplied RGBA, owned by this reference
        // until Swift invokes release. No borrowed slice escapes the call.
        unsafe { fs_call_video(index, owner, bytes, w, h, release) };
    }
    #[cfg(feature = "demo")]
    probe();
}

pub fn close() {
    let mounted = STATE.with_borrow_mut(|s| {
        s.pending = None;
        s.input.clear();
        s.current.take().is_some()
    });
    if mounted && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: Swift owns the view and clears its weak window reference.
        unsafe { fs_call_close() };
    }
}

#[cfg(feature = "demo")]
unsafe extern "C" {
    fn fs_call_hit(x: f64, y: f64) -> i32;
    fn fs_call_press(id: i32, sub: i32) -> bool;
    fn fs_call_frames(output: *mut f64, limit: usize) -> usize;
    fn fs_call_snapshot(
        result: *mut c_void,
        copy: extern "C" fn(*mut c_void, *const u8, usize, i64, i64),
    );
}

#[cfg(feature = "demo")]
pub fn exists() -> bool {
    STATE.with_borrow(|s| s.current.is_some())
}

#[cfg(feature = "demo")]
pub fn hit(x: f64, y: f64) -> Option<u16> {
    if !exists() {
        return None;
    }
    // SAFETY: the main thread owns the active view.
    u16::try_from(unsafe { fs_call_hit(x, y) }).ok()
}

#[cfg(feature = "demo")]
pub fn press(kind: u16, sub: i32) -> bool {
    // SAFETY: demo only, targets the mounted button on the UI thread.
    exists() && unsafe { fs_call_press(kind.into(), sub) }
}

#[cfg(feature = "demo")]
pub fn frames() -> Vec<(f64, f64, f64)> {
    if !exists() {
        return vec![];
    }
    let mut output = [0.; 36];
    // SAFETY: Swift writes up to twelve x/y/diameter triples.
    let n = unsafe { fs_call_frames(output.as_mut_ptr(), 12) };
    output
        .as_chunks::<3>()
        .0
        .iter()
        .take(n)
        .map(|t| (t[0], t[1], t[2]))
        .collect()
}

#[cfg(feature = "demo")]
pub fn snapshot() -> Option<(image::RgbaImage, i64, i64)> {
    if !exists() {
        return None;
    }
    type Capture = Option<(image::RgbaImage, i64, i64)>;
    extern "C" fn copy(output: *mut c_void, png: *const u8, count: usize, x: i64, y: i64) {
        // SAFETY: both pointers are live throughout this synchronous callback.
        let bytes = unsafe { std::slice::from_raw_parts(png, count) };
        if let Ok(image) = image::load_from_memory(bytes) {
            unsafe { *output.cast::<Capture>() = Some((image.into_rgba8(), x, y)) };
        }
    }
    let mut result: Capture = None;
    // SAFETY: Swift calls copy before returning, never retaining the result.
    unsafe { fs_call_snapshot((&raw mut result).cast(), copy) };
    result
}

#[cfg(feature = "demo")]
fn probe() {
    use crate::ui::call::Kind;
    thread_local! {static FRAMES:std::cell::Cell<u32>=const{std::cell::Cell::new(0)};}
    if std::env::var_os("FS_WHATS_CALL_PROBE").is_none() || FRAMES.replace(FRAMES.get() + 1) != 20 {
        return;
    }
    for (x, y, d) in frames() {
        log::info!(
            "PROBE circle {d} reaches {:?} at its centre and {:?} at the corner",
            hit(x + d / 2., y + d / 2.),
            hit(x + 0.5, y + 0.5)
        );
    }
    log::info!("PROBE outside reaches {:?}", hit(500., 300.));
    log::info!("PROBE press mute {}", press(Kind::Mute as u16, -1));
    log::info!(
        "PROBE pick microphone entry 1 {}",
        press(Kind::MicrophoneMenu as u16, 1)
    );
}
