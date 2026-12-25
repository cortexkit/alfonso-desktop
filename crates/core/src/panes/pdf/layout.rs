//! Where each page of a document sits, at any page width.
//!
//! Positions come from a running total of the pages' heights at a width of
//! one point, worked out once when the document's page sizes arrive: the
//! top of any page at any width is then one multiplication, and the pages in
//! sight are found by binary search, so a 5,000-page document costs no more
//! to scroll than a short one.

use super::{GUTTER, MAX_PAGES, PageSize};
use std::ops::Range;

/// The most the pages' heights at a width of one point may add up to. Past
/// it, positions in the document at a wide zoom would be too large for a
/// 64-bit float to tell apart to a fraction of a point, so such a document
/// is not previewed. A 5,000-page document of US Letter pages adds up to
/// about 6,500.
const MAX_DEPTH: f64 = 1e7;

const G: f64 = GUTTER as f64;

/// The pages of one document laid out top to bottom, each at the same width
/// and its own height, with [`GUTTER`] around and between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    sizes: Vec<PageSize>,
    /// `depth[i]` is the height of the pages before page `i` at a width of
    /// one point. It has one entry more than there are pages, the last the
    /// whole document's.
    depth: Vec<f64>,
}

/// Why a document's page sizes can't be laid out. The preview shows the
/// file as one it can't show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// No pages, or more than [`MAX_PAGES`].
    Count,
    /// A page whose width or height is not a positive finite number.
    Size,
    /// Pages too tall together for positions in them to be told apart.
    Depth,
}

impl Layout {
    /// Lays out pages of these oriented sizes, first page first.
    pub fn new(sizes: Vec<PageSize>) -> Result<Self, Unsupported> {
        if sizes.is_empty() || sizes.len() > MAX_PAGES {
            return Err(Unsupported::Count);
        }
        let mut depth = Vec::with_capacity(sizes.len() + 1);
        let mut total = 0.;
        depth.push(total);
        for size in &sizes {
            total += size.aspect().ok_or(Unsupported::Size)?;
            if !(total.is_finite() && total <= MAX_DEPTH) {
                return Err(Unsupported::Depth);
            }
            depth.push(total);
        }
        Ok(Self { sizes, depth })
    }

    pub fn count(&self) -> usize {
        self.sizes.len()
    }

    /// The oriented size of `page`, counted from zero.
    pub fn size(&self, page: usize) -> Option<PageSize> {
        self.sizes.get(page).copied()
    }

    /// The top of `page` when pages are `width` points wide.
    pub(super) fn top(&self, page: usize, width: f64) -> f64 {
        G * (page + 1) as f64 + width * self.depth[page]
    }

    /// The bottom of `page` when pages are `width` points wide.
    pub(super) fn bottom(&self, page: usize, width: f64) -> f64 {
        G * (page + 1) as f64 + width * self.depth[page + 1]
    }

    /// The whole document's height, gutters included, when pages are
    /// `width` points wide.
    pub(super) fn height(&self, width: f64) -> f64 {
        self.bottom(self.count() - 1, width) + G
    }

    /// The pages any part of which lies below `y` and above `y + h`.
    pub(super) fn between(&self, width: f64, y: f64, h: f64) -> Range<usize> {
        if h.is_nan() || h <= 0. {
            return 0..0;
        }
        let first = self.prefix(|page| self.bottom(page, width) <= y);
        let end = self.prefix(|page| self.top(page, width) < y + h);
        first..end.max(first)
    }

    /// The page whose space holds the line `y` points down the document. A
    /// page's space starts at the bottom of the page before it, so the gap
    /// above a page counts as that page's; below the last page is the last
    /// page's.
    pub(super) fn holding(&self, width: f64, y: f64) -> usize {
        self.prefix(|page| self.bottom(page, width) <= y)
            .min(self.count() - 1)
    }

    /// The most pages that can be in sight at once in a frame `h` points
    /// tall, wherever it is scrolled to.
    pub(super) fn most_between(&self, width: f64, h: f64) -> usize {
        if h.is_nan() || h <= 0. {
            return 0;
        }
        // For each first page, the frame that shows the last sliver of it
        // reaches as far down as it can; the pages whose top it reaches are
        // in sight with it. That reach only grows from one first page to the
        // next, so one pass finds every page's.
        let mut most = 0;
        let mut last = 0;
        for first in 0..self.count() {
            let reach = self.bottom(first, width) + h;
            last = last.max(first);
            while last + 1 < self.count() && self.top(last + 1, width) < reach {
                last += 1;
            }
            most = most.max(last - first + 1);
        }
        most
    }

