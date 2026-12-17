//! The translucent window behind the Messages theme, with what each platform
//! offers: AppKit's sidebar material on macOS, Mica through DWM on Windows,
//! and on Hyprland a transparent window its compositor blurs. Elsewhere, or
//! where the platform refuses, the window stays opaque in the theme's
//! colours, which still looks right.
//!
//! The theme draws its frosted header, glass and tints itself, everywhere;
//! only whether the desktop shows through the window is decided here, once
//! per frame, and [`active`] tells the rest of the interface.

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the desktop shows through the window this frame: the Messages
/// theme is on and the platform gave the window its material.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Whether to make the window transparent when it is created. The Messages
/// theme needs it where the platform can show the desktop through it. On
/// macOS a theme whose window colour has alpha (`see_through`) also needs
/// it: it shows the desktop, which the compositor may blur. On an opaque
/// surface its translucent pixels are never composited and leave trails
/// (#593). Other themes keep the opaque window they had. Transparency cannot
/// be added to a window later, so macOS replaces the window when a theme
/// changes this choice.
pub fn transparent_window(messages: bool, see_through: bool) -> bool {
    (messages && platform::may_show_through()) || see_through
}

/// Whether the window on screen was made transparent, so a frame may clear
/// to a colour with alpha. Set by `main` as each window is made.
static WINDOW_TRANSPARENT: AtomicBool = AtomicBool::new(false);

/// Records whether the window just made is transparent.
pub fn set_window_transparent(transparent: bool) {
    WINDOW_TRANSPARENT.store(transparent, Ordering::Relaxed);
}

/// The colour a frame clears to: `window`, made opaque on an opaque window,
/// where alpha would leave the last frame's pixels behind (a theme with
/// alpha chosen while the window is open, until the next one is made).
pub fn clear_color(window: egui::Color32) -> egui::Color32 {
    if WINDOW_TRANSPARENT.load(Ordering::Relaxed) {
        window
    } else {
        egui::Color32::from_rgb(window.r(), window.g(), window.b())
    }
}

/// Gives the window its material while `palette` wants one, takes it away
/// otherwise, and records which for [`active`]. Cheap to call every frame.
pub fn apply(frame: &eframe::Frame, palette: &crate::theme::Palette, transparent: bool) {
    let wanted = palette.vibrant() && transparent;
    ACTIVE.store(platform::apply(frame, palette, wanted), Ordering::Relaxed);
}

mod platform {
    pub fn may_show_through() -> bool {
        true
    }

    pub fn apply(frame: &eframe::Frame, palette: &crate::theme::Palette, wanted: bool) -> bool {
        crate::macos::vibrancy(frame, palette, wanted);
        wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Other themes keep an opaque window wherever they always had one, and
    /// Messages asks for a transparent one only where it can show through.
    #[test]
    fn opaque_themes_use_an_opaque_window() {
        assert!(!transparent_window(false, false));
        assert_eq!(
            transparent_window(true, false),
            platform::may_show_through()
        );
    }

    /// A theme whose window colour has alpha gets a transparent window
    /// (#593), and an opaque window never clears to alpha.
    #[test]
    fn a_see_through_theme_gets_a_transparent_window() {
        assert!(transparent_window(false, true));
        let glass = egui::Color32::from_rgba_premultiplied(0, 0, 0, 0);
        set_window_transparent(false);
        assert_eq!(clear_color(glass).a(), 255);
        set_window_transparent(true);
        assert_eq!(clear_color(glass), glass);
        set_window_transparent(false);
    }
}
