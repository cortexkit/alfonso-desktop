use std::sync::Arc;

use super::{presence::*, registration::*, *};
use crate::wire::{
    conn::{fake::Fake, paired_module},
    request,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;
use subc_protocol::RouteTarget;

mod broadcast;
mod eligibility;
mod exchanges;
mod this_computer;

const FINGERPRINT: &str = "11223344556677889900112233445566";
const OTHER: &str = "99001122334455667788990011223344";

fn cases(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("published fixture parses")
}

fn callosum() -> Value {
    cases(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-desktop-approver-v1.1/cases.json"
    )))
}

fn presence_cases() -> Value {
    cases(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-presence-v1/cases.json"
    )))
}

#[test]
fn presence_statement_replays_the_owner_signature() {
    let sample = presence_cases();
    let Notice::Request(mut notice) = decode_notice(&bytes(&sample["notice"])).unwrap() else {
        panic!("the sample must be an open presence request");
    };
    let statement = presence_statement(&notice).unwrap();
    let approve = &sample["approve"];
    assert!(
        statement == text(approve, "statement"),
        "owner presence statement bytes"
    );
    let key = hex_bytes(&sample, "approval_public_key_sec1_hex");
    let signature = STANDARD.decode(text(approve, "signature")).unwrap();
    assert!(signature::verify_p256(
        &key,
        statement.as_bytes(),
        &signature
    ));

    assert!(!signature::verify_p256(&key, b"other bytes", &signature));
    notice.summary.push('!');
    assert!(matches!(
        presence_statement(&notice),
        Err(StatementError::SummaryHashMismatch)
    ));
}

#[test]
fn desktop_presence_sample_replays_its_high_s_signature_without_rewriting_it() {
    use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
    use sha2::{Digest as _, Sha256};

    let app = callosum();
    let sample = &app["presence"];
    let Notice::Request(notice) = decode_notice(&bytes(&sample["notice"])).unwrap() else {
        panic!("the desktop sample must be an open presence request");
    };
    let statement = presence_statement(&notice).unwrap();
    let answer = &sample["answer"];
    assert!(
        statement == text(answer, "statement"),
        "owner desktop presence statement bytes"
    );
    let key = hex_bytes(&presence_cases(), "approval_public_key_sec1_hex");
    assert!(
        hex::encode(Sha256::digest(key))
            == text(
                &app["paired_devices"]["with_key"],
                "approval_key_fingerprint"
            )
    );
    let der = STANDARD.decode(text(answer, "signature")).unwrap();
    let recorded = Signature::from_der(&der).unwrap();
    assert!(
        VerifyingKey::from_sec1_bytes(&key)
            .unwrap()
            .verify(statement.as_bytes(), &recorded)
            .is_ok()
    );
    assert!(
        !signature::verify_p256(&key, statement.as_bytes(), &der),
        "desktop verification must refuse high-S DER"
    );
}

fn vault_cases() -> Value {
    cases(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/claustrum-vault-app-approval-v1/cases.json"
    )))
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().expect("field in published fixture")
}

fn hex_bytes<const N: usize>(value: &Value, key: &str) -> [u8; N] {
    hex::decode(text(value, key)).unwrap().try_into().unwrap()
}

fn paired(fingerprint: &str) -> Conn {
    Conn::Paired {
        fingerprint: fingerprint.into(),
        name: None,
        link: Arc::new(Fake::default()),
    }
}

fn request_value(op: Op, params: &Value) -> Value {
    cases(&request(op, params).2)
}