    /// How many pages from the first satisfy `holds`, which holds for every
    /// page before the first it fails for.
    fn prefix(&self, holds: impl Fn(usize) -> bool) -> usize {
        let (mut low, mut high) = (0, self.count());
        while low < high {
            let middle = low + (high - low) / 2;
            if holds(middle) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(sizes: &[(f32, f32)]) -> Result<Layout, Unsupported> {
        Layout::new(sizes.iter().map(|&(w, h)| PageSize::new(w, h)).collect())
    }

    #[test]
    fn each_page_takes_its_own_height_at_the_shared_width() {
        // Portrait, landscape, then a square page, all 100 points wide.
        let pages = layout(&[(100., 200.), (300., 150.), (50., 50.)]).unwrap();
        let tops: Vec<_> = (0..3).map(|p| pages.top(p, 100.)).collect();
        let bottoms: Vec<_> = (0..3).map(|p| pages.bottom(p, 100.)).collect();
        assert_eq!(tops, [12., 224., 286.]);
        assert_eq!(bottoms, [212., 274., 386.]);
        assert_eq!(pages.height(100.), 398.);
    }

    #[test]
    fn pages_in_sight_are_those_with_any_part_inside_the_frame() {
        // 100-point pages with 12-point gaps: page p spans 12 + 112p to 112 + 112p.
        let pages = layout(&[(100., 100.); 8]).unwrap();
        assert_eq!(pages.between(100., 0., 600.), 0..6);
        // A frame ending exactly at a page's top leaves it out, and one
        // starting exactly at a page's bottom leaves that page out.
        assert_eq!(pages.between(100., 0., 572.), 0..5);
        assert_eq!(pages.between(100., 0., 572.5), 0..6);
        assert_eq!(pages.between(100., 112., 100.), 1..2);
        assert_eq!(pages.between(100., 111.5, 100.), 0..2);
        // A frame wholly inside a gap shows no page.
        assert_eq!(pages.between(100., 113., 10.), 1..1);
        assert_eq!(pages.between(100., 0., 0.), 0..0);
        assert_eq!(pages.between(100., 5_000., 600.), 8..8);
    }

    #[test]
    fn the_gap_above_a_page_belongs_to_that_page() {
        let pages = layout(&[(100., 100.); 3]).unwrap();
        assert_eq!(pages.holding(100., 0.), 0);
        assert_eq!(pages.holding(100., 111.9), 0);
        assert_eq!(pages.holding(100., 112.), 1);
        assert_eq!(pages.holding(100., 123.9), 1);
        assert_eq!(pages.holding(100., 335.), 2);
        assert_eq!(pages.holding(100., 9_999.), 2);
    }

    #[test]
    fn the_most_pages_in_sight_counts_a_sliver_at_each_end() {
        let pages = layout(&[(100., 100.); 8]).unwrap();
        // A 600-point frame from just above page 1's bottom reaches page 7's top.
        assert_eq!(pages.most_between(100., 600.), 7);
        assert_eq!(pages.most_between(100., 100.), 2);
        assert_eq!(pages.most_between(100., 0.), 0);
        // Mixed sizes: the run of short pages decides.
        let mixed = layout(&[(100., 400.), (100., 10.), (100., 10.), (100., 10.)]).unwrap();
        assert_eq!(mixed.most_between(100., 50.), 3);
    }

    #[test]
    fn a_document_with_no_pages_or_too_many_is_not_laid_out() {
        assert_eq!(layout(&[]), Err(Unsupported::Count));
        assert_eq!(
            layout(&[(612., 792.); MAX_PAGES + 1]),
            Err(Unsupported::Count)
        );
        let most = layout(&[(612., 792.); MAX_PAGES]).unwrap();
        assert_eq!(most.count(), MAX_PAGES);
        let last = MAX_PAGES - 1;
        assert!(most.top(last, 1_000.).is_finite());
        assert_eq!(most.holding(1_000., most.height(1_000.)), last);
    }

    #[test]
    fn sizes_that_are_not_positive_finite_numbers_are_refused() {
        for bad in [
            (f32::NAN, 100.),
            (100., f32::NAN),
            (f32::INFINITY, 100.),
            (100., f32::NEG_INFINITY),
            (0., 100.),
            (100., 0.),
            (-100., 100.),
            (100., -0.),
        ] {
            assert_eq!(
                layout(&[(612., 792.), bad]),
                Err(Unsupported::Size),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn extreme_but_finite_sizes_lay_out_until_the_document_is_too_deep() {
        // The narrowest and widest sizes a float allows still lay out.
        let thin = layout(&[(f32::MAX, f32::MIN_POSITIVE), (1., 1.)]).unwrap();
        assert!(thin.height(1_000.).is_finite());
        let tall = layout(&[(1., 1e6), (1., 1e6)]).unwrap();
        assert_eq!(tall.height(1.), 2e6 + 36.);
        assert_eq!(layout(&[(1., 1e7), (1., 1.)]), Err(Unsupported::Depth));
        assert_eq!(
            layout(&[(f32::MIN_POSITIVE, f32::MAX)]),
            Err(Unsupported::Depth)
        );
    }
}
