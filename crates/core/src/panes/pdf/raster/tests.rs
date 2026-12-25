use super::*;
use crate::panes::pdf::{Layout, PageSize, View};

/// A US Letter page, 612 by 792 points.
const LETTER: (f32, f32) = (612., 792.);

fn view(sizes: &[(f32, f32)], pane: (f32, f32)) -> View {
    let layout = Layout::new(sizes.iter().map(|&(w, h)| PageSize::new(w, h)).collect());
    let mut view = View::new(layout.unwrap());
    assert!(view.resize(pane.0, pane.1));
    view
}

fn none(_: usize) -> bool {
    false
}

fn pages(targets: &[Target]) -> Vec<usize> {
    targets.iter().map(|t| t.page).collect()
}

/// A picture as it arrives for `target`, as tall as expected.
fn arrived(target: Target) -> Raster {
    Raster {
        page: target.page,
        width: target.width,
        rows: target.height,
    }
}

/// The pixels set aside for a picture `width` pixels wide of a page
/// `page.0` by `page.1` points, worked out here in whole numbers apart from
/// the planner.
fn reserved(width: u32, page: (u64, u64)) -> u64 {
    let width = u64::from(width);
    width * ((page.1 * width).div_ceil(page.0) + 1)
}

#[test]
fn a_612_by_918_page_wanted_4096_wide_is_narrowed_within_both_caps() {
    let page = target(0, PageSize::new(612., 918.), 4_096, u64::MAX).unwrap();
    assert_eq!(
        page,
        Target {
            page: 0,
            width: 2_828,
            height: 4_242,
            rows: 4_243
        }
    );
    assert!(page.width < 4_096);
    assert!(page.pixels() <= MAX_PIXELS && page.rows <= MAX_HEIGHT);
    // A pixel wider would pass 12 million pixels.
    assert!(reserved(page.width + 1, (612, 918)) > MAX_PIXELS);
}

#[test]
fn rows_set_aside_are_the_height_and_one_more_but_never_past_6144() {
    let at = |w, h, desired| target(0, PageSize::new(w, h), desired, u64::MAX).unwrap();
    let picture = |width, height, rows| Target {
        page: 0,
        width,
        height,
        rows,
    };
    assert_eq!(at(100., 200., 1_000), picture(1_000, 2_000, 2_001));
    // Exactly 6,144 rows tall: no row more can be set aside.
    assert_eq!(at(1_000., 6_144., 1_000), picture(1_000, 6_144, 6_144));
    // A little taller, so a pixel narrower to stay within 6,144 rows.
    assert_eq!(at(1_000., 6_145., 1_000), picture(999, 6_139, 6_140));
}

#[test]
fn a_shape_with_no_whole_pixel_each_way_within_the_caps_fails_alone() {
    let at = |w, h, desired| target(3, PageSize::new(w, h), desired, u64::MAX);
    let picture = |width, height, rows| {
        Ok(Target {
            page: 3,
            width,
            height,
            rows,
        })
    };
    // One pixel wide and 6,144 tall is the tallest shape that can be drawn.
    assert_eq!(at(1., 6_144., 500), picture(1, 6_144, 6_144));
    assert_eq!(at(1., 6_144.5, 500), Err(Unrenderable));
    assert_eq!(at(1., 7_000., 500), Err(Unrenderable));
    // 4,096 wide and one tall is the widest; a wide page is asked for as
    // wide as it takes to give it a whole row.
    assert_eq!(at(4_096., 1., 100), picture(4_096, 1, 2));
    assert_eq!(at(2_000., 1., 500), picture(2_000, 1, 2));
    assert_eq!(at(4_097., 1., 4_096), Err(Unrenderable));
    for (w, h) in [
        (f32::NAN, 1.),
        (1., f32::INFINITY),
        (0., 1.),
        (1., 0.),
        (-1., 1.),
    ] {
        assert_eq!(at(w, h, 500), Err(Unrenderable), "{w} by {h}");
    }
}

#[test]
fn the_width_wanted_follows_zoom_pane_width_and_scale_but_not_scroll_or_height() {
    let widths = |view: &View, scale| {
        let requests = plan(view, scale, &[], &[], none).requests;
        assert!(!requests.is_empty());
        requests.iter().map(|t| t.width).collect::<Vec<_>>()
    };
    // Letter pages 612 points wide at fit.
    let mut view = view(&[LETTER; 8], (636., 800.));
    assert_eq!(widths(&view, 2.), [1_224, 1_224]);
    assert_eq!(widths(&view, 1.), [612, 612]);
    assert!(view.scroll_by(0., 3_000.));
    assert_eq!(widths(&view, 2.), [1_224, 1_224, 1_224]);
    assert!(view.resize(636., 1_000.));
    assert!(widths(&view, 2.).iter().all(|&w| w == 1_224));
    assert!(view.zoom_in());
    assert!(widths(&view, 2.).iter().all(|&w| w == 1_530));
}

