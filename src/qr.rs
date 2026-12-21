//! Pairing code encoded as a monochrome bitmap for native drawing.

/// QR quiet-zone width in modules.
const QUIET: usize = 4;

pub struct Qr {
    width: usize,
    dark: Vec<bool>,
}

impl Qr {
    pub fn encode(text: &str) -> Option<Self> {
        let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
        let width = code.width();
        let dark = code
            .to_colors()
            .into_iter()
            .map(|color| color == qrcode::Color::Dark)
            .collect();
        Some(Self { width, dark })
    }

    /// One byte per module including the quiet zone. AppKit draws these
    /// at an integral multiple of the window backing pixel.
    pub(crate) fn grayscale(&self) -> Vec<u8> {
        let side = self.width + 2 * QUIET;
        let mut pixels = vec![255; side * side];
        for (y, row) in self.dark.chunks(self.width).enumerate() {
            let start = (y + QUIET) * side + QUIET;
            for (p, dark) in pixels[start..start + self.width].iter_mut().zip(row) {
                if *dark {
                    *p = 0;
                }
            }
        }
        pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_linking_string() {
        let qr = Qr::encode("2@abcdefghijklmnopqrstuvwxyz,ABCDEFGHIJKLMNOPQRSTUVWXYZ,0123456789,=")
            .expect("encodes");
        assert!(qr.width >= 21);
        assert_eq!(qr.dark.len(), qr.width * qr.width);
        // The finder-pattern corner is always dark.
        assert!(qr.dark[0]);
        let pixels = qr.grayscale();
        let side = qr.width + 2 * QUIET;
        assert_eq!(pixels.len(), side * side);
        assert_eq!(pixels[QUIET * side + QUIET], 0);
        for (i, &pixel) in pixels.iter().enumerate() {
            if !(QUIET..side - QUIET).contains(&(i / side))
                || !(QUIET..side - QUIET).contains(&(i % side))
            {
                assert_eq!(pixel, 255);
            }
        }
    }
}
