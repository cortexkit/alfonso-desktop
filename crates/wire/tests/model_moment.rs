//! Read the new cost replies and prove the older selection readers still
//! receive the model even when the runner defers an immediate change.

use alfonso_wire::wire::{Op, head_model, model_change::Target, quick_sessions};
use serde_json::{Value, json};

fn sample(set: &str, name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/{set}/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn check_current(result: &Value, follows_chat: bool) {
    let current: head_model::Selection = serde_json::from_value(result["current"].clone()).unwrap();
    assert!(!current.provider.is_empty() && !current.model.is_empty());
    assert_eq!(json!(current), result["current"]);
    // A turn that chose its own model has no basis for changing it here.
    for field in ["run_id", "basis"] {
        if follows_chat {
            assert!(
                result[field].as_str().is_some_and(|s| !s.is_empty()),
                "{field}"
            );
        } else {
            assert!(result.get(field).is_none(), "{field}");
        }
    }
}

fn check_coordination_sample(target: Target<'_>, request: &Value, result: &Value, supported: bool) {
    let picked = serde_json::from_value(request["params"]["model"].clone()).unwrap();
    let (op, params) = target.costs(&picked);
    assert_eq!(request, &json!({"method":op.name(),"params":params}));
    let wire = serde_json::to_vec(&json!({"result":result})).unwrap();
    let passed: Value = serde_json::from_slice(target.result(&wire).unwrap()).unwrap();
    assert_eq!(&passed, result);
    assert_eq!(passed["model"], params["model"]);
    check_current(&passed, supported);
    assert_eq!(passed["ask"], supported);
    if supported {
        assert!(!passed["next_step"].as_array().unwrap().is_empty());
    } else {
        assert_eq!(passed["next_step"], json!([]));
        assert_eq!(passed["next_run"], json!([]));
    }
}

/// Agent Coordination adds only the target id to a runner's reading. The
/// shared chooser must receive the original decision even if both lists are
/// empty, or a cache reread has no known size.
#[test]
fn the_target_check_passes_the_runners_question_independently_of_the_cost_count() {
    for (name, ask, follows_chat, counts) in [
        ("a-cost-without-a-number", true, true, [1, 1]),
        ("a-smaller-model", true, true, [6, 5]),
        ("another-model", true, true, [3, 2]),
        ("costs-unknown", true, true, [0, 0]),
        ("turn-with-its-own-model", false, false, [1, 1]),
        ("no-turn-runs", false, false, [2, 2]),
        ("effort-costs-nothing", false, true, [0, 0]),
        ("effort-costs-the-cache", true, true, [1, 1]),
        ("not-offered", true, true, [4, 3]),
        ("same-model", false, true, [0, 0]),
    ] {
        let path = format!(
            "{}/../../fixtures/thalamus-model-change-costs-v1-pretag-2/{name}.reply.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let raw: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for (target, key) in [
            (Target::Fonso("example"), "agent_id"),
            (Target::QuickSession("example"), "id"),
        ] {
            let mut answer = raw.clone();
            assert!(
                answer
                    .as_object_mut()
                    .unwrap()
                    .insert(key.into(), json!("example"))
                    .is_none()
            );
            let body = serde_json::to_vec(&json!({"result":answer})).unwrap();
            let got: Value = serde_json::from_slice(target.result(&body).unwrap()).unwrap();
            assert_eq!(got, answer, "{name}");
            assert_eq!(got["ask"], ask);
            check_current(&got, follows_chat);
            for (when, count) in ["next_step", "next_run"].into_iter().zip(counts) {
                assert_eq!(got[when].as_array().unwrap().len(), count, "{name} {when}");
                if matches!(name, "a-cost-without-a-number" | "turn-with-its-own-model") {
                    assert_eq!(got[when], json!([{"code":"cache_lost"}]));
                }
            }
        }
    }
}

#[test]
fn explicitly_waiting_for_the_end_of_the_turn_carries_no_basis_on_either_route() {
    let head = sample("runner-head-set-model-v1", "next-run");
    let quick = sample("quick-sessions-v1", "model-moment");
    let after = &quick["supported"]["change_after_this_turn"];
    for (op, pair, target, result) in [
        (
            Op::CoreRunnerHeadSetModel,
            &head,
            "agent_id",
            &head["reply"],
        ),
        (
            Op::CoreSessionSetModel,
            after,
            "id",
            &after["reply"]["result"],
        ),
    ] {
        let params = &pair["request"]["params"];
        let id = params[target].as_str().unwrap();
        assert_eq!(pair["request"]["method"], op.name());
        assert_eq!(params["model_from"], "next_run");
        assert!(params.get("model_basis").is_none());
        assert_eq!(result["model_from"], "next_run");
        let bytes = serde_json::to_vec(&json!({"result":result})).unwrap();
        let chosen = if op == Op::CoreSessionSetModel {
            let owner = result["session"]["computer"]["id"].as_str().unwrap();
            let row = quick_sessions::set_model_outcome(Ok(&bytes), owner, id).unwrap();
            assert_eq!(row.activity, Some(quick_sessions::Activity::Working));
            row.model
        } else {
            assert_eq!(result[target], id);
            let ack = head_model::changed(&bytes).unwrap();
            assert!(ack.refresh.unwrap().applies_from_next_run);
            ack.model
        };
        assert_eq!(
            params,
            &json!({(target):id,"model":chosen,"model_from":"next_run"})
        );
    }
}

#[test]
fn a_fonso_can_be_changed_but_not_at_the_requested_step() {
    const SET: &str = "runner-head-set-model-v1";
    let costs = sample(SET, "costs");
    let id = costs["request"]["params"]["agent_id"].as_str().unwrap();
    for (sample, ask) in [(&costs, true), (&sample(SET, "costs-unsupported"), false)] {
        check_coordination_sample(Target::Fonso(id), &sample["request"], &sample["reply"], ask);
    }
    for (name, actual) in [
        ("next-step", "next_step"),
        ("next-run-because-old-basis", "next_run"),
        ("unsupported", "next_run"),
    ] {
        let pair = sample(SET, name);
        let request = &pair["request"];
        assert_eq!(request["method"], Op::CoreRunnerHeadSetModel.name());
        assert_eq!(request["params"]["agent_id"], id);
        assert_eq!(request["params"]["model_from"], "next_step");
        assert_eq!(
            request["params"]["model_basis"] == costs["reply"]["basis"],
            name != "next-run-because-old-basis"
        );
        let reply = &pair["reply"];
        assert_eq!(reply["model_from"], actual);
        assert_eq!(reply["agent_id"], id);
        let got =
            head_model::changed(&serde_json::to_vec(&json!({"result":reply})).unwrap()).unwrap();
        assert!(got.changed);
        assert_eq!(json!(got.model), request["params"]["model"]);
        assert_eq!(
            got.refresh.unwrap().applies_from_next_run,
            actual == "next_run"
        );
    }
}

#[test]
fn the_quick_session_reply_names_the_chosen_model_not_proof_of_when_it_runs() {
    let pairs = sample("quick-sessions-v1", "model-moment");
    for (name, actual) in [("supported", "next_step"), ("unsupported", "next_run")] {
        let costs = &pairs[name]["costs"];
        let id = costs["request"]["params"]["id"].as_str().unwrap();
        check_coordination_sample(
            Target::QuickSession(id),
            &costs["request"],
            &costs["reply"]["result"],
            name == "supported",
        );
        let change = &pairs[name]["change"];
        let params = &change["request"]["params"];
        assert_eq!(change["request"]["method"], Op::CoreSessionSetModel.name());
        assert_eq!(params["id"], id);
        assert_eq!(params["model_from"], "next_step");
        if name == "supported" {
            assert_eq!(params["model_basis"], costs["reply"]["result"]["basis"]);
        }
        let result = &change["reply"]["result"];
        assert_eq!(result["model_from"], actual);
        let body = serde_json::to_vec(&change["reply"]).unwrap();
        let owner = result["session"]["computer"]["id"].as_str().unwrap();
        let got = quick_sessions::set_model_outcome(Ok(&body), owner, id).unwrap();
        assert_eq!(json!(got.model), params["model"]);
        assert!(quick_sessions::set_model_outcome(Ok(&body), "other", id).is_err());
        let older = quick_sessions::set_model(id, &got.model);
        assert_eq!(older.params(), &costs["request"]["params"]);
    }
}