#[test]
fn pages_share_the_preview_pixels_fairly_below_the_caps() {
    // At 3× a Letter page is 2,376 points tall, so at most two pages are in
    // sight in 800 points: each of four shares gets a quarter.
    let mut view = view(&[LETTER; 8], (636., 800.));
    while view.zoom_in() {}
    assert_eq!(view.desired_width(2.), Some(3_672));
    let alone = target(0, PageSize::new(612., 792.), 3_672, u64::MAX).unwrap();
    let share = VIEWER_PIXELS / 4;
    let plan = plan(&view, 2., &[], &[], none);
    assert_eq!(pages(&plan.requests), [0, 1]);
    for t in &plan.requests {
        assert!(t.pixels() <= share);
        assert!(reserved(t.width + 1, (612, 792)) > share);
        assert!(t.width < alone.width);
    }
}

#[test]
fn a_short_overlap_with_the_next_page_replaces_no_picture_in_sight() {
    let mut view = view(&[LETTER; 8], (636., 800.));
    let first = plan(&view, 2., &[], &[], none);
    assert_eq!(pages(&first.requests), [0, 1]);
    let held: Vec<_> = first.requests.iter().copied().map(arrived).collect();
    // Scrolled 17 points, page 1's top is one point inside the pane.
    assert!(view.scroll_by(0., 17.));
    assert_eq!(view.in_sight(), 0..2);
    let overlap = plan(&view, 2., &held, &[], none);
    assert!(overlap.release.is_empty() && overlap.cancel.is_empty());
    assert_eq!(pages(&overlap.requests), [2]);
    assert_eq!(overlap.requests[0].width, held[0].width);
    // Back again, the page after is no longer wanted.
    let pending = [Raster::from(overlap.requests[0])];
    assert!(view.scroll_by(0., -17.));
    let back = plan(&view, 2., &held, &pending, none);
    assert_eq!(back.cancel, pending);
    assert!(back.requests.is_empty() && back.release.is_empty());
}

#[test]
fn pictures_and_requests_out_of_sight_are_let_go() {
    let mut view = view(&[LETTER; 8], (636., 800.));
    let first = plan(&view, 2., &[], &[], none);
    let held = [arrived(first.requests[0])];
    let pending = [Raster::from(first.requests[1])];
    assert!(view.scroll_by(0., 5_000.));
    assert_eq!(view.in_sight(), 6..8);
    let far = plan(&view, 2., &held, &pending, none);
    assert_eq!(far.release, held);
    assert_eq!(far.cancel, pending);
    assert_eq!(pages(&far.requests), [6, 7]);
}

/// Square pages 1,000 points wide in a pane 1,500 points tall: two in sight
/// at the top and at most three anywhere, so each of five shares gets
/// 4,800,000 pixels. Wanted 3,000 pixels wide, a page gets 2,190.
fn squares() -> View {
    view(&[(100., 100.); 8], (1_024., 1_500.))
}

const SQUARE: Target = Target {
    page: 0,
    width: 2_190,
    height: 2_190,
    rows: 2_191,
};

#[test]
fn when_pixels_run_short_the_read_ahead_picture_goes_first_and_those_in_sight_stay() {
    let view = squares();
    assert_eq!(plan(&view, 3., &[], &[], none).requests[0], SQUARE);
    // Pictures from a larger zoom fill all 24 million pixels.
    let stale = |page| Raster {
        page,
        width: 3_000,
        rows: 3_000,
    };
    let ahead = Raster {
        page: 2,
        width: 2_400,
        rows: 2_500,
    };
    let held = [stale(0), stale(1), ahead];
    let full = plan(&view, 3., &held, &[], none);
    assert_eq!(full.release, [ahead]);
    assert_eq!(full.requests, [SQUARE]);
    assert!(full.cancel.is_empty());
    // Once page 0's replacement arrives, page 1's and the page after's fit.
    let held = [arrived(SQUARE), stale(1)];
    let next = plan(&view, 3., &held, &[], none);
    assert!(next.release.is_empty());
    assert_eq!(pages(&next.requests), [1, 2]);
}

/// Three square pages 2,000 points wide all in sight in a pane 6,048 points
/// tall: each of five shares gets 4,800,000 pixels, and a page wanted 2,000
/// pixels wide is asked for at that width, which sets aside 4,002,000.
fn three() -> View {
    view(&[(100., 100.); 3], (2_024., 6_048.))
}

