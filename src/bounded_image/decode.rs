//! Bounded, oriented raster decoding. The caller supplies a pixel limit and
//! owns presentation, caching and texture upload.
use crate::model::RgbaImage;
use image::{ImageDecoder, ImageFormat};

pub(super) struct Raster {
    pub(super) image: RgbaImage,
    pub(super) source: [f32; 2],
}

/// The bound applied before a source is decoded: a per-side pixel cap and a
/// decoded-buffer allowance, both enforced before any buffer is reserved.
#[derive(Clone, Copy)]
pub(super) struct Bound {
    pub(super) max_side: u32,
    pub(super) max_alloc: u64,
}

/// Inline thumbnails (`bytes://`) are tiny by nature, so they get a tight
/// bound that matches [`crate::animation`]'s poster limits. This is the exact
/// zero-click vector (the `jpeg_thumbnail` drawn on opening a chat).
pub(super) const THUMBNAIL: Bound = Bound {
    max_side: 4096,
    max_alloc: 64 * 1024 * 1024,
};

/// Downloaded full photos (`file://`) get a generous bound: the `image`
/// crate's own default 512 MiB ceiling,
/// plus a per-side cap far above any real photo that still blocks an absurdly
/// thin, long image which would slip under the allocation ceiling.
pub(super) const PHOTO: Bound = Bound {
    max_side: 30_000,
    max_alloc: 512 * 1024 * 1024,
};

pub(super) fn limits(bound: Bound) -> image::Limits {
    let mut limits = image::Limits::no_limits();
    limits.max_image_width = Some(bound.max_side);
    limits.max_image_height = Some(bound.max_side);
    limits.max_alloc = Some(bound.max_alloc);
    limits
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Resize {
    Cover([u32; 2]),
    Fit([u32; 2]),
}

impl Resize {
    /// Cover takes the larger ratio. For a fit, constrain just the axis
    /// which reaches a box edge first, taking EXIF orientation into account.
    pub(super) fn bounds(
        self,
        dimensions: (u32, u32),
        orientation: image::metadata::Orientation,
    ) -> [u32; 2] {
        match self {
            Self::Cover(size) => size,
            Self::Fit([w, h]) => {
                let (width, height) = if swaps_axes(orientation) {
                    (dimensions.1, dimensions.0)
                } else {
                    dimensions
                };
                if u64::from(w) * u64::from(height) <= u64::from(h) * u64::from(width) {
                    [w, 0]
                } else {
                    [0, h]
                }
            }
        }
    }
}

/// Decodes a still raster image, rejecting one that would allocate past the
/// bound before reserving the buffer, and scaling down one with a side past
/// `texture_side`, as the GPU takes no texture larger than that. Mirrors
/// [`crate::animation`]'s poster decode: bound the reader (which rejects an
/// oversized header before pixels), then reserve the decoded size against the
/// allowance.
///
/// With `cover`, a larger picture is scaled down to the smallest size that
/// still covers that box, keeping its own size as the source size: decoded
/// into `scratch`, which it leaves for the next picture, and scaled straight
/// into the result.
pub(super) fn decode_into(
    bytes: &[u8],
    bound: Bound,
    resize: Option<Resize>,
    texture_side: u32,
    scratch: &mut Vec<u8>,
) -> Result<Raster, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?;
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    reader.limits(limits(bound));
    let mut decoder = reader.into_decoder().map_err(|err| err.to_string())?;
    let orientation = decoder.orientation().map_err(|err| err.to_string())?;
    let mut limits = limits(bound);
    limits
        .reserve(decoder.total_bytes())
        .map_err(|err| err.to_string())?;
    decoder.set_limits(limits).map_err(|err| err.to_string())?;
    let cover = resize.and_then(|resize| {
        let dimensions = decoder.dimensions();
        let [w, h] = resize.bounds(dimensions, orientation);
        // Skip the resampling scratch buffer when the original already fits.
        let (width, height) = if swaps_axes(orientation) {
            (dimensions.1, dimensions.0)
        } else {
            dimensions
        };
        (w < width && h < height).then_some([w, h])
    });
    let channels = match decoder.color_type() {
        image::ColorType::L8 => Some(1),
        image::ColorType::La8 => Some(2),
        image::ColorType::Rgb8 => Some(3),
        image::ColorType::Rgba8 => Some(4),
        _ => None,
    };
    if let (Some(cover), Some(channels)) = (cover, channels) {
        let (width, height) = decoder.dimensions();
        // Only after the usual header, allocation and orientation checks.
        if jpeg && channels == 3 && u64::from(width) * u64::from(height) >= 256 * 1024 {
            let (source, size, _) = scaled_size([width, height], cover, orientation);
            if size[0] * size[1] <= (width as usize * height as usize) / 4
                && size[0].max(size[1]) <= texture_side.min(2048) as usize
                && let Some(image) = jpeg_thumbnail(bytes, size)
            {
                return Ok(Raster { image, source });
            }
        }
        let total = usize::try_from(decoder.total_bytes()).map_err(|err| err.to_string())?;
        scratch.clear();
        scratch.resize(total, 0);
        decoder
            .read_image(&mut scratch[..total])
            .map_err(|err| err.to_string())?;
        let decoded = scaled(
            &scratch[..total],
            [width, height],
            channels,
            cover,
            orientation,
        );
        return Ok(fitted(decoded, texture_side));
    }
    // Decode straight into the final texture pixels when no rotation is required.
    // The output uses premultiplied alpha, unlike the decoder.
    if channels == Some(4) && orientation == image::metadata::Orientation::NoTransforms {
        let (w, h) = decoder.dimensions();
        let mut decoded = RgbaImage::filled([w as usize, h as usize], [0; 4]);
        decoder
            .read_image(decoded.pixels_mut().as_flattened_mut())
            .map_err(|err| err.to_string())?;
        for pixel in decoded.pixels_mut() {
            *pixel = RgbaImage::premultiply(*pixel);
        }
        return Ok(fitted(
            Raster {
                image: decoded,
                source: [w as f32, h as f32],
            },
            texture_side,
        ));
    }
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|err| err.to_string())?;
    image.apply_orientation(orientation);
    let source = [image.width() as f32, image.height() as f32];
    // Only pictures of more than 8 bits a channel get here to be scaled.
    if let Some([width, height]) = cover {
        let scale = (width as f32 / source[0]).max(height as f32 / source[1]);
        if scale < 1.0 {
            image = image.resize_exact(
                ((source[0] * scale).round() as u32).max(1),
                ((source[1] * scale).round() as u32).max(1),
                image::imageops::FilterType::Triangle,
            );
        }
    }
    let size = [image.width() as usize, image.height() as usize];
    let image = if let Some(rgb) = image.as_rgb8() {
        RgbaImage {
            size,
            words: rgb
                .pixels()
                .map(|p| u32::from_ne_bytes([p[0], p[1], p[2], 255]))
                .collect(),
        }
    } else {
        RgbaImage::from_straight(size, image.into_rgba8().as_raw())
    };
    Ok(fitted(Raster { image, source }, texture_side))
}