#[test]
fn all_five_operations_take_the_expected_route() {
    for (op, method, module, reach) in [
        (
            Op::CallosumApprovalKeyConfirm,
            "callosum.approval_key_confirm",
            "callosum",
            Reach::ThisComputer,
        ),
        (
            Op::CallosumConsentKeyStatus,
            "callosum.consent_key_status",
            "callosum",
            Reach::Holder,
        ),
        (
            Op::CallosumPresenceWatch,
            "callosum.presence_watch",
            "callosum",
            Reach::Holder,
        ),
        (
            Op::CallosumPresenceAnswer,
            "callosum.presence_answer",
            "callosum",
            Reach::Holder,
        ),
        (
            Op::VaultPhoneKeysRegister,
            "secret.phone_keys_register",
            "claustrum",
            Reach::Holder,
        ),
    ] {
        assert_eq!(op.name(), method);
        assert_eq!(op.module(), module);
        assert_eq!(op.reach(), reach);
        assert!(
            matches!(request(op, &json!({})).0, RouteTarget::ManagementSurface { module_id } if module_id == module)
        );
        if reach == Reach::Holder {
            assert_eq!(op.far_module(), Some(module));
            assert_eq!(paired_module(op).unwrap(), module);
        } else {
            assert_eq!(op.far_module(), None);
            assert!(paired_module(op).is_err());
        }
    }
}

#[test]
fn paired_plans_only_yield_requests_for_the_named_computer() {
    let mut approval_key = [0; 65];
    approval_key[0] = 4;
    for (plan, expected_op) in [
        (
            consent_key_status(FINGERPRINT),
            Op::CallosumConsentKeyStatus,
        ),
        (
            consent_key_remove(FINGERPRINT),
            Op::CallosumConsentKeyRemove,
        ),
        (presence_watch(FINGERPRINT), Op::CallosumPresenceWatch),
        (
            presence_approve(FINGERPRINT, "request", "statement", &[0; 64]),
            Op::CallosumPresenceAnswer,
        ),
        (
            presence_decline(FINGERPRINT, "request"),
            Op::CallosumPresenceAnswer,
        ),
        (
            phone_keys_register(
                FINGERPRINT,
                &[0; 32],
                ApprovalPublicKey::P256(&approval_key),
            )
            .unwrap(),
            Op::VaultPhoneKeysRegister,
        ),
    ] {
        assert_eq!(plan.target_fingerprint(), FINGERPRINT);
        assert_eq!(plan.for_fingerprint(None), Err(WrongComputer));
        assert_eq!(plan.for_connection(&paired(OTHER)), Err(WrongComputer));
        assert_eq!(
            plan.for_connection(&paired(FINGERPRINT)).unwrap().0,
            expected_op
        );
    }
    let local = approval_key_confirm(
        FINGERPRINT,
        &[0; 32],
        ApprovalPublicKey::P256(&approval_key),
        None,
    )
    .unwrap();
    assert_eq!(local.target_fingerprint(), FINGERPRINT);
    assert_eq!(
        local.for_connection(&paired(FINGERPRINT)).err(),
        Some(WrongComputer)
    );
    assert_eq!(
        local.for_fingerprint(None).unwrap().0,
        Op::CallosumApprovalKeyConfirm
    );
    // It asks the person here first, which may take 290 seconds.
    assert_eq!(local.options().timeout.as_secs(), 300);
    assert_eq!(
        consent_key_status(FINGERPRINT).options().timeout.as_secs(),
        20
    );
}

