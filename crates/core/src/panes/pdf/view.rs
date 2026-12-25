//! Scrolling, zooming and paging through one preview of a document.
//!
//! Each window's preview of a document keeps its own `View`, so two views of
//! the same bytes keep their own places.

use super::{GUTTER, layout::Layout};
use std::ops::Range;

/// The zoom levels, as fractions of the width at which a page fills the
/// pane less its two gutters: steps of about 1.25× from 50% to 300%. The
/// power of 1.25 that would land at 51%, a step of only 2% from 50%, is left
/// out.
const ZOOMS: [f64; 9] = [0.5, 0.64, 0.8, 1., 1.25, 1.5625, 1.953125, 2.441_406_25, 3.];

/// The level at which a page fills the pane's width less its two gutters.
const FIT: usize = 3;

const G: f64 = GUTTER as f64;

/// Where one preview is in its document, and at what zoom.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    layout: Layout,
    /// Which of [`ZOOMS`] the pages are drawn at.
    zoom: usize,
    /// The pane's width and height, once it has been laid out.
    pane: Option<(f64, f64)>,
    /// How far the pages are panned left and scrolled up, in points.
    x: f64,
    y: f64,
    /// A page picked with the page keys or arrows. It stays the current page
    /// through zooming and resizing until the person scrolls or pans, even
    /// where the scroll range can't bring its top to the top.
    picked: Option<usize>,
    /// The most pages the pane can show at once at this zoom.
    most_in_sight: usize,
}

/// A point of the document held still through a zoom or resize: a page, a
/// fraction of the way down it, points past that where the point lies in a
/// gutter, and a fraction of the way across the page's width.
#[derive(Clone, Copy)]
struct Anchor {
    page: usize,
    down: f64,
    past: f64,
    across: f64,
}

