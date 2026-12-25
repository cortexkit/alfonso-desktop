//! Files the person attaches to a message: picked from the computer or, for
//! an image, pasted. Session details set the bounds for running chats; new
//! chats use model catalog facts. The ask dialog uses fixed defaults. Images
//! are sent as PNG or JPEG, whichever keeps them smaller without losing edges.

use std::sync::Arc;

use crate::wire::catalog::AttachmentLimits;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, codecs::jpeg::JpegEncoder};

mod system;

/// The default file count, also used by the ask dialog without a model.
pub const MAX_FILES: usize = 4;

/// The most bytes a file may have as picked or pasted: 20 MiB.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;

/// The most bytes a photo may have as picked or pasted, before it is scaled
/// and encoded for sending. A screenshot of a large screen is often over the
/// size a sent image may have and well under it once encoded, so a photo is
/// held to the sending limit only after it is prepared.
pub const MAX_PHOTO_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

/// The longest edge an image is sent at, in pixels.
pub const MAX_EDGE: u32 = 4096;

/// Bounds applied before files join the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub images: usize,
    pub other_files: usize,
    pub image_bytes: u64,
    pub document_bytes: u64,
    /// Combined bytes of non-image file parts, when a limit is known.
    pub document_bytes_per_request: Option<u64>,
    pub image_long_edge_px: u32,
}

/// Missing model facts keep conservative per-kind defaults. Image facts
/// govern images; other files stay at four because the catalog gives no
/// document count (pages are not files).
pub fn bounds(limits: Option<AttachmentLimits>) -> Bounds {
    let limits = limits.unwrap_or_default();
    Bounds {
        images: limits
            .images_per_request
            .map_or(MAX_FILES, |n| usize::try_from(n).unwrap_or(usize::MAX)),
        other_files: MAX_FILES,
        image_bytes: limits.image_bytes.unwrap_or(MAX_BYTES as u64),
        document_bytes: limits.document_bytes.unwrap_or(MAX_BYTES as u64),
        document_bytes_per_request: limits.document_bytes_per_request,
        image_long_edge_px: limits
            .image_long_edge_px
            .map_or(MAX_EDGE, |n| u32::try_from(n).unwrap_or(u32::MAX)),
    }
}

/// Occipital combines catalog and runner bounds, so its answer is authoritative
/// for hosted chats. Its image and other-file counts are separate, with no
/// additional total ceiling. Older servers omit the answer and use defaults.
pub fn occipital_bounds(limits: Option<crate::wire::transcript::AttachmentLimits>) -> Bounds {
    let Some(limits) = limits else {
        return bounds(None);
    };
    let mut bounds = bounds(Some(AttachmentLimits {
        images_per_request: Some(limits.max_images),
        image_bytes: limits.image_bytes,
        image_long_edge_px: limits.image_long_edge_px,
        document_bytes: None,
        document_bytes_per_request: limits.files_bytes,
    }));
    bounds.other_files = usize::try_from(limits.max_files).unwrap_or(usize::MAX);
    bounds
}

/// The chat host's answer settles the combined file budget, including when
/// it reports no known limit. Until then the model catalog can supply it.
pub fn document_budget(
    limits: Option<crate::wire::transcript::AttachmentLimits>,
    catalog: Option<AttachmentLimits>,
) -> Option<u64> {
    match limits {
        Some(limits) => limits.files_bytes,
        None => catalog.and_then(|limits| limits.document_bytes_per_request),
    }
}

/// The same reason is shown when adding a file or when the host refuses a send.
pub fn document_budget_note(limit: u64, model: &str) -> String {
    let size = crate::model::bytes(limit);
    format!(
        "These files are more than {model} can take in one message ({size} together). Send them in separate messages."
    )
}

