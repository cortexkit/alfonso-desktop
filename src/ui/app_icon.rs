//! Alfonso's own icon as a picture inside the window.

use std::sync::OnceLock;

use image::imageops::FilterType;
use rune::{El, Pixels, el};

/// The icon's largest side in points: the pages that stand alone in the
/// window, before anything else of Alfonso is there to see.
pub(crate) const PAGE: f32 = 72.;
/// Its side in a dialog's head, that of the tiles other dialogs have there.
pub(crate) const HEAD: f32 = 32.;

/// The icon at [`PAGE`].
pub(crate) fn page() -> El {
    static MADE: OnceLock<Pixels> = OnceLock::new();
    picture(&MADE, PAGE)
}

/// The icon at [`HEAD`].
pub(crate) fn head() -> El {
    static MADE: OnceLock<Pixels> = OnceLock::new();
    picture(&MADE, HEAD)
}

/// The picture has its rounded corners already, so it stands with no tile or
/// edge around it. It is scaled once for each size, to two pixels a point:
/// drawn straight from the large picture its lines would be jagged.
fn picture(made: &'static OnceLock<Pixels>, side: f32) -> El {
    let pixels = made.get_or_init(|| {
        let icon = image::load_from_memory_with_format(
            include_bytes!("../../assets/icon/linux/alfonso-256.png"),
            image::ImageFormat::Png,
        )
        .expect("the icon built into the app is a picture");
        let side = (side * 2.) as u32;
        Pixels::from_rgba(
            side,
            side,
            icon.resize_exact(side, side, FilterType::Lanczos3)
                .into_rgba8()
                .into_raw(),
        )
    });
    el().size(side, side)
        .shrink_by(0.)
        .pixels(pixels)
        .a11y_hidden()
}
