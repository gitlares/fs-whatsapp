pub use fs_whats_core::util::*;
/// Embedded SVG app logo used across platform surfaces.
const MARK: &[u8] = include_bytes!("../packaging/macos/FS-Wink-Plano.svg");

/// Rasterizes FS Wink to straight-alpha RGBA.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    match render_mark(MARK, size) {
        Some(rgba) => rgba,
        // Fall back to an accent disc if the embedded SVG cannot render.
        None => plain_disc(size),
    }
}

fn render_mark(mark: &[u8], size: usize) -> Option<Vec<u8>> {
    let side = size.max(1) as u32;
    let tree = resvg::usvg::Tree::from_data(mark, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
    let scale = side as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(
        pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect(),
    )
}

fn plain_disc(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let center = size as f32 / 2.0;
    let radius = center - 2.0;
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = ((px - center).powi(2) + (py - center).powi(2)).sqrt();
            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
            let index = (y * size + x) * 4;
            rgba[index] = 0;
            rgba[index + 1] = 168;
            rgba[index + 2] = 132;
            rgba[index + 3] = (coverage * 255.0) as u8;
        }
    }
    rgba
}

/// FS Wink's green has zero red, its white bubble has full red.
/// Preserve antialiasing when cutting the bubble out of the menu template.
pub fn tray_template_rgba(size: usize) -> Vec<u8> {
    let mut rgba = app_icon_rgba(size);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[3] = ((u16::from(pixel[3]) * u16::from(255 - pixel[0]) + 127) / 255) as u8;
        pixel[0] = 0;
        pixel[1] = 0;
        pixel[2] = 0;
    }
    rgba
}

/// The largest count the tray icon spells out; more reads "9+".
const TRAY_BADGE_MAX: u32 = 9;

/// A tray icon: the app's, or its monochrome shape.
type TrayIcon = fn(usize) -> Vec<u8>;

/// The tray icon and its monochrome template for `count` unread chats. The
/// tray takes plain functions, so each badge is one of its own.
pub fn tray_icons(count: u32) -> (TrayIcon, TrayIcon) {
    fn pair<const COUNT: u32>() -> (TrayIcon, TrayIcon) {
        (
            |size| badged(app_icon_rgba(size), size, COUNT, false),
            |size| badged(tray_template_rgba(size), size, COUNT, true),
        )
    }
    match tray_badge_level(count) {
        0 => (app_icon_rgba, tray_template_rgba),
        1 => pair::<1>(),
        2 => pair::<2>(),
        3 => pair::<3>(),
        4 => pair::<4>(),
        5 => pair::<5>(),
        6 => pair::<6>(),
        7 => pair::<7>(),
        8 => pair::<8>(),
        9 => pair::<9>(),
        _ => pair::<{ TRAY_BADGE_MAX + 1 }>(),
    }
}

/// What the tray's badge shows for `count`: counts above
/// `TRAY_BADGE_MAX` draw alike, so they need no new icon.
pub fn tray_badge_level(count: u32) -> u32 {
    count.min(TRAY_BADGE_MAX + 1)
}