impl Bounds {
    /// The byte bound for an image or any other file, including PDFs.
    /// The most bytes a file of type `mime` may have as picked, before it
    /// is prepared: for a photo this app encodes again, the source limit,
    /// since only the encoded copy is sent.
    pub fn source_bytes_for(&self, mime: &str) -> u64 {
        if prepared(mime) {
            MAX_PHOTO_SOURCE_BYTES.max(self.image_bytes)
        } else {
            self.bytes_for(mime)
        }
    }

    pub fn bytes_for(&self, mime: &str) -> u64 {
        if mime.starts_with("image/") {
            self.image_bytes
        } else {
            self.document_bytes
        }
    }
}

/// The JPEG quality an image is encoded at, from 0 to 100.
const JPEG_QUALITY: u8 = 80;

/// A PNG is kept over the JPEG when it is at most this many times the
/// JPEG's size: screenshots and diagrams compress well as PNG and keep their
/// sharp edges, while photos are far smaller as JPEG.
const PNG_KEPT_UP_TO: f64 = 1.5;

/// A file staged in the composer, ready to send.
#[derive(Clone, Debug, PartialEq)]
pub struct Staged {
    /// Its name, as the agent sees it.
    pub name: String,
    /// Its media type.
    pub mime: String,
    /// Its bytes as they are sent.
    pub bytes: Arc<[u8]>,
}

impl Staged {
    /// An image's size in pixels, read from its header; none for a file
    /// that isn't an image this app can read.
    pub fn pixels(&self) -> Option<(u32, u32)> {
        pixel_size(&self.bytes)
    }

    fn new(name: String, mime: &str, bytes: Vec<u8>) -> Self {
        Self {
            name,
            mime: mime.to_string(),
            bytes: bytes.into(),
        }
    }
}

/// The largest side, in pixels, of a picture the app shows at all, scaled
/// down to its frame.
pub const LARGEST_SIDE: u32 = 65_536;
/// The most pixels such a picture may have.
pub const MOST_PIXELS: u64 = 1 << 30;

/// An image's size in pixels as drawn upright, read from its header without
/// decoding it; none for bytes that aren't an image this app can read.
pub fn pixel_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (width, height) = decoder.dimensions();
    Some(
        match decoder.orientation().unwrap_or(Orientation::NoTransforms) {
            Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH => (height, width),
            _ => (width, height),
        },
    )
}

/// Image `bytes` decoded and turned upright as their EXIF orientation says. A
/// phone held upright stores a photo turned on its side with an orientation
/// that every viewer applies, so a copy sent or drawn here must apply it too.
/// An orientation that can't be read leaves the image as stored.
pub fn decode_upright(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Whether a file of type `mime` is a photo this app scales and encodes
/// again before sending: one the `image` crate reads, or one only the
/// system's reader does.
fn prepared(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/tiff" | "image/bmp"
    ) || system::needs_system(mime)
}

