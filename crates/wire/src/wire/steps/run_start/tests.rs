//! Where a hosted run starts, over feeds made up for each case: the step
//! references and ids are invented, and only the members the rule reads
//! are given.

use cortexkit_usage_steps::ReadReply;
use serde_json::{Value, json};

use super::{Call, billing_host, first_message, same_host};
use crate::wire::runs::Reference;
use crate::wire::steps::{Event, Steps};

const RUN: &str = "run-selected";
const SESSION: &str = "ses-selected";
const AT: u64 = 1_792_880_000_000;

/// One step of the feed: its harness name, reference, run id and message
/// id, as a stored file or a runner's announcement records it.
fn row(
    harness: &str,
    step_ref: &str,
    run_id: Option<&str>,
    message: Option<&str>,
    at: u64,
) -> Value {
    let mut row = json!({
        "cursor": format!("{harness}-{step_ref}"),
        "harness": harness,
        "source": if harness == "opencode2" { "runner" } else { "file" },
        "step_ref": step_ref,
        "session": SESSION,
        "occurred_at_ms": at,
        "prompt": 10,
        "verdict": "unknown",
        "prompt_dropped": false,
    });
    if let Some(run_id) = run_id {
        row["run_id"] = json!(run_id);
    }
    if let Some(message) = message {
        row["message_id"] = json!(message);
    }
    row
}

fn feed(rows: &[Value]) -> Steps {
    let reply: ReadReply =
        serde_json::from_value(json!({"rows": rows, "through": "c-end"})).expect("a feed page");
    let mut steps = Steps::default();
    steps.apply(Event::Reply(reply));
    steps
}

/// The first message of the selected run in OpenCode's chat of the
/// selected session, with the run's calls in the order given.
fn start(steps: &Steps, calls: &[&str]) -> Option<String> {
    let calls = calls.iter().map(|step_ref| Call {
        step_ref: Some(step_ref),
        reply: Reference::Absent,
    });
    first_message(steps, ("opencode", SESSION), RUN, calls)
}

/// The same, with each call's stored reply id as the service gave it.
fn start_by_replies(steps: &Steps, calls: &[(&str, Reference<&str>)]) -> Option<String> {
    let calls = calls.iter().map(|&(step_ref, reply)| Call {
        step_ref: Some(step_ref),
        reply,
    });
    first_message(steps, ("opencode", SESSION), RUN, calls)
}

#[test]
fn opencode_stores_bill_as_one_host_and_no_other_name_joins_them() {
    assert_eq!(billing_host("opencode2"), "opencode");
    assert_eq!(billing_host("opencode"), "opencode");
    assert_eq!(
        billing_host("a-harness-the-feed-doesnt-know"),
        "a-harness-the-feed-doesnt-know"
    );
    assert!(same_host("opencode", "opencode2"));
    assert!(same_host(
        "a-harness-the-feed-doesnt-know",
        "a-harness-the-feed-doesnt-know"
    ));
    assert!(!same_host("opencode", "pi"));
    assert!(
        !same_host("opencode2", "opencode-2"),
        "no alias by likeness"
    );
}

#[test]
fn the_first_call_in_order_whose_step_names_a_message_decides() {
    // Stored file rows name their message and no run.
    let steps = feed(&[
        row("opencode", "call-b", None, Some("msg-b"), AT),
        row("opencode", "call-a", None, Some("msg-a"), AT + 5),
    ]);
    assert_eq!(
        start(&steps, &["call-a", "call-b"]).as_deref(),
        Some("msg-a")
    );
    assert_eq!(
        start(&steps, &["call-b", "call-a"]).as_deref(),
        Some("msg-b")
    );
    // A call the feed doesn't hold, or holds without a message, is passed.
    let steps = feed(&[
        row("opencode", "call-a", None, None, AT),
        row("opencode", "call-c", None, Some(""), AT),
        row("opencode", "call-b", None, Some("msg-b"), AT),
    ]);
    assert_eq!(
        start(&steps, &["", "call-x", "call-a", "call-c", "call-b"]).as_deref(),
        Some("msg-b")
    );
}

