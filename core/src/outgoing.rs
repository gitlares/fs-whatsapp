//! A file handed over as bytes, made ready to send. The type comes from the
//! contents first, since the name and type that arrive with it may be missing
//! or wrong. A GIF becomes the short silent MP4 that WhatsApp plays in a loop.

/// Larger local files travel as streamed documents, never in a Vec.
pub const LIMIT: usize = 64 * 1024 * 1024;
/// The longest side, frames and length of a converted GIF.
const SIDE: u32 = 640;
const FRAMES: usize = 1200;
const NAME: usize = 120;

pub struct Attachment {
    pub(crate) stream: Option<Stream>,
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// Plays silently and in a loop.
    pub gif: bool,
}

pub(crate) struct Stream {
    pub file: std::fs::File,
    pub info: whatsapp_rust::wacore::upload::EncryptedMediaInfo,
}

impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment").finish_non_exhaustive()
    }
}

/// Stage only ciphertext in an unnamed temporary file. Retries read the same
/// encrypted bytes even if the original is subsequently moved or edited.
pub fn stream_document(reader: impl std::io::Read, name: &str) -> Result<Attachment, &'static str> {
    use whatsapp_rust::{download::MediaType, wacore::upload::encrypt_media_streaming};
    let file = tempfile::tempfile().map_err(|_| "Cannot create temporary upload")?;
    let output = std::io::BufWriter::with_capacity(256 * 1024, &file);
    let info = encrypt_media_streaming(reader, output, MediaType::Document)
        .map_err(|_| "Cannot prepare document. Check free space on this Mac.")?;
    if info.file_length == 0 {
        return Err("The file is empty");
    }
    let name = plain(name);
    let mime = mime_guess2::from_path(&name)
        .first_or_octet_stream()
        .to_string();
    Ok(Attachment {
        name,
        mime,
        gif: false,
        bytes: Vec::new(),
        stream: Some(Stream { file, info }),
    })
}

/// `name` and `mime` are only hints from whoever supplied the file.
pub fn prepare(
    bytes: Vec<u8>,
    name: &str,
    mime: &str,
    looped: bool,
) -> Result<Attachment, &'static str> {
    if bytes.is_empty() {
        return Err("The file is empty");
    }
    if bytes.len() > LIMIT {
        return Err("The file exceeds 64 MiB");
    }
    let name = plain(name);
    if bytes.starts_with(b"GIF8") {
        return convert(&bytes, &name).ok_or("The GIF could not be converted");
    }
    let mime = match sniff(&bytes) {
        Some(mime) => mime.to_owned(),
        None => mime_guess2::from_path(&name)
            .first()
            .map(|mime| mime.to_string())
            .or_else(|| {
                let mime = mime.parse::<mime_guess2::mime::Mime>().ok()?;
                Some(mime.essence_str().to_owned())
            })
            // Only contents that were recognised go out as media.
            .filter(|mime| !mime.starts_with("image/") && !mime.starts_with("video/"))
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
    };
    Ok(Attachment {
        stream: None,
        name: named(&name, &mime),
        gif: looped && mime == "video/mp4",
        mime,
        bytes,
    })
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some("image/png"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'%', b'P', b'D', b'F', ..] => Some("application/pdf"),
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] => match brand.get(..4)? {
            b"isom" | b"iso2" | b"iso4" | b"iso5" | b"iso6" | b"mp41" | b"mp42" | b"avc1"
            | b"M4V " | b"dash" => Some("video/mp4"),
            _ => None,
        },
        _ => None,
    }
}

/// The last part of a name, without anything that could be a path or a trick.
fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    let skip = clean.chars().count().saturating_sub(NAME);
    clean.chars().skip(skip).collect()
}

fn named(name: &str, mime: &str) -> String {
    let name = if name.is_empty() { "file" } else { name };
    if std::path::Path::new(name).extension().is_some() {
        return name.to_owned();
    }
    let extension = match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "application/pdf" => "pdf",
        _ => return name.to_owned(),
    };
    format!("{name}.{extension}")
}

