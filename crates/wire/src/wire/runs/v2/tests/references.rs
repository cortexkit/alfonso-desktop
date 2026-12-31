//! Spending Tracker's recorded details with exact chat and message
//! references: each reference is read where it is given, absent where it
//! isn't, and one this app can't read never costs its run or call.

use super::*;
use crate::wire::runs::StoredChat;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2.4/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// Every recorded detail, by name, with its reply.
fn recordings() -> [(&'static str, &'static [u8]); 15] {
    [
        ("opencode2", recording!("detail-opencode2")),
        ("pi", recording!("detail-pi")),
        ("claude-code", recording!("detail-claude-code")),
        ("model-runner-head", recording!("detail-model-runner-head")),
        (
            "model-runner-summary",
            recording!("detail-model-runner-summary"),
        ),
        (
            "model-runner-long-session",
            recording!("detail-model-runner-long-session"),
        ),
        ("model-runner-old", recording!("detail-model-runner-old")),
        (
            "opencode2-old-file",
            recording!("detail-opencode2-old-file"),
        ),
        (
            "thalamus-payer-only",
            recording!("detail-thalamus-payer-only"),
        ),
        ("job", recording!("detail-job")),
        ("summary-chat", recording!("detail-opencode2-summary-chat")),
        ("no-mids", recording!("detail-thalamus-failed-no-mids")),
        (
            "failed-start",
            recording!("detail-thalamus-failed-start-only"),
        ),
        ("start-only", recording!("detail-model-runner-start-only")),
        (
            "retried",
            recording!("detail-model-runner-first-row-no-reply"),
        ),
    ]
}

/// The detail `body` records, read for its own key.
fn detail(body: &[u8]) -> Detail {
    let reply: Value = serde_json::from_slice(body).unwrap();
    let key: ExecutionKey = serde_json::from_value(reply["result"]["row"]["key"].clone()).unwrap();
    Detail::decode(body, &key, None).unwrap()
}

fn locators(detail: &Detail) -> &[Locator] {
    match &detail.row.transcript {
        Some(Transcript::Runs(locators)) => locators,
        other => panic!("runs to read, not {other:?}"),
    }
}

fn given(id: &str) -> Reference<String> {
    Reference::Given(id.into())
}

fn stored(harness: &str, session: &str) -> Reference<StoredChat> {
    Reference::Given(StoredChat {
        harness: harness.into(),
        session: session.into(),
    })
}

#[test]
fn every_recorded_detail_reads_whole_with_each_reference_as_given() {
    for (name, body) in recordings() {
        let detail = detail(body);
        assert_eq!(detail.skipped, 0, "{name}");
        assert!(detail.all_items_read(), "{name}");
        let locators = locators(&detail);
        assert!(!locators.is_empty(), "{name}");
        for locator in locators {
            for reference in [&locator.start_mid, &locator.first_reply_mid] {
                assert!(
                    !matches!(reference, Reference::Unreadable(_)),
                    "{name}: {reference:?}"
                );
            }
            assert!(!matches!(locator.chat, Reference::Unreadable(_)), "{name}");
        }
        for item in &detail.items {
            assert!(
                !matches!(item.reply_mid, Reference::Unreadable(_)),
                "{name}"
            );
        }
    }
}

#[test]
fn an_opencode_2_chat_is_named_by_its_own_store_while_opencode_paid() {
    let detail = detail(recording!("detail-opencode2"));
    let [run] = locators(&detail) else {
        panic!("one run")
    };
    assert_eq!(run.host_harness.as_deref(), Some("opencode"));
    assert_eq!(
        run.chat,
        stored("opencode2", "ses_000000000000000000000001")
    );
    assert_eq!(run.start_mid, given("msg_000000000000000000000001"));
    assert_eq!(run.first_reply_mid, given("msg_000000000000000000000002"));
    assert_eq!(
        detail.items[0].reply_mid,
        given("msg_000000000000000000000002")
    );
}

