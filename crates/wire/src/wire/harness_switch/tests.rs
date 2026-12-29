use std::path::PathBuf;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::residence::Residence;

const DIR: &str = "../../fixtures/harness-switch-app-v1";
/// The replies of a newer Agent Coordination, whose moves have no step for the
/// undo history.
const NEWER: &str = "../../fixtures/harness-switch-app-v2";

fn samples() -> Vec<(String, Value)> {
    samples_in(DIR)
}

fn samples_in(dir: &str) -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("the pinned harness-switch samples")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).unwrap();
            (name, serde_json::from_slice(&bytes).unwrap())
        })
        .collect()
}

fn sample(name: &str) -> Value {
    samples()
        .into_iter()
        .find(|(file, _)| file == name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .1
}

/// A unary reply as Prefrontal's management surface sends it live: the
/// sample's payload inside `{"result": …}`.
fn live(payload: &Value) -> Result<Vec<u8>, CallError> {
    Ok(json!({"result": payload}).to_string().into_bytes())
}

fn refusal(body: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(body.clone()).expect("a recorded refusal"),
    ))
}

fn is_refusal(reply: &Value) -> bool {
    reply.get("code").is_some()
}

fn record(name: &str) -> Switch {
    let sample = sample(name);
    status_reply(live(&sample["replies"][0])).unwrap().unwrap()
}

/// Every pinned file decodes: each start, stop and status reply through the
/// decoder the app uses for its live shape, each watch notice bare, and each
/// fleet row with its move summary.
#[test]
fn every_pinned_sample_decodes() {
    let all = [samples(), samples_in(NEWER)];
    assert_eq!(all.each_ref().map(Vec::len), [39, 39], "the pinned sets");
    for (name, sample) in all.iter().flatten() {
        let method = sample["request"]["method"].as_str().unwrap();
        let replies = sample["replies"].as_array().unwrap();
        assert!(!replies.is_empty(), "{name} has no reply");
        for reply in replies {
            match method {
                "agent.switch_harness" if is_refusal(reply) => {
                    let code = reply["code"].as_str().unwrap();
                    match start_reply(refusal(reply)).unwrap_err() {
                        StartFailure::FonsoMoving => {
                            assert!(
                                matches!(code, "agent_moving" | "agent_move_frozen"),
                                "{name}"
                            );
                        }
                        StartFailure::MoveUnavailable { .. } => {
                            assert_eq!(code, "move_unavailable", "{name}");
                        }
                        StartFailure::Other(failure) => {
                            assert_eq!(failure, Failure::Refused(code.into()), "{name}");
                        }
                    }
                }
                "agent.switch_harness" => {
                    let started = start_reply(live(reply)).expect(name);
                    assert_eq!(started.switch_id, reply["switchId"]);
                }
                "agent.switch_harness_cancel" if is_refusal(reply) => {
                    assert_eq!(
                        cancel_reply(refusal(reply)),
                        Err(Failure::Refused("switch_not_cancellable".into())),
                        "{name}"
                    );
                }
                "agent.switch_harness_cancel" => {
                    let record = cancel_reply(live(reply)).expect(name).expect(name);
                    assert_eq!(record.switch_id, reply["switch"]["switchId"]);
                }
                "agent.switch_status" => {
                    let record = status_reply(live(reply)).expect(name).expect(name);
                    let steps = reply["switch"]["steps"].as_array().unwrap();
                    assert_eq!(record.steps.len(), steps.len(), "{name}");
                }
                "agent.switch_status_watch" => {
                    notice(reply.to_string().as_bytes()).expect(name);
                }
                "fleet.status" | "fleet.status_watch" => {
                    for row in reply["agents"].as_array().unwrap() {
                        if row.get("activity").is_none() {
                            // A patch, not a whole row.
                            continue;
                        }
                        let row: Residence = serde_json::from_value(row.clone()).expect(name);
                        let summary = row.switch.expect("the sample row has a move");
                        assert_eq!(summary.state, State::Running);
                        assert_eq!(summary.to.harness, CLAUDE_CODE);
                        assert!(summary.open());
                    }
                }
                other => panic!("{name}: an operation this test doesn't know: {other}"),
            }
        }
    }
}

