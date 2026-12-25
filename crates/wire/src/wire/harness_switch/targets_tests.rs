//! `agent.switch_targets`: every pinned sample decodes in the live
//! `{"result": …}` shape Prefrontal's unary replies come in (the samples
//! record the bare payload), one unreadable entry never costs the rest, and
//! an older Prefrontal is told apart from a read that failed.

use std::path::PathBuf;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const DIR: &str = "../../fixtures/harness-switch-targets-v1";

const SAMPLES: [&str; 5] = [
    "targets-agent-moving.json",
    "targets-antigravity-offered.json",
    "targets-model-runner.json",
    "targets-move-unavailable.json",
    "targets-thalamus-opencode2.json",
];

fn sample(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(DIR)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).expect("a pinned targets sample")).unwrap()
}

fn payload(name: &str) -> Value {
    sample(name)["replies"][0].clone()
}

fn bytes(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(value.to_string().into_bytes())
}

fn live(payload: &Value) -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": payload}))
}

fn refused(code: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(json!({"code": code, "message": "recorded"})).unwrap(),
    ))
}

/// What a decoded target reads as, for comparing against the samples.
fn summary(target: &Target) -> (&str, &str, &str, bool, Option<&str>) {
    (
        &target.harness,
        &target.runner_module,
        &target.title,
        target.offered,
        target.reason.as_deref(),
    )
}

#[test]
fn every_pinned_targets_sample_decodes_in_the_live_shape() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DIR);
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect();
    on_disk.sort();
    assert_eq!(on_disk, SAMPLES, "every pinned sample is read here");
    for name in SAMPLES {
        let sample = sample(name);
        assert_eq!(sample["request"]["method"], "agent.switch_targets");
        let body: Value = serde_json::from_slice(&targets("switch-app-head").body()).unwrap();
        assert_eq!(body["params"], sample["request"]["params"], "{name}");
        let reply = &sample["replies"][0];
        let wrapped = targets_reply(live(reply)).expect(name);
        let served = reply["targets"].as_array().unwrap();
        assert_eq!(wrapped.len(), served.len(), "{name}: no entry is lost");
        for (target, entry) in wrapped.iter().zip(served) {
            assert_eq!(target.harness, entry["harness"], "{name}");
            assert_eq!(target.runner_module, entry["runnerModule"], "{name}");
            assert_eq!(target.title, entry["title"], "{name}");
            assert_eq!(target.offered, entry["offered"], "{name}");
            assert_eq!(target.reason.as_deref(), entry["reason"].as_str(), "{name}");
        }
    }
    assert_eq!(targets("a").op().name(), "agent.switch_targets");
}

#[test]
fn each_sample_lists_the_harnesses_in_prefrontals_order() {
    let read = |name| targets_reply(live(&payload(name))).unwrap();
    let opencode = read("targets-thalamus-opencode2.json");
    assert_eq!(
        opencode.iter().map(summary).collect::<Vec<_>>(),
        [
            (
                OPENCODE,
                "thalamus-harness",
                "OpenCode 2",
                false,
                Some("same_harness")
            ),
            (CLAUDE_CODE, "thalamus-harness", "Claude Code", true, None),
            (
                ANTIGRAVITY,
                "thalamus-harness",
                "Antigravity",
                false,
                Some("harness_unsupported")
            ),
            (MODEL_RUNNER, "broca", "Model Runner", true, None),
        ]
    );
    // Once Third-Party Harnesses declares the move, Antigravity is offered
    // like any other target, by its own row.
    let antigravity = read("targets-antigravity-offered.json");
    assert_eq!(
        antigravity
            .iter()
            .filter(|target| target.offered)
            .map(|target| target.harness.as_str())
            .collect::<Vec<_>>(),
        [CLAUDE_CODE, ANTIGRAVITY, MODEL_RUNNER]
    );
    let runner = read("targets-model-runner.json");
    assert_eq!(
        runner
            .iter()
            .map(|target| target.reason.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("harness_unsupported"),
            Some("harness_unsupported"),
            Some("harness_unsupported"),
            Some("same_harness")
        ]
    );
    let moving = read("targets-agent-moving.json");
    assert!(
        moving
            .iter()
            .all(|target| !target.offered && target.reason.as_deref() == Some("agent_moving"))
    );
    assert!(moving.iter().all(|target| target.missing.is_empty()));
}