fn fitted(mut decoded: Raster, side: u32) -> Raster {
    let image = &decoded.image;
    if image.size.into_iter().any(|n| n > side as usize) {
        decoded.image = fit(image.size, image.pixels().as_flattened(), side);
    }
    decoded
}

/// Resample premultiplied pixels without borrowing any UI type.
pub(super) fn fit([width, height]: [usize; 2], bytes: &[u8], side: u32) -> RgbaImage {
    // Borrow the premultiplied source. A full copy of a 12 MP photo costs 46 MiB.
    let (w, h) = (width as u32, height as u32);
    let picture = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, bytes)
        .expect("an image holds four bytes per pixel");
    let ratio = f64::from(side) / f64::from(w.max(h));
    let dimension = |n| ((f64::from(n) * ratio).round() as u32).max(1);
    let scaled = image::imageops::resize(
        &picture,
        dimension(w),
        dimension(h),
        image::imageops::FilterType::Triangle,
    );
    RgbaImage::from_premultiplied(
        [scaled.width() as usize, scaled.height() as usize],
        scaled.as_raw(),
    )
}

fn jpeg_thumbnail(bytes: &[u8], size: [usize; 2]) -> Option<RgbaImage> {
    unsafe extern "C" {
        fn fs_whats_thumbnail(
            bytes: *const u8,
            length: usize,
            rgba: *mut u8,
            width: usize,
            height: usize,
        ) -> bool;
    }
    let mut output = RgbaImage::filled(size, [0; 4]);
    // SAFETY: ImageIO borrows the slice and draws synchronously into exactly
    // width * height premultiplied RGBA pixels. Neither pointer is retained.
    let ok = unsafe {
        fs_whats_thumbnail(
            bytes.as_ptr(),
            bytes.len(),
            output.pixels_mut().as_flattened_mut().as_mut_ptr(),
            size[0],
            size[1],
        )
    };
    ok.then_some(output)
}

