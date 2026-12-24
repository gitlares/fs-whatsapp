//! The root view is transparent over the system material. These colors and
//! the chat wallpaper live underneath the split panes, never above controls.
use crate::{
    app::App,
    macos::{WindowHost, split},
    model::{Page, RgbaImage},
    theme::{Color32, TOP_BAR_HEIGHT},
    wallpaper,
};
use std::{ffi::c_void, sync::Arc};

unsafe extern "C" {
    /// Returns true only when a different bitmap is needed for this window.
    fn fs_background(
        root: *mut c_void,
        ppp: f64,
        rail: f64,
        sidebar: f64,
        header: f64,
        colors: *const u32,
        mode: u8,
        generation: u64,
        tile_density: f64,
    ) -> bool;
    fn fs_background_pixels(
        root: *mut c_void,
        pixels: *const u32,
        width: usize,
        height: usize,
        owner: *const c_void,
        release: extern "C" fn(*const c_void),
    );
}

extern "C" fn release(owner: *const c_void) {
    // SAFETY: each CGDataProvider consumes exactly one reference created below.
    unsafe { drop(Arc::from_raw(owner.cast::<RgbaImage>())) }
}

fn detail(app: &App, workspace: bool) -> wallpaper::Look {
    if workspace
        && matches!(
            app.page,
            Page::Chats | Page::Calls | Page::Communities | Page::Scheduled
        )
        && app.current_chat().is_some()
    {
        return app.wallpaper();
    }
    let color = if workspace && app.page == Page::Chats {
        app.palette.chat
    } else {
        app.palette.panel
    };
    wallpaper::Look {
        color: color.to_array(),
        doodles: false,
        image: None,
    }
}

pub fn sync(app: &mut App, host: WindowHost<'_>, area: [f32; 4], ppp: f32) {
    let Some(root) = host.view() else { return };
    let workspace = app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.is_linked()
        && !app.call_screen_up()
        && !app.media_overlay_up();
    let rail = if workspace { super::rail::WIDTH } else { 0. };
    let side = if workspace {
        rail + split::list_width(area[2], app.settings.sidebar_width)
    } else {
        0.
    };
    let look = detail(app, workspace);
    let palette = app.palette;
    let [r, g, b, a] = look.color;
    let colors = [
        palette.sidebar(),
        palette.rail(),
        palette.outline,
        Color32::from_rgba_premultiplied(r, g, b, a),
    ]
    .map(|color| u32::from_be_bytes(color.to_srgba_unmultiplied()));
    let ink = wallpaper::doodle_ink(look.color);
    let (mode, generation) = match look.image {
        Some(generation) => (2, generation),
        None if look.doodles => (1, u64::from(u32::from_be_bytes(ink))),
        None => (0, 0),
    };
    // SAFETY: main-thread call borrowing the host and four packed colors.
    let request = unsafe {
        fs_background(
            root,
            ppp.into(),
            rail.into(),
            side.into(),
            TOP_BAR_HEIGHT.into(),
            colors.as_ptr(),
            mode,
            generation,
            wallpaper::TILE_SCALE.into(),
        )
    };
    if !request {
        return;
    }
    let image = match look.image {
        Some(id) => app.wallpaper_image.shared_pixels(id),
        None => wallpaper::rasterize(ink).map(Arc::new),
    };
    let Some(image) = image else { return };
    let [width, height] = image.size;
    if width == 0 || height == 0 || width.checked_mul(height) != Some(image.words.len()) {
        return;
    }
    let pixels = image.words.as_ptr();
    let owner = Arc::into_raw(image).cast();
    // SAFETY: AppKit holds the immutable pixels only through its provider,
    // which calls release on failure or when the image is finally discarded.
    unsafe {
        fs_background_pixels(root, pixels, width, height, owner, release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::WallpaperColor;

    #[test]
    fn chat_follows_the_selected_theme_and_settings_preview() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        app.settings.show_wallpaper = true;
        assert!(app.current_chat().is_some());
        for name in ["Nord.json", "Rose Pine Dawn.json"] {
            app.palette = crate::theme::presets()
                .find(|preset| preset.filename == name)
                .unwrap()
                .palette;
            app.page = Page::Chats;
            assert_eq!(
                app.settings.wallpaper_color_for(app.palette.dark),
                WallpaperColor::Theme
            );
            let look = detail(&app, true);
            assert_eq!(look.color, app.palette.chat.to_array());
            assert!(look.doodles);
            app.page = Page::Wallpaper;
            crate::ui::settings::show(&mut app, [0., 0., 900., 700.], false);
            crate::macos::settings::inspect(|meta, _| {
                let preview = &meta.unwrap()["preview"];
                assert_eq!(preview["color"], serde_json::json!(look.color));
                assert!(
                    preview["colors"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|item| item["theme"] == true && item["color"] == preview["color"])
                );
            });
            assert_eq!(detail(&app, true).color, app.palette.panel.to_array());
        }
    }

    #[test]
    fn wallpaper_is_scoped_to_an_open_chat_and_never_shown_behind_the_lock() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        app.page = Page::Chats;
        app.settings.show_wallpaper = true;
        let path = root.path().join("offline.png");
        app.wallpaper_image
            .show_now(&path, RgbaImage::filled([1, 1], [255; 4]));
        app.account_mut().settings.wallpaper_image = Some(path);
        let generation = detail(&app, true).image.unwrap();
        app.palette = crate::theme::Palette::light();
        assert_eq!(detail(&app, true).image, Some(generation));
        let locked = detail(&app, false);
        assert!(locked.image.is_none() && !locked.doodles);
        app.account_mut().settings.wallpaper_image = None;
        let paper = detail(&app, true);
        assert!(paper.image.is_none() && paper.doodles);
        app.settings.wallpaper_color = WallpaperColor::Cruise;
        app.open_chat = None;
        let empty = detail(&app, true);
        assert_eq!(empty.color, app.palette.chat.to_array());
        assert!(!empty.doodles);
    }
}
