//! What a fleet Allow's commit and choice replies prove, read whole before
//! the ordinary readers: the recorded shapes, bare and inside `result`,
//! against replies that mix, repeat, add or leave out what they say.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::replies::{Chosen, Committed, chosen, committed};
use crate::wire::consent::PRESENCE_REQUIRED;
use crate::wire::vault_cards::{
    ApprovalOutcome, ApprovalReply, ApprovalRequest, ConfirmationRefusal,
};

/// The request the served local v4 card's statement asks to be granted.
const REQUEST: &str = "01HF7YAT000000000000000001";

/// The commit of that statement alone, as a press hands it on.
fn commit() -> ApprovalRequest {
    let card = crate::fleet_secret_card::samples::card(&crate::fleet_secret_card::samples::record(
        "local-desktop-v4-get.json",
    ));
    let Some(Ok(crate::wire::vault_cards::VaultCard::FleetSecretUse(fleet))) = &card.vault else {
        panic!("a readable fleet card")
    };
    assert_eq!(fleet.item.request_id, REQUEST);
    let (_, request) = crate::wire::vault_answer::fleet_local_commit(
        &fleet.item,
        crate::wire::vault_approval::Duration::Once,
        1_700_000_060_000,
        "el_1",
    )
    .unwrap();
    request
}

