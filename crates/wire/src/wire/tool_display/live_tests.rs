//! A call's start record and live output: what its provider serves while
//! the call runs, before the record and the final detail take their place.
//! The replies are Chat Views' `phone-reader-tool-live-v1`, or built in its
//! shape where a case needs one it never recorded.

use super::notice_records_tests::template_document;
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
    let page = super::super::transcript::page(&sample("01-page")).unwrap();
    let calls: Vec<_> = page
        .messages
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 1);
    calls.into_iter().next().unwrap()
}
fn records_read() -> Read {
    Read::Records(key(), vec![CALL.into()])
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
/// A detail reply serving only live output.
fn live_reply(live: Value) -> Vec<u8> {
    reply(json!({ "live": live }))
}
fn start(state: &ToolDisplay) -> Option<Value> {
    state.kept_start(&key(), CALL).cloned()
}
fn live(state: &ToolDisplay) -> Option<Value> {
    state.kept_live(&key(), CALL).cloned()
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
            .land_bytes(&records_read(), Ok(&sample("05-records-running")))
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
                .land_bytes(&records_read(), Ok(&running(unreadable.clone())))
                .is_empty()
        );
        assert_eq!(
            start(&state),
            described("Run the module tests"),
            "{unreadable}"
        );
    }
    state.land_bytes(
        &records_read(),
        Ok(&running(json!({"description":"Run again"}))),
    );
    assert_eq!(start(&state), described("Run again"));

    assert!(
        state
            .land_bytes(&records_read(), Ok(&sample("09-records-ended")))
            .is_empty()
    );
    assert_eq!(start(&state), None, "the record replaces the start");
    assert_eq!(exit_code(&state), Some(json!(0)));

    // A late snapshot still serving the start.
    state.land_bytes(&records_read(), Ok(&sample("05-records-running")));
    assert_eq!(start(&state), None, "a late snapshot");
    assert_eq!(exit_code(&state), Some(json!(0)));

    // A conflicting snapshot is rejected whole, start and all.
    for conflicting in [
        json!({"detail":false,"record":{"exitCode":1},"start":{"description":"Other"}}),
        json!({"detail":false,"completion":{"durationMs":1},"start":{"description":"Other"}}),
    ] {
        state.land_bytes(&records_read(), Ok(&sample("09-records-ended")));
        state.land_bytes(
            &records_read(),
            Ok(&reply(json!({"calls":{"ck_test":{"detail":false,"record":{"exitCode":0},"completion":{"durationMs":61200}}},"loadingWindowMs":5000}))),
        );
        state.land_bytes(
            &records_read(),
            Ok(&reply(
                json!({"calls":{"ck_test":conflicting},"loadingWindowMs":5000}),
            )),
        );
        assert_eq!(start(&state), None, "{conflicting}");
        assert_eq!(exit_code(&state), Some(json!(0)), "{conflicting}");
    }
}

/// Before any record, a snapshot that conflicts with a held completion is
/// rejected, and the start it serves with it is not taken either.
#[test]
fn a_conflicting_snapshot_brings_no_start() {
    let mut state = ToolDisplay::default();
    let served = |completion: u64, start: &str| {
        reply(
            json!({"calls":{"ck_test":{"detail":false,"completion":{"durationMs":completion},"start":{"description":start}}},"loadingWindowMs":5000}),
        )
    };
    state.land_bytes(&records_read(), Ok(&served(1, "first")));
    state.land_bytes(&records_read(), Ok(&served(2, "conflicting")));
    assert_eq!(start(&state), described("first"));
}

/// A view that grew makes the held record be read once more. A reply that
/// serves only the start then neither takes the record away nor brings the
/// start back.
#[test]
fn a_pin_refresh_keeps_the_record_and_its_start_away() {
    let call = the_call();
    let mut state = ToolDisplay::default();
    state.shown(&key(), vec![call.clone()]);
    let views = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    assert!(state.land_bytes(&views, Ok(&sample("02-views"))).is_empty());
    state.land_bytes(&records_read(), Ok(&sample("05-records-running")));
    state.land_bytes(&records_read(), Ok(&sample("09-records-ended")));
    let mut grown: Value = serde_json::from_slice(&sample("02-views")).unwrap();
    grown["result"]["views"][&call.pin]["templateRevision"] = json!(2);
    assert!(
        state
            .land_bytes(&views, Ok(&serde_json::to_vec(&grown).unwrap()))
            .is_empty()
    );
    let reread = state
        .due(u64::MAX / 2)
        .into_iter()
        .find(|read| matches!(read, Read::Records(..)))
        .expect("the held record is read again under the grown view");
    assert!(
        state
            .land_bytes(&reread, Ok(&sample("05-records-running")))
            .is_empty()
    );
    assert_eq!(exit_code(&state), Some(json!(0)), "the record stays");
    assert_eq!(start(&state), None, "the start stays away");
}

