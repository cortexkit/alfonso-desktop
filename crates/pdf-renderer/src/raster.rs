//! How many pixels a page is drawn at.
//!
//! The app asks for a page at a pixel width. The image is that wide and as
//! tall as the page's shape makes it, unless that would pass one of the
//! wire's image limits; then the whole image is made smaller, keeping its
//! shape. The scale is only ever lowered to meet a limit, never raised, so
//! no image is wider than the width asked for.

use alfonso_pdf_wire::{MAX_HEIGHT, MAX_PIXELS, MAX_WIDTH};

/// How far below a whole pixel a computed size may fall and still count as
/// that pixel: floating-point division can land a hair under a whole number
/// it should equal.
const SLACK: f64 = 1e-9;

/// An image size in pixels, within the wire's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Raster {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// The image size for a page `page_width` × `page_height` points as it is
/// shown, asked for `wanted` pixels wide.
///
/// The width is `wanted` when the page fits the limits at that width, and
/// the height is then the page's height at that scale rounded to the nearest
/// pixel, or rounded down when rounding up would pass a limit, and at least
/// one pixel. Otherwise lower the width to the largest whole number of
/// pixels the limits allow, and calculate the height from that width.
///
/// `None` when the page's size isn't positive and finite, or when its shape
/// is so long or so wide that even one pixel across its narrow side would
/// take the other side past a limit.
pub(crate) fn fit(page_width: f32, page_height: f32, wanted: u32) -> Option<Raster> {
    let (width, height) = (f64::from(page_width), f64::from(page_height));
    if !(width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0) {
        return None;
    }
    let (most_width, most_height) = (f64::from(MAX_WIDTH), f64::from(MAX_HEIGHT));
    let most_pixels = f64::from(MAX_PIXELS);
    // The largest scale, in pixels per point, that all three limits allow.
    let most = (most_width / width)
        .min(most_height / height)
        .min((most_pixels / (width * height)).sqrt());
    if width * most < 1.0 - SLACK || height * most < 1.0 - SLACK {
        return None;
    }
    let wanted = wanted.min(MAX_WIDTH);
    let image_width = if f64::from(wanted) <= width * most + SLACK {
        wanted
    } else {
        // At most MAX_WIDTH, since `most` keeps width × most within it.
        (width * most + SLACK).floor() as u32
    };
    if image_width == 0 {
        return None;
    }
    let exact = height * f64::from(image_width) / width;
    let mut image_height = exact.round().max(1.0);
    if image_height > most_height || f64::from(image_width) * image_height > most_pixels {
        image_height = exact.floor().max(1.0);
    }
    // At most MAX_HEIGHT, by the scale's limits; a float beyond u32 would
    // saturate and fail the checks below.
    let image_height = image_height as u32;
    // The limits once more in whole numbers, so that no slip in the floating
    // point above can let an image past them.
    let pixels = image_width.checked_mul(image_height)?;
    if image_width > MAX_WIDTH || image_height > MAX_HEIGHT || pixels > MAX_PIXELS {
        return None;
    }
    Some(Raster {
        width: image_width,
        height: image_height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u32, height: u32) -> Option<Raster> {
        Some(Raster { width, height })
    }

    #[test]
    fn a_page_within_the_limits_is_drawn_at_the_width_asked_for() {
        assert_eq!(fit(612.0, 792.0, 612), size(612, 792));
        assert_eq!(fit(612.0, 792.0, 306), size(306, 396));
        // 300 × 792 / 612 = 388.24 is rounded to the nearest pixel.
        assert_eq!(fit(612.0, 792.0, 300), size(300, 388));
        // 1000 × 595 / 842 = 706.65 is rounded up.
        assert_eq!(fit(842.0, 595.0, 1000), size(1000, 707));
    }

    #[test]
    fn the_width_is_never_more_than_asked_for() {
        for (page_width, page_height) in
            [(612.0, 792.0), (792.0, 612.0), (612.0, 918.0), (1.0, 3.0)]
        {
            for wanted in 1..=MAX_WIDTH {
                let raster = fit(page_width, page_height, wanted).expect("these pages fit");
                assert!(
                    raster.width <= wanted,
                    "{page_width}x{page_height} at {wanted}"
                );
                assert!(raster.height <= MAX_HEIGHT);
                assert!(raster.width * raster.height <= MAX_PIXELS);
            }
        }
    }

    #[test]
    fn the_height_is_within_a_pixel_of_the_pages_shape() {
        for wanted in 1..=MAX_WIDTH {
            let raster = fit(612.0, 792.0, wanted).expect("Letter fits");
            if raster.width == wanted {
                let exact = 792.0 * f64::from(wanted) / 612.0;
                assert!((f64::from(raster.height) - exact).abs() < 1.0, "{wanted}");
            }
        }
    }

    #[test]
    fn a_tall_page_at_full_width_is_cut_to_the_pixel_limit() {
        // At 4,096 wide this page would be 4,096 × 6,144 pixels, more than
        // twice the 12,000,000 allowed.
        let raster = fit(612.0, 918.0, 4096).expect("fits smaller");
        assert!(raster.width < 4096);
        assert!(raster.height <= 6144);
        assert!(raster.width * raster.height <= MAX_PIXELS);
        assert_eq!(
            raster,
            Raster {
                width: 2828,
                height: 4242
            }
        );
        // One pixel wider would pass the limit at the page's shape.
        let wider_height = (918.0_f64 * 2829.0 / 612.0).floor() as u32;
        assert!(2829 * wider_height > MAX_PIXELS);
    }

    #[test]
    fn a_page_exactly_at_a_limit_is_not_made_smaller() {
        assert_eq!(fit(3000.0, 4000.0, 3000), size(3000, 4000));
        assert_eq!(fit(1.0, 6144.0, 4096), size(1, 6144));
        assert_eq!(fit(4096.0, 1.0, 4096), size(4096, 1));
    }

    #[test]
    fn a_page_too_long_or_too_wide_for_one_pixel_is_refused() {
        assert_eq!(fit(1.0, 6145.0, 4096), None);
        assert_eq!(fit(1.0, 84200.0, 1), None);
        assert_eq!(fit(4097.0, 1.0, 4096), None);
        assert_eq!(fit(84200.0, 1.0, 100), None);
    }

    #[test]
    fn a_wide_page_at_a_small_width_keeps_one_row() {
        // 100 × 1 / 4000 is a fortieth of a pixel; the page still fits at
        // one pixel tall, so the image keeps the width asked for.
        assert_eq!(fit(4000.0, 1.0, 100), size(100, 1));
    }

    #[test]
    fn a_page_without_a_positive_finite_size_is_refused() {
        for (width, height) in [
            (f32::INFINITY, 792.0),
            (612.0, f32::INFINITY),
            (f32::NAN, 792.0),
            (612.0, f32::NAN),
            (0.0, 792.0),
            (612.0, -1.0),
        ] {
            assert_eq!(fit(width, height, 612), None, "{width}x{height}");
        }
    }

    #[test]
    fn a_width_past_the_limit_is_held_to_it() {
        assert_eq!(fit(4096.0, 4.0, u32::MAX), size(4096, 4));
    }
}
