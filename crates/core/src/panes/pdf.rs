//! What a PDF preview shows, without a window: where each page sits as the
//! person scrolls and zooms, which pages are in sight, which page the
//! counter names, how large a picture of each page to ask the renderer for,
//! and how the toolbar fits its pane.
//!
//! Sizes are in points unless they say pixels. A page's size is its oriented
//! size: its width and height as the page is shown upright, after its
//! rotation. Every page is drawn at the same width, each at its own height,
//! so a landscape page is shorter than a portrait one beside it.

pub mod layout;
pub mod preview;
pub mod raster;
pub mod toolbar;
pub mod view;

pub use layout::{Layout, Unsupported};
pub use view::View;

/// The space around and between pages, in points.
pub const GUTTER: f32 = 12.;

/// The most pages a document may have to be previewed.
pub const MAX_PAGES: usize = 5_000;

/// One page's oriented size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl PageSize {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// The page's height for each point of its width, or none when either
    /// side is not a positive finite number.
    fn aspect(self) -> Option<f64> {
        let positive = |side: f32| side.is_finite() && side > 0.;
        if !positive(self.width) || !positive(self.height) {
            return None;
        }
        Some(f64::from(self.height) / f64::from(self.width)).filter(|a| a.is_finite() && *a > 0.)
    }
}
