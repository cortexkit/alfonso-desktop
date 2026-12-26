//! Every recorded call of `approver-key-v1`, built as this app sends it and
//! read as this app reads its reply.

use super::*;
use crate::wire::paired_approval::signature::verify_p256;
use subc_protocol::ErrorBody;

fn samples() -> Value {
    serde_json::from_str(fixture!("approver-key-v1/samples.json")).unwrap()
}

fn cases() -> Vec<Value> {
    samples()["cases"].as_array().unwrap().clone()
}

fn case(name: &str) -> Value {
    cases()
        .into_iter()
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

/// The recorded reply as the connection gives it: an `Error` frame is the
/// call's own error.
fn delivered(case: &Value) -> Result<Vec<u8>, CallError> {
    match case["frame"].as_str().unwrap() {
        "Response" => Ok(serde_json::to_vec(&case["body"]).unwrap()),
        "Error" => Err(CallError::Module(ErrorBody {
            code: case["body"]["code"].as_str().unwrap().into(),
            message: case["body"]["message"].as_str().unwrap().into(),
            detail: None,
        })),
        other => panic!("an unknown frame {other}"),
    }
}

fn key(name: &str) -> Result<KeyState, KeyRefusal> {
    read_key(delivered(&case(name)).as_deref())
}

fn signature(name: &str) -> Result<Vec<u8>, SignRefusal> {
    read_signature(delivered(&case(name)).as_deref())
}

fn bytes(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

fn parts(value: &Value) -> Vec<Vec<u8>> {
    value
        .as_array()
        .map(|parts| parts.iter().map(bytes).collect())
        .unwrap_or_default()
}

fn slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

fn held() -> KeyState {
    let key = bytes(&samples()["public_key_b64url"]);
    KeyState::Held(Box::new(key.try_into().unwrap()))
}

/// Each call is the recorded one, and goes only over this computer's own
/// connection.
#[test]
fn every_recorded_call_is_built_as_it_was_made() {
    let mut signed = 0;
    for case in cases() {
        let params = &case["request"]["params"];
        let plan = match case["request"]["method"].as_str().unwrap() {
            "approver.key_status" => key_status(),
            "approver.key_create" => key_create(),
            "approver.key_delete" => key_delete(),
            "approver.sign" => {
                // Without its statements the call isn't one this app makes.
                if params.get("statements_b64url").is_none() {
                    continue;
                }
                signed += 1;
                let statements = parts(&params["statements_b64url"]);
                let payloads = parts(&params["payloads_b64url"]);
                let envelope = params.get("envelope").map(|envelope| {
                    (
                        bytes(&envelope["envelope_b64url"]),
                        parts(&envelope["statements_b64url"]),
                    )
                });
                let enveloped = envelope
                    .as_ref()
                    .map(|(bytes, statements)| (bytes, slices(statements)));
                sign(Text {
                    input: &bytes(&params["input_b64url"]),
                    statements: &slices(&statements),
                    payloads: &slices(&payloads),
                    envelope: enveloped
                        .as_ref()
                        .map(|(bytes, statements)| Envelope { bytes, statements }),
                    denies: &[],
                    second_key: None,
                })
            }
            other => panic!("an unknown call {other}"),
        };
        let (op, built) = plan.for_test_connection(None).unwrap();
        assert_eq!(op.name(), case["request"]["method"], "{}", case["case"]);
        assert_eq!(built, params, "{}", case["case"]);
        assert_eq!(op.module(), "claustrum");
        assert!(plan.for_test_connection(Some("another computer")).is_err());
    }
    assert!(signed > 30, "{signed} recorded signing calls");
}

#[test]
fn the_vault_says_which_key_it_holds() {
    for name in ["create", "create-again", "status-with-a-key"] {
        assert_eq!(key(name), Ok(held()), "{name}");
    }
    for name in [
        "status-without-a-key",
        "status-after-a-refused-create",
        "delete",
        "delete-again",
        "delete-while-connected-devices-is-away",
        "status-after-delete",
    ] {
        assert_eq!(key(name), Ok(KeyState::None), "{name}");
    }
}

#[test]
fn each_refusal_to_make_the_key_keeps_its_reason() {
    assert_eq!(
        key("refused-create-not-ready"),
        Err(KeyRefusal::RegistrationUnavailable)
    );
    assert_eq!(
        key("refused-create-another-key-is-registered"),
        Err(KeyRefusal::RegistrationRefused {
            fingerprint: Some("ef".repeat(32)),
        })
    );
    assert_eq!(
        key("refused-create-not-authorized"),
        Err(KeyRefusal::RegistrationRefused { fingerprint: None })
    );
}

/// A phone, a paired computer's app and an unmarked connection get the same
/// answer an older vault or service would give in other words.
#[test]
fn a_vault_that_does_not_serve_this_app_is_told_from_one_that_failed() {
    let mut asked = 0;
    for case in cases() {
        let name = case["case"].as_str().unwrap().to_owned();
        if !name.starts_with("not-found-") {
            continue;
        }
        asked += 1;
        if name.ends_with("approver.sign") {
            assert_eq!(signature(&name), Err(SignRefusal::NotServed), "{name}");
        } else {
            assert_eq!(key(&name), Err(KeyRefusal::NotServed), "{name}");
        }
    }
    assert_eq!(asked, 12);
    for code in ["unknown_op", "method_not_found", "not_found"] {
        let refused = CallError::Module(ErrorBody {
            code: code.into(),
            message: "constructed".into(),
            detail: None,
        });
        assert_eq!(read_key(Err(&refused)), Err(KeyRefusal::NotServed));
        assert_eq!(read_signature(Err(&refused)), Err(SignRefusal::NotServed));
    }
}

/// The recorded signatures verify against the recorded key over the very
/// input this app sent. Some were recorded with a high S, which the verifier
/// refuses unless the reader brings them to the other form.
#[test]
fn recorded_signatures_verify_against_the_key_and_the_input() {
    let KeyState::Held(public) = held() else {
        unreachable!()
    };
    let mut read = 0;
    for case in cases() {
        let name = case["case"].as_str().unwrap();
        if !name.starts_with("sign-") {
            continue;
        }
        read += 1;
        let input = bytes(&case["request"]["params"]["input_b64url"]);
        let signed = signature(name).unwrap_or_else(|why| panic!("{name}: {why:?}"));
        assert!(verify_p256(&public, &input, &signed), "{name}");
        assert!(!verify_p256(&public, b"another text", &signed), "{name}");
    }
    assert!(read > 20, "{read} recorded signatures");
}

#[test]
fn each_refusal_to_sign_keeps_its_reason() {
    for (name, expected) in [
        ("refused-sign-without-a-key", SignRefusal::KeyMissing),
        ("refused-sign-declined", SignRefusal::Declined),
        (
            "refused-sign-account-without-password",
            SignRefusal::PasswordMissing,
        ),
        ("refused-sign-no-answer", SignRefusal::PresenceUnavailable),
        (
            "refused-sign-answer-without-its-place",
            SignRefusal::PresenceUnavailable,
        ),
        (
            "refused-sign-confirmed-without-a-person",
            SignRefusal::PresenceUnavailable,
        ),
        ("refused-sign-store-error", SignRefusal::StoreError),
        (
            "refused-sign-invalid-params",
            SignRefusal::Refused("invalid_params".into()),
        ),
    ] {
        assert_eq!(signature(name), Err(expected), "{name}");
    }
    let mut unknown = 0;
    for case in cases() {
        if case["body"]["result"]["error"]["code"] == "text_not_signable" {
            unknown += 1;
            let name = case["case"].as_str().unwrap();
            assert_eq!(signature(name), Err(SignRefusal::NotSignable), "{name}");
        }
    }
    assert!(
        unknown > 10,
        "{unknown} recorded texts the vault doesn't know"
    );
}

/// Constructed: a reply nobody can read says nothing about what the vault
/// did, and a call that never left did nothing.
#[test]
fn an_unreadable_answer_may_have_done_its_work() {
    for body in [
        &b"not json"[..],
        br#"{"result":{"state":"held"}}"#,
        br#"{"result":{"state":"held","public_key_b64url":"BEYt"}}"#,
        br#"{"result":{"state":"something new"}}"#,
        br#"{"result":{"error":{}}}"#,
    ] {
        assert_eq!(read_key(Ok(body)), Err(KeyRefusal::Lost));
    }
    for body in [&b"{}"[..], br#"{"result":{"signature_b64url":"AAEC"}}"#] {
        assert_eq!(read_signature(Ok(body)), Err(SignRefusal::Lost));
    }
    let lost = CallError::NotSent("the last attempt never left".into());
    assert_eq!(read_key(Err(&lost)), Err(KeyRefusal::Lost));
    assert_eq!(read_signature(Err(&lost)), Err(SignRefusal::Lost));
    let unsent = crate::wire::no_link();
    assert_eq!(read_key(Err(&unsent)), Err(KeyRefusal::NotSent));
    assert_eq!(read_signature(Err(&unsent)), Err(SignRefusal::NotSent));
    let later = br#"{"result":{"error":{"class":"transient","code":"store_error"}}}"#;
    assert_eq!(
        read_key(Ok(later)),
        Err(KeyRefusal::Later("store_error".into()))
    );
}
