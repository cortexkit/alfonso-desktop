use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::residence::{Residence, Residences, Update, notice_for_tests};

/// The agent the plan-change samples record.
const AGENT: &str = "agent_00000011";

#[test]
fn the_fleet_and_dialog_agree_on_an_already_queued_plan() {
    for (recording, mode, generation, applies) in [
        (
            fixture!("fleet-status-v1/response.pending-plan-idle-apply-now.json"),
            ApplyMode::Now,
            2,
            Applies::NextRun,
        ),
        (
            fixture!("fleet-status-v1/response.pending-plan-next-view-fallback.json"),
            ApplyMode::NextRun,
            1,
            Applies::Rebuild,
        ),
    ] {
        let rows = sample(recording);
        let row: Residence = serde_json::from_value(rows["agents"][0].clone()).unwrap();
        let plan = row.plan.unwrap();
        assert_eq!(plan.apply_mode, Some(mode));
        assert_eq!(plan.applies, Some(applies));
        assert_eq!(plan.pending_generation, Some(generation));
        assert!(plan.scheduled());
    }
    let detail = read_pending(fixture!(
        "plan-change-view-v1/pending-after-idle-apply-now.json"
    ));
    assert!(detail.scheduled());
    assert_eq!(detail.pending_generation, Some(2));
    assert_eq!(detail.apply_mode, Some(ApplyMode::Now));
}

#[test]
fn repeating_a_reviewed_plan_returns_the_same_generation() {
    let repeated = sample(fixture!("runner-head-flush-v1/already_pending.json"));
    let (built, _) = flush(AGENT, Some(1));
    assert_eq!(built.params(), &repeated["request"]["params"]);
    let result = flushed(&wrapped(&reply_of(&repeated))).unwrap();
    assert_eq!(result.outcome, Outcome::AlreadyPending);
    assert_eq!(result.generation, Some(1));
    assert_eq!(result.applies_from_next_run, Some(true));

    let next_view = read_pending(fixture!("plan-change-view-v1/pending-next-view.json"));
    assert_eq!(next_view.apply_mode, Some(ApplyMode::NextView));
    assert_eq!(next_view.pending_generation, Some(1));
    let repeated = sample(fixture!(
        "runner-head-flush-v1/already_pending_next_view.json"
    ));
    let result = flushed(&wrapped(&reply_of(&repeated))).unwrap();
    assert_eq!(result.outcome, Outcome::AlreadyPending);
    assert_eq!(result.generation, next_view.pending_generation);
    assert_eq!(result.applies_from_next_run, Some(false));
}

fn sample(text: &str) -> Value {
    serde_json::from_str(text).expect("the pinned sample reads")
}

/// A desktop sample's one reply: `replies[0]` of the plan-change view's
/// samples, `reply` of the flush samples.
fn reply_of(sample: &Value) -> Value {
    sample
        .get("reply")
        .or_else(|| sample["replies"].get(0))
        .expect("a recorded reply")
        .clone()
}

/// A reply as Prefrontal's route sends it live: wrapped in `{"result": …}`.
/// The samples hold the bare reply inside it.
fn wrapped(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": reply })).unwrap()
}

fn read_pending(text: &str) -> Pending {
    let sample = sample(text);
    assert_eq!(
        sample["request"]["method"],
        Op::CoreRunnerHeadPendingChanges.name()
    );
    let agent = sample["request"]["params"]["agent_id"].as_str().unwrap();
    assert_eq!(
        pending_request(agent).params(),
        &sample["request"]["params"],
        "the app asks as Prefrontal recorded"
    );
    pending(&wrapped(&reply_of(&sample))).expect("the recorded reply reads")
}

fn refusal(sample: &Value) -> CallError {
    CallError::Module(serde_json::from_value(reply_of(sample)).expect("an error body"))
}

