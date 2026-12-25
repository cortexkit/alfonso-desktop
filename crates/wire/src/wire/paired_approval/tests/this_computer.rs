//! This computer's own approval-key registration against
//! `local-approval-key-v1.3`, recorded from Connected Devices' production
//! handler. Every case it records is compared; tests marked constructed build
//! their replies here, and the recorded files are never changed.

use super::*;
use crate::{approval_registration::ApprovalKey, wire::paired_approval::local::*};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};
use subc_protocol::ErrorBody;

/// The recorded P-256 key's fingerprint, and the recorded RSA key's.
const P256_SHA: &str = "550baec2e009d8c4ba938306605e9c55657d613e13ee25e208736c90567b6d88";
const RSA_SHA: &str = "67261d9a3a5483bbbe22eee2d6b3561dc31d8eb45615b0585e34f10344e246e3";

fn local_cases() -> Value {
    cases(fixture!("local-approval-key-v1.3/cases.json").as_bytes())
}

fn local_case<'a>(sample: &'a Value, name: &str) -> &'a Value {
    sample["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

/// The public key bytes a recorded register request carries.
fn recorded_key(case: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(text(&case["request"]["params"], "public_key_b64url"))
        .unwrap()
}

fn public_key(bytes: &[u8]) -> ApprovalPublicKey<'_> {
    match bytes.try_into() {
        Ok(point) => ApprovalPublicKey::P256(point),
        Err(_) => ApprovalPublicKey::Rsa(bytes),
    }
}

fn registration(fingerprint: &str, registered_at_ms: u64) -> LocalRegistration {
    LocalRegistration {
        fingerprint: fingerprint.into(),
        registered_at_ms,
        computer: None,
    }
}

fn local_request(plan: &LocalPlan) -> Value {
    let (op, params) = plan.for_test_connection(None).unwrap();
    request_value(op, params)
}

#[test]
fn local_operations_go_only_to_this_computer() {
    for (op, method) in [
        (
            Op::CallosumLocalApprovalKeyStatus,
            "callosum.local_approval_key_status",
        ),
        (
            Op::CallosumLocalApprovalKeyRegister,
            "callosum.local_approval_key_register",
        ),
        (
            Op::CallosumLocalApprovalKeyRemove,
            "callosum.local_approval_key_remove",
        ),
    ] {
        assert_eq!(op.name(), method);
        assert_eq!(op.module(), "callosum");
        assert_eq!(op.reach(), Reach::ThisComputer);
        assert_eq!(op.far_module(), None);
        assert!(paired_module(op).is_err(), "{method} has no paired route");
        assert!(
            matches!(request(op, &json!({})).0, RouteTarget::ManagementSurface { module_id } if module_id == "callosum")
        );
    }
    let mut point = [0; 65];
    point[0] = 4;
    for (plan, op) in [
        (
            local_approval_key_status(),
            Op::CallosumLocalApprovalKeyStatus,
        ),
        (
            local_approval_key_register(ApprovalPublicKey::P256(&point), None).unwrap(),
            Op::CallosumLocalApprovalKeyRegister,
        ),
        (
            local_approval_key_remove(),
            Op::CallosumLocalApprovalKeyRemove,
        ),
    ] {
        assert_eq!(plan.for_test_connection(None).unwrap().0, op);
        assert_eq!(
            plan.for_connection(&paired(FINGERPRINT)).err(),
            Some(WrongComputer),
            "no paired link stands in for this computer"
        );
    }
}

#[test]
fn local_v13_keeps_every_v1_case() {
    let earlier = cases(fixture!("local-approval-key-v1/cases.json").as_bytes());
    let earlier = earlier["cases"].as_array().unwrap();
    let sample = local_cases();
    let all = sample["cases"].as_array().unwrap();
    assert_eq!(earlier.len(), 8);
    assert_eq!(all.len(), 14);
    assert_eq!(&all[..8], earlier.as_slice());
}

