use super::*;
use crate::{MAX_HEIGHT, MAX_PIXELS, MAX_WIDTH};

fn page(page: u32, width: u32, height: u32) -> Page {
    Page {
        page,
        width,
        height,
    }
}

fn pages(visible: &[Page], ahead: Option<Page>) -> Vec<Wanted> {
    wanted(&Demand::Pages {
        count: COUNT,
        visible: visible.to_vec(),
        ahead,
    })
    .expect("a valid demand")
}

fn measure() -> Vec<Wanted> {
    wanted(&Demand::Measure).expect("a valid demand")
}

const COUNT: u32 = 10;

fn document() -> Arc<Vec<u8>> {
    Arc::new(b"%PDF-1.7".to_vec())
}

/// A rendered reply. The scheduler counts the rows its request set aside,
/// not the image's own size, so a one-pixel image stands in for any.
fn image(page: u32) -> Ended {
    let render = Render::new(COUNT, page, 1, 1, vec![255; 4]).expect("a valid image");
    Ended::Answered(Reply::Render(render))
}

fn measured() -> Ended {
    let size = alfonso_pdf_wire::PageSize::new(612., 792., alfonso_pdf_wire::Rotation::None)
        .expect("a valid size");
    Ended::Answered(Reply::Measure(
        Measure::new(vec![size]).expect("a valid measure"),
    ))
}

/// The page an admitted request asks for.
fn page_of(admitted: &Admitted) -> u32 {
    match admitted.work {
        Work::Render { page, .. } => page.page,
        Work::Measure => panic!("a measure request, not a page"),
    }
}

/// A page whose rows set aside fill half a viewer's limit exactly: its
/// expected height plus the row for rounding makes 3,000 rows.
fn half(number: u32) -> Page {
    page(number, 4_000, 2_999)
}

/// A page needing very few pixels: 4,000 × 1, plus a row for rounding.
fn sliver(number: u32) -> Page {
    page(number, 4_000, 1)
}

#[test]
fn two_halves_fill_the_limit_exactly_and_the_rounding_row_counts() {
    assert_eq!(half(0).reservation() * 2, VIEWER_PIXELS);
    // Without the row for rounding the three would fit: 2 × 11,996,000 +
    // 4,000 is under 24,000,000. With it they don't.
    let unrounded = |page: Page| u64::from(page.width) * u64::from(page.height);
    assert!(2 * unrounded(half(0)) + unrounded(sliver(2)) <= VIEWER_PIXELS);
    assert!(2 * half(0).reservation() + sliver(2).reservation() > VIEWER_PIXELS);

    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[half(0), half(1), sliver(2)], None));
    let first = scheduler.next().expect("the first half runs");
    let second = scheduler
        .next()
        .expect("the second half runs: exactly at the limit");
    assert_eq!((page_of(&first), page_of(&second)), (0, 1));
    // The first answer waits for the app; its rows stay set aside, so the
    // sliver waits although a place is free.
    assert_eq!(scheduler.finish(first.id, image(0)), Some(viewer));
    assert!(scheduler.next().is_none(), "the sliver passed the limit");
    // Taking the answer lets its rows go.
    assert_eq!(scheduler.take(viewer).len(), 1);
    let third = scheduler.next().expect("the sliver runs once room is free");
    assert_eq!(page_of(&third), 2);
}

#[test]
fn a_cancelled_request_keeps_its_rows_until_it_has_ended() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[half(0), half(1)], None));
    let first = scheduler.next().expect("page 0 runs");
    let second = scheduler.next().expect("page 1 runs");
    scheduler.finish(second.id, image(1));
    // Page 0 is no longer wanted, and a sliver is. Page 0's renderer is
    // still being stopped, and page 1's answer is still waiting.
    let cancelled = scheduler.demand(viewer, &doc, pages(&[half(1), sliver(2)], None));
    assert_eq!(cancelled, vec![first.id]);
    assert!(
        scheduler.next().is_none(),
        "the sliver ran while a cancelled request still held its rows"
    );
    assert!(scheduler.pending(viewer).contains(&Pending {
        page: 0,
        width: 4_000,
        rows: 3_000
    }));
    assert_eq!(scheduler.finish(first.id, Ended::Cancelled), None);
    let third = scheduler
        .next()
        .expect("the sliver runs once page 0 has ended");
    assert_eq!(page_of(&third), 2);
}

