//! The review rules, replayed on the service's recorded reviews
//! (`fixtures/catalog-review-v2/`) and on copies of them with one thing
//! changed. Every review goes through the app's own reader first, so a copy
//! that reader refuses never reaches the rules at all.
//!
//! The recordings keep their placeholders (`<review-1>`, `<source-1>`):
//! each request a test builds from a decoded review is matched byte for
//! byte with the recorded one.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::Op;
use crate::wire::projects::review::{
    Failure, accepting_shared_lists, compare_reply, review_reply, source_reply,
};

mod accounting;
mod approve_here;
mod boundaries;
mod choices;
mod comparisons;
mod cto;
mod flow_access;
mod flow_wording;
mod lifetime;
mod outcomes;
mod pick_note;
mod readiness;
mod replaces;
mod scripts;
mod sections;
mod shared_lists;
mod unchecked;
mod updates;

/// The connection the tests' openings ask over.
const ROUTE: &str = "studio";
/// The tests' opening.
const OPENING: u64 = 7;

/// A recorded file of `fixtures/catalog-review-v2/`, or of
/// `fixtures/catalog-consumer-replaces-v1/` under `replaces-`, by name.
fn file(name: &str) -> &'static str {
    match name {
        "plugin-connectorless.json" => fixture!("catalog-review-v2/plugin-connectorless.json"),
        "plugin-picks-empty.json" => fixture!("catalog-review-v2/plugin-picks-empty.json"),
        "plugin-picks-packages.json" => fixture!("catalog-review-v2/plugin-picks-packages.json"),
        "update-removed-and-github.json" => {
            fixture!("catalog-review-v2/update-removed-and-github.json")
        }
        "plugin-picks.json" => fixture!("catalog-review-v2/plugin-picks.json"),
        "plugin-update-picks-note.json" => {
            fixture!("catalog-review-v2/plugin-update-picks-note.json")
        }
        "approve-here.json" => fixture!("catalog-review-v2/approve-here.json"),
        "sections.json" => fixture!("catalog-review-v2/sections.json"),
        "subject-titles.json" => fixture!("catalog-review-v2/subject-titles.json"),
        "compare.json" => fixture!("catalog-review-v2/compare.json"),
        "cto-pair.json" => fixture!("catalog-review-v2/cto-pair.json"),
        "hire.json" => fixture!("catalog-review-v2/hire.json"),
        "lifted-dependency.json" => {
            fixture!("catalog-hire-v1.8/lifted-dependency.json")
        }
        "hire-github-skills.json" => fixture!("catalog-review-v2/hire-github-skills.json"),
        "in-use.json" => fixture!("catalog-review-v2/in-use.json"),
        "incomplete.json" => fixture!("catalog-review-v2/incomplete.json"),
        "outside-publisher.json" => fixture!("catalog-review-v2/outside-publisher.json"),
        "phone.json" => fixture!("catalog-review-v2/phone.json"),
        "plain-skill.json" => fixture!("catalog-review-v2/plain-skill.json"),
        "plugin-update-picks-preselected.json" => {
            fixture!("catalog-review-v2/plugin-update-picks-preselected.json")
        }
        "refusals.json" => fixture!("catalog-review-v2/refusals.json"),
        "states.json" => fixture!("catalog-review-v2/states.json"),
        "replaces-phone-update.json" => {
            fixture!("catalog-consumer-replaces-v1/phone-update.json")
        }
        "replaces-phone-replaced-package-unavailable.json" => {
            fixture!("catalog-consumer-replaces-v1/phone-replaced-package-unavailable.json")
        }
        other => panic!("no recording {other}"),
    }
}

/// The recorded row `case` of `name`.
fn row(name: &str, case: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(file(name)).unwrap();
    rows.into_iter()
        .find(|row| row["case"] == case)
        .unwrap_or_else(|| panic!("{name}: no row {case}"))
}

