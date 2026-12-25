//! The rules for answering a fleet card: whether the app answers any, who
//! may file a card its Allow follows, the operator card's controls, the
//! one Decline, and every ordinary answer path refusing all the rest.

use std::sync::Arc;

use serde_json::{Value, json};

use super::samples::{card, record};
use super::{
    Refusal, Route, allow_eligibility, allow_enabled, allow_for_tests, offers_allow,
    switched_for_tests,
};
use crate::wire::card_picks::Selections;
use crate::wire::consent::{AnswerRequest, AnswerRequests, Card};
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::{Authority, Duration};

/// The served v1.9 cards the vault filed for a named Fonso.
const NAMED: [&str; 10] = [
    "local-v2-ssh-get.json",
    "v4-get.json",
    "v4-flat-host-get.json",
    "v4-flat-prefix-get.json",
    "v4-flat-login-get.json",
    "vault-worker-get.json",
    "local-v2-get.json",
    "local-desktop-v4-get.json",
    "local-desktop-local-v2-get.json",
    "v4-unsigned-get.json",
];

/// The served v1.9 cards whose statement names no Fonso.
const UNNAMED: [&str; 3] = [
    "null-agent-v4-get.json",
    "null-agent-local-v2-sudo-get.json",
    "null-agent-local-v2-ssh-get.json",
];

const ROUTES: [Route; 2] = [Route::Local, Route::Paired];

/// A test sets the switch either way, for its own thread and for as long
/// as it holds the scope, a panic included; what it was before comes back.
#[test]
fn a_test_sets_the_switch_for_its_own_thread_while_it_holds_the_scope() {
    let own = allow_enabled();
    for on in [false, true] {
        {
            let _set = switched_for_tests(on);
            assert_eq!(allow_enabled(), on);
            {
                let _other = switched_for_tests(!on);
                assert_eq!(allow_enabled(), !on);
            }
            assert_eq!(
                allow_enabled(),
                on,
                "an inner scope puts back what it found"
            );
            // Another thread never sees this thread's scope.
            assert_eq!(std::thread::spawn(allow_enabled).join().unwrap(), own);
        }
        assert_eq!(allow_enabled(), own, "the app's own once the scope ends");
        let unwound = std::panic::catch_unwind(|| {
            let _set = switched_for_tests(on);
            panic!("inside the scope");
        });
        assert!(unwound.is_err());
        assert_eq!(allow_enabled(), own, "the app's own after unwinding");
    }
}

/// With the app not answering fleet cards no card is eligible on either
/// route; with it answering them, every served card the vault filed for a
/// named Fonso is, as far as the card goes. Both routes have their own
/// checks ([`super::local`], [`super::paired`]), so on both the card itself
/// offers Allow; whether a press may act is each route's own review.
#[test]
fn eligibility_follows_the_switch_on_both_checked_routes() {
    for name in NAMED {
        let card = card(&record(name));
        let _off = switched_for_tests(false);
        for route in ROUTES {
            assert_eq!(
                allow_eligibility(&card, route).err(),
                Some(Refusal::Off),
                "{name}"
            );
            assert!(!offers_allow(&card, route), "{name}");
        }
        let _on = allow_for_tests();
        for route in ROUTES {
            assert!(allow_eligibility(&card, route).is_ok(), "{name} {route:?}");
            assert!(offers_allow(&card, route), "{name} {route:?}: checked");
        }
    }
    let _on = allow_for_tests();
    for name in UNNAMED {
        let card = card(&record(name));
        for route in ROUTES {
            assert_eq!(
                allow_eligibility(&card, route).err(),
                Some(Refusal::NoFonso),
                "{name}"
            );
        }
        // It can still be declined, through the ordinary answer.
        assert!(
            AnswerRequest::new(&card, "decline", Vec::new()).is_ok(),
            "{name}"
        );
    }
}

