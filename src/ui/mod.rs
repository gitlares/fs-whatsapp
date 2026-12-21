//! Window layout: panels, overlays, keyboard shortcuts.

pub mod accounts;
pub(crate) mod attachment_preview;
#[cfg(test)]
#[path = "../demo/attachment_preview_fixture.rs"]
pub(crate) mod attachment_preview_fixture;
#[cfg(test)]
#[path = "../demo/image_editor_fixture.rs"]
pub(crate) mod image_editor_fixture;
#[cfg(test)]
#[path = "../demo/image_preview_fixture.rs"]
pub(crate) mod image_preview_fixture;

mod blocking;
pub mod call;
pub mod calls;
mod chat_export;
pub mod chats;
pub mod communities;
pub mod conversation;
#[cfg(any(test, feature = "demo"))]
#[path = "../demo/dialog_fixture.rs"]
pub(crate) mod dialog_fixture;
pub mod dialogs;

fn show_dialogs(app: &mut App, ctx: &egui::Context) {
    dialogs::show(app);
    #[cfg(any(test, feature = "demo"))]
    if !app.window_attached {
        dialog_fixture::show(app, ctx);
    }
    #[cfg(not(any(test, feature = "demo")))]
    let _ = ctx;
}

pub(crate) mod focus;
pub mod image_editor;
pub mod image_preview;
pub mod info;
pub mod keys;
pub mod labels;
pub mod list_nav;
pub mod locations;
pub mod lock;
pub mod login;
pub mod look;
pub mod menu;
pub mod message_info;
pub mod native_dialogs;
pub(crate) mod native_pages;
pub mod new_group;
pub(crate) mod overlay;
pub mod pane;
pub mod picker;
pub mod polls;
pub mod rail;
pub mod settings;
pub mod updates;
mod viewfinder;
mod voice_bar;
pub mod widgets;

fn table_focus_id() -> egui::Id {
    egui::Id::unique("native-chat-list")
}

/// Frame in logical window points, shared by the AppKit view adapters.
fn bounds(rect: egui::Rect) -> [f32; 4] {
    [rect.left(), rect.top(), rect.width(), rect.height()]
}

use egui::{Align2, CornerRadius, Frame, Margin, Stroke, vec2};

use crate::app::App;
use crate::backend::LinkStatus;
use crate::macos::{WindowHost, chrome::Chrome};
use crate::model::{Action, Page, ToastKind};
use crate::theme::{self, Icon};

#[cfg(test)]
pub(crate) fn rect_id() -> egui::Id {
    egui::Id::unique("nav-rail")
}

#[cfg(test)]
pub(crate) fn badge_rect_id(destination: rail::Destination) -> egui::Id {
    egui::Id::unique(("nav-rail-badge", destination.id()))
}

pub(crate) fn destination_id(destination: rail::Destination) -> egui::Id {
    egui::Id::unique(("nav-rail-destination", destination.id()))
}

/// Keep the rail on the shared tab loop and short-window scroller until
/// the host moves to AppKit. The native view owns drawing and mouse input.
fn navigation_rail(app: &mut App, ui: &mut egui::Ui) {
    use focus::{Stop, TabStop};
    let rect = ui.max_rect();
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(rect_id(), rect));
    ui.spacing_mut().item_spacing.y = 0.0;
    if theme::traffic_light_inset(ui.ctx()) > 0.0 {
        let (bar, rest) = rect.split_top_bottom_at_y(rect.top() + theme::TOP_BAR_HEIGHT);
        ui.painter().rect_filled(bar, 0.0, app.palette.sidebar());
        ui.painter().rect_filled(rest, 0.0, app.palette.rail());
        let (top, _) = ui.allocate_exact_size(
            vec2(rect.width(), theme::TOP_BAR_HEIGHT + rail::GAP),
            egui::Sense::hover(),
        );
        titlebar_drag(ui, top);
    } else {
        ui.painter().rect_filled(rect, 0.0, app.palette.rail());
        ui.add_space(rail::GAP);
    }
    let minimum = rail::minimum(app);
    // Only a window too short for the rail scrolls it. One that fits
    // holds it still, so a touchpad over it cannot nudge the top plate
    // under the edge.
    let fits = ui.available_height() >= minimum;
    let height = ui.available_height().max(minimum);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("navigation-rail")
        .auto_shrink([false, false])
        .min_scrolled_height(0.0)
        .vscroll(!fits);
    if fits {
        area = area.vertical_scroll_offset(0.0);
    }
    let popup = egui::Popup::is_any_open(ui.ctx()) || !ui.is_enabled();
    area.show(ui, |ui| {
        ui.set_height(height);
        let content = ui.max_rect();
        rail::show(
            app,
            bounds(content),
            bounds(ui.clip_rect()),
            popup,
            |app, [x, y, w, h], stop, item| {
                let plate = egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
                let destination = rail::Destination::from_id(item.id);
                let id = destination
                    .map(destination_id)
                    .unwrap_or_else(|| egui::Id::unique("account-switcher"));
                let response = ui.interact(plate, id, egui::Sense::click()).tab_stop(stop);
                theme::reveal_focus(&response);
                #[cfg(test)]
                if let (Some(dest), Some(badge)) = (destination, &item.badge) {
                    let [x, y, w, h] = badge.outer.map(|v| v as i32 as f32 / 100.0);
                    let outer = egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(badge_rect_id(dest), outer));
                }
                if stop == Stop::Profile {
                    if app.window_attached
                        && item
                            .avatar
                            .as_ref()
                            .and_then(|a| a.picture.as_ref())
                            .is_some_and(|path| !std::path::Path::new(path).is_file())
                    {
                        ui.ctx().request_repaint_after(crate::app::PICTURE_CHECK);
                    }
                    #[cfg(any(test, feature = "demo"))]
                    {
                        focus::name_button(ui.ctx(), &item.access, response.id);
                        if !app.window_attached {
                            accounts::fixture::menu(app, &response);
                        }
                    }
                }
                (response.has_focus(), response.clicked())
            },
        );
    });
}

/// The colour a wallpaper choice draws under `palette`: a fixed colour as chosen, or the
/// palette's chat colour for [`WallpaperColor::Theme`], read at draw time so a theme switch or
/// Omarchy reload shows at once.
pub(crate) fn wallpaper_color(
    choice: crate::settings::WallpaperColor,
    palette: &crate::theme::Palette,
) -> egui::Color32 {
    match choice.rgb() {
        Some([r, g, b]) => egui::Color32::from_rgb(r, g, b),
        None => palette.chat,
    }
}

/// The wallpaper colour for `palette`, with Theme resolved against it.
pub(crate) fn wallpaper_background(
    settings: &crate::settings::Settings,
    palette: &crate::theme::Palette,
) -> egui::Color32 {
    wallpaper_color(settings.wallpaper_color_for(palette.dark), palette)
}

/// The conversation and settings preview share one upload per window.
/// A custom image evicts the tile, and hiding the pattern releases both.
#[derive(Clone)]
struct WallpaperTexture {
    generation: Option<u64>,
    texture: egui::TextureHandle,
}

fn wallpaper_slot() -> egui::Id {
    egui::Id::unique("chat-wallpaper")
}

pub(crate) fn forget_wallpaper(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<WallpaperTexture>(wallpaper_slot()));
}

fn cover_uv(image: egui::Vec2, area: egui::Vec2) -> egui::Rect {
    let [start, end] = crate::wallpaper::cover_uv(image.into(), area.into());
    egui::Rect::from_min_max(start.into(), end.into())
}

fn paint_wallpaper(app: &mut App, ui: &egui::Ui, rect: egui::Rect) {
    use egui::{Color32, TextureOptions};
    let ctx = ui.ctx();
    let look = app.wallpaper();
    let color = |[r, g, b, a]: [u8; 4]| Color32::from_rgba_premultiplied(r, g, b, a);
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, color(look.color));
    if look.image.is_none() && !look.doodles {
        forget_wallpaper(ctx);
        return;
    }

    let cached = ctx.data(|data| data.get_temp::<WallpaperTexture>(wallpaper_slot()));
    let texture = if let Some(slot) = cached.filter(|slot| slot.generation == look.image) {
        slot.texture
    } else {
        forget_wallpaper(ctx);
        let (image, options) = if let Some(generation) = look.image {
            let Some(image) = app.wallpaper_image.take_pixels(generation) else {
                ctx.request_repaint();
                return;
            };
            (
                image,
                TextureOptions {
                    mipmap_mode: Some(egui::TextureFilter::Linear),
                    ..TextureOptions::LINEAR
                },
            )
        } else {
            let Some(tile) = crate::wallpaper::rasterize() else {
                return;
            };
            (tile, TextureOptions::LINEAR_REPEAT)
        };
        let texture = ctx.load_texture(
            "chat-wallpaper",
            crate::bounded_image::texture_image(image),
            options,
        );
        ctx.data_mut(|data| {
            data.insert_temp(
                wallpaper_slot(),
                WallpaperTexture {
                    generation: look.image,
                    texture: texture.clone(),
                },
            )
        });
        texture
    };

    let size = texture.resolution_vec2();
    let (uv, tint) = if look.image.is_some() {
        (cover_uv(size, rect.size()), Color32::WHITE)
    } else {
        let [start, end] = crate::wallpaper::tile_uv(size.into(), bounds(rect));
        (
            egui::Rect::from_min_max(start.into(), end.into()),
            color(crate::wallpaper::doodle_ink(look.color)),
        )
    };
    painter.image(texture.id(), rect, uv, tint);
}