#[test]
fn a_records_reply_sent_earlier_cannot_replace_a_later_start() {
    let mut state = ToolDisplay::default();
    let first = state.sending();
    let second = state.sending();
    state.land_sent(
        &records_read(),
        second,
        Ok(&running(json!({"description":"second"}))),
    );
    state.land_sent(
        &records_read(),
        first,
        Ok(&running(json!({"description":"first"}))),
    );
    assert_eq!(
        start(&state),
        described("second"),
        "the first read landed last"
    );
    let third = state.sending();
    state.land_sent(
        &records_read(),
        third,
        Ok(&running(json!({"description":"third"}))),
    );
    assert_eq!(start(&state), described("third"));
    // A record wins whenever its read was sent.
    state.land_sent(&records_read(), first, Ok(&sample("09-records-ended")));
    assert_eq!(start(&state), None);
    assert_eq!(exit_code(&state), Some(json!(0)));

    // The reads `due` hands out are numbered as it hands them out.
    let call = the_call();
    let mut state = ToolDisplay::default();
    state.shown(&key(), vec![call.clone()]);
    let views = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    state.land_bytes(&views, Ok(&sample("02-views")));
    let handed = state
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Records(..)))
        .unwrap();
    let later = state.sending();
    state.land_sent(
        &Read::Records(key(), vec![CALL.into(), "ck_other".into()]),
        later,
        Ok(&running(json!({"description":"later"}))),
    );
    state.land_bytes(&handed, Ok(&running(json!({"description":"handed out"}))));
    assert_eq!(start(&state), described("later"));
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
            state.land_bytes(&records_read(), Ok(&sample("05-records-running")));
        }
        assert!(state.land_bytes(&records_read(), Ok(&both)).is_empty());
        assert_eq!(start(&state), None, "held first: {held_first}");
        assert_eq!(exit_code(&state), Some(json!(0)));
    }

    let both = reply(json!({"detail":{"output":"final"},"live":{"output":"partial","seq":9}}));
    assert_eq!(
        detail_reply(&both).unwrap(),
        DetailReply {
            detail: json!({"output":"final"}),
            live: None
        }
    );
    for held_first in [false, true] {
        let mut state = ToolDisplay::default();
        if held_first {
            state.land_bytes(&detail_read(), Ok(&sample("07-detail-live")));
            assert!(live(&state).is_some());
        }
        assert!(state.land_bytes(&detail_read(), Ok(&both)).is_empty());
        assert_eq!(live(&state), None, "held first: {held_first}");
        assert_eq!(
            state.kept_detail(&key(), CALL),
            Some(&json!({"output":"final"}))
        );
    }
}

