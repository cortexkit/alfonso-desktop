//! The messages the app and its PDF renderer exchange.
//!
//! The renderer is a separate program, so a document that crashes or exhausts
//! the parser takes down only that program. The app writes one request to the
//! renderer's standard input and reads one reply from its standard output.
//! Both directions use this fixed binary layout, never text, so the app never
//! shows or acts on words the renderer wrote.
//!
//! Every message starts with a 12-byte header:
//!
//! | Bytes  | Field                                                        |
//! | ------ | ------------------------------------------------------------ |
//! | 0..4   | marker: `APWQ` on a request, `APWR` on a reply               |
//! | 4..6   | codec version, `u16`                                         |
//! | 6..8   | operation, `u16`: 1 measures the pages, 2 renders one page   |
//! | 8..12  | the whole message's length in bytes, header included, `u32`  |
//!
//! After the header:
//!
//! - A measure request carries the document's bytes.
//! - A render request carries the zero-based page number (`u32`), the pixel
//!   width wanted (`u32`), then the document's bytes.
//! - A measure reply carries the page count (`u32`), then for each page its
//!   width and height in points as the page is shown, after its crop box and
//!   rotation are applied (two `f32`), and its rotation in degrees clockwise
//!   (`u32`: 0, 90, 180 or 270).
//! - A render reply carries the page count, the page number, the pixel width
//!   and the pixel height (four `u32`), then width × height × 4 bytes of
//!   opaque RGBA, one byte per channel, row by row from the top.
//!
//! Every number is little-endian. A reader checks the header, then each fixed
//! field against the limits below, and only then allocates room for the rest,
//! so a wrong or hostile length can't make it allocate more than the limits
//! allow. It fails with a [`WireError`] that names what was wrong.

mod reply;
mod request;
#[cfg(any(test, feature = "test-support"))]
pub mod synthetic;

pub use reply::{Measure, PageSize, Render, RenderExpect, Rotation};
pub use request::{Job, Request};

use std::{fmt, io};

/// The codec version this build writes and reads.
pub const VERSION: u16 = 1;
/// The largest document a request may carry: 32 MiB.
pub const MAX_DOCUMENT_BYTES: usize = 32 << 20;
/// The most pages a document may have.
pub const MAX_PAGES: u32 = 5_000;
/// The widest page image, in pixels.
pub const MAX_WIDTH: u32 = 4_096;
/// The tallest page image, in pixels.
pub const MAX_HEIGHT: u32 = 6_144;
/// The most pixels in one page image.
pub const MAX_PIXELS: u32 = 12_000_000;

const HEADER_LEN: usize = 12;
const REQUEST_MARKER: [u8; 4] = *b"APWQ";
const REPLY_MARKER: [u8; 4] = *b"APWR";
const MEASURE: u16 = 1;
const RENDER: u16 = 2;

