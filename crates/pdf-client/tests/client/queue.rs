//! Requests from several previews sharing at most two renderers: only the
//! latest demand of each counts, viewers take turns, and work no longer
//! wanted has its renderer stopped at once.

use crate::support::{LONG, SHORT, Scratch, Watch, describe, document, rendered, summary};
use alfonso_pdf_client::{Demand, Outcome, Page};
use std::{
    fs,
    time::{Duration, Instant},
};

/// Long enough for a renderer that has been told to stop to be gone, and
/// far shorter than [`LONG`], the deadline that would otherwise stop it.
const PROMPTLY: Duration = Duration::from_secs(5);

/// Only for scripts that block after reporting `alive`. Wait for every
/// start record before probing the locks: a renderer creates its marker
/// before it locks it. A wake this early is a failure, not a slow start.
#[track_caller]
fn wait_for_renderers(scratch: &Scratch, watch: &Watch, count: usize) {
    let start = Instant::now();
    loop {
        if scratch.started() == count && scratch.alive() == count {
            return;
        }
        let left = PROMPTLY.saturating_sub(start.elapsed());
        let woke = watch.woken_within(left.min(Duration::from_millis(5)));
        if woke || left.is_zero() {
            let reason = if woke { "early wake" } else { "timeout" };
            let pending = watch.viewer.pending();
            panic!(
                "{reason}: {:?}; expected {count} running renderers after {:?}; log: {:?}, running: {}, pending: {pending:?}, trace: {:?}",
                summary(&watch.viewer.take()),
                start.elapsed(),
                scratch.log(),
                scratch.alive(),
                scratch.trace()
            );
        }
    }
}

#[test]
#[should_panic(expected = "early wake: [\"PageFailed { page: 1, width: 50 }\"]")]
fn an_early_exit_reports_the_failed_page_instead_of_a_startup_timeout() {
    // Let both processes read their requests before triggering the failure.
    // Only page 0 reports `alive`: page 1 must wake the startup waiter instead.
    let scratch = Scratch::new("A 0 alive hang\nA 1 log ready wait exit 1");
    let release = fs::File::create(scratch.path().join("release")).unwrap();
    release.lock().unwrap();
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), pages(10, [0, 1]))
        .expect("a valid demand");
    scratch.wait_for(PROMPTLY, "both page requests before the early exit", |s| {
        s.started() == 1 && s.alive() == 1 && s.log().iter().any(|entry| entry == "ready A 1")
    });
    assert!(!watch.woken_within(Duration::ZERO));
    release.unlock().unwrap();
    wait_for_renderers(&scratch, &watch, 2);
}

fn page(page: u32) -> Page {
    Page {
        page,
        width: 50,
        height: 100,
    }
}

fn pages(count: u32, numbers: impl IntoIterator<Item = u32>) -> Demand {
    Demand::Pages {
        count,
        visible: numbers.into_iter().map(page).collect(),
        ahead: None,
    }
}

#[test]
fn a_page_no_longer_wanted_has_its_renderer_stopped_at_once() {
    let scratch = Scratch::new("A 0 alive hang\nA 1 render 10 100");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    let a = document("A");
    watch
        .viewer
        .demand(&a, pages(10, [0]))
        .expect("a valid demand");
    wait_for_renderers(&scratch, &watch, 1);
    watch
        .viewer
        .demand(&a, pages(10, [1]))
        .expect("a valid demand");
    scratch.wait_for(PROMPTLY, "page 0's renderer to stop", |s| s.alive() == 0);
    assert!(rendered(&watch.next(), 10, 1));
    assert!(watch.outcomes_within(Duration::from_millis(300)).is_empty());
}

#[test]
fn an_answer_for_the_document_shown_before_is_never_handed_over() {
    let scratch = Scratch::new("A 0 sleep 500 render 10 100\nB 0 render 7 100");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), pages(10, [0]))
        .expect("a valid demand");
    watch
        .viewer
        .demand(&document("B"), pages(7, [0]))
        .expect("a valid demand");
    assert!(rendered(&watch.next(), 7, 0));
    // Well past when document A's page would have been ready.
    let late = watch.outcomes_within(Duration::from_secs(1));
    assert!(late.is_empty(), "{:?}", summary(&late));
}

