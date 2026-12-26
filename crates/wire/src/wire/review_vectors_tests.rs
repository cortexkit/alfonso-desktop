//! Every exchange of Prefrontal's reviews-v1 samples, read as the app reads
//! it: each reply to a request the app makes, and each refusal of one.

use std::collections::BTreeSet;
use std::{fs, path::Path};

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Op;
use super::reviews::{
    NotSent, Subject, Unread, decode_changes, decode_detail, newest_review, round_refusal, sent,
    unread,
};

/// Requests in the samples that the app never makes, or whose replies other
/// tests read. An agent's own tool calls have no method.
const ELSEWHERE: [&str; 8] = [
    "artifact.get",
    "artifact.read_range",
    "artifact.stat",
    "ask.attachment_content",
    "ask.persist_answer",
    "review.respond",
    "review.set_state",
    "review.watch",
];

/// A sample's bare reply as it arrives on the wire, in `{"result": …}`.
fn body(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": reply })).unwrap()
}

/// Every object of `value` that holds a request, with its place in the file.
fn exchanges<'a>(value: &'a Value, at: String, found: &mut Vec<(String, &'a Value)>) {
    match value {
        Value::Object(members) => {
            if value["request"]["method"].is_string() {
                found.push((at.clone(), value));
            }
            for (name, member) in members {
                exchanges(member, format!("{at}/{name}"), found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                exchanges(item, format!("{at}/{index}"), found);
            }
        }
        _ => {}
    }
}

/// What the app makes of one exchange; none for a request it doesn't make.
fn read(at: &str, exchange: &Value) -> Option<String> {
    let method = exchange["request"]["method"].as_str().unwrap();
    // One sample shows a refused caller, with its error one step deeper.
    let error = exchange
        .get("error")
        .or_else(|| exchange.pointer("/outcome/error"));
    let error = error
        .map(|error| CallError::Module(serde_json::from_value(error.clone()).expect("a refusal")));
    let reply = &exchange["reply"];
    let refused = |op| match round_refusal(op, error.as_ref().unwrap()) {
        NotSent::Refused(_) => "refused".to_owned(),
        NotSent::RefusedItem { part, index, .. } => format!("refused for {part} {index}"),
        NotSent::NotNow(_) => "not now".into(),
        NotSent::Moved(_) | NotSent::MoveRefusal(..) => "moved".into(),
        NotSent::NoReview(_) => "no such review".into(),
        NotSent::Unknown(_) => "unknown".into(),
    };
    Some(match method {
        "review.create" | "review.round" if error.is_some() => {
            refused(if method == "review.round" {
                Op::CoreReviewRound
            } else {
                Op::CoreReviewCreate
            })
        }
        "review.create" | "review.round" => {
            let taken = sent(&body(reply)).unwrap_or_else(|why| panic!("{at}: {why}"));
            assert_eq!(taken.review, reply["review"]["id"], "{at}");
            let detail = taken.detail.unwrap_or_else(|| panic!("{at}: no review"));
            assert_eq!(
                detail.notes.len(),
                reply["review"]["notes"].as_array().unwrap().len(),
                "{at}"
            );
            "taken".into()
        }
        "review.get" => match &error {
            Some(error) => match unread(error) {
                Unread::NoReview(_) => "no such review".into(),
                _ => "unread".into(),
            },
            None => {
                let (detail, skipped) = decode_detail(&body(reply)).unwrap();
                assert!(skipped.is_empty(), "{at}: {skipped:?}");
                assert_eq!(detail.id, exchange["request"]["params"]["review"], "{at}");
                "read".into()
            }
        },
        "review.list" => {
            let subject = Subject::File {
                path: String::new(),
                sha256: String::new(),
                agent: reply["reviews"][0]["agentId"].as_str().unwrap().into(),
            };
            newest_review(&body(reply), &subject).unwrap().unwrap()
        }
        "review.diff" => {
            assert!(!decode_changes(&body(reply)).unwrap().files.is_empty());
            "read".into()
        }
        other => {
            assert!(ELSEWHERE.contains(&other), "{at}: a request {other}");
            return None;
        }
    })
}

#[test]
fn every_recorded_review_exchange_reads_as_the_app_takes_it() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/reviews-v1");
    let mut seen = BTreeSet::new();
    let mut files = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        files += 1;
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let sample: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut found = Vec::new();
        exchanges(&sample, name, &mut found);
        assert!(!found.is_empty(), "{path:?} holds no exchange");
        seen.extend(
            found
                .into_iter()
                .filter_map(|(at, exchange)| Some(format!("{at}: {}", read(&at, exchange)?))),
        );
    }
    assert_eq!(files, 23);
    let expected = [
        "artifact-ambiguous-ask-refusal: refused",
        "artifact-create/create: taken",
        "artifact-earlier-ask-revision/currentVersion/create: taken",
        "artifact-earlier-ask-revision/earlierVersion/create: taken",
        "artifact-earlier-ask-revision/neverAttached: refused",
        "artifact-get: read",
        "artifact-non-text-refusal: refused",
        "artifact-second-round/round: taken",
        "diff-review/create: taken",
        "diff-review/firstPage: read",
        "list-by-artifact-ask: <artifact-review-1>",
        "list-by-artifact/list: <artifact-review-2>",
        "list-by-artifact/secondReview: taken",
        "list-by-path/list: <review-2>",
        "list-by-path/secondReview: taken",
        "moved-kept-refusal: moved",
        "moved-refusal: no such review",
        "moving-refusal: moved",
        "note-too-large-refusal: refused for notes 1",
        "open-with-three-notes/open: taken",
        "open-with-three-notes/repeat: taken",
        "refusals/operator_route_required: unread",
        "second-round/round: taken",
        "watch-round-event/round: taken",
    ];
    assert_eq!(seen, expected.into_iter().map(str::to_owned).collect());
    // The same refusal of a read, which the samples hold only for a round.
    let moved: Value = serde_json::from_str(fixture!("reviews-v1/moved-refusal.json")).unwrap();
    let error = CallError::Module(serde_json::from_value(moved["error"].clone()).unwrap());
    assert!(matches!(unread(&error), Unread::NoReview(_)));
}