#[test]
fn move_unavailable_keeps_modules_for_the_dialog_and_operations_for_the_log() {
    let sample = sample("start-move-unavailable.json");
    let error = refusal(&sample["replies"][0]);
    let Err(CallError::Module(refusal)) = &error else {
        panic!("the recorded move is refused");
    };
    let detail = move_unavailable(&refusal.code, refusal.detail.as_ref()).unwrap();
    assert!(!detail.retryable);
    assert_eq!(detail.missing.len(), 11);
    assert_eq!(detail.missing[0].module, "thalamus-harness");
    assert_eq!(detail.missing[0].operation, "harness_move.freeze");
    assert_eq!(detail.missing[10].operation, "harness_move.install_view");
    assert_eq!(
        start_reply(error),
        Err(StartFailure::MoveUnavailable {
            modules: detail
                .missing
                .into_iter()
                .map(|entry| entry.module)
                .collect(),
            retryable: false,
        })
    );
}

#[test]
fn requests_match_the_pinned_requests() {
    let model = ModelRef {
        provider: "anthropic".into(),
        model: "claude".into(),
    };
    let params = |request: &Request| -> Value {
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        body["params"].clone()
    };
    let start_sample = sample("start.json");
    assert_eq!(start_sample["request"]["method"], "agent.switch_harness");
    assert_eq!(
        params(&start("switch-app-head", CLAUDE_CODE, &model, false)),
        start_sample["request"]["params"]
    );
    let cancel_sample = sample("cancel-before-point-of-no-return.json");
    assert_eq!(
        params(&cancel(
            "switch-app-head",
            "00000000000000000000000000000001"
        )),
        cancel_sample["request"]["params"]
    );
    assert_eq!(
        params(&status("switch-app-head")),
        sample("status-check.json")["request"]["params"]
    );
    assert_eq!(
        watch_params("switch-app-head"),
        sample("switch-status-watch.json")["request"]["params"]
    );
    assert_eq!(
        start("a", CLAUDE_CODE, &model, false).op().name(),
        "agent.switch_harness"
    );
    assert_eq!(cancel("a", "s").op().name(), "agent.switch_harness_cancel");
}

/// Routing lists a destination's models under the runner that hosts it, and
/// always for that harness alone.
#[tokio::test]
async fn model_lists_are_asked_for_each_destination() {
    for (harness, runner) in [
        (CLAUDE_CODE, "thalamus-harness"),
        (OPENCODE, "thalamus-harness"),
        (MODEL_RUNNER, "broca"),
    ] {
        let mut sent = None;
        let _ = read_choices_using(harness, |params| {
            sent = Some(params);
            std::future::ready(Err(CallError::NotSent(
                std::io::Error::other("recorded").into(),
            )))
        })
        .await;
        assert_eq!(
            sent,
            Some(json!({"runner_module": runner, "harness": harness}))
        );
    }
    assert_eq!(choices_params("pi"), None);
}

#[test]
fn the_wrap_up_carries_its_figures_and_when_it_goes_on() {
    let record = record("status-wrap-up-waiting.json");
    let wrap = record.current().unwrap();
    assert_eq!(wrap.name, StepName::WrapUp);
    assert_eq!(wrap.state, StepState::Waiting);
    assert_eq!(wrap.until_ms, Some(1_700_000_060_000));
    assert_eq!(wrap.figures, Some(Figures { done: 8, total: 20 }));
    assert!(record.cancellable);
    assert_eq!(record.to.harness, MODEL_RUNNER);
    assert!(
        record
            .steps
            .iter()
            .any(|step| step.name == StepName::Import)
    );
}