/// Only the vault files a fleet card its Allow may follow, judged by the
/// raw principal on the filing route's own feed, never by the name shown.
#[test]
fn only_the_vaults_raw_principal_files_an_allowable_card() {
    let _on = allow_for_tests();
    let shell = record("v4-get.json");
    let filed_by = |change: &dyn Fn(&mut Value)| {
        let mut record = shell.clone();
        change(&mut record);
        card(&record)
    };
    // The vault's principal under another name still is the vault.
    let renamed = filed_by(&|r| r["requesterName"] = json!("Someone"));
    assert!(allow_eligibility(&renamed, Route::Paired).is_ok());
    for (why, filed) in [
        (
            "the coding tools",
            filed_by(&|r| r["requesterLabel"] = json!("reserved:aft")),
        ),
        (
            "the vault's name on the coding tools' principal",
            filed_by(&|r| {
                r["requesterLabel"] = json!("reserved:aft");
                r["requesterName"] = json!("Credential Vault");
            }),
        ),
        (
            "no principal",
            filed_by(&|r| {
                r.as_object_mut().unwrap().remove("requesterLabel");
            }),
        ),
        (
            "an empty one",
            filed_by(&|r| r["requesterLabel"] = json!("")),
        ),
        (
            "one that isn't text",
            filed_by(&|r| r["requesterLabel"] = json!(7)),
        ),
        (
            "the plain name",
            filed_by(&|r| r["requesterLabel"] = json!("Credential Vault")),
        ),
    ] {
        for route in ROUTES {
            assert_eq!(
                allow_eligibility(&filed, route).err(),
                Some(Refusal::Filer),
                "{why}"
            );
        }
        assert!(
            AnswerRequest::new(&filed, "decline", Vec::new()).is_ok(),
            "{why}"
        );
    }
}

/// The served v4 card with one operator member changed.
fn operator(change: impl FnOnce(&mut Value)) -> Card {
    let mut record = record("v4-get.json");
    change(&mut record);
    card(&record)
}

