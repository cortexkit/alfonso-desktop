//! A web search resumed after its spending card was approved, as Chat Views
//! recorded it (`fixtures/phone-reader-search-views-v2`): its input names
//! only the resume, its view has a summary and no page, and only its own
//! record names its query.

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

fn query(window: &Window) -> Option<&Value> {
    window
        .display
        .record(&key(), RESUMED)
        .and_then(|record| record.record.as_ref())
        .or_else(|| window.display.kept_start(&key(), RESUMED))
        .map(|facts| &facts["query"])
}

#[test]
fn a_resumed_search_names_its_query_from_its_entry_and_reads_nothing_for_it() {
    let resumed = call(RESUMED);
    assert_eq!(resumed.input.len(), 1, "the input names only the resume");
    let mut window = Window::open(key(), resumed.clone());
    assert_eq!(window.due(), [views_of(&resumed)]);
    window.landed_cleanly(&views_of(&resumed), &v2("01-views"));
    assert!(window.can_change(), "no record is held");
    assert_eq!(query(&window), None);
    assert!(!window.opening.reading(&window.display));

    let words = json!("recent public library opening times");
    window.entry_as(&v2("02-records-running"));
    assert!(window.display.kept_start(&key(), RESUMED).is_some());
    assert_eq!(query(&window), Some(&words));
    assert!(window.can_change());
    window.entry_as(&v2("03-records-finished"));
    assert!(window.display.kept_start(&key(), RESUMED).is_none());
    assert_eq!(query(&window), Some(&words));
    assert!(!window.can_change(), "its record is settled");
    assert_eq!(window.due(), []);

    // Coming back to it checks the view, and never reads a detail or a template.
    window.opening.reentered();
    let again = window.due();
    assert!(matches!(again[..], [Read::Views(..)]), "{again:?}");
    assert!(window.errors().is_empty());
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
        window.entry(json!({"detail": true, "record": {"outcome": "success"}}));
        assert_eq!(window.due(), [], "{key}");
        assert!(!window.can_change(), "{key}");
    }
    // The resumed input under another tool's pin is not a resumed search.
    let mut wrong = call(RESUMED);
    wrong.pin = call("sample-code-results").pin;
    let mut window = Window::open(key(), wrong.clone());
    assert_eq!(window.due(), [views_of(&wrong)]);
    window.landed_cleanly(&views_of(&wrong), &v2("01-views"));
    assert_eq!(window.due(), []);
    assert!(!window.can_change());
}
