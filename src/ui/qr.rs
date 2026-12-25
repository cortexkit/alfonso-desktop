//! A text as a QR code, drawn from its own pixels. A scanner needs black on
//! white with an empty edge around it, whatever the app's theme, so the
//! picture carries both.

use qrcodegen::{QrCode, QrCodeEcc};
use rune::{El, Pixels, el};

/// The empty edge a scanner needs, in modules.
const EDGE: i32 = 4;
/// Points a module takes on screen.
const MODULE: f32 = 4.;
/// Pixels a module takes in the picture: two for a point, so that it is
/// sharp at both whole scales.
const PIXELS: i32 = 8;

/// A code's picture and its side in points.
#[derive(Clone)]
pub(crate) struct Code {
    pixels: Pixels,
    side: f32,
}

impl Code {
    /// None for a text too long for any code.
    pub(crate) fn new(text: &str) -> Option<Self> {
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
        let modules = code.size() + 2 * EDGE;
        let side = modules * PIXELS;
        let mut rgba = Vec::with_capacity((side * side * 4) as usize);
        for y in 0..side {
            for x in 0..side {
                let dark = code.get_module(x / PIXELS - EDGE, y / PIXELS - EDGE);
                let shade = if dark { 0 } else { 255 };
                rgba.extend([shade, shade, shade, 255]);
            }
        }
        Some(Self {
            pixels: Pixels::from_rgba(side as u32, side as u32, rgba),
            side: modules as f32 * MODULE,
        })
    }

    pub(crate) fn draw(&self) -> El {
        el().size(self.side, self.side)
            .shrink_by(0.)
            .pixels(&self.pixels)
    }
}
