//! The chat list owns layout and Tab order. AppKit buttons share the menu
//! actions. The sidebar toggle stays beside the traffic lights.
use crate::{
    app::App,
    theme::{self, Icon, Palette},
};
use egui::{Color32, Context, Id, Rect, Response, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;

unsafe extern "C" {
    fn fs_header_button(
        view: *mut c_void,
        sidebar: bool,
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

extern "C" fn new_chat() {
    activate("new");
}

extern "C" fn toggle_sidebar() {
    activate("sidebar");
}

fn activate(action: &str) {
    super::EVENTS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(action.into());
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Control {
    NewChat,
    Sidebar,
}

const CONTROLS: [Control; 2] = [Control::NewChat, Control::Sidebar];

fn ready(app: &App, ctx: &Context) -> bool {
    app.dialog.is_none() && !app.app_lock.is_locked() && !egui::Popup::is_any_open(ctx)
}

/// Start with native controls on the very first frame of a live window.
pub fn begin(app: &App, ctx: &Context) {
    let enabled = ready(app, ctx);
    ctx.data_mut(|data| data.insert_temp(Id::unique("native-header"), enabled));
}

impl Control {
    fn key(self) -> Id {
        Id::unique("native-header").with(self)
    }

    fn icon(self) -> Icon {
        match self {
            Self::NewChat => Icon::SquarePen,
            Self::Sidebar => Icon::PanelLeft,
        }
    }

    pub(crate) fn button(
        self,
        ui: &mut Ui,
        palette: &Palette,
        size: f32,
        tooltip: &str,
    ) -> Response {
        let native = ui.ctx().data(|data| {
            data.get_temp::<bool>(Id::unique("native-header")) == Some(true)
                && data.get_temp::<bool>(self.key().with("failed")) != Some(true)
        });
        if !native || !ui.is_enabled() || egui::Popup::is_any_open(ui.ctx()) {
            return theme::icon_button(
                ui,
                self.icon(),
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
                    self.key().with("layout"),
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
            theme::paint_icon(ui, self.icon(), rect, size, palette.secondary);
        }
        response
    }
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
    let ready = ready(app, ctx);
    for control in CONTROLS {
        let placement = ctx.data_mut(|data| {
            data.remove_temp::<Option<Placement>>(control.key().with("layout"))
                .flatten()
        });
        let activate: extern "C" fn() = match control {
            Control::NewChat => new_chat,
            Control::Sidebar => toggle_sidebar,
        };
        let ok = if let Some(p) = placement.filter(|_| ready) {
            let layout = [
                p.rect.left(),
                p.rect.top(),
                p.rect.width(),
                p.size,
                ctx.pixels_per_point(),
            ]
            .map(f64::from);
            let svg = control.icon().bytes();
            let focused = ctx.memory(|m| m.has_focus(p.id));
            // SAFETY: the view belongs to this main-thread frame. AppKit copies
            // the label and image during the call. The callback is static.
            unsafe {
                fs_header_button(
                    view,
                    control == Control::Sidebar,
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
                fs_header_button(
                    view,
                    control == Control::Sidebar,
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
        if !ok {
            ctx.data_mut(|data| data.insert_temp(control.key().with("failed"), true));
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_controls_match_the_original_header_slots() {
        for (control, label) in [
            (Control::NewChat, "New chat (⌘N)"),
            (Control::Sidebar, "Hide the chat list (⌘B)"),
        ] {
            let ctx = Context::default();
            let palette = Palette::messages_light();
            theme::apply(&ctx, &palette);
            let mut original = None;
            for native in [false, true] {
                ctx.data_mut(|data| data.insert_temp(Id::unique("native-header"), native));
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let response = control.button(ui, &palette, 18.0, label);
                        if native {
                            let layout = ctx
                                .data(|data| {
                                    data.get_temp::<Option<Placement>>(control.key().with("layout"))
                                })
                                .flatten()
                                .unwrap();
                            assert_eq!(Some(layout.rect), original);
                            assert_eq!(layout.size, 18.0);
                            assert_eq!(layout.normal, palette.secondary);
                            assert_eq!(layout.hover, palette.text);
                            assert_eq!(layout.tooltip, label);
                        } else {
                            original = Some(response.rect);
                        }
                    });
                });
                output.textures_delta.clear();
            }
        }
    }
}
