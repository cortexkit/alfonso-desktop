//! What the call cache keeps of an open call's page reads: only what the
//! reader settled on, rebuilt from its display, so that a detail of a running call
//! or a late empty body never becomes what the next open of the call starts from.

use super::*;

use alfonso_core::wire::tool_display::PinView;
use serde_json::{Value, json};

const CALL: &str = "ck_test";

fn v1(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-tool-live-v1")
        .join(format!("{name}.json"));
    std::fs::read(path).unwrap()
}

fn chat() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// The recorded command, as its chat holds it while it runs.
fn the_call() -> (CallId, transcript::Part) {
    let message = transcript::page_messages(&v1("01-page"))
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

fn detail() -> Read {
    Read::Detail(chat(), CALL.into())
}

fn land(reads: &mut Reads, cache: &mut Cache, read: &Read, bytes: Vec<u8>) {
    reads.land_page(cache, &chat(), read, Ok(Arc::from(bytes)));
}

/// The call's entry in the chat's list, as its version `rev` with what a reply of
/// recorded calls says of it.
fn entry(rev: u64, reply: &[u8]) -> Entry {
    let reply: Value = serde_json::from_slice(reply).unwrap();
    let mut content = reply["result"]["calls"][CALL].clone();
    content["callKey"] = CALL.into();
    let state = match content.get("record") {
        Some(_) => EntryState::Settled,
        None => EntryState::Running,
    };
    let mut entry = Entry::new("m2#1", alfonso_chat::list::shared::Kind::Call);
    (entry.rev, entry.state) = (rev, state);
    entry.content = content.as_object().unwrap().clone();
    entry
}

/// The record of the ended call, and that its detail can be read.
fn ended() -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(&v1("09-records-ended")).unwrap();
    reply["result"]["calls"][CALL]["detail"] = true.into();
    serde_json::to_vec(&reply).unwrap()
}

/// Loads what the cache kept into `display`. The app gets a call's records with its
/// entry in the chat's list, and everything else as replies to reads.
fn land_kept(display: &mut ToolDisplay, pages: &[(Read, Arc<[u8]>)]) {
    for (read, bytes) in pages {
        let skipped = match read {
            Read::Records(key, _) => display.land_records(key, bytes),
            _ => display.land_bytes(read, Ok(bytes)),
        };
        assert!(skipped.is_empty(), "{read:?}: {skipped:?}");
    }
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
    let running = !rules::has_ended(&part);
    land(&mut reads, &mut cache, &views(), v1("02-views"));
    assert!(reads.take_entry(&chat(), &entry(1, &v1("05-records-running"))));
    let so_far = json!({"result": {"detail": {"output": "running 12 tests\n"}}});
    let so_far = serde_json::to_vec(&so_far).unwrap();
    land(&mut reads, &mut cache, &detail(), so_far);
    assert!(
        kept(&reads).is_empty(),
        "what a running call shows was kept"
    );
    reads.publish(&mut cache, &chat(), (&id, &part, running));
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    assert!(held.pages.is_empty());
    assert!(held.provisional, "the call still runs and shows its start");
    assert_eq!(held.pin, Some(pin()));

    assert!(reads.take_entry(&chat(), &entry(2, &ended())));
    land(&mut reads, &mut cache, &detail(), v1("11-detail"));
    let settled = kept(&reads);
    assert_eq!(settled.len(), 2);
    for (read, bytes) in &reads.kept_pages {
        assert_eq!(Some(bytes.to_vec()), reads.display.accepted(read));
    }

    // A late body saying that no detail is kept changes nothing, and neither does
    // the same entry again.
    land(
        &mut reads,
        &mut cache,
        &detail(),
        br#"{"result":{}}"#.to_vec(),
    );
    assert!(!reads.take_entry(&chat(), &entry(3, &ended())));
    assert_eq!(kept(&reads), settled);

    reads.publish(&mut cache, &chat(), (&id, &part, running));
    let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
    assert!(!held.provisional, "the record and the detail settled");
    let mut fresh = ToolDisplay::default();
    land_kept(&mut fresh, &held.pages);
    let record = fresh.record(&chat(), CALL).unwrap();
    assert_eq!(record.record.as_ref().unwrap()["exitCode"], json!(0));
    assert_eq!(fresh.kept_start(&chat(), CALL), None);
    assert_eq!(
        fresh.kept_detail(&chat(), CALL).unwrap()["output"],
        json!("running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n")
    );
}

#[test]
fn a_late_second_window_cannot_replace_the_final_detail_with_an_absence() {
    for late_absence in [true, false] {
        let (id, part) = the_call();
        let running = !rules::has_ended(&part);
        let mut cache = Cache::default();
        let mut slow = Reads::default();
        let mut fast = Reads::default();
        // The recorded end precedes the final output. One window can learn
        // about the output while the other's empty answer is still in flight.
        land(&mut slow, &mut cache, &views(), v1("02-views"));
        slow.take_entry(&chat(), &entry(1, &v1("09-records-ended")));
        land(
            &mut slow,
            &mut cache,
            &detail(),
            br#"{"result":{}}"#.to_vec(),
        );
        assert_eq!(kept(&slow).len(), 2);
        if !late_absence {
            slow.publish(&mut cache, &chat(), (&id, &part, running));
        }
        land(&mut fast, &mut cache, &views(), v1("02-views"));
        fast.take_entry(&chat(), &entry(2, &ended()));
        land(&mut fast, &mut cache, &detail(), v1("11-detail"));
        fast.publish(&mut cache, &chat(), (&id, &part, running));
        let expected = fast.display.kept_detail(&chat(), CALL).unwrap();
        assert!(!expected.is_null());
        if late_absence {
            slow.publish(&mut cache, &chat(), (&id, &part, running));
        }
        let held = cache.call(&chat(), &CallKey::of(&id, &part)).unwrap();
        let mut reopened = ToolDisplay::default();
        assert_eq!(held.pages.len(), 2);
        land_kept(&mut reopened, &held.pages);
        assert_eq!(reopened.kept_detail(&chat(), CALL), Some(expected));
        assert!(reopened.record(&chat(), CALL).unwrap().detail);
    }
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
            pages: vec![(detail(), Arc::from(b"not a reply".as_slice()))],
            ended: true,
            ..CallAnswer::default()
        },
    );
    let ended = entry(1, &ended());
    let (reads, refresh) =
        Reads::prepare_cached(&mut cache, None, &chat(), (&id, &part, Some(&ended)));
    assert!(refresh.is_none());
    assert!(reads.attempted.contains(&views()));
    assert!(
        !reads.attempted.contains(&detail()),
        "a kept answer that can't be rebuilt counts as read"
    );
    assert!(reads.errors.is_empty(), "a kept answer's failure was shown");
    assert!(
        page::reads(
            &reads.display,
            &chat(),
            &tool_display::Call::of(&part).unwrap()
        )
        .contains(&detail())
    );
}