#[cfg(test)]
pub(crate) fn wallpaper_texture_ids(
    ctx: &egui::Context,
) -> (Option<egui::TextureId>, Option<egui::TextureId>) {
    match ctx.data(|data| data.get_temp::<WallpaperTexture>(wallpaper_slot())) {
        Some(slot) if slot.generation.is_some() => (Some(slot.texture.id()), None),
        Some(slot) => (None, Some(slot.texture.id())),
        None => (None, None),
    }
}

/// Mount above the conversation only after its native controls have settled.
pub fn sync_playback(app: &mut App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    voice_bar::sync(app, ppp, host, popup);
    viewfinder::sync(app, ppp, host);
}

/// The pane with no chat open: what WhatsApp shows there, a way to start a
/// call, and what FS Whats's calls are.
fn start_call(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::gettext;
    let palette = app.palette;
    let locale = app.locale;
    let height = ui.available_height();
    ui.vertical_centered(|ui| {
        ui.add_space((height / 2.0 - 110.0).max(24.0));
        let label = gettext(locale, "Start call");
        let response = theme::circle_button(
            ui,
            Icon::PhonePlus,
            72.0,
            palette.accent,
            palette.accent_hover,
            palette.on_accent,
            label.as_ref(),
        );
        if response.clicked() {
            app.actions.push(Action::ShowNewCall(true));
        }
        ui.add_space(10.0);
        theme::text(ui, label.as_ref(), theme::semibold(15.0), palette.text);
        ui.add_space(18.0);
        ui.set_max_width(360.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(gettext(
                    locale,
                    "Call one person by voice or video, or choose a call in the list to see it.",
                ))
                .font(theme::regular(13.5))
                .color(palette.secondary),
            )
            .wrap()
            .selectable(false),
        );
    });
}

/// Restores the context style after the frame, including on early returns.
pub(crate) struct CursorStyleGuard(egui::Context);

impl Drop for CursorStyleGuard {
    fn drop(&mut self) {
        self.0
            .global_style_mut(|style| style.visuals.text_cursor.blink = true);
    }
}

/// Stop blinking after inactivity, and restart on input or a focus change.
/// The state belongs to the egui context so a replacement window starts fresh.
/// Keep the returned guard alive while drawing, including top-level modals.
pub(crate) fn idle_text_cursor(ui: &mut egui::Ui, user_input: bool) -> Option<CursorStyleGuard> {
    if !ui.visuals().text_cursor.blink {
        return None;
    }
    let ctx = ui.ctx();
    let (now, window_focused) = ctx.input(|input| (input.time, input.focused));
    let focus = if window_focused {
        ctx.memory(|memory| memory.focused().map(|id| id.value()))
    } else {
        None
    };
    let id = egui::Id::unique("idle-text-cursor");
    let blink = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<crate::motion::CursorActivity>(id)
            .blinking(now, focus, user_input)
    });
    if blink {
        return None;
    }
    ui.style_mut().visuals.text_cursor.blink = false;
    let ctx = ui.ctx();
    if ctx.global_style().visuals.text_cursor.blink {
        ctx.global_style_mut(|style| style.visuals.text_cursor.blink = false);
        Some(CursorStyleGuard(ctx.clone()))
    } else {
        None
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    app.voice_bar = None;
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    track_keyboard_focus(ctx);
    info::release_thumbnails(app, ctx);
    // The message list sets it again when it is drawn with focus.
    app.messages_focused = false;
    crate::macos::chat_list::apply_menu(app);
    // Locked, nothing else is drawn: no chat list, no messages, no dialogs,
    // no toasts, and no shortcut reaches them.
    if app.app_lock.is_locked() {
        titlebar_strip(app, ui);
        keys::locked(app, ctx);
        if let Some(wait) = app.app_lock.wait_left() {
            ctx.request_repaint_after(wait.min(std::time::Duration::from_secs(1)));
        }
        // Clear the former editor's keyboard target. The secure text field
        // belongs exclusively to AppKit and bypasses the renderer.
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        focus_ring(app, ctx);
        announce(app);
        return;
    }
    #[cfg(any(test, feature = "demo"))]
    if !app.window_attached
        && app.dialog.is_none()
        && (app.picker.is_some() || app.reaction_target.is_some())
    {
        fixture_picker_input(app, ctx);
    }
    keys::handle(app, ctx);
    history_buttons(app, ctx);
    let main_navigation = app.is_linked()
        && app.chat_view()
        && app.dialog.is_none()
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && app.image_preview.is_none()
        && app.picture_edit.is_none()
        && app.camera.is_none()
        && app.sticker_view.is_none()
        && app.emoji_start.is_none()
        && app.mention_start.is_none()
        // Selection keeps egui's order so Tab can reach message checkboxes.
        && app.selection.is_none()
        // The day filter keeps egui's own order among its days.
        && !app.chat_search_calendar
        // The call screen covers the chats.
        && (app.call.is_none() || app.call_surface_hidden)
        // A name typed in the info panel keeps Tab between its fields.
        && !(app.info_visible()
            && (app.contact_edit.is_some()
                || app.group_name_edit.is_some()
                || app.group_description_edit.is_some()))
        && !egui::Popup::is_any_open(ctx);
    focus::begin(ctx, main_navigation);
    // The open chat's composer records its rect again below, if there is one.
    ctx.data_mut(|data| data.remove::<egui::Rect>(composer_rect_id()));
    titlebar_strip(app, ui);
    if !app.is_linked() {
        login::show(app, theme::traffic_light_inset(ctx));
        show_dialogs(app, ctx);
        overlay::finish(ctx);
        toasts(app, ctx);
        focus_ring(app, ctx);
        announce(app);
        return;
    }
    // AppKit covers the window. Skip the chat, its textures and its focus
    // targets while watching. On an action frame the opener must exist
    // again so closing the viewer can give it focus in overlay::settle.
    if overlay::media(app) == Some(overlay::Media::Viewer)
        && app.actions.is_empty()
        && reserve_viewer(app, ctx)
    {
        focus::finish(ctx, main_navigation);
        overlay::finish(ctx);
        return;
    }
    // A call the reader stepped away from keeps a strip along the bottom.
    call::strip(app, ui);
    main_view(app, ui);
    right::finish(app, ctx);
    focus::finish(ctx, main_navigation);
    show_picker(app, ctx);
    show_dialogs(app, ctx);
    call::show(app, ctx);
    media_barrier(app, ctx);

    overlay::finish(ctx);
    toasts(app, ctx);
    focus_ring(app, ctx);
    announce(app);
}

fn reserve_viewer(app: &App, ctx: &egui::Context) -> bool {
    crate::macos::photo_viewer::reserve(
        app,
        rail::lights_past(theme::traffic_light_inset(ctx), 0.0),
        ctx.zoom_factor(),
    )
}

/// AppKit owns media interaction. Keep background widgets out of hit testing.
fn media_barrier(app: &mut App, ctx: &egui::Context) {
    #[cfg(test)]
    if !app.window_attached {
        image_preview_fixture::show_sticker(app, ctx);
        image_editor_fixture::show(app, ctx);
        return;
    }
    let Some(owner) = overlay::media(app) else {
        return;
    };
    if owner == overlay::Media::Viewer && !reserve_viewer(app, ctx) {
        return;
    }
    egui::Modal::new(widgets::media_id(owner))
        .frame(egui::Frame::NONE)
        .backdrop_color(egui::Color32::TRANSPARENT)
        .show(ctx, |_| {});
}

/// Only a visible host can submit native accessibility notifications.
fn announce(app: &mut App) {
    if cfg!(test) || app.window_attached {
        app.announcer.show(!app.app_lock.is_locked());
    }
}