/// Each operator control its Allow can't honour leaves the card to its
/// Decline, read from the operator's own spellings as served.
#[test]
fn each_operator_control_leaves_only_decline() {
    let _on = allow_for_tests();
    let allow_as = |effect: &str| json!({"id": "allow", "label": "Allow", "effect": effect});
    let decline = json!({"id": "decline", "label": "Decline", "effect": "decline"});
    let allow = allow_as("grant");
    let cases: Vec<(&str, Card, Refusal)> = vec![
        (
            "Allow with another effect",
            operator(|r| r["options"] = json!([allow_as("choose"), decline])),
            Refusal::Options,
        ),
        (
            "an extra choice",
            operator(|r| {
                r["options"] =
                    json!([allow, decline, {"id": "always", "label": "Always", "effect": "grant"}])
            }),
            Refusal::Options,
        ),
        (
            "a skipped option with no label",
            operator(|r| r["options"] = json!([{"id": "allow", "effect": "grant"}, decline])),
            Refusal::Options,
        ),
        (
            "an option that isn't an object",
            operator(|r| r["options"] = json!([allow, decline, "x"])),
            Refusal::Options,
        ),
        (
            "an option with a member of its own",
            operator(
                |r| r["options"] = json!([{"id": "allow", "label": "Allow", "effect": "grant", "group": "danger"}, decline]),
            ),
            Refusal::Options,
        ),
        (
            "every computer",
            operator(|r| r["appliesTo"] = json!("every_computer")),
            Refusal::Controls,
        ),
        (
            "a scope that isn't text",
            operator(|r| r["appliesTo"] = json!(1)),
            Refusal::Controls,
        ),
        (
            "the requester's spelling",
            operator(|r| r["applies_to"] = json!("this_computer")),
            Refusal::Controls,
        ),
        (
            "both spellings",
            operator(|r| {
                r["appliesTo"] = json!("this_computer");
                r["applies_to"] = json!("every_computer");
            }),
            Refusal::Controls,
        ),
        (
            "a digest alone",
            operator(|r| r["picksDigest"] = json!("abc")),
            Refusal::Controls,
        ),
        (
            "empty inputs",
            operator(|r| r["inputs"] = json!([])),
            Refusal::Controls,
        ),
        (
            "null inputs",
            operator(|r| r["inputs"] = json!(null)),
            Refusal::Controls,
        ),
        (
            "empty picks",
            operator(|r| r["cardPicks"] = json!({})),
            Refusal::Controls,
        ),
        (
            "null picks",
            operator(|r| r["cardPicks"] = json!(null)),
            Refusal::Controls,
        ),
        (
            "a null digest",
            operator(|r| r["picksDigest"] = json!(null)),
            Refusal::Controls,
        ),
        (
            "another default",
            operator(|r| r["default"] = json!("allow")),
            Refusal::Controls,
        ),
        (
            "no default",
            operator(|r| {
                r.as_object_mut().unwrap().remove("default");
            }),
            Refusal::Controls,
        ),
        (
            "another expiry rule",
            operator(|r| r["onExpiry"] = json!("allow")),
            Refusal::Controls,
        ),
        (
            "a no-answer line that isn't text",
            operator(|r| r["noAnswer"] = json!(3)),
            Refusal::Controls,
        ),
        (
            "a presence flag that isn't true or false",
            operator(|r| r["requirePresence"] = json!("yes")),
            Refusal::Controls,
        ),
    ];
    for (why, card, refusal) in &cases {
        for route in ROUTES {
            assert_eq!(
                allow_eligibility(card, route).err(),
                Some(*refusal),
                "{why}"
            );
        }
        assert!(
            AnswerRequest::new(card, "decline", Vec::new()).is_ok(),
            "{why}: Decline stays"
        );
        assert!(
            AnswerRequest::new(card, "allow", Vec::new()).is_err(),
            "{why}"
        );
    }
    // A paired computer can't take the person's check from this app; this
    // computer's Approvals runs it after the answer.
    let presence = operator(|r| r["requirePresence"] = json!(true));
    assert_eq!(
        allow_eligibility(&presence, Route::Paired).err(),
        Some(Refusal::Presence)
    );
    assert!(allow_eligibility(&presence, Route::Local).is_ok());
    // An unknown scope reads as none for the card, but stays part of the
    // filing; a no-answer line is only words to show.
    let served = card(&record("v4-get.json"));
    for (why, card) in [
        (
            "an unknown scope",
            operator(|r| r["appliesTo"] = json!("next_door")),
        ),
        (
            "a no-answer line",
            operator(|r| r["noAnswer"] = json!("Nothing happens.")),
        ),
        (
            "no presence",
            operator(|r| r["requirePresence"] = json!(false)),
        ),
    ] {
        for route in ROUTES {
            assert!(allow_eligibility(&card, route).is_ok(), "{why}");
        }
        assert_ne!(card.fleet, served.fleet, "{why}: kept in the filing");
    }
}

/// A card takes its Decline only when it has exactly one usable Decline;
/// otherwise it takes no answer at all.
#[test]
fn only_one_usable_decline_answers() {
    let allow = json!({"id": "allow", "label": "Allow", "effect": "grant"});
    let positive = operator(|_| {});
    assert!(super::declines_with(&positive, "decline"));
    assert!(AnswerRequest::new(&positive, "decline", Vec::new()).is_ok());
    for (why, card) in [
        ("no Decline", operator(|r| r["options"] = json!([allow]))),
        (
            "a second Decline with no label",
            operator(
                |r| r["options"] = json!([allow, {"id": "decline", "label": "Decline", "effect": "decline"}, {"id": "decline", "effect": "decline"}]),
            ),
        ),
        (
            "two labelled Declines",
            operator(
                |r| r["options"] = json!([allow, {"id": "decline", "label": "Decline", "effect": "decline"}, {"id": "decline", "label": "No", "effect": "decline"}]),
            ),
        ),
        (
            "a Decline that grants",
            operator(|r| {
                r["options"] =
                    json!([allow, {"id": "decline", "label": "Decline", "effect": "grant"}])
            }),
        ),
        (
            "a Decline that chooses",
            operator(|r| {
                r["options"] =
                    json!([allow, {"id": "decline", "label": "Decline", "effect": "choose"}])
            }),
        ),
        (
            "a Decline with an empty label",
            operator(|r| {
                r["options"] = json!([allow, {"id": "decline", "label": "", "effect": "decline"}])
            }),
        ),
    ] {
        assert!(!super::declines_with(&card, "decline"), "{why}");
        for choice in ["decline", "allow"] {
            assert!(
                AnswerRequest::new(&card, choice, Vec::new()).is_err(),
                "{why}: {choice}"
            );
        }
    }
}

