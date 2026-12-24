//! Window layout: panels, overlays, keyboard shortcuts.

pub mod accounts;
pub(crate) mod attachment_preview;
pub mod background;
mod blocking;
pub mod call;
pub mod calls;
mod chat_export;
pub mod chats;
pub mod communities;
pub mod conversation;

pub mod dialogs;

pub mod image_editor;
pub mod image_preview;
pub mod info;
pub mod keys;
pub mod labels;
pub mod list_nav;
pub mod locations;
pub mod lock;
pub mod login;
pub mod scheduled;
pub mod share_contact;

pub mod message_info;
pub mod native_dialogs;
pub(crate) mod native_pages;
pub mod new_group;
pub mod pane;
pub mod picker;
pub mod polls;
pub mod rail;
pub mod settings;
pub mod updates;
mod viewfinder;
mod voice_bar;
pub mod widgets;

pub mod inspector;
pub mod notices;
use crate::{
    app::{App, NativeHost},
    macos::WindowHost,
    model::Page,
};
/// The colour a wallpaper choice draws under `palette`: a fixed colour as chosen, or the
/// palette's chat colour for [`WallpaperColor::Theme`], read at draw time so a theme switch or
/// Omarchy reload shows at once.
pub(crate) fn wallpaper_color(
    choice: crate::settings::WallpaperColor,
    palette: &crate::theme::Palette,
) -> crate::theme::Color32 {
    match choice.rgb() {
        Some([r, g, b]) => crate::theme::Color32::from_rgb(r, g, b),
        None => palette.chat,
    }
}

/// The wallpaper colour for `palette`, with Theme resolved against it.
pub(crate) fn wallpaper_background(
    settings: &crate::settings::Settings,
    palette: &crate::theme::Palette,
) -> crate::theme::Color32 {
    wallpaper_color(settings.wallpaper_color_for(palette.dark), palette)
}
pub fn sync_playback(app: &mut App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    voice_bar::sync(app, ppp, host, popup);
    viewfinder::sync(app, ppp, host);
}
fn announce(app: &mut App) {
    if cfg!(test) || app.window_attached {
        app.announcer.show(!app.app_lock.is_locked());
    }
}
pub fn appkit_bar_height(bar: f32, zoom: f32) -> f32 {
    const BUTTON: f32 = 14.0;
    let room = ((bar * zoom - BUTTON) / 2.0).round().max(0.0);
    (2.0 * room + BUTTON) / zoom
}

pub fn align_traffic_lights(host: WindowHost<'_>, height: f32) -> f32 {
    crate::macos::chrome::Chrome::align(host, height).inset
}

pub fn show(app: &mut App, ctx: &NativeHost, area: [f32; 4]) {
    notices::begin(app);
    app.voice_bar = None;
    crate::macos::chat_list::apply_menu(app);
    keys::handle(app);

    let zoom = app.settings.zoom;
    let waker = app.process_waker();
    if app.app_lock.is_locked() {
        if let Some(wait) = app.app_lock.wait_left() {
            waker.wake_after(wait.min(std::time::Duration::from_secs(1)));
        }
        announce(app);
        return;
    }
    if !app.is_linked() {
        login::show(app, ctx.inset);
        dialogs::show(app);
        announce(app);
        return;
    }
    if app.image_preview.is_some() {
        crate::macos::photo_viewer::reserve(app, rail::lights_past(ctx.inset, 0.), zoom);
    }
    if app.call_screen_up() {
        call::show(app, [0., 60., area[2], area[3] - 60.]);
    } else if !app.media_overlay_up() {
        labels::apply_native(app);
        settings::apply_native(app);
        let width = crate::macos::split::list_width(area[2], app.settings.sidebar_width);
        let side = rail::WIDTH + width;
        let strip = if app.call.is_some() { 40.0 } else { 0.0 };
        let h = area[3] - strip;
        if strip > 0. {
            call::strip(app, [0., h, area[2], strip]);
        }
        let bar = if ctx.inset > 0. { 60. } else { 0. };
        let rail_area = [0., bar, rail::WIDTH, h - bar];
        rail::show(app, rail_area, rail_area, false);
        chats::show(app, [rail::WIDTH, 0., width, h]);
        let rect = inspector::show(app, [side, 0., area[2] - side, h]);
        let rect = notices::banner(app, rect);
        match app.page {
            Page::Settings | Page::Wallpaper => settings::show(app, rect, app.dialog.is_some()),
            Page::Updates => updates::show(app, rect, zoom, |delay| waker.wake_after(delay)),
            Page::Communities if app.current_chat().is_none() => communities::show(app, rect),
            _ => conversation::show(app, rect),
        }
    }
    picker::show(
        app,
        area,
        conversation::bounds().map(|r| r[1]),
        app.call_screen_up(),
        ctx.pressed,
    );
    dialogs::show(app);
    announce(app);
}
