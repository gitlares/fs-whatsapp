//! Native call controls and NSMenu device choices. Rust sends logical
//! rectangles, colours, labels and SVGs. Only the AppKit button target
//! enqueues clicks and menu choices, identified by control kind.
use super::{WindowHost, pack, unpack};
use crate::{app::App, theme::Icon};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

/// The controls a call screen can offer. The number crosses to AppKit and back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub(crate) enum Kind {
    Mute = 1,
    Camera = 2,
    Speaker = 3,
    HangUp = 4,
    MicrophoneMenu = 5,
    CameraMenu = 6,
    SpeakerMenu = 7,
    Back = 8,
    Fullscreen = 9,
    Decline = 10,
    Accept = 11,
}

/// A device menu: its title, the entries (the first is the system default) and
/// the one with a check.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Menu {
    pub title: String,
    pub items: Vec<String>,
    pub checked: Option<usize>,
}

/// One control, as AppKit is told of it.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Look {
    pub kind: Kind,
    /// The glass circle's diameter in points.
    pub diameter: u32,
    /// The icon's size in points.
    pub icon_size: u32,
    pub icon: &'static [u8],
    pub ink: [u8; 4],
    /// The glass's tint: only a control whose colour means something has one.
    pub tint: Option<[u8; 4]>,
    pub tooltip: String,
    pub enabled: bool,
    pub menu: Option<Menu>,
}

impl Look {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: Kind,
        diameter: f32,
        icon_size: f32,
        icon: Icon,
        ink: [u8; 4],
        tint: Option<[u8; 4]>,
        tooltip: &str,
        enabled: bool,
    ) -> Self {
        Self {
            kind,
            diameter: diameter.round() as u32,
            icon_size: (icon_size * 100.0).round() as u32,
            icon: icon.bytes(),
            ink,
            tint,
            tooltip: tooltip.to_owned(),
            enabled,
            menu: None,
        }
    }

    pub fn menu(mut self, menu: Menu) -> Self {
        self.menu = Some(menu);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
struct Spec {
    look: Look,
    rect: [u32; 4],
    focus: bool,
    ring: [u8; 4],
}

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
    id: u16,
    focus: u8,
    enabled: u8,
    rect: [f64; 4],
    diameter: f64,
    icon: f64,
    ink: [u8; 4],
    tint: [u8; 4],
    tooltip: FfiStr,
    icon_data: FfiStr,
    menu_title: FfiStr,
    menu_items: FfiStr,
    checked: i32,
}

#[repr(C)]
struct FfiFrame {
    ppp: f64,
    ring: [u8; 4],
    ring_width: f64,
}

type Notify = extern "C" fn(i32, i32);

