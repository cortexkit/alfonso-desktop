//! The vault's recovery passkey card as Cingulate serves it to this app,
//! read from its pinned samples (`fixtures/vault-recovery-passkey-served-v1.1`).
//! The app declares the card's feature on every list, read and watch, here
//! and on paired computers, so the card is listed; it answers the card only
//! with Decline, the choice alone, because an Allow stands for a recovery
//! file only the phone makes.

use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::*;
use crate::fleet_secret_card::switched_for_tests;

const SET: &str = "vault-recovery-passkey-served-v1.1";
/// The SHA-256 of the producer's `SHA256SUMS`, as `PROVENANCE.md` records it.
const SUMS_DIGEST: &str = "2f96c30663aa06818d82d4cc1cf70777a508250876d492da635fc241281d9593";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/{SET}"))
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn text(name: &str) -> String {
    String::from_utf8(bytes(name)).unwrap()
}

fn refusal(name: &str) -> CallError {
    CallError::Module(serde_json::from_slice::<subc_protocol::ErrorBody>(&bytes(name)).unwrap())
}

/// The card as this computer's Desktop reads it.
fn served() -> Card {
    card(&json("desktop-get-reply.json")["result"]).unwrap()
}

/// Every file the producer's `SHA256SUMS` lists.
fn listed() -> Vec<String> {
    text("SHA256SUMS")
        .lines()
        .map(|line| {
            line.split_once("  ")
                .expect("a sum and a name")
                .1
                .to_owned()
        })
        .collect()
}

#[test]
fn recovery_passkey_samples_match_their_sha256sums() {
    let manifest = bytes("SHA256SUMS");
    assert_eq!(hex::encode(Sha256::digest(&manifest)), SUMS_DIGEST);
    let manifest = String::from_utf8(manifest).unwrap();
    for line in manifest.lines() {
        let (sum, name) = line.split_once("  ").unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes(name))), sum, "{name}");
    }
    // Nothing in the folder is outside the producer's list but this
    // repository's own note of where the set came from.
    let mut present: Vec<String> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "SHA256SUMS" && name != "PROVENANCE.md")
        .collect();
    present.sort();
    let mut listed = listed();
    listed.sort();
    assert_eq!(present, listed);
}

