use super::*;
use crate::panes::pdf::PageSize;

fn layout(sizes: &[(f32, f32)]) -> Layout {
    Layout::new(sizes.iter().map(|&(w, h)| PageSize::new(w, h)).collect()).unwrap()
}

/// Pages of these sizes in a pane `pane` points wide and tall.
fn view(sizes: &[(f32, f32)], pane: (f32, f32)) -> View {
    let mut view = View::new(layout(sizes));
    assert!(view.resize(pane.0, pane.1));
    view
}

/// Eight 100-point pages at fit: a 124-point pane leaves them 100 points
/// wide, so page `p` spans 12 + 112p to 112 + 112p down a 908-point document.
fn eight(height: f32) -> View {
    view(&[(100., 100.); 8], (124., height))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// How far down `page` the pane's centre is, as a fraction of its height.
fn centre_down(view: &View, page: usize) -> f64 {
    let [_, y, _, h] = view.page_rect(page).unwrap();
    let (_, pane) = view.pane.unwrap();
    (pane / 2. - f64::from(y)) / f64::from(h)
}

#[test]
fn a_new_document_starts_at_the_top_of_the_first_page_at_fit_width() {
    let fresh = View::new(layout(&[(100., 100.); 8]));
    assert_eq!(fresh.in_sight(), 0..0);
    assert_eq!(fresh.page_rect(0), None);
    assert_eq!(fresh.desired_width(2.), None);
    let view = eight(600.);
    assert_eq!((view.x, view.y, view.page(), view.zoom()), (0., 0., 0, 1.));
    assert!(view.fits());
    assert_eq!(view.zoom_label(), "100%");
    assert_eq!(view.page_rect(0), Some([12., 12., 100., 100.]));
    assert_eq!(view.page_rect(8), None);
    assert_eq!(view.in_sight(), 0..6);
    assert!(!view.can_go_previous() && view.can_go_next());
}

#[test]
fn every_page_fills_the_width_less_its_gutters_at_its_own_height() {
    // Portrait, landscape and square pages in a pane that leaves 200 points.
    let view = view(&[(100., 200.), (200., 100.), (300., 300.)], (224., 1_000.));
    assert_eq!(view.page_rect(0), Some([12., 12., 200., 400.]));
    assert_eq!(view.page_rect(1), Some([12., 424., 200., 100.]));
    assert_eq!(view.page_rect(2), Some([12., 536., 200., 200.]));
    assert_eq!(view.in_sight(), 0..3);
}

#[test]
fn the_counter_names_the_page_whose_space_holds_the_line_inside_the_top_gutter() {
    let mut view = eight(300.);
    // The line 12 points down the pane meets page 1's space once page 0's
    // bottom reaches it, at a scroll of 100: the gap counts towards page 1.
    assert!(view.scroll_by(0., 99.5));
    assert_eq!(view.page(), 0);
    assert!(view.scroll_by(0., 0.5));
    assert_eq!(view.page(), 1);
    // Page 1's top just inside the gutter.
    assert!(view.scroll_by(0., 12.));
    assert_eq!(view.page_rect(1).unwrap()[1], 12.);
    assert_eq!(view.page(), 1);
    // The last point of page 1 at the line, then the gap below it.
    assert!(view.scroll_by(0., 99.5));
    assert_eq!(view.page(), 1);
    assert!(view.scroll_by(0., 0.5));
    assert_eq!(view.page(), 2);
}

#[test]
fn page_keys_put_a_page_top_inside_the_gutter_as_far_as_the_range_allows() {
    // 908 points of document in a 300-point pane scroll 608 points.
    let mut view = eight(300.);
    assert!(view.next_page());
    assert_eq!((view.page(), view.y), (1, 112.));
    assert_eq!(view.page_rect(1).unwrap()[1], 12.);
    for page in 2..=5 {
        assert!(view.next_page());
        assert_eq!(view.page_rect(page).unwrap()[1], 12.);
    }
    // Page 6's top can't reach the top: the scroll stops at its end and the
    // counter still names the page asked for, though page 5 holds the line.
    assert!(view.next_page());
    assert_eq!((view.page(), view.y), (6, 608.));
    assert_eq!(view.layout.holding(100., 620.), 5);
    assert!(view.next_page());
    assert_eq!((view.page(), view.y), (7, 608.));
    assert!(!view.can_go_next());
    assert!(!view.next_page());
    // Back one page at a time, none skipped.
    assert!(view.previous_page());
    assert_eq!((view.page(), view.y), (6, 608.));
    assert!(view.previous_page());
    assert_eq!((view.page(), view.y), (5, 560.));
    // Home and End reach either end of the document.
    assert!(view.home());
    assert_eq!((view.page(), view.y), (0, 0.));
    assert!(!view.can_go_previous() && !view.previous_page());
    assert!(view.end());
    assert_eq!((view.page(), view.y), (7, 608.));
}

#[test]
fn end_reaches_the_bottom_of_a_last_page_taller_than_the_pane() {
    let mut view = view(&[(100., 100.), (100., 1_000.)], (124., 600.));
    assert!(view.next_page());
    assert_eq!(view.y, 112.);
    assert!(view.end());
    // The last page's bottom sits just inside the bottom gutter.
    let [_, y, _, h] = view.page_rect(1).unwrap();
    assert_eq!(y + h, 588.);
    assert_eq!(view.page(), 1);
}

#[test]
fn a_small_last_page_is_in_sight_and_reachable_at_the_end() {
    let mut sizes = vec![(100., 100.); 7];
    sizes.push((100., 20.));
    let mut view = view(&sizes, (124., 300.));
    // Scrolled to the end, page 4 holds the line and the short last page
    // is in sight below the others.
    assert!(view.scroll_by(0., 10_000.));
    assert_eq!(view.y, 528.);
    assert_eq!(view.in_sight(), 4..8);
    assert_eq!(view.page(), 4);
    assert_eq!(view.page_rect(7), Some([12., 268., 100., 20.]));
    // The page keys still step to it and back.
    assert!(view.home());
    for _ in 0..7 {
        assert!(view.next_page());
    }
    assert_eq!(view.page(), 7);
    assert!(view.previous_page());
    assert_eq!(view.page(), 6);
}

#[test]
fn a_tall_pane_shows_many_pages_and_a_short_one_a_single_page() {
    let mut view = eight(2_000.);
    assert_eq!(view.in_sight(), 0..8);
    assert_eq!(view.most_in_sight(), 8);
    assert!(view.resize(124., 50.));
    assert_eq!(view.in_sight(), 0..1);
    assert_eq!(view.most_in_sight(), 2);
}

#[test]
fn a_picked_end_page_stays_current_through_zoom_and_previous_steps_back_one() {
    // Eight 100-point pages at fit, 12-point gutters, a 600-point pane.
    let mut view = eight(600.);
    for _ in 0..7 {
        assert!(view.next_page());
    }
    assert_eq!((view.page(), view.y), (7, 308.));
    while view.zoom() < 3. {
        assert!(view.zoom_in());
        assert_eq!(view.page(), 7);
        assert!(view.in_sight().contains(&7));
    }
    // At 3× the scroll is at its end, with pages 7 and 8 in sight.
    assert_eq!(view.y, view.max_y());
    assert_eq!(view.y, 1_908.);
    assert_eq!(view.in_sight(), 6..8);
    assert!(view.previous_page());
    assert_eq!(view.page(), 6);
    assert_eq!(view.page_rect(6).unwrap()[1], 12.);
}

#[test]
fn the_worked_example_ends_at_the_same_place_after_one_resize_to_the_same_size() {
    // Widening the pane to 324 points draws the pages 300 points wide, as
    // 3× does in 124 points, in one step.
    let mut view = eight(600.);
    for _ in 0..7 {
        assert!(view.next_page());
    }
    assert!(view.resize(324., 600.));
    assert_eq!(view.page_rect(7).unwrap()[3], 300.);
    assert_eq!((view.page(), view.y), (7, 1_908.));
    assert_eq!(view.in_sight(), 6..8);
    assert!(view.previous_page());
    assert_eq!((view.page(), view.y), (6, 1_872.));
}

#[test]
fn a_picked_page_keeps_the_centre_point_while_it_stays_wholly_in_sight() {
    let mut view = eight(600.);
    assert!(view.next_page() && view.next_page());
    assert_eq!(view.y, 224.);
    assert!(near(centre_down(&view, 4), 0.64));
    // Zoomed out, page 2 is still wholly in sight around the same centre,
    // so the scroll doesn't jump to its top.
    assert!(view.zoom_out());
    assert!(near(centre_down(&view, 4), 0.64));
    assert!(near(view.y, 131.2));
    assert_eq!(view.page(), 2);
    // Zoomed in, only part of it would be: its top goes just inside the gutter.
    assert!(view.zoom_in() && view.zoom_in());
    assert_eq!(view.page_rect(2).unwrap()[1], 12.);
    assert_eq!(view.page(), 2);
}

#[test]
fn a_picked_page_taller_than_the_pane_keeps_the_centre_point_while_it_fills_the_pane() {
    // Pages four times as tall as wide, 400 points in a 300-point pane.
    let mut view = view(&[(100., 400.); 8], (124., 300.));
    assert!(view.next_page() && view.next_page());
    assert_eq!(view.y, 824.);
    assert!(near(centre_down(&view, 2), 0.345));
    // At 125% the page around the same centre fills the pane.
    assert!(view.zoom_in());
    assert!(near(centre_down(&view, 2), 0.345));
    assert!(near(view.y, 1_058.5));
    // At 100% again, then 80%, the gutter above it would show: its top goes
    // just inside the gutter instead.
    assert!(view.fit() && view.zoom_out());
    assert_eq!(view.page_rect(2).unwrap()[1], 12.);
    assert_eq!(view.page(), 2);
}

#[test]
fn a_pick_whose_top_the_range_cannot_reach_outranks_staying_at_the_start() {
    // Three pages all fit, so asking for the last leaves the scroll at 0.
    let mut picked = view(&[(100., 100.); 3], (124., 600.));
    assert!(picked.next_page() && picked.next_page());
    assert_eq!((picked.page(), picked.y), (2, 0.));
    let mut unpicked = view(&[(100., 100.); 3], (124., 600.));
    while picked.zoom() < 3. {
        assert!(picked.zoom_in() && unpicked.zoom_in());
        assert_eq!(picked.page(), 2);
        assert!(picked.in_sight().contains(&2));
        assert_eq!(unpicked.y, 0.);
    }
    assert!(picked.y > 0.);
    assert_eq!(picked.y, picked.max_y());
    assert_eq!(unpicked.page_rect(0).unwrap()[1], 12.);
}

#[test]
fn zooming_at_the_start_keeps_the_first_page_top_in_sight() {
    let mut view = eight(600.);
    while view.zoom_in() {
        assert_eq!(view.y, 0.);
        assert_eq!(view.page_rect(0).unwrap()[1], 12.);
    }
    while view.zoom_out() {
        assert_eq!(view.y, 0.);
    }
}

#[test]
fn zooming_and_resizing_keep_the_point_under_the_centre() {
    let mut view = eight(600.);
    assert!(view.scroll_by(0., 200.));
    // The centre, 500 points down, is 40% of the way down page 4.
    assert!(near(centre_down(&view, 4), 0.4));
    assert!(view.zoom_in());
    assert!(near(centre_down(&view, 4), 0.4));
    assert!(near(view.y, 310.));
    assert!(view.zoom_out());
    assert!(near(centre_down(&view, 4), 0.4));
    assert!(near(view.y, 200.));
    assert!(view.resize(248., 600.));
    assert!(near(centre_down(&view, 4), 0.4));
    assert!(near(view.y, 745.6));
    assert!(view.resize(248., 800.));
    assert!(near(centre_down(&view, 4), 0.4));
    assert!(!view.resize(248., 800.));
    // Near the end the scroll range limits how far the point can stay put.
    assert!(view.scroll_by(0., 10_000.));
    assert!(view.resize(124., 600.));
    assert_eq!(view.y, view.max_y());
}

#[test]
fn zoom_steps_by_about_a_quarter_from_half_to_three_times() {
    let mut view = eight(600.);
    let mut labels = Vec::new();
    while view.zoom_out() {
        labels.push(view.zoom_label());
    }
    assert!(!view.can_zoom_out());
    assert_eq!(view.zoom(), 0.5);
    assert!(view.fit());
    assert!(!view.fit());
    assert!(view.fits());
    while view.zoom_in() {
        labels.push(view.zoom_label());
    }
    assert!(!view.can_zoom_in());
    assert_eq!(view.zoom(), 3.);
    assert_eq!(
        labels,
        ["80%", "64%", "50%", "125%", "156%", "195%", "244%", "300%"]
    );
    for pair in ZOOMS.windows(2) {
        let step = pair[1] / pair[0];
        assert!((1.22..=1.29).contains(&step), "{pair:?}");
    }
    assert_eq!(ZOOMS[FIT], 1.);
    assert_eq!(view.page_rect(0).unwrap()[2], 300.);
}

#[test]
fn zoomed_in_pages_pan_across_within_their_gutters_and_zoomed_out_ones_centre() {
    let mut view = eight(600.);
    // At fit there is nothing to pan.
    assert!(!view.scroll_by(50., 0.));
    assert!(view.next_page());
    assert!(view.zoom_in());
    // 125 points of page and two gutters in 124 points of pane: the zoom
    // kept the page's middle under the centre.
    assert_eq!(view.x, 12.5);
    assert!(view.scroll_by(100., 0.));
    let [x, _, w, _] = view.page_rect(0).unwrap();
    assert_eq!((x, x + w), (-13., 112.));
    assert!(view.scroll_by(-100., 0.));
    assert_eq!(view.page_rect(0).unwrap()[0], 12.);
    assert!(view.fit() && view.zoom_out());
    assert_eq!(view.x, 0.);
    assert_eq!(view.page_rect(0).unwrap()[0], 22.);
    assert!(!view.scroll_by(-50., 0.));
}

#[test]
fn a_scroll_or_pan_that_moves_ends_a_pick_but_one_that_cannot_move_keeps_it() {
    let mut view = eight(600.);
    assert!(view.end());
    assert_eq!((view.page(), view.y), (7, 308.));
    assert!(!view.scroll_by(0., 50.));
    assert_eq!(view.page(), 7);
    assert!(view.scroll_by(0., -1.));
    assert_eq!(view.picked, None);
    assert_eq!(view.page(), 2);
    // A pan across ends a pick too, so the next zoom keeps the point under
    // the centre instead of going back to the picked page.
    assert!(view.end() && view.zoom_in());
    assert_eq!(view.page(), 7);
    assert!(view.scroll_by(-5., 0.));
    assert_eq!(view.picked, None);
    let before = centre_down(&view, 5);
    assert!(view.zoom_in());
    assert!(near(centre_down(&view, 5), before));
    assert!(view.y < view.max_y());
}

#[test]
fn five_thousand_pages_scroll_and_step_like_a_short_document() {
    // US Letter pages 612 points wide at fit, 804 points apart.
    let mut view = view(&[(612., 792.); 5_000], (636., 800.));
    assert_eq!(view.count(), 5_000);
    assert_eq!(view.most_in_sight(), 2);
    assert!(view.end());
    assert_eq!(view.page(), 4_999);
    assert!(near(view.y, 4_019_212.));
    assert_eq!(view.in_sight(), 4_999..5_000);
    assert!(view.previous_page());
    assert_eq!(view.page(), 4_998);
    assert!(near(view.y, 4_018_392.));
    assert!(view.scroll_by(0., 400.));
    assert_eq!(view.page(), 4_998);
    assert_eq!(view.in_sight(), 4_998..5_000);
    assert!(view.scroll_by(0., -4_018_792.));
    assert_eq!((view.page(), view.in_sight()), (0, 0..1));
    while view.zoom_out() {}
    // At half width a page is 396 points tall: two are in sight in 800
    // points, and three where the frame catches a sliver at each end.
    assert_eq!(view.in_sight(), 0..2);
    assert_eq!(view.most_in_sight(), 3);
}

#[test]
fn sizes_moves_and_scales_that_are_not_finite_numbers_are_left_out() {
    let mut view = eight(600.);
    for (w, h) in [
        (f32::NAN, 600.),
        (124., f32::NAN),
        (f32::INFINITY, 600.),
        (124., f32::NEG_INFINITY),
        (-1., 600.),
    ] {
        assert!(!view.resize(w, h));
    }
    assert_eq!(view.pane, Some((124., 600.)));
    for (dx, dy) in [(f32::NAN, 0.), (0., f32::INFINITY), (0., f32::NAN)] {
        assert!(!view.scroll_by(dx, dy));
    }
    assert_eq!((view.x, view.y), (0., 0.));
    for scale in [f32::NAN, f32::INFINITY, 0., -2.] {
        assert_eq!(view.desired_width(scale), None);
    }
    assert_eq!(view.desired_width(2.), Some(200));
    assert_eq!(view.desired_width(1.5), Some(150));
    assert_eq!(view.desired_width(0.001), Some(1));
}

#[test]
fn a_pane_with_no_room_for_a_page_shows_none() {
    let mut view = eight(600.);
    assert!(view.resize(24., 600.));
    assert_eq!(view.in_sight(), 0..0);
    assert_eq!(view.most_in_sight(), 0);
    assert_eq!(view.desired_width(2.), None);
    assert!(view.resize(124., 0.));
    assert_eq!(view.in_sight(), 0..0);
    assert_eq!(view.most_in_sight(), 0);
    assert!(view.resize(124., 600.));
    assert_eq!(view.in_sight(), 0..6);
    assert_eq!(view.page(), 0);
}