#[test]
fn a_reply_may_be_a_row_shorter_or_taller_than_expected() {
    assert_eq!(page(0, 100, 100).heights(), 99..=101);
    assert_eq!(page(0, 100, 100).rows(), 101);
    assert_eq!(page(0, 100, 1).heights(), 1..=2);
    // Never past the tallest image.
    assert_eq!(
        page(0, 1, MAX_HEIGHT).heights(),
        MAX_HEIGHT - 1..=MAX_HEIGHT
    );
    assert_eq!(page(0, 1, MAX_HEIGHT).rows(), MAX_HEIGHT);
    let expect = Work::Render {
        count: COUNT,
        page: page(3, 100, 100),
    }
    .expect()
    .expect("a render request");
    assert_eq!(
        (expect.count, expect.page, expect.width, expect.heights),
        (COUNT, 3, 100, 99..=101)
    );
}

#[test]
fn demands_outside_the_limits_are_refused() {
    let refused = |count: u32, page: Page| {
        wanted(&Demand::Pages {
            count,
            visible: vec![page],
            ahead: None,
        })
        .err()
    };
    let good = page(0, 100, 100);
    assert_eq!(refused(0, good), Some(Refused::Count(0)));
    assert_eq!(
        refused(MAX_PAGES + 1, good),
        Some(Refused::Count(MAX_PAGES + 1))
    );
    assert_eq!(refused(1, page(1, 100, 100)), Some(Refused::Page(1)));
    assert_eq!(refused(1, page(0, 0, 100)), Some(Refused::Width(0)));
    assert_eq!(
        refused(1, page(0, MAX_WIDTH + 1, 100)),
        Some(Refused::Width(MAX_WIDTH + 1))
    );
    assert_eq!(refused(1, page(0, 100, 0)), Some(Refused::Height(0)));
    assert_eq!(
        refused(1, page(0, 1, MAX_HEIGHT + 1)),
        Some(Refused::Height(MAX_HEIGHT + 1))
    );
    // 4,000 × 3,000 is exactly the most pixels an image may have, but the
    // rows set aside for it, 3,001, pass that.
    let widest = page(0, 4_000, 3_000);
    assert_eq!(widest.width * widest.height, MAX_PIXELS);
    assert_eq!(
        refused(1, page(0, 4_000, 3_000)),
        Some(Refused::Pixels {
            width: 4_000,
            rows: 3_001
        })
    );
    assert_eq!(refused(1, page(0, 4_000, 2_999)), None);
    // The page read ahead is checked too.
    assert_eq!(
        wanted(&Demand::Pages {
            count: 1,
            visible: vec![good],
            ahead: Some(page(5, 100, 100)),
        }),
        Err(Refused::Page(5))
    );
}

#[test]
fn no_more_than_two_requests_run_at_once() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    let small: Vec<Page> = (0..5).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(viewer, &doc, pages(&small, None));
    let first = scheduler.next().expect("one runs");
    scheduler.next().expect("two run");
    assert!(scheduler.next().is_none(), "a third ran at once");
    scheduler.finish(first.id, image(0));
    assert!(scheduler.next().is_some(), "a place came free");
    assert!(scheduler.next().is_none());
}

#[test]
fn viewers_take_turns() {
    let mut scheduler = Scheduler::default();
    let a = scheduler.add_viewer();
    let b = scheduler.add_viewer();
    let (doc_a, doc_b) = (document(), document());
    let small: Vec<Page> = (0..4).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(a, &doc_a, pages(&small, None));
    scheduler.demand(b, &doc_b, pages(&small, None));
    let mut order = Vec::new();
    let mut running = vec![
        scheduler.next().expect("a place"),
        scheduler.next().expect("a place"),
    ];
    while !running.is_empty() {
        let done = running.remove(0);
        order.push((Arc::ptr_eq(&done.document, &doc_a), page_of(&done)));
        scheduler.finish(done.id, Ended::Failed);
        running.extend(scheduler.next());
    }
    let expected: Vec<(bool, u32)> = (0..4).flat_map(|n| [(true, n), (false, n)]).collect();
    assert_eq!(order, expected);
}

#[test]
fn a_busy_viewer_gives_up_the_next_free_place() {
    let mut scheduler = Scheduler::default();
    let busy = scheduler.add_viewer();
    let doc = document();
    let many: Vec<Page> = (0..6).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(busy, &doc, pages(&many, None));
    let first = scheduler.next().expect("a place");
    scheduler.next().expect("a place");
    // Another viewer asks while the busy one holds both places.
    let other = scheduler.add_viewer();
    let other_doc = document();
    scheduler.demand(other, &other_doc, measure());
    scheduler.finish(first.id, Ended::Failed);
    let next = scheduler.next().expect("the free place");
    assert!(Arc::ptr_eq(&next.document, &other_doc));
    assert_eq!(next.work, Work::Measure);
}