fn body(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

fn granted_row() -> Value {
    json!({"request_id": REQUEST, "outcome": "granted"})
}

fn refused_row() -> Value {
    json!({"request_id": REQUEST, "outcome": "refused", "code": "superseded"})
}

/// A reply bare and inside the one `result` member.
fn both_shapes(reply: Value) -> [Value; 2] {
    [reply.clone(), json!({"result": reply})]
}

fn module(code: &str, detail: Option<Value>) -> CallError {
    let mut refusal = subc_protocol::ErrorBody::new(code, "refused");
    refusal.detail = detail;
    CallError::Module(refusal)
}

fn read(reply: &Result<Vec<u8>, CallError>) -> Committed {
    committed(&commit(), REQUEST, reply, 2_000)
}

/// The vault's grant is final only from the recorded shape: one row, for
/// the one request the envelope names, granted, bare or inside `result`.
/// Its well-formed refusal of that row ends the Allow. The ordinary
/// reader takes the same bytes the same way, so nothing it checks is
/// skipped.
#[test]
fn only_the_one_expected_row_grants_or_refuses() {
    let request = commit();
    for reply in both_shapes(json!({"results": [granted_row()]})) {
        let bytes = body(&reply);
        assert_eq!(read(&bytes), Committed::Granted, "{reply}");
        assert_eq!(
            request.reply(bytes.as_ref().unwrap()).unwrap(),
            ApprovalReply::Secrets(vec![crate::wire::vault_cards::ApprovalResult {
                request_id: REQUEST.into(),
                outcome: ApprovalOutcome::Granted,
            }])
        );
    }
    for reply in both_shapes(json!({"results": [refused_row()]})) {
        assert_eq!(read(&body(&reply)), Committed::Refused, "{reply}");
    }
    // Another statement's request, though it was granted.
    assert_eq!(
        committed(
            &request,
            "01HF7YAT000000000000000002",
            &body(&json!({"result": {"results": [granted_row()]}})),
            2_000
        ),
        Committed::Uncertain
    );
}

/// A reply that mixes a result with an error, at the top or inside
/// `result`, repeats a member, adds or leaves out a row, shapes a row
/// wrongly or names another request proves nothing: the vault may hold
/// the grant.
#[test]
fn mixed_repeated_and_malformed_commit_replies_prove_nothing() {
    let declined = json!({"code": "approval_declined", "reason": "person"});
    let other = json!({"request_id": "01HF7YAT000000000000000002", "outcome": "granted"});
    let replies = [
        // An error beside the result, at the top and inside it.
        json!({"result": {"results": [granted_row()]}, "error": declined}),
        json!({"result": {"results": [granted_row()], "error": declined}}),
        json!({"results": [granted_row()], "error": declined}),
        json!({"error": declined, "result": {"error": declined}}),
        // An error that also claims a row.
        json!({"result": {"error": {"code": "approval_declined", "reason": "person", "results": [granted_row()]}}}),
        json!({"error": {"code": "approval_declined", "reason": "person", "outcome": "granted"}}),
        // Something else beside the one reply.
        json!({"result": {"results": [granted_row()]}, "id": 1}),
        json!({"result": {"results": [granted_row()], "status": "approved"}}),
        // Rows too many, too few, for another request, or shaped wrongly.
        json!({"result": {"results": [granted_row(), other]}}),
        json!({"result": {"results": [granted_row(), granted_row()]}}),
        json!({"result": {"results": []}}),
        json!({"result": {"results": [other]}}),
        json!({"result": {"results": [{"request_id": REQUEST, "outcome": "granted", "code": "x"}]}}),
        json!({"result": {"results": [{"request_id": REQUEST, "outcome": "refused"}]}}),
        json!({"result": {"results": [{"request_id": REQUEST, "outcome": "maybe"}]}}),
        json!({"result": {"results": [{"outcome": "granted"}]}}),
        json!({"result": {"results": granted_row()}}),
        json!({"result": {}}),
        json!({}),
        json!([]),
        json!(null),
        json!({"result": null}),
        json!({"error": "approval_declined"}),
    ];
    for reply in replies {
        assert_eq!(read(&body(&reply)), Committed::Uncertain, "{reply}");
    }
    let repeated = br#"{"result":{"results":[{"request_id":"01HF7YAT000000000000000001","outcome":"granted"}]},"result":{"results":[]}}"#;
    assert_eq!(read(&Ok(repeated.to_vec())), Committed::Uncertain);
    let repeated_row = br#"{"result":{"results":[{"request_id":"01HF7YAT000000000000000001","outcome":"refused","outcome":"granted"}]}}"#;
    assert_eq!(read(&Ok(repeated_row.to_vec())), Committed::Uncertain);
    assert_eq!(read(&Ok(b"not json".to_vec())), Committed::Uncertain);
}

/// The person's check turning the commit down, alone in its reply, is a
/// cancellation: the recorded `result.error`, the bare error and the typed
/// refusal alike. A wait it asks for starts when the reply came back; one
/// it doesn't ask for is none. A wait that can't be read, a wait on
/// another reason or a reason nobody knows proves nothing.
#[test]
fn a_check_turned_down_alone_cancels_and_its_wait_starts_at_receipt() {
    let person = json!({"class": "permanent", "code": "approval_declined", "reason": "person"});
    for reply in both_shapes(json!({"error": person})) {
        assert_eq!(
            read(&body(&reply)),
            Committed::Cancelled {
                refusal: ConfirmationRefusal::Declined {
                    reason: "person",
                    retry_after_ms: None
                },
                retry_at_ms: None
            },
            "{reply}"
        );
    }
    let backoff = json!({"result": {"error": {"code": "approval_declined", "reason": "backoff", "retry_after_ms": 500}}});
    let Committed::Cancelled { retry_at_ms, .. } = read(&body(&backoff)) else {
        panic!("a backoff cancels")
    };
    assert_eq!(retry_at_ms, Some(2_500), "received at 2000, a wait of 500");
    let no_wait = json!({"result": {"error": {"code": "approval_declined", "reason": "backoff"}}});
    assert!(matches!(
        read(&body(&no_wait)),
        Committed::Cancelled {
            retry_at_ms: None,
            ..
        }
    ));
    for typed in [
        module("approval_declined", Some(json!({"reason": "person"}))),
        module(
            "approval_declined",
            Some(json!({"reason": "backoff", "retry_after_ms": 500})),
        ),
    ] {
        assert!(
            matches!(read(&Err(typed)), Committed::Cancelled { .. }),
            "a typed refusal"
        );
    }
    for delay in [json!("500"), json!(-1), json!(1.5), json!(null), json!({})] {
        let reply = json!({"result": {"error": {"code": "approval_declined", "reason": "backoff", "retry_after_ms": delay}}});
        assert_eq!(read(&body(&reply)), Committed::Uncertain, "{reply}");
    }
    for error in [
        json!({"code": "approval_declined", "reason": "person", "retry_after_ms": 500}),
        json!({"code": "approval_declined", "reason": "bored"}),
        json!({"code": "approval_declined"}),
    ] {
        assert_eq!(
            read(&body(&json!({"result": {"error": error}}))),
            Committed::Uncertain,
            "{error}"
        );
    }
    assert_eq!(
        read(&Err(module(
            "approval_declined",
            Some(json!({"reason": "person", "results": [granted_row()]}))
        ))),
        Committed::Uncertain,
        "a typed refusal claiming a row"
    );
}

/// Every other refusal, recognized or not, and every reply that may have
/// been lost proves nothing about what the vault wrote; only the
/// transport proving the commit never left does.
#[test]
fn other_refusals_and_lost_replies_prove_nothing_but_not_sent_does() {
    for error in [
        json!({"code": "secret_home_elsewhere", "remedy_member": "fed-computer:55555555555555555555555555555555"}),
        json!({"code": "approval_unavailable", "reason": "timeout"}),
        json!({"code": "approval_unavailable", "reason": "no_presence"}),
        json!({"code": "approval_unavailable", "reason": "unheard_of"}),
        json!({"code": "mode_unsupported"}),
        json!({"code": "superseded"}),
    ] {
        for reply in both_shapes(json!({"error": error.clone()})) {
            assert_eq!(read(&body(&reply)), Committed::Uncertain, "{reply}");
        }
    }
    for error in [
        module("secret_home_elsewhere", None),
        module("approval_unavailable", Some(json!({"reason": "timeout"}))),
        module("approval_declined", None),
        module("busy", None),
        CallError::OutcomeUnknown("lost reply".into()),
    ] {
        assert_eq!(read(&Err(error)), Committed::Uncertain);
    }
    assert_eq!(read(&Err(crate::wire::no_link())), Committed::NotSent);
    assert_eq!(
        read(&Err(CallError::NotSent(
            "the last attempt never left".into()
        ))),
        Committed::Uncertain,
        "an earlier attempt may have arrived"
    );
}

/// Approvals' reply to the one choice: only the transport proves a choice
/// never left, and only a refusal alone in its reply is one, worded as any
/// card's refusal is. One that says the card is answered is taken, now or
/// before. A lost or mixed reply proves nothing.
#[test]
fn a_choice_is_unsent_only_by_the_transport_and_refused_only_alone() {
    assert_eq!(chosen(&Err(crate::wire::no_link())), Chosen::NotSent);
    assert_eq!(
        chosen(&Err(CallError::NotSent(
            "the last attempt never left".into()
        ))),
        Chosen::Unproven,
        "an earlier attempt may have arrived"
    );
    let presence = Chosen::Refused(PRESENCE_REQUIRED.into());
    assert_eq!(
        chosen(&Err(module("elicitation_presence_required", None))),
        presence
    );
    for reply in both_shapes(json!({"error": {"code": "elicitation_presence_required"}})) {
        assert_eq!(chosen(&body(&reply)), presence, "{reply}");
    }
    let refused = crate::fleet_secret_card::samples::recording(
        crate::fleet_secret_card::samples::V19,
        "local-desktop-v4-envelope-refusal.json",
    );
    assert_eq!(
        chosen(&body(&refused["reply"])),
        Chosen::Refused("The answer was not taken.".into()),
        "the service's own message is never shown"
    );
    let taken = crate::fleet_secret_card::samples::recording(
        crate::fleet_secret_card::samples::V19,
        "local-desktop-v4-allow.json",
    );
    for reply in [
        taken["reply"].clone(),
        taken["reply"]["result"].clone(),
        json!({"result": {"ok": true}}),
        json!({"result": {"alreadyAnswered": true}}),
    ] {
        assert_eq!(chosen(&body(&reply)), Chosen::Taken, "{reply}");
    }
    for reply in [
        json!({"error": {"code": "elicitation_presence_required"}, "result": {"ok": true}}),
        json!({"result": {"ok": true, "error": {"code": "conflict"}}}),
        json!({"result": {"ok": false, "elicitation": {"elicitationId": "el_1"}}}),
        json!({"result": {"error": {"code": "conflict", "elicitation": {"elicitationId": "el_1"}}}}),
        json!({"result": {"error": {"code": ""}}}),
    ] {
        assert_eq!(chosen(&body(&reply)), Chosen::Unproven, "{reply}");
    }
    assert_eq!(
        chosen(&Err(CallError::OutcomeUnknown("lost".into()))),
        Chosen::Unproven
    );
    assert_eq!(
        chosen(&Err(module(
            "elicitation_presence_required",
            Some(json!({"elicitation": {"state": "answered"}}))
        ))),
        Chosen::Unproven
    );
}