/// Every recorded `runner_head.pending_changes` reply reads, as Prefrontal
/// sends it: what changed, when it applies by itself, and which module each
/// change comes from.
#[test]
fn every_pending_sample_reads_as_prefrontal_answers_it() {
    let facts = read_pending(fixture!("plan-change-view-v1/pending-facts-only.json"));
    assert!(facts.pending && !facts.model_changes() && !facts.tools_change());
    assert!(!facts.notice_templates_changed && facts.other_plan_details_changed);
    assert_eq!(facts.applies, Some(Applies::Rebuild));
    assert_eq!(
        facts.model_after.as_ref().unwrap().model,
        "claude-sonnet-4-6"
    );
    assert_eq!(
        facts.model_before.as_ref().unwrap().model,
        "claude-sonnet-4-6"
    );
    assert_eq!(facts.schemas.as_deref(), Some("unavailable"));
    assert_eq!(facts.since_ms, Some(3));

    let templates = read_pending(fixture!("plan-change-view-v1/pending-templates-only.json"));
    assert_eq!(templates.applies, Some(Applies::Rebuild));
    assert!(templates.notice_templates_changed && !templates.other_plan_details_changed);
    assert!(!templates.model_changes() && !templates.tools_change());
    assert!(templates.system_text.is_empty());

    let schema = read_pending(fixture!("plan-change-view-v1/pending-tool-schema.json"));
    assert_eq!(schema.applies, Some(Applies::Rebuild));
    assert_eq!(schema.schemas, None);
    let tool = &schema.tools_changed[0];
    assert_eq!(
        (tool.name.as_str(), tool.module.as_deref()),
        ("example", Some("example-tools"))
    );
    assert_eq!(
        tool.after_schema.as_ref().unwrap()["properties"]["limit"]["maximum"],
        10
    );
    assert!(tool.before_schema.as_ref().unwrap()["properties"]["limit"]["maximum"].is_null());

    let both = read_pending(fixture!("runner-head-flush-v1/pending-tools-and-text.json"));
    assert!(!both.notice_templates_changed && !both.other_plan_details_changed);
    assert_eq!(both.tools_added, ["new_tool"]);
    assert_eq!(both.tools_removed, ["old_tool"]);
    assert_eq!(both.module_of("new_tool"), Some("tools-provider"));
    assert_eq!(both.module_of("old_tool"), Some("tools-provider"));
    let text = &both.system_text[0];
    assert_eq!(
        (text.change.as_str(), text.module.as_deref(), text.truncated),
        ("changed", Some("prefrontal"), false)
    );
    assert!(text.diff.as_deref().unwrap().contains("+New instruction."));

    let tools = read_pending(fixture!("runner-head-flush-v1/pending-tools-only.json"));
    assert!(tools.tools_change() && tools.system_text.is_empty());

    // An item over the size Prefrontal keeps says only that it changed.
    let hash = read_pending(fixture!("runner-head-flush-v1/pending-hash-only.json"));
    assert_eq!(hash.system_text[0].diff, None);
    assert_eq!(hash.system_text[0].module.as_deref(), Some("prefrontal"));

    for none in [
        fixture!("plan-change-view-v1/pending-model.json"),
        fixture!("plan-change-view-v1/pending-none.json"),
        fixture!("runner-head-flush-v1/pending-none.json"),
    ] {
        let none = read_pending(none);
        assert!(!none.pending && !none.tools_change() && !none.model_changes());
        assert_eq!((none.applies, none.since_ms), (None, None));
        assert_eq!((none.model_before, none.model_after), (None, None));
    }
}

/// Prefrontal's route wraps its answer; a bare body is not one this app
/// takes for an answer.
#[test]
fn a_pending_answer_reads_only_in_the_shape_the_route_sends() {
    let sample = sample(fixture!("plan-change-view-v1/pending-tool-schema.json"));
    let bare = serde_json::to_vec(&reply_of(&sample)).unwrap();
    assert!(pending(&bare).is_err());
    assert!(pending(&wrapped(&reply_of(&sample))).is_ok());
}

