//! The border between the runtime's plain pictures and the interface's image type.
//!
//! [`RgbaImage`] carries premultiplied RGBA8 pixels, which is what [`egui::ColorImage`] stores,
//! so the conversion only reinterprets each pixel. The conversion takes the buffer by value and
//! writes the colours into it in place, so a frame costs no second copy of its pixels.

use std::sync::Arc;

use egui::{Color32, ColorImage};

use crate::model::RgbaImage;

impl From<RgbaImage> for ColorImage {
    fn from(image: RgbaImage) -> Self {
        let pixels = image
            .pixels
            .into_iter()
            .map(|[r, g, b, a]| Color32::from_rgba_premultiplied(r, g, b, a))
            .collect();
        ColorImage::new(image.size, pixels)
    }
}

/// A shared picture for the interface. The buffer moves when nothing else holds it, so an event
/// that arrives unshared is converted without copying its pixels.
pub(crate) fn shared(image: Arc<RgbaImage>) -> Arc<ColorImage> {
    Arc::new(ColorImage::from(Arc::unwrap_or_clone(image)))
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
            pixels: vec![[10, 20, 30, 255], [0, 0, 0, 0]],
        };
        let color = ColorImage::from(image);
        assert_eq!(color.resolution(), [2, 1]);
        assert_eq!(
            color.pixels(),
            [Color32::from_rgb(10, 20, 30), Color32::TRANSPARENT]
        );
    }
}
