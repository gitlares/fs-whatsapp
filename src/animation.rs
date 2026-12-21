//! Playback for WhatsApp GIFs, animated WebP and Lottie stickers, and downloaded media posters.
//!
//! Decoding runs off the UI thread. Photos, GIFs, and H.264 MP4 decode in-process;
//! other MP4 codecs use `ffmpeg` when available. Idle animations are removed
//! from memory, and a paused one keeps only its first frame, the poster, until
//! it plays.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::model::RgbaImage;
use decode::{Decoded, decode};
#[cfg(test)]
use decode::{
    MAX_IMAGE_BYTES, MAX_WIDTH, decode_mp4, decode_still, decode_webp, image_reader, image_source,
    inline_size, poster,
};
pub(crate) use decode::{avcc_to_annex_b, edit_shift, push_annex_b};
pub use decode::{can_play_video, webp_moves};
use fs_whats_core::animation as decode;
#[cfg(test)]
use std::process::Command;

/// Maximum frames kept per animation.
const MAX_FRAMES: usize = 150;
/// Time an unseen animation remains decoded.
const IDLE: Duration = Duration::from_secs(8);
/// A playing animation not drawn within this window has left the viewport.
const VISIBLE: Duration = Duration::from_millis(500);
/// Maximum concurrent decoders.
const MAX_DECODERS: usize = 2;
/// Global decoded-frame budget. Least-recently-used animations are removed first.
const MAX_RESIDENT_FRAMES: usize = 450;
/// Soft cap per cache. Visible playback can exceed it until the next sweep.
const MAX_RESIDENT_BYTES: usize = 32 * 1024 * 1024;

static DECODING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Guard for one decoder slot.
struct DecodeSlot;