#[test]
fn a_replacement_that_brings_the_preview_to_exactly_its_limit_is_asked_for() {
    let view = three();
    assert_eq!(view.in_sight(), 0..3);
    let wanted = Target {
        page: 0,
        width: 2_000,
        height: 2_000,
        rows: 2_001,
    };
    // Page 0 shows a picture from a larger zoom; 4,002,000 pixels are left.
    let held = [
        Raster {
            page: 0,
            width: 3_500,
            rows: 3_428,
        },
        arrived(Target { page: 1, ..wanted }),
        arrived(Target { page: 2, ..wanted }),
    ];
    let full = plan(&view, 1., &held, &[], none);
    assert_eq!(full.requests, [wanted]);
    let used: u64 = held.iter().map(Raster::pixels).sum();
    assert_eq!(used + wanted.pixels(), VIEWER_PIXELS);
    // With 2,000 pixels fewer left and nothing on its way, page 0 is asked
    // for a pixel narrower rather than wait for room that won't come.
    let mut over = held;
    over[1].rows += 1;
    let narrower = plan(&view, 1., &over, &[], none);
    assert_eq!(
        narrower.requests,
        [Target {
            page: 0,
            width: 1_999,
            height: 1_999,
            rows: 2_000
        }]
    );
    // While a request is still on its way, it waits for that instead.
    let pending = [Raster {
        page: 1,
        width: 1_000,
        rows: 1,
    }];
    let waiting = plan(&view, 1., &over, &pending, none);
    assert!(waiting.requests.is_empty());
    assert_eq!(waiting.cancel, pending);

    // Nothing has changed since the narrower replacement was requested.
    // A redraw before it arrives must not cancel the only job that can
    // free enough space for the next page.
    let active = [Raster::from(narrower.requests[0])];
    let redraw = plan(&view, 1., &over, &active, none);
    assert!(redraw.cancel.is_empty(), "{redraw:?}");
    assert!(redraw.requests.is_empty());
    let reduced = plan(&view, 0.5, &over, &active, none);
    assert_eq!(reduced.cancel, active, "a smaller target replaces the job");
    over[0] = arrived(narrower.requests[0]);
    let next = plan(&view, 1., &over, &[], none);
    assert_eq!(next.requests, [wanted], "space freed for full resolution");
}

#[test]
fn with_nothing_on_its_way_a_page_already_shown_narrower_lets_a_later_one_shrink() {
    let view = three();
    let held = [
        // Already the narrower picture that fits.
        Raster {
            page: 0,
            width: 1_999,
            rows: 1_999,
        },
        // From a larger zoom.
        Raster {
            page: 1,
            width: 3_500,
            rows: 3_428,
        },
        Raster {
            page: 2,
            width: 2_000,
            rows: 2_003,
        },
    ];
    let plan = plan(&view, 1., &held, &[], none);
    assert_eq!(
        plan.requests,
        [Target {
            page: 1,
            width: 1_999,
            height: 1_999,
            rows: 2_000
        }]
    );
}

#[test]
fn failed_and_unrenderable_pages_are_never_asked_for_and_the_rest_still_are() {
    // Page 1 is too tall for any picture: 7,000 rows at one pixel wide.
    let view = view(&[LETTER, (1., 7_000.), LETTER], (636., 900.));
    assert_eq!(view.in_sight(), 0..2);
    let first = plan(&view, 1., &[], &[], none);
    assert_eq!(first.unrenderable, [1]);
    assert_eq!(pages(&first.requests), [0, 2]);
    let known = plan(&view, 1., &[], &[], |page| page == 1);
    assert!(known.unrenderable.is_empty());
    assert_eq!(pages(&known.requests), [0, 2]);
    let other = plan(&view, 1., &[], &[], |page| page == 0);
    assert_eq!(other.unrenderable, [1]);
    assert_eq!(pages(&other.requests), [2]);
}

#[test]
fn a_scale_that_is_not_a_positive_finite_number_or_an_unmeasured_pane_asks_for_nothing() {
    let view = view(&[LETTER; 8], (636., 800.));
    let held = [
        Raster {
            page: 0,
            width: 1_224,
            rows: 1_584,
        },
        Raster {
            page: 5,
            width: 1_224,
            rows: 1_584,
        },
    ];
    for scale in [f32::NAN, f32::INFINITY, 0., -1.] {
        let plan = plan(&view, scale, &held, &[], none);
        assert!(plan.requests.is_empty());
        assert_eq!(plan.release, [held[1]]);
    }
    let unmeasured = View::new(Layout::new(vec![PageSize::new(612., 792.); 8]).unwrap());
    let plan = plan(&unmeasured, 2., &held, &[], none);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.release, held);
}
