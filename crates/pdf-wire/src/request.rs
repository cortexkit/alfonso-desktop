//! What the app asks the renderer for.

use crate::{
    HEADER_LEN, MAX_DOCUMENT_BYTES, MAX_PAGES, MAX_WIDTH, MEASURE, RENDER, REQUEST_MARKER,
    WireError, expect_end, fill, header, read_header, take_u32, to_usize,
};
use std::{borrow::Cow, io};

/// Bytes after the header before a render request's document: the page
/// number and the width.
const RENDER_FIELDS: usize = 8;

/// What a request asks the renderer to do with its document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Count the pages and give each one's size and rotation.
    Measure,
    /// Draw one page at a pixel width.
    Render {
        /// The page, counted from zero.
        page: u32,
        /// The width of the image wanted, in pixels.
        width: u32,
    },
}

/// One request: a job and the document it is for. A request can only be
/// made within the limits, so writing one never produces a message the
/// renderer refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    job: Job,
    document: Cow<'a, [u8]>,
}

impl<'a> Request<'a> {
    /// Asks for `document`'s page count and page sizes. The document may be
    /// borrowed, so sending the app's shared copy costs no copy here.
    pub fn measure(document: impl Into<Cow<'a, [u8]>>) -> Result<Self, WireError> {
        Self::new(Job::Measure, document.into())
    }

    /// Asks for page `page` (from zero) of `document`, `width` pixels wide.
    pub fn render(
        document: impl Into<Cow<'a, [u8]>>,
        page: u32,
        width: u32,
    ) -> Result<Self, WireError> {
        Self::new(Job::Render { page, width }, document.into())
    }

    fn new(job: Job, document: Cow<'a, [u8]>) -> Result<Self, WireError> {
        if let Job::Render { page, width } = job {
            check_target(page, width)?;
        }
        if document.is_empty() || document.len() > MAX_DOCUMENT_BYTES {
            return Err(WireError::Document);
        }
        Ok(Self { job, document })
    }

    /// What the request asks for.
    pub fn job(&self) -> Job {
        self.job
    }

    /// The document the request carries.
    pub fn document(&self) -> &[u8] {
        &self.document
    }

    /// The request's length on the wire, header included.
    pub fn encoded_len(&self) -> usize {
        HEADER_LEN + self.fields() + self.document.len()
    }

    fn fields(&self) -> usize {
        match self.job {
            Job::Measure => 0,
            Job::Render { .. } => RENDER_FIELDS,
        }
    }

    /// Writes the request to `out`, the document straight from where it is
    /// held.
    pub fn write_to<W: io::Write + ?Sized>(&self, out: &mut W) -> io::Result<()> {
        // The constructors cap the document far below 4 GiB.
        let length = u32::try_from(self.encoded_len()).map_err(io::Error::other)?;
        let operation = match self.job {
            Job::Measure => MEASURE,
            Job::Render { .. } => RENDER,
        };
        out.write_all(&header(REQUEST_MARKER, operation, length))?;
        if let Job::Render { page, width } = self.job {
            out.write_all(&page.to_le_bytes())?;
            out.write_all(&width.to_le_bytes())?;
        }
        out.write_all(&self.document)
    }

    /// The request as one buffer.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.write_to(&mut out)
            .expect("writing to a Vec doesn't fail");
        out
    }

    /// Reads one request from `input` and checks that nothing follows it.
    /// The document's room is allocated only once the header and fields
    /// have passed their checks.
    pub fn read_from<R: io::Read + ?Sized>(input: &mut R) -> Result<Request<'static>, WireError> {
        let (operation, length) = read_header(input, REQUEST_MARKER)?;
        let fields = match operation {
            MEASURE => 0,
            RENDER => RENDER_FIELDS,
            other => return Err(WireError::Operation(other)),
        };
        let document_len = to_usize(length)?
            .checked_sub(HEADER_LEN + fields)
            .filter(|len| (1..=MAX_DOCUMENT_BYTES).contains(len))
            .ok_or(WireError::Length)?;
        let job = if operation == RENDER {
            let page = take_u32(input)?;
            let width = take_u32(input)?;
            check_target(page, width)?;
            Job::Render { page, width }
        } else {
            Job::Measure
        };
        let mut document = vec![0; document_len];
        fill(input, &mut document)?;
        expect_end(input)?;
        Ok(Request {
            job,
            document: Cow::Owned(document),
        })
    }
}

fn check_target(page: u32, width: u32) -> Result<(), WireError> {
    if page >= MAX_PAGES {
        return Err(WireError::Page(page));
    }
    if !(1..=MAX_WIDTH).contains(&width) {
        return Err(WireError::Width(width));
    }
    Ok(())
}