/// Every pinned file is read here as what it is, so a file the producer
/// adds or reshapes fails this test until it is.
#[test]
fn recovery_passkey_every_sample_decodes() {
    let mut read = 0;
    for name in listed() {
        if name == "README.md" {
            continue;
        }
        let value = json(&name);
        read += 1;
        if name.ends_with("-request.json") {
            let method = value["method"].as_str().unwrap();
            assert!(
                [
                    "consent.request",
                    "consent.list_pending",
                    "consent.get",
                    "consent.answer",
                    "consent.withdraw"
                ]
                .contains(&method),
                "{name}: {method}"
            );
            continue;
        }
        match name.as_str() {
            "card.filing.json" => assert_eq!(value["kind"], RECOVERY_PASSKEY_KIND),
            "recovery-passkey-filing-reply.json" => {
                assert_eq!(value["result"]["elicitation_id"], "el_1");
            }
            // The vault's own view of the card it withdrew.
            "requester-withdraw-reply.json" => {
                assert_eq!(value["result"]["state"], "withdrawn");
            }
            "desktop-list-reply.json" => {
                let (cards, next, unreadable) = page(&bytes(&name)).unwrap();
                assert!(next.is_none() && unreadable.is_empty(), "{unreadable:?}");
                assert_eq!(cards, [served()]);
            }
            "desktop-no-feature-list-reply.json" => {
                let (cards, _, unreadable) = page(&bytes(&name)).unwrap();
                assert!(cards.is_empty() && unreadable.is_empty());
            }
            "desktop-get-reply.json" => {
                let card = served();
                assert_eq!(
                    (card.id.as_str(), card.kind.as_str(), card.state.as_str()),
                    ("el_1", RECOVERY_PASSKEY_KIND, "pending")
                );
                assert_eq!(card.expires_at, Some(1_800_000_600_000));
                let options: Vec<_> = card
                    .options
                    .iter()
                    .map(|o| (o.id.as_str(), o.effect.as_str(), o.label.as_str()))
                    .collect();
                assert_eq!(
                    options,
                    [
                        ("allow", "grant", "Allow"),
                        ("decline", "decline", "Decline")
                    ]
                );
                // The statement is the vault's, served for the phone that
                // makes the file; it is not read as one of the card's facts.
                assert!(card.vault.is_none());
            }
            "desktop-watch-created.json" => match item(&bytes(&name)).unwrap() {
                Item::Changed { card, .. } => assert_eq!(*card, served()),
                _ => panic!("{name} is not a change"),
            },
            "answer-desktop-after-expired-allow-reply.json" => {
                assert!(matches!(
                    classified_answer_error(&refusal(&name)),
                    AnswerDelivery::Settled(Answered::Closed(reason))
                        if reason == "This approval has expired."
                ));
            }
            "answer-desktop-after-withdrawn-allow-reply.json" => {
                assert!(matches!(
                    classified_answer(&bytes(&name)),
                    AnswerDelivery::Settled(Answered::Closed(reason))
                        if reason == "The Fonso withdrew this approval."
                ));
            }
            "desktop-no-feature-get-reply.json"
            | "answer-refused-desktop-no-feature-reply.json" => {
                assert!(value.get("result").is_none(), "{name}");
                assert!(value["code"].is_string(), "{name}");
                assert!(!describe_answer(&refusal(&name)).is_empty());
            }
            answer if answer.starts_with("answer-") && answer.ends_with("-reply.json") => {
                let (outcome, card) = answered(&bytes(&name)).unwrap();
                assert_eq!(outcome, Answered::Taken, "{name}");
                let card = card.unwrap();
                assert_eq!(card.state, "answered", "{name}");
                let choice = if name.contains("decline") {
                    "decline"
                } else {
                    "allow"
                };
                assert_eq!(
                    value["result"]["elicitation"]["answeredChoiceId"], choice,
                    "{name}"
                );
            }
            other => panic!("{other} is not read here"),
        }
    }
    assert_eq!(read, listed().len() - 1);
}

/// Every list, read and watch declares the card's feature beside the
/// others, on this computer and on paired ones alike, which share these
/// calls: without it Cingulate lists no such card and returns none.
#[test]
fn recovery_passkey_every_read_declares_its_feature() {
    for name in ["desktop-list-request.json", "desktop-get-request.json"] {
        let request = json(name);
        let declared = request["params"]["clientFeatures"].as_array().unwrap();
        assert_eq!(declared, &[serde_json::json!(RECOVERY_PASSKEY_FEATURE)]);
        for answers_fleet_cards in [false, true] {
            let _set = switched_for_tests(answers_fleet_cards);
            assert!(
                list_features().contains(&RECOVERY_PASSKEY_FEATURE),
                "{name}"
            );
        }
    }
    for name in [
        "desktop-no-feature-list-request.json",
        "desktop-no-feature-get-request.json",
    ] {
        assert!(json(name)["params"].get("clientFeatures").is_none());
    }
}

/// Decline sends exactly the recorded request: the card, the choice and the
/// card's feature, the same bytes this computer's, a paired computer's and
/// the phone's samples record.
#[test]
fn recovery_passkey_decline_is_the_recorded_choice_only_answer() {
    let card = served();
    let decline = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
    for name in [
        "answer-desktop-decline-request.json",
        "answer-paired-desktop-decline-request.json",
        "answer-phone-decline-request.json",
    ] {
        assert_eq!(
            std::str::from_utf8(decline.body()).unwrap(),
            text(name),
            "{name}"
        );
    }
    // A card changed since it was first served is still answered with the
    // choice alone.
    let mut revised = card.clone();
    revised.round = 3;
    let again = AnswerRequest::new(&revised, "decline", Vec::new()).unwrap();
    assert_eq!(again.body(), decline.body());
}
