//! What one open preview of a PDF shows as the renderer answers, and what it
//! asks the renderer for next, without a window or the renderer itself.
//!
//! A preview starts by asking for the document's page sizes ("Opening
//! PDF…"). If the renderer can't start at all, the preview says PDF
//! previews aren't available on this computer. If the page sizes can't be
//! read or laid out, the file can't be shown. Once the sizes are in, each
//! page that fails to draw is a failure of that page alone: the other pages
//! and the controls stay. A failed page is remembered by its number for as
//! long as this preview is open and never asked for again, whatever the
//! scroll, size or zoom; it shows its failure only while it is in sight. A
//! request that was cancelled, or a picture nobody wants any more, is not a
//! failure. Opening the document again makes a new preview, which starts
//! afresh.
//!
//! The front end keeps the pictures' pixels; this keeps which pictures it
//! holds and which it last asked for, and plans the next request with
//! [`raster::plan`].

use super::{
    Layout, PageSize, View,
    raster::{self, Raster, Target},
    toolbar,
};
use std::collections::BTreeSet;

/// Said while the preview reads the document's page sizes.
pub const OPENING: &str = "Opening PDF\u{2026}";

/// Said when the renderer is missing or won't start on this computer.
pub const UNAVAILABLE: &str = "PDF preview isn\u{2019}t available on this computer.";

/// Said in a page's own space when that page can't be drawn.
pub const PAGE_FAILED: &str = "This page couldn\u{2019}t be shown.";

/// The toolbar's controls, as a screen reader and a tooltip name them.
pub const PREVIOUS_PAGE: &str = "Previous page";
pub const NEXT_PAGE: &str = "Next page";
pub const ZOOM_OUT: &str = "Zoom out";
pub const ZOOM_IN: &str = "Zoom in";
pub const FIT_WIDTH: &str = "Fit width";

/// What the preview says when the file can't be shown: pointing to Open in…
/// where the reader offers it.
pub fn file_failed(open_in: bool) -> &'static str {
    if open_in {
        "This PDF couldn\u{2019}t be shown. Try Open in\u{2026}"
    } else {
        "This PDF couldn\u{2019}t be shown."
    }
}

/// What a screen reader calls the preview: where the reader offers Open in…,
/// also how to read the document's text.
pub fn label(open_in: bool) -> &'static str {
    if open_in {
        "PDF preview. Use Open in\u{2026} to read the text in another app."
    } else {
        "PDF preview."
    }
}

/// What a screen reader is told when the page or the zoom changes, such as
/// "Page 2 of 12, 125%".
pub fn announcement(view: &View) -> String {
    format!(
        "{}, {}",
        toolbar::page_label(view.page(), view.count()),
        view.zoom_label()
    )
}

/// Where the preview stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Waiting for the page sizes.
    Opening,
    /// Showing the pages.
    Open(View),
    /// The page sizes couldn't be read or laid out.
    FileFailed,
    /// The renderer is missing or wouldn't start.
    Unavailable,
}

/// What the renderer answered, as the preview needs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The document's oriented page sizes.
    Measured(Vec<PageSize>),
    /// The page sizes couldn't be read.
    FileFailed,
    /// A page couldn't be drawn at the width asked for.
    PageFailed(usize),
    /// A picture of a page arrived, `height` rows tall.
    Rendered {
        page: usize,
        width: u32,
        height: u32,
    },
    /// The renderer couldn't be started.
    Unavailable,
}

/// What to ask the renderer for, all at once: a new ask replaces the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The page sizes.
    Measure,
    /// Pictures of the pages in sight, the most needed first, and at most
    /// one of the page after them.
    Pages {
        count: usize,
        visible: Vec<Target>,
        ahead: Option<Target>,
    },
    /// Nothing more: let go of everything asked for.
    Nothing,
}

/// What the preview does next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Pages whose pictures to let go of.
    pub release: Vec<usize>,
    /// A new ask, when it differs from the last one sent.
    pub ask: Option<Ask>,
}

/// One open preview of one document.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    status: Status,
    /// Pages that failed to draw, by number, for as long as this preview
    /// is open.
    failed: BTreeSet<usize>,
    /// The pictures the front end holds.
    held: Vec<Raster>,
    /// What the last ask sent named.
    asked: Option<Ask>,
}

impl Default for Preview {
    fn default() -> Self {
        Self::new()
    }
}