/// The refusal's detail names the modules a move to Model Runner still
/// needs, as `agent.switch_harness` would.
#[test]
fn move_unavailable_keeps_the_missing_modules() {
    let unavailable = targets_reply(live(&payload("targets-move-unavailable.json"))).unwrap();
    let runner = &unavailable[3];
    assert_eq!(runner.harness, MODEL_RUNNER);
    assert!(!runner.offered);
    assert_eq!(runner.reason.as_deref(), Some("move_unavailable"));
    assert_eq!(runner.missing, ["broca", "broca"]);
    assert!(unavailable[1].offered);
    // A refusal without a detail names no module.
    assert_eq!(unavailable[2].harness, ANTIGRAVITY);
    assert_eq!(
        unavailable[2].reason.as_deref(),
        Some("harness_unsupported")
    );
    assert!(unavailable[2].missing.is_empty());
    assert!(unavailable[0].missing.is_empty());
}

#[test]
fn an_unreadable_entry_is_left_out_and_the_rest_show() {
    let mut reply = payload("targets-thalamus-opencode2.json");
    reply["targets"][1] = json!({"harness": "claude-code", "offered": "yes"});
    let read = targets_reply(live(&reply)).unwrap();
    assert_eq!(
        read.iter()
            .map(|target| target.harness.as_str())
            .collect::<Vec<_>>(),
        [OPENCODE, ANTIGRAVITY, MODEL_RUNNER]
    );
}

#[test]
fn a_reason_or_harness_this_app_doesnt_know_is_kept_as_it_came() {
    let reply = json!({"targets": [{
        "harness": "pi", "runnerModule": "pi-runner", "title": "Pi",
        "offered": false, "reason": "pi_sleeping", "detail": {"why": "nap"},
    }]});
    let read = targets_reply(live(&reply)).unwrap();
    assert_eq!(
        read.iter().map(summary).collect::<Vec<_>>(),
        [("pi", "pi-runner", "Pi", false, Some("pi_sleeping"))]
    );
    assert!(read[0].missing.is_empty());
}

/// An older Prefrontal refuses the operation itself; anything else is a
/// read that may work later, which never stands for an older one.
#[test]
fn an_older_prefrontal_is_told_apart_from_a_failed_read() {
    for code in [
        "unknown_method",
        "unknown_operation",
        "method_not_found",
        "not_implemented",
        "unsupported_operation",
    ] {
        assert_eq!(
            targets_reply(refused(code)),
            Err(TargetsFailure::NotOffered),
            "{code}"
        );
    }
    let not_shared = CallError::NotSent(Box::new(super::super::conn::ReadNotShared {
        method: Some("agent.switch_targets"),
        computer: None,
    }));
    assert_eq!(
        targets_reply(Err(not_shared)),
        Err(TargetsFailure::NotOffered),
        "a paired computer that doesn't share the read is older"
    );
    for failed in [
        refused("store_unavailable"),
        refused("agent_unknown"),
        Err(CallError::NotSent(std::io::Error::other("recorded").into())),
        bytes(&json!({"result": {"targets": "none"}})),
        bytes(&json!({"result": {}})),
    ] {
        assert_eq!(targets_reply(failed), Err(TargetsFailure::Failed));
    }
}

#[test]
fn routing_is_asked_under_the_runner_the_list_names() {
    assert_eq!(
        choices_params_under("broca", MODEL_RUNNER),
        json!({"runner_module": "broca", "harness": "broca"})
    );
    assert_eq!(
        choices_params(CLAUDE_CODE),
        Some(choices_params_under("thalamus-harness", CLAUDE_CODE))
    );
}