#[test]
fn live_output_keeps_only_the_newest_whole_snapshot() {
    let mut state = ToolDisplay::default();
    assert!(
        state
            .land_bytes(&detail_read(), Ok(&sample("07-detail-live")))
            .is_empty()
    );
    let first = json!({"output":"running 12 tests\ntest a ... ok\n","seq":2});
    assert_eq!(live(&state), Some(first.clone()), "the whole live object");
    assert_eq!(
        state.kept_detail(&key(), CALL),
        Some(&Value::Null),
        "no detail is kept yet"
    );

    for (seq, output) in [(1, "older"), (2, "the same number")] {
        state.land_bytes(
            &detail_read(),
            Ok(&live_reply(json!({"output":output,"seq":seq}))),
        );
        assert_eq!(live(&state), Some(first.clone()), "seq {seq}");
    }
    let next = json!({"output":"test b ... ok\n","seq":3});
    state.land_bytes(&detail_read(), Ok(&live_reply(next.clone())));
    assert_eq!(live(&state), Some(next.clone()), "replaced, never joined");

    for unreadable in [
        json!("test c ... ok\n"),
        json!(["test c ... ok\n"]),
        json!({"output":"no seq"}),
        json!({"output":"negative","seq":-4}),
        json!({"output":"fraction","seq":4.5}),
        json!({"output":"text","seq":"4"}),
        Value::Null,
    ] {
        state.land_bytes(&detail_read(), Ok(&live_reply(unreadable.clone())));
        assert_eq!(live(&state), Some(next.clone()), "{unreadable}");
    }
    for unreadable in [
        Ok(b"not json".to_vec()),
        Ok(br#"{"code":"unavailable","message":"later","detail":null}"#.to_vec()),
        Ok(br#"{"live":{"output":"bare","seq":9}}"#.to_vec()),
        Err("offline".to_string()),
    ] {
        assert!(!state.landed(&detail_read(), unreadable).is_empty());
        assert_eq!(live(&state), Some(next.clone()));
    }

    assert!(
        state
            .land_bytes(&records_read(), Ok(&sample("09-records-ended")))
            .is_empty()
    );
    assert_eq!(
        live(&state),
        Some(next.clone()),
        "a final record alone keeps live output"
    );

    assert!(
        state
            .land_bytes(&detail_read(), Ok(&sample("11-detail")))
            .is_empty()
    );
    let done = json!({"output":"running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n"});
    assert_eq!(live(&state), None, "the final detail replaces live output");
    assert_eq!(state.kept_detail(&key(), CALL), Some(&done));
    for late in [
        sample("07-detail-live"),
        live_reply(json!({"output":"newer","seq":99})),
        reply(json!({})),
    ] {
        assert!(state.land_bytes(&detail_read(), Ok(&late)).is_empty());
        assert_eq!(live(&state), None);
        assert_eq!(state.kept_detail(&key(), CALL), Some(&done));
    }
}

#[test]
fn a_bad_member_does_not_cost_its_readable_siblings() {
    let mut state = ToolDisplay::default();
    let calls = ["ck_a", "ck_b", "ck_c", "ck_d"].map(String::from).to_vec();
    let read = Read::Records(key(), calls);
    let errors = state.land_bytes(
        &read,
        Ok(&reply(json!({"calls":{
            "ck_a":{"detail":true,"start":"not an object"},
            "ck_b":{"detail":false,"start":{"description":"b"}},
            "ck_c":{"detail":"no","start":{"description":"c"}},
            "ck_d":{"detail":false,"record":{"exitCode":0},"completion":{"durationMs":5}},
        },"loadingWindowMs":5000}))),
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
                Ok(&reply(json!({"detail":{"output":"a"},"live":"bad"})))
            )
            .is_empty()
    );
    assert_eq!(
        state.kept_detail(&key(), "ck_a"),
        Some(&json!({"output":"a"}))
    );
    assert!(
        state
            .land_bytes(
                &detail("ck_b"),
                Ok(&live_reply(json!({"output":"b","seq":-1})))
            )
            .is_empty()
    );
    assert_eq!(state.kept_detail(&key(), "ck_b"), Some(&Value::Null));
    assert_eq!(state.kept_live(&key(), "ck_b"), None);
}

#[test]
fn the_live_watch_reads_its_own_notice_and_the_plain_notice_is_unchanged() {
    for name in [
        "03-watch-open",
        "04-watch-start",
        "08-watch-record",
        "10-watch-detail",
    ] {
        let bytes = sample(name);
        assert_eq!(
            live_frame(&bytes).unwrap(),
            LiveFrame::Notice(notice(&bytes).unwrap()),
            "{name}"
        );
    }
    assert_eq!(
        live_frame(&sample("03-watch-open")).unwrap(),
        LiveFrame::Notice(Notice::Calls(Vec::new())),
        "the opening frame"
    );
    assert_eq!(
        live_frame(&sample("06-watch-live")).unwrap(),
        LiveFrame::Live {
            call: CALL.into(),
            seq: 2
        }
    );
    assert!(
        notice(&sample("06-watch-live")).is_err(),
        "the plain notice reads no live notice"
    );
    assert_eq!(
        live_frame(br#"{"pins":["tp1:x"]}"#).unwrap(),
        LiveFrame::Notice(Notice::Pins(vec!["tp1:x".into()]))
    );
    for malformed in [
        json!({"liveSeq":2}),
        json!({"callKey":"ck_test"}),
        json!({"callKey":7,"liveSeq":2}),
        json!({"callKey":"ck_test","liveSeq":-1}),
        json!({"callKey":"ck_test","liveSeq":2.5}),
        json!({"callKey":"ck_test","liveSeq":"2"}),
        json!({"callKey":"ck_test","liveSeq":null}),
        json!({"callKeys":["ck_test"],"callKey":"ck_test","liveSeq":2}),
        json!({"pins":["tp1:x"],"callKey":"ck_test","liveSeq":2}),
    ] {
        assert_eq!(
            live_frame(&serde_json::to_vec(&malformed).unwrap()).unwrap(),
            LiveFrame::Ignored,
            "{malformed}"
        );
    }
    for unreadable in [&b"not json"[..], b"{}", b"[]"] {
        assert_eq!(
            live_frame(unreadable).unwrap_err(),
            notice(unreadable).unwrap_err()
        );
    }
}

#[test]
fn the_live_watch_is_a_request_of_its_own() {
    let broca: Key = ("broca".into(), "alfonso:head".into());
    let other: Key = ("opencode2".into(), "ses_head".into());
    assert_eq!(
        live_watch_params(&broca),
        json!({"session":"alfonso:head","acceptLive":true})
    );
    assert_eq!(
        live_watch_params(&other),
        json!({"session":"ses_head","harness":"opencode2","acceptLive":true})
    );
    for key in [&broca, &other] {
        let mut plain = live_watch_params(key);
        plain.as_object_mut().unwrap().remove("acceptLive");
        assert_eq!(plain, watch_params(key));
        for read in [
            Read::Records(key.clone(), vec![CALL.into()]),
            Read::Detail(key.clone(), CALL.into()),
        ] {
            assert!(read.request().1.get("acceptLive").is_none(), "{read:?}");
        }
    }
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
fn the_recorded_live_page_replaces_output_while_the_row_waits_for_the_exit_code() {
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
    for (name, read) in [
        ("05-records-running", records_read()),
        ("07-detail-live", detail_read()),
    ] {
        assert!(state.land_bytes(&read, Ok(&sample(name))).is_empty());
    }
    let row = |s: &ToolDisplay| words(s.row(&key(), &call, 0, "UTC"));
    let page = |s: &ToolDisplay| words(s.page(&key(), &call, None, 0, "UTC")).0;
    let live_text = "running 12 tests\ntest a ... ok\n";
    assert_eq!(row(&state), (vec!["cargo test".into()], 1));
    assert_eq!(page(&state), [live_text]);
    assert!(
        state
            .land_bytes(&records_read(), Ok(&sample("09-records-ended")))
            .is_empty()
    );
    assert_eq!(row(&state), (vec!["cargo test".into(), "Done".into()], 0));
    assert_eq!(page(&state), [live_text]);
    assert!(
        state
            .land_bytes(&detail_read(), Ok(&sample("11-detail")))
            .is_empty()
    );
    assert!(
        state
            .land_bytes(&detail_read(), Ok(&sample("07-detail-live")))
            .is_empty()
    );
    assert_eq!(
        page(&state),
        [format!("{live_text}test result: ok. 12 passed\n")]
    );
}

/// A provider may write a row and a page that read the start record and the
/// live output. Chat Views published no such row, so these test templates
/// are read by their digest, as a published one is. A row reads the view
/// only inside its one slot, which waits while what it needs is absent; so
/// one test row reads the start record, and another the live output.
#[test]
fn a_row_shows_the_start_but_never_live_output_and_a_page_shows_both() {
    let row_reading = |member: &str, field: &str| {
        template_document(
            "tool_row",
            &format!(
                "<ToolHeader icon=\"terminal\" title={{input.command}}>\n<Slot width=\"short\" needs={{view.{member}}}>\n<Badge text={{view.{member}.{field}}} />\n</Slot>\n</ToolHeader>\n"
            ),
        )
    };
    let (start_row, start_row_bytes) = row_reading("start", "description");
    let (live_row, live_row_bytes) = row_reading("live", "output");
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
    assert!(
        state
            .land_bytes(&read, Ok(&serde_json::to_vec(&views).unwrap()))
            .is_empty()
    );
    for (digest, bytes) in [
        (&start_row, &start_row_bytes),
        (&live_row, &live_row_bytes),
        (&page, &page_bytes),
    ] {
        assert!(
            state
                .land_bytes(&Read::Template(digest.clone()), Ok(bytes))
                .is_empty()
        );
    }
    let row = |state: &mut ToolDisplay, digest: &str| {
        let Some(PinView::View(view)) = state.views.get_mut(&call.pin) else {
            panic!("the call's view")
        };
        view.row = Some(digest.into());
        words(state.row(&key(), &call, 0, "UTC"))
    };
    let running = "running 12 tests\ntest a ... ok\n";
    let done = "running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n";
    let waiting = || (vec![String::from("cargo test")], 1);
    let started = || {
        (
            vec!["cargo test".to_string(), "Run the module tests".into()],
            0,
        )
    };
    for (name, start_shown, page_shown) in [
        (None, waiting(), ["no start", "no live output", "no detail"]),
        (
            Some("05-records-running"),
            started(),
            ["Run the module tests", "no live output", "no detail"],
        ),
        (
            Some("07-detail-live"),
            started(),
            ["Run the module tests", running, "no detail"],
        ),
        (
            Some("09-records-ended"),
            waiting(),
            ["no start", running, "no detail"],
        ),
        (
            Some("11-detail"),
            waiting(),
            ["no start", "no live output", done],
        ),
    ] {
        if let Some(name) = name {
            let read = if name.contains("records") {
                records_read()
            } else {
                detail_read()
            };
            assert!(state.land_bytes(&read, Ok(&sample(name))).is_empty());
        }
        assert_eq!(row(&mut state, &start_row), start_shown, "after {name:?}");
        assert_eq!(
            row(&mut state, &live_row),
            waiting(),
            "a row never reads live output, after {name:?}"
        );
        assert_eq!(
            words(state.page(&key(), &call, None, 0, "UTC")).0,
            page_shown.map(String::from),
            "after {name:?}"
        );
    }
}