#[test]
fn reading_ahead_waits_for_what_any_viewer_shows() {
    let mut scheduler = Scheduler::default();
    let a = scheduler.add_viewer();
    let b = scheduler.add_viewer();
    let (doc_a, doc_b) = (document(), document());
    scheduler.demand(a, &doc_a, pages(&[page(0, 10, 10)], Some(page(1, 10, 10))));
    let shown: Vec<Page> = (0..3).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(b, &doc_b, pages(&shown, None));
    let first = scheduler.next().expect("a's page in sight");
    let second = scheduler.next().expect("b's first page");
    assert_eq!((page_of(&first), page_of(&second)), (0, 0));
    scheduler.finish(first.id, image(0));
    let third = scheduler
        .next()
        .expect("b's second page, before a reads ahead");
    assert!(Arc::ptr_eq(&third.document, &doc_b));
    assert_eq!(page_of(&third), 1);
    scheduler.finish(second.id, image(0));
    scheduler.finish(third.id, image(1));
    let fourth = scheduler.next().expect("b's last page");
    assert!(Arc::ptr_eq(&fourth.document, &doc_b));
    let fifth = scheduler.next().expect("now a reads ahead");
    assert!(Arc::ptr_eq(&fifth.document, &doc_a));
    assert_eq!(page_of(&fifth), 1);
}

#[test]
fn one_page_is_read_ahead_at_a_time() {
    let mut scheduler = Scheduler::default();
    let a = scheduler.add_viewer();
    let b = scheduler.add_viewer();
    let (doc_a, doc_b) = (document(), document());
    scheduler.demand(a, &doc_a, pages(&[], Some(page(1, 10, 10))));
    scheduler.demand(b, &doc_b, pages(&[], Some(page(1, 10, 10))));
    let first = scheduler.next().expect("one page read ahead");
    assert!(
        scheduler.next().is_none(),
        "a second page was read ahead with one already running"
    );
    scheduler.finish(first.id, image(1));
    assert!(scheduler.next().is_some());
}

#[test]
fn a_new_demand_cancels_what_it_no_longer_names() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    let three: Vec<Page> = (0..3).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(viewer, &doc, pages(&three, None));
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    let cancelled = scheduler.demand(
        viewer,
        &doc,
        pages(&[page(1, 10, 10), page(2, 10, 10)], None),
    );
    assert_eq!(cancelled, vec![first.id]);
    // Page 1 is still wanted and keeps running; page 0's place stays taken
    // until its renderer has been stopped.
    assert!(scheduler.next().is_none());
    // An answer that arrives anyway is dropped.
    assert_eq!(scheduler.finish(first.id, image(0)), None);
    let third = scheduler.next().expect("page 2");
    assert_eq!(page_of(&third), 2);
    assert_eq!(scheduler.finish(second.id, image(1)), Some(viewer));
    let taken = scheduler.take(viewer);
    assert!(
        matches!(taken.as_slice(), [Outcome::Rendered(render)] if render.page() == 1),
        "{taken:?}"
    );
}

#[test]
fn answers_no_longer_named_are_dropped() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[page(0, 10, 10)], None));
    let first = scheduler.next().expect("page 0");
    scheduler.finish(first.id, image(0));
    scheduler.demand(viewer, &doc, pages(&[page(1, 10, 10)], None));
    assert!(
        scheduler.take(viewer).is_empty(),
        "a stale page was handed over"
    );
}

#[test]
fn another_document_starts_afresh_even_with_the_same_bytes() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let old = document();
    scheduler.demand(viewer, &old, pages(&[page(0, 10, 10)], None));
    let first = scheduler.next().expect("the old page");
    let new = document();
    assert_eq!(old, new);
    let cancelled = scheduler.demand(viewer, &new, pages(&[page(0, 10, 10)], None));
    assert_eq!(cancelled, vec![first.id]);
    assert_eq!(scheduler.finish(first.id, image(0)), None);
    assert!(scheduler.take(viewer).is_empty());
    let second = scheduler.next().expect("the new document's page");
    assert!(Arc::ptr_eq(&second.document, &new));
}

#[test]
fn failures_are_the_files_when_measuring_and_the_pages_when_drawing() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, measure());
    let measuring = scheduler.next().expect("measure");
    scheduler.finish(measuring.id, Ended::Failed);
    assert_eq!(scheduler.take(viewer), vec![Outcome::FileFailed]);

    scheduler.demand(viewer, &doc, pages(&[page(4, 10, 10)], None));
    let drawing = scheduler.next().expect("page 4");
    scheduler.finish(drawing.id, Ended::Failed);
    assert_eq!(
        scheduler.take(viewer),
        vec![Outcome::PageFailed { page: 4, width: 10 }]
    );
}