/// The confirmation on the person's yes to a pairing names that pairing's
/// window beside what it always names.
#[test]
fn a_confirmation_on_a_pairings_yes_is_the_recorded_one() {
    use crate::wire::pairing::fixtures::{case, error};
    for (id, refusal) in [
        (
            "approval_key_window_not_connected",
            ConfirmRefusal::PeerUnreachable {
                retryable: Some(true),
            },
        ),
        (
            "approval_key_window_stale",
            ConfirmRefusal::ConfirmationStale,
        ),
    ] {
        let recorded = &case(id)["request"];
        let params = &recorded["params"];
        let device: [u8; 32] = hex::decode(text(params, "device_key"))
            .unwrap()
            .try_into()
            .unwrap();
        let key: [u8; 65] = STANDARD
            .decode(text(params, "approval_key"))
            .unwrap()
            .try_into()
            .unwrap();
        let plan = approval_key_confirm_in(
            params["window_id"].as_u64().unwrap(),
            text(params, "computer"),
            &device,
            ApprovalPublicKey::P256(&key),
        )
        .unwrap();
        let (op, sent) = plan.for_fingerprint(None).unwrap();
        assert_eq!(op.name(), recorded["method"], "{id}");
        assert_eq!(bytes(sent), bytes(params), "{id}");
        let subc_client_rs::CallError::Module(body) = error(case(id)) else {
            panic!("{id}");
        };
        assert_eq!(ConfirmRefusal::from_error(&body), Ok(refusal), "{id}");
    }
}

#[test]
fn malformed_rsa_cannot_build_either_registration_plan() {
    let spki = [0; 294];
    assert!(matches!(
        approval_key_confirm(FINGERPRINT, &[0; 32], ApprovalPublicKey::Rsa(&spki), None),
        Err(BuildError::NotWindowsRsaSpki)
    ));
    assert!(matches!(
        phone_keys_register(FINGERPRINT, &[0; 32], ApprovalPublicKey::Rsa(&spki)),
        Err(BuildError::NotWindowsRsaSpki)
    ));
}

fn pairing_facts(value: &Value) -> PairingFacts {
    PairingFacts {
        computer: text(value, "computer").into(),
        device_fingerprint: text(value, "device_fingerprint").into(),
        pairing_id: text(value, "pairing_id").into(),
    }
}

fn registered_facts(value: &Value) -> RegisteredFacts {
    RegisteredFacts {
        pairing: pairing_facts(value),
        approval_key_fingerprint: text(value, "fingerprint").into(),
    }
}

#[test]
fn callosum_confirm_decodes_every_local_reply() {
    use ConfirmRefusal::*;
    let vectors = callosum();
    let local = vectors["local_replies"].as_array().unwrap();
    let refusals = [
        (0, AppOnly),
        (1, NotEnrolled),
        (2, NotPaired),
        (
            3,
            PeerUnreachable {
                retryable: Some(true),
            },
        ),
        (4, BadRequest),
        (5, Busy),
        (
            6,
            Unconfirmed {
                code: "fed_operator_confirmation_refused".into(),
                sentence: "You declined. No change was made.".into(),
                declined: true,
            },
        ),
        (7, VouchRefused(VouchRefusal::NotAllowed)),
        (8, VouchRefused(VouchRefusal::NotPaired)),
        (11, ConfirmationStale),
        (14, OutcomeUnknown),
    ];
    for (index, refusal) in refusals {
        assert_eq!(
            decode_confirm(&bytes(&local[index])),
            Err(ReplyError::Refused(refusal))
        );
    }
    let Err(ReplyError::Refused(TypedConfirmationRequired { summary, token })) =
        decode_confirm(&bytes(&local[9]))
    else {
        panic!("the typed-confirmation reply must carry its token and summary");
    };
    assert_eq!(summary, text(&local[9]["detail"], "summary"));
    assert!(!format!("{token:?}").contains(text(&local[9]["detail"], "confirm")));
    assert_eq!(
        decode_confirm(&bytes(&local[10])),
        Ok(ConfirmReply::Registered(registered_facts(&local[10])))
    );
    assert_eq!(
        decode_confirm(&bytes(&local[12])),
        Ok(ConfirmReply::AlreadyRegistered(registered_facts(
            &local[12]
        )))
    );
    assert_eq!(
        decode_confirm(&bytes(&local[13])),
        Ok(ConfirmReply::Replaced(registered_facts(&local[13])))
    );
    assert_eq!(local.len(), 15);
}