#[test]
fn an_unknown_applies_word_leaves_the_rest_of_the_pending_reply_intact() {
    let text = fixture!("plan-change-view-v1/pending-tool-schema.json");
    let mut reply = reply_of(&sample(text));
    let mut expected = read_pending(text);
    expected.applies = None;
    reply["applies"] = json!("later_on");
    assert_eq!(pending(&wrapped(&reply)).unwrap(), expected);
}

/// One changed tool or text this app can't read is left out, not the whole
/// answer.
#[test]
fn an_unreadable_change_is_left_out_and_the_rest_reads() {
    let mut reply = reply_of(&sample(fixture!(
        "runner-head-flush-v1/pending-tools-and-text.json"
    )));
    reply["system_text"]
        .as_array_mut()
        .unwrap()
        .push(json!({"diff": 4}));
    reply["tools_changed"] = json!([{"name": 7}, {"name": "kept"}]);
    let read = pending(&wrapped(&reply)).unwrap();
    assert_eq!(read.system_text.len(), 1);
    assert_eq!(read.tools_changed.len(), 1);
    assert_eq!(read.tools_changed[0].name, "kept");
    assert_eq!(read.tools_changed[0].before_schema, None);
}

#[test]
fn every_flush_sample_reads_as_prefrontal_answers_it() {
    let read = |text: &str| {
        let sample = sample(text);
        assert_eq!(sample["request"]["method"], Op::CoreRunnerHeadFlush.name());
        let agent = sample["request"]["params"]["agent_id"].as_str().unwrap();
        let (request, _) = flush(agent, None);
        assert_eq!(request.params(), &sample["request"]["params"]);
        assert_eq!(request.op(), Op::CoreRunnerHeadFlush);
        sample
    };
    let accepted = |text: &str| flushed(&wrapped(&reply_of(&read(text)))).unwrap();

    let idle = accepted(fixture!("plan-change-view-v1/flush-idle.json"));
    assert_eq!(idle.outcome, Outcome::Accepted);
    assert_eq!(
        (idle.run_in_progress, idle.applies_from_next_run),
        (Some(false), Some(true))
    );
    assert_eq!(idle.generation, Some(2));

    let running = accepted(fixture!("plan-change-view-v1/flush-running.json"));
    assert_eq!(running.outcome, Outcome::Accepted);
    assert_eq!(running.run_in_progress, Some(true));

    // An Alfonso whose runner refused the last plan update (`flush-parked`,
    // the runner couldn't fetch the plan under its scope) still takes the
    // flush.
    let parked = accepted(fixture!("plan-change-view-v1/flush-parked.json"));
    assert_eq!(
        (parked.outcome, parked.generation),
        (Outcome::Accepted, Some(1))
    );

    let changed = accepted(fixture!("runner-head-flush-v1/changed.json"));
    assert_eq!(changed.outcome, Outcome::Accepted);
    let persona = accepted(fixture!("runner-head-flush-v1/configured-persona.json"));
    assert_eq!(persona.outcome, Outcome::Accepted);
    assert_eq!(persona.applies_from_next_run, Some(true));
    assert_eq!(persona.generation, Some(1));

    for unchanged in [
        fixture!("plan-change-view-v1/flush-unchanged.json"),
        fixture!("runner-head-flush-v1/unchanged.json"),
    ] {
        let unchanged = accepted(unchanged);
        assert_eq!(unchanged.outcome, Outcome::Unchanged);
        assert_eq!(unchanged.applies_from_next_run, Some(false));
    }

    for not_runner in [
        fixture!("plan-change-view-v1/flush-refused.json"),
        fixture!("runner-head-flush-v1/refused-plugin-head.json"),
    ] {
        assert_eq!(
            refused(&refusal(&read(not_runner))),
            NotApplied::NotOnRunner
        );
    }
    let other = read(fixture!("runner-head-flush-v1/refused-non-operator.json"));
    assert_eq!(
        refused(&refusal(&other)),
        NotApplied::Refused { busy: false }
    );
}