#[test]
fn the_code_history_step_reads_by_its_own_name() {
    let record = record("status-code-history.json");
    assert_eq!(record.current().unwrap().name, StepName::CodeHistory);
}

/// A newer Agent Coordination copies the undo history without a step for it.
#[test]
fn a_newer_move_has_no_step_for_the_undo_history() {
    let mut moves = 0;
    for (name, sample) in samples_in(NEWER) {
        for reply in sample["replies"].as_array().unwrap() {
            if reply
                .get("switch")
                .is_none_or(|switch| !switch["steps"].is_array())
            {
                continue;
            }
            let record = status_reply(live(reply)).expect(&name).expect(&name);
            moves += 1;
            assert!(
                record
                    .steps
                    .iter()
                    .all(|step| step.name != StepName::CodeHistory),
                "{name}"
            );
            assert!(record.current().is_none_or(|step| match &step.name {
                StepName::Other(_) => name == "status-unknown-step.json",
                _ => true,
            }));
        }
    }
    assert!(moves > 20);
}

#[test]
fn a_word_this_app_does_not_know_keeps_the_record() {
    let record = record("status-unknown-step.json");
    assert_eq!(
        record.current().unwrap().name,
        StepName::Other("future_step".into())
    );
    let mut raw = sample("status-check.json")["replies"][0].clone();
    raw["switch"]["state"] = json!("paused_for_tea");
    raw["switch"]["steps"][0]["state"] = json!("sleeping");
    raw["switch"]["steps"][1] = json!("not a step");
    let record = status_reply(live(&raw)).unwrap().unwrap();
    assert_eq!(record.state, State::Other("paused_for_tea".into()));
    assert!(record.state.open(), "an unknown move state reads as open");
    assert_eq!(record.steps[0].state, StepState::Other("sleeping".into()));
    assert_eq!(
        record.steps.len(),
        8,
        "only the unreadable step is left out"
    );
}

#[test]
fn ended_moves_say_why() {
    let stuck = record("status-stuck-source-advanced.json");
    assert_eq!(stuck.state, State::Stuck);
    assert_eq!(stuck.failed().unwrap().name, StepName::FirstView);
    assert_eq!(stuck.stopped.as_ref().unwrap().code, "source_advanced");
    let aborted = record("status-aborted-cancelled.json");
    assert_eq!(aborted.state, State::Aborted);
    assert!(!aborted.state.open());
    assert_eq!(aborted.from.as_ref().unwrap().harness, OPENCODE);
    // A stop that hasn't been confirmed yet still runs, and offers no stop.
    let chain = sample("cancel-chain-started.json");
    let chain = cancel_reply(live(&chain["replies"][0])).unwrap().unwrap();
    assert_eq!(chain.state, State::Running);
    assert!(!chain.cancellable);
}

/// A move stopped before anything moved: its wrap-up stalled, so no summary
/// came and nothing moved. It reads as aborted, with the wrap-up's figures
/// showing how far the summary got.
#[test]
fn an_aborted_move_whose_wrap_up_stalled_reads() {
    let aborted = record("status-aborted-wrap-up-stalled.json");
    assert_eq!(aborted.state, State::Aborted);
    assert!(!aborted.state.open());
    assert_eq!(aborted.stopped.as_ref().unwrap().code, "wrap_up_stalled");
    let wrap_up = aborted.failed().unwrap();
    assert_eq!(wrap_up.name, StepName::WrapUp);
    assert_eq!(wrap_up.figures, Some(Figures { done: 0, total: 2 }));
    assert!(!aborted.cancellable);
}