/// The open chat or page with the rail and the chat list beside it.
fn main_view(app: &mut App, ui: &mut egui::Ui) {
    labels::apply_native(app);
    settings::apply_native(app);
    // Reserve the regions of the AppKit split view for the remaining
    // drawing and keyboard navigation. No egui panels track the divider.
    let region = ui.available_rect_before_wrap();
    let width = crate::macos::split::list_width(region.width(), app.settings.sidebar_width);
    let (rail_rect, rest) = region.split_left_right_at_x(region.left() + rail::WIDTH);
    let (list_rect, detail) = rest.split_left_right_at_x(rest.left() + width);
    let mut pane_ui = |id, rect| {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.shrink_clip_rect(rect);
        child
    };
    navigation_rail(app, &mut pane_ui("chat-rail", rail_rect));
    chats::show(app, &mut pane_ui("chats", list_rect));
    let ui = &mut pane_ui("workspace-detail", detail);
    let search_overlay = right::show(app, ui);
    let info_overlay = info::show(app, ui);
    central_frame(app).show(ui, |ui| {
        let top = ui.max_rect();
        ui.expand_to_include_rect(top);
        match app.page {
            Page::Settings | Page::Wallpaper => {
                banner(app, ui);
                let rect = ui.available_rect_before_wrap();
                let covered = app.dialog.is_some()
                    || app.call_screen_up()
                    || app.media_overlay_up()
                    || egui::Popup::is_any_open(ui.ctx());
                settings::show(app, bounds(rect), covered);
                ui.advance_cursor_after_rect(rect);
            }
            Page::Chats => conversation::show(app, ui),
            // The open chat stays beside the call history.
            Page::Calls if app.current_chat().is_some() => conversation::show(app, ui),
            Page::Calls => {
                banner(app, ui);
                start_call(app, ui);
            }
            Page::Updates => {
                banner(app, ui);
                let rect = ui.available_rect_before_wrap();
                if app.status_viewer.is_some()
                    && !app.status_composing
                    && app.dialog.is_none()
                    && !app.media_overlay_up()
                    && !app.call_screen_up()
                    && !ui.memory(|m| m.focused().is_some())
                {
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                        app.actions.push(Action::PreviousStatus);
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                        app.actions.push(Action::NextStatus);
                    }
                }
                updates::show(app, bounds(rect), ui.ctx().zoom_factor(), |delay| {
                    ui.ctx().request_repaint_after(delay)
                });
                ui.advance_cursor_after_rect(rect);
            }
            Page::Communities if app.current_chat().is_some() => conversation::show(app, ui),
            Page::Communities => {
                banner(app, ui);
                let rect = ui.available_rect_before_wrap();
                communities::show(app, bounds(rect));
                ui.advance_cursor_after_rect(rect);
            }
        }
        if app.dropping && !crate::macos::history::covering() {
            drop_target(app, ui, top);
        }
    });
    if let Some(region) = search_overlay {
        right::show_overlay(app, ui.ctx(), region);
    }
    if let Some(region) = info_overlay {
        info::show_overlay(app, ui.ctx(), region);
    }
}

/// Query the desktop preference on the UI thread. Headless layouts have no NSApp.
fn reduce_motion() -> bool {
    if objc2::MainThreadMarker::new().is_some() {
        return objc2_app_kit::NSWorkspace::sharedWorkspace()
            .accessibilityDisplayShouldReduceMotion();
    }
    false
}

fn central_background(app: &App) -> egui::Color32 {
    // The Calls tab shows the open chat beside its history, or its own pane.
    let chats = app.page == Page::Chats;
    let conversation = app.current_chat().is_some()
        && matches!(app.page, Page::Chats | Page::Calls | Page::Communities);
    if (conversation || chats) && app.palette.vibrant() {
        // The conversation paints its own translucent background.
        egui::Color32::TRANSPARENT
    } else if conversation {
        wallpaper_background(&app.settings, &app.palette)
    } else if chats {
        // No chat is open: the theme's own chat colour, not a wallpaper
        // colour picked for conversations (#829).
        app.palette.chat
    } else {
        app.palette.panel
    }
}

fn central_frame(app: &App) -> Frame {
    let stroke = if app.page == Page::Wallpaper {
        let color = if app.palette.dark {
            egui::Color32::from_rgba_unmultiplied(233, 237, 239, 32)
        } else {
            egui::Color32::from_rgba_unmultiplied(10, 10, 10, 32)
        };
        Stroke::new(1.0, color)
    } else {
        Stroke::NONE
    };

    let background = central_background(app);
    // An open conversation paints its wallpaper over the whole central
    // panel. Its opaque background already covers this fill, so drawing it
    // twice wastes GPU work on every scroll. Keep the fill beneath alpha
    // themes, where it can show through.
    let conversation_covers_panel = matches!(app.page, Page::Chats)
        && app.current_chat().is_some()
        && !app.palette.vibrant()
        && background.a() == 255;
    Frame::new()
        .fill(if conversation_covers_panel {
            egui::Color32::TRANSPARENT
        } else {
            background
        })
        .stroke(stroke)
}

/// Steps through the window's history with the mouse's side buttons, as a
/// browser does: `Extra1` (Back) goes back, `Extra2` (Forward) forward.
/// Overlays are not places, and the buttons stay out of them while one is
/// open, as the keyboard's own shortcuts do: the media viewer, a dialog, the
/// update screen, a picker, a reaction, a recording, a message selection, or
/// a menu.
fn history_buttons(app: &mut App, ctx: &egui::Context) {
    if app.image_preview.is_some()
        || app.dialog.is_some()
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
        || app.selection.is_some()
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    let (mut back, mut forward) = (false, false);
    ctx.input_mut(|input| {
        input.events.retain(|event| match event {
            egui::Event::PointerButton {
                button: egui::PointerButton::Extra1,
                pressed,
                ..
            } => {
                back |= *pressed;
                false
            }
            egui::Event::PointerButton {
                button: egui::PointerButton::Extra2,
                pressed,
                ..
            } => {
                forward |= *pressed;
                false
            }
            _ => true,
        });
    });
    if back {
        app.actions.push(Action::NavigateBack);
    }
    if forward {
        app.actions.push(Action::NavigateForward);
    }
}

/// Where the focus ring was drawn this frame, used by interaction tests.
pub fn focus_ring_id() -> egui::Id {
    egui::Id::unique("focus-ring")
}

/// Tab shows where focus is; a pointer press hides it again. Widgets scroll
/// themselves into view through `theme::reveal_focus`. In a list that rings
/// its current item, the keys that move the item
/// count as keyboard navigation too: the reader may have reached the list by
/// a shortcut or a screen reader rather than Tab.
fn track_keyboard_focus(ctx: &egui::Context) {
    // Checked before the list registers again this frame, so last frame's
    // registration counts.
    let in_list = ctx
        .memory(|memory| memory.focused())
        .is_some_and(|id| focus::control(ctx, focus::Stop::Messages) == Some(id));
    let (navigated, pressed) = ctx.input(|input| {
        let navigated = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key,
                    pressed: true,
                    ..
                } if *key == egui::Key::Tab
                    || (in_list
                        && matches!(
                            key,
                            egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::ArrowLeft
                                | egui::Key::ArrowRight
                                | egui::Key::Home
                                | egui::Key::End
                                | egui::Key::PageUp
                                | egui::Key::PageDown
                        ))
            )
        });
        (navigated, input.pointer.any_pressed())
    });
    let mut keyboard = ctx.data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    if navigated {
        keyboard = true;
    } else if pressed {
        keyboard = false;
    }
    ctx.data_mut(|data| data.insert_temp(theme::keyboard_focus_id(), keyboard));
    ctx.data_mut(|data| data.remove::<egui::Rect>(focus_ring_id()));
}

/// Outlines the focused widget after keyboard navigation. Custom widgets
/// paint themselves; a shared fallback covers them while shaped controls and
/// frameless editors register their visible bounds.
fn focus_ring(app: &App, ctx: &egui::Context) {
    let keyboard = ctx.data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    let Some(response) = ctx
        .memory(|memory| memory.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    // The glass composer shows its insertion caret instead of a focus frame.
    // Its individual keyboard controls retain their own visible rings.
    if response.id == conversation::composer_id() {
        return;
    }
    let custom = ctx
        .data(|data| data.get_temp::<theme::FocusOutline>(response.id.with("focus-outline")))
        .filter(|outline| outline.frame == ctx.cumulative_frame_nr());
    // A list rings its current item only. With that item not drawn this
    // frame there is nothing to ring, and never the whole list.
    if custom.is_none() && focus::control(ctx, focus::Stop::Messages) == Some(response.id) {
        return;
    }
    if !keyboard && !ctx.text_edit_focused() {
        return;
    }
    let rect = custom.map_or(response.rect, |outline| outline.rect);
    if !rect.is_positive() {
        return;
    }
    let ring = rect;
    let radius = custom.map_or(f32::from(theme::RADIUS_SMALL), |outline| outline.radius);
    let clip = custom.map_or(response.interact_rect, |outline| outline.clip);
    // An inset accent border would disappear on a filled primary button.
    let color = if custom.is_some_and(|outline| outline.fill == app.palette.accent) {
        app.palette.on_accent
    } else {
        app.palette.accent
    };
    // Standard egui editors already paint the theme's one-point focus stroke.
    // Frameless editors register their enclosing field above. Never double up.
    if custom.is_some() || !ctx.text_edit_focused() {
        // Paint in the control's own layer. A global Tooltip layer would put
        // focus above dialogs, menus, and even toast notifications.
        ctx.layer_painter(response.layer_id)
            .with_clip_rect(clip)
            .rect_stroke(
                ring,
                radius,
                Stroke::new(theme::FOCUS_STROKE_WIDTH, color),
                egui::StrokeKind::Inside,
            );
    }
    ctx.data_mut(|data| data.insert_temp(focus_ring_id(), ring));
    ctx.data_mut(|data| data.insert_temp(focus_ring_id().with("layer"), response.layer_id));
}

/// Keep the destination inside the conversation, independent of sidebar width.
fn drop_target(app: &App, ui: &mut egui::Ui, pane: egui::Rect) {
    let Some(chat) = app.current_chat() else {
        return;
    };
    let palette = app.palette;
    let bounds = pane.shrink(4.0);
    if bounds.width() < 80.0 || bounds.height() < 80.0 {
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("drop-target"));
    let mut overlay = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(pane));
    overlay.set_clip_rect(pane.intersect(ui.clip_rect()));
    let painter = overlay.painter();
    painter.rect(
        bounds,
        20.0,
        palette.accent.gamma_multiply(0.055),
        Stroke::new(1.5, palette.accent.gamma_multiply(0.65)),
        egui::StrokeKind::Inside,
    );
    let center = bounds.center();
    let tall = bounds.height() >= 152.0;
    let width = (bounds.width() - 16.0).min(256.0);
    let card = egui::Rect::from_center_size(center, vec2(width, if tall { 132.0 } else { 68.0 }));
    let radius = CornerRadius::same(22);
    painter.add(palette.float_shadow().as_shape(card, radius));
    painter.rect(
        card,
        radius,
        palette.overlay.gamma_multiply(0.97),
        Stroke::new(1.0, palette.text.gamma_multiply(0.09)),
        egui::StrokeKind::Inside,
    );
    if tall {
        let icon = egui::Rect::from_center_size(center - vec2(0.0, 26.0), vec2(24.0, 24.0));
        painter.circle_filled(icon.center(), 22.0, palette.accent.gamma_multiply(0.11));
        theme::paint_icon(&overlay, Icon::Download, icon, 24.0, palette.accent);
    }
    let title = crate::i18n::gettext(app.locale, "Add attachments");
    let name = app.chat_title(chat);
    for (text, font, color, dy) in [
        (title.as_ref(), theme::semibold(15.0), palette.text, -11.0),
        (name.as_str(), theme::regular(13.0), palette.secondary, 11.0),
    ] {
        let line = widgets::line(&overlay, text, font, color, width - 24.0, 1);
        line.paint(
            &overlay,
            center + vec2(0.0, dy + if tall { 26.0 } else { 0.0 }) - line.size() * 0.5,
            color,
        );
    }
}