#[test]
fn two_viewers_each_get_only_their_own_results() {
    let scratch = Scratch::new(
        "A m measure 612x792\nB m measure 100x100 200x200\nA 0 render 10 100\nB 1 render 2 100",
    );
    let service = scratch.service(LONG);
    let (one, two) = (Watch::new(&service), Watch::new(&service));
    let (a, b) = (document("A"), document("B"));
    one.viewer
        .demand(&a, Demand::Measure)
        .expect("a valid demand");
    two.viewer
        .demand(&b, Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(one.next(), Outcome::Measured(m) if m.count() == 1));
    assert!(matches!(two.next(), Outcome::Measured(m) if m.count() == 2));
    one.viewer
        .demand(&a, pages(10, [0]))
        .expect("a valid demand");
    two.viewer
        .demand(&b, pages(2, [1]))
        .expect("a valid demand");
    assert!(rendered(&one.next(), 10, 0));
    assert!(rendered(&two.next(), 2, 1));
}

#[test]
fn the_first_free_renderer_goes_to_the_waiting_document() {
    // Both first pages must actually be running before B asks. Hold page 1
    // throughout, so B can't get the second slot and hide a missed turn.
    let scratch = Scratch::new(
        "A 0 log page alive wait exit 1\nA * log page alive hang\nB m log measured measure 612x792",
    );
    let release = fs::File::create(scratch.path().join("release")).unwrap();
    release.lock().unwrap();
    let service = scratch.service(LONG);
    let (stuck, other) = (Watch::new(&service), Watch::new(&service));
    stuck
        .viewer
        .demand(&document("A"), pages(10, 0..6))
        .unwrap();
    wait_for_renderers(&scratch, &stuck, 2);
    let log = scratch.log();
    assert!(log.iter().any(|entry| entry == "page A 0"), "{log:?}");
    assert!(log.iter().any(|entry| entry == "page A 1"), "{log:?}");
    other
        .viewer
        .demand(&document("B"), Demand::Measure)
        .unwrap();
    assert!(!other.woken_within(Duration::ZERO));
    let start = Instant::now();
    release.unlock().unwrap();
    let ready = other.outcomes_within(SHORT * 2);
    assert!(
        matches!(ready.as_slice(), [Outcome::Measured(_)]),
        "B waited {:?}; log {:?}, replies {:?}",
        start.elapsed(),
        scratch.log(),
        summary(&ready)
    );
    assert!(matches!(
        stuck.viewer.take().as_slice(),
        [Outcome::PageFailed { page: 0, width: 50 }]
    ));
    let log = scratch.log();
    let requests: Vec<_> = log.iter().filter(|l| !l.starts_with("live ")).collect();
    assert_eq!(requests[2], "measured B m", "{log:?}");
}

#[test]
fn a_file_whose_pages_all_hang_doesnt_hold_up_another() {
    let scratch = Scratch::new("A * log page alive hang\nB m log measured measure 612x792");
    let service = scratch.service(SHORT);
    let (stuck, other) = (Watch::new(&service), Watch::new(&service));
    let first = Instant::now();
    stuck
        .viewer
        .demand(&document("A"), pages(10, 0..6))
        .expect("a valid demand");
    // Demand reserves both places before it returns. Queue B now, not
    // after observing two processes: by then the first pair could already
    // have timed out and the two we see could be the next pair.
    let start = Instant::now();
    other
        .viewer
        .demand(&document("B"), Demand::Measure)
        .expect("a valid demand");
    // This deadline covers startup too. We check the two processes running
    // together separately, without racing the one-second timeout here.
    assert!(stuck.woken_within(SHORT * 2), "no page timed out");
    assert!(
        first.elapsed() >= SHORT,
        "a page failed before its deadline"
    );
    let b = other.next();
    assert!(
        matches!(&b, Outcome::Measured(measurement) if measurement.count() == 1),
        "B returned {} after {:?}; log: {:?}, running: {}, A replies: {:?}",
        describe(&b),
        start.elapsed(),
        scratch.log(),
        scratch.alive(),
        summary(&stuck.viewer.take())
    );
    // The first place to come free, after one deadline, went to B; A's
    // other four pages would have taken two more.
    let waited = start.elapsed();
    assert!(waited < SHORT * 2, "B waited {waited:?}");
    let failed = stuck.viewer.take();
    assert!(
        (1..=2).contains(&failed.len())
            && failed
                .iter()
                .all(|f| matches!(f, Outcome::PageFailed { page: 0 | 1, .. })),
        "B waited {waited:?}; log {:?}, failures {:?}",
        scratch.log(),
        summary(&failed)
    );
}

