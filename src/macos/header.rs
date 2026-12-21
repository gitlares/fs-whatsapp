//! The open chat's header buttons as the system's own Liquid Glass. egui
//! still lays the header out, keeps every button's Tab stop (an invisible
//! widget of the same size) and applies the actions: `button` allocates the
//! slot, describes the button as plain data, and `sync` hands the list to
//! AppKit, which draws one glass circle per button, answers the pointer, the
//! tooltips and VoiceOver, and reports a click as the button's id. Before
//! macOS 26, in headless fixtures, and whenever a popup or dialog may draw
//! over the header, egui draws the buttons as it always did. No alpha or tint
//! is chosen here: the system decides the glass.
use crate::{
    app::App,
    theme::{self, Icon, Palette},
};
use egui::{Color32, Context, Id, Rect, Response, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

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
    signature: u64,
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

#[derive(Clone, Debug, PartialEq, Hash)]
struct Spec {
    kind: Kind,
    rect: [u32; 4],
    size: u32,
    focus: bool,
    color: [u8; 4],
    hover: [u8; 4],
    ring: [u8; 4],
    tooltip: String,
    icon: &'static [u8],
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    clicks: Vec<u8>,
    host: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn key() -> Id {
    Id::unique("native-header")
}

/// Hundredths of a point, so equal layouts hash equal.
fn pack(rect: Rect) -> [u32; 4] {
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

extern "C" fn notify(id: i32) {
    with(|state| {
        state.clicks.push(id as u8);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

/// The live window uses AppKit from its first frame. Headless tests draw
/// egui's buttons. The demo can keep them, to compare.
pub fn begin(ctx: &Context) {
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_HEADER").is_some() {
        return;
    }
    ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key(), || true);
    });
    let clicks = with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
        std::mem::take(&mut state.clicks)
    });
    if !clicks.is_empty() {
        ctx.data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<u8>>(key().with("clicks"))
                .extend(clicks)
        });
    }
}

/// Popups the header's own buttons opened, from the last frame: their menus
/// drop below the header and do not cover it.
fn own_popups(ctx: &Context) -> Vec<Id> {
    ctx.data(|data| {
        data.get_temp::<Vec<Id>>(key().with("popups"))
            .unwrap_or_default()
    })
}

/// Whether something other than the header's own menus may draw over it.
fn covered(ctx: &Context) -> bool {
    egui::Popup::is_any_open(ctx)
        && !own_popups(ctx)
            .iter()
            .any(|id| egui::Popup::is_id_open(ctx, *id))
}

/// A header button: egui's response, whether AppKit draws it, and whether
/// AppKit's pointer click landed on it this frame.
pub(crate) struct Button {
    pub response: Response,
    pub native: bool,
    pointer: bool,
    popup: Id,
}

impl Button {
    /// A pointer click on the glass, or egui's own click or key press.
    pub fn clicked(&self) -> bool {
        self.pointer || self.response.clicked()
    }

    /// Opens or closes the menu anchored to this button when AppKit took the
    /// click, which egui's menus do not see.
    pub fn toggle_menu(&self) {
        if self.pointer {
            egui::Popup::toggle_id(&self.response.ctx, self.popup);
        }
    }
}

impl std::ops::Deref for Button {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

/// One icon button of the header. With `glass` set and AppKit hosting, the
/// slot is allocated and named for Tab and VoiceOver but not drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn button(
    ui: &mut Ui,
    palette: &Palette,
    kind: Kind,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    tooltip: &str,
    glass: bool,
) -> Button {
    let ctx = ui.ctx().clone();
    let native = glass
        && ui.is_enabled()
        && ctx.data(|data| data.get_temp::<bool>(key()).unwrap_or(false))
        && !covered(&ctx);
    if !native {
        let response = theme::icon_button(ui, icon, size, color, hover, tooltip);
        let popup = response.id.with("popup");
        track(&ctx, kind, popup);
        return Button {
            response,
            native: false,
            pointer: false,
            popup,
        };
    }
    let (rect, response) = ui.allocate_exact_size(
        egui::Vec2::splat(size + theme::ICON_BUTTON_PAD),
        egui::Sense::click(),
    );
    theme::reveal_focus(&response);
    // The ring is AppKit's: egui's would sit under the glass.
    theme::focus_outline(ui, response.id, Rect::NOTHING, 0.0);
    #[cfg(any(test, feature = "demo"))]
    crate::ui::focus::name_button(&ctx, tooltip, response.id);
    let popup = response.id.with("popup");
    track(&ctx, kind, popup);
    let keyboard = ctx.data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    let pointer = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<u8>>(key().with("clicks"))
            .contains(&(kind as u8))
    });
    if ui.clip_rect().contains_rect(rect) {
        let spec = Spec {
            kind,
            rect: pack(rect),
            size: (size * 100.0).round() as u32,
            focus: keyboard && ctx.memory(|m| m.has_focus(response.id)),
            color: color.to_srgba_unmultiplied(),
            hover: hover.to_srgba_unmultiplied(),
            ring: palette.accent.to_srgba_unmultiplied(),
            tooltip: tooltip.to_owned(),
            icon: icon.bytes(),
        };
        ctx.data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<Spec>>(key().with("specs"))
                .push(spec)
        });
        Button {
            response,
            native: true,
            pointer,
            popup,
        }
    } else {
        // A native subview cannot be clipped by a sliding Metal panel.
        theme::paint_icon(ui, icon, rect, size, color);
        Button {
            response,
            native: false,
            pointer: false,
            popup,
        }
    }
}

