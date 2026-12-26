//! Every recorded call about the second key that this app makes, built as it
//! was recorded, and every reply read.

use subc_protocol::ErrorBody;

use super::*;
use crate::wire::paired_approval::vault_kept::{self, SignRefusal, Text, read_signatures};

const PAIRED: &str = "f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff";

fn vault_cases() -> Vec<Value> {
    let file: Value = serde_json::from_str(fixture!("approver-tap-key-v1/samples.json")).unwrap();
    file["cases"].as_array().unwrap().clone()
}

fn devices(list: &str) -> Vec<Value> {
    let file: Value = serde_json::from_str(fixture!("tap-key-vectors-v1.0/cases.json")).unwrap();
    file[list].as_array().unwrap().clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

fn parts(value: &Value) -> Vec<Vec<u8>> {
    let parts = value.as_array().into_iter().flatten();
    parts.map(bytes).collect()
}

fn slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

/// The recorded reply of the vault as the connection gives it.
fn said(case: &Value) -> Result<Vec<u8>, CallError> {
    if case["frame"] == "Response" {
        return Ok(serde_json::to_vec(&case["body"]).unwrap());
    }
    Err(refusal(&case["body"]))
}

fn refusal(error: &Value) -> CallError {
    CallError::Module(ErrorBody {
        code: error["code"].as_str().unwrap().into(),
        message: error["message"].as_str().unwrap().into(),
        detail: error.get("detail").cloned(),
    })
}

#[test]
fn every_recorded_call_to_the_vault_is_built_as_it_was_made() {
    let mut seen = 0;
    for case in vault_cases() {
        let params = &case["request"]["params"];
        let plan = match case["request"]["method"].as_str().unwrap() {
            "approver.tap_key_status" => status(),
            "approver.tap_key_create" => create(),
            "approver.tap_sign" if params.get("payload_b64url").is_some() => sign(
                &bytes(&params["input_b64url"]),
                &bytes(&params["statement_b64url"]),
                &bytes(&params["payload_b64url"]),
            ),
            "approver.sign" if params.get("tap_statement_b64url").is_some() => {
                vault_kept::sign(Text {
                    input: &bytes(&params["input_b64url"]),
                    statements: &slices(&parts(&params["statements_b64url"])),
                    payloads: &slices(&parts(&params["payloads_b64url"])),
                    second_key: Some(&bytes(&params["tap_statement_b64url"])),
                    ..Text::default()
                })
            }
            // This app never removes the key by itself, nor has the vault sign
            // the statement alone.
            _ => continue,
        };
        seen += 1;
        let (op, built) = plan.for_test_connection(None).unwrap();
        assert_eq!(op.name(), case["request"]["method"], "{}", case["case"]);
        assert_eq!(built, params, "{}", case["case"]);
        assert_eq!(op.module(), "claustrum");
        assert!(plan.for_test_connection(Some(PAIRED)).is_err());
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn the_vault_says_which_second_key_it_keeps() {
    let mut seen = 0;
    for case in vault_cases() {
        let method = case["request"]["method"].as_str().unwrap();
        if !matches!(
            method,
            "approver.tap_key_status" | "approver.tap_key_create"
        ) {
            continue;
        }
        seen += 1;
        let name = case["case"].as_str().unwrap();
        let held = read_held(said(&case).as_deref());
        match name {
            "status-without-a-key" | "status-after-the-first-key-went" => {
                assert_eq!(held, Ok(None), "{name}");
            }
            "create-before-the-first-key" => {
                assert_eq!(held.unwrap().unwrap().statement, None);
            }
            "status-with-both-keys" | "create-again" => {
                let body = &case["body"]["result"];
                let held = held.unwrap().unwrap();
                assert_eq!(held.public.to_vec(), bytes(&body["public_key_b64url"]));
                let (statement, own) = held.statement.unwrap();
                assert_eq!(statement, bytes(&body["statement_b64url"]));
                assert_eq!(own, bytes(&body["tap_key_signature_b64url"]));
            }
            _ => {
                assert!(name.starts_with("not-found-"), "{name}");
                assert_eq!(held, Err(NoAnswer::NotServed), "{name}");
            }
        }
    }
    assert!(seen > 10, "{seen}");
}

#[test]
fn the_vault_gives_one_signature_or_both_or_says_why_not() {
    let read = |name: &str| {
        let cases = vault_cases();
        let case = cases.iter().find(|one| one["case"] == name).unwrap();
        read_signatures(said(case).as_deref())
    };
    let (_, second) = read("first-key-signs-a-card-and-the-statement").unwrap();
    assert!(second.is_some());
    for name in ["sign-a-website", "sign-a-connection"] {
        assert_eq!(read(name).unwrap().1, None, "{name}");
    }
    assert_eq!(
        read("refused-sign-a-bot").err(),
        Some(SignRefusal::Refused("not_everyday".into()))
    );
    assert_eq!(
        read("refused-sign-without-a-key").err(),
        Some(SignRefusal::KeyMissing)
    );
    assert_eq!(
        read("refused-sign-another-record").err(),
        Some(SignRefusal::NotSignable)
    );
}

/// The three members of a recorded registration this app could send: exactly
/// those, whole.
fn registration(params: &Value) -> Option<[Vec<u8>; 3]> {
    let members = params.as_object()?;
    let names = ["statement", "signature", "tap_key_signature"];
    (members.len() == 3).then_some(())?;
    names
        .map(|name| members.get(name).map(bytes))
        .into_iter()
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}

#[test]
fn every_recorded_registration_is_built_and_read_as_it_was_made() {
    let mut seen = 0;
    for (list, here) in [("local", true), ("paired", false)] {
        for case in devices(list) {
            let name = case["name"].as_str().unwrap();
            let request = &case["request"];
            let writes = request["method"].as_str().unwrap().ends_with("_register");
            let (method, built) = if writes {
                let Some([statement, signature, own]) = registration(&request["params"]) else {
                    continue;
                };
                let parts = Parts {
                    statement: &statement,
                    signature: &signature,
                    tap_key_signature: &own,
                };
                built(here, &register_here(parts), &register_there(PAIRED, parts))
            } else {
                built(here, &status_here(), &status_there(PAIRED))
            };
            seen += 1;
            assert_eq!(method, request["method"], "{name}");
            assert_eq!(built, request["params"], "{name}");

            let read = |reply: Result<&[u8], &CallError>| match here {
                true => read_here(reply),
                false => read_there(reply),
            };
            let Some(error) = case.get("error") else {
                let reply = serde_json::to_vec(&case["reply"]).unwrap();
                let read = read(Ok(&reply)).unwrap();
                let expected = &case["reply"];
                assert_eq!(
                    read.fingerprint.as_deref(),
                    expected["fingerprint"].as_str()
                );
                assert_eq!(read.pairing_id.as_deref(), expected["pairing_id"].as_str());
                continue;
            };
            let expected = match name {
                "no_approval_key" | "other_approval_key" => Refusal::ApprovalKey,
                "another_route" | "status_on_another_route" => Refusal::NotServed,
                "unavailable" | "status_unavailable" | "refused_no_chain" => Refusal::Later,
                _ => Refusal::Registration,
            };
            // A refusal is the call's own error, or stands in its reply.
            assert_eq!(read(Err(&refusal(error))), Err(expected), "{name}");
            for inside in [json!({ "error": error }), error.clone()] {
                let inside = serde_json::to_vec(&inside).unwrap();
                assert_eq!(read(Ok(&inside)), Err(expected), "{name}");
            }
        }
    }
    assert!(seen > 20, "{seen}");
}

/// The method and parameters of the plan for this computer or the paired one,
/// which goes over no other connection.
fn built(here: bool, local: &LocalPlan, paired: &Plan) -> (&'static str, Value) {
    let (op, params) = if here {
        assert!(local.for_test_connection(Some(PAIRED)).is_err());
        local.for_test_connection(None).unwrap()
    } else {
        assert!(paired.for_test_connection(None).is_err());
        paired.for_test_connection(Some(PAIRED)).unwrap()
    };
    assert_eq!(op.module(), "callosum");
    (op.name(), params.clone())
}

/// Constructed: an older service, a reply nobody can read, and a call that
/// never left.
#[test]
fn an_unread_answer_is_never_a_registration() {
    let old = refusal(&json!({"code": "unknown_op", "message": ""}));
    assert_eq!(read_here(Err(&old)), Err(Refusal::NotServed));
    assert_eq!(read_there(Err(&old)), Err(Refusal::NotServed));
    assert_eq!(read_held(Err(&old)), Err(NoAnswer::NotServed));
    let unsent = crate::wire::no_link();
    assert_eq!(read_here(Err(&unsent)), Err(Refusal::Later));
    let key = "ab".repeat(32);
    for body in [
        json!({}),
        json!({"registered": true}),
        json!({"registered": true, "fingerprint": "ab", "registered_at_ms": 1}),
        json!({"registered": true, "fingerprint": key}),
        json!({"registered": false, "fingerprint": key}),
        json!({"state": "registered", "fingerprint": key}),
        json!({"state": "none", "fingerprint": key, "pairing_id": "one"}),
    ] {
        let body = serde_json::to_vec(&body).unwrap();
        assert_eq!(read_here(Ok(&body)), Err(Refusal::Lost));
        assert_eq!(read_there(Ok(&body)), Err(Refusal::Lost));
    }
}