/// Every served fleet card is refused by the vault answer, whatever this
/// computer's authority; by the answer request for anything but its one
/// Decline, durations and grant choices included; and by the kept answers,
/// even when an answer kept for the same id and round exists. Its Decline
/// is built afresh, with both fleet features, whichever builder makes it.
#[test]
fn every_ordinary_allow_path_refuses_a_fleet_card() {
    for name in NAMED.into_iter().chain(UNNAMED) {
        let card = card(&record(name));
        let requests = vec![request_id(&card)];
        for authority in [
            Authority::Unknown,
            Authority::Off,
            Authority::Unreadable,
            Authority::Confirm("00000000000000000000000000000011".into()),
        ] {
            for duration in [Some(Duration::Once), Some(Duration::Session), None] {
                assert!(
                    VaultAnswer::new(
                        &card,
                        "allow",
                        &requests,
                        duration,
                        card.created_at,
                        &authority
                    )
                    .is_err(),
                    "{name}: {authority:?}"
                );
            }
        }
        for choice in [
            "allow",
            "once",
            "session",
            "grant:d0b4e56f96d60d01ee5aa170311ec32d",
        ] {
            assert!(
                AnswerRequest::new(&card, choice, Vec::new()).is_err(),
                "{name}: {choice}"
            );
            assert!(AnswerRequest::picked(&card, choice, &Selections::default()).is_err());
        }
        // An Allow kept for an earlier filing under the same id and round.
        let mut earlier = card.clone();
        earlier.fleet = None;
        earlier.vault = None;
        let kept_allow = Arc::new(AnswerRequest::new(&earlier, "allow", Vec::new()).unwrap());
        let mut kept = AnswerRequests::default();
        kept.keep(&earlier, kept_allow.clone()).unwrap();
        assert!(
            kept.get(&earlier, "allow").is_some(),
            "the control keeps it"
        );
        assert!(kept.get(&card, "allow").is_none(), "{name}");
        assert!(
            kept.picked(&card, "allow", &Selections::default())
                .is_none()
        );
        assert!(kept.keep(&card, kept_allow).is_err(), "{name}");
        // A fresh Decline carries both fleet features, from the ordinary
        // builder and the fleet route's alike.
        let ordinary = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
        let fleet = super::decline::review(&card, super::decline::Feed::Local { epoch: 1 }, 0)
            .unwrap()
            .hand_off();
        for body in [ordinary.body(), fleet.request().body()] {
            let sent: Value = serde_json::from_slice(body).unwrap();
            assert_eq!(
                sent,
                json!({"method": "consent.answer", "params": {
                    "choiceId": "decline",
                    "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                    "elicitationId": card.id,
                }}),
                "{name}"
            );
        }
    }
}

/// The request id of a readable fleet card's one statement.
fn request_id(card: &Card) -> String {
    match &card.vault {
        Some(Ok(crate::wire::vault_cards::VaultCard::FleetSecretUse(fleet))) => {
            fleet.item.request_id.clone()
        }
        _ => panic!("{}: not a readable fleet card", card.id),
    }
}
