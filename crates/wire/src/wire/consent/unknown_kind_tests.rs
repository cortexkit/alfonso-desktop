//! Cards of a kind or option effect this app doesn't know: kept on the list
//! with their own words, offered Decline alone, and every Allow refused before
//! an answer can be built.

use super::*;
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::Authority;

fn record(kind: &str, options: Value) -> Value {
    serde_json::json!({
        "elicitationId": "el_unknown",
        "kind": kind,
        "state": "pending",
        "round": 2,
        "title": "An older request",
        "prompt": "Review what this request asks for.",
        "options": options,
        "default": "decline",
        "createdAtMs": 1_700_000_000_000_i64,
        "expiresAtMs": 1_700_000_600_000_i64,
    })
}

fn read(value: &Value) -> Card {
    card_from_bytes(&serde_json::to_vec(value).unwrap()).unwrap()
}

fn assert_decline_only(card: &Card, refused_choices: &[&str]) {
    assert!(!card.known_kind_and_effects());
    assert!(!card.can_grant());
    let mut approvals = Approvals::default();
    approvals.apply(Update::Changed(Box::new(card.clone())));
    assert!(
        approvals.cards.contains_key(&card.id),
        "the card stays on the list to be shown"
    );
    let confirm = Authority::Confirm("00000000000000000000000000000011".into());
    for choice in refused_choices {
        assert!(
            AnswerRequest::new(card, choice, Vec::new()).is_err(),
            "{choice}: ordinary Allow refused"
        );
        assert!(
            AnswerRequest::previewed(card, choice, None).is_err(),
            "{choice}: previewed Allow refused"
        );
        assert!(
            VaultAnswer::new(card, choice, &[], None, card.created_at, &confirm).is_err(),
            "{choice}: vault Allow refused"
        );
    }
    let decline = AnswerRequest::new(card, "decline", Vec::new()).unwrap();
    assert!(!decline.presence, "a decline runs no computer check");
    let body: Value = serde_json::from_slice(decline.body()).unwrap();
    assert_eq!(body["method"], "consent.answer");
    assert_eq!(
        body["params"],
        serde_json::json!({
            "choiceId": "decline",
            "clientFeatures": ["option-group"],
            "elicitationId": card.id,
        }),
        "an ordinary decline, with the ordinary features and no vault feature or round"
    );
}

#[test]
fn every_kind_on_the_closed_list_is_taken_as_known() {
    let expected = [
        "consent",
        "flow_install",
        "flow_decision",
        "package",
        "secret_use",
        "sandbox_escape",
        "vault_access",
        "vault_recovery_passkey",
        "config_plan",
        "grant",
        "tool_permission",
        "macos_permission",
    ];
    assert_eq!(CARD_KINDS.as_slice(), &expected);
    for kind in expected {
        for effect in ["grant", "decline", "choose"] {
            let mut card = read(&record(
                kind,
                serde_json::json!([
                    {"id": "first", "label": "First", "effect": effect},
                    {"id": "decline", "label": "Decline", "effect": "decline"},
                ]),
            ));
            card.kind = kind.to_owned();
            assert!(
                card.known_kind_and_effects(),
                "{kind} with effect {effect} must read as known"
            );
        }
    }
}

#[test]
fn an_unknown_kind_with_an_allow_offers_only_an_ordinary_decline() {
    let card = read(&record(
        "future_repository_card",
        serde_json::json!([
            {"id": "allow", "label": "Allow", "effect": "grant"},
            {"id": "decline", "label": "Decline", "effect": "decline"},
        ]),
    ));
    assert_decline_only(&card, &["allow"]);
}

#[test]
fn an_unknown_option_effect_with_an_allow_offers_only_an_ordinary_decline() {
    let card = read(&record(
        "consent",
        serde_json::json!([
            {"id": "allow", "label": "Allow", "effect": "grant"},
            {"id": "later", "label": "Later", "effect": "quarantine"},
            {"id": "decline", "label": "Decline", "effect": "decline"},
        ]),
    ));
    assert_decline_only(&card, &["allow", "later"]);

    // On a readable vault card with one unknown effect, Decline still goes
    // without the vault card's feature and no vault grant is built.
    let mut served: Value = serde_json::from_slice(fixture_bytes!(
        "desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    let mut card_value = served["result"]["records"][0].take();
    card_value["options"][0]["effect"] = "quarantine".into();
    let vault_card = read(&card_value);
    assert!(matches!(vault_card.vault, Some(Ok(_))));
    assert_decline_only(&vault_card, &["allow"]);
}