impl Drop for DecodeSlot {
    fn drop(&mut self) {
        DECODING.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

struct Playing {
    frames: Vec<(Arc<RgbaImage>, Duration)>,
    total: Duration,
    started: Instant,
    last_drawn: Instant,
    animating: bool,
    /// The last pass that drew it playing. A paused draw of the same file in
    /// another place, such as a chat bubble behind the sticker viewer, must
    /// not restart it from the first frame on every pass.
    played_in: u64,
    /// Whether every frame is decoded. Paused animations can fall back to
    /// their poster under the shared budget; playing visible animations keep
    /// their frames until they leave the viewport.
    complete: bool,
    /// A decode of every frame is running for this poster.
    upgrading: bool,
}

enum Entry {
    Decoding,
    Failed,
    Ready(Playing),
}

/// Resident animations plus the bookkeeping the eviction sweep needs.
#[derive(Default)]
struct Animations {
    entries: HashMap<PathBuf, Entry>,
    deliveries: Vec<Delivery>,
    // Ignore late results after the owner closed a tab or replaced a file.
    pending: HashMap<PathBuf, u64>,
    serial: u64,
    /// Paths a sweep found idle. A `frame` call for the path clears the mark,
    /// so only an animation that misses a whole sweep interval undrawn is
    /// evicted.
    idle: HashSet<PathBuf>,
    /// When the eviction sweep last ran.
    last_sweep: Option<Instant>,
}

/// A view's playback clock and bounded decoded frames. No renderer handles.
#[derive(Default)]
pub struct Playback(Arc<Mutex<Animations>>);

type Delivery = (PathBuf, Option<Decoded>, bool);

impl Animations {
    fn receive(&mut self, ticket: u64, delivery: Delivery) -> bool {
        let file = &delivery.0;
        if self.pending.get(file) != Some(&ticket) {
            return false;
        }
        self.pending.remove(file);
        self.deliveries.push(delivery);
        true
    }
}

/// Current display state for a media file.
pub enum Frame {
    /// Current animation frame.
    Ready(Arc<RgbaImage>),
    /// Decode in progress; show the poster.
    Pending,
    /// Unsupported in-app; show the poster and allow opening the file.
    Unavailable,
}

impl Playback {
    /// Read the current frame. All draws in one update share a pass number.
    /// A paused animation shows its poster and requests no timer.
    pub fn frame(
        &self,
        path: &Path,
        visible: bool,
        animate: bool,
        pass: u64,
        mut request_after: impl FnMut(Duration),
    ) -> Frame {
        if !visible {
            return Frame::Pending;
        }
        // Wake callbacks can re-enter the host. Invoke them outside the lock.
        let mut delay = None;
        let frame = self.current(path, animate, pass, &mut delay);
        if let Some(delay) = delay {
            request_after(delay);
        }
        frame
    }

    fn current(
        &self,
        path: &Path,
        animate: bool,
        pass: u64,
        delay: &mut Option<Duration>,
    ) -> Frame {
        let mut animations = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let arrived = std::mem::take(&mut animations.deliveries);
        let received = !arrived.is_empty();
        for (arrived_path, decoded, complete) in arrived {
            let entry = match decoded {
                Some(_)
                    if !complete
                        && matches!(
                            animations.entries.get(&arrived_path),
                            Some(Entry::Ready(playing)) if playing.complete
                        ) =>
                {
                    // Every frame is already here; a late poster adds nothing.
                    continue;
                }
                Some(decoded) if !decoded.frames.is_empty() => {
                    let mut total = Duration::ZERO;
                    let frames: Vec<_> = decoded
                        .frames
                        .into_iter()
                        .map(|(image, delay)| {
                            total += delay;
                            (Arc::new(image), delay)
                        })
                        .collect();
                    let animating = complete && frames.len() > 1;
                    // Frames for a poster already playing, such as an audio
                    // sticker's whose sound started, keep its clock.
                    let started = match animations.entries.get(&arrived_path) {
                        Some(Entry::Ready(old)) if old.animating => old.started,
                        _ => Instant::now(),
                    };
                    Entry::Ready(Playing {
                        frames,
                        total: total.max(Duration::from_millis(50)),
                        started,
                        last_drawn: Instant::now(),
                        animating,
                        played_in: 0,
                        complete,
                        upgrading: false,
                    })
                }
                _ => match animations.entries.get_mut(&arrived_path) {
                    // A poster whose other frames failed stays a still picture
                    // instead of asking again on every frame.
                    Some(Entry::Ready(playing)) => {
                        playing.upgrading = false;
                        playing.complete = true;
                        continue;
                    }
                    _ => Entry::Failed,
                },
            };
            animations.entries.insert(arrived_path, entry);
        }
        let now = Instant::now();
        // Refresh the animation being drawn before the sweep: its own `frame` call
        // is the only proof that it is on screen, and a sibling drawn later in this
        // same pass has not had that chance yet.
        if let Some(Entry::Ready(playing)) = animations.entries.get_mut(path) {
            playing.last_drawn = now;
        }
        animations.idle.remove(path);
        // Eviction is rate limited to one sweep per `IDLE` instead of running
        // inside every `frame` call, and a sweep only marks what it finds idle.
        // With vsync off and event-driven repaints a visible, paused animation can
        // sit longer than `IDLE` without being drawn, so a sweep cannot tell "off
        // screen" from "not visited yet in this pass": evicting either would
        // re-decode media that is still on screen and flash the poster. The mark
        // is cleared by the next `frame` call for the path, so only an animation
        // that misses a whole sweep interval undrawn is evicted. That trades up to
        // one extra `IDLE` of resident frames for a stable poster while the media
        // is visible.
        if animations
            .last_sweep
            .is_none_or(|last| now.duration_since(last) >= IDLE)
        {
            animations.last_sweep = Some(now);
            let previously_idle = std::mem::take(&mut animations.idle);
            let mut idle = HashSet::new();
            animations.entries.retain(|entry_path, entry| match entry {
                Entry::Ready(playing) if now.duration_since(playing.last_drawn) >= IDLE => {
                    if previously_idle.contains(entry_path) {
                        false
                    } else {
                        idle.insert(entry_path.clone());
                        true
                    }
                }
                _ => true,
            });
            animations.idle = idle;
            enforce_budget(&mut animations, path, now);
        } else if received {
            // New frames can exceed the budget between sweeps.
            enforce_budget(&mut animations, path, now);
        }
        let Animations {
            entries,
            pending,
            serial,
            ..
        } = &mut *animations;
        match entries.get_mut(path) {
            Some(Entry::Ready(playing)) => {
                if !animate {
                    if playing.played_in.saturating_add(1) < pass {
                        playing.animating = false;
                    }
                    return Frame::Ready(playing.frames[0].0.clone());
                }
                playing.played_in = pass;
                if !playing.complete {
                    // Keep showing the poster while the other frames decode.
                    if !playing.upgrading {
                        match start_decode(&self.0, pending, serial, path, true) {
                            Start::Started => playing.upgrading = true,
                            Start::Busy => {
                                *delay = Some(Duration::from_millis(150));
                            }
                            Start::Failed => playing.complete = true,
                        }
                    }
                    return Frame::Ready(playing.frames[0].0.clone());
                }
                if !playing.animating {
                    playing.started = now;
                    playing.animating = true;
                }
                let elapsed = now.duration_since(playing.started);
                let mut position =
                    Duration::from_nanos((elapsed.as_nanos() % playing.total.as_nanos()) as u64);
                let mut chosen = 0;
                let mut until_next = Duration::from_millis(40);
                for (index, (_, delay)) in playing.frames.iter().enumerate() {
                    if position < *delay {
                        chosen = index;
                        until_next = *delay - position;
                        break;
                    }
                    position -= *delay;
                }
                if playing.frames.len() > 1 {
                    // The frame shown follows the clock, so a stepped sticker or
                    // GIF skips frames rather than slowing down.
                    *delay = Some(until_next.max(Duration::from_millis(10)));
                }
                Frame::Ready(playing.frames[chosen].0.clone())
            }
            Some(Entry::Decoding) => Frame::Pending,
            Some(Entry::Failed) => Frame::Unavailable,
            None => match start_decode(&self.0, pending, serial, path, animate) {
                Start::Started => {
                    entries.insert(path.to_path_buf(), Entry::Decoding);
                    Frame::Pending
                }
                Start::Busy => {
                    // Retry shortly when all decoder slots are busy.
                    *delay = Some(Duration::from_millis(150));
                    Frame::Pending
                }
                Start::Failed => {
                    entries.insert(path.to_path_buf(), Entry::Failed);
                    Frame::Unavailable
                }
            },
        }
    }

    /// Starts `path` over from its first frame now, its other frames too if
    /// they are still decoding, so an audio sticker's picture keeps time with
    /// its sound.
    pub fn restart(&self, path: &Path) {
        let mut animations = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(Entry::Ready(playing)) = animations.entries.get_mut(path) {
            playing.started = Instant::now();
            playing.animating = true;
        }
    }

    /// Forgets what is known of `path`, a failure included, so the file there is
    /// decoded afresh the next time it is drawn.
    pub fn forget(&self, path: &Path) {
        let mut animations = self.0.lock().unwrap_or_else(|p| p.into_inner());
        animations.entries.remove(path);
        animations.idle.remove(path);
        animations.pending.remove(path);
        animations.deliveries.retain(|(file, _, _)| file != path);
    }

    /// Drop queued and resident frames and invalidate every outstanding decode.
    pub fn release(&self) {
        let mut animations = self.0.lock().unwrap_or_else(|p| p.into_inner());
        *animations = Animations {
            serial: animations.serial,
            ..Default::default()
        };
    }

    #[cfg(test)]
    pub(crate) fn resident(&self, seed: Option<&Path>) -> usize {
        let mut animations = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(path) = seed {
            animations.entries.insert(path.to_path_buf(), Entry::Failed);
        }
        animations.entries.len()
    }
}

// The media picker owns the only live playback cache. Never create another
// scope just to handle a memory-pressure or file-invalidation notification.
pub fn release() {
    crate::ui::picker::with_playback(Playback::release);
}

pub fn forget(path: &Path) {
    crate::ui::picker::with_playback(|playback| playback.forget(path));
}

pub fn restart(path: &Path) {
    crate::ui::picker::with_playback(|playback| playback.restart(path));
}

/// Whether a decoder thread could be started.
enum Start {
    Started,
    /// Every decoder slot is taken; try again shortly.
    Busy,
    Failed,
}

/// Decode a poster or every frame without keeping the view alive.
fn start_decode(
    cache: &Arc<Mutex<Animations>>,
    pending: &mut HashMap<PathBuf, u64>,
    serial: &mut u64,
    path: &Path,
    all: bool,
) -> Start {
    use std::sync::atomic::Ordering;
    let previous = DECODING.fetch_add(1, Ordering::AcqRel);
    let slot = DecodeSlot;
    if previous >= MAX_DECODERS {
        return Start::Busy;
    }
    let file = path.to_path_buf();
    let cache = Arc::downgrade(cache);
    *serial = serial.wrapping_add(1);
    let ticket = *serial;
    let limit = if all { MAX_FRAMES } else { 1 };
    let spawned = std::thread::Builder::new()
        .name("animation-decode".into())
        .spawn(move || {
            let _slot = slot;
            // Convert decoder panics to failed results.
            let decoded =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(&file, limit)))
                    .unwrap_or(None);
            let Some(cache) = cache.upgrade() else {
                return;
            };
            let received = cache
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .receive(ticket, (file, decoded, all));
            if received {
                crate::macos::wake_process();
            }
        });
    if spawned.is_err() {
        return Start::Failed;
    }
    pending.insert(path.to_path_buf(), ticket);
    Start::Started
}