/// Connection and history-sync banner.
fn banner(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let (icon, text, color, retry) = match &app.link {
        LinkStatus::Connected if app.syncing => (
            Icon::Refresh,
            match app.sync_percent {
                Some(percent) => {
                    crate::i18n::gettext(app.locale, "Loading chat history… {percent}%")
                        .replace("{percent}", &percent.to_string())
                }
                None => crate::i18n::gettext(app.locale, "Loading chat history…").into_owned(),
            },
            palette.accent,
            false,
        ),
        LinkStatus::Connected => return,
        LinkStatus::Starting | LinkStatus::Connecting => (
            Icon::Refresh,
            crate::i18n::gettext(app.locale, "Connecting to WhatsApp…").into_owned(),
            palette.secondary,
            false,
        ),
        LinkStatus::Disconnected { reason } => (
            Icon::WifiOff,
            crate::i18n::gettext(app.locale, "Offline ({reason}). Reconnecting…")
                .replace("{reason}", reason),
            palette.warning,
            true,
        ),
        LinkStatus::Failed(message) => (Icon::CircleAlert, message.clone(), palette.danger, true),
        LinkStatus::Unlinked { .. } | LinkStatus::LoggedOut => (
            Icon::Smartphone,
            crate::i18n::gettext(app.locale, "Not linked to a phone").into_owned(),
            palette.warning,
            false,
        ),
    };
    egui::Panel::top("banner")
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(palette.panel)
                .inner_margin(Margin::symmetric(14, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Progress/connection events wake the window. A long history
                // sync must not redraw every message just to spin this icon.
                theme::icon(ui, icon, 15.0, color);
                theme::text(ui, text, theme::medium(13.0), palette.text);
                if retry {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::soft_button(
                            ui,
                            &palette,
                            Some(Icon::Refresh),
                            &crate::i18n::gettext(app.locale, "Retry"),
                            false,
                        )
                        .clicked()
                        {
                            app.actions.push(Action::Reconnect);
                        }
                    });
                }
            });
        });
}

/// Where the open chat's composer was drawn this frame.
pub fn composer_rect_id() -> egui::Id {
    egui::Id::unique("composer-rect")
}

/// Stable id of a toast's close button, used by interaction tests.
pub fn toast_close_id(index: usize) -> egui::Id {
    egui::Id::unique(("toast-close", index))
}

fn toasts(app: &mut App, ctx: &egui::Context) {
    if app.toasts.is_empty() {
        return;
    }
    // The native history draws the toasts itself, above the messages.
    if crate::macos::history::covering() {
        let bottom = ctx
            .data(|data| data.get_temp::<egui::Rect>(composer_rect_id()))
            .map_or(20.0, |composer| {
                ctx.content_rect().bottom() - composer.top() + 12.0
            });
        crate::macos::history::toasts(
            app.toasts
                .iter()
                .map(|toast| (toast.message.clone(), toast.kind == ToastKind::Error))
                .collect(),
            bottom,
        );
        return;
    }
    let palette = app.palette;
    let lifetime = crate::app::INFO_TOAST_LIFETIME.as_secs_f32();
    // Errors carry buttons, so the area must take clicks while one is shown.
    let has_error = app
        .toasts
        .iter()
        .any(|toast| toast.kind == ToastKind::Error);
    let mut actions = Vec::new();
    // Stay clear of the composer: an error waiting to be dismissed must not
    // cover the send button.
    let bottom = ctx
        .data(|data| data.get_temp::<egui::Rect>(composer_rect_id()))
        .map_or(20.0, |composer| {
            ctx.content_rect().bottom() - composer.top() + 12.0
        });
    egui::Area::new(egui::Id::unique("toasts"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -bottom))
        .order(egui::Order::Tooltip)
        .interactable(has_error)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (index, toast) in app.toasts.iter().enumerate() {
                let error = toast.kind == ToastKind::Error;
                // Errors appear at once: fading in needs frames that an idle
                // window does not draw.
                let alpha = if error {
                    1.0
                } else {
                    let age = toast.created.elapsed().as_secs_f32();
                    if age < 0.15 {
                        age / 0.15
                    } else if age > lifetime - 0.4 {
                        ((lifetime - age) / 0.4).clamp(0.0, 1.0)
                    } else {
                        1.0
                    }
                };
                ui.set_opacity(alpha);
                Frame::new()
                    .fill(palette.overlay)
                    .stroke(Stroke::new(1.0, palette.outline))
                    .corner_radius(CornerRadius::same(theme::RADIUS))
                    .inner_margin(Margin::symmetric(14, 10))
                    .shadow(palette.float_shadow())
                    .show(ui, |ui| {
                        // Size to the message up to a readable maximum.
                        let font = theme::medium(13.5);
                        let laid = ui.painter().layout(
                            toast.message.clone(),
                            font.clone(),
                            palette.text,
                            (ctx.content_rect().width() - 150.0).clamp(80.0, 360.0),
                        );
                        let buttons = if error { 2.0 * 26.0 + 12.0 } else { 0.0 };
                        let text = widgets::line(
                            ui,
                            &toast.message,
                            font,
                            palette.text,
                            laid.size().x + 1.0,
                            usize::MAX,
                        );
                        ui.set_width(laid.size().x + 26.0 + buttons);
                        ui.horizontal(|ui| {
                            ui.set_min_height(text.size().y.max(26.0));
                            let (icon, color) = if error {
                                (Icon::CircleAlert, palette.danger)
                            } else {
                                (Icon::CircleCheck, palette.accent)
                            };
                            theme::icon(ui, icon, 16.0, color);
                            // Keep the text clear of the buttons beside it.
                            let (rect, _) =
                                ui.allocate_exact_size(text.size(), egui::Sense::hover());
                            text.paint(ui, rect.min, palette.text);
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(toast_close_id(index).with("text"), rect);
                            });
                            if error {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let close = theme::icon_button(
                                            ui,
                                            Icon::X,
                                            14.0,
                                            palette.secondary,
                                            palette.text,
                                            &crate::i18n::gettext(app.locale, "Dismiss"),
                                        );
                                        // Store the rect for interaction tests.
                                        ui.ctx().data_mut(|data| {
                                            data.insert_temp(toast_close_id(index), close.rect)
                                        });
                                        if close.clicked() {
                                            actions.push(Action::DismissToast(index));
                                        }
                                        if theme::icon_button(
                                            ui,
                                            Icon::Copy,
                                            14.0,
                                            palette.secondary,
                                            palette.text,
                                            &crate::i18n::gettext(app.locale, "Copy this message"),
                                        )
                                        .clicked()
                                        {
                                            actions.push(Action::CopyText(toast.message.clone()));
                                        }
                                    },
                                );
                            }
                        });
                    });
            }
        });
    app.actions.extend(actions);
}