#[test]
fn a_replaced_plan_is_not_a_retryable_refusal() {
    let answer = sample(fixture!("plan-change-view-v1/flush-pending-changed.json"));
    assert_eq!(
        flush(AGENT, Some(1)).0.params(),
        &answer["request"]["params"]
    );
    assert_eq!(reply_of(&answer)["detail"]["pending_generation"], 2);
    assert_eq!(refused(&refusal(&answer)), NotApplied::Changed);
    let queued = flushed(&wrapped(
        &json!({"outcome":"already_pending", "generation":188, "applies_from_next_run":true}),
    ))
    .unwrap();
    assert_eq!(queued.outcome, Outcome::AlreadyPending);
    assert_eq!(queued.generation, Some(188));
}

/// A press authorises a change only for this Alfonso and the version reviewed.
#[test]
fn apply_now_names_its_alfonso_and_its_exact_request_to_the_gate() {
    let (request, operation) = flush(AGENT, None);
    assert_eq!(operation.kind, "runner_head.flush");
    assert_eq!(operation.target, AGENT);
    assert_eq!(
        operation.choice,
        r#"{"method":"runner_head.flush","params":{"agent_id":"agent_00000011"}}"#
    );
    assert_ne!(flush("agent_00000022", None).1, operation);
    assert_eq!(request.params(), &json!({ "agent_id": AGENT }));
    let (checked, press) = flush(AGENT, Some(185));
    assert_eq!(
        checked.params(),
        &json!({"agent_id":AGENT,"pending_generation":185})
    );
    assert_ne!(press, operation);
    assert_ne!(press, flush(AGENT, Some(186)).1);
}

/// A flush is sent once. An answer that never came reads as maybe applied,
/// and nothing is sent again; a refusal is final too.
#[tokio::test]
async fn apply_now_sends_one_flush_and_never_resends_it() {
    let (request, _) = flush(AGENT, None);
    let lost = || {
        Err(CallError::OutcomeUnknown(
            std::io::Error::other("recorded lost answer").into(),
        ))
    };
    let not_runner = sample(fixture!("plan-change-view-v1/flush-refused.json"));
    type Check = fn(&Result<Flushed, NotApplied>) -> bool;
    let answers: [(Result<Vec<u8>, CallError>, Check); 3] = [
        (lost(), |result| {
            matches!(result, Err(NotApplied::Unknown(_)))
        }),
        (Err(refusal(&not_runner)), |result| {
            matches!(result, Err(NotApplied::NotOnRunner))
        }),
        (
            Ok(wrapped(&reply_of(&sample(fixture!(
                "plan-change-view-v1/flush-running.json"
            ))))),
            |result| matches!(result, Ok(flushed) if flushed.run_in_progress == Some(true)),
        ),
    ];
    for (answer, expected) in answers {
        let mut sent = Vec::new();
        let result = flush_using(&request, |op, params| {
            sent.push((op, params));
            std::future::ready(answer)
        })
        .await;
        assert!(expected(&result), "{result:?}");
        assert_eq!(
            sent,
            [(Op::CoreRunnerHeadFlush, json!({ "agent_id": AGENT }))]
        );
    }
}

/// The fleet's watch recorded with the samples: a resync whose row carries a
/// waiting plan, then a patch whose `null` takes it away when it applied.
#[test]
fn a_fleet_row_carries_a_waiting_plan_until_a_null_clears_it() {
    let watch = sample(fixture!("plan-change-view-v1/fleet-status-watch.json"));
    let id = "switch-app-head";
    let mut held = Residences::default();
    let notice = |at: usize| {
        Update::Notice(notice_for_tests(
            &serde_json::to_vec(&watch["replies"][at]).unwrap(),
        ))
    };
    held.apply(notice(0));
    let waiting = Waiting {
        pending: 1,
        pending_generation: Some(1),
        apply_mode: Some(ApplyMode::FreePoints),
        since_ms: Some(1_700_000_000_000),
        applies: Some(Applies::Rebuild),
        model_change: Some(false),
        internal_only: Some(false),
    };
    assert_eq!(held.rows[id].plan.as_ref(), Some(&waiting));
    let before = held.rows[id].clone();
    let changed = held.apply(notice(1));
    assert_eq!(changed.agents, [id]);
    assert_eq!(held.rows[id].plan, None, "a null patch clears the plan");
    assert_eq!(
        Residence {
            plan: Some(waiting.clone()),
            ..held.rows[id].clone()
        },
        before,
        "the rest of the row stays"
    );

    // The one-call fleet read carries the same field.
    let status = sample(fixture!("plan-change-view-v1/fleet-status.json"));
    let row: Residence = serde_json::from_value(status["replies"][0]["agents"][0].clone()).unwrap();
    assert_eq!(row.plan, Some(waiting));
}

