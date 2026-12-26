//! A call's start record: what its provider serves while
//! the call runs, before the record takes its place.
//! The replies are Chat Views' `phone-reader-tool-live-v1`, or built in its
//! shape where a case needs one it never recorded.

use super::tests::template_document;
use super::tests::tree_json;
use super::*;

const CALL: &str = "ck_test";

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-tool-live-v1")
            .join(format!("{name}.json")),
    )
    .unwrap()
}
fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}
fn the_call() -> Call {
    let messages = super::super::transcript::page_messages(&sample("01-page"));
    let calls: Vec<_> = messages
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 1);
    calls.into_iter().next().unwrap()
}
fn detail_read() -> Read {
    Read::Detail(key(), CALL.into())
}
fn reply(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": result })).unwrap()
}
/// A records reply for the call with no record yet, serving `start`.
fn running(start: Value) -> Vec<u8> {
    reply(json!({"calls":{"ck_test":{"detail":false,"start":start}},"loadingWindowMs":5000}))
}
fn start(state: &ToolDisplay) -> Option<Value> {
    state.kept_start(&key(), CALL).cloned()
}
fn exit_code(state: &ToolDisplay) -> Option<Value> {
    state
        .record(&key(), CALL)
        .and_then(|record| record.record.as_ref())
        .map(|record| record["exitCode"].clone())
}
fn described(text: &str) -> Option<Value> {
    Some(json!({ "description": text }))
}

#[test]
fn a_start_stands_only_until_the_record_and_never_comes_back() {
    let mut state = ToolDisplay::default();
    assert!(
        state
            .land_records(&key(), &sample("05-records-running"))
            .is_empty()
    );
    assert_eq!(start(&state), described("Run the module tests"));
    assert_eq!(
        state.record(&key(), CALL),
        Some(&Record {
            record: None,
            completion: None,
            detail: false
        }),
        "a start is not a record, a completion or a detail"
    );

    // A start that is not an object can't be read, and the last good one
    // stays; a newer readable one replaces it.
    for unreadable in [json!("Run"), json!(["Run"]), json!(1), Value::Null] {
        assert!(
            state
                .land_records(&key(), &running(unreadable.clone()))
                .is_empty()
        );
        assert_eq!(
            start(&state),
            described("Run the module tests"),
            "{unreadable}"
        );
    }
    state.land_records(&key(), &running(json!({"description":"Run again"})));
    assert_eq!(start(&state), described("Run again"));

    assert!(
        state
            .land_records(&key(), &sample("09-records-ended"))
            .is_empty()
    );
    assert_eq!(start(&state), None, "the record replaces the start");
    assert_eq!(exit_code(&state), Some(json!(0)));

    // A late snapshot still serving the start.
    state.land_records(&key(), &sample("05-records-running"));
    assert_eq!(start(&state), None, "a late snapshot");
    assert_eq!(exit_code(&state), Some(json!(0)));
}

/// A view that grew makes the held record be read once more. A reply that
/// serves only the start then neither takes the record away nor brings the
/// start back.
#[test]
fn a_pin_refresh_keeps_the_record_and_its_start_away() {
    let call = the_call();
    let mut state = ToolDisplay::default();
    let views = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    assert!(state.land_bytes(&views, Ok(&sample("02-views"))).is_empty());
    state.land_records(&key(), &sample("05-records-running"));
    state.land_records(&key(), &sample("09-records-ended"));
    let mut grown: Value = serde_json::from_slice(&sample("02-views")).unwrap();
    grown["result"]["views"][&call.pin]["templateRevision"] = json!(2);
    assert!(
        state
            .land_bytes(&views, Ok(&serde_json::to_vec(&grown).unwrap()))
            .is_empty()
    );
    state.land_records(&key(), &sample("05-records-running"));
    assert_eq!(exit_code(&state), Some(json!(0)), "the record stays");
    assert_eq!(start(&state), None, "the start stays away");
}

#[test]
fn a_final_member_beats_a_provisional_one_served_beside_it() {
    let both = reply(
        json!({"calls":{"ck_test":{"detail":true,"record":{"exitCode":0},"start":{"description":"Run"}}},"loadingWindowMs":5000}),
    );
    assert!(records(&both).unwrap().starts.is_empty());
    for held_first in [false, true] {
        let mut state = ToolDisplay::default();
        if held_first {
            state.land_records(&key(), &sample("05-records-running"));
        }
        assert!(state.land_records(&key(), &both).is_empty());
        assert_eq!(start(&state), None, "held first: {held_first}");
        assert_eq!(exit_code(&state), Some(json!(0)));
    }
}

