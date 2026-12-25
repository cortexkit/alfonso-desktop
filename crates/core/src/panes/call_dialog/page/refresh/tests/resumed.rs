//! A web search resumed after its spending card was approved, as Chat Views
//! recorded it (`fixtures/phone-reader-search-views-v2`): its input names
//! only the resume, its view has a summary and no page, and only its own
//! record names its query. The records replies are the recorded ones for
//! all eleven calls of the chat; each read here names the one call.

use super::*;

fn v2(name: &str) -> Vec<u8> {
    fixture("phone-reader-search-views-v2", name)
}

const RESUMED: &str = "sample-web-card-resume";

fn call(key: &str) -> Call {
    call_of(&v2("00-page"), key)
}

fn views_of(call: &Call) -> Read {
    Read::Views(vec![call.pin.clone()], BTreeMap::new())
}

fn records_of(call: &str) -> Read {
    Read::Records(key(), vec![call.into()])
}

fn calls_notice(calls: &[&str]) -> Vec<u8> {
    bytes(json!({ "callKeys": calls }))
}

fn query(window: &Window) -> Option<&Value> {
    window
        .display
        .record(&key(), RESUMED)
        .and_then(|record| record.record.as_ref())
        .or_else(|| window.display.kept_start(&key(), RESUMED))
        .map(|facts| &facts["query"])
}

/// The resumed search opened, its view answered: its records are due once,
/// as a read the page does not wait for.
fn opened() -> Window {
    let resumed = call(RESUMED);
    assert_eq!(resumed.input.len(), 1, "the input names only the resume");
    let mut window = Window::open(key(), resumed.clone());
    assert_eq!(window.due(), [views_of(&resumed)]);
    window.landed_cleanly(&views_of(&resumed), &v2("01-views"));
    assert!(
        window.listening(),
        "no record is held, so the chat's watch is wanted"
    );
    let due = window.dispatch();
    assert_eq!(
        due.iter().map(|due| &due.read).collect::<Vec<_>>(),
        [&records_of(RESUMED)]
    );
    assert!(due[0].refresh, "the View never waits for the stored query");
    assert!(!window.opening.reading(&window.display));
    window
}

#[test]
fn a_resumed_search_reads_its_own_records_until_its_final_record_settles() {
    let mut window = opened();
    window.landed_cleanly(&records_of(RESUMED), &v2("02-records-running"));
    assert_eq!(
        query(&window),
        Some(&json!("recent public library opening times"))
    );
    assert!(window.display.kept_start(&key(), RESUMED).is_some());
    assert_eq!(window.due(), []);
    assert!(window.listening());

    // The watch opens with a frame naming no call: one catch-up read.
    window.frame(&calls_notice(&[]));
    assert_eq!(window.due(), [records_of(RESUMED)]);
    window.landed_cleanly(&records_of(RESUMED), &v2("02-records-running"));
    assert_eq!(window.due(), []);

    // Notices of other calls, and of another view's pin, ask for nothing.
    window.frame(&calls_notice(&[
        "sample-web-results",
        "sample-web-card-pending",
    ]));
    window.frame(&bytes(json!({ "pins": [call("sample-code-results").pin] })));
    for _ in 0..8 {
        assert_eq!(window.due(), []);
    }

    // Its own notice reads it once more: the final record stands.
    window.frame(&calls_notice(&[RESUMED]));
    assert_eq!(window.due(), [records_of(RESUMED)]);
    window.landed_cleanly(&records_of(RESUMED), &v2("03-records-finished"));
    let record = window.display.record(&key(), RESUMED).unwrap();
    assert_eq!(record.record.as_ref().unwrap()["outcome"], "success");
    assert!(window.display.kept_start(&key(), RESUMED).is_none());
    assert!(!window.listening(), "a settled record ends the watch's use");

    // A start served late, by a reply sent after the final one, changes
    // nothing, and no later notice reads the settled record again.
    let errors = window
        .display
        .land_bytes(&records_of(RESUMED), Ok(&v2("02-records-running")));
    assert!(errors.is_empty(), "{errors:?}");
    assert!(window.display.kept_start(&key(), RESUMED).is_none());
    assert_eq!(
        query(&window),
        Some(&json!("recent public library opening times"))
    );
    window.frame(&calls_notice(&[RESUMED]));
    window.frame(&calls_notice(&[]));
    assert_eq!(window.due(), []);
    assert!(!window.listening());
}

#[test]
fn a_resumed_search_never_reads_a_detail_or_a_template() {
    let mut window = opened();
    let mut asked = vec![records_of(RESUMED)];
    window.landed_cleanly(&records_of(RESUMED), &v2("02-records-running"));
    for frame in [
        calls_notice(&[RESUMED]),
        bytes(json!({ "callKey": RESUMED, "liveSeq": 3 })),
        calls_notice(&[]),
    ] {
        window.frame(&frame);
        let due = window.due();
        for read in &due {
            window.landed_cleanly(read, &v2("02-records-running"));
        }
        asked.extend(due);
    }
    window.opening.reentered();
    asked.extend(window.due());
    assert!(
        asked
            .iter()
            .all(|read| matches!(read, Read::Records(..) | Read::Views(..))),
        "{asked:?}"
    );
    assert!(window.errors().is_empty());
}

#[test]
fn a_read_lost_with_its_link_is_asked_for_again_and_a_failure_names_no_query() {
    let mut window = opened();
    window.opening.relinked();
    // The read on the old link never lands.
    window.on_the_way.clear();
    assert_eq!(window.due(), [records_of(RESUMED)]);
    window.land(
        &records_of(RESUMED),
        Err("The link to the computer dropped."),
    );
    assert_eq!(query(&window), None);
    assert_eq!(window.errors().len(), 1, "kept apart from the page");
    assert_eq!(window.due(), [], "a failure asks for nothing more");
}

#[test]
fn a_settled_record_already_held_is_not_read_again_when_opened() {
    // A window opening the call again holds what the call cache kept.
    let resumed = call(RESUMED);
    let mut window = Window::open(key(), resumed.clone());
    window
        .display
        .land_bytes(&views_of(&resumed), Ok(&v2("01-views")));
    window
        .display
        .land_bytes(&records_of(RESUMED), Ok(&v2("03-records-finished")));
    assert_eq!(window.due(), []);
    assert!(!window.listening());
}

#[test]
fn other_searches_keep_reading_their_view_alone() {
    // A search with its query, the refused one it resumed, and a code
    // search, each opened: their views have no page, so nothing else.
    for key in [
        "sample-web-results",
        "sample-web-card-pending",
        "sample-code-results",
    ] {
        let searched = call(key);
        let mut window = Window::open(super::key(), searched.clone());
        assert_eq!(window.due(), [views_of(&searched)]);
        window.landed_cleanly(&views_of(&searched), &v2("01-views"));
        window.frame(&calls_notice(&[key]));
        assert_eq!(window.due(), [], "{key}");
        assert!(!window.listening(), "{key}");
    }
    // The resumed input under another tool's pin is not a resumed search.
    let mut wrong = call(RESUMED);
    wrong.pin = call("sample-code-results").pin;
    let mut window = Window::open(key(), wrong.clone());
    assert_eq!(window.due(), [views_of(&wrong)]);
    window.landed_cleanly(&views_of(&wrong), &v2("01-views"));
    assert_eq!(window.due(), []);
    assert!(!window.listening());
}