/// What a recorded refusal reads as, by both paths it can arrive on: the
/// bare reply body, and the module error the connection hands over.
fn assert_refused(case: &Value, expected: ConfirmRefusal) {
    let name = text(case, "name");
    let Err(ReplyError::Refused(from_body)) = decode_local_register(&bytes(&case["reply"])) else {
        panic!("{name} must read as a refusal");
    };
    assert_eq!(from_body, expected, "{name}");
    let error: ErrorBody = serde_json::from_value(case["reply"].clone()).unwrap();
    assert_eq!(
        ConfirmRefusal::from_error(&error),
        Ok(from_body),
        "{name} as a module error"
    );
}

#[test]
fn local_v13_requests_and_replies_match_all_fourteen_cases() {
    use ConfirmRefusal::*;
    let sample = local_cases();
    let mut token = None;
    let mut seen = Vec::new();
    for case in sample["cases"].as_array().unwrap() {
        let name = text(case, "name");
        seen.push(name);
        let method = text(&case["request"], "method");
        let plan = match method {
            "callosum.local_approval_key_status" => local_approval_key_status(),
            "callosum.local_approval_key_remove" => local_approval_key_remove(),
            "callosum.local_approval_key_register" => {
                let key = recorded_key(case);
                // Only the two retries after the typed challenge send its token.
                let confirm = match name {
                    "typed_retry_accepted" | "typed_reused_is_stale" => {
                        Some(token.as_ref().expect("the challenge came first"))
                    }
                    _ => None,
                };
                local_approval_key_register(public_key(&key), confirm).unwrap()
            }
            other => panic!("new local method {other}"),
        };
        assert_eq!(local_request(&plan), case["request"], "{name} request");
        let reply = bytes(&case["reply"]);
        match name {
            "register" | "register_same" => assert_eq!(
                decode_local_register(&reply),
                Ok(registration(P256_SHA, 100)),
                "{name}"
            ),
            // The recorded replacement is a decoder check only: the desktop's
            // own setup never replaces another registration.
            "replace" => assert_eq!(
                decode_local_register(&reply),
                Ok(registration(RSA_SHA, 300))
            ),
            "status" => assert_eq!(
                decode_local_status(&reply),
                Ok(LocalStatus::Registered(registration(RSA_SHA, 300)))
            ),
            "status_absent" => assert_eq!(
                decode_local_status(&reply),
                Ok(LocalStatus::Absent { computer: None })
            ),
            "remove" => assert_eq!(decode_local_remove(&reply), Ok(RemoveReply::Removed)),
            "remove_absent" => assert_eq!(decode_local_remove(&reply), Ok(RemoveReply::None)),
            "unstamped_direct" => assert_refused(case, AppOnly),
            "typed_challenge" => {
                let Err(ReplyError::Refused(TypedConfirmationRequired {
                    summary,
                    token: sent,
                })) = decode_local_register(&reply)
                else {
                    panic!("the typed challenge must carry its token and summary");
                };
                assert_eq!(
                    summary,
                    "Let Alfonso Desktop use this key to approve requests from this computer?"
                );
                assert!(!format!("{sent:?}").contains(text(&case["reply"]["detail"], "confirm")));
                token = Some(sent);
            }
            "typed_retry_accepted" => assert_eq!(
                decode_local_register(&reply),
                Ok(registration(P256_SHA, 1000))
            ),
            "typed_reused_is_stale" => assert_refused(case, ConfirmationStale),
            // The person declining and the route closing mid-prompt share a
            // code, and only the first says why; both leave the stored key as
            // it was.
            "declined" => assert_refused(
                case,
                Unconfirmed {
                    code: "fed_operator_confirmation_refused".into(),
                    sentence: "You declined. No change was made.".into(),
                    declined: true,
                },
            ),
            "route_closed" => assert_refused(case, ConfirmationRefused),
            // Like every refusal but an unknown outcome, a back-off ends the
            // attempt.
            "backoff" => assert_refused(
                case,
                Unconfirmed {
                    code: "fed_operator_confirmation_backoff".into(),
                    sentence: "You declined a moment ago, so this computer didn't ask again. \
                               Try again in 30 seconds. No change was made."
                        .into(),
                    declined: false,
                },
            ),
            other => panic!("new local case {other}"),
        }
    }
    assert_eq!(
        seen,
        [
            "register",
            "register_same",
            "replace",
            "status",
            "remove",
            "remove_absent",
            "status_absent",
            "unstamped_direct",
            "typed_challenge",
            "typed_retry_accepted",
            "typed_reused_is_stale",
            "declined",
            "route_closed",
            "backoff",
        ]
    );
}

