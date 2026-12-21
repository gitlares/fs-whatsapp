//! The chat wallpaper: a colour, the default doodles over it, or an image of
//! the reader's own in place of both.

use crate::model::RgbaImage;
pub use fs_whats_core::wallpaper::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The default doodle tile: line drawings of the Yucatan, stored as an 8-bit
/// grey mask (940 px square, 32 levels, under 90 KB) whose brightness is how
/// much ink a pixel takes. It repeats without a seam. It is embedded so the
/// wallpaper works offline and does not depend on a request at runtime.
const DEFAULT_TILE: &[u8] = include_bytes!("../assets/wallpaper.png");

/// The tile is drawn at twice the density of the points it covers, so a
/// Retina screen shows it pixel for pixel and a 940 px file covers 470 points.
const TILE_SCALE: f32 = 2.0;

/// What the conversation shows behind its bubbles.
#[derive(Clone)]
pub struct Look {
    /// The background colour, with the Theme choice already resolved.
    pub color: [u8; 4],
    /// Whether the doodles are drawn over the colour.
    pub doodles: bool,
    /// Generation of the custom image, which wins over colour and doodles.
    pub image: Option<u64>,
}

/// How far a doodle line's luma stands below a light background. WhatsApp
/// Web's default wallpaper moves it by 12.8, which on a cream background
/// reads as a flat colour; this is plainly visible without competing with the
/// bubbles.
const DARK_INK_STEP: f32 = 30.0;
/// How far a doodle line's luma stands above a dark background, less than on
/// a light one because light lines glow on dark colours.
const LIGHT_INK_STEP: f32 = 20.0;

/// The doodles' tint over `background`: whichever of near-black or white
/// stands further from it, as opaque as it takes to differ from the
/// background by a fixed step. Any theme colour then shows the doodles
/// equally strongly, mid-tones included.
pub fn doodle_ink(background: [u8; 4]) -> [u8; 4] {
    const DARK_INK: u8 = 30;
    const LIGHT_INK: u8 = 255;
    let luma = 0.2126 * f32::from(background[0])
        + 0.7152 * f32::from(background[1])
        + 0.0722 * f32::from(background[2]);
    let (ink, step) = if luma - f32::from(DARK_INK) > f32::from(LIGHT_INK) - luma {
        (DARK_INK, -DARK_INK_STEP)
    } else {
        (LIGHT_INK, LIGHT_INK_STEP)
    };
    // The ink chosen is always the further one, at least half of 225 away,
    // so the alpha stays under a quarter.
    let ideal = step / (f32::from(ink) - luma) * 255.0;
    // The renderer blends the tint premultiplied, rounded to a byte, so a
    // step this small is kept by whichever neighbouring alpha draws closer.
    let tint = |alpha: f32| RgbaImage::premultiply([ink, ink, ink, alpha as u8]);
    let drawn = |tint: [u8; 4]| f32::from(tint[0]) - f32::from(tint[3]) / 255.0 * luma;
    let (lower, upper) = (tint(ideal.floor()), tint(ideal.ceil()));
    if (drawn(lower) - step).abs() <= (drawn(upper) - step).abs() {
        lower
    } else {
        upper
    }
}

/// The part of an image of `image` size that covers `area` while keeping its
/// aspect ratio: the whole of its shorter dimension, centred on the longer.
pub fn cover_uv(image: [f32; 2], area: [f32; 2]) -> [[f32; 2]; 2] {
    let full = [[0.0, 0.0], [1.0, 1.0]];
    if image[0] <= 0.0 || image[1] <= 0.0 || area[0] <= 0.0 || area[1] <= 0.0 {
        return full;
    }
    let image_aspect = image[0] / image[1];
    let area_aspect = area[0] / area[1];
    if image_aspect > area_aspect {
        let visible = area_aspect / image_aspect;
        let left = (1.0 - visible) / 2.0;
        [[left, 0.0], [left + visible, 1.0]]
    } else {
        let visible = image_aspect / area_aspect;
        let top = (1.0 - visible) / 2.0;
        [[0.0, top], [1.0, top + visible]]
    }
}

/// UV corners for a single repeating tile anchored to the window origin.
pub(crate) fn tile_uv(tile: [f32; 2], [x, y, w, h]: [f32; 4]) -> [[f32; 2]; 2] {
    let [tw, th] = tile.map(|pixels| pixels / TILE_SCALE);
    [[x / tw, y / th], [(x + w) / tw, (y + h) / th]]
}