/// Reserve a draggable strip under the traffic lights on linking and lock screens.
fn titlebar_strip(app: &App, ui: &mut egui::Ui) {
    let linked = app.is_linked() && !app.app_lock.is_locked();
    if linked {
        return;
    }
    let inset = theme::titlebar_inset(ui.ctx());
    if inset == 0.0 {
        return;
    }
    let fill = if linked {
        app.palette.panel
    } else {
        app.palette.window
    };
    egui::Panel::top("titlebar")
        .exact_size(inset)
        .show_separator_line(false)
        .frame(Frame::new().fill(fill))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            titlebar_drag(ui, rect);
        });
}

/// `bar` adjusted so the room above and below the 14-point traffic lights
/// is a whole number of window points at `zoom`.
pub fn appkit_bar_height(bar: f32, zoom: f32) -> f32 {
    const BUTTON: f32 = 14.0;
    let room = ((bar * zoom - BUTTON) / 2.0).round().max(0.0);
    (2.0 * room + BUTTON) / zoom
}

fn chrome_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique("window-chrome").with(ctx.viewport_id())
}

/// Reapply after AppKit lays out a resized or recreated window. The result
/// belongs to this viewport and expires when its context is dropped.
pub fn align_traffic_lights(host: WindowHost<'_>, ctx: &egui::Context, bar: f32) {
    let id = chrome_id(ctx);
    if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        ctx.data_mut(|data| data.remove::<Chrome>(id));
        return;
    }
    let chrome = Chrome::align(host, bar * ctx.zoom_factor());
    ctx.data_mut(|data| *data.get_temp_mut_or(id, chrome) = chrome);
}

pub(crate) fn window_chrome(ctx: &egui::Context) -> Chrome {
    let id = chrome_id(ctx);
    ctx.data(|data| data.get_temp::<Chrome>(id).unwrap_or_default())
}

/// Only the empty header background drags. Widgets laid out on top keep
/// their clicks, and the background never enters the keyboard focus order.
pub fn titlebar_drag(ui: &mut egui::Ui, rect: egui::Rect) {
    if ui.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let hit = ui.interact(
        rect,
        ui.scope_id().with("window-drag"),
        egui::Sense::CLICK | egui::Sense::DRAG,
    );
    if (hit.is_pointer_button_down_on() || hit.clicked())
        && ui.input(|input| input.pointer.primary_pressed())
    {
        window_chrome(ui.ctx()).press(ui.input(|input| input.pointer.primary_down()));
    }
}

#[cfg(test)]
pub(crate) mod idle_tests {
    use super::*;
    use crate::app::EventHost;
    use crate::motion::{STEP, request_frame, request_frame_after};
    use std::time::Duration;

    #[test]
    fn idle_text_field_does_not_keep_requesting_cursor_repaints() {
        let ctx = reading(false);
        let field = egui::Id::unique("idle-field");
        ctx.memory_mut(|memory| memory.request_focus(field));
        let mut text = String::new();
        let mut draw = |ui: &mut egui::Ui| {
            let _cursor_style = idle_text_cursor(ui, false);
            ui.add(egui::TextEdit::singleline(&mut text).id(field));
        };
        // egui styles a widget it has not seen before by its default state
        // and asks for another pass to style it right.
        let _ = delay_after(&ctx, 1.0, &mut draw);
        let _ = delay_after(&ctx, 1.1, &mut draw);
        let idle = delay_after(&ctx, 7.0, &mut draw);
        assert!(idle > Duration::from_secs(1), "idle redraw in {idle:?}");

        let active = delay_after(&ctx, 8.0, |ui| {
            let _cursor_style = idle_text_cursor(ui, true);
            ui.add(egui::TextEdit::singleline(&mut text).id(field));
        });
        assert!(active < Duration::from_secs(1), "cursor did not resume");
    }

