use super::super::through::{Reading, apply_claimed, take_notice};
use super::super::*;
use super::TurnEnd::{Ended, NotEnded, Unknown};
use serde_json::json;
use tokio::sync::mpsc;

mod said;

const NEWEST: &str = "01-page";
const EARLIER: &str = "02-page-back";
const NO_OPT_IN: &str = "03-page-without-opt-in";
const WATCH: &str = "04-watch-run-ended";
const MISSED: &str = "05-claim-missed-end-then-a-run";
const DIVERGED: &str = "06-claim-diverged";
const REPLACED: &str = "07-claim-after-rewrite";
const MATCHED: &str = "08-claim-on-rewritten-page";
const NO_RUNS: &str = "09-page-runner-without-runs";

fn key() -> Key {
    ("broca".into(), "alfonso:s1".into())
}

fn fixture(name: &str, suffix: &str) -> Vec<u8> {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/phone-reader-turn-ends-v1"
    );
    std::fs::read(format!("{root}/{name}{suffix}.json")).unwrap()
}

fn read(name: &str) -> Page {
    let page = page(&fixture(name, "")).unwrap();
    assert!(page.unreadable.is_empty(), "{name}: {:?}", page.unreadable);
    page
}

fn reply(name: &str) -> Claimed {
    let reply = claim_reply(&fixture(name, "")).unwrap();
    assert!(
        reply.unreadable.is_empty(),
        "{name}: {:?}",
        reply.unreadable
    );
    reply
}

fn held(all: &Transcripts) -> &Transcript {
    all.of(&key()).unwrap()
}

fn ids(all: &Transcripts) -> Vec<&str> {
    held(all)
        .messages
        .iter()
        .map(|row| row.message_id.as_str())
        .collect()
}

fn show(page: Page) -> Transcripts {
    let mut all = Transcripts::default();
    let claim = Held::from_page(&page);
    all.apply_test(&key(), Update::Page(page));
    all.apply_test(&key(), Update::Held(claim));
    all
}

fn drain(all: &mut Transcripts, rx: &mut mpsc::UnboundedReceiver<Update>) {
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key(), update);
    }
}

fn apply(all: &mut Transcripts, answer: &Claimed) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    apply_claimed(held(all).held.as_ref().unwrap(), answer, &tx).unwrap();
    drain(all, &mut rx);
}

#[test]
fn turn_ends_earlier_page_marks_wait_for_its_rows() {
    let mut all = show(read(NEWEST));
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    let request = all.older_request(&key()).unwrap();
    all.begin_older(&key());
    all.apply_older(&key(), &request, Ok(read(EARLIER)));
    assert_eq!(held(&all).turn_end("m2"), Unknown);
    let now = Instant::now();
    let wake = all.begin_wakes(&key(), now).unwrap();
    all.apply_wakes(&key(), &wake, Ok(Default::default()), now);
    assert_eq!(ids(&all), ["m1", "m2", "m3", "m4", "m5", "m6"]);
    assert_eq!(held(&all).turn_end("m1"), NotEnded);
    assert_eq!(held(&all).turn_end("m2"), Ended);
    assert_eq!(held(&all).turn_end("m4"), Ended);
    assert_eq!(held(&all).turn_end("m6"), NotEnded);
}

