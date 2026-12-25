//! How the toolbar above the pages fits its pane, and what its counts say.
//!
//! The toolbar has two groups: the page group (Previous page, the count,
//! Next page) at the start and the zoom group (Zoom out, the zoom, Zoom in,
//! Fit width) at the end. The front end measures each group at full width
//! and the pane, and [`toolbar`] picks the form that fits.

/// The forms the toolbar takes, widest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toolbar {
    /// Both groups on one row.
    Row,
    /// The zoom group on a second row under the page group.
    TwoRows,
    /// Icon buttons only, the count as "5 / 12" and Fit width as an icon.
    Compact,
}

/// Widths measured by the front end, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    /// The room the toolbar has.
    pub pane: f32,
    /// The page group at full width, measured with [`widest_page_label`].
    pub pages: f32,
    /// The zoom group at full width.
    pub zoom: f32,
    /// The least space between the two groups on one row.
    pub gap: f32,
}

/// The widest form that fits: one row when both groups and the gap between
/// them fit, two rows when each group fits alone, and otherwise the compact
/// form. A measurement that is not a number never fits.
pub fn toolbar(widths: Widths) -> Toolbar {
    let Widths {
        pane,
        pages,
        zoom,
        gap,
    } = widths;
    if pages + gap + zoom <= pane {
        Toolbar::Row
    } else if pages <= pane && zoom <= pane {
        Toolbar::TwoRows
    } else {
        Toolbar::Compact
    }
}

/// The count at full width, such as "Page 2 of 12", for `page` counted from
/// zero.
pub fn page_label(page: usize, count: usize) -> String {
    format!("Page {} of {count}", page + 1)
}

/// The count in the compact form, such as "2 / 12".
pub fn compact_page_label(page: usize, count: usize) -> String {
    format!("{} / {count}", page + 1)
}

/// The count to measure the page group with: the last page's, which has as
/// many digits as any, so the toolbar keeps its form from page to page.
pub fn widest_page_label(count: usize) -> String {
    page_label(count.saturating_sub(1), count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Just under `width`, the next smaller float.
    fn under(width: f32) -> f32 {
        f32::from_bits(width.to_bits() - 1)
    }

    #[test]
    fn the_counts_name_the_page_from_one() {
        assert_eq!(page_label(1, 12), "Page 2 of 12");
        assert_eq!(compact_page_label(1, 12), "2 / 12");
        assert_eq!(widest_page_label(5_000), "Page 5000 of 5000");
        assert_eq!(page_label(4_999, 5_000), "Page 5000 of 5000");
        assert_eq!(compact_page_label(4_999, 5_000), "5000 / 5000");
    }

    #[test]
    fn the_toolbar_takes_the_widest_form_that_fits_at_each_boundary() {
        // Widths as a front end might measure them for "Page 5000 of 5000"
        // and its chevrons, and for the zoom group.
        let at = |pane| {
            toolbar(Widths {
                pane,
                pages: 170.5,
                zoom: 190.25,
                gap: 16.,
            })
        };
        assert_eq!(at(1_000.), Toolbar::Row);
        assert_eq!(at(376.75), Toolbar::Row);
        assert_eq!(at(under(376.75)), Toolbar::TwoRows);
        assert_eq!(at(190.25), Toolbar::TwoRows);
        assert_eq!(at(under(190.25)), Toolbar::Compact);
        assert_eq!(at(0.), Toolbar::Compact);
        // The page group can be the wider one too.
        let wide_count = |pane| {
            toolbar(Widths {
                pane,
                pages: 240.,
                zoom: 190.25,
                gap: 16.,
            })
        };
        assert_eq!(wide_count(240.), Toolbar::TwoRows);
        assert_eq!(wide_count(under(240.)), Toolbar::Compact);
    }

    #[test]
    fn a_measurement_that_is_not_a_number_never_fits() {
        let widths = Widths {
            pane: 1_000.,
            pages: 170.5,
            zoom: 190.25,
            gap: 16.,
        };
        assert_eq!(toolbar(widths), Toolbar::Row);
        for broken in [
            Widths {
                pane: f32::NAN,
                ..widths
            },
            Widths {
                pages: f32::NAN,
                ..widths
            },
            Widths {
                zoom: f32::NAN,
                ..widths
            },
        ] {
            assert_eq!(toolbar(broken), Toolbar::Compact);
        }
        // An unknown gap leaves the groups only their own rows.
        assert_eq!(
            toolbar(Widths {
                gap: f32::NAN,
                ..widths
            }),
            Toolbar::TwoRows
        );
    }
}