#[test]
fn a_bad_member_does_not_cost_its_readable_siblings() {
    let mut state = ToolDisplay::default();
    let errors = state.land_records(
        &key(),
        &reply(json!({"calls":{
            "ck_a":{"detail":true,"start":"not an object"},
            "ck_b":{"detail":false,"start":{"description":"b"}},
            "ck_c":{"detail":"no","start":{"description":"c"}},
            "ck_d":{"detail":false,"record":{"exitCode":0},"completion":{"durationMs":5}},
        },"loadingWindowMs":5000})),
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("ck_c"), "{errors:?}");
    let kept = |call: &str| state.record(&key(), call);
    assert!(kept("ck_a").is_some_and(|record| record.detail));
    assert_eq!(state.kept_start(&key(), "ck_a"), None);
    assert_eq!(state.kept_start(&key(), "ck_b").cloned(), described("b"));
    assert!(kept("ck_c").is_none(), "an unreadable row is left out");
    assert_eq!(state.kept_start(&key(), "ck_c"), None, "and its start too");
    assert!(kept("ck_d").is_some_and(|record| record.record.is_some()));

    let detail = |call: &str| Read::Detail(key(), call.into());
    assert!(
        state
            .land_bytes(
                &detail("ck_a"),
                Ok(&reply(json!({"detail":{"output":"a"}})))
            )
            .is_empty()
    );
    assert_eq!(
        state.kept_detail(&key(), "ck_a"),
        Some(&json!({"output":"a"}))
    );
}

/// The words a row's header and badges, or a page's text, show in order,
/// and how many of its slots wait for a value.
fn words(display: Display) -> (Vec<String>, usize) {
    fn walk(node: &Value, out: &mut Vec<String>) {
        for prop in ["title", "text"] {
            if let Some(text) = node["p"][prop].as_str() {
                out.push(text.into());
            }
        }
        for child in node["k"].as_array().into_iter().flatten() {
            walk(child, out);
        }
    }
    let Display::Rich { tree, slots } = display else {
        panic!("a provider display, not {display:?}")
    };
    let mut out = Vec::new();
    walk(&tree_json(&tree), &mut out);
    (out, slots.len())
}

#[test]
fn the_recorded_page_shows_the_detail_while_the_row_waits_for_the_exit_code() {
    let mut state = ToolDisplay::default();
    let call = the_call();
    let read = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    assert!(state.land_bytes(&read, Ok(&sample("02-views"))).is_empty());
    let Some(PinView::View(view)) = state.views.get(&call.pin).cloned() else {
        panic!("missing view")
    };
    for (name, digest) in [
        ("12-template-row", view.row.unwrap()),
        ("13-template-page", view.page.unwrap()),
    ] {
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/phone-reader-tool-live-v2")
                .join(format!("{name}.json")),
        )
        .unwrap();
        assert!(
            state
                .land_bytes(&Read::Template(digest), Ok(&bytes))
                .is_empty()
        );
    }
    let running = sample("05-records-running");
    assert!(state.land_records(&key(), &running).is_empty());
    let row = |s: &ToolDisplay| words(s.row(&key(), &call, 0, "UTC"));
    let page = |s: &ToolDisplay| words(s.page(&key(), &call, None, 0, "UTC")).0;
    assert_eq!(row(&state), (vec!["cargo test".into()], 1));
    assert_eq!(
        page(&state),
        [""],
        "the page names `live` and finds nothing"
    );
    assert!(
        state
            .land_records(&key(), &sample("09-records-ended"))
            .is_empty()
    );
    assert_eq!(row(&state), (vec!["cargo test".into(), "Done".into()], 0));
    assert_eq!(
        page(&state),
        [""],
        "the page names `live` and finds nothing"
    );
    assert!(
        state
            .land_bytes(&detail_read(), Ok(&sample("11-detail")))
            .is_empty()
    );
    // An answer without a detail that comes late takes nothing away.
    assert!(
        state
            .land_bytes(&detail_read(), Ok(&reply(json!({}))))
            .is_empty()
    );
    assert_eq!(
        page(&state),
        ["running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n"]
    );
}