#[test]
fn turn_ends_diverged_and_cursor_expired_follow_their_coverage() {
    let mut all = show(read(NEWEST));
    let mut missed = reply(MISSED);
    missed.turn_ends = None;
    apply(&mut all, &missed);
    let floor = Held::of(
        &held(&all).messages[2..],
        Some(&held(&all).held.as_ref().unwrap().version),
    )
    .unwrap();
    all.apply_test(&key(), Update::Held(Some(floor)));
    let diverged = reply(DIVERGED);
    assert_eq!(diverged.outcome, Outcome::Diverged);
    assert!(diverged.vouched_from_message_id.is_none());
    apply(&mut all, &diverged);
    assert_eq!(
        held(&all).messages.last().unwrap().parts,
        [Part::Text("You're very welcome.".into())]
    );
    for id in ["m4", "m6", "m8"] {
        assert_eq!(held(&all).turn_end(id), Ended, "{id}");
    }
    apply(&mut all, &reply(REPLACED));
    assert_eq!(ids(&all), ["m4", "m5", "m6", "m7"]);
    for (id, end) in [
        ("m3", Unknown),
        ("m4", Ended),
        ("m6", NotEnded),
        ("m7", Ended),
        ("m8", Unknown),
    ] {
        assert_eq!(held(&all).turn_end(id), end, "{id}");
    }
    apply(&mut all, &reply(MATCHED));
    assert_eq!(held(&all).turn_end("m7"), Ended);
}