#[test]
fn callosum_status_keeps_the_three_pairing_facts_even_without_a_key() {
    let vectors = callosum();
    let status = &vectors["target"]["status"];
    assert_eq!(
        decode_status(&bytes(status)),
        Ok(StatusReply::Registered(registered_facts(status)))
    );

    // The recorded status names a key; remove it to exercise the no-key reply.
    let mut none = status.clone();
    none["state"] = json!("none");
    none.as_object_mut().unwrap().remove("fingerprint");
    assert_eq!(
        decode_status(&bytes(&none)),
        Ok(StatusReply::None(pairing_facts(status)))
    );
    none["fingerprint"] = Value::Null;
    assert_eq!(decode_status(&bytes(&none)), Err(ReplyError::Malformed));
}

#[test]
fn paired_vault_registration_matches_every_registration_case() {
    let vectors = vault_cases();
    let mut count = 0;
    for case in vectors["cases"].as_array().unwrap() {
        if case["method"] != "secret.phone_keys_register" {
            continue;
        }
        count += 1;
        let params = &case["params"];
        let deposit = hex_bytes::<32>(params, "deposit_pub");
        let approve = hex_bytes::<65>(params, "approval_pub");
        let plan =
            phone_keys_register(FINGERPRINT, &deposit, ApprovalPublicKey::P256(&approve)).unwrap();
        let (op, built) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
        assert_eq!(
            request_value(op, built),
            json!({"method": case["method"], "params": params})
        );
        let expected = match text(case, "name") {
            "malformed_app_suffix" => Err(ReplyError::Refused(PhoneKeysRefusal::NotFound)),
            "registration_proof_missing" | "registration_proof_mismatch" => {
                Err(ReplyError::Refused(PhoneKeysRefusal::ApprovalKeyUnproven))
            }
            "register_app_keys" => Ok(PhoneKeysReply::Stored),
            // Set up again after Turn off: refused while the old key is still
            // proven, then the new key takes its place, and a retry finds it.
            "replacement_refused_while_stored_key_proven" => {
                Err(ReplyError::Refused(PhoneKeysRefusal::PhoneKeyConflict))
            }
            "replace_app_keys_after_proof_moves" => Ok(PhoneKeysReply::Replaced),
            "retry_app_keys_after_replacement" => Ok(PhoneKeysReply::AlreadyStored),
            other => panic!("new registration sample: {other}"),
        };
        assert_eq!(decode_phone_keys(&bytes(&case["body"])), expected);
    }
    assert_eq!(count, 7);
}

