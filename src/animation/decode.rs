//! Decode media to bounded, premultiplied pixels without a rendering context.
use crate::model::RgbaImage;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Longest side of an inline frame, in physical pixels.
pub(super) const MAX_WIDTH: u32 = 256;
/// Bound source pixels before either poster decoder allocates its full canvas.
const MAX_IMAGE_SIDE: u32 = 4096;
/// Encoded sources and each image decoder use at most this allocation allowance.
pub(super) const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

pub(super) struct Decoded {
    pub(super) frames: Vec<(RgbaImage, Duration)>,
}

/// Whether a WebP file's header announces an animation, without decoding it.
/// The format requires an animated file to start with a VP8X chunk whose
/// flags carry the animation bit; the ANIM chunk itself can come after a
/// colour profile, far from the start.
pub fn webp_moves(head: &[u8]) -> bool {
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WEBP" {
        return false;
    }
    let flagged = head.len() >= 21 && &head[12..16] == b"VP8X" && head[20] & 0x02 != 0;
    flagged
        || head[..head.len().min(64)]
            .windows(4)
            .any(|window| window == b"ANIM")
}

/// H.264 decodes in-process.
pub fn can_play_video() -> bool {
    true
}

/// Whether `ffmpeg` is available for other MP4 codecs.
fn ffmpeg_present() -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// Decodes up to `limit` frames.
pub(super) fn decode(path: &Path, limit: usize) -> Option<Decoded> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" => decode_still(path),
        "webp" if limit == 1 => {
            decode_image(path, &extension, limit).or_else(|| decode_still(path))
        }
        "webp" | "gif" => decode_image(path, &extension, limit),
        "was" => crate::lottie::decode(path, limit).map(|frames| Decoded { frames }),
        _ => decode_video(path, limit),
    }
}

/// Strict source dimensions plus a decoder allocation allowance, applied before decoding.
fn image_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_BYTES);
    limits
}

/// Read a bounded encoded source even if its file grows while it is being read.
pub(super) fn image_source(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_IMAGE_BYTES).then_some(bytes)
}

/// Header parsing enforces dimensions before the image or WebP canvas is allocated.
pub(super) fn image_reader(bytes: &[u8]) -> Option<image::ImageReader<std::io::Cursor<&[u8]>>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(image_limits());
    Some(reader)
}

/// A downloaded photo's small poster, built on the decoder thread, never the UI thread.
pub(super) fn decode_still(path: &Path) -> Option<Decoded> {
    use image::ImageDecoder;
    let bytes = image_source(path)?;
    let mut decoder = image_reader(&bytes)?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut limits = image_limits();
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if image.width() > MAX_WIDTH || image.height() > MAX_WIDTH {
        image = image.thumbnail(MAX_WIDTH, MAX_WIDTH);
    }
    image.apply_orientation(orientation);
    let image = image.into_rgba8();
    Some(Decoded {
        frames: vec![(inline_image(&image), Duration::ZERO)],
    })
}

/// Decodes animated GIF with the `image` crate.
fn decode_image(path: &Path, extension: &str, limit: usize) -> Option<Decoded> {
    use image::AnimationDecoder;
    if extension != "gif" {
        return decode_webp(path, limit);
    }
    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);
    use image::ImageDecoder;
    let mut decoder = image::codecs::gif::GifDecoder::new(reader).ok()?;
    decoder.set_limits(image_limits()).ok()?;
    let frames = decoder.into_frames();
    let mut decoded = Vec::new();
    for frame in frames.take(limit) {
        let frame = frame.ok()?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let delay = Duration::from_millis(u64::from(numerator / denominator.max(1)).max(20));
        let image = frame.into_buffer();
        decoded.push((inline_image(&image), delay));
    }
    Some(Decoded { frames: decoded })
}

/// Decodes animated WebP with libwebp. It returns complete canvas frames,
/// unlike the `image` decoder, which did not apply frame disposal correctly.
pub(super) fn decode_webp(path: &Path, limit: usize) -> Option<Decoded> {
    let bytes = image_source(path)?;
    let announced = webp_moves(&bytes);
    // libwebp allocates its canvas in Decoder::new, so inspect with the
    // dimension-limited header reader first, including for animated files.
    image_reader(&bytes)?.into_dimensions().ok()?;
    let decoder = webp_animation::Decoder::new(&bytes).ok()?;
    let (width, height) = decoder.dimensions();
    let mut decoded = Vec::new();
    let mut previous = 0i64;
    // A second frame tells an animation from a still, even for a poster.
    for frame in decoder.into_iter().take(limit.max(2)) {
        if decoded.len() == limit {
            // Detect animation without converting a second poster.
            return Some(Decoded { frames: decoded });
        }
        let image =
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, frame.data())?;
        let delay = (i64::from(frame.timestamp()) - previous).max(20) as u64;
        previous = i64::from(frame.timestamp());
        let picture = if limit == 1 && (width > MAX_WIDTH || height > MAX_WIDTH) {
            let (w, h) = inline_size(width, height);
            inline_image(&image::imageops::thumbnail(&image, w, h))
        } else {
            inline_image(&image)
        };
        decoded.push((picture, Duration::from_millis(delay)));
    }
    // A single frame is a still for the static-image path, unless the file
    // announces an animation: callers draw such a file only through this
    // path, so its one frame shows here.
    if decoded.is_empty() || (decoded.len() < 2 && !announced) {
        return None;
    }
    decoded.truncate(limit);
    Some(Decoded { frames: decoded })
}

