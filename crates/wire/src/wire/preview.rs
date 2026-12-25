//! How large a file an opened preview may read, by the name and type the
//! readers show it under.

use super::artifacts;

/// A picture format the document reader recognizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    /// Portable Network Graphics.
    Png,
    /// JPEG (.jpg or .jpeg).
    Jpeg,
    /// WebP.
    Webp,
    /// GIF.
    Gif,
    /// Scalable Vector Graphics.
    Svg,
    /// Bitmap.
    Bmp,
    /// TIFF.
    Tiff,
    /// Windows icon.
    Ico,
    /// Netpbm image.
    Pnm,
}

impl ImageFormat {
    /// The format declared by the file's type, including common aliases.
    pub fn from_mime_type(mime: &str) -> Option<Self> {
        Some(match mime {
            "image/png" => Self::Png,
            "image/jpeg" | "image/jpg" => Self::Jpeg,
            "image/webp" => Self::Webp,
            "image/gif" => Self::Gif,
            "image/svg+xml" => Self::Svg,
            "image/bmp" => Self::Bmp,
            "image/tiff" | "image/tif" => Self::Tiff,
            "image/ico" => Self::Ico,
            "image/x-portable-anymap" => Self::Pnm,
            _ => return None,
        })
    }

    /// The picture's standard type, for the reader's image decoder.
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
            Self::Bmp => "image/bmp",
            Self::Tiff => "image/tiff",
            Self::Ico => "image/ico",
            Self::Pnm => "image/x-portable-anymap",
        }
    }
}

/// A declared PDF type fills in for a generic byte read, without changing
/// the MIME type held for file actions.
pub fn preview_mime<'a>(mime: Option<&'a str>, declared: Option<&'a str>) -> Option<&'a str> {
    let generic = mime
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if (generic.is_empty() || generic.eq_ignore_ascii_case("application/octet-stream"))
        && declared.is_some_and(|ty| artifacts::kind_for("file", ty, "") == artifacts::Kind::Pdf)
    {
        return declared;
    }
    mime
}

/// The byte limit for an opened preview. Use the same name and type as the
/// reader does, so a picture never takes the PDF limit.
pub fn preview_limit(name: &str, mime: Option<&str>, declared: Option<&str>) -> u64 {
    if is_pdf(name, preview_mime(mime, declared)) {
        alfonso_pdf_wire::MAX_DOCUMENT_BYTES as u64
    } else {
        artifacts::MAX_BYTES
    }
}

/// Whether a file named `name`, of type `mime` when known, reads as a PDF. A
/// picture never does, whatever else its name or type says.
fn is_pdf(name: &str, mime: Option<&str>) -> bool {
    let mime = mime
        .and_then(|mime| mime.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let named = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("pdf"));
    image_format(&mime, name).is_none() && (named || mime == "application/pdf")
}

/// The picture format given by the file's type or, failing that, its name.
pub fn image_format(mime: &str, name: &str) -> Option<ImageFormat> {
    ImageFormat::from_mime_type(mime).or_else(|| {
        let extension = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        let extension = if extension == "jpg" {
            "jpeg".to_string()
        } else {
            extension
        };
        matches!(
            extension.as_str(),
            "png" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "svg"
        )
        .then(|| {
            ImageFormat::from_mime_type(&format!(
                "image/{}",
                if extension == "svg" {
                    "svg+xml"
                } else {
                    &extension
                }
            ))
        })
        .flatten()
    })
}