    #[test]
    fn idle_modal_field_stops_blinking_and_restores_the_context_style() {
        let ctx = reading(false);
        let field = egui::Id::unique("modal-field");
        let mut text = String::new();
        let mut draw = |ui: &mut egui::Ui| {
            let _cursor_style = idle_text_cursor(ui, false);
            egui::Modal::new(egui::Id::unique("modal")).show(ui.ctx(), |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(field));
            });
        };
        ctx.memory_mut(|memory| memory.request_focus(field));
        let _ = delay_after(&ctx, 1.0, &mut draw);
        let _ = delay_after(&ctx, 2.0, &mut draw);
        let idle = delay_after(&ctx, 7.0, &mut draw);
        assert!(idle > Duration::from_secs(1), "modal redraw in {idle:?}");
        assert!(ctx.global_style().visuals.text_cursor.blink);
    }

    /// Runs one pass at `time` and returns how long egui asks the window to
    /// wait before the next one.
    fn delay_after(ctx: &egui::Context, time: f64, draw: impl FnMut(&mut egui::Ui)) -> Duration {
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            draw,
        );
        output.textures_delta.clear();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// A context with AccessKit on or off, past the passes egui asks for
    /// by itself after starting.
    pub(crate) fn reading(reader: bool) -> egui::Context {
        let ctx = egui::Context::default();
        if reader {
            ctx.enable_accesskit();
        }
        settle(&ctx);
        ctx
    }

    /// Runs empty passes until egui asks for no further frame.
    fn settle(ctx: &egui::Context) {
        for _ in 0..10 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| ());
            output.textures_delta.clear();
            if output.viewport_output[&egui::ViewportId::ROOT].repaint_delay == Duration::MAX {
                return;
            }
        }
        panic!("egui kept asking for frames");
    }

    /// A delay of one step: egui waits as long as it is asked to.
    fn is_a_step(delay: Duration) -> bool {
        delay == STEP
    }

    #[test]
    fn the_probe_follows_accesskit_and_adds_no_node() {
        let nodes = |reader: bool, probe: bool| {
            let ctx = reading(reader);
            let mut attached = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label("text");
                if probe {
                    attached = Some(ui.ctx().stepped_motion());
                }
            });
            output.textures_delta.clear();
            let count = output
                .platform_output
                .accesskit_update
                .map(|update| update.nodes.len());
            (attached, count)
        };
        assert_eq!(nodes(false, true), (Some(false), None));
        let (attached, probed) = nodes(true, true);
        assert_eq!(attached, Some(true));
        assert_eq!(probed, nodes(true, false).1);
        assert!(probed.is_some());
    }

    #[test]
    fn decorative_frames_are_immediate_without_a_reader_and_stepped_with_one() {
        let plain = delay_after(&reading(false), 0.0, |ui| request_frame(ui.ctx()));
        assert_eq!(plain, Duration::ZERO);
        let stepped = delay_after(&reading(true), 0.0, |ui| request_frame(ui.ctx()));
        assert!(is_a_step(stepped), "{stepped:?}");
    }

    #[test]
    fn timed_animations_wait_at_least_a_step_with_a_reader() {
        let timed = |reader: bool, delay: u64| {
            delay_after(&reading(reader), 0.0, |ui| {
                request_frame_after(ui.ctx(), Duration::from_millis(delay));
            })
        };
        // Without a reader every delay is what was asked for.
        assert_eq!(timed(false, 33), Duration::from_millis(33));
        assert_eq!(timed(false, 150), Duration::from_millis(150));
        assert!(is_a_step(timed(true, 33)), "{:?}", timed(true, 33));
        // A slower animation keeps its own pace.
        assert_eq!(timed(true, 150), Duration::from_millis(150));
    }

    /// Schedules passes the way eframe does, the next one `repaint_delay`
    /// after the previous ended, and counts them over two seconds.
    fn frames_in_two_seconds(reader: bool) -> usize {
        let ctx = reading(reader);
        // A frame of a maximised 4K window costs about this much.
        let cost = 0.010;
        let mut time = 0.0;
        let mut frames = 0;
        while time < 2.0 {
            let delay = delay_after(&ctx, time, |ui| request_frame(ui.ctx()));
            frames += 1;
            // An immediate repaint waits for the next refresh at most.
            time += cost + delay.as_secs_f64().max(1.0 / 60.0 - cost);
        }
        frames
    }

    #[test]
    fn stepped_animations_draw_about_ten_frames_a_second() {
        let stepped = frames_in_two_seconds(true);
        assert!((18..=24).contains(&stepped), "{stepped} frames in 2 s");
        let plain = frames_in_two_seconds(false);
        assert!(plain >= 118, "{plain} frames in 2 s");
    }

    #[test]
    fn minimized_window_needs_no_decorative_timer() {
        let ctx = reading(false);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .minimized = Some(true);
        let mut output = ctx.run_ui(input, |ui| {
            request_frame(ui.ctx());
            request_frame_after(ui.ctx(), STEP);
        });
        output.textures_delta.clear();
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            Duration::MAX
        );
    }

    #[test]
    fn measured_width_is_local_to_the_window_and_does_not_zoom() {
        let ctx = egui::Context::default();
        let id = chrome_id(&ctx);
        ctx.data_mut(|data| data.get_temp_mut_or_default::<Chrome>(id).inset = 90.0);
        ctx.set_zoom_factor(1.5);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            assert_eq!(theme::traffic_light_inset(ui.ctx()), 60.0);
        });
        output.textures_delta.clear();
        assert_eq!(theme::traffic_light_inset(&egui::Context::default()), 84.0);
    }

    #[test]
    fn settings_uses_panel_background_not_wallpaper_color() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Settings;
        app.palette = crate::theme::Palette::light();

        assert_eq!(central_background(&app), app.palette.panel);
        assert_eq!(central_frame(&app).stroke, Stroke::NONE);

        app.palette = crate::theme::Palette::dark();
        assert_eq!(central_background(&app), app.palette.panel);
        assert_eq!(central_frame(&app).stroke, Stroke::NONE);

        app.page = Page::Wallpaper;
        assert_eq!(
            central_frame(&app).stroke,
            Stroke::new(
                1.0,
                egui::Color32::from_rgba_unmultiplied(233, 237, 239, 32)
            )
        );
    }

    /// With no chat open the pane follows the theme, even when a fixed
    /// wallpaper colour is chosen for conversations (#829).
    #[test]
    fn the_pane_without_a_chat_follows_the_theme() {
        let root = tempfile::tempdir().unwrap();
        let settings = crate::settings::Settings {
            wallpaper_color: crate::settings::WallpaperColor::Beige,
            dark_wallpaper_color: crate::settings::WallpaperColor::Nordic,
            ..Default::default()
        };
        let mut app = App::headless(crate::paths::AppDirs::under(root.path()), settings).0;
        app.page = Page::Chats;
        for palette in [
            crate::theme::Palette::light(),
            crate::theme::Palette::dark(),
        ] {
            app.palette = palette;
            assert_eq!(central_background(&app), app.palette.chat);
            assert_eq!(central_frame(&app).fill, app.palette.chat);
        }
        let chat = crate::model::Chat::new("test-chat".into(), "Test".into());
        app.open_chat = Some(chat.id.clone());
        app.chats.push(chat);
        assert_eq!(
            central_background(&app),
            wallpaper_color(crate::settings::WallpaperColor::Nordic, &app.palette),
            "an open chat keeps its wallpaper colour"
        );
    }

    #[test]
    fn drop_prompt_centers_both_lines_in_the_conversation() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let chat = crate::model::Chat::new("demo".into(), "Ada Lovelace".into());
        app.open_chat = Some(chat.id.clone());
        app.chats.push(chat);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_max(egui::pos2(350.0, 0.0), egui::pos2(1050.0, 565.0));
        let mut output = ctx.run_ui(Default::default(), |ui| drop_target(&app, ui, rect));
        output.textures_delta.clear();
        let title = crate::i18n::gettext(app.locale, "Add attachments");
        let name = app.chat_title(&app.chats[0]);
        let mut found = std::collections::HashSet::new();
        for clipped in output.shapes {
            if let egui::Shape::Text(label) = clipped.shape
                && [name.as_str(), title.as_ref()].contains(&label.galley.text())
            {
                let bounds = label.visual_bounding_rect();
                assert!((bounds.center().x - rect.center().x).abs() < 4.0);
                assert!(!label.galley.elided);
                found.insert(label.galley.text().to_owned());
            }
        }
        assert_eq!(found.len(), 2);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn conversation_skips_only_a_redundant_opaque_background() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let chat = crate::model::Chat::new("test-chat".into(), "Test".into());
        app.open_chat = Some(chat.id.clone());
        app.chats.push(chat);
        app.page = Page::Chats;
        app.palette = crate::theme::Palette::dark();
        assert_eq!(central_frame(&app).fill, egui::Color32::TRANSPARENT);

        // A translucent wallpaper needs the original background underneath.
        app.palette.chat = egui::Color32::from_rgba_premultiplied(12, 12, 12, 32);
        assert_eq!(central_frame(&app).fill, central_background(&app));

        // Attachment review keeps the conversation wallpaper.
        app.palette = crate::theme::Palette::dark();
        app.stage(crate::app::Pending::File("test.txt".into()));
        assert_eq!(central_frame(&app).fill, egui::Color32::TRANSPARENT);

        app.page = Page::Settings;
        assert_eq!(central_frame(&app).fill, app.palette.panel);
    }

    #[test]
    fn the_mouse_side_buttons_ask_for_history_steps() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let ctx = egui::Context::default();
        let press = |app: &mut App, button: egui::PointerButton| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::PointerButton {
                        pos: egui::pos2(20.0, 20.0),
                        button,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| history_buttons(app, ui.ctx()),
            );
            output.textures_delta.clear();
            std::mem::take(&mut app.actions)
        };
        assert!(
            press(&mut app, egui::PointerButton::Extra1).contains(&Action::NavigateBack),
            "the back side button steps back"
        );
        assert!(
            press(&mut app, egui::PointerButton::Extra2).contains(&Action::NavigateForward),
            "the forward side button steps forward"
        );
        // The media viewer owns the screen, as it does for the keyboard.
        app.image_preview = Some(crate::image_preview::PreviewState::new(
            None,
            "1@s.whatsapp.net".into(),
            "m1".into(),
        ));
        assert!(press(&mut app, egui::PointerButton::Extra1).is_empty());
        app.image_preview = None;
        // A dialog is not a place, and the buttons stay out of it.
        app.dialog = Some(crate::model::Dialog::NewChat);
        assert!(press(&mut app, egui::PointerButton::Extra1).is_empty());
    }

    #[test]
    fn history_sync_banner_does_not_animate_the_idle_window() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.link = LinkStatus::Connected;
        app.syncing = true;
        app.sync_percent = Some(42);
        app.open_chat = None;
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut delay = std::time::Duration::ZERO;
        for index in 0..6 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(index as f64),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| banner(&mut app, ui),
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        assert!(
            delay > std::time::Duration::from_millis(100),
            "sync banner requested {delay:?}: {:?}",
            ctx.repaint_causes()
        );
    }

    #[test]
    fn a_waiting_error_does_not_keep_the_window_repainting() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.link = LinkStatus::Connected;
        app.toast_error("Could not record: no microphone");
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut delay = std::time::Duration::ZERO;
        for index in 0..6 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(index as f64),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| app.frame_ui(ui),
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        assert_eq!(app.toasts.len(), 1, "the error is still shown");
        // Fading info toasts ask for a frame every 120 ms; a waiting error
        // must not.
        assert!(
            delay > std::time::Duration::from_secs(1),
            "an error toast requested {delay:?}: {:?}",
            ctx.repaint_causes()
        );
    }

    #[test]
    fn conversation_at_bottom_does_not_request_continuous_repaints() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.link = LinkStatus::Connected;
        let chat = crate::model::Chat::new("123@s.whatsapp.net".into(), "Alice".into());
        app.chats.push(chat.clone());
        app.open_chat = Some(chat.id.clone());
        app.scroll_to_bottom = true;
        let mut conversation = crate::app::Conversation::default();
        conversation.messages.push(crate::model::Message {
            id: "m1".into(),
            chat: chat.id.clone(),
            sender: "123@s.whatsapp.net".into(),
            sender_name: Some("Alice".into()),
            from_me: false,
            timestamp: 1000,
            content: crate::model::Content::text("Hello world"),
            status: crate::model::Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        });
        conversation.complete = true;
        app.conversations.insert(chat.id.clone(), conversation);

        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut delay = std::time::Duration::ZERO;
        for index in 0..6 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(index as f64),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| conversation::show(&mut app, ui),
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        assert!(
            delay > std::time::Duration::from_millis(100),
            "idle conversation requested {delay:?}: {:?}",
            ctx.repaint_causes()
        );
    }

    #[test]
    fn reopening_a_scrolled_up_chat_scrolls_to_bottom() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let chat = crate::model::Chat::new("123@s.whatsapp.net".into(), "Alice".into());
        app.chats.push(chat.clone());
        let mut conversation = crate::app::Conversation::default();
        for i in 0..20 {
            conversation.messages.push(crate::model::Message {
                id: format!("m{i}"),
                chat: chat.id.clone(),
                sender: "123@s.whatsapp.net".into(),
                sender_name: Some("Alice".into()),
                from_me: false,
                timestamp: 1000 + i,
                content: crate::model::Content::text(format!("Message {i}")),
                status: crate::model::Delivery::None,
                delivered_at: None,
                read_at: None,
                quoted: None,
                reactions: Vec::new(),
                history_order: None,
                edited: false,
                mentions: Vec::new(),
                forwarded: false,
                thumbnail: None,
            });
        }
        conversation.complete = true;
        app.conversations.insert(chat.id.clone(), conversation);

        let ctx = egui::Context::default();
        theme::install(&ctx);

        // Open chat initially
        app.open_chat = Some(chat.id.clone());
        app.scroll_to_bottom = true;

        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| conversation::show(&mut app, ui),
            );
            output.textures_delta.clear();
        }
        assert!(app.at_bottom, "at bottom after opening");

        // Simulate user scrolling up
        app.scroll_to_bottom = false;
        app.at_bottom = false;

        // Reopening chat requests scroll to bottom
        app.scroll_to_bottom = true;

        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| conversation::show(&mut app, ui),
            );
            output.textures_delta.clear();
        }
        assert!(app.at_bottom, "at bottom after reopening");
    }

    #[test]
    fn a_chat_opened_for_the_first_time_shows_its_end_in_the_first_frame() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let chat = crate::model::Chat::new("123@s.whatsapp.net".into(), "Alice".into());
        app.chats.push(chat.clone());
        let mut conversation = crate::app::Conversation::default();
        for i in 0..60 {
            conversation.messages.push(crate::model::Message {
                id: format!("m{i}"),
                chat: chat.id.clone(),
                sender: "123@s.whatsapp.net".into(),
                sender_name: Some("Alice".into()),
                from_me: false,
                timestamp: 1000 + i,
                content: crate::model::Content::text(format!("Message {i}")),
                status: crate::model::Delivery::None,
                delivered_at: None,
                read_at: None,
                quoted: None,
                reactions: Vec::new(),
                edited: false,
                mentions: Vec::new(),
                forwarded: false,
                thumbnail: None,
                history_order: None,
            });
        }
        conversation.complete = true;
        app.conversations.insert(chat.id.clone(), conversation);
        // Another chat was open before, so the window is laid out already.
        let other = crate::model::Chat::new("456@s.whatsapp.net".into(), "Bob".into());
        app.chats.push(other.clone());
        app.open_chat = Some(other.id.clone());

        let ctx = egui::Context::default();
        theme::install(&ctx);
        let frame = |app: &mut App| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| conversation::show(app, ui),
            );
            output.textures_delta.clear();
            output
        };
        for _ in 0..3 {
            frame(&mut app);
        }
        app.open_chat = Some(chat.id.clone());
        app.scroll_to_bottom = true;
        let output = frame(&mut app);
        // The text the reader sees: drawn inside its clip rect.
        let shown: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if clipped.clip_rect.intersects(text.visual_bounding_rect()) =>
                {
                    Some(text.galley.text().to_owned())
                }
                _ => None,
            })
            .collect();
        assert!(
            shown.iter().any(|text| text == "Message 59"),
            "the newest message is in view at once: {shown:?}"
        );
        assert!(
            !shown.iter().any(|text| text == "Message 0"),
            "the oldest never flashes: {shown:?}"
        );
    }
}