#[test]
fn synthetic_vault_already_stored_conflict_and_hold_are_distinct() {
    assert_eq!(
        decode_phone_keys(br#"{"result":{"status":"already_stored"}}"#),
        Ok(PhoneKeysReply::AlreadyStored)
    );
    assert_eq!(
        decode_phone_keys(br#"{"status":"replaced"}"#),
        Ok(PhoneKeysReply::Replaced),
        "bare as well as wrapped"
    );
    for (code, expected) in [
        ("phone_key_conflict", PhoneKeysRefusal::PhoneKeyConflict),
        ("fed_not_exposed", PhoneKeysRefusal::NotExposed),
        ("invalid_params", PhoneKeysRefusal::InvalidParams),
    ] {
        assert_eq!(
            decode_phone_keys(&bytes(&json!({"result":{"error":{"code":code}}}))),
            Err(ReplyError::Refused(expected))
        );
    }
    let vectors = vault_cases();
    let unregistered = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "unregistered_app_key")
        .unwrap();
    assert_eq!(
        decode_phone_keys(&bytes(&unregistered["body"])),
        Err(ReplyError::Refused(PhoneKeysRefusal::PhoneNotRegistered))
    );
}

/// Turn off's call as Connected Devices' production handler recorded it
/// (`desktop-approver-v2.2`): the request is the sample's bytes, sent only
/// to the computer it names, and both replies, removed and none, read as
/// leaving no key there.
#[test]
fn consent_key_remove_request_and_replies_are_the_samples() {
    let sample = cases(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-desktop-approver-v2.2/cases.json"
    )));
    let plan = consent_key_remove(FINGERPRINT);
    assert_eq!(plan.target_fingerprint(), FINGERPRINT);
    let (op, params) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
    assert_eq!(op, Op::CallosumConsentKeyRemove);
    assert!(plan.for_connection(&paired(OTHER)).is_err());
    assert!(
        plan.for_test_connection(None).is_err(),
        "never this computer"
    );
    let sent = request(op, params).2;
    for case in [
        &sample["app"]["p256"]["remove"],
        &sample["app"]["rsa"]["remove"],
        &sample["app"]["none"],
        &sample["phone"]["remove"],
    ] {
        assert_eq!(sent, text(case, "request").as_bytes());
    }
    for case in [
        &sample["app"]["p256"]["remove"],
        &sample["app"]["rsa"]["remove"],
    ] {
        assert_eq!(
            decode_remove(text(case, "reply").as_bytes()),
            Ok(RemoveReply::Removed)
        );
    }
    assert_eq!(
        decode_remove(text(&sample["app"]["none"], "reply").as_bytes()),
        Ok(RemoveReply::None)
    );
    // Only the approval key's fingerprint leaves the computer's record of
    // this desktop; the pairing stays.
    for form in ["p256", "rsa"] {
        let rows = &sample["app"][form]["paired_devices"];
        let mut before = rows["before"].clone();
        assert!(before["approval_key_fingerprint"].is_string());
        before
            .as_object_mut()
            .unwrap()
            .remove("approval_key_fingerprint");
        assert_eq!(before, rows["after"]);
    }
    // The same reader takes a wrapped reply and a refusal, which the sample
    // doesn't record.
    assert_eq!(
        decode_remove(br#"{"result":{"state":"none"}}"#),
        Ok(RemoveReply::None)
    );
    assert_eq!(
        decode_remove(br#"{"error":{"code":"fed_peer_unreachable"}}"#),
        Err(ReplyError::Refused(RemoveRefusal(
            "fed_peer_unreachable".into()
        )))
    );
    assert_eq!(
        decode_remove(br#"{"state":"gone"}"#),
        Err(ReplyError::Malformed)
    );
}

#[test]
fn presence_answer_builds_the_sample_approvals_and_unsigned_decline() {
    let vectors = presence_cases();
    let app = callosum();
    for params in [&vectors["approve"], &app["presence"]["answer"]] {
        let statement = text(params, "statement");
        let signature = STANDARD.decode(text(params, "signature")).unwrap();
        let plan = presence_approve(
            FINGERPRINT,
            text(params, "request_id"),
            statement,
            &signature,
        );
        let (op, built) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
        assert!(
            request_value(op, built)
                == json!({"method": "callosum.presence_answer", "params": params}),
            "signed answer must keep the published statement and signature"
        );
    }
    let params = &vectors["unsigned_decline"];
    let plan = presence_decline(FINGERPRINT, text(params, "request_id"));
    let (op, built) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
    assert_eq!(
        request_value(op, built),
        json!({"method":"callosum.presence_answer","params":params})
    );
    assert!(built.get("signature").is_none());
}

#[test]
fn presence_answer_decodes_each_sample_refusal() {
    let vectors = presence_cases();
    let refusals = &vectors["answer_refusals"];
    for (name, reason) in [
        (
            "canonical",
            AnswerRefusal::BadStatement(BadStatement::Canonical),
        ),
        (
            "members",
            AnswerRefusal::BadStatement(BadStatement::Members),
        ),
        (
            "signature",
            AnswerRefusal::BadStatement(BadStatement::Signature),
        ),
        ("value", AnswerRefusal::BadStatement(BadStatement::Value)),
        ("expired", AnswerRefusal::Expired),
        ("unknown", AnswerRefusal::UnknownRequest),
    ] {
        assert_eq!(
            decode_answer(&bytes(&json!({"error": refusals[name]["error"]}))),
            Err(ReplyError::Refused(reason))
        );
    }
    assert_eq!(refusals.as_object().unwrap().len(), 6);
    assert_eq!(decode_answer(b"{}"), Ok(()));
    assert_eq!(decode_answer(b"[]"), Err(ReplyError::Malformed));
}

#[test]
fn future_refusal_codes_survive_decoding() {
    let code = "future_refusal";
    let bare = bytes(&json!({"code": code}));
    let wrapped = bytes(&json!({"result":{"error":{"code":code}}}));
    assert_eq!(
        decode_confirm(&bare),
        Err(ReplyError::Refused(ConfirmRefusal::Unknown(code.into())))
    );
    assert_eq!(
        decode_status(&bare),
        Err(ReplyError::Refused(StatusRefusal::Unknown(code.into())))
    );
    assert_eq!(
        decode_answer(&bare),
        Err(ReplyError::Refused(AnswerRefusal::Unknown(code.into())))
    );
    assert_eq!(
        decode_phone_keys(&wrapped),
        Err(ReplyError::Refused(PhoneKeysRefusal::Unknown(code.into())))
    );
}

#[test]
fn presence_watch_decodes_the_sample_notice_reopening_and_end() {
    let vectors = presence_cases();
    let app = callosum();
    let sample = &vectors["notice"];
    let expected = Notice::Request(PresenceRequest {
        audience: Audience::Targeted,
        request_id: text(sample, "request_id").into(),
        asked_by: text(sample, "asked_by").into(),
        summary: text(sample, "summary").into(),
        summary_sha256: text(sample, "summary_sha256").into(),
        expires_at_ms: 4_102_444_800_000,
        pairing: pairing_facts(sample),
    });
    assert_eq!(decode_notice(&bytes(sample)), Ok(expected.clone()));
    assert_eq!(
        decode_notice(&bytes(&vectors["reopened_watch"]["notices"][0])),
        Ok(expected)
    );
    let app_sample = &app["presence"]["notice"];
    let Notice::Request(app_notice) = decode_notice(&bytes(app_sample)).unwrap() else {
        panic!("the desktop sample is a request notice");
    };
    assert_eq!(app_notice.request_id, text(app_sample, "request_id"));
    assert_eq!(app_notice.pairing, pairing_facts(app_sample));
    let end = &vectors["end_notice"];
    assert_eq!(
        decode_notice(&bytes(end)),
        Ok(Notice::Ended {
            request_id: text(end, "request_id").into(),
            reason: EndReason::Answered,
        })
    );
}

#[test]
fn synthetic_notice_expiry_requires_canonical_safe_integers() {
    let vectors = presence_cases();
    let sample = serde_json::to_string(&vectors["notice"]).unwrap();
    let notice_with = |expiry: &str| sample.replace("4102444800000", expiry);
    for (wire, expected) in [
        ("4102444800000", 4_102_444_800_000),
        (r#""4102444800000""#, 4_102_444_800_000),
        ("0", 0),
        (r#""0""#, 0),
        ("9007199254740991", (1 << 53) - 1),
    ] {
        let Notice::Request(notice) = decode_notice(notice_with(wire).as_bytes()).unwrap() else {
            panic!("expiry belongs to a request notice");
        };
        assert_eq!(notice.expires_at_ms, expected);
    }
    for invalid in [
        "01",
        r#""01""#,
        "1.5",
        "1.0",
        "1e0",
        "-1",
        "-0",
        r#""1.5""#,
        r#""1e0""#,
        r#""-1""#,
        "9007199254740992",
        r#""9007199254740992""#,
    ] {
        assert_eq!(
            decode_notice(notice_with(invalid).as_bytes()),
            Err(MalformedNotice),
            "expiry {invalid} must be malformed"
        );
    }
}