#[test]
fn the_watch_starts_with_no_move_then_follows_one() {
    let sample = sample("switch-status-watch.json");
    let notices: Vec<_> = sample["replies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reply| notice(reply.to_string().as_bytes()).unwrap())
        .collect();
    assert_eq!(notices[0], Notice::Resync(None));
    let mut followed = Followed::default();
    assert!(
        followed.apply(None, NOW),
        "the first answer is news: no move"
    );
    assert!(followed.read);
    for notice in &notices[1..] {
        let Notice::Changes(record) = notice else {
            panic!("a later notice is a change")
        };
        assert!(followed.apply(record.clone(), NOW));
    }
    let open = followed.open().unwrap();
    assert_eq!(open.current().unwrap().state, StepState::Waiting);
    assert!(
        !followed.apply(Some(open.clone()), NOW),
        "the same record again"
    );
}

#[test]
fn a_unary_reply_is_read_in_its_live_wrapping() {
    let sample = sample("status-check.json");
    let bare = Ok(sample["replies"][0].to_string().into_bytes());
    assert_eq!(status_reply(bare), Err(Failure::Unanswered));
    assert!(status_reply(live(&sample["replies"][0])).unwrap().is_some());
    assert_eq!(status_reply(live(&json!({"switch": null}))), Ok(None));
}

/// A moment after the recorded moves ended.
const NOW: i64 = 1_700_000_060_000;

/// The page may be closed while a move stops. Opened again, it says so for a
/// day; one that stopped earlier, or arrived, is no news.
#[test]
fn a_move_that_stopped_unseen_shows_for_a_day() {
    let mut samples = samples_in(NEWER).into_iter();
    let (_, recorded) = samples
        .find(|(name, _)| name == "status-aborted-step-refused.json")
        .unwrap();
    let recorded = &recorded["replies"][0];
    let stopped = status_reply(live(recorded)).unwrap().unwrap();
    let ended = stopped.ended_at_ms.unwrap();
    for (at, shows) in [
        (ended, true),
        (ended + STOPPED_STAYS_MS - 1, true),
        (ended + STOPPED_STAYS_MS, false),
    ] {
        let mut followed = Followed::default();
        followed.apply(Some(stopped.clone()), at);
        assert_eq!(followed.record.is_some(), shows, "{at}");
    }
    let undated = Switch {
        ended_at_ms: None,
        ..stopped
    };
    let mut followed = Followed::default();
    followed.apply(Some(undated), ended);
    assert_eq!(followed.record, None);
}

#[test]
fn an_ending_shows_only_for_a_move_seen_open() {
    let running = record("status-check.json");
    let mut done = record("status-done.json");
    done.switch_id = running.switch_id.clone();
    // An older move that ended before the app followed it is no news.
    let mut fresh = Followed::default();
    fresh.apply(Some(done.clone()), NOW);
    assert_eq!(fresh.record, None);
    // One seen open keeps its ending, even past a later `null`.
    let mut seen = Followed::default();
    seen.apply(Some(running.clone()), NOW);
    seen.apply(Some(done.clone()), NOW);
    assert_eq!(seen.record.as_ref(), Some(&done));
    seen.apply(None, NOW);
    assert_eq!(seen.record.as_ref(), Some(&done));
    assert!(seen.open().is_none());
    // `null` while a move was open: it closed without the app seeing how.
    let mut closed = Followed::default();
    closed.apply(Some(running.clone()), NOW);
    closed.apply(None, NOW);
    assert_eq!(closed.record, None);
    // A move started by a press here keeps its ending though it ended first.
    let mut pressed = Followed {
        started: Some(done.switch_id.clone()),
        ..Followed::default()
    };
    pressed.apply(Some(done.clone()), NOW);
    assert_eq!(pressed.record.as_ref(), Some(&done));
}

#[test]
fn a_fleet_row_without_a_readable_summary_still_reads() {
    let mut row = sample("fleet-status.json")["replies"][0]["agents"][0].clone();
    row["switch"] = json!("moving");
    let read: Residence = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(read.switch, None);
    row.as_object_mut().unwrap().remove("switch");
    let read: Residence = serde_json::from_value(row).unwrap();
    assert_eq!(read.switch, None);
}
