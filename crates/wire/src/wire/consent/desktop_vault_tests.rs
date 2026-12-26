//! Cingulate's secret-use cards for the desktop, read from its pinned samples
//! (`fixtures/desktop-vault-cards-v1`, tag `desktop-vault-cards-v1.2`). The
//! daemon-trusted desktop lists them when it declares the secret-use feature,
//! and answers with the choice alone: Allow after the vault's grant, Decline
//! with no vault call.

use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::wire::vault_answer::{Step, Stopped, VaultAnswer};
use crate::wire::vault_approval::{Authority, Duration};
use crate::wire::vault_cards::VaultCard;

/// The vault's own fingerprint in confirm mode, as `secret.home` reports it.
const CONFIRM: &str = "00000000000000000000000000000011";

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn listed() -> Vec<Card> {
    let (cards, next, unreadable) = page(fixture_bytes!(
        "desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    assert!(next.is_none() && unreadable.is_empty(), "{unreadable:?}");
    cards
}

/// The card an answer's reply carries, for the decline sample's own card.
fn answered_card(reply: &[u8]) -> Card {
    let value: Value = serde_json::from_slice(reply).unwrap();
    card(&value["result"]["elicitation"]).unwrap()
}

fn refusal(bytes: &[u8]) -> CallError {
    CallError::Module(serde_json::from_slice::<subc_protocol::ErrorBody>(bytes).unwrap())
}

fn confirmed(card: &Card, included: &[String], duration: Option<Duration>) -> VaultAnswer {
    VaultAnswer::new(
        card,
        "allow",
        included,
        duration,
        card.created_at,
        &Authority::Confirm(CONFIRM.into()),
    )
    .unwrap()
}

#[test]
fn desktop_vault_cards_list_declares_the_samples_features_and_decodes_the_card() {
    let request: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-vault-cards-v1/desktop-list-pending-request.json"
    ))
    .unwrap();
    assert_eq!(request["method"], Op::ConsentList.name());
    // The list also declares features of cards this sample doesn't cover, so
    // its bytes are a superset of the sample's.
    for feature in request["params"]["clientFeatures"].as_array().unwrap() {
        // Approvals ignores this retired feature from an older recording; we no longer declare it.
        if feature == "manifest-binding-approval" {
            continue;
        }
        assert!(
            LIST_FEATURES.contains(&feature.as_str().unwrap()),
            "the list must declare {feature}"
        );
    }

    let cards = listed();
    assert_eq!(cards.len(), 1);
    let secret = &cards[0];
    assert_eq!(
        (secret.id.as_str(), secret.kind.as_str()),
        ("el_1", "secret_use")
    );
    assert_eq!(secret.state, "pending");
    assert_eq!(secret.requester, "Agent Foundational Toolkit");
    match secret.vault.as_ref().unwrap().as_ref().unwrap() {
        VaultCard::SecretUse { items } => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].request_id, "01HF7YAT000000000000000001");
            assert_eq!(items[0].decoded.agent_id.as_deref(), Some("agent-A"));
        }
        other => panic!("not a secret-use card: {other:?}"),
    }
    assert!(secret.can_grant());
}

#[test]
fn desktop_vault_cards_allow_answers_with_the_choice_alone_byte_for_byte() {
    let cards = listed();
    let secret = confirmed(
        &cards[0],
        &["01HF7YAT000000000000000001".into()],
        Some(Duration::Once),
    );
    assert_eq!(
        text(secret.answer_body()),
        text(fixture_bytes!(
            "desktop-vault-cards-v1/secret-use-allow-request.json"
        ))
    );
    // The vault gets the envelope with the card's id beside it.
    let vault = secret.vault_request();
    assert_eq!(vault.op, Op::VaultSecretApprove);
    assert_eq!(vault.params["card_ref"], "el_1");
    assert_eq!(vault.params.as_object().unwrap().len(), 2);

    // The envelope never goes to Cingulate: it refuses an answer carrying
    // one. The refused sample is this answer with the envelope added.
    let mut extra: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-vault-cards-v1/extra-member-request.json"
    ))
    .unwrap();
    extra["params"]
        .as_object_mut()
        .unwrap()
        .remove("envelope_b64url");
    let sent: Value = serde_json::from_slice(secret.answer_body()).unwrap();
    assert_eq!(sent, extra);
}