fn swaps_axes(orientation: image::metadata::Orientation) -> bool {
    use image::metadata::Orientation;
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

pub(super) fn scaled_size(
    [width, height]: [u32; 2],
    [cover_width, cover_height]: [u32; 2],
    orientation: image::metadata::Orientation,
) -> ([f32; 2], [usize; 2], [usize; 2]) {
    let turned = swaps_axes(orientation);
    let (shown_width, shown_height) = if turned {
        (height, width)
    } else {
        (width, height)
    };
    let scale = (cover_width as f32 / shown_width as f32)
        .max(cover_height as f32 / shown_height as f32)
        .min(1.0);
    let out_width = ((width as f32 * scale).round() as usize).clamp(1, width as usize);
    let out_height = ((height as f32 * scale).round() as usize).clamp(1, height as usize);
    let size = if turned {
        [out_height, out_width]
    } else {
        [out_width, out_height]
    };
    (
        [shown_width as f32, shown_height as f32],
        size,
        [out_width, out_height],
    )
}

/// Scales decoded 8-bit pixels down to the smallest size that covers
/// `cover` once oriented (never up), averaging each output pixel's area of
/// the source with its alpha weighted, then orients the result. The source
/// size is the oriented picture's own.
pub(super) fn scaled(
    pixels: &[u8],
    [width, height]: [u32; 2],
    channels: usize,
    cover: [u32; 2],
    orientation: image::metadata::Orientation,
) -> Raster {
    use image::metadata::Orientation;
    let (source, size, [out_width, out_height]) = scaled_size([width, height], cover, orientation);
    let (width, height) = (width as usize, height as usize);
    let span = |index: usize, out: usize, source: usize| {
        let start = index * source / out;
        let end = ((index + 1) * source / out).max(start + 1);
        start..end
    };
    let columns: Vec<_> = (0..out_width).map(|x| span(x, out_width, width)).collect();
    let mut result = RgbaImage::filled(size, [0; 4]);
    for out_y in 0..out_height {
        let rows = span(out_y, out_height, height);
        for (out_x, columns) in columns.iter().enumerate() {
            let mut sum = [0_u64; 4];
            let mut count = 0_u64;
            for y in rows.clone() {
                let row =
                    &pixels[(y * width + columns.start) * channels..][..columns.len() * channels];
                for pixel in row.chunks_exact(channels) {
                    let (r, g, b, a) = match *pixel {
                        [l] => (l, l, l, 255),
                        [l, a] => (l, l, l, a),
                        [r, g, b] => (r, g, b, 255),
                        [r, g, b, a] => (r, g, b, a),
                        _ => unreachable!("1 to 4 channels"),
                    };
                    let a64 = u64::from(a);
                    sum[0] += u64::from(r) * a64;
                    sum[1] += u64::from(g) * a64;
                    sum[2] += u64::from(b) * a64;
                    sum[3] += a64;
                    count += 1;
                }
            }
            // Write in display order, without a second RGBA or rotation buffer.
            if sum[3] != 0 {
                let x = out_x;
                let y = out_y;
                let rx = out_width - 1 - x;
                let ry = out_height - 1 - y;
                let dest = match orientation {
                    Orientation::NoTransforms => [x, y],
                    Orientation::FlipHorizontal => [rx, y],
                    Orientation::FlipVertical => [x, ry],
                    Orientation::Rotate180 => [rx, ry],
                    Orientation::Rotate90 => [ry, x],
                    Orientation::Rotate270 => [y, rx],
                    Orientation::Rotate90FlipH => [y, x],
                    Orientation::Rotate270FlipH => [ry, rx],
                };
                let channel = |v: u64| ((v + sum[3] / 2) / sum[3]) as u8;
                result.pixels_mut()[dest[1] * size[0] + dest[0]] = RgbaImage::premultiply([
                    channel(sum[0]),
                    channel(sum[1]),
                    channel(sum[2]),
                    ((sum[3] + count / 2) / count) as u8,
                ]);
            }
        }
    }
    Raster {
        image: result,
        source,
    }
}
