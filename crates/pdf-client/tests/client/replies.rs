//! Every reply is checked before the app sees it. A renderer that answers
//! wrongly, exits badly or runs too long fails its own request only, as a
//! file failure while measuring and a page failure while drawing, and the
//! next request still works.

use crate::support::{LONG, SHORT, Scratch, Watch, describe, document, large_document, rendered};
use alfonso_pdf_client::{Demand, Outcome, Page};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// The page count the render requests here give.
const COUNT: u32 = 10;

/// Page 0 asked for 50 pixels wide, expected to be 100 rows tall.
const PAGE: Page = Page {
    page: 0,
    width: 50,
    height: 100,
};

/// What the stand-in answers for document B, the good request after each
/// failure.
const GOOD: &str = "B m measure 612x792\nB 0 render 10 100\n";

fn draw() -> Demand {
    Demand::Pages {
        count: COUNT,
        visible: vec![PAGE],
        ahead: None,
    }
}

/// What came of one request for document A.
struct Run {
    outcome: Outcome,
    took: Duration,
    scratch: Scratch,
}

/// Asks for `demand` of `document` from a stand-in following `script`
/// with `deadline`, then checks that the same request for document B, on
/// a stand-in that answers well, succeeds on the same viewer.
#[track_caller]
fn run(script: &str, document_a: &Arc<Vec<u8>>, demand: &Demand, deadline: Duration) -> Run {
    let scratch = Scratch::new(script);
    let service = scratch.service(deadline);
    let watch = Watch::new(&service);
    let start = Instant::now();
    watch
        .viewer
        .demand(document_a, demand.clone())
        .expect("a valid demand");
    let outcome = watch.next();
    let took = start.elapsed();
    scratch.script(GOOD);
    watch
        .viewer
        .demand(&document("B"), demand.clone())
        .expect("a valid demand");
    let after = watch.next();
    let good = match demand {
        Demand::Measure => matches!(after, Outcome::Measured(_)),
        Demand::Pages { .. } => rendered(&after, COUNT, 0),
    };
    assert!(good, "the next request failed: {:?}", describe(&after));
    Run {
        outcome,
        took,
        scratch,
    }
}

#[test]
fn a_bad_measure_reply_or_exit_fails_the_file() {
    for (why, actions) in [
        ("a reply cut short", "measure 612x792 cut 20"),
        ("more after the reply", "measure 612x792 extra"),
        ("an unknown codec version", "measure 612x792 version 2"),
        (
            "a stated length the pages disagree with",
            "measure 612x792 length 40",
        ),
        ("a page image instead", "render-as 1 0 1 1"),
        ("no reply", "exit 0"),
        (
            "a failed exit after a good reply",
            "measure 612x792 send exit 3",
        ),
        ("a failed exit", "exit 4"),
        ("being killed", "abort"),
    ] {
        let run = run(
            &format!("A m {actions}"),
            &document("A"),
            &Demand::Measure,
            LONG,
        );
        assert_eq!(run.outcome, Outcome::FileFailed, "{why}");
    }
}

#[test]
fn a_page_reply_must_match_the_request_within_a_row() {
    for height in [99, 100, 101] {
        let run = run(
            &format!("A 0 render 10 {height}"),
            &document("A"),
            &draw(),
            LONG,
        );
        match run.outcome {
            Outcome::Rendered(image) => {
                assert_eq!(
                    (image.count(), image.page(), image.width(), image.height()),
                    (COUNT, 0, 50, height)
                );
                assert_eq!(image.rgba().len(), 50 * height as usize * 4);
            }
            other => panic!("{height} rows: {:?}", describe(&other)),
        }
    }
    let failed = Outcome::PageFailed { page: 0, width: 50 };
    for (why, actions) in [
        ("two rows short", "render 10 98"),
        ("two rows over", "render 10 102"),
        ("another width", "render-as 10 0 49 100"),
        ("another page", "render-as 10 1 50 100"),
        ("another page count", "render-as 9 0 50 100"),
        ("a transparent pixel", "render 10 100 clear"),
        ("a reply cut short", "render 10 100 cut 100"),
        (
            "a stated length past every limit",
            "render 10 100 length 4294967295",
        ),
        ("more after the reply", "render 10 100 extra"),
        ("an unknown codec version", "render 10 100 version 9"),
        ("page sizes instead", "measure 612x792"),
        (
            "a failed exit after a good reply",
            "render 10 100 send exit 4",
        ),
        ("being killed", "abort"),
    ] {
        let run = run(&format!("A 0 {actions}"), &document("A"), &draw(), LONG);
        assert_eq!(run.outcome, failed, "{why}");
    }
}

#[test]
fn a_late_reply_within_the_deadline_is_taken() {
    let run = run(
        "A m sleep 300 measure 612x792",
        &document("A"),
        &Demand::Measure,
        SHORT,
    );
    assert!(matches!(run.outcome, Outcome::Measured(_)));
}

#[test]
fn a_renderer_still_running_at_the_deadline_is_stopped_and_fails_its_request() {
    let small = document("A");
    // Far more than a pipe holds, so writing it blocks on a renderer that
    // never reads.
    let large = large_document("A", 8 << 20);
    for (why, script, document, demand) in [
        ("never answers", "A m alive hang", &small, Demand::Measure),
        (
            "never reads its input",
            "@start alive hang",
            &large,
            Demand::Measure,
        ),
        (
            "stops partway through its reply",
            "A m alive measure 612x792 cut 12 send hang",
            &small,
            Demand::Measure,
        ),
        (
            "answers but keeps its output open",
            "A m alive measure 612x792 send hang",
            &small,
            Demand::Measure,
        ),
        (
            "answers and closes its output but never exits",
            "A m alive measure 612x792 send close hang",
            &small,
            Demand::Measure,
        ),
        (
            "answers too late",
            "A m alive sleep 3000 measure 612x792",
            &small,
            Demand::Measure,
        ),
        ("never draws the page", "A 0 alive hang", &small, draw()),
    ] {
        let run = run(script, document, &demand, SHORT);
        let expected = match demand {
            Demand::Measure => Outcome::FileFailed,
            Demand::Pages { .. } => Outcome::PageFailed { page: 0, width: 50 },
        };
        assert_eq!(run.outcome, expected, "{why}");
        assert!(run.took >= SHORT, "{why}: failed after {:?}", run.took);
        assert!(
            run.took < SHORT + Duration::from_secs(10),
            "{why}: failed only after {:?}",
            run.took
        );
        // The renderer the request started has been stopped.
        assert_eq!(run.scratch.started(), 1, "{why}");
        assert_eq!(run.scratch.alive(), 0, "{why}: the renderer still runs");
    }
}
