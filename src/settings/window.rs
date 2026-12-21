//! Window restoration in AppKit points. The content view fills the title
//! bar. Neither the interface zoom nor the display's backing scale is part
//! of the persisted frame.
use super::Geometry;
use crate::macos::WindowHost;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSView, NSWindowStyleMask};
use objc2_foundation::NSRect;

impl Geometry {
    /// Read only the shell's actual window, never a sheet or another key window.
    pub fn capture(host: WindowHost<'_>) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let view = host.view()?;
        // SAFETY: WindowHost borrows the live AppKit view on the main thread.
        let window = unsafe { &*view.cast::<NSView>() }.window()?;
        if window.isMiniaturized() || window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return None;
        }
        let content = window.contentRectForFrameRect(window.frame());
        // The menu-bar display, not the one occupied by the key window,
        // defines the top left of the desktop. It can change while running.
        let primary = NSScreen::screens(main)
            .firstObject()
            .map(|screen| screen.frame());
        Some(Self::from_content(content, primary))
    }

    fn from_content(content: NSRect, primary: Option<NSRect>) -> Self {
        let size = [content.size.width as f32, content.size.height as f32];
        let position = primary.map(|screen| {
            [
                (content.origin.x - screen.origin.x) as f32,
                (screen.origin.y + screen.size.height - content.origin.y - content.size.height)
                    as f32,
            ]
        });
        Self {
            size: Some(size).filter(valid_size),
            position: position.filter(valid_origin),
            ..Self::default()
        }
    }

    /// Retain the last usable origin while displays are reconfiguring.
    /// Native Zoom changes the live frame, not our existing maximize preference.
    pub(crate) fn remember(&mut self, measured: Self) -> bool {
        let previous = *self;
        if let Some(size) = measured.size.filter(valid_size)
            && changed(self.size, size)
        {
            self.size = Some(size);
        }
        if let Some(origin) = measured.position.filter(valid_origin)
            && changed(self.position, origin)
        {
            self.position = Some(origin);
        }
        previous != *self
    }

    #[must_use]
    pub fn restorable(self) -> Self {
        Self {
            size: self.size.filter(valid_size),
            position: self
                .position
                .filter(valid_origin)
                .filter(|origin| reachable(*origin)),
            maximized: self.maximized,
        }
    }
}

fn valid_size(size: &[f32; 2]) -> bool {
    size.iter().all(|&n| n > 0.0 && n <= 16_384.0)
}

fn valid_origin(origin: &[f32; 2]) -> bool {
    origin.iter().all(|n| n.abs() <= 32_768.0)
}

// Avoid dirtying settings for subpixel rounding during a resize.
fn changed(previous: Option<[f32; 2]>, [x, y]: [f32; 2]) -> bool {
    !matches!(previous, Some([a, b]) if (a - x).abs() <= 0.5 && (b - y).abs() <= 0.5)
}

fn reachable(origin: [f32; 2]) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return true;
    };
    let displays = NSScreen::screens(main);
    let Some(primary) = displays.firstObject() else {
        return true;
    };
    let frame = primary.frame();
    let top = frame.origin.y + frame.size.height;
    (0..displays.count())
        .any(|i| title_visible(origin, top, displays.objectAtIndex(i).visibleFrame()))
}

// Convert a point just inside the window's drag strip to AppKit's
// bottom-up coordinates. visibleFrame excludes the menu bar and Dock.
fn title_visible([x, y]: [f32; 2], top: f64, area: NSRect) -> bool {
    let dx = f64::from(x) + 32.0 - area.origin.x;
    let dy = top - f64::from(y) - 16.0 - area.origin.y;
    (0.0..=area.size.width).contains(&dx) && (0.0..=area.size.height).contains(&dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    #[test]
    fn native_content_points_do_not_depend_on_ui_zoom_or_retina_scale() {
        let primary = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1440., 900.));
        let content = NSRect::new(NSPoint::new(-850., 270.), NSSize::new(1000., 600.));
        let mut saved = Geometry::default();
        assert!(saved.remember(Geometry::from_content(content, Some(primary))));
        assert_eq!(saved.size, Some([1000., 600.]));
        assert_eq!(saved.position, Some([-850., 30.]));
        assert!(!saved.maximized);

        let shifted = NSRect::new(NSPoint::new(-849.75, 270.25), content.size);
        assert!(!saved.remember(Geometry::from_content(shifted, Some(primary))));
        let smaller = NSRect::new(content.origin, NSSize::new(800., 480.));
        assert!(saved.remember(Geometry::from_content(smaller, None)));
        assert_eq!(saved.size, Some([800., 480.]));
        assert_eq!(saved.position, Some([-850., 30.]));
    }

    #[test]
    fn a_screen_above_the_menu_bar_has_a_negative_saved_y() {
        let primary = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1440., 900.));
        let content = NSRect::new(NSPoint::new(100., 1000.), NSSize::new(960., 560.));
        assert_eq!(
            Geometry::from_content(content, Some(primary)).position,
            Some([100., -660.])
        );
    }

    #[test]
    fn invalid_settings_leave_launch_defaults_intact() {
        let saved = Geometry {
            size: Some([0.0, 18_000.0]),
            position: Some([f32::NAN, -50_000.0]),
            maximized: true,
        };
        let restored = saved.restorable();
        assert_eq!(restored.size, None);
        assert_eq!(restored.position, None);
        assert!(restored.maximized);
    }

    #[test]
    fn the_drag_strip_must_remain_reachable_after_a_display_change() {
        let main = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 870.0));
        let left = NSRect::new(NSPoint::new(-1280.0, 0.0), NSSize::new(1280.0, 900.0));
        assert!(title_visible([-850.0, 30.0], 900.0, left));
        assert!(!title_visible([-850.0, 30.0], 900.0, main));
        assert!(!title_visible([0.0, 0.0], 900.0, main));
        assert!(title_visible([0.0, 30.0], 900.0, main));
    }
}
