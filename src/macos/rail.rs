//! The navigation rail's plates, icons and counts as one AppKit view. Rust
//! still owns the destinations, which one is lit, the counts and every
//! action: `ui::rail` lays the rail out as before and describes each
//! destination as plain data, and one transparent view draws them with
//! CoreGraphics, answers the pointer, the cursor, the tooltips and VoiceOver.
//! A click comes back as the destination's id, and `ui::rail` applies the
//! same `Destination::actions` it always did. Our account avatar at the foot
//! is one more item of the same view (a circle, with the dot for unread chats
//! elsewhere); its click opens the switcher and a mouse wheel over it cycles
//! the accounts. The background stays with egui: it is the palette's tint over
//! the window's system material (see `macos::vibrancy`).
use egui::{Context, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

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

    fn of_bytes(bytes: &'static [u8]) -> Self {
        Self {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

#[repr(C)]
struct FfiItem {
    id: u8,
    lit: u8,
    focus: u8,
    has_badge: u8,
    plate: [f64; 4],
    badge: [f64; 4],
    outer: [f64; 4],
    ring_rest: [u8; 4],
    ring_hover: [u8; 4],
    ring_lit: [u8; 4],
    badge_text: FfiStr,
    tooltip: FfiStr,
    access: FfiStr,
    icon: FfiStr,
    // Our avatar, which the view draws as a circle instead of a plate.
    avatar: u8,
    has_dot: u8,
    fill: [u8; 4],
    ring: [u8; 4],
    picture: FfiStr,
    initials: FfiStr,
}

/// The colours the rail paints with.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Style {
    pub text: [u8; 4],
    pub secondary: [u8; 4],
    pub accent: [u8; 4],
    pub on_accent: [u8; 4],
    pub selected_fill: [u8; 4],
    pub hover_fill: [u8; 4],
    pub selected_edge: [u8; 4],
    pub hover_edge: [u8; 4],
    pub shadow: [u8; 4],
    pub vibrant: u8,
}

#[repr(C)]
struct FfiFrame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    ppp: f64,
    hidden: u8,
    signature: u64,
    items: *const FfiItem,
    count: usize,
    style: Style,
}

type Notify = extern "C" fn(i32);

unsafe extern "C" {
    fn fs_rail(view: *mut c_void, frame: *const FfiFrame, notify: Notify) -> bool;
    fn fs_rail_remove(view: *mut c_void);
    #[cfg(feature = "demo")]
    fn fs_rail_snapshot(
        view: *mut c_void,
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_rail_free(rgba: *mut u8);
}

/// One destination, as the view draws it. Rectangles are in egui points, in
/// the window; a colour with no alpha is no ring.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Item {
    pub id: u8,
    pub lit: bool,
    /// Keyboard focus: drawn as the pointer's hover is.
    pub focus: bool,
    pub plate: [u32; 4],
    pub badge: Option<Badge>,
    pub tooltip: String,
    pub access: String,
    pub icon: &'static [u8],
    /// Set for our own picture at the foot of the rail, in place of a plate.
    pub avatar: Option<Avatar>,
}

/// Our account's picture: a circle holding the picture, or the placeholder
/// (`icon` on `item.icon`, else the initials) over `fill`, and a dot when
/// another account has unread chats.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Avatar {
    pub picture: Option<String>,
    pub initials: String,
    pub fill: [u8; 4],
    /// The ring around the dot, the panel's colour.
    pub ring: [u8; 4],
    pub dot: bool,
}

/// The id the view reports a click on our avatar under.
pub(crate) const AVATAR_ID: u8 = 255;
/// A mouse wheel turned over our avatar: towards the next account, or back.
pub(crate) const WHEEL_NEXT: u8 = 250;
pub(crate) const WHEEL_BACK: u8 = 251;

/// A count on an icon: the pill and the ring around it, and the rings to use
/// over each background the plate can have.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Badge {
    pub text: String,
    pub pill: [u32; 4],
    pub outer: [u32; 4],
    pub ring_rest: [u8; 4],
    pub ring_hover: [u8; 4],
    pub ring_lit: [u8; 4],
}

/// Rectangles cross as hundredths of a point, so that equal layouts hash
/// equal and a repaint is asked for only when something moved.
pub(crate) fn pack(rect: Rect) -> [u32; 4] {
    let hundredths = |value: f32| (value * 100.0).round() as i32 as u32;
    [
        hundredths(rect.min.x),
        hundredths(rect.min.y),
        hundredths(rect.width()),
        hundredths(rect.height()),
    ]
}

fn unpack(rect: [u32; 4]) -> [f64; 4] {
    rect.map(|value| f64::from(value as i32) / 100.0)
}

