//! Runs the app's PDF renderer, the separate program `alfonso-desktop-pdf`,
//! for the app's PDF previews.
//!
//! The renderer answers one request per run: a document's page sizes, or
//! one page as pixels. This crate starts it, writes the request to its
//! standard input, reads the reply from its standard output in the layout
//! `alfonso-pdf-wire` defines, and checks the reply and the exit status
//! before the app sees anything. It never parses a PDF itself.
//!
//! The app keeps one [`Service`]. Each preview takes a [`Viewer`] from it
//! and states what it wants now with [`Viewer::demand`]; a new demand
//! replaces the last one, so work the preview no longer wants is cancelled
//! and its results are dropped. Finished work waits in the viewer until the
//! app collects it with [`Viewer::take`]; the viewer's wake function is
//! called when there is something to collect, and nothing here ever blocks
//! the caller on a child program.
//!
//! The service runs at most [`MAX_CHILDREN`] renderers at once across the
//! app. Page counts and pages a preview shows go before the one page it
//! reads ahead, and viewers take turns, so one slow or broken file can't
//! hold up another. Each run, from start to exit, has [`DEADLINE`]; a run
//! that passes it, or is cancelled, has its renderer killed and reaped
//! before its place is given to the next request.
//!
//! Before a page is asked for, its viewer sets aside room for the largest
//! reply it accepts: the expected height plus one row for the renderer's
//! rounding. That room counts against [`VIEWER_PIXELS`] until the app takes
//! the result or the request has ended, so a request that would pass the
//! limit waits until earlier ones let their room go.

mod launch;
mod schedule;
mod service;

pub use alfonso_pdf_wire::{
    MAX_DOCUMENT_BYTES, MAX_HEIGHT, MAX_PAGES, MAX_PIXELS, MAX_WIDTH, Measure, PageSize, Render,
    Rotation,
};
pub use service::{Service, Viewer};

use std::{fmt, ops::RangeInclusive, time::Duration};

/// The longest one run of the renderer may take, from starting it to its
/// exit, writing the request and reading the reply included.
pub const DEADLINE: Duration = Duration::from_secs(5);

/// The most renderers running at once across the app.
pub const MAX_CHILDREN: usize = 2;

/// The most pixels one viewer may have set aside at once for replies on
/// their way or waiting to be taken.
pub const VIEWER_PIXELS: u64 = 24_000_000;

/// One page image to ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// The page, counted from zero.
    pub page: u32,
    /// The image's width in pixels. The reply must be exactly this wide.
    pub width: u32,
    /// The height the image should have at this width. The renderer rounds
    /// to a whole pixel, so a reply one row shorter or taller is accepted.
    pub height: u32,
}

impl Page {
    /// The rows set aside for the reply: one more than expected, for the
    /// renderer's rounding, but no more than an image may have.
    pub fn rows(&self) -> u32 {
        self.height.saturating_add(1).min(MAX_HEIGHT)
    }

    /// The pixels set aside for the reply.
    pub fn reservation(&self) -> u64 {
        u64::from(self.width) * u64::from(self.rows())
    }

    /// The reply heights accepted: within a row of the expected height and
    /// within the image limits.
    pub(crate) fn heights(&self) -> RangeInclusive<u32> {
        self.height.saturating_sub(1).max(1)..=self.rows()
    }

    fn check(&self, count: u32) -> Result<(), Refused> {
        if self.page >= count {
            return Err(Refused::Page(self.page));
        }
        if !(1..=MAX_WIDTH).contains(&self.width) {
            return Err(Refused::Width(self.width));
        }
        if !(1..=MAX_HEIGHT).contains(&self.height) {
            return Err(Refused::Height(self.height));
        }
        if self.reservation() > u64::from(MAX_PIXELS) {
            return Err(Refused::Pixels {
                width: self.width,
                rows: self.rows(),
            });
        }
        Ok(())
    }
}

/// What a viewer wants from the renderer now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Demand {
    /// The document's page count and page sizes.
    Measure,
    /// Images of pages of a document with `count` pages: those in sight,
    /// the most needed first, and at most one page read ahead.
    Pages {
        count: u32,
        visible: Vec<Page>,
        ahead: Option<Page>,
    },
}

/// A request still held for a viewer: asked for and not yet taken or let
/// go. The rows stay set aside until the request ends, even once it has
/// been cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub page: u32,
    pub width: u32,
    pub rows: u32,
}

/// What came of a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The document's page sizes.
    Measured(Measure),
    /// A page image, checked against the request.
    Rendered(Render),
    /// The renderer couldn't read the document's pages: the file can't be
    /// shown.
    FileFailed,
    /// The renderer couldn't draw this page at this width: the page can't
    /// be shown.
    PageFailed { page: u32, width: u32 },
    /// The renderer is missing or wouldn't start, so this computer can't
    /// show PDF previews. It ends the viewer's work on the open document:
    /// it comes alone, in place of any results not yet taken; requests
    /// still running are stopped and give nothing; and later demands for
    /// the same document ask for nothing. Clearing the viewer or showing
    /// another document starts afresh.
    Unavailable,
}

/// Why a demand was refused. A refused demand changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The document is empty or larger than [`MAX_DOCUMENT_BYTES`].
    Document,
    /// A page count outside 1 to [`MAX_PAGES`].
    Count(u32),
    /// A page number past the document's last page.
    Page(u32),
    /// An image width outside 1 to [`MAX_WIDTH`].
    Width(u32),
    /// An expected height outside 1 to [`MAX_HEIGHT`].
    Height(u32),
    /// An image whose rows set aside would pass [`MAX_PIXELS`].
    Pixels { width: u32, rows: u32 },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document => write!(f, "document empty or too large"),
            Self::Count(count) => write!(f, "page count {count} out of bounds"),
            Self::Page(page) => write!(f, "page {page} past the last page"),
            Self::Width(width) => write!(f, "image width {width} out of bounds"),
            Self::Height(height) => write!(f, "image height {height} out of bounds"),
            Self::Pixels { width, rows } => {
                write!(f, "image {width}x{rows} over the pixel limit")
            }
        }
    }
}

impl std::error::Error for Refused {}