/// A premultiplied white pixel has all four channels equal to coverage.
/// Expand the grayscale mask straight into the final aligned pixel buffer.
pub(crate) fn rasterize() -> Option<RgbaImage> {
    let mask = image::load_from_memory_with_format(DEFAULT_TILE, image::ImageFormat::Png)
        .ok()?
        .into_luma8();
    Some(RgbaImage {
        size: [mask.width() as usize, mask.height() as usize],
        words: mask
            .as_raw()
            .iter()
            .map(|&ink| u32::from_ne_bytes([ink; 4]))
            .collect(),
    })
}

#[derive(Default)]
enum Stage {
    #[default]
    Empty,
    Ready(RgbaImage),
    Submitted,
}

/// The wallpaper image named in the settings, decoded off the interface
/// thread. A file that is missing or cannot be decoded leaves the colour in
/// place and is not tried again until the setting changes.
#[derive(Default)]
pub struct CustomImage {
    /// The file last asked for.
    path: Option<PathBuf>,
    /// Bumped for every new file, so a window's texture of an earlier one is
    /// replaced even when the copy kept its name.
    generation: u64,
    image: Stage,
    pending: Option<mpsc::Receiver<Result<RgbaImage, String>>>,
}

impl CustomImage {
    /// Follows the setting: decodes a newly named file on a thread, drops the
    /// image when the setting is cleared, and collects a finished decode.
    pub fn sync(&mut self, wanted: Option<&Path>, waker: &crate::backend::Waker) {
        if self.path.as_deref() != wanted {
            self.path = wanted.map(Path::to_path_buf);
            self.generation += 1;
            self.image = Stage::Empty;
            self.pending = None;
            if let Some(path) = self.path.clone() {
                let (sender, receiver) = mpsc::channel();
                let waker = waker.clone();
                let spawned = std::thread::Builder::new()
                    .name("wallpaper-image".into())
                    .spawn(move || {
                        let _ = sender.send(decode(&path));
                        waker.wake();
                    });
                match spawned {
                    Ok(_) => self.pending = Some(receiver),
                    Err(error) => log::debug!("could not start decoding the wallpaper: {error}"),
                }
            }
        }
        let Some(pending) = &self.pending else {
            return;
        };
        match pending.try_recv() {
            Ok(Ok(image)) => {
                self.image = Stage::Ready(image);
                self.pending = None;
            }
            Ok(Err(error)) => {
                let name = self
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                log::debug!("wallpaper image {name} is not shown: {error}");
                self.pending = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
        }
    }

    /// Decodes the file again at the next [`Self::sync`], for a new image
    /// copied over the old one's name.
    pub fn reload(&mut self) {
        self.path = None;
        self.pending = None;
        self.image = Stage::Empty;
    }

    /// The active generation survives the handoff of its pixels.
    pub fn ready(&self) -> Option<u64> {
        (!matches!(self.image, Stage::Empty)).then_some(self.generation)
    }

    /// Borrow an existing decode for the AppKit preview before ownership
    /// passes to the chat renderer. The offline fixture has no backing file.
    pub(crate) fn preview_pixels(&self) -> Option<&RgbaImage> {
        match &self.image {
            Stage::Ready(image) => Some(image),
            _ => None,
        }
    }

    /// Called only on a renderer cache miss. Move the only decoded buffer
    /// into the upload. If the window was recreated after that handoff,
    /// schedule a fresh decode on the next sync instead of retaining a copy.
    pub(crate) fn take_pixels(&mut self, generation: u64) -> Option<RgbaImage> {
        if self.ready() != Some(generation) {
            return None;
        }
        match std::mem::replace(&mut self.image, Stage::Submitted) {
            Stage::Ready(image) => Some(image),
            _ => {
                self.reload();
                None
            }
        }
    }

    /// Shows `image` for `path` at once, for demos and layout tests.
    #[cfg(any(test, feature = "demo"))]
    pub fn show_now(&mut self, path: &Path, image: RgbaImage) {
        self.path = Some(path.to_path_buf());
        self.generation += 1;
        self.image = Stage::Ready(image);
        self.pending = None;
    }
}

/// Reads an image for display, no larger than [`MAX_SIDE`].
pub fn decode(path: &Path) -> Result<RgbaImage, String> {
    let decoded = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|error| error.to_string())?
        .decode()
        .map_err(|error| error.to_string())?;
    let rgba = bounded(decoded).into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(RgbaImage::from_straight(size, rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppDirs;

    #[test]
    fn default_tile_keeps_its_intrinsic_dimensions() {
        let image = rasterize().expect("default wallpaper tile decodes");
        assert_eq!(image.size, [940, 940]);
        assert!(image.pixels().iter().any(|pixel| pixel[3] != 0));
        // Mostly paper: the doodles take a small share of the tile.
        let inked = image.pixels().iter().filter(|pixel| pixel[3] > 128).count();
        assert!(inked > 0 && inked < image.pixels().len() / 4);
    }

    #[test]
    fn default_tile_stays_small() {
        assert!(
            DEFAULT_TILE.len() < 100 * 1024,
            "the embedded tile is {} bytes",
            DEFAULT_TILE.len()
        );
    }

    #[test]
    fn cover_fit_fills_the_area_and_crops_the_centre() {
        let close = |a: [[f32; 2]; 2], b: [[f32; 2]; 2]| {
            assert!(
                a.iter()
                    .flatten()
                    .zip(b.iter().flatten())
                    .all(|(a, b)| (a - b).abs() < 1e-5),
                "{a:?} != {b:?}"
            );
        };
        let full = [[0.0, 0.0], [1.0, 1.0]];
        close(cover_uv([1600.0, 900.0], [800.0, 450.0]), full);
        // A wide image in a square keeps its middle square.
        close(
            cover_uv([2000.0, 1000.0], [500.0, 500.0]),
            [[0.25, 0.0], [0.75, 1.0]],
        );
        // A tall image in a wide area keeps its middle band.
        close(
            cover_uv([1000.0, 2000.0], [800.0, 400.0]),
            [[0.0, 0.375], [1.0, 0.625]],
        );
        // The shown part always has the area's aspect ratio.
        let uv = cover_uv([1234.0, 567.0], [300.0, 700.0]);
        let shown = [
            (uv[1][0] - uv[0][0]) * 1234.0,
            (uv[1][1] - uv[0][1]) * 567.0,
        ];
        assert!((shown[0] / shown[1] - 300.0 / 700.0).abs() < 1e-4);
        close(cover_uv([0.0, 10.0], [10.0, 10.0]), full);
        close(cover_uv([10.0, 10.0], [0.0, 0.0]), full);
    }

    #[test]
    fn the_tile_repeats_at_window_coordinates() {
        assert_eq!(
            tile_uv([940., 940.], [235., 470., 940., 235.]),
            [[0.5, 1.0], [2.5, 1.5]]
        );
    }

    fn luma(r: f32, g: f32, b: f32) -> f32 {
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// How far a doodle line's luma moves from `background` once its tint is
    /// drawn over it: premultiplied, blended in gamma space.
    fn doodle_step(background: [u8; 4]) -> f32 {
        let tint = doodle_ink(background);
        let alpha = f32::from(tint[3]) / 255.0;
        let over = |channel: u8, tint: u8| f32::from(tint) + f32::from(channel) * (1.0 - alpha);
        let before = luma(
            f32::from(background[0]),
            f32::from(background[1]),
            f32::from(background[2]),
        );
        let after = luma(
            over(background[0], tint[0]),
            over(background[1], tint[1]),
            over(background[2], tint[2]),
        );
        after - before
    }

    #[test]
    fn doodles_show_equally_on_every_background() {
        for level in 0..=255u8 {
            for background in [
                [level, level, level, 255],
                [level, 0, 0, 255],
                [0, level, level / 2, 255],
            ] {
                let step = doodle_step(background);
                // Dark lines on light colours, light lines on dark ones, each
                // within the half step of alpha a byte cannot resolve.
                let light = luma(
                    f32::from(background[0]),
                    f32::from(background[1]),
                    f32::from(background[2]),
                ) > 142.5;
                let wanted = if light {
                    -DARK_INK_STEP
                } else {
                    LIGHT_INK_STEP
                };
                assert!(
                    (step - wanted).abs() <= 0.5,
                    "doodles on {background:?} move luma by {step}, not {wanted}"
                );
            }
        }
    }

    #[test]
    fn doodles_keep_their_step_on_the_themes_backgrounds() {
        // The light theme's cream and the dark theme's navy (and WhatsApp's
        // earlier greys), at the steps this wallpaper chose in place of
        // WhatsApp Web's fainter 12.8 and 14.
        let close = |background: [u8; 4], wanted: f32| {
            let step = doodle_step(background);
            assert!(
                (step - wanted).abs() <= 0.5,
                "doodles on {background:?} move luma by {step}, not {wanted}"
            );
        };
        close([0x16, 0x17, 0x17, 255], LIGHT_INK_STEP);
        close([0x0b, 0x14, 0x1a, 255], LIGHT_INK_STEP);
        close([0xf5, 0xf1, 0xeb, 255], -DARK_INK_STEP);
        close([0xef, 0xea, 0xe2, 255], -DARK_INK_STEP);
        // Still a tint, never a heavy overlay: a quarter of opacity at most.
        for background in [
            [22, 23, 23, 255],
            [11, 20, 26, 255],
            [245, 241, 235, 255],
            [239, 234, 226, 255],
        ] {
            assert!(doodle_ink(background)[3] <= 64);
        }
    }

    fn write_image(path: &Path, width: u32, height: u32) {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        image.save(path).unwrap();
    }

    #[test]
    fn a_chosen_image_is_copied_scaled_and_removed() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(&root.path().join("app"));
        let chosen = root.path().join("holiday.png");
        write_image(&chosen, 64, 32);

        let small = import(&chosen, &dirs.state).unwrap();
        assert_eq!(small, dirs.wallpaper_file("png"));
        assert_eq!(
            std::fs::read(&small).unwrap(),
            std::fs::read(&chosen).unwrap()
        );
        assert_eq!(decode(&small).unwrap().size, [64, 32]);
        assert!(chosen.exists(), "the original stays where it was");

        // A large photo is scaled to the bound, keeps its shape, and
        // replaces the earlier copy.
        let large = root.path().join("panorama.jpg");
        write_image(&large, 4000, 1000);
        let copy = import(&large, &dirs.state).unwrap();
        assert_eq!(copy, dirs.wallpaper_file("jpg"));
        assert!(!small.exists(), "the earlier copy is gone");
        let (width, height) = image::image_dimensions(&copy).unwrap();
        assert_eq!((width, height), (MAX_SIDE, 640));
        assert_eq!(decode(&copy).unwrap().size, [2560, 640]);

        // Something that is not an image is refused and the copy survives.
        let text = root.path().join("notes.png");
        std::fs::write(&text, "not a picture").unwrap();
        assert!(import(&text, &dirs.state).is_err());
        assert!(copy.exists());

        remove(&dirs.state);
        assert!(!copy.exists());
        assert!(
            std::fs::read_dir(&dirs.state).unwrap().next().is_none(),
            "nothing is left behind"
        );
        remove(&dirs.state);
    }

    #[test]
    fn a_missing_or_damaged_image_falls_back_to_the_colour() {
        let root = tempfile::tempdir().unwrap();
        let damaged = root.path().join("wallpaper.png");
        std::fs::write(&damaged, "damaged").unwrap();
        let waker = crate::backend::Waker::default();
        for path in [damaged, root.path().join("missing.jpg")] {
            let mut custom = CustomImage::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            custom.sync(Some(&path), &waker);
            while custom.pending.is_some() && std::time::Instant::now() < deadline {
                std::thread::yield_now();
                custom.sync(Some(&path), &waker);
            }
            assert!(custom.pending.is_none());
            assert!(custom.ready().is_none());
        }
    }

    #[test]
    fn replacing_a_wallpaper_invalidates_old_uploads_even_at_the_same_path() {
        let mut custom = CustomImage::default();
        let path = Path::new("wallpaper.png");
        custom.show_now(path, RgbaImage::filled([1, 1], [0, 0, 0, 255]));
        let old = custom.ready().unwrap();
        custom.reload();
        assert!(custom.ready().is_none());
        let replacement = RgbaImage::filled([1, 1], [255; 4]);
        let buffer = replacement.words.as_ptr();
        custom.show_now(path, replacement);
        let new = custom.ready().unwrap();
        assert_ne!(old, new);
        assert!(custom.take_pixels(old).is_none());
        let image = custom.take_pixels(new).unwrap();
        assert_eq!(image.words.as_ptr(), buffer);
        assert_eq!(image.pixels(), &[[255; 4]]);
    }

    #[test]
    fn the_image_follows_the_setting() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("wallpaper.png");
        write_image(&path, 20, 10);
        let waker = crate::backend::Waker::default();
        let mut custom = CustomImage::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        custom.sync(Some(&path), &waker);
        while custom.ready().is_none() && std::time::Instant::now() < deadline {
            std::thread::yield_now();
            custom.sync(Some(&path), &waker);
        }
        let generation = custom.ready().expect("decoded");
        assert!(custom.take_pixels(generation + 1).is_none());
        let image = custom.take_pixels(generation).expect("upload");
        assert_eq!(custom.ready(), Some(generation));
        assert!(matches!(custom.image, Stage::Submitted));
        assert_eq!(image.size, [20, 10]);
        assert!(custom.take_pixels(generation).is_none());
        assert!(custom.ready().is_none(), "a lost surface triggers a reload");
        custom.sync(Some(&path), &waker);
        assert!(custom.ready().is_none_or(|next| next > generation));
        custom.sync(None, &waker);
        assert!(custom.ready().is_none());
    }
}