#[test]
fn approval_fingerprints_are_the_sha256_of_the_recorded_public_bytes() {
    let sample = local_cases();
    for (name, length, expected) in [("register", 65, P256_SHA), ("replace", 294, RSA_SHA)] {
        let case = local_case(&sample, name);
        let public = recorded_key(case);
        assert_eq!(public.len(), length, "{name}");
        let key = ApprovalKey::from_public(public_key(&public)).unwrap();
        assert_eq!(key.public(), public.as_slice(), "{name}");
        assert_eq!(hex::encode(key.fingerprint()), expected, "{name}");
        assert_eq!(hex::encode(Sha256::digest(&public)), expected, "{name}");
        assert_eq!(text(&case["reply"], "fingerprint"), expected, "{name}");
    }
}

#[test]
fn constructed_local_refusals_are_settled_except_an_unknown_outcome() {
    use ConfirmRefusal::*;
    for (code, expected) in [
        ("fed_outcome_unknown", OutcomeUnknown),
        ("fed_busy", Busy),
        ("fed_operator_app_only", AppOnly),
        ("fed_operator_confirmation_refused", ConfirmationRefused),
        // No variant names an older Connected Devices' back-off, so the
        // decoder keeps its code.
        (
            "fed_operator_confirmation_backoff",
            Unknown("fed_operator_confirmation_backoff".into()),
        ),
        ("fed_operator_confirmation_stale", ConfirmationStale),
        ("future_refusal", Unknown("future_refusal".into())),
    ] {
        let body = bytes(&json!({"code": code, "message": "constructed"}));
        let error = ErrorBody {
            code: code.into(),
            message: "constructed".into(),
            detail: None,
        };
        assert_eq!(ConfirmRefusal::from_error(&error), Ok(expected), "{code}");
        let refused = || ReplyError::Refused(ConfirmRefusal::from_error(&error).unwrap());
        assert_eq!(decode_local_status(&body), Err(refused()), "{code} status");
        assert_eq!(
            decode_local_register(&body),
            Err(refused()),
            "{code} registration"
        );
        assert_eq!(decode_local_remove(&body), Err(refused()), "{code} removal");
    }
}

fn status_with(fields: Value) -> Result<LocalStatus, ReplyError<ConfirmRefusal>> {
    decode_local_status(&bytes(&fields))
}

