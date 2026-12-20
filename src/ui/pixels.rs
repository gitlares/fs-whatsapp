//! The border between the runtime's plain pictures and the interface's image type.
//!
//! [`RgbaImage`] carries premultiplied RGBA8 pixels, which is what [`egui::ColorImage`] stores,
//! so the conversion only reinterprets each pixel. The conversion takes the buffer by value and
//! writes the colours into it in place, so a frame costs no second copy of its pixels.

use std::sync::Arc;

#[cfg(test)]
use egui::Color32;
use egui::ColorImage;

use crate::model::RgbaImage;

impl From<RgbaImage> for ColorImage {
    fn from(image: RgbaImage) -> Self {
        let pixels = bytemuck::allocation::cast_vec(image.words);
        ColorImage::new(image.size, pixels)
    }
}

/// A shared picture for the interface. The buffer moves when nothing else holds it, so an event
/// that arrives unshared is converted without copying its pixels.
pub(crate) fn shared(image: Arc<RgbaImage>) -> Arc<ColorImage> {
    Arc::new(ColorImage::from(Arc::unwrap_or_clone(image)))
}

#[cfg(any(test, feature = "demo"))]
impl From<ColorImage> for RgbaImage {
    fn from(image: ColorImage) -> Self {
        Self {
            size: image.resolution(),
            words: bytemuck::cast_slice(image.pixels()).to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplying_matches_the_interface_colour_type() {
        for alpha in 0..=255u8 {
            for channel in (0..=255u8).step_by(7) {
                let rgba = [channel, 255 - channel, channel / 2 + 1, alpha];
                let expected = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], alpha);
                assert_eq!(
                    RgbaImage::premultiply(rgba),
                    expected.to_array(),
                    "{rgba:?}"
                );
            }
        }
    }

    #[test]
    fn conversion_keeps_size_and_premultiplied_pixels() {
        let image = RgbaImage {
            size: [2, 1],
            words: vec![u32::from_ne_bytes([10, 20, 30, 255]), 0],
        };
        let buffer = image.pixels().as_ptr().cast::<u8>();
        let color = ColorImage::from(image);
        assert_eq!(
            color.as_raw().as_ptr(),
            buffer,
            "upload reuses the pixel allocation"
        );
        assert_eq!(color.resolution(), [2, 1]);
        assert_eq!(
            color.pixels(),
            [Color32::from_rgb(10, 20, 30), Color32::TRANSPARENT]
        );
    }
}