fn edited(name: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(&fixture(name, "")).unwrap();
    if let Some(result) = value.get_mut("result") {
        edit(result);
    } else {
        edit(&mut value);
    }
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn turn_ends_omitted_empty_and_malformed_are_distinct() {
    let plain = show(read(NO_OPT_IN));
    for id in ids(&plain) {
        assert_eq!(held(&plain).turn_end(id), Unknown);
    }
    let mut all = show(read(NO_RUNS));
    assert_eq!(ids(&all), ["m3", "m4", "m5", "m6"]);
    assert_eq!(held(&all).turn_end("m4"), Unknown);
    let empty = page(&edited(NO_RUNS, |body| body["turnEnds"] = json!([]))).unwrap();
    all.apply_test(&key(), Update::Page(empty));
    assert_eq!(held(&all).turn_end("m4"), NotEnded);
    assert_eq!(held(&all).turn_end("m1"), Unknown);
    all.apply_test(&key(), Update::Page(read(NO_RUNS)));
    assert_eq!(
        held(&all).turn_end("m4"),
        NotEnded,
        "an omitted list is not a reset"
    );

    for invalid in [json!(["m4", 6]), json!("m4"), json!(null)] {
        let invalid = page(&edited(NEWEST, |body| body["turnEnds"] = invalid)).unwrap();
        let bad = show(invalid);
        assert_eq!(ids(&bad), ids(&plain), "bad metadata lost readable rows");
        assert_eq!(held(&bad).turn_end("m4"), Unknown);
    }
    let mut newest = show(read(NEWEST));
    let invalid = edited(WATCH, |body| body["turnEnds"] = json!(["m6", {}]));
    apply(&mut newest, &notice(&invalid).unwrap());
    assert_eq!(held(&newest).turn_end("m4"), Ended);
    assert_eq!(held(&newest).turn_end("m6"), NotEnded);
}

#[test]
fn turn_ends_claims_ignore_unrelated_and_out_of_range_ids() {
    let mut all = show(read(NO_OPT_IN));
    let bytes = edited(MISSED, |body| {
        body["turnEnds"] = json!(["missing", "m3", "m6", "m8"])
    });
    apply(&mut all, &claim_reply(&bytes).unwrap());
    for id in ["missing", "m3", "m4"] {
        assert_eq!(held(&all).turn_end(id), Unknown, "{id}");
    }
    assert_eq!(held(&all).turn_end("m5"), NotEnded);
    assert_eq!(held(&all).turn_end("m6"), Ended);
    let mut empty = reply(MISSED);
    empty.new_turns.clear();
    empty.turn_ends = ReportedEnds::decode(Some(json!([])));
    apply(&mut all, &empty);
    assert_eq!(
        held(&all).turn_end("m6"),
        Ended,
        "known ends only grow within a version"
    );

    let mut all = show(read(NEWEST));
    all.apply_test(&key(), Update::SimpleOlder(read(EARLIER)));
    assert_eq!(held(&all).simple.messages.len(), 2);
    assert_eq!(held(&all).turn_end("m2"), Unknown);
}

#[test]
fn turn_ends_unheld_vouch_can_mark_the_rows_carried_but_not_held_rows() {
    let mut all = show(read(NO_OPT_IN));
    let bytes = edited(MISSED, |body| {
        body["vouchedFromMessageId"] = json!("missing");
    });
    apply(&mut all, &claim_reply(&bytes).unwrap());
    assert_eq!(held(&all).turn_end("missing"), Unknown);
    assert_eq!(held(&all).turn_end("m6"), Unknown);
    assert_eq!(held(&all).turn_end("m7"), NotEnded);
    assert_eq!(held(&all).turn_end("m8"), Ended);
}

#[test]
fn turn_ends_same_version_rewrite_keeps_held_ids_but_not_dropped_ids() {
    let mut all = show(read(NEWEST));
    apply(&mut all, &reply(MISSED));
    let mut diverged = reply(DIVERGED);
    diverged.turn_ends = None;
    apply(&mut all, &diverged);
    assert_eq!(held(&all).turn_end("m8"), Ended);

    let replacements = diverged.resync.as_mut().unwrap();
    let reused_later = replacements[0].clone();
    replacements[0] = held(&all).messages[4].clone();
    apply(&mut all, &diverged);
    assert_eq!(held(&all).turn_end("m8"), Unknown);
    all.apply_test(&key(), Update::Turns(vec![reused_later]));
    assert_eq!(held(&all).turn_end("m8"), Unknown);

    let mut all = show(read(NEWEST));
    apply(&mut all, &reply(MISSED));
    diverged.version = Some("new-history".into());
    diverged.resync = reply(DIVERGED).resync;
    apply(&mut all, &diverged);
    assert!(ids(&all).contains(&"m8"));
    for id in ["m4", "m6", "m8"] {
        assert_eq!(
            held(&all).turn_end(id),
            Unknown,
            "{id} leaked from the old version"
        );
    }
}

#[test]
fn turn_ends_outside_window_resets_even_when_the_version_matches() {
    let mut all = show(read(NEWEST));
    let mut replacement = reply(REPLACED);
    replacement.outcome = Outcome::OutsideWindow;
    replacement.version = held(&all).held.as_ref().map(|held| held.version.clone());
    replacement.turn_ends = None;
    apply(&mut all, &replacement);
    assert_eq!(ids(&all), ["m4", "m5", "m6", "m7"]);
    assert_eq!(held(&all).turn_end("m4"), Unknown);
}

#[test]
fn turn_ends_request_shapes_preserve_the_other_history_options() {
    let key = key();
    let mut all = show(read(NEWEST));
    let first = held(&all).held.clone().unwrap();
    apply(&mut all, &reply(MISSED));
    let late = Held::of(&held(&all).messages[2..], Some(&first.version)).unwrap();
    apply(&mut all, &reply(REPLACED));
    let after_rewrite = held(&all).held.as_ref().unwrap();
    for (name, claim) in [
        (NEWEST, None),
        (EARLIER, None),
        (NO_OPT_IN, None),
        (WATCH, Some(&first)),
        (MISSED, Some(&first)),
        (DIVERGED, Some(&late)),
        (REPLACED, Some(&late)),
        (MATCHED, Some(after_rewrite)),
        (NO_RUNS, None),
    ] {
        let mut recorded: Value = serde_json::from_slice(&fixture(name, ".request")).unwrap();
        let method = if name == WATCH {
            "session.transcript_watch"
        } else {
            "session.transcript_page"
        };
        assert_eq!(recorded["method"], method, "{name}");
        let params = &mut recorded["params"];
        if name == NO_OPT_IN {
            assert!(params.get("acceptTurnEnds").is_none());
            params["acceptTurnEnds"] = true.into();
        }
        // The recorded request shows the turn-ends option in isolation, with
        // a short page. The desktop keeps its existing options and page length.
        if crate::transcript::ordered_feed() {
            params["acceptOrderedFrames"] = true.into();
        }
        params["acceptTurnSaid"] = true.into();
        if name == WATCH {
            params.as_object_mut().unwrap().remove("limit");
            params["acceptQueuedSends"] = true.into();
        } else {
            params["limit"] = PAGE.into();
        }
        if name != EARLIER {
            params["acceptHeldCopy"] = true.into();
            params["acceptRunning"] = true.into();
        }
        let actual = match name {
            EARLIER => older_params(&key, &read(NEWEST).before.unwrap()),
            WATCH => claim_watch_params(&key.0, &key.1, claim.unwrap(), true),
            _ => claim_page_params(&key.0, &key.1, claim, true),
        };
        assert_eq!(actual, *params, "{name}");
    }
    assert_eq!(
        empty_watch_params(&key.0, &key.1, "v", None, true)["acceptTurnEnds"],
        true
    );
    for params in [
        display::display_params(&key.0, &key.1),
        exact_params(&key, 3),
        facts_params(&key),
        simple_params(&key, &held(&all).simple_request_at(None)),
        simple_params(
            &key,
            &held(&all).simple_request_at(Some(Before::Ordinal(3))),
        ),
    ] {
        assert!(params.get("acceptTurnEnds").is_none(), "{params}");
        assert!(params.get("acceptTurnSaid").is_none(), "{params}");
    }
}

#[tokio::test]
async fn turn_ends_obsolete_notice_cannot_mark_the_new_follow() {
    let mut all = show(read(NEWEST));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut old = held(&all).held.clone().unwrap();
    assert_eq!(
        take_notice(&mut old, &mut false, &key().1, &fixture(WATCH, ""), &tx),
        Watch::Kept
    );
    let (shown, _) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(std::future::pending::<()>());
    let current = all.begin_follow(&key(), Reading::new(task.abort_handle(), shown, None));
    assert_ne!(current, 0);
    while let Ok(update) = rx.try_recv() {
        all.apply_update(&key(), 0, update);
    }
    assert_eq!(held(&all).turn_end("m6"), NotEnded);
    assert_eq!(held(&all).turn_end("m4"), Ended);
    all.forget(&key());
    assert!(task.await.unwrap_err().is_cancelled());
}

#[test]
fn turn_ends_release_trims_marks_and_an_older_read_cannot_reuse_them() {
    let mut all = show(
        page(&edited(NEWEST, |body| {
            body["messages"] = Value::Array((1..=401).map(|id| {
            json!({"messageId": format!("m{id}"), "ordinal": id, "role": "assistant", "parts": []})
        }).collect());
            body["turnEnds"] = json!(["m1", "m401"]);
        }))
        .unwrap(),
    );
    assert_eq!(held(&all).turn_end("m1"), Ended);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let bytes = edited(WATCH, |body| {
        body["vouchedFromMessageId"] = json!("m1");
        body["turnEnds"] = json!(["m1", "m400"]);
    });
    let mut claim = held(&all).held.clone().unwrap();
    assert_eq!(
        take_notice(&mut claim, &mut false, &key().1, &bytes, &tx),
        Watch::Kept
    );
    all.release(&key()).unwrap();
    assert_eq!(held(&all).messages.len(), 300);
    assert_eq!(held(&all).turn_ends.known.len(), 300);
    assert_eq!(held(&all).turn_end("m1"), Unknown);
    assert_eq!(held(&all).turn_end("m401"), Ended);
    let earlier = page(&edited(EARLIER, |body| {
        body.as_object_mut().unwrap().remove("turnEnds");
    }))
    .unwrap();
    all.acquire(&key(), true).unwrap();
    all.apply_test(&key(), Update::Older(earlier));
    assert_eq!(ids(&all)[0], "m1");
    drain(&mut all, &mut rx);
    assert_eq!(held(&all).turn_end("m1"), Unknown);
    assert_eq!(held(&all).turn_end("m400"), Ended);
}