#[test]
fn a_renderer_that_cannot_start_makes_the_viewer_unavailable_once() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    let three: Vec<Page> = (0..3).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(viewer, &doc, pages(&three, None));
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    assert_eq!(scheduler.finish(first.id, Ended::NotStarted), Some(viewer));
    assert_eq!(scheduler.finish(second.id, Ended::NotStarted), None);
    assert!(
        scheduler.next().is_none(),
        "page 2 was tried after the renderer failed to start"
    );
    assert_eq!(scheduler.take(viewer), vec![Outcome::Unavailable]);
}

#[test]
fn a_viewer_is_woken_when_its_first_result_waits() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(
        viewer,
        &doc,
        pages(&[page(0, 10, 10), page(1, 10, 10)], None),
    );
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    assert_eq!(scheduler.finish(first.id, image(0)), Some(viewer));
    assert_eq!(scheduler.finish(second.id, image(1)), None, "woken twice");
    assert_eq!(scheduler.take(viewer).len(), 2);
}

#[test]
fn measuring_hands_over_the_page_sizes() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, measure());
    let measuring = scheduler.next().expect("measure");
    assert_eq!(measuring.work, Work::Measure);
    assert_eq!(scheduler.finish(measuring.id, measured()), Some(viewer));
    let taken = scheduler.take(viewer);
    assert!(matches!(taken.as_slice(), [Outcome::Measured(m)] if m.count() == 1));
}

#[test]
fn pending_lists_every_page_request_still_holding_rows() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    let three: Vec<Page> = (0..3).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(viewer, &doc, pages(&three, None));
    let first = scheduler.next().expect("page 0");
    scheduler.next().expect("page 1");
    scheduler.finish(first.id, image(0));
    let mut pending: Vec<u32> = scheduler.pending(viewer).iter().map(|p| p.page).collect();
    pending.sort_unstable();
    // Page 0 waits to be taken, page 1 runs and page 2 waits for a place.
    assert_eq!(pending, vec![0, 1, 2]);
    assert!(scheduler.pending(viewer).iter().all(|p| p.rows == 11));
    scheduler.take(viewer);
    let mut pending: Vec<u32> = scheduler.pending(viewer).iter().map(|p| p.page).collect();
    pending.sort_unstable();
    assert_eq!(pending, vec![1, 2]);
}

#[test]
fn removing_a_viewer_cancels_its_work_but_its_places_stay_taken_until_stopped() {
    let mut scheduler = Scheduler::default();
    let gone = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(gone, &doc, pages(&[page(0, 10, 10), page(1, 10, 10)], None));
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    let mut cancelled = scheduler.remove_viewer(gone);
    cancelled.sort_unstable();
    assert_eq!(cancelled, vec![first.id, second.id]);
    let other = scheduler.add_viewer();
    let other_doc = document();
    scheduler.demand(other, &other_doc, measure());
    assert!(scheduler.next().is_none());
    assert_eq!(scheduler.finish(first.id, Ended::Cancelled), None);
    assert!(scheduler.next().is_some());
}

#[test]
fn the_last_cancelled_page_wakes_a_viewer_waiting_for_its_pixels() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[half(0), half(1)], None));
    let first = scheduler.next().unwrap();
    let second = scheduler.next().unwrap();
    // Both targets have changed. The new targets cannot be planned until
    // the superseded requests let go of their pixels.
    assert_eq!(
        scheduler.demand(viewer, &doc, pages(&[], None)),
        [first.id, second.id]
    );
    assert_eq!(scheduler.pending(viewer).len(), 2);
    assert_eq!(scheduler.finish(first.id, Ended::Cancelled), None);
    assert_eq!(scheduler.pending(viewer).len(), 1);
    let wake = scheduler.finish(second.id, image(1));
    assert!(scheduler.pending(viewer).is_empty());
    assert!(
        scheduler.take(viewer).is_empty(),
        "the obsolete image arrived"
    );
    assert_eq!(
        wake,
        Some(viewer),
        "nothing else can wake the viewer to replan"
    );
    scheduler.demand(viewer, &doc, pages(&[half(2)], None));
    let replacement = scheduler.next().unwrap();
    assert_eq!(page_of(&replacement), 2);
    assert_eq!(scheduler.finish(replacement.id, image(2)), Some(viewer));
    assert!(matches!(scheduler.take(viewer).as_slice(), [Outcome::Rendered(r)] if r.page()==2));
}