#[cfg(test)]
mod wallpaper_tests {
    use super::*;

    #[test]
    fn the_theme_wallpaper_is_the_palettes_chat_colour() {
        use crate::settings::{Settings, WallpaperColor};
        use crate::theme::Palette;
        let settings = Settings::default();
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Theme);
        let light = Palette::light();
        let dark = Palette::dark();
        assert_eq!(wallpaper_background(&settings, &light), light.chat);
        assert_eq!(wallpaper_background(&settings, &dark), dark.chat);
        let mut custom = Palette::dark();
        custom.chat = egui::Color32::from_rgb(30, 30, 46);
        assert_eq!(wallpaper_background(&settings, &custom), custom.chat);
        // A fixed colour ignores the palette.
        let chosen = Settings {
            dark_wallpaper_color: WallpaperColor::Nordic,
            ..Settings::default()
        };
        assert_eq!(
            wallpaper_background(&chosen, &custom),
            egui::Color32::from_rgb(15, 36, 36)
        );
        assert_eq!(wallpaper_background(&chosen, &light), light.chat);
    }
}

/// An offline fixture has no AppKit field editor to consume its keystrokes.
/// Deliver the same picker events before the composer sees them.
#[cfg(any(test, feature = "demo"))]
fn fixture_picker_input(app: &App, ctx: &egui::Context) {
    use crate::macos::emoji_panel::{Event, Move, fixture_event, searching};
    use egui::Key;
    if !(app.picker_focus || searching()) || app.focus_composer {
        return;
    }
    let mut query = if app.picker == Some(crate::model::PickerTab::Stickers) {
        app.sticker_search.clone()
    } else {
        app.picker_search.clone()
    };
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let action = match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none() => match key {
                    Key::ArrowUp => Event::Key(Move::Up),
                    Key::ArrowDown => Event::Key(Move::Down),
                    Key::ArrowLeft => Event::Key(Move::Left),
                    Key::ArrowRight => Event::Key(Move::Right),
                    Key::Enter => Event::Key(Move::Enter),
                    Key::Backspace => {
                        query.pop();
                        Event::Query(query.clone())
                    }
                    _ => return true,
                },
                egui::Event::Text(text) => {
                    query.push_str(text);
                    Event::Query(query.clone())
                }
                _ => return true,
            };
            fixture_event(action);
            false
        });
    });
}

fn show_picker(app: &mut App, ctx: &egui::Context) {
    let screen = ctx.content_rect();
    let top = ctx
        .data(|d| d.get_temp::<egui::Rect>(composer_rect_id()))
        .map(|r| r.top());
    let pressed = ctx.input(|i| {
        if i.pointer.any_pressed() {
            i.pointer.interact_pos().map(|p| [p.x, p.y])
        } else {
            None
        }
    });
    #[cfg(test)]
    if app.reaction_beside_menu
        && let Some((chat, id)) = &app.reaction_target
        && let Some(menu) = ctx
            .data(|d| d.get_temp::<egui::Rect>(conversation::bubble_id(chat, id).with("menu-rect")))
    {
        app.reaction_anchor = Some([menu.left(), menu.top(), menu.right(), menu.bottom()]);
    }
    picker::show(
        app,
        [screen.left(), screen.top(), screen.right(), screen.bottom()],
        top,
        egui::Popup::is_any_open(ctx),
        pressed,
    );
}

/// Reserve and animate the inspector strip shared by search and chat info.
/// AppKit owns the search results, date controls and text field.
mod right {
    use super::{
        Action, App,
        focus::{Stop, TabStop},
        pane, widgets,
    };
    use crate::macos::split::{Inspector, InspectorKind};
    use egui::{Frame, Key, Modifiers, Rect, Stroke, pos2, vec2};
    const MIN_WIDTH: f32 = 300.0;
    const MAX_WIDTH: f32 = 520.0;
    /// The narrowest conversation a docked pane leaves beside it. Below this the
    /// pane lies over the conversation instead of squeezing it.
    const CONVERSATION_MIN: f32 = 360.0;
    /// The info panel takes a column of its own whenever it fits, so it may be
    /// narrower than the search pane, and the conversation beside it too.
    pub(super) const INFO_MIN: f32 = 260.0;
    pub(super) const INFO_CONVERSATION_MIN: f32 = 280.0;
    /// Only explicit dismissals animate. Never keep a snapshot or delay a change
    /// of account, lock, navigation, or the model clearing a pane for privacy.
    fn closing_id() -> egui::Id {
        egui::Id::unique("right-pane-dismissal")
    }

    fn identity(app: &App) -> egui::Id {
        egui::Id::unique((
            &app.account().id,
            &app.open_chat,
            app.info.as_ref().map(|info| &info.chat),
        ))
    }

    fn opening(ctx: &egui::Context, visible: bool) -> f32 {
        let closing = ctx.data(|data| data.get_temp::<egui::Id>(closing_id()).is_some());
        let seconds = if visible && !super::reduce_motion() {
            0.16
        } else {
            0.0
        };
        ctx.animate_bool_with_time_and_easing(
            egui::Id::unique("right-pane-entrance"),
            visible && !closing,
            seconds,
            egui::emath::easing::quadratic_in_out,
        )
    }

    /// A closing pane is still drawn at full layout width behind a shrinking clip.
    /// Return the normal close action once the strip has gone. Reopening reverses
    /// the same animation, without resetting the panel's current position.
    pub(super) fn finish(app: &mut App, ctx: &egui::Context) {
        let key = closing_id();
        let pending = ctx.data(|data| data.get_temp::<egui::Id>(key));
        let info = app.info_visible();
        let search = app.chat_search_visible();
        let dismiss = |a: &Action| {
            matches!(a, Action::CloseInfo) && info || matches!(a, Action::CloseChatSearch) && search
        };
        if let Some(owner) = pending {
            if (!info && !search)
                || owner != identity(app)
                || app.actions.iter().any(|a| {
                    matches!(
                        a,
                        Action::OpenInfo(_) | Action::OpenChatSearch | Action::ShowInfo(_)
                    )
                })
            {
                ctx.data_mut(|data| data.remove::<egui::Id>(key));
                ctx.request_repaint();
            } else if opening(ctx, true) <= 0.0 {
                ctx.data_mut(|data| data.remove::<egui::Id>(key));
                app.actions.push(if info {
                    Action::CloseInfo
                } else {
                    Action::CloseChatSearch
                });
                ctx.request_repaint();
            }
        } else if app.actions.len() == 1 && dismiss(&app.actions[0]) && !super::reduce_motion() {
            app.actions.pop();
            ctx.data_mut(|data| data.insert_temp(key, identity(app)));
            ctx.request_repaint();
        }
    }

    pub(super) fn search_active(app: &App, ctx: &egui::Context) -> bool {
        app.chat_search_open && ctx.data(|data| data.get_temp::<egui::Id>(closing_id()).is_none())
    }

    pub(crate) fn field_id() -> egui::Id {
        egui::Id::unique("chat-message-search")
    }