/// Why a message was refused. It names the fault and never carries text from
/// the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// The message doesn't start with this codec's marker for its direction.
    Marker,
    /// The message is in a codec version this build doesn't read.
    Version(u16),
    /// The operation is unknown, or isn't the one this reader expects.
    Operation(u16),
    /// The stated length is outside what the operation allows, or disagrees
    /// with the fields that follow it.
    Length,
    /// The data ended before the stated length.
    Short,
    /// More data followed the stated length.
    Trailing,
    /// The document to send is empty or larger than [`MAX_DOCUMENT_BYTES`].
    Document,
    /// A page count outside 1 to [`MAX_PAGES`], or not the count the request
    /// was answered for.
    PageCount(u32),
    /// A page number past the last page, or not the page requested.
    Page(u32),
    /// A page width or height that is zero, negative, infinite or not a
    /// number.
    Dimension,
    /// A rotation other than 0, 90, 180 or 270 degrees.
    Rotation(u32),
    /// A requested pixel width outside 1 to [`MAX_WIDTH`].
    Width(u32),
    /// A page image outside the pixel limits, not the size requested, or with
    /// a different number of bytes than its size needs.
    Raster { width: u32, height: u32 },
    /// A page image with a pixel that isn't fully opaque.
    Transparent,
    /// Reading the stream failed for a reason other than its end.
    Io(io::ErrorKind),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Marker => write!(f, "not a PDF renderer message"),
            Self::Version(v) => write!(f, "unknown codec version {v}"),
            Self::Operation(op) => write!(f, "unexpected operation {op}"),
            Self::Length => write!(f, "message length out of bounds"),
            Self::Short => write!(f, "message ended early"),
            Self::Trailing => write!(f, "data after the message"),
            Self::Document => write!(f, "document empty or too large"),
            Self::PageCount(n) => write!(f, "unexpected page count {n}"),
            Self::Page(p) => write!(f, "unexpected page number {p}"),
            Self::Dimension => write!(f, "page size not positive and finite"),
            Self::Rotation(r) => write!(f, "unexpected rotation {r}"),
            Self::Width(w) => write!(f, "requested width {w} out of bounds"),
            Self::Raster { width, height } => {
                write!(f, "unexpected page image size {width}x{height}")
            }
            Self::Transparent => write!(f, "page image not opaque"),
            Self::Io(kind) => write!(f, "read failed: {kind}"),
        }
    }
}

impl std::error::Error for WireError {}

/// Writes a header for a message of `length` bytes in all.
fn header(marker: [u8; 4], operation: u16, length: u32) -> [u8; HEADER_LEN] {
    let mut out = [0; HEADER_LEN];
    out[0..4].copy_from_slice(&marker);
    out[4..6].copy_from_slice(&VERSION.to_le_bytes());
    out[6..8].copy_from_slice(&operation.to_le_bytes());
    out[8..12].copy_from_slice(&length.to_le_bytes());
    out
}

/// Reads a header with `marker` and returns its operation and stated length.
/// The marker and version are checked first: a later version may lay out
/// the rest differently.
fn read_header<R: io::Read + ?Sized>(
    input: &mut R,
    marker: [u8; 4],
) -> Result<(u16, u32), WireError> {
    let mut bytes = [0; HEADER_LEN];
    fill(input, &mut bytes)?;
    if bytes[0..4] != marker {
        return Err(WireError::Marker);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != VERSION {
        return Err(WireError::Version(version));
    }
    let operation = u16::from_le_bytes([bytes[6], bytes[7]]);
    let length = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    Ok((operation, length))
}

/// Fills `buf` from `input`, calling an early end [`WireError::Short`].
fn fill<R: io::Read + ?Sized>(input: &mut R, buf: &mut [u8]) -> Result<(), WireError> {
    input.read_exact(buf).map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => WireError::Short,
        kind => WireError::Io(kind),
    })
}

/// Reads `N` little-endian bytes.
fn take<R: io::Read + ?Sized, const N: usize>(input: &mut R) -> Result<[u8; N], WireError> {
    let mut bytes = [0; N];
    fill(input, &mut bytes)?;
    Ok(bytes)
}

fn take_u32<R: io::Read + ?Sized>(input: &mut R) -> Result<u32, WireError> {
    take(input).map(u32::from_le_bytes)
}

/// Checks that the stream ends where the message does. On a pipe this waits
/// for the writer to close its end.
fn expect_end<R: io::Read + ?Sized>(input: &mut R) -> Result<(), WireError> {
    let mut extra = [0; 1];
    loop {
        match input.read(&mut extra) {
            Ok(0) => return Ok(()),
            Ok(_) => return Err(WireError::Trailing),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(WireError::Io(error.kind())),
        }
    }
}

/// A length read from the wire as a `usize`, refusing one that doesn't fit.
fn to_usize(value: u32) -> Result<usize, WireError> {
    usize::try_from(value).map_err(|_| WireError::Length)
}

#[cfg(test)]
mod tests;
