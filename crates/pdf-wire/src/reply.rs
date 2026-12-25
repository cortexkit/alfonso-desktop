//! What the renderer answers.

use crate::{
    HEADER_LEN, MAX_HEIGHT, MAX_PAGES, MAX_PIXELS, MAX_WIDTH, MEASURE, RENDER, REPLY_MARKER,
    WireError, expect_end, fill, header, read_header, take, take_u32, to_usize,
};
use std::{io, ops::RangeInclusive};

/// Bytes per page in a measure reply: width, height and rotation.
const PAGE_ENTRY: usize = 12;
/// Bytes after the header before a measure reply's pages: the count.
const MEASURE_FIELDS: usize = 4;
/// Bytes after the header before a render reply's pixels: count, page,
/// width and height.
const RENDER_FIELDS: usize = 16;

/// How far a page is turned clockwise when shown, as the document's
/// `/Rotate` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    /// Shown as drawn.
    #[default]
    None,
    /// A quarter turn: the drawing's left edge is shown at the top.
    Clockwise90,
    /// A half turn.
    Clockwise180,
    /// Three quarter turns: the drawing's right edge is shown at the top.
    Clockwise270,
}

impl Rotation {
    /// The rotation in degrees clockwise: 0, 90, 180 or 270.
    pub fn degrees(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 90,
            Self::Clockwise180 => 180,
            Self::Clockwise270 => 270,
        }
    }

    /// The rotation for `degrees`, which must be exactly 0, 90, 180 or 270.
    pub fn from_degrees(degrees: u32) -> Result<Self, WireError> {
        match degrees {
            0 => Ok(Self::None),
            90 => Ok(Self::Clockwise90),
            180 => Ok(Self::Clockwise180),
            270 => Ok(Self::Clockwise270),
            other => Err(WireError::Rotation(other)),
        }
    }
}

/// A page's size in points as it is shown: its crop box, turned by its
/// rotation, so a landscape page reads wider than tall whether it was drawn
/// that way or turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    width: f32,
    height: f32,
    rotation: Rotation,
}

impl PageSize {
    /// A page `width` × `height` points as shown, both positive and finite.
    pub fn new(width: f32, height: f32, rotation: Rotation) -> Result<Self, WireError> {
        if !(width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0) {
            return Err(WireError::Dimension);
        }
        Ok(Self {
            width,
            height,
            rotation,
        })
    }

    /// Width in points as shown.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Height in points as shown.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// How the page is turned; its width and height already include it.
    pub fn rotation(&self) -> Rotation {
        self.rotation
    }
}

/// The answer to a measure request: every page's size, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pages: Vec<PageSize>,
}

impl Measure {
    /// The answer for a document with these pages, 1 to [`MAX_PAGES`] of
    /// them.
    pub fn new(pages: Vec<PageSize>) -> Result<Self, WireError> {
        let count = u32::try_from(pages.len()).unwrap_or(u32::MAX);
        check_count(count)?;
        Ok(Self { pages })
    }

    /// The pages' sizes, first page first.
    pub fn pages(&self) -> &[PageSize] {
        &self.pages
    }

    /// The number of pages.
    pub fn count(&self) -> u32 {
        // `new` capped the count at MAX_PAGES.
        self.pages.len() as u32
    }

    fn encoded_len(count: u32) -> Option<u32> {
        count
            .checked_mul(PAGE_ENTRY as u32)?
            .checked_add((HEADER_LEN + MEASURE_FIELDS) as u32)
    }

    /// Writes the reply to `out`.
    pub fn write_to<W: io::Write + ?Sized>(&self, out: &mut W) -> io::Result<()> {
        out.write_all(&self.encode())
    }

    /// The reply as one buffer.
    pub fn encode(&self) -> Vec<u8> {
        let length = Self::encoded_len(self.count()).expect("MAX_PAGES entries fit in u32");
        let mut out = Vec::with_capacity(length as usize);
        out.extend_from_slice(&header(REPLY_MARKER, MEASURE, length));
        out.extend_from_slice(&self.count().to_le_bytes());
        for page in &self.pages {
            out.extend_from_slice(&page.width.to_le_bytes());
            out.extend_from_slice(&page.height.to_le_bytes());
            out.extend_from_slice(&page.rotation.degrees().to_le_bytes());
        }
        out
    }

    /// Reads one measure reply from `input` and checks that nothing follows
    /// it. The page list is allocated only once the count and length agree.
    pub fn read_from<R: io::Read + ?Sized>(input: &mut R) -> Result<Self, WireError> {
        let (operation, length) = read_header(input, REPLY_MARKER)?;
        if operation != MEASURE {
            return Err(WireError::Operation(operation));
        }
        let least = (HEADER_LEN + MEASURE_FIELDS + PAGE_ENTRY) as u32;
        let most = (HEADER_LEN + MEASURE_FIELDS) as u32 + PAGE_ENTRY as u32 * MAX_PAGES;
        if !(least..=most).contains(&length) {
            return Err(WireError::Length);
        }
        let count = take_u32(input)?;
        check_count(count)?;
        if Self::encoded_len(count) != Some(length) {
            return Err(WireError::Length);
        }
        let mut pages = Vec::with_capacity(to_usize(count)?);
        for _ in 0..count {
            let width = f32::from_le_bytes(take(input)?);
            let height = f32::from_le_bytes(take(input)?);
            let rotation = Rotation::from_degrees(take_u32(input)?)?;
            pages.push(PageSize::new(width, height, rotation)?);
        }
        expect_end(input)?;
        Ok(Self { pages })
    }
}

