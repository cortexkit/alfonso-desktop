//! What the stand-in renderer records in `trace` of how each run ended, so
//! that a test whose renderer failed early can say why. The client reports
//! a renderer it couldn't start as [`Outcome::Unavailable`], and one that
//! started and then ended without a valid answer as
//! [`Outcome::PageFailed`]; the trace tells apart the ways a started
//! stand-in can end.

use crate::support::{LONG, Scratch, Watch, describe, document};
use alfonso_pdf_client::{Demand, Outcome, Page};

/// Asks `scratch`'s renderer for page 0 of document A and returns the
/// result.
fn first_page(scratch: &Scratch) -> Outcome {
    let service = scratch.service(LONG);
    let watch = Watch::new(&service);
    watch
        .viewer
        .demand(
            &document("A"),
            Demand::Pages {
                count: 10,
                visible: vec![Page {
                    page: 0,
                    width: 50,
                    height: 100,
                }],
                ahead: None,
            },
        )
        .expect("a valid demand");
    watch.next()
}

/// How the one stand-in that ran in `scratch` said it ended: the words
/// after its process id on its `end` line. Fails the test unless the
/// trace holds exactly a `start` and an `end` line from the same process.
#[track_caller]
fn ending(scratch: &Scratch) -> String {
    let trace = scratch.trace();
    let [start, end] = trace.as_slice() else {
        panic!("expected a start and an end: {trace:?}");
    };
    let pid = start
        .strip_prefix("start ")
        .unwrap_or_else(|| panic!("no start line: {trace:?}"));
    end.strip_prefix(&format!("end {pid} "))
        .unwrap_or_else(|| panic!("no end line from the same process: {trace:?}"))
        .to_owned()
}

/// The failure the client reports for page 0 of [`first_page`].
fn page_failed() -> Outcome {
    Outcome::PageFailed { page: 0, width: 50 }
}

#[test]
fn a_renderer_that_answers_records_a_clean_end() {
    let scratch = Scratch::new("A 0 render 10 100");
    let outcome = first_page(&scratch);
    assert!(
        matches!(&outcome, Outcome::Rendered(image) if image.page() == 0),
        "{}",
        describe(&outcome)
    );
    assert_eq!(ending(&scratch), "done 0");
}

#[test]
fn a_scripted_early_exit_is_recorded_with_its_status() {
    let scratch = Scratch::new("A 0 exit 7");
    assert_eq!(first_page(&scratch), page_failed());
    assert_eq!(ending(&scratch), "scripted 7");
}

#[test]
fn a_missing_script_is_recorded_apart_from_a_scripted_exit() {
    let scratch = Scratch::empty();
    scratch.install();
    assert_eq!(first_page(&scratch), page_failed());
    assert_eq!(ending(&scratch), "no-script 90");
}

#[test]
fn a_request_the_script_has_no_line_for_is_recorded() {
    let scratch = Scratch::new("B 0 render 10 100");
    assert_eq!(first_page(&scratch), page_failed());
    assert_eq!(ending(&scratch), "unmatched 92");
}

#[test]
fn a_panic_in_the_stand_in_is_recorded() {
    // `wait` expects the test's release file, which this folder lacks.
    let scratch = Scratch::new("A 0 wait");
    assert_eq!(first_page(&scratch), page_failed());
    assert_eq!(ending(&scratch), "panic");
}

#[test]
fn a_renderer_that_cant_be_started_is_unavailable_and_leaves_no_trace() {
    let scratch = Scratch::empty();
    scratch.script("A 0 render 10 100");
    assert_eq!(first_page(&scratch), Outcome::Unavailable);
    assert_eq!(scratch.trace(), Vec::<String>::new());
}
