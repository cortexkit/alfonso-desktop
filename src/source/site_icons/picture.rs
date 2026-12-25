//! Turns a website's icon file into the small PNG the row draws:
//! [`PIXELS`] a side, the icon scaled to fit and centred on a clear
//! square. PNG, ICO and JPEG are read by the image library the app already
//! decodes photos with; SVG is drawn with the app's resvg, with no access
//! to files, fonts or pictures nested in the drawing. Run on a thread for
//! slow work, never the window's.

use std::io::Cursor;

use alfonso_core::site_icons::PIXELS;
use alfonso_core::site_icons::body::Format;
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage, imageops};

/// The largest picture inside an icon file that is decoded at all.
const LARGEST_SIDE: u32 = 2048;

/// The saved PNG for an icon file of `format`.
pub(crate) fn picture(format: Format, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let pixels = match format {
        Format::Svg => svg(bytes)?,
        Format::Png => raster(bytes, ImageFormat::Png)?,
        Format::Ico => raster(bytes, ImageFormat::Ico)?,
        Format::Jpeg => raster(bytes, ImageFormat::Jpeg)?,
    };
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(pixels)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(png)
}

fn raster(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage, String> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST_SIDE);
    limits.max_image_height = Some(LARGEST_SIDE);
    limits.max_alloc = Some(64 << 20);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| error.to_string())?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return Err("the icon has no pixels".into());
    }
    // Fit the longer side to the square, keeping the shape.
    let scale = PIXELS as f32 / width.max(height) as f32;
    let fitted = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, PIXELS);
    let (w, h) = (fitted(width), fitted(height));
    let scaled = imageops::resize(&decoded, w, h, imageops::FilterType::Lanczos3);
    let mut square = RgbaImage::new(PIXELS, PIXELS);
    imageops::overlay(
        &mut square,
        &scaled,
        i64::from((PIXELS - w) / 2),
        i64::from((PIXELS - h) / 2),
    );
    Ok(square)
}

fn svg(bytes: &[u8]) -> Result<RgbaImage, String> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options::default();
    // An icon draws from its own shapes alone: never a picture it names,
    // whether a file on this computer or one written into the drawing.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_data(bytes, &options).map_err(|error| error.to_string())?;
    let size = tree.size();
    let longer = size.width().max(size.height());
    if !(longer.is_finite() && longer > 0.) {
        return Err("the drawing has no size".into());
    }
    let scale = PIXELS as f32 / longer;
    let (w, h) = (size.width() * scale, size.height() * scale);
    let mut pixmap = tiny_skia::Pixmap::new(PIXELS, PIXELS).ok_or("no room to draw")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            (PIXELS as f32 - w) / 2.,
            (PIXELS as f32 - h) / 2.,
        ),
        &mut pixmap.as_mut(),
    );
    // The drawing's colours are premultiplied by their opacity; the PNG's
    // are not.
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let colour = pixel.demultiply();
            [colour.red(), colour.green(), colour.blue(), colour.alpha()]
        })
        .collect();
    RgbaImage::from_raw(PIXELS, PIXELS, pixels).ok_or_else(|| "the drawing was cut short".into())
}