#[test]
fn no_more_than_two_renderers_run_at_once() {
    let scratch = Scratch::new("* * alive sleep 100 render 10 100");
    let service = scratch.service(LONG);
    let (one, two) = (Watch::new(&service), Watch::new(&service));
    one.viewer
        .demand(&document("A"), pages(10, 0..5))
        .expect("a valid demand");
    two.viewer
        .demand(&document("B"), pages(10, 0..5))
        .expect("a valid demand");
    one.collect(5);
    two.collect(5);
    let live: Vec<usize> = scratch
        .log()
        .iter()
        .filter_map(|line| line.strip_prefix("live ")?.parse().ok())
        .collect();
    assert_eq!(live.len(), 10, "{live:?}");
    assert!(live.iter().all(|n| *n <= 2), "{live:?}");
    // Two did run at once, so the count could have caught a third.
    assert!(live.contains(&2), "{live:?}");
}

#[test]
fn the_page_read_ahead_is_drawn_too() {
    let scratch = Scratch::new("* * render 10 100");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(
            &document("A"),
            Demand::Pages {
                count: 10,
                visible: vec![page(0)],
                ahead: Some(page(1)),
            },
        )
        .expect("a valid demand");
    let mut drawn: Vec<u32> = watch
        .collect(2)
        .iter()
        .map(|outcome| match outcome {
            Outcome::Rendered(image) => image.page(),
            other => panic!("{:?}", describe(other)),
        })
        .collect();
    drawn.sort_unstable();
    assert_eq!(drawn, [0, 1]);
}

#[test]
fn dropping_a_viewer_stops_its_renderers_at_once_and_frees_their_places() {
    let scratch = Scratch::new("A * alive hang\nB m measure 612x792");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), pages(10, [0, 1]))
        .expect("a valid demand");
    wait_for_renderers(&scratch, &watch, 2);
    let start = Instant::now();
    drop(watch);
    assert!(start.elapsed() < Duration::from_secs(1), "dropping waited");
    scratch.wait_for(PROMPTLY, "the renderers to stop", |s| s.alive() == 0);
    let other = Watch::new(&service);
    other
        .viewer
        .demand(&document("B"), Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(other.next(), Outcome::Measured(_)));
    assert!(start.elapsed() < PROMPTLY * 2);
}

#[test]
fn dropping_the_service_stops_every_renderer() {
    let scratch = Scratch::new("* * alive hang");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), pages(10, [0, 1]))
        .expect("a valid demand");
    wait_for_renderers(&scratch, &watch, 2);
    drop(service);
    scratch.wait_for(PROMPTLY, "the renderers to stop", |s| s.alive() == 0);
    // The viewer outlives the service but gets nothing more.
    watch
        .viewer
        .demand(&document("A"), pages(10, [2]))
        .expect("a valid demand");
    assert!(watch.outcomes_within(Duration::from_millis(300)).is_empty());
    assert_eq!(scratch.started(), 2);
}

#[test]
fn a_page_waits_while_answers_not_yet_taken_hold_the_viewers_pixels() {
    // Pages 0 and 1 each set aside 4,000 × 3,000 pixels, half the viewer's
    // limit; page 2 needs 4,000 × 2 more.
    let half = |number| Page {
        page: number,
        width: 4_000,
        height: 2_999,
    };
    let sliver = Page {
        page: 2,
        width: 4_000,
        height: 1,
    };
    let scratch = Scratch::new("A 0 render 10 2999\nA 1 alive hang\nA 2 log began render 10 1");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(
            &document("A"),
            Demand::Pages {
                count: 10,
                visible: vec![half(0), half(1), sliver],
                ahead: None,
            },
        )
        .expect("a valid demand");
    scratch.wait_for(PROMPTLY, "page 1's renderer to start", |s| s.alive() == 1);
    assert!(
        watch.woken_within(Duration::from_secs(60)),
        "page 0 never came"
    );
    // A place is free, but page 0's answer, not yet taken, and page 1 hold
    // all the viewer's pixels.
    std::thread::sleep(Duration::from_millis(300));
    assert!(scratch.log().iter().all(|l| !l.starts_with("began")));
    let pending: Vec<u32> = watch.viewer.pending().iter().map(|p| p.rows).collect();
    assert_eq!(pending.iter().sum::<u32>(), 3_000 + 3_000 + 2);
    let taken = watch.viewer.take();
    assert!(
        matches!(taken.as_slice(), [Outcome::Rendered(image)] if image.page() == 0),
        "{:?}",
        summary(&taken)
    );
    // Taking it let its pixels go, so page 2 runs.
    let last = watch.next();
    assert!(rendered(&last, 10, 2), "{:?}", describe(&last));
    assert_eq!(scratch.log(), ["live 1", "began A 2"]);
}