/// A provider may write a row and a page that read the start record, and some
/// published pages name live output, which no provider writes. Chat Views published
/// no such row, so these test templates are read by their digest, as a published one
/// is. A row reads the view only inside its one slot, which waits while what it needs
/// is absent.
#[test]
fn a_row_shows_the_start_and_a_template_that_names_live_output_finds_none() {
    let (start_row, start_row_bytes) = template_document(
        "tool_row",
        "<ToolHeader icon=\"terminal\" title={input.command}>\n<Slot width=\"short\" needs={view.start}>\n<Badge text={view.start.description} />\n</Slot>\n</ToolHeader>\n",
    );
    let (page, page_bytes) = template_document(
        "tool_page",
        "<TextContent text={view.start.description ?? \"no start\"} />\n<TextContent text={view.live.output ?? \"no live output\"} />\n<TextContent text={view.detail.output ?? \"no detail\"} />\n",
    );
    let call = the_call();
    let mut views: Value = serde_json::from_slice(&sample("02-views")).unwrap();
    views["result"]["views"][&call.pin]["row"] = json!(start_row);
    views["result"]["views"][&call.pin]["page"] = json!(page);
    let mut state = ToolDisplay::default();
    let read = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    let views = serde_json::to_vec(&views).unwrap();
    assert!(state.land_bytes(&read, Ok(&views)).is_empty());
    for (digest, bytes) in [(&start_row, &start_row_bytes), (&page, &page_bytes)] {
        let read = Read::Template(digest.clone());
        assert!(state.land_bytes(&read, Ok(bytes)).is_empty());
    }
    let done = "running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n";
    let waiting = || (vec![String::from("cargo test")], 1);
    let started = || {
        let title = "cargo test".to_owned();
        (vec![title, "Run the module tests".into()], 0)
    };
    for (name, start_shown, page_shown) in [
        (None, waiting(), ["no start", "no live output", "no detail"]),
        (
            Some("05-records-running"),
            started(),
            ["Run the module tests", "no live output", "no detail"],
        ),
        (
            Some("09-records-ended"),
            waiting(),
            ["no start", "no live output", "no detail"],
        ),
        (
            Some("11-detail"),
            waiting(),
            ["no start", "no live output", done],
        ),
    ] {
        if let Some(name) = name {
            let errors = match name.contains("records") {
                true => state.land_records(&key(), &sample(name)),
                false => state.land_bytes(&detail_read(), Ok(&sample(name))),
            };
            assert!(errors.is_empty(), "{errors:?}");
        }
        let row = words(state.row(&key(), &call, 0, "UTC"));
        assert_eq!(row, start_shown, "after {name:?}");
        assert_eq!(
            words(state.page(&key(), &call, None, 0, "UTC")).0,
            page_shown.map(String::from),
            "after {name:?}"
        );
    }
}

/// The content of the call's entry in the chat's list, with these members.
fn entry(members: Value) -> EntryRecords {
    let mut content = json!({"tool": "bash", "callKey": CALL});
    let members = members.as_object().unwrap().clone();
    content.as_object_mut().unwrap().extend(members);
    entry_records(content.as_object().unwrap()).expect("the entry has some of them")
}

/// The list always has the newest. What it leaves out for a while, as after a
/// restart of Chat Views, isn't taken back.
#[test]
fn an_entry_stands_over_what_is_held_and_takes_nothing_away() {
    let mut state = ToolDisplay::default();
    let land = |state: &mut ToolDisplay, members| state.land_entry(&key(), CALL, entry(members));
    assert!(land(
        &mut state,
        json!({"detail": false, "start": {"description": "Run"}})
    ));
    assert_eq!(start(&state), described("Run"));
    let held = json!({"outcome": "held"});
    assert!(land(&mut state, json!({"detail": false, "record": held})));
    assert_eq!(start(&state), None);
    assert!(!state.record_settled(&key(), CALL));
    // The view of the call grew, and its record has one more member under it.
    let grown = json!({"outcome": "held", "tail": 3});
    assert!(land(
        &mut state,
        json!({"detail": true, "record": grown, "completion": {"exitCode": 0}})
    ));
    assert!(state.record_settled(&key(), CALL));
    let whole = state.record(&key(), CALL).cloned();
    assert_eq!(whole.as_ref().unwrap().record, Some(grown));
    assert!(!land(&mut state, json!({"detail": false})));
    assert_eq!(state.record(&key(), CALL).cloned(), whole);
}

/// A detail that was read while the call ran can have been replaced since. Only one
/// that was asked for after the end is final, and an older answer that comes late
/// changes nothing.
#[test]
fn a_detail_is_final_once_it_was_read_after_the_end() {
    let mut state = ToolDisplay::default();
    let output = |words: &str| reply(json!({"detail": {"output": words}}));
    let held = json!({"detail": true, "record": {"outcome": "held"}});
    state.land_entry(&key(), CALL, entry(held));
    let early = state.sending();
    state.land_sent(&detail_read(), early, Ok(&output("so far")));
    let ended = json!({"detail": true, "completion": {"exitCode": 0}});
    state.land_entry(&key(), CALL, entry(ended));
    assert!(state.record_settled(&key(), CALL));
    assert!(!state.detail_settled(&key(), CALL));
    assert_eq!(state.accepted(&detail_read()), None);
    let last = state.sending();
    state.land_sent(&detail_read(), last, Ok(&output("all of it")));
    assert!(state.detail_settled(&key(), CALL));
    state.land_sent(&detail_read(), early, Ok(&output("so far")));
    let kept = state.kept_detail(&key(), CALL);
    assert_eq!(kept, Some(&json!({"output": "all of it"})));
}
