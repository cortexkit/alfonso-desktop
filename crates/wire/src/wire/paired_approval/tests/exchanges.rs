use super::*;
use crate::{approval_registration::ApprovalKey, wire::conn::fake::Sent};
use subc_protocol::ErrorBody;

fn exchanges() -> Value {
    cases(fixture!("callosum-desktop-approver-v2.6/cases.json").as_bytes())
}

fn rsa_vectors() -> Value {
    cases(fixture!("callosum-desktop-approver-v2/cases.json").as_bytes())
}

fn recorded(exchange: &Value, part: &str) -> Value {
    cases(text(exchange, part).as_bytes())
}

fn assert_confirm_request(plan: Result<Plan, BuildError>, exchange: &Value, name: &str) {
    let plan =
        plan.unwrap_or_else(|error| panic!("{name} confirmation request rejected: {error:?}"));
    let (op, params) = plan.for_test_connection(None).unwrap();
    assert!(
        request_value(op, params) == recorded(exchange, "request"),
        "{name} confirmation request differs"
    );
}

fn assert_registered(exchange: &Value) {
    let reply = text(exchange, "reply");
    let expected = registered_facts(&cases(reply.as_bytes()));
    assert_eq!(
        decode_confirm(reply.as_bytes()),
        Ok(ConfirmReply::Registered(expected))
    );
}

#[test]
fn callosum_v26_p256_confirmation_and_refusals() {
    let sample = exchanges();
    let group = &sample["approval_key_confirm"];
    let initial = recorded(&group["p256"], "request");
    let params = &initial["params"];
    let computer = text(params, "computer");
    let device = hex_bytes(params, "device_key");
    let public = STANDARD
        .decode(text(params, "approval_key"))
        .unwrap()
        .try_into()
        .unwrap();
    let build =
        |token| approval_key_confirm(computer, &device, ApprovalPublicKey::P256(&public), token);
    assert_confirm_request(build(None), &group["p256"], "P-256");
    assert_registered(&group["p256"]);

    for (name, reason) in [
        ("fed_operator_app_only", ConfirmRefusal::AppOnly),
        (
            "fed_peer_unreachable",
            ConfirmRefusal::PeerUnreachable {
                retryable: Some(true),
            },
        ),
        ("fed_busy", ConfirmRefusal::Busy),
        ("fed_outcome_unknown", ConfirmRefusal::OutcomeUnknown),
    ] {
        let exchange = &group[name];
        assert_confirm_request(build(None), exchange, name);
        assert_eq!(
            decode_confirm(text(exchange, "reply").as_bytes()),
            Err(ReplyError::Refused(reason)),
            "{name}"
        );
    }

    let challenge = &group["typed"]["initial"];
    assert_confirm_request(build(None), challenge, "typed challenge");
    let Err(ReplyError::Refused(ConfirmRefusal::TypedConfirmationRequired { summary, token })) =
        decode_confirm(text(challenge, "reply").as_bytes())
    else {
        panic!("expected a typed challenge and its token");
    };
    assert_eq!(
        summary,
        text(&recorded(challenge, "reply")["detail"], "summary")
    );
    let retry = &group["typed"]["retry"];
    assert_confirm_request(build(Some(&token)), retry, "typed retry");
    assert_registered(retry);
}

#[test]
fn callosum_rsa_spki_builds_the_recorded_confirmation_request() {
    let published = rsa_vectors();
    let vouch = &published["target"]["vouch"];
    let spki = STANDARD.decode(text(vouch, "approval_key")).unwrap();
    assert_eq!(spki.len(), 294);
    let device = hex_bytes(vouch, "device_key");
    let sample = exchanges();
    let exchange = &sample["approval_key_confirm"]["rsa"];
    let request = recorded(exchange, "request");
    let computer = text(&request["params"], "computer");
    assert_confirm_request(
        approval_key_confirm(computer, &device, ApprovalPublicKey::Rsa(&spki), None),
        exchange,
        "RSA",
    );
    assert_registered(exchange);

    let local = published["local_replies"].as_array().unwrap();
    let registered = registered_facts(&local[0]);
    let key = ApprovalKey::from_public(ApprovalPublicKey::Rsa(&spki)).unwrap();
    assert_eq!(key.public(), spki);
    assert_eq!(
        hex::encode(key.fingerprint()),
        registered.approval_key_fingerprint
    );
    assert_eq!(local.len(), 5);
    for (reply, expected) in local.iter().zip([
        Ok(ConfirmReply::Registered(registered.clone())),
        Ok(ConfirmReply::AlreadyRegistered(registered.clone())),
        Ok(ConfirmReply::Replaced(registered)),
        Err(ReplyError::Refused(ConfirmRefusal::VouchRefused(
            VouchRefusal::KeyTypeUnsupported,
        ))),
        Err(ReplyError::Refused(ConfirmRefusal::BadRequest)),
    ]) {
        assert_eq!(decode_confirm(&bytes(reply)), expected);
    }
}