fn convert(gif: &[u8], name: &str) -> Option<Attachment> {
    use image::{AnimationDecoder, ImageDecoder};
    use openh264::encoder::{
        BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile, RateControlMode,
    };
    let stem = std::path::Path::new(name)
        .file_stem()
        .map_or_else(|| "animation".into(), |stem| stem.to_string_lossy());
    let mut decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(gif)).ok()?;
    decoder.set_limits(crate::animation::image_limits()).ok()?;
    let (width, height) = decoder.dimensions();
    let scale = (f64::from(SIDE) / f64::from(width.max(height))).min(1.0);
    // H.264 stores colour at half size, so both sides are even.
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(16);
    let (wide, high) = (even(width), even(height));
    let config = EncoderConfig::new()
        .profile(Profile::Baseline)
        .bitrate(BitRate::from_bps(2_500_000))
        .rate_control_mode(RateControlMode::Quality)
        .max_frame_rate(FrameRate::from_hz(30.0))
        .intra_frame_period(IntraFramePeriod::from_num_frames(60))
        .skip_frames(false);
    let mut encoder =
        Encoder::with_api_config(openh264::OpenH264API::from_source(), config).ok()?;
    let mut writer = mp4::Mp4Writer::write_start(
        std::io::Cursor::new(Vec::new()),
        &mp4::Mp4Config {
            major_brand: "isom".parse().ok()?,
            minor_version: 512,
            compatible_brands: ["isom", "iso2", "avc1", "mp41"]
                .iter()
                .filter_map(|brand| brand.parse().ok())
                .collect(),
            timescale: 1000,
        },
    )
    .ok()?;
    let (mut started, mut count, mut time, mut still) = (false, 0, 0u64, None);
    for frame in decoder.into_frames().take(FRAMES) {
        let frame = frame.ok()?;
        let (top, bottom) = frame.delay().numer_denom_ms();
        // Browsers play delays this short at a tenth of a second.
        let delay = match top / bottom.max(1) {
            0..=10 => 100,
            delay => delay.min(10_000),
        };
        let mut picture = frame.into_buffer();
        if picture.dimensions() != (wide, high) {
            let filter = image::imageops::FilterType::Triangle;
            picture = image::imageops::resize(&picture, wide, high, filter);
        }
        let rgb: Vec<u8> = picture
            .pixels()
            .flat_map(|pixel| {
                // Video has no transparency: what shows through is white.
                let [r, g, b, a] = pixel.0.map(u32::from);
                [r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8)
            })
            .collect();
        let source = openh264::formats::RgbSliceU8::new(&rgb, (wide as usize, high as usize));
        let yuv = openh264::formats::YUVBuffer::from_rgb8_source(source);
        let encoded = encoder
            .encode_at(&yuv, openh264::Timestamp::from_millis(time))
            .ok()?;
        let (mut sample, mut sps, mut pps, mut key) = (Vec::new(), None, None, false);
        for layer in (0..encoded.num_layers()).filter_map(|i| encoded.layer(i)) {
            for unit in (0..layer.nal_count()).filter_map(|i| layer.nal_unit(i)) {
                let start = unit.iter().position(|byte| *byte == 1)? + 1;
                let unit = &unit[start..];
                match unit.first()? & 0x1f {
                    7 => sps = Some(unit.to_vec()),
                    8 => pps = Some(unit.to_vec()),
                    kind => {
                        key |= kind == 5;
                        sample.extend((unit.len() as u32).to_be_bytes());
                        sample.extend(unit);
                    }
                }
            }
        }
        if !started {
            writer
                .add_track(&mp4::TrackConfig {
                    track_type: mp4::TrackType::Video,
                    timescale: 1000,
                    language: "und".into(),
                    media_conf: mp4::MediaConfig::AvcConfig(mp4::AvcConfig {
                        width: wide as u16,
                        height: high as u16,
                        seq_param_set: sps?,
                        pic_param_set: pps?,
                    }),
                })
                .ok()?;
            started = true;
            still = Some(rgb);
        }
        writer
            .write_sample(
                1,
                &mp4::Mp4Sample {
                    start_time: time,
                    duration: delay,
                    rendering_offset: 0,
                    is_sync: key,
                    bytes: sample.into(),
                },
            )
            .ok()?;
        time += u64::from(delay);
        count += 1;
    }
    if count == 1 {
        // Nothing moves, so it is a picture.
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_raw(wide, high, still?)?
            .write_to(&mut bytes, image::ImageFormat::Png)
            .ok()?;
        return Some(Attachment {
            stream: None,
            name: format!("{stem}.png"),
            mime: "image/png".into(),
            bytes: bytes.into_inner(),
            gif: false,
        });
    }
    writer.write_end().ok()?;
    let bytes = writer.into_writer().into_inner();
    (count > 0 && bytes.len() <= LIMIT).then(|| Attachment {
        stream: None,
        name: format!("{stem}.mp4"),
        mime: "video/mp4".into(),
        bytes,
        gif: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(frames: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for i in 0..frames {
            let picture =
                image::RgbaImage::from_pixel(101, 51, image::Rgba([i * 60, 20, 200, 255]));
            let delay = image::Delay::from_numer_denom_ms(200, 1);
            encoder
                .encode_frame(image::Frame::from_parts(picture, 0, 0, delay))
                .unwrap();
        }
        drop(encoder);
        bytes
    }

    #[test]
    fn a_gif_becomes_a_looping_video_that_decodes() {
        let sent = prepare(gif(4), "cat.gif", "", false).unwrap();
        assert_eq!(
            (sent.name.as_str(), sent.mime.as_str(), sent.gif),
            ("cat.mp4", "video/mp4", true)
        );
        let poster = crate::animation::poster(&sent.bytes).unwrap();
        assert_eq!((poster.width, poster.height, poster.seconds), (102, 52, 1));
        assert!(poster.picture.is_some());
        let still = prepare(gif(1), "", "", false).unwrap();
        assert_eq!((still.mime.as_str(), still.gif), ("image/png", false));
        assert!(prepare(b"GIF89a broken".to_vec(), "", "", false).is_err());
    }

    #[test]
    fn contents_decide_the_type_and_names_stay_plain() {
        let mp4 = b"\0\0\0\x18ftypisom0000".to_vec();
        let sent = prepare(mp4.clone(), "../../a/clip", "text/html", true).unwrap();
        assert_eq!((sent.name.as_str(), sent.gif), ("clip.mp4", true));
        assert!(!prepare(mp4, "clip.mp4", "", false).unwrap().gif);
        // A name or type alone does not make a picture.
        for (name, mime) in [("photo.jpg", ""), ("", "image/png"), ("", "not a type")] {
            let sent = prepare(b"plain text".to_vec(), name, mime, true).unwrap();
            assert_eq!(sent.mime, "application/octet-stream");
            assert!(!sent.gif);
        }
        let pdf = prepare(b"%PDF-1.7".to_vec(), ".\u{202e}x\n", "", false).unwrap();
        assert_eq!(
            (pdf.name.as_str(), pdf.mime.as_str()),
            ("x.pdf", "application/pdf")
        );
        assert!(prepare(Vec::new(), "a", "", false).is_err());
        assert!(prepare(vec![0; LIMIT + 1], "a", "", false).is_err());
    }
}