#[test]
fn desktop_vault_cards_decline_answers_with_the_choice_alone_byte_for_byte() {
    let card = answered_card(fixture_bytes!(
        "desktop-vault-cards-v1/secret-use-decline-reply.json"
    ));
    assert_eq!(card.id, "el_2");
    let decline = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
    assert_eq!(
        text(decline.body()),
        text(fixture_bytes!(
            "desktop-vault-cards-v1/secret-use-decline-request.json"
        ))
    );
    // A revised card is still answered with nothing but the choice.
    let mut revised = card.clone();
    revised.round = 3;
    let decline = AnswerRequest::new(&revised, "decline", Vec::new()).unwrap();
    assert_eq!(
        text(decline.body()),
        text(fixture_bytes!(
            "desktop-vault-cards-v1/secret-use-decline-request.json"
        ))
    );
}

#[test]
fn desktop_vault_cards_replies_read_as_taken() {
    for (reply, id, choice) in [
        (
            &fixture_bytes!("desktop-vault-cards-v1/secret-use-allow-reply.json")[..],
            "el_1",
            "allow",
        ),
        (
            &fixture_bytes!("desktop-vault-cards-v1/secret-use-decline-reply.json")[..],
            "el_2",
            "decline",
        ),
    ] {
        let (outcome, card) = answered(reply).unwrap();
        assert_eq!(outcome, Answered::Taken, "{id}");
        let card = card.unwrap();
        assert_eq!((card.id.as_str(), card.state.as_str()), (id, "answered"));
        let value: Value = serde_json::from_slice(reply).unwrap();
        assert_eq!(
            value["result"]["elicitation"]["answeredChoiceId"], choice,
            "{id}"
        );
    }
}

/// Allow runs the vault's grant, then the choice-only answer, and finishes
/// on Cingulate's recorded reply.
#[test]
fn desktop_vault_cards_allow_finishes_on_the_recorded_replies() {
    let mut answer = confirmed(
        &listed()[0],
        &["01HF7YAT000000000000000001".into()],
        Some(Duration::Once),
    );
    let granted: Value =
        serde_json::from_slice(fixture_bytes!("desktop-confirm-v1/allow.confirmed.json")).unwrap();
    let granted = serde_json::to_vec(&granted["reply"]).unwrap();
    let answer_body = answer.answer_body().to_vec();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let outcome = runtime.block_on(answer.send(
        |op, _| {
            assert_eq!(op, Op::VaultSecretApprove);
            async move { Ok(granted) }
        },
        |body| {
            assert_eq!(body, answer_body);
            async {
                Ok(fixture_bytes!("desktop-vault-cards-v1/secret-use-allow-reply.json").to_vec())
            }
        },
    ));
    assert_eq!(outcome, Ok(Answered::Taken));
    assert_eq!(answer.step(), Step::Done);
}

#[test]
fn desktop_vault_cards_refusals_read_as_words() {
    // An answer carrying anything but the choice.
    let mut answer = confirmed(
        &listed()[0],
        &["01HF7YAT000000000000000001".into()],
        Some(Duration::Once),
    );
    let granted: Value =
        serde_json::from_slice(fixture_bytes!("desktop-confirm-v1/allow.confirmed.json")).unwrap();
    let granted = serde_json::to_vec(&granted["reply"]).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let outcome = runtime.block_on(answer.send(
        |op, _| {
            assert_eq!(op, Op::VaultSecretApprove);
            async move { Ok(granted) }
        },
        |_| async {
            Err(refusal(fixture_bytes!(
                "desktop-vault-cards-v1/extra-member-refusal.json"
            )))
        },
    ));
    assert_eq!(
        outcome,
        Err(Stopped::Unanswered(
            "The computer didn\u{2019}t accept the answer. This version of Alfonso may not match \
             the computer\u{2019}s."
                .into()
        ))
    );
    assert_eq!(
        answer.step(),
        Step::Answer,
        "only the answer is left to send"
    );

    // A refusal this app has no words of its own for.
    assert_eq!(
        describe_answer(&refusal(
            br#"{"code":"elicitation_new_rule","message":"a rule this app doesn't know"}"#
        )),
        "This computer refused the answer."
    );
    // A caller the daemon doesn't trust as the desktop sees no cards.
    assert_eq!(
        describe(
            &refusal(fixture_bytes!(
                "desktop-vault-cards-v1/direct-list-pending-refusal.json"
            )),
            false
        ),
        "Approvals doesn\u{2019}t share approval cards with this app yet."
    );
}