fn track(ctx: &Context, kind: Kind, popup: Id) {
    if matches!(kind, Kind::More | Kind::Community) {
        ctx.data_mut(|data| {
            let known = data.get_temp_mut_or_default::<Vec<Id>>(key().with("popups"));
            if !known.contains(&popup) {
                known.push(popup);
            }
        });
    }
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or removes the glass to match this frame.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    with(|state| state.host = view as usize);
    let (enabled, specs) = ctx.data_mut(|data| {
        // Clicks were offered to this frame's buttons.
        data.remove_temp::<Vec<u8>>(key().with("clicks"));
        (
            data.get_temp::<bool>(key()),
            data.remove_temp::<Vec<Spec>>(key().with("specs"))
                .unwrap_or_default(),
        )
    });
    if enabled.is_none() {
        return;
    }
    let ready = app.dialog.is_none()
        && !app.app_lock.is_locked()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !covered(ctx);
    let specs: Vec<Spec> = if ready { specs } else { Vec::new() };
    let ok = if let Some(first) = specs.first() {
        let mut hasher = DefaultHasher::new();
        specs.hash(&mut hasher);
        ctx.pixels_per_point().to_bits().hash(&mut hasher);
        let call = FfiFrame {
            ppp: f64::from(ctx.pixels_per_point()),
            glass: f64::from(GLASS),
            icon: f64::from(first.size) / 100.0,
            ring: first.ring,
            ring_width: f64::from(theme::FOCUS_STROKE_WIDTH),
            signature: hasher.finish(),
        };
        let items: Vec<FfiItem> = specs
            .iter()
            .map(|spec| FfiItem {
                id: spec.kind as u8,
                focus: u8::from(spec.focus),
                rect: unpack(spec.rect),
                color: spec.color,
                hover: spec.hover,
                tooltip: FfiStr::of(spec.tooltip.as_bytes()),
                icon: FfiStr::of(spec.icon),
            })
            .collect();
        // SAFETY: the view belongs to this main-thread frame. AppKit copies
        // every string and image during the call and keeps the static callback.
        unsafe { fs_header(view, &raw const call, items.as_ptr(), items.len(), notify) }
    } else {
        // SAFETY: only removes the strip when there is one.
        unsafe { fs_header_remove(view) };
        true
    };
    // Whether the next frame leaves the buttons to AppKit. A refusal (no glass
    // here) keeps egui's for good.
    let next = ok && !ctx.data(|data| data.get_temp::<bool>(key().with("failed")).unwrap_or(false));
    if enabled != Some(next) {
        ctx.data_mut(|data| {
            data.insert_temp(key(), next);
            if !ok {
                data.insert_temp(key().with("failed"), true);
            }
        });
        ctx.request_repaint();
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
        let rect = Rect::from_min_size(egui::pos2(8.0, -3.25), egui::vec2(30.0, 30.5));
        assert_eq!(unpack(pack(rect)), [8.0, -3.25, 30.0, 30.5]);
    }

    #[test]
    fn a_click_waits_for_the_next_frame() {
        close();
        notify(3);
        notify(4);
        assert_eq!(with(|state| std::mem::take(&mut state.clicks)), vec![3, 4]);
        close();
    }

    #[test]
    fn the_native_slot_matches_the_original_button() {
        let ctx = Context::default();
        let palette = Palette::messages_light();
        theme::apply(&ctx, &palette);
        let mut original = None;
        for native in [false, true] {
            ctx.data_mut(|data| data.insert_temp(key(), native));
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = button(
                        ui,
                        &palette,
                        Kind::Search,
                        Icon::Search,
                        18.0,
                        palette.secondary,
                        palette.text,
                        "Search",
                        true,
                    );
                    assert_eq!(b.native, native);
                    if native {
                        assert_eq!(Some(b.response.rect), original);
                        let specs = ctx
                            .data(|data| data.get_temp::<Vec<Spec>>(key().with("specs")))
                            .unwrap();
                        assert_eq!(specs[0].tooltip, "Search");
                        assert_eq!(specs[0].color, palette.secondary.to_srgba_unmultiplied());
                    } else {
                        original = Some(b.response.rect);
                    }
                });
            });
            output.textures_delta.clear();
        }
    }
}
