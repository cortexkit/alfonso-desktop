//! What the call cache keeps of an open call's page reads: only what the
//! reader settled on, rebuilt from its display, so that a start record,
//! live output, a conflicting record or a late empty body never becomes
//! what the next open of the call starts from.

use super::*;

use alfonso_core::wire::tool_display::{LiveFrame, Notice, PinView};
use serde_json::{Value, json};

const CALL: &str = "ck_test";

fn v1(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-tool-live-v1")
        .join(format!("{name}.json"));
    std::fs::read(path).unwrap()
}

fn v2(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-tool-live-v2")
        .join(format!("{name}.json"));
    std::fs::read(path).unwrap()
}

fn chat() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// The recorded command, as its chat holds it while it runs.
fn the_call() -> (CallId, transcript::Part) {
    let page = transcript::page(&v1("01-page")).unwrap();
    let message = page
        .messages
        .into_iter()
        .find(|message| message.message_id == "m2")
        .unwrap();
    let id = CallId {
        message: message.message_id.clone(),
        part: 0,
    };
    (id, message.parts[0].clone())
}

fn pin() -> String {
    let views: Value = serde_json::from_slice(&v1("02-views")).unwrap();
    views["result"]["views"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone()
}

fn views() -> Read {
    Read::Views(vec![pin()], Default::default())
}

fn records() -> Read {
    Read::Records(chat(), vec![CALL.into()])
}

fn detail() -> Read {
    Read::Detail(chat(), CALL.into())
}

fn land(reads: &mut Reads, cache: &mut Cache, read: &Read, bytes: Vec<u8>) {
    reads.land_page(cache, &chat(), read, Ok(Arc::from(bytes)));
}

fn kept(reads: &Reads) -> Vec<(String, Vec<u8>)> {
    let mut kept: Vec<_> = reads
        .kept_pages
        .iter()
        .map(|(read, bytes)| (format!("{read:?}"), bytes.to_vec()))
        .collect();
    kept.sort();
    kept
}

#[test]
fn only_what_the_page_settled_on_is_kept_for_the_next_open() {
    let (id, part) = the_call();
    let mut cache = Cache::default();
    let mut reads = Reads::default();
    land(&mut reads, &mut cache, &views(), v1("02-views"));
    land(&mut reads, &mut cache, &records(), v1("05-records-running"));
    land(&mut reads, &mut cache, &detail(), v1("07-detail-live"));
    assert!(kept(&reads).is_empty(), "a start or live output was kept");
    reads.publish(&mut cache, &chat(), &id, &part);
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    assert!(held.pages.is_empty());
    assert!(held.provisional, "the call still runs and shows its start");
    assert_eq!(held.pin, Some(pin()));

    land(&mut reads, &mut cache, &records(), v1("09-records-ended"));
    land(&mut reads, &mut cache, &detail(), v1("11-detail"));
    let settled = kept(&reads);
    assert_eq!(settled.len(), 2);
    for (read, bytes) in &reads.kept_pages {
        assert_eq!(Some(bytes.to_vec()), reads.display.accepted(read));
    }

    // Late bodies serving the start or the live output, one saying no
    // detail is kept, and a record that conflicts with the held one
    // change nothing kept.
    land(&mut reads, &mut cache, &records(), v1("05-records-running"));
    land(&mut reads, &mut cache, &detail(), v1("07-detail-live"));
    land(
        &mut reads,
        &mut cache,
        &detail(),
        br#"{"result":{}}"#.to_vec(),
    );
    let conflict = json!({"result":{"calls":{CALL:{"detail":true,"record":{
        "description":"Run the module tests","exitCode":1,"outcome":"failed"}}},
        "loadingWindowMs":5000}});
    land(
        &mut reads,
        &mut cache,
        &records(),
        serde_json::to_vec(&conflict).unwrap(),
    );
    assert_eq!(kept(&reads), settled);

    reads.publish(&mut cache, &chat(), &id, &part);
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    assert!(!held.provisional, "the record and the detail settled");
    let mut fresh = ToolDisplay::default();
    for (read, bytes) in &held.pages {
        assert!(fresh.land_bytes(read, Ok(bytes)).is_empty());
    }
    let record = fresh.record(&chat(), CALL).unwrap();
    assert_eq!(record.record.as_ref().unwrap()["exitCode"], json!(0));
    assert_eq!(fresh.kept_start(&chat(), CALL), None);
    assert_eq!(
        fresh.kept_detail(&chat(), CALL).unwrap()["output"],
        json!("running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n")
    );
    assert_eq!(fresh.kept_live(&chat(), CALL), None);
}

#[test]
fn a_late_second_window_cannot_replace_the_final_detail_with_an_absence() {
    check_final_detail(false, true);
    check_final_detail(true, true);
    check_final_detail(false, false);
    check_final_detail(true, false);
}

fn check_final_detail(read_again: bool, late_absence: bool) {
    let (id, part) = the_call();
    let mut cache = Cache::default();
    let mut slow = Reads::default();
    let mut fast = Reads::default();
    // The recorded end precedes the final output. One window can learn
    // about the output while the other's empty answer is still in flight.
    land(&mut slow, &mut cache, &views(), v1("02-views"));
    land(&mut slow, &mut cache, &records(), v1("09-records-ended"));
    land(
        &mut slow,
        &mut cache,
        &detail(),
        br#"{"result":{}}"#.to_vec(),
    );
    assert_eq!(kept(&slow).len(), 2);
    if !late_absence {
        slow.publish(&mut cache, &chat(), &id, &part);
    }
    land(&mut fast, &mut cache, &views(), v1("02-views"));
    land(&mut fast, &mut cache, &records(), v1("09-records-ended"));
    if read_again {
        let mut newer: Value = serde_json::from_slice(&v1("09-records-ended")).unwrap();
        assert_eq!(newer["result"]["calls"][CALL]["detail"], false);
        newer["result"]["calls"][CALL]["detail"] = true.into();
        land(
            &mut fast,
            &mut cache,
            &records(),
            serde_json::to_vec(&newer).unwrap(),
        );
    }
    land(&mut fast, &mut cache, &detail(), v1("11-detail"));
    fast.publish(&mut cache, &chat(), &id, &part);
    let expected = fast.display.kept_detail(&chat(), CALL).unwrap();
    assert!(!expected.is_null());
    if late_absence {
        slow.publish(&mut cache, &chat(), &id, &part);
    }
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    let mut reopened = ToolDisplay::default();
    assert_eq!(held.pages.len(), 2);
    for (read, bytes) in &held.pages {
        assert!(reopened.land_bytes(read, Ok(bytes)).is_empty());
    }
    assert_eq!(reopened.kept_detail(&chat(), CALL), Some(expected));
    if read_again {
        assert!(reopened.record(&chat(), CALL).unwrap().detail);
    }
}

/// The recorded view at a later revision, naming the same page.
fn grown_views() -> Vec<u8> {
    let mut views: Value = serde_json::from_slice(&v1("02-views")).unwrap();
    views["result"]["views"][pin()]["templateRevision"] = json!(2);
    serde_json::to_vec(&views).unwrap()
}

/// The ended record as the grown view serves it, with a member the first
/// view left out.
fn reinterpreted() -> Vec<u8> {
    let mut records: Value = serde_json::from_slice(&v1("09-records-ended")).unwrap();
    records["result"]["calls"][CALL]["record"]["summary"] = json!("12 passed");
    serde_json::to_vec(&records).unwrap()
}

/// Sends what the opening of `reads` hands out now, answers each read with
/// `reply`, and returns the reads sent.
fn serve(reads: &mut Reads, cache: &mut Cache, reply: impl Fn(&Read) -> Vec<u8>) -> Vec<Read> {
    let due = reads.opening.as_mut().unwrap().due(&mut reads.display);
    for dispatch in &due {
        let answer = Ok(Arc::from(reply(&dispatch.read)));
        reads.land_opened(cache, &chat(), dispatch, answer);
    }
    due.into_iter().map(|dispatch| dispatch.read).collect()
}

/// The member the grown view declares, in the record the next open of the
/// call starts from, and the revision the cache holds it under.
fn summary_kept(cache: &mut Cache) -> (Option<Value>, Option<u64>) {
    let (id, part) = the_call();
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    let mut reopened = ToolDisplay::default();
    for (read, bytes) in &held.pages {
        assert!(reopened.land_bytes(read, Ok(bytes)).is_empty());
    }
    let record = reopened.record(&chat(), CALL).unwrap();
    assert!(
        reopened
            .kept_detail(&chat(), CALL)
            .is_some_and(|detail| !detail.is_null())
    );
    let summary = record.record.as_ref().unwrap().get("summary").cloned();
    (summary, held.revision)
}

#[test]
fn a_window_behind_a_grown_view_cannot_take_back_the_record_read_under_it() {
    let (id, part) = the_call();
    let call = tool_display::Call::of(&part).unwrap();
    let mut cache = Cache::default();
    let first = |read: &Read| match read {
        Read::Views(..) => v1("02-views"),
        Read::Template(_) => v2("13-template-page"),
        Read::Records(..) => v1("09-records-ended"),
        Read::Detail(..) => v1("11-detail"),
    };
    // A window whose opening follows the call, and one that read the call
    // once and stays behind the view.
    let mut grown = Reads {
        opening: Some(Opening::new(chat(), call)),
        ..Reads::default()
    };
    let mut behind = Reads::default();
    for read in [views(), records(), detail()] {
        land(&mut behind, &mut cache, &read, first(&read));
    }
    assert_eq!(serve(&mut grown, &mut cache, first), [views()]);
    assert_eq!(serve(&mut grown, &mut cache, first).len(), 3);
    grown.publish(&mut cache, &chat(), &id, &part);
    assert_eq!(summary_kept(&mut cache), (None, Some(1)));

    // The view grows. Until the records are read again under it, this
    // window's record was settled under the older view only.
    let pins = LiveFrame::Notice(Notice::Pins(vec![pin()]));
    grown
        .opening
        .as_mut()
        .unwrap()
        .notice(&grown.display, &pins);
    let checked = Read::Views(vec![pin()], [(pin(), 1)].into());
    assert_eq!(serve(&mut grown, &mut cache, |_| grown_views()), [checked]);
    grown.publish(&mut cache, &chat(), &id, &part);
    assert_eq!(summary_kept(&mut cache), (None, Some(1)));
    behind.publish(&mut cache, &chat(), &id, &part);
    assert_eq!(summary_kept(&mut cache), (None, Some(1)));

    // The records read under the grown view reinterpret the record, and a
    // window still behind the view, publishing after, does not take that
    // back.
    assert_eq!(
        serve(&mut grown, &mut cache, |_| reinterpreted()),
        [records()]
    );
    grown.publish(&mut cache, &chat(), &id, &part);
    let kept = (Some(json!("12 passed")), Some(2));
    assert_eq!(summary_kept(&mut cache), kept);
    behind.published = false;
    behind.publish(&mut cache, &chat(), &id, &part);
    assert_eq!(summary_kept(&mut cache), kept);
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    assert!(!held.provisional);
}

#[test]
fn a_kept_answer_that_no_longer_lands_is_read_again() {
    let (id, part) = the_call();
    let mut cache = Cache::default();
    let mut reads = Reads::default();
    land(&mut reads, &mut cache, &views(), v1("02-views"));
    assert!(matches!(
        cache.page(&chat(), &views()).as_deref().map(|bytes| {
            let mut fresh = ToolDisplay::default();
            fresh.land_bytes(&views(), Ok(bytes));
            fresh.pin(&pin()).cloned()
        }),
        Some(Some(PinView::View(_)))
    ));
    cache.keep_call(
        &chat(),
        CallKey::of(&id, &part),
        CallAnswer {
            pages: vec![(records(), Arc::from(b"not a reply".as_slice()))],
            ended: true,
            ..CallAnswer::default()
        },
    );
    let (reads, refresh) = Reads::prepare_cached(&mut cache, None, &chat(), &id, &part);
    assert!(refresh.is_none());
    assert!(reads.attempted.contains(&views()));
    assert!(
        !reads.attempted.contains(&records()),
        "a kept answer that can't be rebuilt counts as read"
    );
    assert!(reads.errors.is_empty(), "a kept answer's failure was shown");
    assert!(
        page::reads(
            &reads.display,
            &chat(),
            &tool_display::Call::of(&part).unwrap()
        )
        .contains(&records())
    );
}
