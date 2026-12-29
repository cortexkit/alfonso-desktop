use serde_json::json;
use subc_protocol::{ErrorBody, RouteTarget};

use super::*;
use crate::wire::{conn::Reach, no_link, route_dead_for_test, withheld};

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../../fixtures/thalamus-choose-folder-v1/",
            $name
        ))
    };
}

#[test]
fn choose_matches_the_local_unscoped_request() {
    let (target, identity, body) = choose("00000000000000000000000000000001", "/fixture/chosen")
        .expect("the recorded request is valid");
    let op = Op::HarnessChooseFolder;
    assert_eq!(op.name(), "agent_streams.choose_folder");
    assert_eq!(op.reach(), Reach::ThisComputer);
    assert_eq!(op.far_module(), None);
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "thalamus-harness".into(),
        }
    );
    assert_eq!(identity.session, "");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        serde_json::from_slice::<Value>(sample!("choose.request.json")).unwrap(),
    );
}

#[test]
fn choose_rejects_empty_and_nul_without_rewriting_paths() {
    for (chat, folder) in [("", "/x"), ("ref", ""), ("r\0ef", "/x"), ("ref", "/x\0")] {
        assert!(choose(chat, folder).is_none());
    }
    for folder in [
        "/a//b/../c/ ",
        r"C:\Work\..\Project\",
        " relative/./folder ",
    ] {
        let (_, _, bytes) = choose("ref", folder).unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["params"]["folder"], folder);
    }
}

#[test]
fn outcome_matches_recorded_acceptance_and_refusals() {
    assert_eq!(
        outcome(Ok(sample!("choose.reply.json").to_vec())),
        Outcome::Restoring
    );
    for (body, expected) in [
        (
            sample!("folder-missing.reply.json").as_slice(),
            Outcome::Missing,
        ),
        (
            sample!("different-project.reply.json").as_slice(),
            Outcome::Missing,
        ),
        (
            sample!("not-waiting.reply.json").as_slice(),
            Outcome::NotWaiting,
        ),
        (
            sample!("caller-forbidden.reply.json").as_slice(),
            Outcome::Refused,
        ),
    ] {
        let refusal: ErrorBody = serde_json::from_slice(body).unwrap();
        assert_eq!(outcome(Err(CallError::Module(refusal))), expected);
    }
    assert_eq!(
        outcome(Err(CallError::Module(ErrorBody::new(
            "unknown_refusal",
            "restoring"
        )))),
        Outcome::Refused,
    );
}

#[test]
fn outcome_keeps_malformed_and_ambiguous_success_unknown() {
    for body in [
        "not JSON",
        "{}",
        r#"{"state":"restoring"}"#,
        r#"[{"state":"restoring"}]"#,
        r#"{"result":null}"#,
        r#"{"result":["restoring"]}"#,
        r#"{"result":{"state":true}}"#,
        r#"{"result":{"state":"Restoring"}}"#,
        r#"{"result":{"state":"waiting"}}"#,
        r#"{"result":{"state":"other","state":"restoring"}}"#,
        r#"{"result":{"state":"restoring","code":"not_waiting"}}"#,
        r#"{"result":{"state":"restoring"},"code":"folder_missing"}"#,
    ] {
        assert_eq!(
            outcome(Ok(body.as_bytes().to_vec())),
            Outcome::Unknown,
            "{body}"
        );
    }
}

#[test]
fn outcome_distinguishes_proven_not_sent_from_lost_answers() {
    for error in [no_link(), withheld("unchecked folder")] {
        assert_eq!(outcome(Err(error)), Outcome::NotSent);
    }
    for error in [
        CallError::OutcomeUnknown("lost reply".into()),
        route_dead_for_test(),
        CallError::NotSent("last attempt did not leave; earlier attempts unknown".into()),
    ] {
        assert_eq!(outcome(Err(error)), Outcome::Unknown);
    }
}

#[test]
fn previous_reads_both_recorded_refusals() {
    let view: ErrorBody = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/chat-list-restoring-v1/read-needs-folder.json"
    ))
    .unwrap();
    let detail = view.detail.as_ref().unwrap();
    assert_eq!(
        previous(&view.code, Some(detail)),
        Some(Some(detail["path"].as_str().unwrap()))
    );
    let runner: ErrorBody = serde_json::from_slice(sample!("before.reply.json")).unwrap();
    assert_eq!(
        previous(&runner.code, runner.detail.as_ref()),
        Some(Some("/old/work"))
    );
}

#[test]
fn previous_requires_the_exact_reason_and_uses_only_the_matching_path_field() {
    for (code, cause, field, other_field) in [
        (
            "provider_unavailable",
            Some("session_restoring"),
            "path",
            "folder",
        ),
        ("session_restoring", None, "folder", "path"),
    ] {
        let mut detail =
            json!({"reason": "needs_folder", "cause": cause, (other_field): "/elsewhere"});
        assert_eq!(previous(code, Some(&detail)), Some(None));
        for absent in [json!(""), json!(false), Value::Null] {
            detail[field] = absent;
            assert_eq!(previous(code, Some(&detail)), Some(None));
        }
        detail[field] = json!(" /as/written ");
        assert_eq!(previous(code, Some(&detail)), Some(Some(" /as/written ")));

        assert_eq!(previous(code, None), None);
        for reason in [
            json!("restoring"),
            json!("still_used"),
            json!("unknown"),
            Value::Null,
        ] {
            detail["reason"] = reason;
            assert_eq!(previous(code, Some(&detail)), None);
        }
    }

    let detail = json!({"reason": "needs_folder", "path": "/previous"});
    assert_eq!(previous("provider_unavailable", Some(&detail)), None);
    let detail = json!({"reason": "needs_folder", "cause": "other", "path": "/previous"});
    assert_eq!(previous("provider_unavailable", Some(&detail)), None);
    let detail =
        json!({"reason": "needs_folder", "cause": "session_restoring", "path": "/previous"});
    assert_eq!(previous("runner_refused", Some(&detail)), None);
}
