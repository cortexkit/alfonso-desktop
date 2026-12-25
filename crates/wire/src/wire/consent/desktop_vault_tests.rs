//! Cingulate 0.32's vault cards for the desktop, read from its pinned samples
//! (`fixtures/desktop-vault-cards-v1`). The daemon-trusted desktop lists
//! secret-use and bot-binding cards when it declares their features, and
//! answers them with the choice alone: Allow after the vault's grant,
//! Decline with no vault call.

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
fn desktop_vault_cards_list_declares_the_samples_features_and_decodes_both_cards() {
    let request: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-vault-cards-v1/desktop-list-pending-request.json"
    ))
    .unwrap();
    assert_eq!(request["method"], Op::ConsentList.name());
    // The list also declares the features of cards this sample doesn't
    // cover (danger options, commands, added access), so its bytes are a
    // superset of the sample's.
    for feature in request["params"]["clientFeatures"].as_array().unwrap() {
        assert!(
            LIST_FEATURES.contains(&feature.as_str().unwrap()),
            "the list must declare {feature}"
        );
    }
    // Broker actions stay on the phone: this app never asks for them.
    assert!(!LIST_FEATURES.contains(&"broker-action-approval"));

    let cards = listed();
    assert_eq!(cards.len(), 2);
    let (secret, binding) = (&cards[0], &cards[1]);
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
    assert_eq!(
        (binding.id.as_str(), binding.kind.as_str()),
        ("el_2", "manifest_binding")
    );
    assert_eq!(binding.requester, "Service Connections");
    assert_eq!(binding.subject.as_deref(), Some("Service Connections"));
    match binding.vault.as_ref().unwrap().as_ref().unwrap() {
        VaultCard::ManifestBinding { statement, .. } => {
            assert_eq!(statement.repo, "Octo-Owner/New-Repo");
            assert_eq!(statement.app_slug, "plex-alfonso");
        }
        other => panic!("not a binding card: {other:?}"),
    }
    assert!(secret.can_grant() && binding.can_grant());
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

    let binding = confirmed(&cards[1], &[], None);
    assert_eq!(
        text(binding.answer_body()),
        text(fixture_bytes!(
            "desktop-vault-cards-v1/manifest-binding-allow-request.json"
        ))
    );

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

/// The vault's parser takes a card reference on `secret.approve` alone; a
/// binding's envelope names the proposal itself.
#[test]
fn desktop_vault_cards_manifest_approve_carries_no_card_ref() {
    let binding = confirmed(&listed()[1], &[], None);
    let vault = binding.vault_request();
    assert_eq!(vault.op, Op::VaultManifestApprove);
    assert!(vault.params.get("card_ref").is_none());
    let keys: Vec<_> = vault.params.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["envelope_b64url"]);
}

#[test]
fn desktop_vault_cards_decline_answers_with_the_choice_alone_byte_for_byte() {
    let card = answered_card(fixture_bytes!(
        "desktop-vault-cards-v1/secret-use-decline-reply.json"
    ));
    assert_eq!(card.id, "el_3");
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
            &fixture_bytes!("desktop-vault-cards-v1/manifest-binding-allow-reply.json")[..],
            "el_2",
            "allow",
        ),
        (
            &fixture_bytes!("desktop-vault-cards-v1/secret-use-decline-reply.json")[..],
            "el_3",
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
    let mut answer = confirmed(&listed()[1], &[], None);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let outcome = runtime.block_on(answer.send(
        |_, _| async {
            Ok(br#"{"result":{"proposal_id":"01HF7YAT000000000000000001","manifest_sha256":"94cf894e17462cec09c737b042e3f2c42dbdd95ffdcae107b7b00bc7d9e6c8f3","version":29,"status":"approved"}}"#.to_vec())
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

    // A broker action can't be answered here; the phone answers it.
    assert_eq!(
        describe_answer(&refusal(fixture_bytes!(
            "desktop-vault-cards-v1/broker-action-answer-refusal.json"
        ))),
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