/// The recorded request of a row, as sent.
fn request(name: &str, case: &str) -> String {
    let row = row(name, case);
    let raw = row["request_bytes"].as_str().unwrap();
    if case.starts_with("phone-") && case.contains("apply") {
        let suffix = raw
            .strip_prefix(r#"{"method":"catalog.review_apply_checked","#)
            .unwrap_or_else(|| panic!("expected phone apply: {case}"));
        format!(r#"{{"method":"catalog.review_apply",{suffix}"#)
    } else {
        raw.to_owned()
    }
}

/// The recorded reply of a row, as a call returns it: the answer's bytes,
/// or the module's refusal.
fn result(name: &str, case: &str) -> Result<Vec<u8>, CallError> {
    let row = row(name, case);
    let reply = row["reply_bytes"].as_str().unwrap();
    match row["outcome"].as_str().unwrap() {
        "response" => Ok(reply.as_bytes().to_vec()),
        "error" => Err(CallError::Module(serde_json::from_str(reply).unwrap())),
        other => panic!("{name}: {case}: outcome {other}"),
    }
}

/// The recorded answer of a row, as JSON.
pub(super) fn answer(name: &str, case: &str) -> Value {
    serde_json::from_str(row(name, case)["reply_bytes"].as_str().unwrap()).unwrap()
}

/// A request's body, as sent.
fn body(request: &crate::wire::projects::Request) -> String {
    String::from_utf8(request.body()).unwrap()
}

/// A review an answer decodes to, through the app's own reader.
pub(super) fn decoded(json: &Value) -> Review {
    match review_reply(
        Op::CatalogReviewPrepare,
        Ok(serde_json::to_vec(json).unwrap()),
    ) {
        Reply::Read(review) => review,
        other => panic!("not a review: {other:?}"),
    }
}

/// The answer from the tests' connection, for the tests' opening.
pub(super) fn here() -> Answered {
    Answered {
        route: ROUTE.into(),
        opening: OPENING,
    }
}

/// The opening the recorded prepare `case` was asked for: the request it
/// builds is the recorded one, byte for byte.
pub(super) fn opened(name: &str, case: &str) -> Opening {
    let sent: Value = serde_json::from_str(&request(name, case)).unwrap();
    let params = &sent["params"];
    let (operation, change) = match params["change"].get("add") {
        Some(add) => (Operation::Add, add),
        None => (Operation::Update, &params["change"]["update"]),
    };
    let opening = Opening {
        route: ROUTE.into(),
        operation,
        package: change["name"].as_str().unwrap().into(),
        version: change["version"].as_str().unwrap().into(),
        id: OPENING,
    };
    let replaces = params["replaces"]
        .as_str()
        .map(|id| ReviewId::try_from(id.to_owned()).unwrap());
    let mut built = opening.prepare(replaces.as_ref());
    // The app adds what it accepts as the request goes out.
    if params.get("accepts").is_some() {
        built = accepting_shared_lists(built);
    }
    assert_eq!(built.op(), Op::CatalogReviewPrepare);
    assert_eq!(body(&built), request(name, case), "{name}: {case}");
    opening
}

/// The recorded review `case` of `name`, checked for its own opening.
fn reviewed(name: &str, case: &str) -> Reviewed {
    changed(name, case, |_| {})
}

/// A separate positive control for recordings that predate the comparison.
/// Check the exact older reply first, so losing the block is always visible.
fn with_flow_comparison(result: &mut Value) {
    let update = result
        .pointer_mut("/sections/0/facts/0/flow/update")
        .unwrap();
    assert_eq!(update, &json!({"changes":null,"from_version":1,"rows":[]}));
    update["access"] = json!({"wider":false,"growth":[],"clears_values":false});
}

fn compared_flow(name: &str, case: &str) -> Reviewed {
    let original = reviewed(name, case);
    assert_eq!(
        original.assessment().cards().next().unwrap().access,
        Some(Access::Unchecked)
    );
    assert_eq!(applies(&original), 0);
    changed(name, case, with_flow_comparison)
}

/// The same review, with `change` made to its answer first.
fn changed(name: &str, case: &str, change: impl FnOnce(&mut Value)) -> Reviewed {
    let mut json = answer(name, case);
    change(&mut json["result"]);
    Reviewed::new(opened(name, case), &here(), decoded(&json))
}

/// How many applies pressing the review's approving button sends now:
/// one when it can be approved, none otherwise.
fn applies(reviewed: &Reviewed) -> usize {
    reviewed.approval().map_or(0, |approval| {
        let apply = approval.request("press");
        assert_eq!(apply.op(), Op::CatalogReviewApply);
        1
    })
}

/// The reply of a recorded script read.
fn recorded_range(name: &str, case: &str) -> Reply<Chunk> {
    source_reply(result(name, case))
}

/// A range like the recorded one, with `change` made to it first.
fn range_with(name: &str, case: &str, change: impl FnOnce(&mut Value)) -> Reply<Chunk> {
    let mut json = answer(name, case);
    change(&mut json["result"]);
    source_reply(Ok(serde_json::to_vec(&json).unwrap()))
}

/// The bytes of a recorded range.
fn range_bytes(name: &str, case: &str) -> Vec<u8> {
    let json = answer(name, case);
    STANDARD
        .decode(json["result"]["bytes"].as_str().unwrap())
        .unwrap()
}

/// A read that got no answer: its call timed out.
fn no_answer<T>() -> Reply<T> {
    Reply::NoAnswer(CallError::OutcomeUnknown("timed out".into()))
}

/// The source handle a recording names.
fn source_ref(text: &str) -> SourceRef {
    SourceRef::try_from(text.to_owned()).unwrap()
}

/// Whether the review was held back by exactly `blocker`, among others.
fn blocked(reviewed: &Reviewed, blocker: &Blocker) -> bool {
    reviewed.assessment().blockers.contains(blocker)
}

/// The SHA-256 digest of `bytes`, as the service writes it.
fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn a_comparison_reply_over_the_apps_limit_is_too_large_before_it_is_read() {
    let oversize = vec![b' '; crate::wire::projects::review::COMPARE_REPLY_MAX + 1];
    assert!(matches!(
        compare_reply(Ok(oversize)),
        Reply::Unreadable(Failure::TooLarge)
    ));
    // The limits are the app's own: 8 MiB for a script and for a comparison.
    assert_eq!(SCRIPT_MAX, 8 * 1024 * 1024);
    assert_eq!(
        crate::wire::projects::review::COMPARE_REPLY_MAX as u64,
        SCRIPT_MAX
    );
}
