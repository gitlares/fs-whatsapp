//! The list header owns layout and Tab order. AppKit owns the button and
//! invokes the same New Chat action as the application menu.
use crate::{
    app::App,
    theme::{self, Icon, Palette},
};
use egui::{Color32, Context, Id, Rect, Response, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;

unsafe extern "C" {
    fn fs_new_chat(
        view: *mut c_void,
        layout: *const f64,
        focused: bool,
        normal: *const u8,
        hover: *const u8,
        svg: *const u8,
        svg_len: usize,
        label: *const u8,
        label_len: usize,
        activate: extern "C" fn(),
    ) -> bool;
}

extern "C" fn activate() {
    super::EVENTS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push("new".into());
    if let Some(ctx) = &*super::REPAINT.lock().unwrap_or_else(|p| p.into_inner()) {
        ctx.request_repaint();
    }
}

#[derive(Clone)]
struct Placement {
    rect: Rect,
    size: f32,
    normal: Color32,
    hover: Color32,
    tooltip: String,
    id: Id,
}

fn key() -> Id {
    Id::unique("native-new-chat")
}

/// The live window uses AppKit from its first frame. Headless tests draw the fallback.
pub fn begin(ctx: &Context) {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key(), || true);
    });
}

pub(crate) fn button(ui: &mut Ui, palette: &Palette, size: f32, tooltip: &str) -> Response {
    let native = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(key()).unwrap_or(false));
    if !native || !ui.is_enabled() || egui::Popup::is_any_open(ui.ctx()) {
        return theme::icon_button(
            ui,
            Icon::SquarePen,
            size,
            palette.secondary,
            palette.text,
            tooltip,
        );
    }

    let (rect, response) = ui.allocate_exact_size(
        egui::Vec2::splat(size + theme::ICON_BUTTON_PAD),
        egui::Sense::click(),
    );
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, 6.0);
    #[cfg(any(test, feature = "demo"))]
    crate::ui::focus::name_button(ui.ctx(), tooltip, response.id);

    if ui.clip_rect().contains_rect(rect) {
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                key().with("layout"),
                Some(Placement {
                    rect,
                    size,
                    normal: palette.secondary,
                    hover: palette.text,
                    tooltip: tooltip.into(),
                    id: response.id,
                }),
            )
        });
    } else {
        // A native subview cannot be clipped by a sliding Metal panel.
        theme::paint_icon(ui, Icon::SquarePen, rect, size, palette.secondary);
    }
    response
}

/// Sync after layout so dismissing the sidebar or opening a dialog removes
/// the hit target before the next event. Headless views keep their renderer.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr();
    let (enabled, placement) = ctx.data_mut(|data| {
        (
            data.get_temp::<bool>(key()),
            data.remove_temp::<Option<Placement>>(key().with("layout"))
                .flatten(),
        )
    });
    let ready = app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !app.app_lock.is_locked()
        && !egui::Popup::is_any_open(ctx);
    let ok = if let Some(p) = placement.filter(|_| ready) {
        let layout = [
            p.rect.left(),
            p.rect.top(),
            p.rect.width(),
            p.size,
            ctx.pixels_per_point(),
        ]
        .map(f64::from);
        let svg = Icon::SquarePen.bytes();
        let focused = ctx.memory(|m| m.has_focus(p.id));
        // SAFETY: the view belongs to this main-thread frame. AppKit copies
        // the label and image during the call. The callback is static.
        unsafe {
            fs_new_chat(
                view,
                layout.as_ptr(),
                focused,
                p.normal.to_srgba_unmultiplied().as_ptr(),
                p.hover.to_srgba_unmultiplied().as_ptr(),
                svg.as_ptr(),
                svg.len(),
                p.tooltip.as_ptr(),
                p.tooltip.len(),
                activate,
            )
        }
    } else {
        // SAFETY: null layout only removes the view, ignoring other pointers.
        unsafe {
            fs_new_chat(
                view,
                std::ptr::null(),
                false,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                activate,
            );
        }
        true
    };
    let next = ready
        && ok
        && !ctx.data(|data| data.get_temp::<bool>(key().with("failed")).unwrap_or(false));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_new_chat_matches_the_original_header_slot() {
        let ctx = Context::default();
        let palette = Palette::messages_light();
        theme::apply(&ctx, &palette);
        let mut original = None;
        for native in [false, true] {
            ctx.data_mut(|data| data.insert_temp(key(), native));
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = button(ui, &palette, 18.0, "New chat (⌘N)");
                    if native {
                        let layout = ctx
                            .data(|data| data.get_temp::<Option<Placement>>(key().with("layout")))
                            .flatten()
                            .unwrap();
                        assert_eq!(Some(layout.rect), original);
                        assert_eq!(layout.size, 18.0);
                        assert_eq!(layout.normal, palette.secondary);
                        assert_eq!(layout.hover, palette.text);
                        assert_eq!(layout.tooltip, "New chat (⌘N)");
                    } else {
                        original = Some(response.rect);
                    }
                });
            });
            output.textures_delta.clear();
        }
    }
}