#[test]
fn a_call_that_names_the_run_never_overtakes_an_earlier_call() {
    // `a` names only its message; `b`, later in the call order, also names
    // the run. The order of the calls decides, however the rows arrived.
    let a = row("opencode", "call-a", None, Some("msg-a"), AT + 9);
    let b = row("opencode", "call-b", Some(RUN), Some("msg-b"), AT);
    for rows in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
        let steps = feed(&rows);
        assert_eq!(
            start(&steps, &["call-a", "call-b"]).as_deref(),
            Some("msg-a")
        );
    }
    // With `a` not held yet, `b` decides; once `a` arrives, `a` does.
    let mut steps = feed(std::slice::from_ref(&b));
    assert_eq!(
        start(&steps, &["call-a", "call-b"]).as_deref(),
        Some("msg-b")
    );
    steps.apply(Event::Reply(
        serde_json::from_value(json!({"rows": [a], "through": "c-late"})).unwrap(),
    ));
    assert_eq!(
        start(&steps, &["call-a", "call-b"]).as_deref(),
        Some("msg-a")
    );
}

#[test]
fn a_step_of_another_run_is_passed_over() {
    let steps = feed(&[
        row("opencode", "call-a", Some("run-other"), Some("msg-a"), AT),
        row("opencode", "call-e", Some(""), Some("msg-e"), AT),
        row("opencode", "call-b", None, Some("msg-b"), AT + 1),
    ]);
    assert_eq!(
        start(&steps, &["call-a", "call-e", "call-b"]).as_deref(),
        Some("msg-b")
    );
}

#[test]
fn the_same_step_under_both_opencode_names_counts_once_when_its_rows_agree() {
    // A runner's announcement under `opencode2` and the stored row under
    // `opencode`, agreeing on the message: one run id and none agree too.
    let steps = feed(&[
        row("opencode2", "call-a", Some(RUN), Some("msg-a"), AT),
        row("opencode", "call-a", None, Some("msg-a"), AT),
    ]);
    assert_eq!(start(&steps, &["call-a"]).as_deref(), Some("msg-a"));
    assert_eq!(start(&steps, &[]).as_deref(), Some("msg-a"));
    // One of the two names no message: the other's stands.
    let steps = feed(&[
        row("opencode2", "call-a", Some(RUN), None, AT),
        row("opencode", "call-a", None, Some("msg-a"), AT),
    ]);
    assert_eq!(start(&steps, &["call-a"]).as_deref(), Some("msg-a"));
}

#[test]
fn rows_of_one_step_that_disagree_make_it_unusable_even_naming_the_run() {
    // Two messages for one step.
    let messages = [
        row("opencode2", "call-a", Some(RUN), Some("msg-a"), AT),
        row("opencode", "call-a", None, Some("msg-other"), AT),
    ];
    // The step's run named both ways.
    let runs = [
        row("opencode2", "call-a", Some(RUN), Some("msg-a"), AT),
        row("opencode", "call-a", Some("run-other"), Some("msg-a"), AT),
    ];
    for rows in [messages, runs] {
        let steps = feed(&rows);
        assert_eq!(start(&steps, &["call-a"]), None, "by the call");
        assert_eq!(start(&steps, &[]), None, "nor by the run it names");
        // A later call that agrees with itself decides instead.
        let mut more = rows.to_vec();
        more.push(row("opencode", "call-b", None, Some("msg-b"), AT + 1));
        let steps = feed(&more);
        assert_eq!(
            start(&steps, &["call-a", "call-b"]).as_deref(),
            Some("msg-b")
        );
    }
}

#[test]
fn without_calls_the_runs_earliest_own_step_decides() {
    let steps = feed(&[
        row("opencode", "call-c", Some(RUN), Some("msg-c"), AT + 2),
        row("opencode", "call-b", Some(RUN), Some("msg-b"), AT),
        row("opencode", "call-a", Some(RUN), Some("msg-a"), AT),
        // Earlier, but of no run, or with no message.
        row("opencode", "call-0", None, Some("msg-0"), AT - 5),
        row("opencode", "call-1", Some(RUN), None, AT - 5),
    ]);
    assert_eq!(start(&steps, &[]).as_deref(), Some("msg-a"));
    // Calls the feed doesn't hold leave it to the run's own steps.
    assert_eq!(start(&steps, &["call-x"]).as_deref(), Some("msg-a"));
}