#[test]
fn a_missing_renderer_ends_the_document_even_if_another_page_is_running() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[half(0), half(1)], None));
    let first = scheduler.next().unwrap();
    let second = scheduler.next().unwrap();
    assert_eq!(scheduler.finish(second.id, Ended::NotStarted), Some(viewer));
    assert_eq!(scheduler.take(viewer), [Outcome::Unavailable]);
    assert_eq!(
        scheduler.finish(first.id, image(0)),
        None,
        "late reply after Unavailable"
    );
    assert!(scheduler.take(viewer).is_empty());
    scheduler.demand(viewer, &doc, pages(&[half(2)], None));
    assert!(
        scheduler.next().is_none(),
        "redraw retried the same document"
    );
    scheduler.clear(viewer);
    scheduler.demand(viewer, &doc, measure());
    assert_eq!(scheduler.next().unwrap().work, Work::Measure);
}

#[test]
fn a_missing_renderer_after_an_answer_not_yet_taken_is_handed_over_alone() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    let three: Vec<Page> = (0..3).map(|n| page(n, 10, 10)).collect();
    scheduler.demand(viewer, &doc, pages(&three, None));
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    assert_eq!(scheduler.finish(first.id, image(0)), Some(viewer));
    let third = scheduler.next().expect("page 2, in page 0's place");
    // The viewer hasn't yet taken page 0, for which it was woken, when
    // page 2's renderer fails to start; page 1's is still running.
    assert_eq!(scheduler.finish(third.id, Ended::NotStarted), None);
    assert_eq!(scheduler.stops(), [second.id], "page 1 wasn't stopped");
    assert!(scheduler.stops().is_empty(), "page 1 was stopped twice");
    // Page 1 keeps its rows until its renderer has been stopped.
    assert_eq!(scheduler.pending(viewer).len(), 1);
    assert_eq!(scheduler.take(viewer), [Outcome::Unavailable]);
    assert_eq!(scheduler.finish(second.id, image(1)), None);
    assert!(scheduler.take(viewer).is_empty());
    assert!(scheduler.pending(viewer).is_empty());
}

#[test]
fn letting_go_of_cancelled_pages_wakes_nothing_after_a_clear_or_for_another_document() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    scheduler.demand(viewer, &doc, pages(&[half(0)], None));
    let first = scheduler.next().expect("page 0");
    assert_eq!(scheduler.clear(viewer), [first.id]);
    assert_eq!(scheduler.finish(first.id, Ended::Cancelled), None);

    scheduler.demand(viewer, &doc, pages(&[half(0)], None));
    let second = scheduler.next().expect("page 0 again");
    let other = document();
    assert_eq!(
        scheduler.demand(viewer, &other, pages(&[], None)),
        [second.id]
    );
    assert_eq!(scheduler.finish(second.id, Ended::Cancelled), None);
}

#[test]
fn letting_go_of_a_cancelled_page_wakes_nothing_while_something_else_will() {
    let mut scheduler = Scheduler::default();
    let viewer = scheduler.add_viewer();
    let doc = document();
    // Another page is still running, and its answer will wake the viewer.
    scheduler.demand(viewer, &doc, pages(&[half(0), half(1)], None));
    let first = scheduler.next().expect("page 0");
    let second = scheduler.next().expect("page 1");
    assert_eq!(
        scheduler.demand(viewer, &doc, pages(&[half(1)], None)),
        [first.id]
    );
    assert_eq!(scheduler.finish(first.id, Ended::Cancelled), None);
    assert_eq!(scheduler.finish(second.id, image(1)), Some(viewer));
    scheduler.take(viewer);

    // A page waits to run, and its answer will wake the viewer.
    scheduler.demand(viewer, &doc, pages(&[half(2), half(3)], None));
    let third = scheduler.next().expect("page 2");
    let fourth = scheduler.next().expect("page 3");
    let cancelled = scheduler.demand(viewer, &doc, pages(&[sliver(4)], None));
    assert_eq!(cancelled, [third.id, fourth.id]);
    assert_eq!(scheduler.finish(third.id, Ended::Cancelled), None);
    assert_eq!(scheduler.finish(fourth.id, Ended::Cancelled), None);
    let fifth = scheduler.next().expect("page 4");
    assert_eq!(scheduler.finish(fifth.id, image(4)), Some(viewer));
}

#[test]
fn a_page_named_twice_is_asked_for_once() {
    let twice = pages(&[page(0, 10, 10), page(0, 10, 10)], Some(page(0, 10, 10)));
    assert_eq!(twice.len(), 1);
    assert!(!twice[0].ahead);
}