/// What one frame asks of the view.
pub(crate) struct Frame {
    pub rect: Rect,
    /// Laid out but not shown: egui draws the plates this frame.
    pub hidden: bool,
    pub items: Vec<Item>,
    pub style: Style,
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    clicks: Vec<u8>,
    pending: Option<Frame>,
    exists: bool,
    host: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn bridge() -> egui::Id {
    egui::Id::unique("native-rail-bridge")
}

/// Only live windows can host AppKit. Headless fixtures keep the egui rail.
pub fn begin(ctx: &Context) {
    // The demo can draw the egui rail, to compare it with AppKit's.
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_RAIL").is_some() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether this window can host the rail at all.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

/// Whether the view exists, so that a frame may leave the plates to it.
pub(crate) fn ready() -> bool {
    with(|state| state.exists)
}

/// Hands the view this frame's destinations.
pub(crate) fn submit(frame: Frame) {
    with(|state| state.pending = Some(frame));
}

/// The destinations clicked since the last frame, by id.
pub(crate) fn take_clicks() -> Vec<u8> {
    with(|state| std::mem::take(&mut state.clicks))
}

extern "C" fn notify(id: i32) {
    with(|state| {
        state.clicks.push(id as u8);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

fn signature(frame: &Frame) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.items.hash(&mut hasher);
    frame.style.hash(&mut hasher);
    hasher.finish()
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or hides the view to match this frame.
pub fn sync(ctx: &Context, frame: &eframe::Frame, covered: bool) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    let pending = with(|state| {
        state.host = view as usize;
        state.pending.take().filter(|_| !covered)
    });
    let Some(pending) = pending else {
        if with(|state| state.exists) {
            // SAFETY: a null frame only hides the view.
            unsafe { fs_rail(view, std::ptr::null(), notify) };
        }
        return;
    };
    let items: Vec<FfiItem> = pending
        .items
        .iter()
        .map(|item| {
            let badge = item.badge.as_ref();
            let avatar = item.avatar.as_ref();
            FfiItem {
                id: item.id,
                lit: u8::from(item.lit),
                focus: u8::from(item.focus),
                has_badge: u8::from(badge.is_some()),
                plate: unpack(item.plate),
                badge: badge.map_or([0.0; 4], |badge| unpack(badge.pill)),
                outer: badge.map_or([0.0; 4], |badge| unpack(badge.outer)),
                ring_rest: badge.map_or([0; 4], |badge| badge.ring_rest),
                ring_hover: badge.map_or([0; 4], |badge| badge.ring_hover),
                ring_lit: badge.map_or([0; 4], |badge| badge.ring_lit),
                badge_text: badge.map_or(FfiStr::of(""), |badge| FfiStr::of(&badge.text)),
                tooltip: FfiStr::of(&item.tooltip),
                access: FfiStr::of(&item.access),
                icon: FfiStr::of_bytes(item.icon),
                avatar: u8::from(avatar.is_some()),
                has_dot: avatar.map_or(0, |avatar| u8::from(avatar.dot)),
                fill: avatar.map_or([0; 4], |avatar| avatar.fill),
                ring: avatar.map_or([0; 4], |avatar| avatar.ring),
                picture: avatar
                    .and_then(|avatar| avatar.picture.as_deref())
                    .map_or(FfiStr::of(""), FfiStr::of),
                initials: avatar.map_or(FfiStr::of(""), |avatar| FfiStr::of(&avatar.initials)),
            }
        })
        .collect();
    let call = FfiFrame {
        x: f64::from(pending.rect.left()),
        y: f64::from(pending.rect.top()),
        w: f64::from(pending.rect.width()),
        h: f64::from(pending.rect.height()),
        ppp: f64::from(ctx.pixels_per_point()),
        hidden: u8::from(pending.hidden),
        signature: signature(&pending),
        items: items.as_ptr(),
        count: items.len(),
        style: pending.style,
    };
    // SAFETY: eframe owns the main-thread NSView. AppKit copies every string
    // during the call and retains only the static callback.
    let ok = unsafe { fs_rail(view, &raw const call, notify) };
    let created = with(|state| {
        let created = ok && !state.exists;
        state.exists = ok;
        created
    });
    if created {
        // The first frame had to draw the plates itself; the next leaves them.
        ctx.request_repaint();
    }
}

/// Release the old window's repaint handle and the view before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: the view lives as long as the window being closed.
        unsafe { fs_rail_remove(host as *mut c_void) };
    }
    STATE.take();
}

/// The rail as drawn, premultiplied RGBA at the window's pixel scale, with its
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
        fs_rail_snapshot(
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
    unsafe { fs_rail_free(pixels) };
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
    use egui::{pos2, vec2};

    #[test]
    fn rectangles_survive_the_hundredths_they_cross_in() {
        let rect = Rect::from_min_size(pos2(8.0, -3.25), vec2(36.0, 36.5));
        let back = unpack(pack(rect));
        assert_eq!(back, [8.0, -3.25, 36.0, 36.5]);
    }

    fn item(lit: bool) -> Item {
        Item {
            id: 1,
            lit,
            focus: false,
            plate: pack(Rect::from_min_size(pos2(8.0, 8.0), vec2(36.0, 36.0))),
            badge: None,
            tooltip: "Calls".into(),
            access: "Calls".into(),
            icon: &[],
            avatar: None,
        }
    }

    #[test]
    fn a_changed_destination_changes_the_signature() {
        let frame = |items: Vec<Item>| Frame {
            rect: Rect::NOTHING,
            hidden: false,
            items,
            style: Style::default(),
        };
        let a = signature(&frame(vec![item(false)]));
        assert_eq!(a, signature(&frame(vec![item(false)])));
        assert_ne!(a, signature(&frame(vec![item(true)])));
    }

    #[test]
    fn a_click_waits_for_the_next_frame() {
        close();
        notify(3);
        notify(i32::from(AVATAR_ID));
        notify(i32::from(WHEEL_NEXT));
        assert_eq!(take_clicks(), vec![3, AVATAR_ID, WHEEL_NEXT]);
        assert!(take_clicks().is_empty());
        close();
    }
}
