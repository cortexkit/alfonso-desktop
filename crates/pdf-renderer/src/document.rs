//! The document a request carries, read and drawn with Hayro.

use crate::Failure;
use crate::raster::{self, Raster};
use alfonso_pdf_wire::{MAX_PAGES, Measure, PageSize, Render, Request, Rotation};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::{Page, Rotation as Turn};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{PixmapMut, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use std::sync::Arc;

/// The request's document, handed to Hayro where it lies, without a copy.
struct Bytes(Request<'static>);

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        self.0.document()
    }
}

/// Opens the request's document and checks its page count.
pub(crate) fn open(request: Request<'static>) -> Result<Pdf, Failure> {
    // Only the empty password is tried, so a document locked with a password
    // is refused; nothing ever asks for one.
    let pdf = Pdf::new(Arc::new(Bytes(request))).map_err(|_| Failure::Document)?;
    count(&pdf)?;
    Ok(pdf)
}

/// The document's page count, 1 to [`MAX_PAGES`].
fn count(pdf: &Pdf) -> Result<u32, Failure> {
    u32::try_from(pdf.pages().len())
        .ok()
        .filter(|count| (1..=MAX_PAGES).contains(count))
        .ok_or(Failure::Document)
}

/// Every page's size as it is shown. A page whose size isn't a positive,
/// finite number of points fails the whole document: without it the app
/// can't lay out the pages around it.
pub(crate) fn measure(pdf: &Pdf) -> Result<Measure, Failure> {
    let pages = pdf
        .pages()
        .iter()
        .map(|page| {
            let (width, height) = page.render_dimensions();
            PageSize::new(width, height, rotation(page)).map_err(|_| Failure::Document)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Measure::new(pages).map_err(|_| Failure::Document)
}

/// How far the page is turned, as the wire names it.
fn rotation(page: &Page<'_>) -> Rotation {
    match page.rotation() {
        Turn::None => Rotation::None,
        Turn::Horizontal => Rotation::Clockwise90,
        Turn::Flipped => Rotation::Clockwise180,
        Turn::FlippedHorizontal => Rotation::Clockwise270,
    }
}

/// Page `number` (from zero) drawn `wanted` pixels wide, or smaller where
/// that would pass the image limits, on white paper.
pub(crate) fn render(pdf: &Pdf, number: u32, wanted: u32) -> Result<Render, Failure> {
    let count = count(pdf)?;
    let page = usize::try_from(number)
        .ok()
        .and_then(|index| pdf.pages().get(index))
        .ok_or(Failure::Page)?;
    let (page_width, page_height) = page.render_dimensions();
    let size = raster::fit(page_width, page_height, wanted).ok_or(Failure::Page)?;
    let rgba = draw(page, (page_width, page_height), size)?;
    Render::new(count, number, size.width, size.height, rgba).map_err(|_| Failure::Page)
}

/// Draws `page`, `points` in size as shown, to fill an image `size` large.
fn draw(page: &Page<'_>, points: (f32, f32), size: Raster) -> Result<Vec<u8>, Failure> {
    let width = u16::try_from(size.width).map_err(|_| Failure::Page)?;
    let height = u16::try_from(size.height).map_err(|_| Failure::Page)?;
    let bytes = usize::from(width)
        .checked_mul(usize::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(Failure::Page)?;
    // The page's own transform turns it upright and moves its crop box to
    // the origin; the scale then stretches it to the image's whole pixels.
    // The two scales differ by under a pixel's worth across the page, from
    // rounding the height, and spare the image a part-covered last row.
    let scale = Affine::scale_non_uniform(
        f64::from(size.width) / f64::from(points.0),
        f64::from(size.height) / f64::from(points.1),
    );
    let transform = scale * page.initial_transform(true).to_kurbo();
    let mut context = RenderContext::new(width, height);
    hayro::render_into(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &mut context,
        transform,
    );
    context.flush();
    let mut rgba = vec![0; bytes];
    let target = PixmapMut::new(width, height, &mut rgba).ok_or(Failure::Page)?;
    context.render_with(
        target,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..RasterizerSettings::default()
        },
    );
    on_paper(&mut rgba);
    Ok(rgba)
}

/// Makes every pixel fully opaque by laying it on white paper. The page is
/// drawn over white, so a pixel is short of opaque only where the
/// rasterizer's rounding left its alpha a step low; the pixels are
/// premultiplied, so the white under such a pixel adds the missing alpha
/// to each colour.
fn on_paper(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let missing = u8::MAX - pixel[3];
        if missing != 0 {
            for channel in &mut pixel[..3] {
                *channel = channel.saturating_add(missing);
            }
            pixel[3] = u8::MAX;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_short_of_opaque_is_laid_on_white() {
        // Premultiplied: half-transparent black, half-transparent red, opaque blue.
        let mut rgba = [0, 0, 0, 128, 128, 0, 0, 128, 0, 0, 255, 255];
        on_paper(&mut rgba);
        assert_eq!(
            rgba,
            [127, 127, 127, 255, 255, 127, 127, 255, 0, 0, 255, 255]
        );
    }
}