impl Preview {
    /// A preview that has asked for nothing yet.
    pub fn new() -> Self {
        Self {
            status: Status::Opening,
            failed: BTreeSet::new(),
            held: Vec::new(),
            asked: None,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn view(&self) -> Option<&View> {
        match &self.status {
            Status::Open(view) => Some(view),
            _ => None,
        }
    }

    /// The view, to scroll, zoom or resize. A change to it is planned for
    /// at the next [`Self::next`].
    pub fn view_mut(&mut self) -> Option<&mut View> {
        match &mut self.status {
            Status::Open(view) => Some(view),
            _ => None,
        }
    }

    /// Whether `page` shows its failure: it failed and it is in sight. A
    /// page read ahead that failed says so only once it is scrolled to.
    pub fn shows_failure(&self, page: usize) -> bool {
        self.failed.contains(&page) && self.view().is_some_and(|v| v.in_sight().contains(&page))
    }

    /// Takes what the renderer answered. Returns whether the front end
    /// should keep the picture an [`Event::Rendered`] carries: a picture of
    /// a page no longer wanted, or one that arrives after the preview ended,
    /// is dropped and changes nothing.
    pub fn apply(&mut self, event: Event) -> bool {
        match event {
            Event::Unavailable => self.end(Status::Unavailable),
            Event::Measured(sizes) if self.status == Status::Opening => match Layout::new(sizes) {
                Ok(layout) => self.status = Status::Open(View::new(layout)),
                Err(_) => self.end(Status::FileFailed),
            },
            Event::FileFailed if self.status == Status::Opening => self.end(Status::FileFailed),
            Event::PageFailed(page) => {
                if self.view().is_some_and(|view| page < view.count()) {
                    self.failed.insert(page);
                    self.held.retain(|r| r.page != page);
                }
            }
            Event::Rendered {
                page,
                width,
                height,
            } => {
                if self.view().is_some_and(|view| wanted(view, page))
                    && !self.failed.contains(&page)
                {
                    self.held.retain(|r| r.page != page);
                    self.held.push(Raster {
                        page,
                        width,
                        rows: height,
                    });
                    return true;
                }
            }
            // Late: an answer for a stage the preview has passed, or for a
            // document that has already ended.
            Event::Measured(_) | Event::FileFailed => {}
        }
        false
    }

    /// Ends the preview: nothing more is shown or asked for.
    fn end(&mut self, status: Status) {
        self.status = status;
        self.failed.clear();
        self.held.clear();
    }

    /// Plans the next ask at `scale` pixels to the point, given the
    /// requests still `pending` with the renderer. Returns the pictures to
    /// let go of, and the ask to send when it differs from the last one.
    /// The ask counts as sent only once [`Self::sent`] says so, so an ask
    /// the renderer's client refused leaves the last one standing.
    pub fn next(&mut self, scale: f32, pending: &[Raster]) -> Step {
        let ask = match &self.status {
            Status::Opening => Ask::Measure,
            Status::FileFailed | Status::Unavailable => Ask::Nothing,
            Status::Open(view) => {
                let failed = &self.failed;
                let plan = raster::plan(view, scale, &self.held, pending, |page| {
                    failed.contains(&page)
                });
                self.held.retain(|r| !plan.release.contains(r));
                self.failed.extend(plan.unrenderable.iter().copied());
                let release = plan.release.iter().map(|r| r.page).collect();
                // Each ask replaces the whole of the last, so what is still on
                // its way and still wanted is named again with the new.
                let before = match &self.asked {
                    Some(Ask::Pages { visible, ahead, .. }) => {
                        visible.iter().chain(ahead).copied().collect()
                    }
                    _ => Vec::new(),
                };
                let mut wanted: Vec<Target> = before
                    .into_iter()
                    .filter(|t| {
                        let raster = Raster::from(*t);
                        pending
                            .iter()
                            .any(|p| p.page == t.page && p.width == t.width)
                            && !plan.cancel.contains(&raster)
                            && !self.failed.contains(&t.page)
                    })
                    .collect();
                for target in plan.requests {
                    if !wanted
                        .iter()
                        .any(|t| t.page == target.page && t.width == target.width)
                    {
                        wanted.push(target);
                    }
                }
                let sight = view.in_sight();
                wanted.sort_by_key(|t| (!sight.contains(&t.page), t.page));
                let ahead = wanted
                    .iter()
                    .position(|t| !sight.contains(&t.page))
                    .map(|at| wanted.remove(at));
                wanted.retain(|t| sight.contains(&t.page));
                let ask = Ask::Pages {
                    count: view.count(),
                    visible: wanted,
                    ahead,
                };
                return Step {
                    release,
                    ask: (self.asked.as_ref() != Some(&ask)).then_some(ask),
                };
            }
        };
        Step {
            release: Vec::new(),
            ask: (self.asked.as_ref() != Some(&ask)).then_some(ask),
        }
    }

    /// Notes that `ask` reached the renderer's client.
    pub fn sent(&mut self, ask: Ask) {
        self.asked = Some(ask);
    }

    /// The reader released its pictures and requests. Keep the layout,
    /// position and any failures, so only missing pictures are requested.
    pub fn hide(&mut self) {
        self.held.clear();
        self.asked = None;
    }
}

/// Whether `page` is one the preview holds a picture of: in sight, or the
/// one after those in sight.
fn wanted(view: &View, page: usize) -> bool {
    let sight = view.in_sight();
    sight.contains(&page) || (!sight.is_empty() && page == sight.end)
}

#[cfg(test)]
mod tests;
