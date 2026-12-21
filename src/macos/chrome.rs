//! The layout only needs the standard buttons' trailing edge. AppKit owns
//! the buttons, press tracking and double-click policy for each window.

use super::WindowHost;
use egui::{Context, Id};

unsafe extern "C" {
    fn fs_window_chrome(view: *mut std::ffi::c_void, height: f64, inset: *mut f64) -> isize;
    fn fs_window_chrome_press(window: isize, held: bool);
}

#[derive(Clone, Copy)]
struct Chrome {
    window: isize,
    inset: f32,
}

// Headless layouts use the standard pre-Tahoe button spacing.
const DEFAULT_INSET: f32 = 84.0;

fn key(ctx: &Context) -> Id {
    Id::unique("window-chrome").with(ctx.viewport_id())
}

/// Reapply after AppKit lays out a resized or recreated window. Keep only
/// the window number in the viewport, never the borrowed NSView.
pub fn align_traffic_lights(host: WindowHost<'_>, ctx: &Context, bar: f32) {
    let id = key(ctx);
    if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let Some(view) = host.view() else {
        ctx.data_mut(|data| data.remove::<Chrome>(id));
        return;
    };
    let height = f64::from(bar * ctx.zoom_factor());
    let mut inset = f64::from(DEFAULT_INSET);
    // SAFETY: WindowHost lends the main thread's view and Swift writes the
    // measured width synchronously. Neither pointer escapes this call.
    let window = unsafe { fs_window_chrome(view, height, &mut inset) };
    let chrome = Chrome {
        window,
        inset: inset as f32,
    };
    ctx.data_mut(|data| *data.get_temp_mut_or(id, chrome) = chrome);
}

pub(crate) fn traffic_light_inset(ctx: &Context) -> f32 {
    if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
        return 0.0;
    }
    let id = key(ctx);
    let points = ctx.data(|data| {
        data.get_temp::<Chrome>(id)
            .map_or(DEFAULT_INSET, |c| c.inset)
    });
    points / ctx.zoom_factor()
}

pub(crate) fn press(ctx: &Context, held: bool) {
    let id = key(ctx);
    if let Some(chrome) = ctx.data(|data| data.get_temp::<Chrome>(id))
        && chrome.window > 0
    {
        // SAFETY: Swift revalidates the number and the corresponding press
        // on the main thread before entering the window's drag loop.
        unsafe { fs_window_chrome_press(chrome.window, held) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_width_is_local_to_the_window_and_does_not_zoom() {
        let ctx = Context::default();
        let id = key(&ctx);
        let measured = Chrome {
            window: 1,
            inset: 90.0,
        };
        ctx.data_mut(|data| data.insert_temp(id, measured));
        ctx.set_zoom_factor(1.5);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            assert_eq!(traffic_light_inset(ui.ctx()), 60.0);
        });
        output.textures_delta.clear();
        assert_eq!(traffic_light_inset(&Context::default()), DEFAULT_INSET);
    }
}