#[test]
fn cancelling_the_last_pages_wakes_the_viewer_once_they_have_let_go() {
    let scratch = Scratch::new("A * log page alive hang");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    let a = document("A");
    watch
        .viewer
        .demand(&a, pages(10, [0, 1]))
        .expect("a valid demand");
    wait_for_renderers(&scratch, &watch, 2);
    let log = scratch.log();
    assert!(log.iter().any(|entry| entry == "page A 0"));
    assert!(log.iter().any(|entry| entry == "page A 1"));
    // Neither page is wanted at that size any more, and the new sizes
    // can't be planned until the old requests let go of their rows.
    watch
        .viewer
        .demand(&a, pages(10, []))
        .expect("a valid demand");
    assert!(
        watch.woken_within(PROMPTLY),
        "the viewer wasn't woken to plan again"
    );
    // Both renderers had ended by then, and nothing came of them.
    assert_eq!(scratch.alive(), 0);
    assert!(watch.viewer.pending().is_empty());
    let taken = watch.viewer.take();
    assert!(taken.is_empty(), "{:?}", summary(&taken));
    assert!(
        !watch.woken_within(Duration::from_millis(300)),
        "woken more than once"
    );
}

#[test]
fn clearing_a_viewer_wakes_nothing_when_its_pages_let_go() {
    let scratch = Scratch::new("A * alive hang");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(&document("A"), pages(10, [0, 1]))
        .expect("a valid demand");
    wait_for_renderers(&scratch, &watch, 2);
    watch.viewer.clear();
    scratch.wait_for(PROMPTLY, "the renderers to stop", |s| s.alive() == 0);
    assert!(!watch.woken_within(Duration::from_millis(300)));
}

#[test]
fn a_renderer_gone_partway_through_a_document_ends_it_until_it_is_opened_again() {
    let scratch =
        Scratch::new("A 0 alive hang\nA 1 log began sleep 500 render 10 100\nA m measure 612x792");
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    let a = document("A");
    watch
        .viewer
        .demand(&a, pages(10, [0, 1, 2]))
        .expect("a valid demand");
    scratch.wait_for(PROMPTLY, "pages 0 and 1 to start", |s| {
        s.alive() == 1 && s.log().iter().any(|line| line == "began A 1")
    });
    // Moved away while pages 0 and 1 run, so page 2, which waits for page
    // 1's place, can't be started. (A running program may be renamed on
    // every system.)
    let moved = scratch.program.with_extension("moved");
    fs::rename(&scratch.program, &moved).expect("move the renderer away");
    // Page 1 answers; before its answer is taken, page 2 fails to start,
    // and page 0's renderer is stopped then, long before its deadline.
    scratch.wait_for(PROMPTLY, "page 0's renderer to be stopped", |s| {
        s.alive() == 0
    });
    let taken = watch.viewer.take();
    assert!(
        matches!(taken.as_slice(), [Outcome::Unavailable]),
        "{:?}",
        summary(&taken)
    );
    // Nothing more comes of the document, not even when it is drawn again.
    watch
        .viewer
        .demand(&a, pages(10, [3]))
        .expect("a valid demand");
    let later = watch.outcomes_within(Duration::from_millis(500));
    assert!(later.is_empty(), "{:?}", summary(&later));
    assert!(watch.viewer.pending().is_empty());
    // Opened again, with the renderer back, the document starts afresh.
    fs::rename(&moved, &scratch.program).expect("put the renderer back");
    watch.viewer.clear();
    watch
        .viewer
        .demand(&a, Demand::Measure)
        .expect("a valid demand");
    assert!(matches!(watch.next(), Outcome::Measured(_)));
}