/// Five rows of three columns per digit from 1 to 9, top bit first, small
/// enough to read in a tray icon.
const BADGE_DIGITS: [[u8; 5]; 9] = [
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b011, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
const BADGE_PLUS: [u8; 5] = [0b000, 0b010, 0b111, 0b010, 0b000];

/// Draws the unread badge on the top right of an icon: a disc with a clear
/// ring around it and the count inside. In a `template`, which is one colour
/// the panel may repaint, the digits are holes in the disc; otherwise they
/// are white on red. `level` comes from [`tray_badge_level`].
fn badged(mut rgba: Vec<u8>, size: usize, level: u32, template: bool) -> Vec<u8> {
    const RED: [u8; 3] = [0xe5, 0x39, 0x35];
    let radius = size as f32 * 0.3;
    let center = (size as f32 - radius, radius);
    let ring = size as f32 / 20.0;
    // The glyphs, in columns, with a column between two.
    let more = level > TRAY_BADGE_MAX;
    let digit = BADGE_DIGITS[(level.clamp(1, TRAY_BADGE_MAX) - 1) as usize];
    let columns = if more { 7 } else { 3 };
    let cell = (size / 16).max(1);
    let left = (center.0 - (columns * cell) as f32 / 2.0).round() as isize;
    let top = (center.1 - (5 * cell) as f32 / 2.0).round() as isize;
    let inked = |x: usize, y: usize| {
        let (x, y) = (x as isize - left, y as isize - top);
        if x < 0 || y < 0 {
            return false;
        }
        let (column, row) = (x as usize / cell, y as usize / cell);
        if row >= 5 || column >= columns {
            return false;
        }
        match column {
            0..=2 => digit[row] >> (2 - column) & 1 == 1,
            3 => false,
            _ => BADGE_PLUS[row] >> (6 - column) & 1 == 1,
        }
    };
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % size, index / size);
        let distance =
            ((x as f32 + 0.5 - center.0).powi(2) + (y as f32 + 0.5 - center.1).powi(2)).sqrt();
        if distance >= radius + ring + 0.5 {
            continue;
        }
        let disc = (radius - distance + 0.5).clamp(0.0, 1.0);
        let colour = if template { [0, 0, 0] } else { RED };
        pixel[..3].copy_from_slice(&colour);
        pixel[3] = (disc * 255.0) as u8;
        if inked(x, y) {
            if template {
                pixel[3] = 0;
            } else {
                pixel[..4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_loader_reads_native_paths() {
        use egui::load::BytesPoll;
        let dir = std::env::temp_dir().join(format!("fs-whats-image-paths-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("猫 photo 100% #1.png");
        std::fs::write(&path, b"image bytes").unwrap();
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let uri = super::image_uri(&path);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match ctx.try_load_bytes(&uri).unwrap() {
                BytesPoll::Ready { bytes, .. } => {
                    assert_eq!(bytes.as_ref(), b"image bytes");
                    break;
                }
                BytesPoll::Pending { .. } => {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_shipped_icon_draws_without_svg_filters() {
        // Qt's SVG renderer rejects filter primitives such as feFuncA, and a
        // tray that asks for the themed icon then draws a missing-icon
        // marker (#396).
        let svg = std::str::from_utf8(MARK).expect("the icon is UTF-8");
        assert!(
            !svg.contains("<filter"),
            "packaging/macos/FS-Wink-Plano.svg"
        );
    }

    #[test]
    fn icon_is_opaque_in_the_middle_and_clear_at_the_corners() {
        let icon = app_icon_rgba(32);
        assert_eq!(icon[3], 0);
        let middle = (16 * 32 + 16) * 4;
        assert_eq!(icon[middle + 3], 255);
    }

    #[test]
    fn the_tray_icon_counts_unread_chats_up_to_nine_and_more() {
        use super::{app_icon_rgba, tray_icons, tray_template_rgba};
        let size = 32;
        assert_eq!(tray_icons(0).0(size), app_icon_rgba(size));
        assert_eq!(tray_icons(0).1(size), tray_template_rgba(size));
        assert_eq!(tray_icons(10).0(size), tray_icons(250).0(size));
        let icons: Vec<_> = (1..=10).map(|count| tray_icons(count).0(size)).collect();
        for (index, icon) in icons.iter().enumerate() {
            assert_ne!(*icon, app_icon_rgba(size));
            for other in &icons[index + 1..] {
                assert_ne!(icon, other, "each count draws differently");
            }
        }
        // The digits are white on the colour icon and holes in the template,
        // so they survive being painted one colour.
        let white = |rgba: &[u8]| rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]);
        assert!(white(&tray_icons(5).0(size)));
        let template = tray_icons(5).1(size);
        let pixel = |x: usize, y: usize| template[(y * size + x) * 4 + 3];
        let (radius, centre) = (size as f32 * 0.3, size as f32 * 0.7);
        let (x, y) = (centre as usize, radius as usize);
        assert_ne!(tray_template_rgba(size), template);
        assert!((0..size).any(|column| pixel(column, y) == 255));
        assert!(
            (x - 4..x + 4).any(|column| pixel(column, y) == 0),
            "a hole inside the disc"
        );
        for size in [16, 22, 36, 64] {
            assert_eq!(tray_icons(12).0(size).len(), size * size * 4);
            assert_eq!(tray_icons(12).1(size).len(), size * size * 4);
        }
    }

    #[test]
    fn the_tray_template_preserves_the_wink() {
        let size = 64;
        let template = tray_template_rgba(size);
        let alpha = |x: usize, y: usize| template[(y * size + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(32, 32), 0, "white bubble");
        assert_eq!(alpha(32, 10), 255, "green background");
        assert_eq!(alpha(25, 26), 255, "open eye");
        assert!(
            template
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3] == [0, 0, 0])
        );
    }

    /// One SVG serves the application and menu bar.
    #[test]
    fn wink_renders_at_both_sizes() {
        assert!(render_mark(MARK, 128).is_some());
        assert!(render_mark(MARK, 22).is_some());
    }
}
