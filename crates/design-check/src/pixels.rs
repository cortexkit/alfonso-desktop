use std::collections::HashMap;

use image::{GrayImage, Luma, Rgb, RgbImage};

use crate::{Capture, Rect};

pub(crate) fn channel_difference(a: [u8; 3], b: [u8; 3]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

#[derive(Clone, Copy)]
struct PixelRect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl PixelRect {
    fn new(rect: Rect, scale: f64, (width, height): (u32, u32)) -> Self {
        // Pixel x belongs to the half-open rectangle when its centre x + 0.5 is inside.
        let edge = |coordinate: f64, limit: u32| {
            (coordinate * scale - 0.5)
                .ceil()
                .clamp(0.0, f64::from(limit)) as u32
        };
        Self {
            left: edge(rect.x, width),
            top: edge(rect.y, height),
            right: edge(rect.x + rect.w, width),
            bottom: edge(rect.y + rect.h, height),
        }
    }

    fn points(self) -> impl Iterator<Item = (u32, u32)> {
        (self.top..self.bottom).flat_map(move |y| (self.left..self.right).map(move |x| (x, y)))
    }

    fn contains(self, x: u32, y: u32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
}

pub(crate) struct Sample {
    pub(crate) background: [u8; 3],
    pub(crate) ink: Option<[f64; 3]>,
}

pub(crate) fn sample(capture: &Capture, rect: Rect, text: bool) -> Option<Sample> {
    let region = PixelRect::new(rect, capture.frame.scale, capture.picture.dimensions());
    let mut histogram = HashMap::<[u8; 3], u64>::new();
    for (x, y) in region.points() {
        *histogram
            .entry(capture.picture.get_pixel(x, y).0)
            .or_default() += 1;
    }
    // RGB order breaks ties so a box with two equally common colours has a stable result.
    let (&background, _) = histogram
        .iter()
        .max_by_key(|&(rgb, count)| (*count, std::cmp::Reverse(*rgb)))?;
    let ink = if text {
        let farthest = histogram
            .keys()
            .map(|&rgb| channel_difference(rgb, background))
            .max()
            .unwrap_or(0);
        if farthest == 0 {
            None
        } else {
            let mut total = [0_u64; 3];
            let mut count = 0_u64;
            for (rgb, n) in histogram {
                let distance = u16::from(channel_difference(rgb, background));
                if 5 * distance >= 4 * u16::from(farthest) {
                    for (sum, channel) in total.iter_mut().zip(rgb) {
                        *sum += n * u64::from(channel);
                    }
                    count += n;
                }
            }
            Some(total.map(|channel| channel as f64 / count as f64))
        }
    } else {
        None
    };
    Some(Sample { background, ink })
}

fn at_scale(capture: &Capture, scale: f64) -> std::borrow::Cow<'_, RgbImage> {
    if capture.frame.scale == scale {
        return std::borrow::Cow::Borrowed(&capture.picture);
    }
    let ratio = scale / capture.frame.scale;
    let dimension = |size| (f64::from(size) * ratio).round().max(1.0) as u32;
    std::borrow::Cow::Owned(shrink(
        &capture.picture,
        dimension(capture.picture.width()),
        dimension(capture.picture.height()),
    ))
}

fn shrink(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    let (sw, sh) = (u64::from(image.width()), u64::from(image.height()));
    let (dw, dh) = (u64::from(width), u64::from(height));
    let area = sw * sh;
    RgbImage::from_fn(width, height, |x, y| {
        // Use integer distances so partially covered source pixels get exact weights.
        let (left, right) = (u64::from(x) * sw, (u64::from(x) + 1) * sw);
        let (top, bottom) = (u64::from(y) * sh, (u64::from(y) + 1) * sh);
        let mut sum = [0_u64; 3];
        for sy in top / dh..bottom.div_ceil(dh) {
            let h = bottom.min((sy + 1) * dh) - top.max(sy * dh);
            for sx in left / dw..right.div_ceil(dw) {
                let w = right.min((sx + 1) * dw) - left.max(sx * dw);
                for (sum, channel) in sum.iter_mut().zip(image.get_pixel(sx as u32, sy as u32).0) {
                    *sum += w * h * u64::from(channel);
                }
            }
        }
        Rgb(sum.map(|sum| ((sum + area / 2) / area) as u8))
    })
}

// A clipped 3×3 window has 1, 2, 3, 4, 6 or 9 pixels. Use their common
// denominator so rounding two averages cannot hide a difference above the threshold.
const BLUR_DENOMINATOR: u16 = 36;

fn blurred(picture: &RgbImage, x: u32, y: u32) -> [u16; 3] {
    let mut channels = [0_u16; 3];
    let mut count = 0;
    for row in y.saturating_sub(1)..=(y + 1).min(picture.height() - 1) {
        for col in x.saturating_sub(1)..=(x + 1).min(picture.width() - 1) {
            for (sum, channel) in channels.iter_mut().zip(picture.get_pixel(col, row).0) {
                *sum += u16::from(channel);
            }
            count += 1;
        }
    }
    channels.map(|channel| channel * (BLUR_DENOMINATOR / count))
}

const OUTSIDE: u8 = 0;
const SAME: u8 = 1;
const DIFFERENT: u8 = 2;

pub(crate) struct PictureDiff {
    scale: f64,
    mask: GrayImage,
    picture: RgbImage,
    different: u64,
    total: u64,
}

impl PictureDiff {
    pub(crate) fn new(reference: &Capture, native: &Capture, threshold: u8) -> Self {
        let scale = reference.frame.scale.min(native.frame.scale);
        let a = at_scale(reference, scale);
        let b = at_scale(native, scale);
        let width = a.width().max(b.width());
        let height = a.height().max(b.height());
        let threshold = u16::from(threshold) * BLUR_DENOMINATOR;
        let mut different = 0;
        let mut total = 0;
        let mut picture = RgbImage::new(width, height);
        let mask = GrayImage::from_fn(width, height, |x, y| {
            let app_pixel = b.get_pixel_checked(x, y);
            let reference_covers = x < a.width() && y < a.height();
            let differs = match (reference_covers, app_pixel) {
                (true, Some(_)) => blurred(&a, x, y)
                    .into_iter()
                    .zip(blurred(&b, x, y))
                    .any(|(a, b)| a.abs_diff(b) > threshold),
                (false, None) => {
                    picture.put_pixel(x, y, Rgb([255, 255, 255]));
                    return Luma([OUTSIDE]);
                }
                _ => true,
            };
            total += 1;
            let colour = if differs {
                different += 1;
                [255, 0, 0]
            } else {
                app_pixel
                    .expect("a matching pixel is in both pictures")
                    .0
                    .map(|c| c / 2)
            };
            picture.put_pixel(x, y, Rgb(colour));
            Luma([if differs { DIFFERENT } else { SAME }])
        });
        Self {
            scale,
            mask,
            picture,
            different,
            total,
        }
    }

    pub(crate) fn counts(&self) -> (u64, u64) {
        (self.different, self.total)
    }

    pub(crate) fn box_share(&self, reference: Option<Rect>, native: Option<Rect>) -> Option<f64> {
        let reference =
            reference.map(|rect| PixelRect::new(rect, self.scale, self.mask.dimensions()));
        let native = native.map(|rect| PixelRect::new(rect, self.scale, self.mask.dimensions()));
        let mut different = 0_u64;
        let mut total = 0_u64;
        let points = reference.into_iter().flat_map(PixelRect::points).chain(
            native
                .into_iter()
                .flat_map(PixelRect::points)
                .filter(|&(x, y)| !reference.is_some_and(|rect| rect.contains(x, y))),
        );
        for (x, y) in points {
            let [pixel] = self.mask.get_pixel(x, y).0;
            different += u64::from(pixel == DIFFERENT);
            total += u64::from(pixel != OUTSIDE);
        }
        (total > 0).then(|| different as f64 / total as f64)
    }

    pub(crate) fn outline(&mut self, rect: Rect) {
        let PixelRect {
            left,
            top,
            right,
            bottom,
        } = PixelRect::new(rect, self.scale, self.mask.dimensions());
        if left == right || top == bottom {
            return;
        }
        let mut mark = |x, y| {
            let colour = if self.mask.get_pixel(x, y).0 == [DIFFERENT] {
                // Keep differing pixels red even when an outline crosses them.
                [153, 0, 0]
            } else {
                [0, 93, 220]
            };
            self.picture.put_pixel(x, y, Rgb(colour));
        };
        for x in left..right {
            mark(x, top);
            mark(x, bottom - 1);
        }
        for y in top..bottom {
            mark(left, y);
            mark(right - 1, y);
        }
    }

    pub(crate) fn into_picture(self) -> RgbImage {
        self.picture
    }
}
