use crate::model::RgbaImage;
/// Converts a YUV 4:2:0 picture to RGB, scaled to `out` when it differs from `size`.
///
/// Shared with the call screen, which has raw camera planes and decoded peer frames rather than a
/// whole file to play. `turns` is quarter turns clockwise to apply while converting; a call passes
/// [`orientation_turns`] of the peer's `device_orientation`, and `out` stays the size the picture
/// has *before* those turns, since the rotation swaps the result's sides.
pub fn rgb_image(
    y: &[u8],
    u: &[u8],
    v: &[u8],
    strides: (usize, usize, usize),
    size: (usize, usize),
    out: (usize, usize),
    turns: u8,
) -> RgbaImage {
    convert(
        &Planes {
            y,
            u,
            v,
            strides,
            size,
        },
        out,
        turns,
    )
}

/// How many quarter turns clockwise a peer's `device_orientation` asks the picture to take.
///
/// WhatsApp's low two bits are a counter-clockwise quarter-turn count, not a clockwise one: the
/// shipped web renderer applies `rotate(Math.PI * (orientation - 1) / 2)`, and whatsapp-rust's own
/// `voip-cli` example undoes the same value with `transpose=cclock` for 1 and `transpose=clock`
/// for 3 (`examples/voip-cli/src/video.rs`). [`convert`] turns clockwise, so the count flips; 2 is
/// its own inverse. Anything else, including the 0 an upright camera reports, is no turn at all.
pub fn orientation_turns(orientation: u8) -> u8 {
    match orientation & 0x03 {
        1 => 3,
        2 => 2,
        3 => 1,
        _ => 0,
    }
}

/// A YUV 4:2:0 picture as the decoder leaves it.
pub struct Planes<'a> {
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub strides: (usize, usize, usize),
    pub size: (usize, usize),
}

/// Converts limited-range BT.601 YUV to RGB at `out` size, turned clockwise
/// by `turns` quarter turns. Scaling happens during the conversion, one
/// sample per output pixel, so a large video costs about as much as a small
/// one; when scaling, luma is averaged over the first two by two source
/// pixels each output pixel covers, which keeps downscaled edges smooth.
pub fn convert(planes: &Planes<'_>, out: (usize, usize), turns: u8) -> RgbaImage {
    let (out_width, out_height) = out;
    let turned = if turns % 2 == 1 {
        [out_height, out_width]
    } else {
        [out_width, out_height]
    };
    let mut image = RgbaImage::filled(turned, [0; 4]);
    convert_into(planes, out, turns, image.pixels_mut());
    image
}

/// Camera captures go to the attachment encoder, which owns a byte-aligned
/// buffer. Write directly into it so mirroring needs no full-size copy.
pub fn photo_pixels(planes: &[u8], size: (usize, usize)) -> Vec<[u8; 4]> {
    let (w, h) = size;
    let (y, uv) = planes.split_at(w * h);
    let (u, v) = uv.split_at((w / 2) * (h / 2));
    let mut pixels = vec![[0; 4]; w * h];
    convert_into(
        &Planes {
            y,
            u,
            v,
            strides: (w, w / 2, w / 2),
            size,
        },
        size,
        0,
        &mut pixels,
    );
    pixels
}

fn convert_into(planes: &Planes<'_>, out: (usize, usize), turns: u8, pixels: &mut [[u8; 4]]) {
    let (width, height) = planes.size;
    let (out_width, out_height) = out;
    let stride = if turns % 2 == 1 {
        out_height
    } else {
        out_width
    };
    let scaling = out != planes.size;

    for oy in 0..out_height {
        let sy = (oy * height / out_height).min(height - 1);
        let below = if scaling {
            (sy + 1).min(height - 1)
        } else {
            sy
        };
        let luma = &planes.y[sy * planes.strides.0..];
        let luma_below = &planes.y[below * planes.strides.0..];
        let u = &planes.u[sy / 2 * planes.strides.1..];
        let v = &planes.v[sy / 2 * planes.strides.2..];
        for ox in 0..out_width {
            let sx = (ox * width / out_width).min(width - 1);
            let right = if scaling { (sx + 1).min(width - 1) } else { sx };
            let y = (u32::from(luma[sx])
                + u32::from(luma[right])
                + u32::from(luma_below[sx])
                + u32::from(luma_below[right])
                + 2)
                / 4;
            let (tx, ty) = match turns {
                1 => (out_height - 1 - oy, ox),
                2 => (out_width - 1 - ox, out_height - 1 - oy),
                3 => (oy, out_width - 1 - ox),
                _ => (ox, oy),
            };
            pixels[ty * stride + tx] = rgb(y as i32, i32::from(u[sx / 2]), i32::from(v[sx / 2]));
        }
    }
}

/// One limited-range BT.601 pixel in RGB.
pub fn rgb(y: i32, u: i32, v: i32) -> [u8; 4] {
    let (c, d, e) = (298 * (y - 16), u - 128, v - 128);
    let channel = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
    [
        channel(c + 409 * e),
        channel(c - 100 * d - 208 * e),
        channel(c + 516 * d),
        255,
    ]
}