/// Frame `index` of a video (or its last, if shorter), for demo posters.
#[cfg(any(test, feature = "demo"))]
pub(crate) fn video_frame(path: &Path, index: usize) -> Option<RgbaImage> {
    decode::decode_video(path, index + 1)?
        .frames
        .pop()
        .map(|(image, _)| image)
}

/// Trims animations until the resident frames fit the budget, sparing the
/// one being drawn and any animation still playing on screen. Paused entries
/// lose their decoded frames; unseen entries are evicted.
fn enforce_budget(animations: &mut Animations, path: &Path, now: Instant) {
    let bytes = |frames: &[(Arc<RgbaImage>, Duration)]| {
        frames
            .iter()
            .map(|(image, _)| std::mem::size_of_val(image.pixels()))
            .sum::<usize>()
    };
    let mut resident = 0;
    let mut used = 0;
    for entry in animations.entries.values() {
        if let Entry::Ready(playing) = entry {
            resident += playing.frames.len();
            used += bytes(&playing.frames);
        }
    }
    while resident > MAX_RESIDENT_FRAMES || used > MAX_RESIDENT_BYTES {
        let victim = animations
            .entries
            .iter()
            .filter(|(entry_path, entry)| {
                entry_path.as_path() != path
                    && matches!(entry, Entry::Ready(playing)
                        if !playing.animating
                            || now.duration_since(playing.last_drawn) >= VISIBLE)
            })
            .min_by_key(|(entry_path, entry)| match entry {
                Entry::Ready(playing) => (
                    u8::from(!animations.idle.contains(*entry_path)),
                    u8::from(playing.animating),
                    playing.last_drawn,
                ),
                _ => (1, 1, now),
            })
            .map(|(entry_path, _)| entry_path.clone());
        let Some(victim) = victim else {
            break;
        };
        match animations.entries.get_mut(&victim) {
            Some(Entry::Ready(playing)) if !playing.animating && playing.frames.len() > 1 => {
                used -= bytes(&playing.frames[1..]);
                resident -= playing.frames.len() - 1;
                playing.total = playing.frames[0].1;
                playing.frames.truncate(1);
                playing.complete = false;
                playing.upgrading = false;
            }
            Some(Entry::Ready(playing)) => {
                used -= bytes(&playing.frames);
                resident -= playing.frames.len();
                animations.entries.remove(&victim);
            }
            _ => {
                animations.entries.remove(&victim);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clipped_animation_does_not_decode_or_schedule_frames() {
        let playback = Playback::default();
        let path = Path::new("offscreen.gif");
        for pass in 0..4 {
            assert!(matches!(
                playback.frame(path, false, true, pass, |_| panic!("offscreen timer")),
                Frame::Pending
            ));
        }
        assert_eq!(playback.resident(None), 0);
    }

    use super::*;

    #[test]
    fn small_posters_keep_their_original_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        for extension in ["jpg", "png", "webp"] {
            let path = dir.path().join(format!("small.{extension}"));
            image::RgbImage::from_pixel(64, 48, image::Rgb([80, 120, 180]))
                .save(&path)
                .unwrap();
            assert_eq!(decode(&path, 1).unwrap().frames[0].0.size, [64, 48]);
        }
        let path = dir.path().join("animated.webp");
        let mut encoder = webp_animation::Encoder::new((64, 48)).unwrap();
        for (index, shade) in [40, 200].into_iter().enumerate() {
            let frame = image::RgbaImage::from_pixel(64, 48, image::Rgba([shade, 0, 0, 255]));
            encoder.add_frame(&frame, index as i32 * 100).unwrap();
        }
        std::fs::write(&path, &*encoder.finalize(200).unwrap()).unwrap();
        assert_eq!(decode(&path, 1).unwrap().frames[0].0.size, [64, 48]);
    }

    /// Tall animations use the same bounded resolution for posters and playback.
    #[test]
    fn animated_webp_bounds_both_sides_during_playback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tall.webp");
        let mut encoder = webp_animation::Encoder::new((320, 4096)).unwrap();
        for (index, shade) in [40, 200].into_iter().enumerate() {
            let frame = image::RgbaImage::from_pixel(320, 4096, image::Rgba([shade, 0, 0, 255]));
            encoder.add_frame(&frame, index as i32 * 100).unwrap();
        }
        std::fs::write(&path, &*encoder.finalize(200).unwrap()).unwrap();
        let poster = decode(&path, 1).unwrap();
        assert_eq!(poster.frames.len(), 1);
        let size = poster.frames[0].0.size;
        assert!(size.into_iter().all(|side| side <= MAX_WIDTH as usize));
        assert!((size[0] as f32 / size[1] as f32 - 320.0 / 4096.0).abs() < 0.005);
        let playback = decode(&path, MAX_FRAMES).unwrap();
        assert_eq!(playback.frames.len(), 2);
        assert_eq!(playback.frames[0].0.size, size);
        assert_eq!(poster.frames[0].1, playback.frames[0].1);
    }

    /// JPEG orientation rotates the poster's pixels, not just its reported dimensions.
    #[test]
    fn downloaded_jpeg_poster_applies_exif_orientation() {
        use image::ImageEncoder;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        let image = image::RgbImage::from_fn(800, 400, |x, _| {
            image::Rgb(if x < 400 {
                [240, 10, 10]
            } else {
                [10, 10, 240]
            })
        });
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95);
        // Little-endian TIFF IFD: one SHORT Orientation entry, value 6 (90 degrees clockwise).
        encoder
            .set_exif_metadata(vec![
                0x49, 0x49, 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0,
                0, 0,
            ])
            .unwrap();
        encoder
            .encode(&image, 800, 400, image::ExtendedColorType::Rgb8)
            .unwrap();
        std::fs::write(&path, bytes).unwrap();
        let decoded = decode(&path, 1).unwrap();
        let poster = &decoded.frames[0].0;
        assert_eq!(poster.size, [128, 256]);
        let top = poster.pixels()[64 * 128 + 64];
        let bottom = poster.pixels()[192 * 128 + 64];
        assert!(top[0] > 200 && top[2] < 30, "red rotates to the top");
        assert!(
            bottom[2] > 200 && bottom[0] < 30,
            "blue rotates to the bottom"
        );
    }

    /// Oversized PNG and animated WebP headers fail the limit check before pixel decoding.
    #[test]
    fn oversized_poster_sources_are_rejected_before_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("huge.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([80, 120, 180]))
            .save(&png)
            .unwrap();
        let mut bytes = std::fs::read(&png).unwrap();
        bytes[16..20].copy_from_slice(&10_000_u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&10_000_u32.to_be_bytes());
        let mut crc = u32::MAX;
        for byte in &bytes[12..29] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb8_8320);
            }
        }
        bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
        std::fs::write(&png, &bytes).unwrap();
        let webp = animated_webp(dir.path(), "huge.webp", 2);
        let mut webp_bytes = std::fs::read(&webp).unwrap();
        assert_eq!(&webp_bytes[12..16], b"VP8X");
        for start in [24, 27] {
            webp_bytes[start..start + 3].copy_from_slice(&9_999_u32.to_le_bytes()[..3]);
        }
        std::fs::write(&webp, &webp_bytes).unwrap();
        for encoded in [&bytes, &webp_bytes] {
            let dimensions = image::ImageReader::new(std::io::Cursor::new(encoded))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap();
            assert_eq!(dimensions, (10_000, 10_000), "a valid oversized header");
            assert!(
                matches!(
                    image_reader(encoded).unwrap().into_decoder(),
                    Err(image::ImageError::Limits(_))
                ),
                "rejected by limits before decoding pixels"
            );
        }
        assert!(decode_still(&png).is_none());
        assert!(decode_webp(&webp, 1).is_none());
        let oversized_file = dir.path().join("too-many-bytes.png");
        std::fs::File::create(&oversized_file)
            .unwrap()
            .set_len(MAX_IMAGE_BYTES + 1)
            .unwrap();
        assert!(image_source(&oversized_file).is_none());
    }

    #[test]
    fn downloaded_photos_have_small_idle_posters() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for (extension, width, height) in [("jpg", 900, 300), ("png", 300, 900), ("webp", 900, 900)]
        {
            let path = dir.path().join(format!("photo.{extension}"));
            image::RgbImage::from_pixel(width, height, image::Rgb([80, 120, 180]))
                .save(&path)
                .unwrap();
            paths.push(path);
        }
        let ctx = Playback::default();
        settle(&ctx, &paths, false);
        for shown in draw_all(&ctx, &paths, false) {
            let Frame::Ready(image) = shown else {
                panic!("a photo poster")
            };
            assert!(
                image
                    .size
                    .into_iter()
                    .all(|side| side <= MAX_WIDTH as usize)
            );
        }
        let cached = ctx.0.lock().unwrap();
        for path in &paths {
            let Some(Entry::Ready(playing)) = cached.entries.get(path) else {
                panic!("cached poster")
            };
            assert_eq!(playing.frames.len(), 1);
            assert!(!playing.animating, "a thumbnail never starts playback");
        }
        assert!(decode_still(&dir.path().join("missing.jpg")).is_none());
    }

    /// A video being sent gets its picture, size, and length from its bytes.
    #[test]
    fn a_video_says_its_size_and_length_and_shows_a_frame() {
        let bytes = include_bytes!("../tests/fixtures/video/sample.mp4");
        let poster = poster(bytes).expect("an MP4");
        assert_eq!((poster.width, poster.height, poster.seconds), (320, 180, 3));
        let picture = poster.picture.expect("H.264 decodes in-process");
        assert_eq!(picture.width() * 180, picture.height() * 320);
        // Bars of colour, not a blank frame.
        let first = picture.get_pixel(4, picture.height() / 2);
        let last = picture.get_pixel(picture.width() - 4, picture.height() / 2);
        assert_ne!(first, last);
        assert!(super::poster(b"not a video").is_none());
    }

    /// Some encoders put the pixel aspect box before the decoder's
    /// configuration in the sample entry; such a video still opens.
    #[test]
    fn a_video_with_its_aspect_box_first_still_opens() {
        let bytes = include_bytes!("../tests/fixtures/video/sample.mp4");
        let find = |name: &[u8]| {
            bytes
                .windows(4)
                .position(|window| window == name)
                .expect("the box")
                - 4
        };
        let size = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let (avcc, pasp) = (find(b"avcC"), find(b"pasp"));
        assert_eq!(avcc + size(avcc), pasp, "the fixture has them side by side");
        let end = pasp + size(pasp);
        // Swapping two neighbours changes no size or offset around them.
        let mut swapped = bytes.to_vec();
        swapped[avcc..end].copy_from_slice(&[&bytes[pasp..end], &bytes[avcc..pasp]].concat());
        let poster = poster(&swapped).expect("an MP4");
        assert_eq!((poster.width, poster.height), (320, 180));
        assert!(poster.picture.is_some(), "it decodes");
    }

    /// Verifies animated WebP frame disposal.
    #[test]
    fn a_moving_subject_leaves_no_trace_behind() {
        use webp_animation::prelude::*;
        let side = 64u32;
        let square = |x0: u32, y0: u32, color: [u8; 4]| {
            let mut frame = vec![0u8; (side * side * 4) as usize];
            for y in y0..y0 + 16 {
                for x in x0..x0 + 16 {
                    let at = ((y * side + x) * 4) as usize;
                    frame[at..at + 4].copy_from_slice(&color);
                }
            }
            frame
        };
        let mut encoder = Encoder::new((side, side)).expect("encoder");
        encoder
            .add_frame(&square(0, 0, [255, 0, 0, 255]), 0)
            .expect("frame");
        encoder
            .add_frame(&square(40, 40, [0, 255, 0, 255]), 100)
            .expect("frame");
        let webp = encoder.finalize(200).expect("finalizes");
        let dir = std::env::temp_dir().join(format!("fs-whats-ghost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("moving.webp");
        std::fs::write(&path, &webp).expect("writes");
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 2);
        let second = &decoded.frames[1].0;
        let old = second.pixels()[8 * second.size[0] + 8];
        assert_eq!(old[3], 0, "the first frame's square is gone: {old:?}");
        let new = second.pixels()[48 * second.size[0] + 48];
        assert!(new[3] > 200, "the second frame's square shows: {new:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn animated_webp_decodes_into_frames() {
        // Two frames 100 ms apart.
        let dir = std::env::temp_dir().join(format!("fs-whats-anim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("two.gif");
        {
            let file = std::fs::File::create(&path).expect("file");
            let mut encoder = image::codecs::gif::GifEncoder::new(file);
            encoder
                .set_repeat(image::codecs::gif::Repeat::Infinite)
                .expect("repeat");
            for shade in [40u8, 200u8] {
                let frame = image::Frame::from_parts(
                    image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, shade, shade, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                );
                encoder.encode_frame(frame).expect("frame");
            }
        }
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 2);
        assert_eq!(decoded.frames[0].1, Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_variable_duration_mp4_with_b_frames_keeps_its_timing() {
        if !can_play_video() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fs-whats-mp4-vfr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("variable.mp4");
        let made = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=3:size=64x48:rate=10",
                "-vf",
                "select='not(eq(mod(n,6),2))*not(eq(mod(n,6),4))*not(eq(mod(n,6),5))'",
                "-fps_mode",
                "vfr",
            ])
            .args(["-c:v", "libx264", "-bf", "2", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .is_ok_and(|status| status.success());
        if !made {
            // Skip when this ffmpeg lacks the encoder.
            return;
        }
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        let delays: Vec<u128> = decoded
            .frames
            .iter()
            .map(|(_, delay)| delay.as_millis())
            .collect();
        // The frames are 100, 200, and 300 ms apart in display order.
        // Decode order would put the durations in a different order.
        assert_eq!(
            delays,
            [
                100, 200, 300, 100, 200, 300, 100, 200, 300, 100, 200, 300, 100, 200, 100
            ]
        );
        assert_eq!(decoded.frames.len(), 15);
        assert_eq!(decoded.frames[0].0.size, [64, 48]);
        let total: Duration = decoded.frames.iter().map(|(_, delay)| *delay).sum();
        assert_eq!(total, Duration::from_millis(2800), "the whole loop plays");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_still_webp_is_not_an_animation() {
        let dir = std::env::temp_dir().join(format!("fs-whats-still-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("still.webp");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .save(&path)
            .expect("saves");
        assert!(decode(&path, MAX_FRAMES).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_webp_announcing_an_animation_shows_its_only_frame() {
        // Some sticker makers wrap one still frame in the animation container.
        let dir = std::env::temp_dir().join(format!("fs-whats-one-frame-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let still = dir.join("still.webp");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .save(&still)
            .expect("saves");
        let bytes = std::fs::read(&still).expect("reads");
        // The still's bitstream chunk becomes the animation's one frame.
        let mut at = 12;
        let bitstream = loop {
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("size")) as usize;
            let end = (at + 8 + size + size % 2).min(bytes.len());
            if matches!(&bytes[at..at + 4], b"VP8L" | b"VP8 ") {
                break &bytes[at..end];
            }
            at = end;
        };
        let chunk = |tag: &[u8], payload: &[u8]| {
            let mut out = tag.to_vec();
            out.extend((payload.len() as u32).to_le_bytes());
            out.extend(payload);
            if !payload.len().is_multiple_of(2) {
                out.push(0);
            }
            out
        };
        // Canvas and frame are 4x4, written as width - 1 and height - 1.
        let side = [3u8, 0, 0];
        let mut header = vec![0x12u8, 0, 0, 0];
        header.extend(side);
        header.extend(side);
        let mut frame = vec![0u8; 6];
        frame.extend(side);
        frame.extend(side);
        frame.extend([100, 0, 0, 0]);
        frame.extend(bitstream);
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &header));
        body.extend(chunk(b"ANIM", &[0; 6]));
        body.extend(chunk(b"ANMF", &frame));
        let mut webp = b"RIFF".to_vec();
        webp.extend((body.len() as u32).to_le_bytes());
        webp.extend(body);
        assert!(webp_moves(&webp));
        let path = dir.join("one-frame.webp");
        std::fs::write(&path, &webp).expect("writes");
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 1);
        assert!(decode(&still, MAX_FRAMES).is_none(), "a plain still is not");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn test_frames() -> Vec<(Arc<RgbaImage>, Duration)> {
        [[255; 4], [0, 0, 0, 255]]
            .into_iter()
            .map(|color| {
                (
                    Arc::new(RgbaImage::filled([1, 1], color)),
                    Duration::from_secs(60),
                )
            })
            .collect()
    }

    #[test]
    fn a_paused_animation_stays_idle_and_restarts_at_the_first_frame() {
        let ctx = Playback::default();
        let path = PathBuf::from("paused.gif");
        let frames = test_frames();
        let first = frames[0].0.clone();
        ctx.0.lock().expect("animation cache").entries.insert(
            path.clone(),
            Entry::Ready(Playing {
                frames,
                total: Duration::from_secs(120),
                // Without a playback-state reset, the next animated pass
                // would land halfway through the second frame.
                started: Instant::now() - Duration::from_secs(90),
                last_drawn: Instant::now(),
                animating: false,
                played_in: 0,
                complete: true,
                upgrading: false,
            }),
        );
        assert!(matches!(
            ctx.frame(&path, true, false, 3, |_| panic!("paused timer")),
            Frame::Ready(_)
        ));
        let Frame::Ready(resumed) = ctx.frame(&path, true, true, 4, |_| {}) else {
            panic!("not ready")
        };
        assert!(Arc::ptr_eq(&resumed, &first));
    }

    #[test]
    fn a_visible_animation_is_not_evicted_or_redecoded_while_idle() {
        let ctx = Playback::default();
        let path = PathBuf::from("idle-visible.gif");
        let frames = test_frames();
        let first = frames[0].0.clone();
        ctx.0.lock().expect("animation cache").entries.insert(
            path.clone(),
            Entry::Ready(Playing {
                frames,
                total: Duration::from_secs(120),
                started: Instant::now(),
                // A visible animation whose last draw was long ago: with
                // event-driven repaints it can go this long without a frame.
                last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                animating: false,
                played_in: 0,
                complete: true,
                upgrading: false,
            }),
        );
        assert!(matches!(
            ctx.frame(&path, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        // Still decoded, same first frame: not evicted, not re-decoded.
        let animations = ctx.0.lock().expect("animation cache");
        let entries = &animations.entries;
        let Entry::Ready(playing) = entries.get(&path).expect("still cached") else {
            panic!("the visible animation was evicted");
        };
        assert!(Arc::ptr_eq(&playing.frames[0].0, &first));
    }

    #[test]
    fn an_unseen_animation_is_evicted_after_idle() {
        let ctx = Playback::default();
        let stale = PathBuf::from("stale.gif");
        let fresh = PathBuf::from("fresh.gif");
        ctx.0.lock().expect("animation cache").entries.insert(
            stale.clone(),
            Entry::Ready(Playing {
                frames: test_frames(),
                total: Duration::from_secs(120),
                started: Instant::now(),
                last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                animating: false,
                played_in: 0,
                complete: true,
                upgrading: false,
            }),
        );
        ctx.0.lock().expect("animation cache").entries.insert(
            fresh.clone(),
            Entry::Ready(Playing {
                frames: test_frames(),
                total: Duration::from_secs(120),
                started: Instant::now(),
                last_drawn: Instant::now(),
                animating: false,
                played_in: 0,
                complete: true,
                upgrading: false,
            }),
        );
        assert!(matches!(
            ctx.frame(&fresh, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        // A sweep cannot tell an animation that is off screen from one that has
        // not had its `frame` call yet in this pass, so it only marks what it
        // finds idle.
        {
            let animations = ctx.0.lock().expect("animation cache");
            assert!(
                animations.entries.contains_key(&stale),
                "the first sweep only marks the unseen animation"
            );
            assert!(
                animations.idle.contains(&stale),
                "the unseen path is marked"
            );
        }
        // A whole sweep later it is still undrawn, so it is evicted.
        {
            let mut animations = ctx.0.lock().expect("animation cache");
            animations.last_sweep = Some(Instant::now() - IDLE - Duration::from_secs(10));
            let Entry::Ready(playing) = animations
                .entries
                .get_mut(&stale)
                .expect("the marked animation is still cached")
            else {
                panic!("the unseen animation was evicted before its second sweep");
            };
            playing.last_drawn = Instant::now() - IDLE - Duration::from_secs(20);
        }
        assert!(matches!(
            ctx.frame(&fresh, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        let animations = ctx.0.lock().expect("animation cache");
        assert!(
            animations.entries.contains_key(&fresh),
            "the drawn animation stays"
        );
        assert!(
            !animations.entries.contains_key(&stale),
            "an unseen animation must be evicted once it misses a sweep"
        );
    }

    #[test]
    fn inline_frames_fit_in_both_orientations() {
        assert_eq!(inline_size(1080, 1920), (144, 256));
        assert_eq!(inline_size(1920, 1080), (256, 144));
        assert_eq!(inline_size(32, 48), (32, 48));
        assert_eq!(inline_size(1, u32::MAX), (1, 256));
    }

    #[test]
    fn large_images_trim_before_the_frame_limit() {
        let frame = Arc::new(RgbaImage::filled([256, 256], [255; 4]));
        let count = MAX_RESIDENT_BYTES / std::mem::size_of_val(frame.pixels()) + 1;
        assert!(count < MAX_RESIDENT_FRAMES);
        let mut cache = Animations::default();
        let now = Instant::now();
        cache.entries.insert(
            "paused".into(),
            Entry::Ready(Playing {
                frames: vec![(frame, Duration::from_millis(50)); count],
                total: Duration::from_secs(6),
                started: now,
                last_drawn: now,
                animating: false,
                played_in: 0,
                complete: true,
                upgrading: false,
            }),
        );
        enforce_budget(&mut cache, Path::new("current"), now);
        assert!(
            matches!(&cache.entries[Path::new("paused")], Entry::Ready(p) if p.frames.len() == 1 && !p.complete)
        );
    }

    #[test]
    fn frames_arriving_between_sweeps_still_respect_the_budget() {
        let ctx = Playback::default();
        let old = PathBuf::from("old.gif");
        let new = PathBuf::from("new.gif");
        let count = MAX_RESIDENT_FRAMES / 2 + 1;
        let frames: Vec<_> = (0..count)
            .map(|_| {
                (
                    Arc::new(RgbaImage::filled([1, 1], [255; 4])),
                    Duration::from_millis(50),
                )
            })
            .collect();
        {
            let mut animations = ctx.0.lock().expect("animation cache");
            animations.entries.insert(
                old.clone(),
                Entry::Ready(Playing {
                    frames,
                    total: Duration::from_secs(10),
                    started: Instant::now(),
                    last_drawn: Instant::now() - Duration::from_secs(1),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
            // No sweep is due during this frame.
            animations.last_sweep = Some(Instant::now());
        }
        ctx.0.lock().unwrap().deliveries.push((
            new.clone(),
            Some(Decoded {
                frames: (0..count)
                    .map(|_| {
                        (
                            RgbaImage::filled([1, 1], [0, 0, 0, 255]),
                            Duration::from_millis(50),
                        )
                    })
                    .collect(),
            }),
            true,
        ));
        assert!(matches!(
            ctx.frame(&new, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        let animations = ctx.0.lock().expect("animation cache");
        assert!(
            animations.entries.contains_key(&new),
            "the drawn animation stays"
        );
        // The old animation was drawn a second ago and may still be on
        // screen, so it keeps its poster instead of flashing a placeholder.
        let Some(Entry::Ready(old)) = animations.entries.get(&old) else {
            panic!("a recently drawn animation keeps its poster");
        };
        assert_eq!(old.frames.len(), 1);
        assert!(!old.complete, "it decodes again when it next plays");
    }

    #[test]
    fn a_visible_playing_animation_keeps_its_frames_past_the_budget() {
        let ctx = Playback::default();
        let old = PathBuf::from("visible-old.gif");
        let new = PathBuf::from("visible-new.gif");
        let count = MAX_RESIDENT_FRAMES / 2 + 1;
        let old_frames: Vec<_> = (0..count)
            .map(|_| {
                (
                    Arc::new(RgbaImage::filled([1, 1], [255; 4])),
                    Duration::from_millis(50),
                )
            })
            .collect();
        {
            let mut animations = ctx.0.lock().expect("animation cache");
            animations.entries.insert(
                old.clone(),
                Entry::Ready(Playing {
                    frames: old_frames,
                    total: Duration::from_secs(10),
                    started: Instant::now(),
                    last_drawn: Instant::now(),
                    animating: true,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
            // No sweep is due during this frame.
            animations.last_sweep = Some(Instant::now());
        }
        ctx.0.lock().unwrap().deliveries.push((
            new.clone(),
            Some(Decoded {
                frames: (0..count)
                    .map(|_| {
                        (
                            RgbaImage::filled([1, 1], [0, 0, 0, 255]),
                            Duration::from_millis(50),
                        )
                    })
                    .collect(),
            }),
            true,
        ));
        assert!(matches!(
            ctx.frame(&new, true, true, 1, |_| {}),
            Frame::Ready(_)
        ));
        let animations = ctx.0.lock().expect("animation cache");
        for path in [&old, &new] {
            let Some(Entry::Ready(playing)) = animations.entries.get(path) else {
                panic!("{} is not resident", path.display());
            };
            assert_eq!(
                playing.frames.len(),
                count,
                "a playing animation on screen keeps every frame"
            );
        }
        assert!(
            animations
                .entries
                .values()
                .map(|entry| match entry {
                    Entry::Ready(playing) => playing.frames.len(),
                    _ => 0,
                })
                .sum::<usize>()
                > MAX_RESIDENT_FRAMES,
            "the budget gives way to what is on screen"
        );
    }

    #[test]
    fn a_late_decode_cannot_repopulate_a_closed_or_replaced_file() {
        let playback = Playback::default();
        let path = PathBuf::from("replaced.webp");
        for closed in [true, false] {
            playback.0.lock().unwrap().pending.insert(path.clone(), 1);
            if closed {
                playback.release();
            } else {
                playback.forget(&path);
            }
            let mut state = playback.0.lock().unwrap();
            assert!(state.pending.is_empty());
            state.pending.insert(path.clone(), 2);
            assert!(!state.receive(1, (path.clone(), None, false)));
            assert!(state.deliveries.is_empty());
            assert!(state.receive(2, (path.clone(), None, false)));
            assert_eq!(state.deliveries.len(), 1);
        }
    }

    /// Releasing a scope frees its images and queued frames,
    /// and leaves the shared cache alone.
    #[test]
    fn releasing_a_scope_drops_its_frames_and_only_its_own() {
        let scope = Playback::default();
        let other = Playback::default();
        let path = PathBuf::from("released.gif");
        let delivery = || {
            (
                path.clone(),
                Some(Decoded {
                    frames: vec![(
                        RgbaImage::filled([1, 1], [255; 4]),
                        Duration::from_millis(50),
                    )],
                }),
                true,
            )
        };
        for playback in [&scope, &other] {
            playback.0.lock().unwrap().deliveries.push(delivery());
            assert!(matches!(
                playback.frame(&path, true, true, 0, |_| {}),
                Frame::Ready(_)
            ));
        }
        assert_eq!((scope.resident(None), other.resident(None)), (1, 1));
        scope.0.lock().unwrap().deliveries.push(delivery());
        scope.release();
        assert_eq!((scope.resident(None), other.resident(None)), (0, 1));
        assert!(scope.0.lock().unwrap().deliveries.is_empty());
    }

    /// WhatsApp stickers can carry their EXIF metadata ahead of the animation.
    #[test]
    fn a_sticker_with_metadata_before_its_frames_still_plays() {
        let dir = tempfile::tempdir().expect("temp");
        let plain = std::fs::read(animated_webp(dir.path(), "plain.webp", 3)).expect("reads");
        assert_eq!(&plain[12..16], b"VP8X");
        let mut bytes = plain[..30].to_vec();
        bytes[20] |= 0x08;
        bytes.extend_from_slice(b"EXIF");
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(b"MM\0*\0\0\0\x08");
        bytes.extend_from_slice(&plain[30..]);
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        let path = dir.path().join("sticker.webp");
        std::fs::write(&path, &bytes).expect("writes");
        assert!(webp_moves(&bytes));
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 3);
    }

    #[test]
    fn a_webp_moves_when_its_header_says_so() {
        // A colour profile ahead of the animation chunk, as other apps write.
        let mut moving = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x22\0\0\0\0\0\0\0\0\0".to_vec();
        moving.extend_from_slice(b"ICCP\x00\x01\0\0");
        moving.extend(std::iter::repeat_n(0u8, 256));
        moving.extend_from_slice(b"ANIM");
        assert!(webp_moves(&moving[..64]), "the VP8X flag is enough");
        let still = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\0\0\0\0\0\0";
        assert!(!webp_moves(still), "alpha alone is not motion");
        assert!(!webp_moves(b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\x02\0\0\0"));
        assert!(webp_moves(b"RIFF\0\0\0\0WEBPANIM"));
        assert!(!webp_moves(b"GIF89aANIM"));
        assert!(!webp_moves(b"RIFF"));
    }

    /// An animated WebP of `count` 8x8 frames that all differ.
    fn animated_webp(dir: &Path, name: &str, count: i32) -> PathBuf {
        let mut encoder = webp_animation::Encoder::new((8, 8)).expect("encoder");
        for index in 0..count {
            let shade = (index * 255 / count) as u8;
            let frame =
                image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, 0, 255 - shade, 255]));
            encoder.add_frame(&frame, index * 40).expect("frame");
        }
        let webp = encoder.finalize(count * 40).expect("finalizes");
        let path = dir.join(name);
        std::fs::write(&path, &*webp).expect("writes");
        path
    }

    /// Draws `paths` side by side, on screen, returning what each showed.
    fn draw_all(ctx: &Playback, paths: &[PathBuf], animate: bool) -> Vec<Frame> {
        paths
            .iter()
            .map(|path| ctx.frame(path, true, animate, 0, |_| {}))
            .collect()
    }

    /// A sticker playing in one place keeps playing while the same file is
    /// drawn paused elsewhere in the same pass, as a chat bubble is behind the
    /// sticker viewer.
    #[test]
    fn a_paused_copy_does_not_hold_a_playing_one_on_its_first_frame() {
        let dir = tempfile::tempdir().expect("temp");
        let path = animated_webp(dir.path(), "shared.webp", 4);
        let ctx = Playback::default();
        let mut batch = 0;
        let mut pass = || {
            batch += 1;
            let _ = ctx.frame(&path, true, false, batch, |_| {});
            if let Frame::Ready(image) = ctx.frame(&path, true, true, batch, |_| {}) {
                Some(Arc::as_ptr(&image))
            } else {
                None
            }
        };
        let mut seen = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        while seen.len() < 3 && Instant::now() < deadline {
            seen.extend(pass());
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(seen.len() >= 3, "the viewer showed {} frames", seen.len());
    }

    /// Draws until every path shows a frame, or panics after a few seconds.
    fn settle(ctx: &Playback, paths: &[PathBuf], animate: bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !draw_all(ctx, paths, animate)
            .iter()
            .all(|shown| matches!(shown, Frame::Ready(_)))
        {
            assert!(Instant::now() < deadline, "the animations never settled");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn paused_stickers_beyond_the_frame_budget_stay_on_screen() {
        // A sticker picker full of animated stickers holds more frames than
        // the budget. Fully decoded, each arrival evicted a tile still on
        // screen, which decoded again and evicted another: tiles flickered
        // between the sticker and its placeholder for as long as the picker
        // stayed open (#165).
        let dir = std::env::temp_dir().join(format!("fs-whats-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let per_file = 80;
        let paths: Vec<_> = (0..MAX_RESIDENT_FRAMES / per_file as usize + 2)
            .map(|index| animated_webp(&dir, &format!("tile-{index}.webp"), per_file))
            .collect();
        let ctx = Playback::default();
        settle(&ctx, &paths, false);
        for _ in 0..30 {
            let shown = draw_all(&ctx, &paths, false);
            assert!(
                shown.iter().all(|shown| matches!(shown, Frame::Ready(_))),
                "a visible paused sticker fell back to its placeholder"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let animations = ctx.0.lock().expect("animation cache");
        for path in &paths {
            let Some(Entry::Ready(playing)) = animations.entries.get(path) else {
                panic!("{} is not resident", path.display());
            };
            assert_eq!(playing.frames.len(), 1, "a paused sticker holds its poster");
        }
        drop(animations);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_poster_plays_every_frame_without_a_placeholder_in_between() {
        let dir = std::env::temp_dir().join(format!("fs-whats-poster-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let paths = vec![animated_webp(&dir, "hover.webp", 3)];
        let ctx = Playback::default();
        settle(&ctx, &paths, false);
        let poster = match &draw_all(&ctx, &paths, false)[0] {
            Frame::Ready(image) => Arc::as_ptr(image),
            _ => panic!("the poster is resident"),
        };
        // Hovering shows the poster until the other frames arrive.
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let shown = draw_all(&ctx, &paths, true);
            let Frame::Ready(image) = &shown[0] else {
                panic!("playing a poster showed a placeholder");
            };
            let complete = matches!(
                ctx.0.lock().expect("cache").entries.get(&paths[0]),
                Some(Entry::Ready(playing)) if playing.complete
            );
            if complete {
                break;
            }
            assert_eq!(Arc::as_ptr(image), poster);
            assert!(Instant::now() < deadline, "the other frames never arrived");
            std::thread::sleep(Duration::from_millis(10));
        }
        let animations = ctx.0.lock().expect("animation cache");
        let Some(Entry::Ready(playing)) = animations.entries.get(&paths[0]) else {
            panic!("the animation is resident");
        };
        assert_eq!(playing.frames.len(), 3);
        drop(animations);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An audio sticker's sound can start over its poster. The other frames
    /// arrive later and must pick up where the sound already is.
    #[test]
    fn frames_arriving_after_a_restart_keep_time_from_the_restart() {
        let ctx = Playback::default();
        let path = PathBuf::from("sounding.webp");
        let still = |color: [u8; 4]| RgbaImage::filled([1, 1], color);
        let deliver = |frames, complete| {
            let delivery = (path.clone(), Some(Decoded { frames }), complete);
            ctx.0.lock().unwrap().deliveries.push(delivery);
        };
        let draw = |animate| {
            if let Frame::Ready(image) = ctx.frame(&path, true, animate, 0, |_| {}) {
                Some(Arc::as_ptr(&image))
            } else {
                None
            }
        };
        deliver(vec![(still([255; 4]), Duration::from_millis(50))], false);
        assert!(draw(false).is_some(), "the poster is resident");
        ctx.restart(&path);
        std::thread::sleep(Duration::from_millis(100));
        deliver(
            vec![
                (still([255; 4]), Duration::from_millis(50)),
                (still([0, 0, 0, 255]), Duration::from_secs(60)),
            ],
            true,
        );
        let shown = draw(true);
        let second = match ctx.0.lock().unwrap().entries.get(&path) {
            Some(Entry::Ready(playing)) => Arc::as_ptr(&playing.frames[1].0),
            _ => panic!("the animation is resident"),
        };
        assert_eq!(shown, Some(second), "the picture keeps time with the sound");
    }

    #[test]
    fn a_sibling_drawn_in_the_same_pass_survives_the_sweep() {
        // Two paused animations that are both on screen and both past `IDLE`,
        // the state an event-driven repaint wakes up in. The first item's
        // `frame` call runs the sweep and must not evict the second before that
        // item's own call in this pass, which would re-decode it and flash the
        // poster: exactly the flicker this module avoids.
        let ctx = Playback::default();
        let first_path = PathBuf::from("sibling-first.gif");
        let second_path = PathBuf::from("sibling-second.gif");
        let mut first_images = Vec::new();
        for path in [&first_path, &second_path] {
            let playing_frames = test_frames();
            first_images.push(Arc::as_ptr(&playing_frames[0].0));
            ctx.0.lock().expect("animation cache").entries.insert(
                path.clone(),
                Entry::Ready(Playing {
                    frames: playing_frames,
                    total: Duration::from_secs(120),
                    started: Instant::now(),
                    last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
        }
        // The next `frame` call is due to sweep.
        ctx.0.lock().expect("animation cache").last_sweep =
            Some(Instant::now() - IDLE - Duration::from_secs(10));
        assert!(matches!(
            ctx.frame(&first_path, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        assert!(matches!(
            ctx.frame(&second_path, true, false, 1, |_| {}),
            Frame::Ready(_)
        ));
        let animations = ctx.0.lock().expect("animation cache");
        let Entry::Ready(second) = animations
            .entries
            .get(&second_path)
            .expect("the sibling survives the sweep the first draw triggered")
        else {
            panic!("the second animation was evicted before its own frame call");
        };
        assert_eq!(
            Arc::as_ptr(&second.frames[0].0),
            first_images[1],
            "the sibling keeps its decoded frames instead of re-decoding"
        );
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    /// Decodes the file in `FS_WHATS_MP4_PROBE`:
    /// `FS_WHATS_MP4_PROBE=some.mp4 cargo test --all-features probe -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a file to look at"]
    fn decodes_the_file_named_by_the_environment() {
        let Some(path) = std::env::var_os("FS_WHATS_MP4_PROBE") else {
            return;
        };
        let started = Instant::now();
        let decoded = decode_mp4(Path::new(&path), MAX_FRAMES).expect("decodes in-process");
        eprintln!(
            "{} frames of {:?}, first delay {:?}, in {:?}",
            decoded.frames.len(),
            decoded.frames[0].0.size,
            decoded.frames[0].1,
            started.elapsed()
        );
        assert!(!decoded.frames.is_empty());
        let started = Instant::now();
        let bytes = std::fs::read(&path).expect("the file");
        let poster = poster(&bytes).expect("its size and length");
        eprintln!(
            "poster {:?} of {}x{}, {} s, in {:?}",
            poster.picture.as_ref().map(|picture| picture.dimensions()),
            poster.width,
            poster.height,
            poster.seconds,
            started.elapsed()
        );
    }
}