/// What a render reply must be to answer a particular request. The reader
/// checks it before allocating any pixel memory, so a reply larger than the
/// requester made room for is refused unread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderExpect {
    /// The page count the document's measure reply gave.
    pub count: u32,
    /// The page the request named, from zero.
    pub page: u32,
    /// The width the request named; the image must be exactly this wide.
    pub width: u32,
    /// The image heights the requester accepts, which allows for the
    /// renderer rounding the height to a whole pixel.
    pub heights: RangeInclusive<u32>,
}

/// The answer to a render request: one page as opaque RGBA pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Render {
    count: u32,
    page: u32,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Render {
    /// Page `page` (from zero) of a `count`-page document as a `width` ×
    /// `height` image within the pixel limits. `rgba` holds four bytes per
    /// pixel, row by row from the top, every alpha byte 255.
    pub fn new(
        count: u32,
        page: u32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<Self, WireError> {
        check_count(count)?;
        check_page(page, count)?;
        let bytes = pixel_bytes(width, height)?;
        if to_usize(bytes)? != rgba.len() {
            return Err(WireError::Raster { width, height });
        }
        check_opaque(&rgba)?;
        Ok(Self {
            count,
            page,
            width,
            height,
            rgba,
        })
    }

    /// The document's page count.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The page drawn, from zero.
    pub fn page(&self) -> u32 {
        self.page
    }

    /// The image's width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The image's height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels: four bytes each, row by row from the top.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The pixels, given up without a copy.
    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }

    /// Writes the reply to `out`, the pixels straight from where they are
    /// held.
    pub fn write_to<W: io::Write + ?Sized>(&self, out: &mut W) -> io::Result<()> {
        // `new` capped the image, so its length fits in u32.
        let length = (HEADER_LEN + RENDER_FIELDS + self.rgba.len()) as u32;
        out.write_all(&header(REPLY_MARKER, RENDER, length))?;
        for field in [self.count, self.page, self.width, self.height] {
            out.write_all(&field.to_le_bytes())?;
        }
        out.write_all(&self.rgba)
    }

    /// The reply as one buffer.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + RENDER_FIELDS + self.rgba.len());
        self.write_to(&mut out)
            .expect("writing to a Vec doesn't fail");
        out
    }

    /// Reads one render reply to the request `expect` describes and checks
    /// that nothing follows it. The pixels' room is allocated only after the
    /// header and fields match the request and the pixel limits.
    pub fn read_from<R: io::Read + ?Sized>(
        input: &mut R,
        expect: &RenderExpect,
    ) -> Result<Self, WireError> {
        let (operation, length) = read_header(input, REPLY_MARKER)?;
        if operation != RENDER {
            return Err(WireError::Operation(operation));
        }
        let fixed = (HEADER_LEN + RENDER_FIELDS) as u32;
        if !(fixed + 4..=fixed + 4 * MAX_PIXELS).contains(&length) {
            return Err(WireError::Length);
        }
        let count = take_u32(input)?;
        let page = take_u32(input)?;
        let width = take_u32(input)?;
        let height = take_u32(input)?;
        check_count(count)?;
        if count != expect.count {
            return Err(WireError::PageCount(count));
        }
        check_page(page, count)?;
        if page != expect.page {
            return Err(WireError::Page(page));
        }
        let bytes = pixel_bytes(width, height)?;
        if width != expect.width || !expect.heights.contains(&height) {
            return Err(WireError::Raster { width, height });
        }
        if bytes.checked_add(fixed) != Some(length) {
            return Err(WireError::Length);
        }
        let mut rgba = vec![0; to_usize(bytes)?];
        fill(input, &mut rgba)?;
        expect_end(input)?;
        check_opaque(&rgba)?;
        Ok(Self {
            count,
            page,
            width,
            height,
            rgba,
        })
    }
}

fn check_count(count: u32) -> Result<(), WireError> {
    if !(1..=MAX_PAGES).contains(&count) {
        return Err(WireError::PageCount(count));
    }
    Ok(())
}

fn check_page(page: u32, count: u32) -> Result<(), WireError> {
    if page >= count {
        return Err(WireError::Page(page));
    }
    Ok(())
}

/// The bytes a `width` × `height` image needs, if it is within the limits.
fn pixel_bytes(width: u32, height: u32) -> Result<u32, WireError> {
    let refused = WireError::Raster { width, height };
    if !(1..=MAX_WIDTH).contains(&width) || !(1..=MAX_HEIGHT).contains(&height) {
        return Err(refused);
    }
    width
        .checked_mul(height)
        .filter(|pixels| *pixels <= MAX_PIXELS)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(refused)
}

fn check_opaque(rgba: &[u8]) -> Result<(), WireError> {
    if rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != u8::MAX)
    {
        return Err(WireError::Transparent);
    }
    Ok(())
}