pub(super) fn inline_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= MAX_WIDTH {
        return (width, height);
    }
    let scaled =
        |side: u32| ((u64::from(side) * u64::from(MAX_WIDTH) / u64::from(longest)) as u32).max(1);
    (scaled(width), scaled(height))
}

fn inline_image<B: std::ops::Deref<Target = [u8]>>(
    image: &image::ImageBuffer<image::Rgba<u8>, B>,
) -> RgbaImage {
    let (width, height) = inline_size(image.width(), image.height());
    let size = [width as usize, height as usize];
    if (width, height) == image.dimensions() {
        return RgbaImage::from_straight(size, image.as_raw());
    }
    let scaled =
        image::imageops::resize(image, width, height, image::imageops::FilterType::Triangle);
    RgbaImage::from_straight(size, scaled.as_raw())
}

/// Decodes MP4 to scaled RGBA frames with `ffmpeg`.
pub(super) fn decode_video(path: &Path, limit: usize) -> Option<Decoded> {
    // Decode WhatsApp's H.264 MP4s in-process and use ffmpeg for other codecs.
    decode_mp4(path, limit).or_else(|| decode_with_ffmpeg(path, limit))
}

/// Decodes an MP4 video track in-process.
pub(super) fn decode_mp4(path: &Path, limit: usize) -> Option<Decoded> {
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    decode_mp4_from(std::io::BufReader::new(file), size, limit)
}

/// Decodes the video track of an MP4 of `size` bytes read from `reader`.
fn decode_mp4_from<R: std::io::Read + std::io::Seek>(
    reader: R,
    size: u64,
    limit: usize,
) -> Option<Decoded> {
    let mut mp4 = mp4::Mp4Reader::read_header(reader, size).ok()?;
    let (track_id, timescale, shift, end, sps, pps, count) = {
        let track = mp4
            .tracks()
            .values()
            .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
        (
            track.track_id(),
            u64::from(track.timescale().max(1)),
            edit_shift(track) as i64,
            track.duration(),
            track.sequence_parameter_set().ok()?.to_vec(),
            track.picture_parameter_set().ok()?.to_vec(),
            track.sample_count(),
        )
    };
    let end = (end.as_nanos() * u128::from(timescale) / 1_000_000_000) as i64;
    // Flushing after every packet, the default, breaks streams with
    // B-frames: the decoder then gives up at the first one. Reordered frames
    // come out on their own and the rest with `flush_remaining`.
    let mut decoder = openh264::decoder::Decoder::with_api_config(
        openh264::OpenH264API::from_source(),
        openh264::decoder::DecoderConfig::new()
            .flush_after_decode(openh264::decoder::Flush::NoFlush),
    )
    .ok()?;
    let mut images = Vec::new();
    // Presentation times of the samples fed. H.264 returns frames in display
    // order, so sorting these lines them up with the images.
    let mut times: Vec<i64> = Vec::new();
    // Send parameter sets and samples to the decoder in Annex B format.
    let mut parameters = Vec::new();
    push_annex_b(&mut parameters, &sps);
    push_annex_b(&mut parameters, &pps);
    let _ = decoder.decode(&parameters);
    let mut truncated = false;
    for sample_id in 1..=count {
        if images.len() >= limit {
            truncated = true;
            break;
        }
        let Ok(Some(sample)) = mp4.read_sample(track_id, sample_id) else {
            break;
        };
        times.push(sample.start_time as i64 + i64::from(sample.rendering_offset));
        let mut annex_b = Vec::with_capacity(sample.bytes.len() + 16);
        avcc_to_annex_b(&mut annex_b, &sample.bytes);
        if let Ok(Some(yuv)) = decoder.decode(&annex_b)
            && let Some(image) = frame_of(&yuv)
        {
            images.push(image);
        }
    }
    if let Ok(rest) = decoder.flush_remaining() {
        for yuv in &rest {
            if images.len() >= limit {
                truncated = true;
                break;
            }
            if let Some(image) = frame_of(yuv) {
                images.push(image);
            }
        }
    }
    if images.is_empty() {
        return None;
    }
    times.sort_unstable();
    let delay = |ticks: i64| {
        Duration::from_millis(
            (u64::try_from(ticks.max(0)).unwrap_or(0) * 1000 / timescale).clamp(20, 1000),
        )
    };
    let mut frames = Vec::with_capacity(images.len());
    for (index, image) in images.into_iter().enumerate() {
        let delay = if let Some(next) = times.get(index + 1) {
            delay(next - times[index])
        } else if truncated {
            frames
                .last()
                .map_or(Duration::from_millis(20), |(_, delay)| *delay)
        } else {
            delay(end - (times[index] - shift))
        };
        frames.push((image, delay));
    }
    Some(Decoded { frames })
}