fn read_frame_part(bytes: &[u8]) -> (&[u8], &[u8]) {
    let (length, rest) = bytes.split_at(4);
    rest.split_at(u32::from_le_bytes(length.try_into().unwrap()) as usize)
}

#[tokio::test]
async fn callosum_v26_watch_matches_the_subscribe_frame_and_decodes_the_notices() {
    let sample = exchanges();
    let watch = &sample["presence_watch"];
    let frame = hex::decode(text(watch, "subscribe_frame_hex")).unwrap();
    let (header, rest) = read_frame_part(&frame);
    let (body, trailing) = read_frame_part(rest);
    let header = cases(header);
    assert_eq!(header["type"], "subscribe");
    assert!(trailing.is_empty());

    let fake = Arc::new(Fake::default());
    let conn = Conn::Paired {
        fingerprint: FINGERPRINT.into(),
        name: None,
        link: fake.clone(),
    };
    let plan = presence_watch(FINGERPRINT);
    let (op, params) = plan.for_connection(&conn).unwrap();
    conn.watch(op, params, Default::default()).await.unwrap();
    {
        let sent = fake.sent.lock().unwrap();
        let [
            Sent::Watch {
                module,
                method,
                params,
                ..
            },
        ] = sent.as_slice()
        else {
            panic!("expected one watch opener");
        };
        assert_eq!(*module, text(&header, "module"));
        assert_eq!(*method, text(&header, "op"));
        // The original frame subscribed only to this device's requests.
        // The same operation now opts into both kinds on the same watch.
        assert_eq!(body, b"{}");
        assert_eq!(params, br#"{"any_device":true}"#);
    }

    for (name, id) in [
        ("opened", "0000000000000000000000000000000c"),
        ("rsa_opened", "0000000000000000000000000000000d"),
    ] {
        let reply = text(watch, name).as_bytes();
        let fields = cases(reply);
        assert_eq!(
            decode_notice(reply),
            Ok(Notice::Request(PresenceRequest {
                audience: Audience::Targeted,
                request_id: id.into(),
                asked_by: "example-module".into(),
                summary: "Confirm this action ✓".into(),
                summary_sha256: text(&fields, "summary_sha256").into(),
                expires_at_ms: 4_102_444_800_000,
                pairing: pairing_facts(&fields),
            })),
            "{name}"
        );
    }
    for (name, id, reason) in [
        (
            "answered",
            "0000000000000000000000000000000c",
            EndReason::Answered,
        ),
        (
            "expired",
            "00000000000000000000000000000010",
            EndReason::Expired,
        ),
        (
            "withdrawn",
            "0000000000000000000000000000000f",
            EndReason::Withdrawn,
        ),
    ] {
        assert_eq!(
            decode_notice(text(&watch["ended"], name).as_bytes()),
            Ok(Notice::Ended {
                request_id: id.into(),
                reason,
            }),
            "{name}"
        );
    }
}

#[test]
fn callosum_v26_presence_answer_exchanges_use_the_recorded_statement_bytes() {
    let sample = exchanges();
    let answers = &sample["presence_answer"];
    let conn = paired(FINGERPRINT);
    for (name, notice, expected) in [
        ("p256", "opened", Ok(())),
        ("rsa", "rsa_opened", Ok(())),
        (
            "bad_statement",
            "opened",
            Err(ReplyError::Refused(AnswerRefusal::BadStatement(
                BadStatement::Signature,
            ))),
        ),
    ] {
        let exchange = &answers[name];
        let request = recorded(exchange, "request");
        let Notice::Request(open) =
            decode_notice(text(&sample["presence_watch"], notice).as_bytes()).unwrap()
        else {
            panic!("expected an open request for {name}");
        };
        let statement = presence_statement(&open).unwrap();
        let signature = STANDARD
            .decode(text(&request["params"], "signature"))
            .unwrap();
        let plan = presence_approve(FINGERPRINT, &open.request_id, &statement, &signature);
        let (op, params) = plan.for_connection(&conn).unwrap();
        assert_eq!(request_value(op, params), request, "{name}");
        assert_eq!(
            decode_answer(text(exchange, "reply").as_bytes()),
            expected,
            "{name}"
        );
    }

    let exchange = &answers["unsigned_decline"];
    let plan = presence_decline(FINGERPRINT, "0000000000000000000000000000000e");
    let (op, params) = plan.for_connection(&conn).unwrap();
    assert_eq!(request_value(op, params), recorded(exchange, "request"));
    assert_eq!(decode_answer(text(exchange, "reply").as_bytes()), Ok(()));
}

#[test]
fn callosum_v26_vault_hold_refuses_the_same_call_that_is_admitted_after_clear() {
    let sample = exchanges();
    let hold = &sample["vault_hold"];
    assert_eq!(hold["module"], "claustrum");
    let held = &hold["held"];
    let cleared = &hold["cleared"];
    assert_eq!(
        recorded(held, "request"),
        json!({"method": "secret.list", "params": {}})
    );
    assert_eq!(recorded(held, "request"), recorded(cleared, "request"));
    let body = text(held, "reply");
    let refusal: ErrorBody = serde_json::from_str(body).unwrap();
    assert_eq!(refusal.detail.as_ref().unwrap()["reason"], "vault_hold");
    assert_eq!(
        PhoneKeysRefusal::from_error(&refusal.code, refusal.detail.as_ref()),
        PhoneKeysRefusal::VaultHeld
    );
    assert_eq!(
        decode_phone_keys(body.as_bytes()),
        Err(ReplyError::Refused(PhoneKeysRefusal::VaultHeld))
    );
    // The test handler returns this marker only when the call reaches it.
    assert_eq!(text(cleared, "reply"), "vault reply");
}

/// Both refusals Connected Devices records with `detail.reason` `"vault_hold"`
/// read as the hold, through both byte decoders and the transport error's
/// code and detail, bare and wrapped in `error` as a reply or a call error.
#[test]
fn both_recorded_vault_hold_refusals_read_as_held() {
    let ops: Value = serde_json::from_str(fixture!("remote-pairing-ops-v2/ops.json")).unwrap();
    let from_ops = ops["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "vault-hold-dispatch-refused")
        .unwrap()["outcome"]["error"]
        .clone();
    let from_approver: Value =
        serde_json::from_str(text(&exchanges()["vault_hold"]["held"], "reply")).unwrap();
    for value in [from_approver, from_ops] {
        let bare = serde_json::to_vec(&value).unwrap();
        let wrapped = serde_json::to_vec(&json!({ "error": value })).unwrap();
        let refusal: ErrorBody = serde_json::from_value(value).unwrap();
        assert_eq!(refusal.code, "fed_not_exposed");
        assert_eq!(
            PhoneKeysRefusal::from_error(&refusal.code, refusal.detail.as_ref()),
            PhoneKeysRefusal::VaultHeld
        );
        assert_eq!(
            StatusRefusal::from_error(&refusal.code, refusal.detail.as_ref()),
            StatusRefusal::VaultHeld
        );
        assert!(crate::wire::vault_hold_refusal(
            &refusal.code,
            refusal.detail.as_ref()
        ));
        assert!(crate::wire::call_is_vault_hold(
            &crate::wire::conn::CallError::Module(refusal)
        ));
        for bytes in [&bare, &wrapped] {
            assert_eq!(
                decode_phone_keys(bytes),
                Err(ReplyError::Refused(PhoneKeysRefusal::VaultHeld))
            );
            assert_eq!(
                decode_status(bytes),
                Err(ReplyError::Refused(StatusRefusal::VaultHeld))
            );
        }
    }
}

/// Without `detail.reason` `"vault_hold"` a refusal stays `NotExposed`, as on
/// an older computer or one that could not read the hold from its store.
#[test]
fn refusals_without_the_hold_reason_stay_not_exposed() {
    let older_approver: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.1/cases.json")).unwrap();
    let older_reply = older_approver["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap();
    let older_ops: Value =
        serde_json::from_str(fixture!("remote-pairing-ops-v1/ops.json")).unwrap();
    let older_ops_error = older_ops["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "vault-hold-dispatch-refused")
        .unwrap()["outcome"]["error"]
        .clone();
    for value in [
        serde_json::from_str::<Value>(older_reply).unwrap(),
        older_ops_error,
        json!({"code": "fed_not_exposed", "message": "not exposed"}),
        json!({"code": "fed_not_exposed", "message": "busy", "detail": {"reason": "module_warming"}}),
        json!({"code": "fed_not_exposed", "message": "null detail", "detail": null}),
    ] {
        let bytes = serde_json::to_vec(&value).unwrap();
        let refusal: ErrorBody = serde_json::from_value(value).unwrap();
        assert_eq!(
            PhoneKeysRefusal::from_error(&refusal.code, refusal.detail.as_ref()),
            PhoneKeysRefusal::NotExposed
        );
        assert_eq!(
            StatusRefusal::from_error(&refusal.code, refusal.detail.as_ref()),
            StatusRefusal::NotExposed
        );
        assert!(!crate::wire::vault_hold_refusal(
            &refusal.code,
            refusal.detail.as_ref()
        ));
        assert!(!crate::wire::call_is_vault_hold(
            &crate::wire::conn::CallError::Module(refusal)
        ));
        assert_eq!(
            decode_phone_keys(&bytes),
            Err(ReplyError::Refused(PhoneKeysRefusal::NotExposed))
        );
        assert_eq!(
            decode_status(&bytes),
            Err(ReplyError::Refused(StatusRefusal::NotExposed))
        );
    }
}

#[test]
fn claustrum_rsa_spki_builds_the_recorded_vault_registration_request() {
    let vectors = cases(fixture!("claustrum-vault-app-approval-v2/cases.json").as_bytes());
    let spki = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/claustrum-vault-app-approval-v2/public.spki"
    ));
    let conn = paired(FINGERPRINT);
    for (name, expected) in [
        (
            "rsa_exponent_three",
            Err(ReplyError::Refused(PhoneKeysRefusal::InvalidParams)),
        ),
        (
            "rsa_registration_on_attested_phone",
            Err(ReplyError::Refused(PhoneKeysRefusal::InvalidParams)),
        ),
        (
            "rsa_registration_proof_over_inner_key",
            Err(ReplyError::Refused(PhoneKeysRefusal::ApprovalKeyUnproven)),
        ),
        ("rsa_register_app_keys", Ok(PhoneKeysReply::Stored)),
    ] {
        let row = vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        let params = &row["params"];
        let deposit = hex_bytes(params, "deposit_pub");
        assert_eq!(decode_phone_keys(&bytes(&row["body"])), expected, "{name}");
        if name == "rsa_exponent_three" {
            let invalid = hex::decode(text(params, "approval_pub")).unwrap();
            assert!(matches!(
                phone_keys_register(FINGERPRINT, &deposit, ApprovalPublicKey::Rsa(&invalid)),
                Err(BuildError::NotWindowsRsaSpki)
            ));
            assert!(matches!(
                approval_key_confirm(
                    FINGERPRINT,
                    &deposit,
                    ApprovalPublicKey::Rsa(&invalid),
                    None
                ),
                Err(BuildError::NotWindowsRsaSpki)
            ));
            assert_eq!(
                ApprovalKey::from_public(ApprovalPublicKey::Rsa(&invalid)),
                Err(BuildError::NotWindowsRsaSpki)
            );
        } else if name != "rsa_registration_on_attested_phone" {
            let plan =
                phone_keys_register(FINGERPRINT, &deposit, ApprovalPublicKey::Rsa(spki)).unwrap();
            let (op, params) = plan.for_connection(&conn).unwrap();
            assert_eq!(
                request_value(op, params),
                json!({"method": row["method"], "params": row["params"]}),
                "{name}"
            );
        }
    }
}

#[test]
fn callosum_v26_status_exchanges_use_the_paired_computer() {
    let sample = exchanges();
    for name in ["none", "registered"] {
        let exchange = &sample["consent_key_status"][name];
        let plan = consent_key_status(FINGERPRINT);
        let (op, params) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
        assert_eq!(
            request_value(op, params),
            recorded(exchange, "request"),
            "{name}"
        );
        let reply = text(exchange, "reply");
        let value = cases(reply.as_bytes());
        let expected = if name == "none" {
            StatusReply::None(pairing_facts(&value))
        } else {
            StatusReply::Registered(registered_facts(&value))
        };
        assert_eq!(decode_status(reply.as_bytes()), Ok(expected), "{name}");
    }
}