#[test]
fn fleet_reads_keep_internal_only_distinct_from_notice_template_changes() {
    for (status, watch, internal_only) in [
        (
            fixture!("plan-change-view-v1/fleet-status-internal-only.json"),
            fixture!("plan-change-view-v1/fleet-status-watch-internal-only.json"),
            true,
        ),
        (
            fixture!("plan-change-view-v1/fleet-status-notice-templates.json"),
            fixture!("plan-change-view-v1/fleet-status-watch-notice-templates.json"),
            false,
        ),
    ] {
        let status: Residence =
            serde_json::from_value(reply_of(&sample(status))["agents"][0].clone()).unwrap();
        let watch = sample(watch);
        let notice = |at: usize| {
            Update::Notice(notice_for_tests(
                &serde_json::to_vec(&watch["replies"][at]).unwrap(),
            ))
        };
        let mut held = Residences::default();
        held.apply(notice(0));
        let plan = held.rows[&status.agent_id].plan.as_ref().unwrap();
        assert_eq!(plan.internal_only, Some(internal_only));
        assert_eq!(Some(plan), status.plan.as_ref());
        held.apply(notice(1));
        assert_eq!(held.rows[&status.agent_id].plan, None);
    }
}

#[test]
fn a_model_only_change_has_no_plan_on_the_fleet_row_or_watch() {
    let status = sample(fixture!(
        "plan-change-view-v1/fleet-status-model-change.json"
    ));
    let row: Residence = serde_json::from_value(status["replies"][0]["agents"][0].clone()).unwrap();
    assert_eq!(row.agent_id, "switch-app-head");
    assert_eq!(row.plan, None);

    let watch = sample(fixture!(
        "plan-change-view-v1/fleet-status-watch-model-change.json"
    ));
    let mut held = Residences::default();
    held.apply(Update::Notice(notice_for_tests(
        &serde_json::to_vec(&watch["replies"][0]).unwrap(),
    )));
    assert!(held.read);
    assert_eq!(held.rows["switch-app-head"], row);
}

/// A row with no `plan` has none waiting; one whose plan this app can't read
/// still reads, without a plan.
#[test]
fn a_row_without_a_readable_plan_still_reads() {
    let status = sample(fixture!("plan-change-view-v1/fleet-status.json"));
    let mut row = status["replies"][0]["agents"][0].clone();
    row["plan"] = json!({"pending": "three"});
    let read: Residence = serde_json::from_value(row.clone())
        .expect("a row whose plan this app can't read still reads");
    assert_eq!(read.plan, None);
    assert_eq!(read.pending_ask_count, Some(0));
    row.as_object_mut().unwrap().remove("plan");
    let read: Residence = serde_json::from_value(row).unwrap();
    assert_eq!(read.plan, None);
}

#[test]
fn an_unknown_applies_word_is_absent_and_the_rest_of_the_fleet_row_reads() {
    let status = sample(fixture!("plan-change-view-v1/fleet-status.json"));
    let mut row = status["replies"][0]["agents"][0].clone();
    let mut expected: Residence = serde_json::from_value(row.clone()).unwrap();
    expected.plan.as_mut().unwrap().applies = None;

    row["plan"]["applies"] = json!("later_on");
    let read: Residence = serde_json::from_value(row).unwrap();
    assert_eq!(
        read.plan.as_ref().unwrap().applies,
        None,
        "an unknown applies word must not claim a rebuild"
    );
    assert_eq!(read, expected);
}

mod next_view;
mod paired;
