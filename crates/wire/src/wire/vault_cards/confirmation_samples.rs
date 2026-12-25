use super::{
    ApprovalOutcome, ApprovalReply, ApprovalResult, ConfirmationRefusal, VaultCard, approval_reply,
    manifest_approve_request, secret_delete_request,
};
use crate::wire::Op;
use crate::wire::vault_approval;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

fn decode(bytes: &[u8]) -> (Value, Vec<u8>) {
    let sample: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(sample["reply_frame_type"], "response");
    let body = URL_SAFE_NO_PAD
        .decode(sample["reply_b64url"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        sample["reply"]
    );
    (sample, body)
}

const ALLOW_ID: &str = "01HF7YAT000000000000000001";
const DELETE_ID: &str = "01HF7YAT000000000000000002";
const ACCESS_ID: &str = "b000000000000000000000000000000000000000000000000000000000000001";

#[test]
fn vault_confirmation_decodes_every_recorded_secret_reply() {
    let expected = [ALLOW_ID.to_string()];
    let approved = Ok(ApprovalReply::Secrets(vec![ApprovalResult {
        request_id: ALLOW_ID.into(),
        outcome: ApprovalOutcome::Granted,
    }]));
    let (_, body) = decode(fixture_bytes!("desktop-confirm-v1/allow.confirmed.json"));
    assert_eq!(
        approval_reply(Op::VaultSecretApprove, &expected, None, &body),
        approved
    );
    for (sample, code, refusal) in [
        (
            &fixture_bytes!("desktop-confirm-v1/allow.declined.json")[..],
            "approval_declined",
            Some(ConfirmationRefusal::Declined {
                reason: "person",
                retry_after_ms: None,
            }),
        ),
        (
            &fixture_bytes!("desktop-confirm-v1/allow.unavailable.json")[..],
            "approval_unavailable",
            Some(ConfirmationRefusal::Unavailable {
                reason: "no_presence",
            }),
        ),
        (
            &fixture_bytes!("desktop-confirm-v1/allow.not-home.json")[..],
            "secret_home_elsewhere",
            Some(ConfirmationRefusal::NotHome {
                remedy_member: "fed-computer:00000000000000000000000000000021".into(),
            }),
        ),
        (
            &fixture_bytes!("desktop-confirm-v1/allow.switch-off.json")[..],
            "not_found",
            None,
        ),
    ] {
        let (sample, body) = decode(sample);
        let error = approval_reply(Op::VaultSecretApprove, &expected, None, &body).unwrap_err();
        assert_eq!(error.code.as_deref(), Some(code), "{}", sample["case"]);
        assert_eq!(error.confirmation, refusal, "{}", sample["case"]);
    }
}

#[test]
fn vault_confirmation_decodes_recorded_delete_and_access_replies() {
    let (_, body) = decode(fixture_bytes!("desktop-confirm-v1/delete.confirmed.json"));
    assert_eq!(
        approval_reply(Op::VaultSecretDelete, &[DELETE_ID.into()], None, &body),
        Ok(ApprovalReply::Secrets(vec![ApprovalResult {
            request_id: DELETE_ID.into(),
            outcome: ApprovalOutcome::Granted,
        }]))
    );
    assert!(approval_reply(Op::VaultSecretDelete, &[ALLOW_ID.into()], None, &body).is_err());

    let found = serde_json::from_slice::<Value>(fixture_bytes!(
        "vault-access-cards-served-v1/grant-with-computer-get-reply.json"
    ))
    .unwrap();
    let card = crate::wire::consent::card(&found).unwrap();
    let Some(Ok(VaultCard::Access(access))) = &card.vault else {
        panic!("access grant card")
    };
    let (_, body) = decode(fixture_bytes!("desktop-confirm-v1/access.confirmed.json"));
    assert_eq!(
        approval_reply(
            Op::VaultAccessApprove,
            &[ACCESS_ID.into()],
            Some(&access.kind),
            &body
        ),
        Ok(ApprovalReply::Access)
    );
}

/// A refusal the route itself sends, before the vault reads the request,
/// comes as an error frame, which never reaches `approval_reply`.
fn route_error(bytes: &[u8]) -> Value {
    let sample: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(sample["reply_frame_type"], "error");
    sample["reply"].clone()
}

#[test]
fn vault_confirmation_refuses_an_unstamped_route_before_prompting() {
    let reply = route_error(fixture_bytes!("desktop-confirm-v1/allow.unstamped.json"));
    assert_eq!(reply["code"], "operator_carrier_required");
}

#[test]
fn vault_confirmation_decodes_recorded_manifest_and_flow_replies() {
    // The vault recorded the manifest's proposal and the flow's request under
    // the same id.
    let recorded_id = "01HF7YAT000000000000000004";
    let (sample, body) = decode(fixture_bytes!("desktop-confirm-v1/manifest.confirmed.json"));
    let request = manifest_approve_request(
        sample["request"]["params"]["envelope_b64url"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    // The vault refuses `card_ref` on a manifest binding (manifest.card-ref.json),
    // so the request carries the envelope alone, as recorded.
    assert_eq!(request.params, sample["request"]["params"]);
    assert_eq!(
        route_error(fixture_bytes!("desktop-confirm-v1/manifest.card-ref.json"))["code"],
        "invalid_params"
    );
    assert_eq!(
        approval_reply(Op::VaultManifestApprove, &request.ids, None, &body),
        Ok(ApprovalReply::Manifest {
            proposal_id: recorded_id.into(),
            manifest_sha256: "01731b16fc65aa8a3c4ea16798b75ebc68e1fbae07442006d9ef5369aa6a913c"
                .into(),
            version: 29,
        })
    );

    let (_, body) = decode(fixture_bytes!("desktop-confirm-v1/manifest.declined.json"));
    let error = approval_reply(Op::VaultManifestApprove, &request.ids, None, &body).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("approval_declined"));
    assert_eq!(
        error.confirmation,
        Some(ConfirmationRefusal::Declined {
            reason: "person",
            retry_after_ms: None,
        })
    );

    let (_, body) = decode(fixture_bytes!(
        "desktop-confirm-v1/flow-allow.confirmed.json"
    ));
    assert_eq!(
        approval_reply(Op::VaultSecretApprove, &[recorded_id.into()], None, &body),
        Ok(ApprovalReply::Secrets(vec![ApprovalResult {
            request_id: recorded_id.into(),
            outcome: ApprovalOutcome::Granted,
        }]))
    );
}

#[test]
fn vault_confirmation_malformed_reply_does_not_confirm_a_write() {
    for body in [
        &b"not json"[..],
        br#"{"result":{}}"#,
        br#"{"result":{"error":{"code":"approval_declined"}}}"#,
        br#"{"error":{"code":"approval_unavailable","reason":"new_reason"}}"#,
        br#"{"error":{"code":"secret_home_elsewhere","remedy_member":"secret name"}}"#,
        br#"{"result":{"results":[{"request_id":"a different request","outcome":"granted"}]}}"#,
    ] {
        let failure =
            approval_reply(Op::VaultSecretApprove, &[ALLOW_ID.into()], None, body).unwrap_err();
        assert_eq!(failure.code, None);
        assert_eq!(failure.confirmation, None);
    }
}

#[test]
fn vault_confirmation_delete_builder_uses_the_canonical_commit_envelope() {
    // The statement ends 1 ms before ten minutes after the press. The
    // envelope copies that end, because the vault refuses any other.
    let request = secret_delete_request(
        &[vault_approval::Statement {
            request_id: DELETE_ID.into(),
            // {"request_expires_at_ms":1700000599999}
            statement_b64url: "eyJyZXF1ZXN0X2V4cGlyZXNfYXRfbXMiOjE3MDAwMDA1OTk5OTl9".into(),
        }],
        1_700_000_000_000,
        &vault_approval::Authority::Confirm("00000000000000000000000000000011".into()),
    )
    .unwrap();
    let bytes = URL_SAFE_NO_PAD
        .decode(request.params["envelope_b64url"].as_str().unwrap())
        .unwrap();
    assert_eq!(request.op.name(), "secret.delete");
    assert_eq!(request.params.as_object().unwrap().len(), 1);
    assert_eq!(
        std::str::from_utf8(&bytes).unwrap(),
        concat!(
            r#"{"decision":"delete","device_fingerprint":"00000000000000000000000000000011","duration":"none","grant_expires_at_ms":1700000599999,"issued_at_ms":1700000000000,"items":[{"request_id":"01HF7YAT000000000000000002","statement_sha256":""#,
            "b874e87d50d8ca5f3932d0a4b4e0e985029cd50ef411f361469fbb50168f41f5",
            r#""}],"v":"ck-secret-use-envelope/v1"}"#,
        )
    );
}

#[test]
fn a_delete_envelope_needs_one_readable_end_from_its_statements() {
    let statement = |id: &str, document: &str| vault_approval::Statement {
        request_id: id.into(),
        statement_b64url: URL_SAFE_NO_PAD.encode(document),
    };
    let authority = vault_approval::Authority::Confirm("00000000000000000000000000000011".into());
    // No end, an end that isn't a number, or two statements that end at
    // different times: no envelope, rather than one the vault refuses.
    for statements in [
        vec![statement(DELETE_ID, "{}")],
        vec![statement(DELETE_ID, r#"{"request_expires_at_ms":"soon"}"#)],
        vec![
            statement(DELETE_ID, r#"{"request_expires_at_ms":1700000600000}"#),
            statement(ALLOW_ID, r#"{"request_expires_at_ms":1700000600001}"#),
        ],
    ] {
        assert!(secret_delete_request(&statements, 1_700_000_000_000, &authority).is_err());
    }
    let both = [
        statement(DELETE_ID, r#"{"request_expires_at_ms":1700000600000}"#),
        statement(ALLOW_ID, r#"{"request_expires_at_ms":1700000600000}"#),
    ];
    assert_eq!(
        vault_approval::delete_expires_at_ms(&both),
        Some(1_700_000_600_000)
    );
}
