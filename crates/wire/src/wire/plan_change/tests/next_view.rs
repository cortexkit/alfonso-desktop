//! Applying a waiting plan at the runner's next context reduction: whether
//! the pending reply offers it, the exact request one press sends, and how
//! each recorded answer to it reads.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{
    ApplyMode, NotApplied, Outcome, flush, flush_next_view, flush_using, flushed, pending, refused,
};
use super::{AGENT, read_pending, refusal, reply_of, sample, wrapped};
use crate::wire::Op;

/// The reply recorded after a next-view request offers the choice, says the
/// plan already waits for it, and gives the deadline; every other recorded
/// pending reply says the runner can't take it.
#[test]
fn every_pending_sample_says_whether_the_next_view_choice_is_offered() {
    let set = read_pending(fixture!("plan-change-view-v1/pending-next-view.json"));
    assert!(set.next_view_supported);
    assert_eq!(set.apply_mode, Some(ApplyMode::NextView));
    assert!(set.waits_for_next_view());
    assert_eq!(set.next_view_at_ms, Some(21_600_003));
    assert_eq!(set.pending_generation, Some(1));

    for (file, text) in [
        (
            "pending-tool-schema",
            fixture!("plan-change-view-v1/pending-tool-schema.json"),
        ),
        (
            "pending-facts-only",
            fixture!("plan-change-view-v1/pending-facts-only.json"),
        ),
        (
            "pending-templates-only",
            fixture!("plan-change-view-v1/pending-templates-only.json"),
        ),
        (
            "pending-inherited-explicit",
            fixture!("plan-change-view-v1/pending-inherited-explicit.json"),
        ),
        (
            "pending-inherited-automatic",
            fixture!("plan-change-view-v1/pending-inherited-automatic.json"),
        ),
    ] {
        let read = read_pending(text);
        assert!(read.pending, "{file}");
        assert!(!read.next_view_supported, "{file}");
        assert!(!read.waits_for_next_view(), "{file}");
        assert!(read.next_view_at_ms.is_some(), "{file}");
    }
}

/// A Prefrontal from before the choice leaves both members out: the reply
/// still reads, offers no next-view choice and names no deadline.
#[test]
fn a_reply_from_before_the_choice_offers_only_apply_now() {
    let mut reply = reply_of(&sample(fixture!(
        "plan-change-view-v1/pending-next-view.json"
    )));
    let fields = reply.as_object_mut().unwrap();
    fields.remove("next_view_supported");
    fields.remove("next_view_at_ms");
    let read = pending(&wrapped(&reply)).expect("the older reply reads");
    assert!(!read.next_view_supported);
    assert_eq!(read.next_view_at_ms, None);
}

/// The request one press sends is exactly the recorded one, and the gate
/// sees it as an operation of its own, never Apply now's.
#[test]
fn the_next_view_request_is_sent_as_prefrontal_recorded_it() {
    let recorded = sample(fixture!("plan-change-view-v1/flush-next-view.json"));
    let (request, operation) = flush_next_view(AGENT, 1);
    assert_eq!(request.op(), Op::CoreRunnerHeadFlush);
    assert_eq!(request.params(), &recorded["request"]["params"]);
    assert_eq!(
        operation.choice,
        r#"{"method":"runner_head.flush","params":{"agent_id":"agent_00000011","pending_generation":1,"when":"next_view"}}"#
    );
    assert_ne!(operation, flush(AGENT, Some(1)).1);
    assert_ne!(operation, flush_next_view(AGENT, 2).1);

    let accepted = flushed(&wrapped(&reply_of(&recorded))).unwrap();
    assert_eq!(accepted.outcome, Outcome::Accepted);
    assert_eq!(accepted.generation, Some(1));
    assert_eq!(accepted.applies_from_next_run, Some(false));

    // A second request while one is set is answered with the same plan.
    let again = sample(fixture!(
        "runner-head-flush-v1/already_pending_next_view.json"
    ));
    assert_eq!(request.params(), &again["request"]["params"]);
    let again = flushed(&wrapped(&reply_of(&again))).unwrap();
    assert_eq!(again.outcome, Outcome::AlreadyPending);
    assert_eq!(again.applies_from_next_run, Some(false));
}

/// A runner that can't take it refuses with its own code, which never
/// reads as a plain refusal; a newer plan reads as a replaced one.
#[test]
fn each_recorded_refusal_reads_as_what_it_is() {
    let unsupported = sample(fixture!(
        "plan-change-view-v1/flush-next-view-unsupported.json"
    ));
    assert_eq!(
        flush_next_view(AGENT, 1).0.params(),
        &unsupported["request"]["params"]
    );
    assert_eq!(
        refused(&refusal(&unsupported)),
        NotApplied::NextViewUnsupported
    );
    let changed = sample(fixture!("plan-change-view-v1/flush-pending-changed.json"));
    assert_eq!(refused(&refusal(&changed)), NotApplied::Changed);
}

/// The app sends no batch, but a batch row for one Alfonso carries the
/// same refusal or answer as the single reply, and reads the same way.
#[test]
fn each_batch_row_reads_as_the_single_reply_would() {
    let row_refusal = |row: &Value| {
        let body = json!({"code": row["code"], "message": row["message"]});
        CallError::Module(serde_json::from_value(body).expect("an error body"))
    };
    for (text, refusal, other) in [
        (
            fixture!("plan-change-view-v1/flush-batch-next-view-unsupported.json"),
            NotApplied::NextViewUnsupported,
            Outcome::Unchanged,
        ),
        (
            fixture!("plan-change-view-v1/flush-batch-pending-changed.json"),
            NotApplied::Changed,
            Outcome::Accepted,
        ),
    ] {
        let rows = reply_of(&sample(text))["results"].clone();
        let [first, second] = rows.as_array().unwrap().as_slice() else {
            panic!("two rows: {rows}");
        };
        assert_eq!(first["agent_id"], AGENT);
        assert_eq!(first["outcome"], "refused");
        assert_eq!(refused(&row_refusal(first)), refusal);
        assert_eq!(flushed(&wrapped(second)).unwrap().outcome, other);
    }
}

/// One press sends the request once, whatever comes back: a lost answer
/// reads as maybe set and is never sent again by the app.
#[tokio::test]
async fn the_next_view_request_is_sent_once_and_never_again() {
    let (request, _) = flush_next_view(AGENT, 1);
    let mut sent = Vec::new();
    let result = flush_using(&request, |op, params| {
        sent.push((op, params));
        std::future::ready(Err(CallError::OutcomeUnknown(
            std::io::Error::other("recorded lost answer").into(),
        )))
    })
    .await;
    assert!(matches!(result, Err(NotApplied::Unknown(_))), "{result:?}");
    assert_eq!(
        sent,
        [(
            Op::CoreRunnerHeadFlush,
            json!({"agent_id": AGENT, "pending_generation": 1, "when": "next_view"})
        )]
    );
}