/// What an MP4 says about itself, with a picture from its start: what the
/// message sending it carries, so it shows as a video before it is downloaded.
pub(crate) struct Poster {
    /// A frame about a second in (openings are often black), scaled down.
    /// `None` when the codec is not one decoded in-process.
    pub picture: Option<image::RgbImage>,
    pub width: u32,
    pub height: u32,
    pub seconds: u32,
}

/// Reads the size, length, and a poster frame of the MP4 in `bytes`.
pub(crate) fn poster(bytes: &[u8]) -> Option<Poster> {
    let size = bytes.len() as u64;
    let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(bytes), size).ok()?;
    let track = mp4
        .tracks()
        .values()
        .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
    let (width, height) = (u32::from(track.width()), u32::from(track.height()));
    let seconds = mp4.duration().as_secs_f64().round() as u32;
    // A second in, within what a sixty-frame clip costs to decode.
    let frames = (track.frame_rate().round() as usize).clamp(1, 60);
    let picture = decode_mp4_from(std::io::Cursor::new(bytes), size, frames)
        .and_then(|decoded| decoded.frames.into_iter().last())
        .and_then(|(frame, _)| {
            // H.264 frames are opaque.
            let [frame_width, frame_height] = frame.size;
            let rgb = frame
                .pixels()
                .iter()
                .copied()
                .flat_map(|[r, g, b, _]| [r, g, b])
                .collect();
            image::RgbImage::from_raw(frame_width as u32, frame_height as u32, rgb)
        });
    (width > 0 && height > 0).then_some(Poster {
        picture,
        width,
        height,
        seconds,
    })
}

/// Converts and scales one decoded frame.
fn frame_of(yuv: &openh264::decoder::DecodedYUV<'_>) -> Option<RgbaImage> {
    use openh264::formats::YUVSource;

    let (width, height) = yuv.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let mut rgba = vec![0u8; width * height * 4];
    yuv.write_rgba8(&mut rgba);
    let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba)?;
    Some(inline_image(&image))
}

/// Media time an MP4's edit list starts showing from, in track time units.
pub(crate) fn edit_shift(track: &mp4::Mp4Track) -> u64 {
    track
        .trak
        .edts
        .as_ref()
        .and_then(|edts| edts.elst.as_ref())
        .and_then(|elst| {
            // An empty edit, a delay before the track starts, has a
            // media time of -1.
            elst.entries
                .iter()
                .map(|entry| entry.media_time)
                .find(|&time| time != u64::from(u32::MAX) && time != u64::MAX)
        })
        .unwrap_or(0)
}

pub(crate) fn push_annex_b(out: &mut Vec<u8>, nal: &[u8]) {
    out.extend_from_slice(&[0, 0, 0, 1]);
    out.extend_from_slice(nal);
}

/// Converts length-prefixed AVCC NAL units to Annex B start codes.
pub(crate) fn avcc_to_annex_b(out: &mut Vec<u8>, sample: &[u8]) {
    let mut rest = sample;
    while rest.len() >= 4 {
        let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        rest = &rest[4..];
        if length == 0 || length > rest.len() {
            break;
        }
        push_annex_b(out, &rest[..length]);
        rest = &rest[length..];
    }
}

fn decode_with_ffmpeg(path: &Path, limit: usize) -> Option<Decoded> {
    if !ffmpeg_present() {
        return None;
    }
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    let dimensions = String::from_utf8_lossy(&probe.stdout);
    let mut parts = dimensions.trim().split(',');
    let width: u32 = parts.next()?.trim().parse().ok()?;
    let height: u32 = parts.next()?.trim().parse().ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = inline_size(width, height);
    let out_width = w.max(2) & !1;
    let out_height = h.max(2) & !1;
    let fps = 15u32;
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-an",
            "-vf",
            &format!("fps={fps},scale={out_width}:{out_height}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut frames = Vec::new();
    let delay = Duration::from_millis(1000 / u64::from(fps));
    while frames.len() < limit {
        let mut image = RgbaImage::filled([out_width as usize, out_height as usize], [0; 4]);
        if stdout
            .read_exact(image.pixels_mut().as_flattened_mut())
            .is_err()
        {
            break;
        }
        for pixel in image.pixels_mut() {
            *pixel = RgbaImage::premultiply(*pixel);
        }
        frames.push((image, delay));
    }
    let _ = child.kill();
    let _ = child.wait();
    (!frames.is_empty()).then_some(Decoded { frames })
}