#[test]
fn another_program_or_session_never_stands_in() {
    let mut elsewhere = row("pi", "call-a", Some(RUN), Some("msg-pi"), AT);
    let mut other_session = row("opencode", "call-b", Some(RUN), Some("msg-s"), AT);
    other_session["session"] = json!("ses-selected-2");
    // A step whose reference only starts like a call's, or one recorded
    // at the very moment of a call, is another step.
    let prefixed = row("opencode", "call-a:1", None, Some("msg-prefix"), AT);
    let same_moment = row("opencode", "call-near", None, Some("msg-near"), AT);
    elsewhere["cursor"] = json!("pi-a");
    let steps = feed(&[elsewhere, other_session, prefixed, same_moment]);
    assert_eq!(start(&steps, &["call-a", "call-b", "call"]), None);
}

#[test]
fn a_calls_stored_reply_id_decides_with_no_feed_at_all() {
    let empty = feed(&[]);
    let calls = [
        ("call-a", Reference::Absent),
        ("call-b", Reference::Given("reply-b")),
        ("call-c", Reference::Given("reply-c")),
    ];
    assert_eq!(start_by_replies(&empty, &calls).as_deref(), Some("reply-b"));
    // A row of the step that agrees, or names no message, leaves it be.
    for message in [Some("reply-b"), None] {
        let steps = feed(&[row("opencode2", "call-b", Some(RUN), message, AT)]);
        assert_eq!(start_by_replies(&steps, &calls).as_deref(), Some("reply-b"));
    }
}

#[test]
fn calls_with_and_without_reply_ids_count_in_the_order_the_service_made_them() {
    // The first call stored no reply id, but the feed names its message.
    let steps = feed(&[
        row("opencode", "call-a", None, Some("msg-a"), AT + 9),
        row("opencode", "call-z", Some(RUN), Some("msg-z"), AT - 9),
    ]);
    let calls = [
        ("call-a", Reference::Absent),
        ("call-b", Reference::Given("reply-b")),
    ];
    assert_eq!(start_by_replies(&steps, &calls).as_deref(), Some("msg-a"));
    // Without that row, the second call's own reply id decides, before the
    // run's own earlier step.
    let steps = feed(&[row("opencode", "call-z", Some(RUN), Some("msg-z"), AT - 9)]);
    assert_eq!(start_by_replies(&steps, &calls).as_deref(), Some("reply-b"));
    // With no call naming anything, the run's own step does.
    let silent = [("call-a", Reference::Absent), ("call-b", Reference::Absent)];
    assert_eq!(start_by_replies(&steps, &silent).as_deref(), Some("msg-z"));
}

#[test]
fn a_reply_id_the_feed_contradicts_or_this_app_cant_read_opens_nothing() {
    let later = ("call-b", Reference::Given("reply-b"));
    // The step's rows name another message, or another run.
    for contradiction in [
        row("opencode", "call-a", None, Some("msg-other"), AT),
        row(
            "opencode2",
            "call-a",
            Some("run-other"),
            Some("reply-a"),
            AT,
        ),
    ] {
        let steps = feed(&[
            contradiction,
            row("opencode", "call-z", Some(RUN), Some("msg-z"), AT - 9),
        ]);
        let calls = [("call-a", Reference::Given("reply-a")), later];
        assert_eq!(
            start_by_replies(&steps, &calls),
            None,
            "neither a later call nor the run's own step stands in"
        );
    }
    let steps = feed(&[row("opencode", "call-z", Some(RUN), Some("msg-z"), AT - 9)]);
    let calls = [
        (
            "call-a",
            Reference::Unreadable("a reply_mid that isn't a message id"),
        ),
        later,
    ];
    assert_eq!(start_by_replies(&steps, &calls), None);
    // Once an earlier call decided, a later unreadable one changes nothing.
    let calls = [
        later,
        (
            "call-c",
            Reference::Unreadable("a reply_mid that isn't a message id"),
        ),
    ];
    assert_eq!(start_by_replies(&steps, &calls).as_deref(), Some("reply-b"));
}
