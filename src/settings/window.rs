//! Window restoration for the current host. Only this adapter needs to
//! know how the viewport reports the Mac's content coordinates.
use super::Geometry;
use egui::{Rect, ViewportBuilder, ViewportInfo};
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::NSRect;

impl Geometry {
    pub fn remember(&mut self, ctx: &egui::Context) -> bool {
        let zoom = ctx.zoom_factor();
        ctx.input(|input| self.observe(input.viewport(), input.raw.screen_rect, zoom))
    }

    fn observe(&mut self, window: &ViewportInfo, fallback: Option<Rect>, zoom: f32) -> bool {
        if window.fullscreen == Some(true) || window.minimized == Some(true) {
            return false;
        }

        // On macOS the viewport's maximized flag is sampled at creation
        // and may be stale. Preserve the saved flag and track the live frame.
        let previous = *self;
        if let Some(bounds) = window.inner_rect.or(fallback) {
            let size = [bounds.width() * zoom, bounds.height() * zoom];
            if valid_size(&size) && changed(self.size, size) {
                self.size = Some(size);
            }
        }
        // The local drawing area can supply a size but has no desktop origin.
        if let Some(bounds) = window.inner_rect.or(window.outer_rect) {
            let origin = [bounds.min.x * zoom, bounds.min.y * zoom];
            if valid_origin(&origin) && changed(self.position, origin) {
                self.position = Some(origin);
            }
        }
        previous != *self
    }

    #[must_use]
    pub fn apply(self, mut viewport: ViewportBuilder) -> ViewportBuilder {
        if let Some(size) = self.size.filter(valid_size) {
            viewport = viewport.with_inner_size(size);
        }
        if let Some(origin) = self.position.filter(valid_origin)
            && reachable(origin)
        {
            viewport = viewport.with_position(origin);
        }
        if self.maximized {
            viewport = viewport.with_maximized(true);
        }
        viewport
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
    use egui::{pos2, vec2};
    use objc2_foundation::{NSPoint, NSSize};

    #[test]
    fn zoomed_content_keeps_its_mac_size_and_origin() {
        let content = Rect::from_min_size(pos2(-680.0, 24.0), vec2(800.0, 480.0));
        let mut info = ViewportInfo {
            inner_rect: Some(content),
            outer_rect: Some(content.expand(6.0)),
            maximized: Some(true),
            ..Default::default()
        };
        let mut saved = Geometry::default();
        assert!(saved.observe(&info, None, 1.25));
        assert_eq!(saved.size, Some([1000.0, 600.0]));
        assert_eq!(saved.position, Some([-850.0, 30.0]));
        assert!(!saved.maximized);
        info.inner_rect = Some(content.translate(vec2(0.25, -0.25)));
        assert!(!saved.observe(&info, None, 1.25));
        info.inner_rect = None;
        info.outer_rect = None;
        assert!(saved.observe(&info, Some(content), 1.0));
        assert_eq!(saved.size, Some([800.0, 480.0]));
        assert_eq!(saved.position, Some([-850.0, 30.0]));
    }

    #[test]
    fn temporary_window_states_do_not_replace_the_saved_frame() {
        let mut saved = Geometry {
            size: Some([960.0, 560.0]),
            maximized: true,
            ..Default::default()
        };
        let frame = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0));
        for fullscreen in [true, false] {
            let info = ViewportInfo {
                fullscreen: Some(fullscreen),
                minimized: Some(!fullscreen),
                inner_rect: Some(frame),
                ..Default::default()
            };
            assert!(!saved.observe(&info, None, 1.0));
        }
        let restored = saved.apply(ViewportBuilder::default());
        assert_eq!(restored.inner_size, Some(vec2(960.0, 560.0)));
        assert_eq!(restored.maximized, Some(true));
    }

    #[test]
    fn invalid_settings_leave_launch_defaults_intact() {
        let saved = Geometry {
            size: Some([0.0, 18_000.0]),
            position: Some([f32::NAN, -50_000.0]),
            maximized: false,
        };
        let restored = saved.apply(ViewportBuilder::default().with_inner_size([900.0, 500.0]));
        assert_eq!(restored.inner_size, Some(vec2(900.0, 500.0)));
        assert_eq!(restored.position, None);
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