/// The kinds of file `types` names, in words: "images and PDFs".
pub fn kinds(types: &[String]) -> String {
    let mut words: Vec<String> = Vec::new();
    for mime in types {
        let word = match mime.as_str() {
            m if m.starts_with("image/") => "images".to_string(),
            "application/pdf" => "PDFs".to_string(),
            m if m.starts_with("text/") => "text files".to_string(),
            other => other.to_string(),
        };
        if !words.contains(&word) {
            words.push(word);
        }
    }
    match words.as_slice() {
        [] => "no files".to_string(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The media type for a file `name`, from its extension.
pub fn mime_of(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "tif" | "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Stages a file picked or pasted as `name` with `bytes`: an image is scaled
/// and encoded as [`prepare_image`] does, anything else is kept as it is.
/// A file over the size it may have is refused with the reason, in words: a
/// photo once encoded, anything else as it is.
pub fn stage(name: &str, bytes: Vec<u8>) -> Result<Staged, String> {
    stage_with_bounds(name, bytes, bounds(None))
}

/// Stages a composer file using the current model's byte and image bounds.
pub fn stage_with_bounds(name: &str, bytes: Vec<u8>, bounds: Bounds) -> Result<Staged, String> {
    let mime = mime_of(name);
    let over = |size: u64, max: u64| {
        format!(
            "{name} is {}, over the {} a file may have.",
            crate::model::bytes(size),
            crate::model::bytes(max)
        )
    };
    let source_max = bounds.source_bytes_for(mime);
    if bytes.len() as u64 > source_max {
        return Err(over(bytes.len() as u64, source_max));
    }
    let edge = bounds.image_long_edge_px;
    let decoded = if system::needs_system(mime) {
        // Only the system reads these, so one it can't read can't be sent
        // as a photo at all; it says what would read it.
        Some(
            system::decode(&bytes, mime, edge)
                .map_err(|why| format!("{name} couldn’t be attached. {why}"))?,
        )
    } else if prepared(mime) {
        decode_upright(&bytes).ok()
    } else {
        None
    };
    let prepared = match decoded {
        Some(decoded) => Some(
            encode_within(&decoded, edge, bounds.image_bytes)
                .ok_or_else(|| format!("{name} is too large to send, even made smaller."))?,
        ),
        None => None,
    };
    let (name, mime, bytes) = match prepared {
        Some((bytes, mime)) => (renamed(name, mime), mime, bytes),
        None => (name.to_string(), mime, bytes),
    };
    let max = bounds.bytes_for(mime);
    if bytes.len() as u64 > max {
        return Err(over(bytes.len() as u64, max));
    }
    Ok(Staged::new(name, mime, bytes))
}

/// `name` with the extension of the type it was encoded as.
fn renamed(name: &str, mime: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let extension = if mime == "image/png" { "png" } else { "jpg" };
    format!("{stem}.{extension}")
}

/// An image's bytes as they are sent: scaled so the longest edge is at most
/// [`MAX_EDGE`], then encoded as PNG if that is at most [`PNG_KEPT_UP_TO`]
/// times the JPEG, and as JPEG otherwise. Returns the bytes and their type.
pub fn prepare_image(bytes: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    prepare_image_with_edge(bytes, MAX_EDGE)
}

/// Scales and encodes an image with the catalog's longest-edge bound.
pub fn prepare_image_with_edge(
    bytes: &[u8],
    max_edge: u32,
) -> Result<(Vec<u8>, &'static str), String> {
    let decoded = decode_upright(bytes).map_err(|error| error.to_string())?;
    let (png, jpeg) = encodings(&scaled(&decoded, max_edge))?;
    Ok(pick(png, jpeg))
}

/// `decoded` with its longest edge at most `max_edge`.
fn scaled(decoded: &DynamicImage, max_edge: u32) -> DynamicImage {
    if decoded.width().max(decoded.height()) > max_edge {
        decoded.resize(max_edge, max_edge, image::imageops::FilterType::Lanczos3)
    } else {
        decoded.clone()
    }
}

fn encodings(image: &DynamicImage) -> Result<(Vec<u8>, Vec<u8>), String> {
    Ok((encode_png(image)?, encode_jpeg(image)?))
}

/// PNG when it is at most [`PNG_KEPT_UP_TO`] times the JPEG, so sharp edges
/// stay sharp; JPEG otherwise.
fn pick(png: Vec<u8>, jpeg: Vec<u8>) -> (Vec<u8>, &'static str) {
    if png.len() as f64 <= jpeg.len() as f64 * PNG_KEPT_UP_TO {
        (png, "image/png")
    } else {
        (jpeg, "image/jpeg")
    }
}

/// The smallest image a photo is made into to fit the size a sent image may
/// have, by its longest edge in pixels.
const SMALLEST_FIT: u32 = 512;

/// `decoded` as it is sent, within `max_bytes`: encoded as
/// [`prepare_image_with_edge`] does, then as JPEG if the PNG it chose is too
/// large, then a quarter smaller at a time until it fits. None when even
/// [`SMALLEST_FIT`] pixels across doesn't.
fn encode_within(
    decoded: &DynamicImage,
    max_edge: u32,
    max_bytes: u64,
) -> Option<(Vec<u8>, &'static str)> {
    let fits = |bytes: &Vec<u8>| bytes.len() as u64 <= max_bytes;
    let mut edge = max_edge;
    loop {
        let image = scaled(decoded, edge);
        let (png, jpeg) = encodings(&image).ok()?;
        let chosen = pick(png, jpeg.clone());
        if fits(&chosen.0) {
            return Some(chosen);
        }
        if fits(&jpeg) {
            return Some((jpeg, "image/jpeg"));
        }
        let longest = image.width().max(image.height());
        if longest <= SMALLEST_FIT {
            return None;
        }
        edge = (longest * 3 / 4).max(SMALLEST_FIT);
    }
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

/// JPEG has no transparency, so a transparent image is laid on white first.
fn encode_jpeg(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let rgb = if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
        for (out, pixel) in rgb.pixels_mut().zip(rgba.pixels()) {
            let alpha = pixel[3] as u16;
            let over_white = |c: u8| ((c as u16 * alpha + 255 * (255 - alpha)) / 255) as u8;
            *out = image::Rgb([
                over_white(pixel[0]),
                over_white(pixel[1]),
                over_white(pixel[2]),
            ]);
        }
        rgb
    } else {
        image.to_rgb8()
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|error| error.to_string())?;
    Ok(out)
}

/// A square thumbnail of image `bytes`, `side` pixels across, as PNG: the
/// middle of the image, cut to a square, then scaled. The composer's tray
/// draws a staged image as a small square tile; an image cut to the tile's
/// shape fills it exactly, so its rounded corners hold, where one scaled to
/// cover the tile would spill past its edges. None for bytes that aren't an
/// image this app reads.
pub fn square_thumbnail(bytes: &[u8], side: u32) -> Option<Vec<u8>> {
    let image = decode_upright(bytes).ok()?;
    let (w, h) = (image.width(), image.height());
    let edge = w.min(h).max(1);
    let square = image.crop_imm((w - edge) / 2, (h - edge) / 2, edge, edge);
    let scaled = if edge > side {
        square.thumbnail(side, side)
    } else {
        square
    };
    encode_png(&scaled).ok()
}

/// A display copy fitting `width` by `height` pixels, preserving its aspect
/// ratio and never enlarging it. The original remains the upload and reader
/// source; the small transcript frame does not need its full decoded pixels.
pub fn display_thumbnail(bytes: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    display_thumbnail_with_size(bytes, width, height).map(|(png, _)| png)
}

/// Also gives the upright dimensions before the display copy was shrunk.
pub fn display_thumbnail_with_size(
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Option<(Vec<u8>, [u32; 2])> {
    let image = decode_upright(bytes).ok()?;
    let size = [image.width(), image.height()];
    let scaled = if image.width() > width || image.height() > height {
        image.thumbnail(width, height)
    } else {
        image
    };
    Some((encode_png(&scaled).ok()?, size))
}

/// A solid PNG for headless image-display tests, without a platform encoder.
#[cfg(feature = "test-support")]
pub fn sample_png(width: u32, height: u32) -> Vec<u8> {
    encode_png(&DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        width,
        height,
        image::Rgb([80, 120, 160]),
    )))
    .expect("encode sample PNG")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_limits_set_model_bounds_and_separate_other_files() {
        let limits = AttachmentLimits {
            images_per_request: Some(600),
            image_bytes: Some(7_500_000),
            image_long_edge_px: Some(3000),
            document_bytes: Some(50_000_000),
            document_bytes_per_request: Some(50_000_000),
        };
        let core = bounds(Some(limits));
        assert_eq!(
            core,
            Bounds {
                images: 600,
                other_files: 4,
                image_bytes: 7_500_000,
                document_bytes: 50_000_000,
                document_bytes_per_request: Some(50_000_000),
                image_long_edge_px: 3000,
            }
        );
        let hosted = occipital_bounds(Some(crate::wire::transcript::AttachmentLimits {
            max_images: 600,
            max_files: 4,
            image_bytes: Some(5_242_880),
            image_long_edge_px: Some(3000),
            files_bytes: None,
        }));
        assert_eq!(hosted.images, 600);
        assert_eq!(hosted.other_files, 4, "pages never stand for file counts");
        assert_eq!(hosted.bytes_for("image/png"), 5_242_880);
        assert_eq!(hosted.document_bytes_per_request, None);
        assert_eq!(core.bytes_for("application/pdf"), 50_000_000);
        assert_eq!(core.bytes_for("text/plain"), 50_000_000);
        assert_eq!(
            occipital_bounds(Some(crate::wire::transcript::AttachmentLimits {
                max_images: 12,
                max_files: 7,
                image_bytes: None,
                image_long_edge_px: None,
                files_bytes: None,
            }))
            .other_files,
            7,
            "use the session's count rather than a copied constant"
        );
    }

    #[test]
    fn attachments_prefer_the_session_answer_to_the_catalog_for_combined_files() {
        let catalog = Some(AttachmentLimits {
            document_bytes_per_request: Some(30),
            ..AttachmentLimits::default()
        });
        let host = crate::wire::transcript::AttachmentLimits {
            max_images: 2,
            max_files: 4,
            image_bytes: None,
            image_long_edge_px: None,
            files_bytes: Some(50),
        };
        for (answer, catalog, expected) in [
            (Some(host), catalog, Some(50)),
            (Some(host), None, Some(50)),
            (
                Some(crate::wire::transcript::AttachmentLimits {
                    files_bytes: None,
                    ..host
                }),
                catalog,
                None,
            ),
            (None, catalog, Some(30)),
            (None, None, None),
        ] {
            assert_eq!(document_budget(answer, catalog), expected);
        }
    }

    #[test]
    fn attachment_limits_keep_fixed_defaults_until_facts_are_known() {
        let unknown = bounds(None);
        assert_eq!(
            unknown,
            Bounds {
                images: 4,
                other_files: 4,
                image_bytes: 20 * 1024 * 1024,
                document_bytes: 20 * 1024 * 1024,
                document_bytes_per_request: None,
                image_long_edge_px: 4096,
            }
        );
        let absent = bounds(Some(AttachmentLimits::default()));
        assert_eq!(absent, unknown);
        assert_eq!(occipital_bounds(None), unknown);
    }

    #[test]
    fn attachment_limits_apply_bytes_and_longest_edge_when_staging() {
        let limits = bounds(Some(AttachmentLimits {
            image_bytes: Some(2000),
            document_bytes: Some(5),
            image_long_edge_px: Some(8),
            ..AttachmentLimits::default()
        }));
        assert!(stage_with_bounds("notes.pdf", vec![0; 6], limits).is_err());
        assert!(stage_with_bounds("notes.txt", vec![0; 6], limits).is_err());
        assert!(stage_with_bounds("shot.png", vec![0; 2001], limits).is_err());
        assert_eq!(
            &*stage_with_bounds("notes.pdf", b"hello".to_vec(), limits)
                .unwrap()
                .bytes,
            b"hello"
        );
        let staged = stage_with_bounds("shot.png", png(16, 8, |_, _| [1, 2, 3]), limits).unwrap();
        assert_eq!(staged.pixels(), Some((8, 4)));
    }

    #[test]
    fn a_tall_image_thumbnails_to_a_square_from_its_middle() {
        // Red top, green middle, blue bottom: the square comes from the middle.
        let tall = png(100, 900, |_, y| match y {
            0..300 => [255, 0, 0],
            300..600 => [0, 255, 0],
            _ => [0, 0, 255],
        });
        let thumb = image::load_from_memory(&square_thumbnail(&tall, 64).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (64, 64));
        let middle = thumb.to_rgb8().get_pixel(32, 32).0;
        assert!(
            middle[1] > 200 && middle[0] < 50 && middle[2] < 50,
            "{middle:?}"
        );
        // A small image keeps its own pixels, cut to a square.
        let small =
            image::load_from_memory(&square_thumbnail(&png(40, 20, |_, _| [9, 9, 9]), 64).unwrap())
                .unwrap();
        assert_eq!((small.width(), small.height()), (20, 20));
        assert!(square_thumbnail(b"not an image", 64).is_none());
    }

    fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb(pixel(x, y)));
        encode_png(&DynamicImage::ImageRgb8(image)).unwrap()
    }

    /// A photo over the size a sent image may have is taken when its
    /// encoded copy fits, as a large screenshot's does once scaled.
    #[test]
    fn a_photo_is_held_to_the_send_limit_once_encoded() {
        let limits = bounds(Some(AttachmentLimits {
            image_bytes: Some(3000),
            image_long_edge_px: Some(8),
            ..AttachmentLimits::default()
        }));
        let noisy = png(300, 300, |x, y| {
            [(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8]
        });
        assert!(noisy.len() > 3000, "the source is over the limit");
        let staged = stage_with_bounds("screen.png", noisy, limits).unwrap();
        assert!(staged.bytes.len() <= 3000);
        assert_eq!(staged.pixels(), Some((8, 8)));
        // One still too large at its longest edge is made smaller until it
        // fits, rather than refused.
        let tight = bounds(Some(AttachmentLimits {
            image_bytes: Some(300_000),
            ..AttachmentLimits::default()
        }));
        let photo = png(1600, 1200, |x, y| {
            [(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8]
        });
        let staged = stage_with_bounds("photo.png", photo, tight).unwrap();
        assert!(staged.bytes.len() <= 300_000, "{}", staged.bytes.len());
        let (w, h) = staged.pixels().unwrap();
        // Smaller, its shape kept to the pixel.
        assert!(
            w < 1600 && (i64::from(w) * 3 - i64::from(h) * 4).abs() <= 4,
            "{w}x{h}"
        );
    }

    /// A JPEG `width` by `height` pixels, red on its left half and blue on
    /// its right, whose EXIF says to turn it `orientation` (6: a quarter
    /// turn clockwise), as a phone held upright saves a photo.
    fn turned_jpeg(width: u32, height: u32, orientation: u8) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, _| {
            image::Rgb(if x < width / 2 {
                [230, 20, 20]
            } else {
                [20, 20, 230]
            })
        });
        let jpeg = encode_jpeg(&DynamicImage::ImageRgb8(image)).unwrap();
        // An APP1 segment holding a big-endian TIFF header and one IFD entry:
        // Orientation (0x0112), a SHORT, count 1.
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        exif.extend_from_slice(&[0, orientation, 0, 0, 0, 0, 0, 0]);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xff, 0xe1]);
        out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&exif);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    /// A photo saved on its side with an orientation is sent, thumbnailed
    /// and measured upright, as every viewer shows it.
    #[test]
    fn a_photo_stored_on_its_side_is_sent_upright() {
        let turned = turned_jpeg(40, 20, 6);
        assert_eq!(pixel_size(&turned), Some((20, 40)), "measured upright");
        let staged = stage("IMG_4460.jpeg", turned.clone()).unwrap();
        let sent = image::load_from_memory(&staged.bytes).unwrap().to_rgb8();
        assert_eq!(sent.dimensions(), (20, 40));
        // A quarter turn clockwise puts the left (red) half on top.
        let (top, bottom) = (sent.get_pixel(10, 5).0, sent.get_pixel(10, 35).0);
        assert!(top[0] > 150 && top[2] < 100, "top {top:?}");
        assert!(bottom[2] > 150 && bottom[0] < 100, "bottom {bottom:?}");
        let thumb =
            image::load_from_memory(&display_thumbnail(&turned, 100, 100).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (20, 40));
    }

    /// A HEIC photo, as a phone saves one, is read by the system and sent as
    /// PNG or JPEG. A system that can't read it says what to install.
    #[test]
    fn a_heic_photo_is_converted_or_says_what_reads_it() {
        let heic = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/photos/halves.heic"
        ))
        .unwrap();
        assert_eq!(mime_of("IMG_1.HEIC"), "image/heic");
        let staged = match stage("IMG_1.HEIC", heic) {
            Ok(staged) => staged,
            // macOS always reads HEIC; elsewhere the reader, or the decoder
            // it needs for this photo, may be missing, and then the refusal
            // names what to install.
            Err(why) if !cfg!(target_os = "macos") => {
                let names = if cfg!(windows) {
                    "HEVC Video Extensions"
                } else {
                    "libheif"
                };
                assert!(why.contains(names), "{why}");
                return;
            }
            Err(why) => panic!("macOS didn't read the HEIC photo: {why}"),
        };
        assert!(matches!(staged.mime.as_str(), "image/png" | "image/jpeg"));
        assert!(staged.name.starts_with("IMG_1.") && !staged.name.ends_with(".HEIC"));
        let sent = image::load_from_memory(&staged.bytes).unwrap().to_rgb8();
        assert_eq!(sent.dimensions(), (64, 32));
        let (left, right) = (sent.get_pixel(8, 16).0, sent.get_pixel(56, 16).0);
        assert!(left[0] > 150 && left[2] < 100, "left {left:?}");
        assert!(right[2] > 150 && right[0] < 100, "right {right:?}");
    }

    #[test]
    fn the_kinds_a_session_takes_read_as_words() {
        let types = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(
            kinds(&types(&["image/png", "image/jpeg", "application/pdf"])),
            "images and PDFs"
        );
        assert_eq!(kinds(&types(&["image/png"])), "images");
        assert_eq!(kinds(&[]), "no files");
    }

    #[test]
    fn a_large_image_is_scaled_to_its_longest_edge() {
        let (bytes, _) = prepare_image(&png(5000, 2500, |_, _| [200, 200, 200])).unwrap();
        let scaled = image::load_from_memory(&bytes).unwrap();
        assert_eq!((scaled.width(), scaled.height()), (MAX_EDGE, MAX_EDGE / 2));
    }

    #[test]
    fn a_flat_screenshot_stays_png_and_a_photo_becomes_jpeg() {
        // Flat colour, as a screenshot of a window, is far smaller as PNG.
        let flat = png(800, 600, |x, _| {
            if x < 400 {
                [255, 255, 255]
            } else {
                [30, 30, 30]
            }
        });
        assert_eq!(prepare_image(&flat).unwrap().1, "image/png");
        // Noise, as a photo's grain, is far smaller as JPEG.
        let photo = png(800, 600, |x, y| {
            let seed = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761);
            [(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8]
        });
        assert_eq!(prepare_image(&photo).unwrap().1, "image/jpeg");
    }

    #[test]
    fn a_file_over_the_limit_is_refused_and_others_keep_their_bytes() {
        let refused = stage("huge.bin", vec![0; MAX_BYTES + 1]).unwrap_err();
        assert!(refused.starts_with("huge.bin is "), "{refused}");
        let notes = stage("notes.txt", b"hello".to_vec()).unwrap();
        assert_eq!(
            (notes.mime.as_str(), &*notes.bytes),
            ("text/plain", &b"hello"[..])
        );
        let shot = stage("Screen Shot.png", png(10, 10, |_, _| [1, 2, 3])).unwrap();
        assert!(shot.mime.starts_with("image/") && shot.name.starts_with("Screen Shot."));
    }
}