#[test]
fn constructed_local_registration_needs_a_fingerprint_and_a_time() {
    for (fields, why) in [
        (
            json!({"registered": true, "registered_at_ms": 100}),
            "no fingerprint",
        ),
        (
            json!({"registered": true, "fingerprint": null, "registered_at_ms": 100}),
            "null fingerprint",
        ),
        (
            json!({"registered": true, "fingerprint": 5, "registered_at_ms": 100}),
            "fingerprint of the wrong type",
        ),
        (
            json!({"registered": true, "fingerprint": "", "registered_at_ms": 100}),
            "empty fingerprint",
        ),
        (
            json!({"registered": true, "fingerprint": P256_SHA.to_uppercase(), "registered_at_ms": 100}),
            "upper-case fingerprint",
        ),
        (
            json!({"registered": true, "fingerprint": &P256_SHA[..62], "registered_at_ms": 100}),
            "short fingerprint",
        ),
        (
            json!({"registered": true, "fingerprint": P256_SHA}),
            "no time",
        ),
        (
            json!({"registered": true, "fingerprint": P256_SHA, "registered_at_ms": null}),
            "null time",
        ),
        (
            json!({"registered": true, "fingerprint": P256_SHA, "registered_at_ms": "100"}),
            "time as a string",
        ),
        (
            json!({"registered": false, "fingerprint": P256_SHA}),
            "absent but naming a key",
        ),
        (
            json!({"registered": false, "registered_at_ms": 100}),
            "absent but naming a time",
        ),
        (
            json!({"registered": false, "fingerprint": null}),
            "absent but naming a key, even null",
        ),
        (
            json!({"fingerprint": P256_SHA, "registered_at_ms": 100}),
            "no registered member",
        ),
        (
            json!({"registered": "true", "fingerprint": P256_SHA, "registered_at_ms": 100}),
            "registered as a string",
        ),
    ] {
        assert_eq!(status_with(fields), Err(ReplyError::Malformed), "{why}");
    }
    assert_eq!(
        status_with(json!({"registered": true, "fingerprint": P256_SHA, "registered_at_ms": 7})),
        Ok(LocalStatus::Registered(registration(P256_SHA, 7)))
    );
    assert_eq!(
        decode_local_register(br#"{"registered":false}"#),
        Err(ReplyError::Malformed),
        "a registration must name the key it took"
    );
    assert_eq!(
        decode_local_remove(br#"{"removed":"yes"}"#),
        Err(ReplyError::Malformed)
    );
}

#[test]
fn constructed_local_times_are_whole_numbers_up_to_two_to_the_53_minus_one() {
    let reply = |time: &str| {
        format!(r#"{{"fingerprint":"{P256_SHA}","registered":true,"registered_at_ms":{time}}}"#)
    };
    for (time, expected) in [
        ("0", Some(0)),
        ("9007199254740991", Some(9_007_199_254_740_991)),
        ("9007199254740992", None),
        ("-1", None),
        ("1.5", None),
    ] {
        let bytes = reply(time);
        assert_eq!(
            decode_local_status(bytes.as_bytes()),
            expected
                .map(|ms| LocalStatus::Registered(registration(P256_SHA, ms)))
                .ok_or(ReplyError::Malformed),
            "status at {time}"
        );
        assert_eq!(
            decode_local_register(bytes.as_bytes()),
            expected
                .map(|ms| registration(P256_SHA, ms))
                .ok_or(ReplyError::Malformed),
            "registration at {time}"
        );
    }
}

/// Constructed: the recorded reply proves no key is registered, then the
/// desktop registers an RSA key held in memory (the one the core rules'
/// tests use, not the recorded one), and a status read finds it.
#[test]
fn constructed_absent_setup_registers_the_in_memory_rsa_key() {
    const SPKI: &[u8] = fixture_bytes!("claustrum-vault-app-approval-v2/public.spki");
    let sample = local_cases();
    let absent = local_case(&sample, "status_absent");
    assert_eq!(
        decode_local_status(&bytes(&absent["reply"])),
        Ok(LocalStatus::Absent { computer: None })
    );

    let key = ApprovalKey::from_public(ApprovalPublicKey::Rsa(SPKI)).unwrap();
    let plan = local_approval_key_register(ApprovalPublicKey::Rsa(key.public()), None).unwrap();
    assert!(plan.for_connection(&paired(FINGERPRINT)).is_err());
    let (op, params) = plan.for_test_connection(None).unwrap();
    assert_eq!(op, Op::CallosumLocalApprovalKeyRegister);
    let members = params.as_object().unwrap();
    assert_eq!(
        members.keys().collect::<Vec<_>>(),
        ["public_key_b64url"],
        "no token on a first attempt"
    );
    let sent = text(params, "public_key_b64url");
    // 294 bytes take 392 characters of base64; URL-safe base64 swaps `+` and
    // `/` for `-` and `_`, and without padding there is no `=`.
    assert_eq!(sent.len(), 392);
    assert!(
        sent.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'),
        "{sent}"
    );
    assert_eq!(URL_SAFE_NO_PAD.decode(sent).unwrap(), SPKI);
    assert_eq!(
        request_value(op, params),
        json!({"method": "callosum.local_approval_key_register", "params": {"public_key_b64url": sent}})
    );

    let fingerprint = hex::encode(key.fingerprint());
    assert_eq!(
        fingerprint,
        "8c05934853568af562c16fe6ab8b2d33dfe58303d63144531b6517a396f7fa00"
    );
    let after = json!({"fingerprint": fingerprint, "registered": true, "registered_at_ms": 500});
    assert_eq!(
        decode_local_status(&bytes(&after)),
        Ok(LocalStatus::Registered(registration(&fingerprint, 500)))
    );
}

/// Constructed race: after the desktop asked to register the recorded RSA key,
/// the replies name the recorded P-256 key instead, as if another
/// registration landed first. The decoders report the key the reply names,
/// so the caller sees that it isn't the one it sent.
#[test]
fn constructed_race_replies_keep_the_key_they_name() {
    let sample = local_cases();
    let sent = recorded_key(local_case(&sample, "replace"));
    let sent = hex::encode(Sha256::digest(&sent));
    let other = bytes(&local_case(&sample, "register")["reply"]);
    let read = decode_local_register(&other).unwrap();
    assert_eq!(read, registration(P256_SHA, 100));
    assert_ne!(read.fingerprint, sent);
    let mut status = local_case(&sample, "register")["reply"].clone();
    status["registered_at_ms"] = json!(200);
    assert_eq!(
        decode_local_status(&bytes(&status)),
        Ok(LocalStatus::Registered(registration(P256_SHA, 200)))
    );
}

/// The replies recorded once a status names this computer, with and without
/// a key; anything but 64 lower-case hex digits there counts as not named,
/// and leaves the rest of the reply as it reads.
#[test]
fn a_status_names_this_computer_whether_or_not_a_key_is_registered() {
    let sample: Value =
        serde_json::from_str(fixture!("local-approval-key-v1.2-preview/cases.json")).unwrap();
    for case in sample["cases"].as_array().unwrap() {
        let read = |reply: &Value| decode_local_status(&serde_json::to_vec(reply).unwrap());
        let computer = case["reply"]["computer"].as_str();
        let status = read(&case["reply"]).unwrap();
        assert_eq!(status.computer(), computer, "{}", case["name"]);
        assert_eq!(
            matches!(status, LocalStatus::Registered(_)),
            case["name"] == "status_registered"
        );
        for wrong in [
            Value::Null,
            json!(""),
            json!("648aa5c579fb30f38af744d97d6ec840"),
            json!(computer.unwrap().to_uppercase()),
            json!(7),
        ] {
            let mut reply = case["reply"].clone();
            reply["computer"] = wrong;
            assert_eq!(read(&reply).unwrap().computer(), None);
        }
    }
}

/// The vault's answers to hearing this computer's key, as it gives them.
#[test]
fn the_vaults_word_on_this_computers_key_says_whether_to_ask_again() {
    use super::super::local::VaultKeyReply;
    use subc_client_rs::CallError;
    use subc_protocol::ErrorBody;

    let read = |body: &str| VaultKeyReply::of(Ok(body.as_bytes()));
    for told in [
        r#"{"result":{"state":"registered"}}"#,
        r#"{"result":{"state":"none"}}"#,
    ] {
        assert_eq!(read(told), VaultKeyReply::Told, "{told}");
    }
    let refusal = |code: &str, class: &str| {
        read(&format!(
            r#"{{"result":{{"error":{{"code":"{code}","class":"{class}"}}}}}}"#
        ))
    };
    for code in ["keybook_unavailable", "store_error"] {
        assert_eq!(
            refusal(code, "transient"),
            VaultKeyReply::Later(code.into())
        );
    }
    assert_eq!(
        refusal("key_not_proven", "permanent"),
        VaultKeyReply::Refused("key_not_proven".into())
    );
    assert_eq!(
        read(r#"{"result":{"state":"waiting"}}"#),
        VaultKeyReply::Refused("unreadable".into())
    );
    // An app without Alfonso's mark, or a vault that knows no such call.
    let error = CallError::Module(ErrorBody::new("not_found", "no such method"));
    assert_eq!(
        VaultKeyReply::of(Err(&error)),
        VaultKeyReply::Refused("not_found".into())
    );
    let error = CallError::OutcomeUnknown("the answer was lost".into());
    assert!(matches!(
        VaultKeyReply::of(Err(&error)),
        VaultKeyReply::Later(_)
    ));
}