#[test]
fn a_retried_model_runner_step_keeps_the_reply_only_on_the_attempt_that_stored_it() {
    let detail = detail(recording!("detail-model-runner-head"));
    let [run] = locators(&detail) else {
        panic!("one run")
    };
    // The chat's session is not the one the run's header names.
    assert_eq!(run.session.as_deref(), Some("sample-head-header"));
    assert_eq!(run.chat, stored("broca", "sample-head-chat"));
    assert_eq!(run.start_mid, given("mid_000000000000000000000001"));
    assert_eq!(run.first_reply_mid, given("mid_000000000000000000000002"));
    let replies: Vec<_> = detail.items.iter().map(|item| &item.reply_mid).collect();
    assert_eq!(
        replies,
        [
            &given("mid_000000000000000000000003"),
            &Reference::Absent,
            &given("mid_000000000000000000000002"),
        ]
    );
}

#[test]
fn older_shapes_leave_each_reference_absent() {
    let old = detail(recording!("detail-model-runner-old"));
    let [run] = locators(&old) else {
        panic!("one run")
    };
    assert_eq!(
        (&run.chat, &run.start_mid, &run.first_reply_mid),
        (&Reference::Absent, &Reference::Absent, &Reference::Absent)
    );
    assert_eq!(run.session, None);
    // A summary's system entry is not where the run starts, and the run
    // has no reply.
    let summary = detail(recording!("detail-model-runner-summary"));
    let [run] = locators(&summary) else {
        panic!("one run")
    };
    assert_eq!(run.start_mid, given("mid_000000000000000000000011"));
    assert_eq!(run.first_reply_mid, Reference::Absent);
    // A file read call stores its reply though its run names no chat.
    let file = detail(recording!("detail-opencode2-old-file"));
    let [run] = locators(&file) else {
        panic!("one run")
    };
    assert_eq!(run.chat, Reference::Absent);
    assert_eq!(run.host_session.as_deref(), Some("ses_old_chat"));
    assert_eq!(
        file.items[0].reply_mid,
        given("msg_000000000000000000000004")
    );
    let payer = detail(recording!("detail-thalamus-payer-only"));
    assert_eq!(payer.items[0].reply_mid, Reference::Absent);
}

#[test]
fn each_member_of_a_job_has_its_own_references() {
    let job = detail(recording!("detail-job"));
    let [broca, pi] = locators(&job) else {
        panic!("two runs")
    };
    assert_eq!(broca.chat, stored("broca", "sample-head-chat"));
    assert_eq!(broca.start_mid, given("mid_000000000000000000000001"));
    assert_eq!(pi.chat, stored("pi", "sample-pi-chat"));
    assert_eq!(pi.start_mid, given("fc101001"));
    assert_eq!(pi.first_reply_mid, given("fc101002"));
}

#[test]
fn a_reference_this_app_cant_read_is_kept_as_such_and_costs_nothing_else() {
    let body = edited(recording!("detail-opencode2"), |reply| {
        let row = &mut reply["result"]["row"];
        row["transcript"]["chat"] = json!({"harness": "opencode2"});
        row["transcript"]["start_mid"] = json!(7);
        row["transcript"]["first_reply_mid"] = json!("");
        reply["result"]["items"][0]["reply_mid"] = json!({"id": "m"});
    });
    let detail = detail(&body);
    assert_eq!(detail.skipped, 0, "the call is still read");
    let [run] = locators(&detail) else {
        panic!("the run is still read")
    };
    assert_eq!(run.chat, Reference::Unreadable("a chat without a session"));
    assert_eq!(
        run.start_mid,
        Reference::Unreadable("a start_mid that isn’t a message id")
    );
    assert_eq!(
        run.first_reply_mid,
        Reference::Unreadable("a first_reply_mid that isn’t a message id")
    );
    assert_eq!(
        run.host_session.as_deref(),
        Some("ses_000000000000000000000001")
    );
    assert_eq!(
        detail.items[0].reply_mid,
        Reference::Unreadable("a reply_mid that isn’t a message id")
    );
    assert_eq!(detail.items[0].measurements.len(), 1);
}