unsafe extern "C" {
    fn fs_call_controls(
        view: *mut c_void,
        frame: *const FfiFrame,
        items: *const FfiItem,
        count: usize,
        notify: Notify,
    ) -> bool;
    fn fs_call_controls_remove(view: *mut c_void);
    #[cfg(feature = "demo")]
    fn fs_call_controls_snapshot(
        view: *mut c_void,
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_call_controls_free(rgba: *mut u8);
    #[cfg(feature = "demo")]
    fn fs_call_controls_hit(view: *mut c_void, x: f64, y: f64) -> i32;
    #[cfg(feature = "demo")]
    fn fs_call_controls_press(view: *mut c_void, id: i32, sub: i32) -> bool;
    #[cfg(feature = "demo")]
    fn fs_call_controls_exists(view: *mut c_void) -> bool;
    #[cfg(feature = "demo")]
    fn fs_call_controls_frames(view: *mut c_void, out: *mut f64, max: usize) -> usize;
}

#[derive(Default)]
struct State {
    /// Clicks (sub -1) and menu picks (the entry's index) not yet seen.
    events: Vec<(u16, i32)>,
    host: usize,
    last: Option<u64>,
    active: bool,
    failed: bool,
    controls: Vec<Spec>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

extern "C" fn notify(id: i32, sub: i32) {
    #[cfg(feature = "demo")]
    log::info!("PROBE control {id} sent {sub}");
    with(|state| {
        state.events.push((id as u16, sub));
        super::wake_process();
    });
}

pub fn begin() {
    with(|state| {
        state.controls.clear();
        state.active = !state.failed;
    });
}

pub(crate) fn suspend() {
    with(|state| state.active = false);
}

pub(crate) fn available() -> bool {
    with(|state| state.active)
}

#[derive(Default, Debug, PartialEq)]
pub(crate) struct Input {
    pub pressed: bool,
    pub picked: Option<usize>,
}

/// Capture the placement and consume only this enabled control's events.
/// A stale or invalid menu index must never select the system default.
pub(crate) fn place(look: Look, rect: [f32; 4], focus: bool, ring: [u8; 4]) -> Input {
    with(|state| {
        let mut input = Input::default();
        state.events.retain(|&(kind, sub)| {
            if kind != look.kind as u16 {
                return true;
            }
            if look.enabled {
                match &look.menu {
                    None if sub == -1 => input.pressed = true,
                    Some(menu) if sub >= 0 && (sub as usize) < menu.items.len() => {
                        input.picked = Some(sub as usize);
                    }
                    _ => (),
                }
            }
            false
        });
        state.controls.push(Spec {
            focus: focus && look.enabled,
            look,
            rect: pack(rect),
            ring,
        });
        input
    })
}

/// Update AppKit only when the controls or the host changed. Calls repaint
/// frequently as the video advances without moving any controls.
pub fn sync(app: &App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let mut specs = with(|state| {
        state.active = false;
        state.events.clear();
        std::mem::take(&mut state.controls)
    });
    let Some(view) = host.view() else { return };
    with(|state| state.host = view as usize);
    if app.dialog.is_some() || app.app_lock.is_locked() || !app.call_screen_up() || popup {
        specs.clear();
    }
    let mut hasher = DefaultHasher::new();
    specs.hash(&mut hasher);
    ppp.to_bits().hash(&mut hasher);
    view.hash(&mut hasher);
    let signature = hasher.finish();
    if with(|state| state.last) == Some(signature) {
        specs.clear();
        with(|state| state.controls = specs);
        #[cfg(feature = "demo")]
        probe();
        return;
    }
    let ok = if specs.is_empty() {
        // SAFETY: only removes the strip when there is one.
        unsafe { fs_call_controls_remove(view) };
        true
    } else {
        let call = FfiFrame {
            ppp: f64::from(ppp),
            ring: specs[0].ring,
            ring_width: f64::from(crate::theme::FOCUS_STROKE_WIDTH),
        };
        let entries: Vec<String> = specs
            .iter()
            .map(|spec| spec.look.menu.as_ref().map(joined).unwrap_or_default())
            .collect();
        let items: Vec<FfiItem> = specs
            .iter()
            .zip(&entries)
            .map(|(spec, entries)| item(spec, entries))
            .collect();
        // SAFETY: the view belongs to this main-thread frame. AppKit copies
        // every string and image during the call and keeps the static callback.
        unsafe { fs_call_controls(view, &raw const call, items.as_ptr(), items.len(), notify) }
    };
    specs.clear();
    with(|state| {
        state.controls = specs;
        state.last = ok.then_some(signature);
        if !ok {
            state.failed = true;
        }
    });
    if !ok {
        // SAFETY: a partially installed strip must not cover the fallback.
        unsafe { fs_call_controls_remove(view) };
        super::wake_process();
    }
}

/// The demo's self-check (`FS_WHATS_CALL_PROBE=1`): once the glass has settled it
/// logs where each circle is, what the pointer reaches at each one's centre and
/// outside, and presses a control and a menu entry as AppKit would.
#[cfg(feature = "demo")]
fn probe() {
    thread_local! {
        static FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    if std::env::var_os("FS_WHATS_CALL_PROBE").is_none() {
        return;
    }
    let frame = FRAMES.replace(FRAMES.get() + 1);
    if frame != 20 {
        return;
    }
    for (x, y, d) in frames() {
        let (cx, cy) = (x + d / 2.0, y + d / 2.0);
        log::info!(
            "PROBE circle {d} at {cx:.0},{cy:.0} reaches {:?} ({:?} at its edge corner)",
            hit(cx, cy),
            hit(x + 0.5, y + 0.5)
        );
    }
    log::info!("PROBE outside reaches {:?}", hit(500.0, 300.0));
    log::info!("PROBE press mute {}", press(Kind::Mute as u16, -1));
    log::info!(
        "PROBE pick microphone entry 1 {}",
        press(Kind::MicrophoneMenu as u16, 1)
    );
}

/// The items' text, joined for AppKit: it splits the menu entries at U+001F.
fn joined(menu: &Menu) -> String {
    menu.items.join("\u{1f}")
}

fn item<'a>(spec: &'a Spec, entries: &'a str) -> FfiItem {
    let look = &spec.look;
    let (title, checked) = match &look.menu {
        Some(menu) => (
            FfiStr::of(menu.title.as_bytes()),
            menu.checked.map_or(-1, |index| index as i32),
        ),
        None => (FfiStr::of(&[]), -1),
    };
    FfiItem {
        id: look.kind as u16,
        focus: u8::from(spec.focus),
        enabled: u8::from(look.enabled),
        rect: unpack(spec.rect),
        diameter: f64::from(look.diameter),
        icon: f64::from(look.icon_size) / 100.0,
        ink: look.ink,
        tint: look.tint.unwrap_or([0; 4]),
        tooltip: FfiStr::of(look.tooltip.as_bytes()),
        icon_data: FfiStr::of(look.icon),
        menu_title: title,
        menu_items: FfiStr::of(entries.as_bytes()),
        checked,
    }
}

/// The circles AppKit drew, as `(x, y, diameter)` in points from the window's
/// top left, for the demo's checks.
#[cfg(feature = "demo")]
pub fn frames() -> Vec<(f64, f64, f64)> {
    let host = with(|state| state.host);
    if host == 0 {
        return Vec::new();
    }
    let mut out = [0.0f64; 90];
    // SAFETY: the view lives as long as the window; the buffer holds 30 triples.
    let count = unsafe { fs_call_controls_frames(host as *mut c_void, out.as_mut_ptr(), 30) };
    (0..count)
        .map(|index| (out[index * 3], out[index * 3 + 1], out[index * 3 + 2]))
        .collect()
}

/// The control the pointer would reach at `(x, y)` points from the window's top
/// left, as the demo's checks ask.
#[cfg(feature = "demo")]
pub fn hit(x: f64, y: f64) -> Option<u16> {
    let host = with(|state| state.host);
    // SAFETY: only reads the live view's subviews.
    let id = unsafe { fs_call_controls_hit(host as *mut c_void, x, y) };
    u16::try_from(id).ok()
}

/// Presses a control, or picks a menu entry of it, as a click would.
#[cfg(feature = "demo")]
pub fn press(kind: u16, sub: i32) -> bool {
    let host = with(|state| state.host);
    // SAFETY: only sends the control its action, on the main thread.
    host != 0 && unsafe { fs_call_controls_press(host as *mut c_void, i32::from(kind), sub) }
}

/// Whether the glass strip exists, for the demo's checks.
#[cfg(feature = "demo")]
pub fn exists() -> bool {
    let host = with(|state| state.host);
    // SAFETY: only reads an associated object of the live view.
    host != 0 && unsafe { fs_call_controls_exists(host as *mut c_void) }
}

/// Release the old window's repaint handle and the view before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_call_controls_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// The controls as AppKit drew them, premultiplied RGBA undone, with their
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
        fs_call_controls_snapshot(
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
    unsafe { fs_call_controls_free(pixels) };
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
    fn rectangles_survive_the_hundredths_they_cross_in() {
        let rect = [8.0, -3.25, 30.0, 30.5];
        assert_eq!(unpack(pack(rect)), [8.0, -3.25, 30.0, 30.5]);
    }

    #[test]
    fn a_click_and_a_pick_wait_for_the_next_frame() {
        close();
        notify(Kind::Mute as i32, -1);
        notify(Kind::MicrophoneMenu as i32, 2);
        assert_eq!(
            with(|state| std::mem::take(&mut state.events)),
            vec![(1, -1), (5, 2)]
        );
        close();
    }

    #[test]
    fn menu_entries_cross_joined_and_checked() {
        let menu = Menu {
            title: "Microphone".into(),
            items: vec!["System default".into(), "USB mic".into()],
            checked: Some(1),
        };
        let look = Look::new(
            Kind::MicrophoneMenu,
            22.0,
            10.0,
            Icon::ChevronUp,
            [255; 4],
            None,
            "Choose a microphone",
            true,
        )
        .menu(menu);
        let spec = Spec {
            look,
            rect: pack([1.0, 2.0, 22.0, 22.0]),
            focus: false,
            ring: [0; 4],
        };
        let entries = joined(spec.look.menu.as_ref().unwrap());
        let ffi = item(&spec, &entries);
        // SAFETY: the pointers name the spec's own strings.
        let entries = unsafe { std::slice::from_raw_parts(ffi.menu_items.ptr, ffi.menu_items.len) };
        assert_eq!(entries, "System default\u{1f}USB mic".as_bytes());
        assert_eq!(ffi.checked, 1);
        assert_eq!(ffi.tint, [0; 4], "a plain control has no tint");
    }

    #[test]
    fn device_picks_are_one_shot_and_only_for_valid_enabled_entries() {
        let pick = |enabled| {
            let look = Look::new(
                Kind::MicrophoneMenu,
                22.0,
                10.0,
                Icon::ChevronUp,
                [255; 4],
                None,
                "Microphone",
                enabled,
            )
            .menu(Menu {
                title: "Microphone".into(),
                items: vec!["System default".into(), "USB mic".into()],
                checked: Some(0),
            });
            place(look, [0.; 4], false, [0; 4]).picked
        };
        close();
        begin();
        notify(Kind::MicrophoneMenu as i32, 1);
        assert_eq!(pick(true), Some(1));
        assert_eq!(pick(true), None);
        notify(Kind::MicrophoneMenu as i32, 2);
        assert_eq!(pick(true), None);
        notify(Kind::MicrophoneMenu as i32, 0);
        assert_eq!(pick(false), None);
        assert_eq!(pick(true), None);
        close();
    }
}