impl View {
    /// A new preview starts at the top of the first page at fit width.
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            zoom: FIT,
            pane: None,
            x: 0.,
            y: 0.,
            picked: None,
            most_in_sight: 0,
        }
    }

    pub(super) fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn count(&self) -> usize {
        self.layout.count()
    }

    /// The current page, counted from zero: the page picked with the page
    /// keys or arrows since the last scroll, or else the one whose space
    /// holds the line just inside the top gutter.
    pub fn page(&self) -> usize {
        self.picked.unwrap_or_else(|| {
            if self.pane.is_some() {
                self.layout.holding(self.page_width(), self.y + G)
            } else {
                0
            }
        })
    }

    pub fn can_go_previous(&self) -> bool {
        self.page() > 0
    }

    pub fn can_go_next(&self) -> bool {
        self.page() + 1 < self.count()
    }

    /// Goes to the page before the current one (Previous page, Page Up).
    pub fn previous_page(&mut self) -> bool {
        let page = self.page();
        page > 0 && self.pick(page - 1, None)
    }

    /// Goes to the page after the current one (Next page, Page Down).
    pub fn next_page(&mut self) -> bool {
        let page = self.page();
        page + 1 < self.count() && self.pick(page + 1, None)
    }

    /// Goes to the start of the document (Home).
    pub fn home(&mut self) -> bool {
        self.pick(0, None)
    }

    /// Goes to the end of the document (End), the last page current.
    pub fn end(&mut self) -> bool {
        self.pick(self.count() - 1, Some(self.max_y()))
    }

    /// Picks `page` and scrolls to `y`, or else to where its top is just
    /// inside the gutter as far as the scroll range allows.
    fn pick(&mut self, page: usize, y: Option<f64>) -> bool {
        let y = y.unwrap_or_else(|| self.top_of(page));
        let changed = self.picked != Some(page) || y != self.y;
        self.picked = Some(page);
        self.y = y;
        changed
    }

    /// Moves the pages for a wheel, a trackpad, a drag or the line keys:
    /// `dx` points towards the page's right edge and `dy` towards the end of
    /// the document, each within its range. A move either way ends a pick, so
    /// the current page is again the one at the top; a scroll that can't move
    /// any further keeps it. Returns whether anything moved.
    pub fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        if !dx.is_finite() || !dy.is_finite() || self.pane.is_none() {
            return false;
        }
        let x = (self.x + f64::from(dx)).clamp(0., self.max_x());
        let y = (self.y + f64::from(dy)).clamp(0., self.max_y());
        let moved = (x, y) != (self.x, self.y);
        if moved {
            self.picked = None;
        }
        (self.x, self.y) = (x, y);
        moved
    }

    /// The zoom as a fraction of fit width.
    pub fn zoom(&self) -> f32 {
        ZOOMS[self.zoom] as f32
    }

    /// The zoom as the toolbar says it, such as "125%".
    pub fn zoom_label(&self) -> String {
        format!("{}%", (ZOOMS[self.zoom] * 100.).round())
    }

    pub fn can_zoom_in(&self) -> bool {
        self.zoom + 1 < ZOOMS.len()
    }

    pub fn can_zoom_out(&self) -> bool {
        self.zoom > 0
    }

    /// Whether pages fill the pane's width less its gutters.
    pub fn fits(&self) -> bool {
        self.zoom == FIT
    }

    pub fn zoom_in(&mut self) -> bool {
        self.zoom_to(self.zoom + 1)
    }

    pub fn zoom_out(&mut self) -> bool {
        self.zoom > 0 && self.zoom_to(self.zoom - 1)
    }

    /// Back to fit width.
    pub fn fit(&mut self) -> bool {
        self.zoom_to(FIT)
    }

    fn zoom_to(&mut self, zoom: usize) -> bool {
        if zoom >= ZOOMS.len() || zoom == self.zoom {
            return false;
        }
        self.relayout(|view| view.zoom = zoom);
        true
    }

    /// Takes the pane's measured size. A size that is negative or not a
    /// finite number is left out, keeping the last one. Returns whether the
    /// size changed.
    pub fn resize(&mut self, width: f32, height: f32) -> bool {
        let valid = |side: f32| side.is_finite() && side >= 0.;
        if !valid(width) || !valid(height) {
            return false;
        }
        let pane = Some((f64::from(width), f64::from(height)));
        if pane == self.pane {
            return false;
        }
        self.relayout(|view| view.pane = pane);
        true
    }

    /// The pages any part of which is in sight, first to last.
    pub fn in_sight(&self) -> Range<usize> {
        match self.pane {
            Some((_, h)) if self.page_width() > 0. => {
                self.layout.between(self.page_width(), self.y, h)
            }
            _ => 0..0,
        }
    }

    /// The most pages that can be in sight at once at this zoom and pane
    /// size, wherever the document is scrolled to.
    pub(super) fn most_in_sight(&self) -> usize {
        self.most_in_sight
    }

    /// Where `page` is drawn, as x, y, width and height from the pane's
    /// top-left corner.
    pub fn page_rect(&self, page: usize) -> Option<[f32; 4]> {
        self.pane?;
        if page >= self.count() {
            return None;
        }
        let width = self.page_width();
        let top = self.layout.top(page, width);
        let bottom = self.layout.bottom(page, width);
        Some([
            (self.left() - self.x) as f32,
            (top - self.y) as f32,
            width as f32,
            (bottom - top) as f32,
        ])
    }

    /// The width in pixels to ask the renderer for at `scale` pixels to the
    /// point, before any page's limits: it follows the zoom and the pane's
    /// width and nothing else, so scrolling never asks for pages again. None
    /// for a scale that is not a positive finite number, or a pane with no
    /// room for a page.
    pub fn desired_width(&self, scale: f32) -> Option<u32> {
        let width = self.page_width() * f64::from(scale);
        // Also false for a width that is not a number.
        if !(scale.is_finite() && scale > 0. && width > 0.) {
            return None;
        }
        Some((width.round() as u32).max(1))
    }

    /// The width every page is drawn at: the pane's less its two gutters, at
    /// this zoom.
    fn page_width(&self) -> f64 {
        self.pane
            .map_or(0., |(w, _)| (w - 2. * G).max(0.) * ZOOMS[self.zoom])
    }

    /// Where pages' left edges are: just inside the gutter, or centred in a
    /// pane wider than them and their gutters.
    fn left(&self) -> f64 {
        self.pane
            .map_or(G, |(w, _)| ((w - self.page_width()) / 2.).max(G))
    }

    fn max_x(&self) -> f64 {
        self.pane
            .map_or(0., |(w, _)| (self.page_width() + 2. * G - w).max(0.))
    }

    fn max_y(&self) -> f64 {
        self.pane.map_or(0., |(_, h)| {
            (self.layout.height(self.page_width()) - h).max(0.)
        })
    }

    /// Where the scroll shows `page`'s top just inside the gutter, before
    /// the scroll range limits it.
    fn wanted_top(&self, page: usize) -> f64 {
        self.layout.top(page, self.page_width()) - G
    }

    /// [`Self::wanted_top`] within the scroll range.
    fn top_of(&self, page: usize) -> f64 {
        self.wanted_top(page).clamp(0., self.max_y())
    }

    /// Whether `page` is in view scrolled to `y`: as much of it in sight as
    /// the pane can hold, so the whole page where it fits and the whole pane
    /// where it is taller.
    fn in_view(&self, page: usize, y: f64) -> bool {
        let h = self.pane.map_or(0., |(_, h)| h);
        let width = self.page_width();
        let (top, bottom) = (
            self.layout.top(page, width),
            self.layout.bottom(page, width),
        );
        let seen = bottom.min(y + h) - top.max(y);
        // A margin far below a pixel for the rounding in placing `y`.
        seen >= (bottom - top).min(h) - 1e-6
    }

    /// The point under the pane's centre.
    fn centre(&self) -> Option<Anchor> {
        let (w, h) = self.pane?;
        let width = self.page_width();
        let (x, y) = (self.x + w / 2., self.y + h / 2.);
        let page = self.layout.holding(width, y);
        let top = self.layout.top(page, width);
        let bottom = self.layout.bottom(page, width);
        let (down, past) = if y < top {
            (0., y - top)
        } else if y < bottom {
            ((y - top) / (bottom - top), 0.)
        } else {
            (1., y - bottom)
        };
        let across = if width > 0. {
            (x - self.left()) / width
        } else {
            0.5
        };
        Some(Anchor {
            page,
            down,
            past,
            across,
        })
    }

    /// The scroll, across and down, that brings `anchor` back under the
    /// pane's centre, within the scroll range.
    fn place(&self, anchor: Anchor) -> (f64, f64) {
        let (w, h) = self.pane.unwrap_or_default();
        let width = self.page_width();
        let top = self.layout.top(anchor.page, width);
        let bottom = self.layout.bottom(anchor.page, width);
        let y = top + anchor.down * (bottom - top) + anchor.past;
        let x = self.left() + anchor.across * width;
        (
            (x - w / 2.).clamp(0., self.max_x()),
            (y - h / 2.).clamp(0., self.max_y()),
        )
    }

    /// Applies a zoom or a new pane size, keeping the place in the document:
    ///
    /// - A picked page stays current. The point under the centre stays put
    ///   if that leaves the picked page in view (see [`Self::in_view`]);
    ///   otherwise the picked page's top goes just inside the gutter, as far
    ///   as the scroll range allows.
    /// - Otherwise, at the start, the first page's top stays in sight. A
    ///   pick whose top the scroll range couldn't reach outranks this.
    /// - Otherwise the point under the centre stays put.
    fn relayout(&mut self, change: impl FnOnce(&mut Self)) {
        let anchor = self.centre();
        let at_start = self.y <= 0.;
        let clamped = self
            .picked
            .is_some_and(|page| self.wanted_top(page) > self.max_y());
        change(self);
        self.most_in_sight = match self.pane {
            Some((_, h)) if self.page_width() > 0. => {
                self.layout.most_between(self.page_width(), h)
            }
            _ => 0,
        };
        let Some(anchor) = anchor else {
            // The first size: the top, or the page picked before it came.
            self.x = 0.;
            self.y = self.picked.map_or(0., |page| self.top_of(page));
            return;
        };
        let (x, y) = self.place(anchor);
        self.x = x;
        self.y = match self.picked {
            Some(page) if clamped || !at_start => {
                if self.in_view(page, y) {
                    y
                } else {
                    self.top_of(page)
                }
            }
            _ if at_start => 0.,
            _ => y,
        };
    }
}

#[cfg(test)]
mod tests;