    /// Docks the pane when there is room, before the conversation is laid out.
    /// Otherwise returns the conversation's rect for [`show_overlay`], drawn
    /// after the conversation so it lies on top.
    pub fn show(app: &mut App, ui: &mut egui::Ui) -> Option<Rect> {
        if !app.chat_search_visible() {
            if !app.info_visible() {
                opening(ui.ctx(), false);
            }
            return None;
        }
        let wanted = app.settings.search_pane_width;
        match dock(app, ui, wanted, |app, ui| search(app, ui, false)) {
            Docking::Docked => None,
            Docking::Overlay(region) => Some(region),
        }
    }

    /// The pane over the right of a conversation too narrow to share.
    pub fn show_overlay(app: &mut App, ctx: &egui::Context, region: Rect) {
        let width = app.settings.search_pane_width.clamp(MIN_WIDTH, MAX_WIDTH);
        overlay(app, ctx, "chat-search-overlay", width, region, |app, ui| {
            search(app, ui, true)
        });
    }

    /// Floating panels leave the entire conversation region available.
    pub(super) enum Docking {
        Docked,
        Overlay(Rect),
    }

    /// Docks a right-hand pane beside the conversation when the window has room
    /// for both, drawing `contents` in it. The info panel shares this with the
    /// search pane, so the two dock and float the same way.
    pub(super) fn dock(
        app: &mut App,
        ui: &mut egui::Ui,
        wanted: f32,
        contents: impl FnOnce(&mut App, &mut egui::Ui),
    ) -> Docking {
        let region = ui.available_rect_before_wrap();
        if region.width() < MIN_WIDTH + CONVERSATION_MIN {
            return Docking::Overlay(region);
        }
        docked(
            app,
            ui,
            InspectorKind::Search,
            wanted,
            MIN_WIDTH,
            CONVERSATION_MIN,
            contents,
        )
    }

    /// Docks a right-hand pane whatever the room, narrowing the conversation
    /// down to `conversation_min` and the pane down to `min`.
    pub(super) fn docked(
        app: &mut App,
        ui: &mut egui::Ui,
        kind: InspectorKind,
        wanted: f32,
        min: f32,
        conversation_min: f32,
        contents: impl FnOnce(&mut App, &mut egui::Ui),
    ) -> Docking {
        let region = ui.available_rect_before_wrap();
        let palette = app.palette;
        let max = (region.width() - conversation_min).clamp(min, MAX_WIDTH);
        let wanted = wanted.clamp(min, max);
        let progress = opening(ui.ctx(), true);
        let width = wanted * progress;
        let (chat, strip) = region.split_left_right_at_x(region.right() - width);
        app.inspector = Inspector {
            kind: kind as i32,
            width,
            min: if progress < 1.0 { 0.0 } else { min },
            max,
        };
        // Keep text at its final width while only the visible strip slides in.
        let rect = Rect::from_min_size(strip.min, vec2(wanted, strip.height()));
        ui.painter().rect_filled(strip, 0.0, palette.panel);
        let mut content = ui.new_child(egui::UiBuilder::new().id_salt(kind).max_rect(rect));
        content.shrink_clip_rect(strip);
        contents(app, &mut content);
        ui.painter().vline(
            strip.left(),
            strip.y_range(),
            Stroke::new(1.0, palette.outline),
        );
        ui.set_max_width(chat.width());
        ui.shrink_clip_rect(chat);
        Docking::Docked
    }

    /// A pane over the right of a conversation too narrow to share.
    pub(super) fn overlay(
        app: &mut App,
        ctx: &egui::Context,
        id: &str,
        width: f32,
        region: Rect,
        contents: impl FnOnce(&mut App, &mut egui::Ui),
    ) {
        let palette = app.palette;
        let width = width.max(MIN_WIDTH).min(region.width());
        let progress = opening(ctx, true);
        let rect = Rect::from_min_max(pos2(region.right() - width, region.top()), region.max)
            .translate(vec2(width * (1.0 - progress), 0.0));
        // Above the conversation's header too, which a vibrant window draws on
        // a layer of its own over the messages, so the header keeps its glass.
        egui::Area::new(egui::Id::unique(id))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(rect.expand2(vec2(24.0, 0.0)));
                Frame::new()
                    .fill(palette.panel)
                    .shadow(egui::epaint::Shadow {
                        offset: [-4, 0],
                        blur: 16,
                        spread: 0,
                        color: palette.shadow,
                    })
                    .show(ui, |ui| {
                        ui.set_min_size(rect.size());
                        ui.set_max_size(rect.size());
                        contents(app, ui);
                    });
                ui.painter().vline(
                    rect.left(),
                    rect.y_range(),
                    Stroke::new(1.0, palette.outline),
                );
            });
    }

    /// The pane's contents. Over a narrow conversation (`overlay`) a picked
    /// result folds the pane away, so the message it jumps to can be seen;
    /// the search comes back as it was with the header's Search.
    fn search(app: &mut App, ui: &mut egui::Ui, overlay: bool) {
        let rect = ui.available_rect_before_wrap();
        let keys = if ui.memory(|m| m.has_focus(field_id())) && !app.chat_search_calendar {
            ui.input_mut(|i| {
                [Key::ArrowUp, Key::ArrowDown, Key::Enter]
                    .map(|k| i.consume_key(Modifiers::NONE, k))
            })
        } else {
            [false; 3]
        };
        pane::prepare(
            app,
            super::bounds(rect),
            super::bounds(ui.clip_rect()),
            overlay,
            keys,
        );
        #[cfg(any(test, feature = "demo"))]
        if !app.window_attached {
            crate::demo::tour::chat_search_fixture(app, ui, overlay);
        }
        let control = |ui: &mut egui::Ui, stop, tag, y| {
            let bounds = Rect::from_min_size(rect.min + vec2(14.0, y), vec2(32.0, 32.0));
            ui.interact(
                bounds,
                ui.scope_id().with(("search-control", tag)),
                egui::Sense::click(),
            )
            .tab_stop(stop)
        };
        for (stop, tag, y) in [
            (Stop::ChatSearchClose, 1, 14.0),
            (Stop::ChatSearchDate, 2, 63.0),
        ] {
            if control(ui, stop, tag, y).clicked() {
                pane::command(app, tag, overlay);
            }
        }
        let field = crate::macos::chat_search::Field::Conversation;
        let width = (rect.width() - 72.0).max(0.0);
        let slot = Rect::from_min_size(rect.min + vec2(58.0, 62.0), vec2(width, 34.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        let mut text = crate::macos::chat_search::take_query(app, field)
            .unwrap_or_else(|| app.chat_search.clone());
        let response = widgets::chat_search_field(&mut child, app, field, &mut text, width)
            .tab_stop(Stop::ChatSearchField);
        if text != app.chat_search {
            app.actions.push(Action::ChatSearch(text));
        }
        if app.focus_chat_search {
            app.focus_chat_search = false;
            response.request_focus();
        }
        if app.chat_search_day.is_some() && control(ui, Stop::ChatSearchDay, 3, 105.0).clicked() {
            pane::command(app, 3, overlay);
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn right_pane_slides_without_saving_intermediate_widths() {
            let root = tempfile::tempdir().unwrap();
            let (mut app, _) = App::headless(
                crate::paths::AppDirs::under(root.path()),
                crate::settings::Settings::default(),
            );
            let ctx = egui::Context::default();
            let mut frame = |time: f64, visible: bool| {
                let mut occupied = 0.0;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(1200.0, 800.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        if !visible {
                            opening(ui.ctx(), false);
                            return;
                        }
                        let before = ui.available_width();
                        let saved = app.settings.search_pane_width;
                        let result = dock(&mut app, ui, 360.0, |_, ui| {
                            assert!((ui.available_width() - 360.0).abs() < 1.0);
                        });
                        let Docking::Docked = result else { panic!() };
                        assert_eq!(app.settings.search_pane_width, saved);
                        occupied = before - ui.available_width();
                    },
                );
                output.textures_delta.clear();
                occupied
            };
            frame(0.0, false);
            let start = frame(0.016, true);
            let middle = frame(0.032, true);
            assert!(
                start > 0.0 && start < middle && middle < 360.0,
                "{start} -> {middle}"
            );
            for i in 3..14 {
                frame(i as f64 * 0.016, true);
            }
            assert_eq!(frame(0.24, true), 360.0);
            ctx.data_mut(|data| data.insert_temp(closing_id(), egui::Id::unique("test")));
            let first = frame(0.256, true);
            let second = frame(0.272, true);
            let third = frame(0.288, true);
            assert!(first < 360.0 && first > second && second > third && third > 0.0);
            assert!(first - second < second - third);
            ctx.data_mut(|data| data.remove::<egui::Id>(closing_id()));
            let reversed = frame(0.304, true);
            assert!(reversed > third && reversed < 360.0);
            ctx.data_mut(|data| data.insert_temp(closing_id(), egui::Id::unique("test")));
            for i in 20..32 {
                frame(i as f64 * 0.016, true);
            }
            assert_eq!(frame(0.52, true), 0.0);
        }
    }
}
