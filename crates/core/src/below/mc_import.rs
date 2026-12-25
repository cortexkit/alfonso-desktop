//! Tests of `crate::wire::mc_import` that need a page: its words, rows or controls.

use crate::wire::mc_import::*;
use serde_json::Value;
use serde_json::json;
use std::cell::RefCell;
use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;
use subc_client_rs::CallError;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mc-import-v1")
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

/// Runs a future whose calls are all answered at once.
fn ready<T>(future: impl Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the recorded calls answer at once"),
    }
}

/// Scans with `replies` answering the pages in turn, and gives what the
/// scan found, the params each page was asked with, and the waits it took.
fn scan_with(
    replies: Vec<Result<Vec<u8>, CallError>>,
) -> (Result<Scan, Failure>, Vec<Value>, Vec<Duration>) {
    let replies = RefCell::new(replies.into_iter());
    let asked = RefCell::new(Vec::new());
    let waited = RefCell::new(Vec::new());
    let result = ready(scan_using(
        |params| {
            asked.borrow_mut().push(params);
            std::future::ready(replies.borrow_mut().next().expect("a reply for each page"))
        },
        |wait| {
            waited.borrow_mut().push(wait);
            std::future::ready(())
        },
    ));
    (result, asked.into_inner(), waited.into_inner())
}

#[test]
fn media_handoff_scan_preserves_the_runner_code_and_prevents_selection() {
    use crate::panes::import049::{Known, chats, found};
    let raw = fixture_bytes!("mc-import-media-v1/scan.reply.json");
    let (answer, calls, waits) = scan_with(vec![Ok(raw.to_vec())]);
    assert_eq!(calls.len(), 1);
    assert!(waits.is_empty());
    assert!(found::offered(Some(&answer), false));
    assert!(!found::can_pick(Some(&answer)));
    let scan = answer.unwrap();
    let [one] = scan.chats.as_slice() else {
        panic!("one chat")
    };
    assert!(!one.importable);
    assert_eq!(one.code.as_deref(), Some("opencode_media_blob"));
    assert_eq!(
        found::off(one),
        Some(found::Off::Unsupported(one.code.clone()))
    );
    let known = Known::default();
    let mut picks = chats::Picks::default();
    picks.seed(&scan);
    let groups = chats::groups(&scan, &known);
    assert_eq!(groups.len(), 1);
    let rows = chats::rows(&groups[0], &known, &picks, 100, crate::clock::Zone::Utc);
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].can && !rows[0].picked);
    assert_eq!(
        rows[0].sub,
        "This chat has an attachment this version can’t import."
    );
    assert_eq!(rows[0].why.as_deref(), Some(rows[0].sub.as_str()));
    let cards = found::cards(&scan);
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].lines,
        ["1 chat has an attachment this version can’t import."]
    );
    let mut mixed = scan.clone();
    mixed.chats.push(one.clone());
    mixed.chats.push(one.clone());
    mixed.chats[2].code = Some("unknown".into());
    assert_eq!(
        found::cards(&mixed)[0].lines,
        [
            "2 chats have attachments this version can’t import.",
            "1 can't come yet."
        ]
    );
}

#[test]
fn a_partial_listing_keeps_the_chats_found_on_either_page() {
    use crate::panes::import049::found;

    for failed_first in [true, false] {
        let mut good = sample("scan.reply.json");
        good["result"]["listings"]["model_runner"] = json!("ok");
        let mut failed = good.clone();
        failed["result"]["listings"]["thalamus"] = json!("unavailable");
        failed["result"]["opencode1_chats"] = Value::Null;
        failed["result"]["chats"] = json!([]);
        let (first, mut last) = if failed_first {
            (failed, good)
        } else {
            (good, failed)
        };
        last["result"]["next"] = Value::Null;
        let (answer, asked, _) = scan_with(vec![
            Ok(serde_json::to_vec(&first).unwrap()),
            Ok(serde_json::to_vec(&last).unwrap()),
        ]);
        assert_eq!(asked.len(), 2);
        assert!(found::can_pick(Some(&answer)));
        let scan = answer.unwrap();
        assert_eq!(scan.opencode1_chats, None);
        let cards = found::cards(&scan);
        assert_eq!(cards.len(), 3);
        let [oc, pi, legacy] = &cards[..] else {
            unreachable!()
        };
        assert_eq!(oc.name, "OpenCode 2");
        assert_eq!(pi.name, "Pi");
        for card in [oc, pi] {
            assert_eq!(card.count.as_deref(), Some("2 chats"));
            assert_eq!(
                card.say,
                Some("Some chats may be missing. Scan again to check.")
            );
        }
        assert_eq!(oc.lines[0], "1 can come now.");
        assert!(!oc.quiet);
        assert!(pi.quiet);
        assert_eq!(legacy.lines, [found::COUNT_UNKNOWN]);
    }
}
