//! A card that offers a choice of records: the record picked is reviewed,
//! confirmed and signed alone, and the answer is the one Approvals recorded.

use super::signing_tests::{TestSigner, canonical, der};
use super::*;
use crate::grant_review::choices_tests::{HOUR_ID, LASTING_ID, WORKERS_ID, recorded, suite};
use crate::wire::app_confirm::approve_bot_permissions;
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

/// A second after the recorded card was filed.
const AT: i64 = 1_800_000_001_000;

const PICKS: [(&str, &str); 3] = [
    ("hour", HOUR_ID),
    ("lasting", LASTING_ID),
    ("lasting-workers", WORKERS_ID),
];

/// The recorded card, listed, with the key registered that the recorded
/// device signs with.
fn listed(key: u8) -> (Fixture, SigningKey) {
    let mut fixture = Fixture::new(0, false);
    let record = recorded();
    fixture.id = record["elicitationId"].as_str().unwrap().into();
    fixture.list_record(record);
    let signer = SigningKey::from_slice(&[key; 32]).unwrap();
    let public = signer.verifying_key().to_encoded_point(false);
    let public = ApprovalPublicKey::P256(public.as_bytes().try_into().unwrap());
    fixture.register_key(ApprovalKey::from_public(public).unwrap());
    (fixture, signer)
}

fn answer_of<'a>(suite: &'a Value, route: &str, choice: &str) -> &'a Value {
    let mut answers = suite["answers"].as_array().unwrap().iter();
    let found = answers.find(|one| one["route"] == route && one["choice"] == choice);
    &found.unwrap()["answer"]
}

fn picked(rules: &mut Rules, current: &Current<'_, Utc>, id: &str, pick: &str) -> Opening {
    rules.open_picked(current, OWNER, id, Some(pick)).unwrap()
}

/// Each longer choice on either kind of computer gives the recorded answer,
/// byte for byte: the choice's own ID and exactly the one signature of its
/// record, by one signing after one question.
#[test]
fn every_record_picked_gives_the_recorded_answer_on_both_routes() {
    let suite = suite();
    for (route, key) in [("paired-desktop", 9), ("local-desktop", 8)] {
        for (choice, pick) in PICKS {
            let (fixture, signer) = listed(key);
            let current = fixture.at(AT, &Utc);
            let mut rules = Rules::default();
            let opening = picked(&mut rules, &current, &fixture.id, pick);
            let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
            let (mut gate, now) = pressed(OWNER, &intent);
            let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
                panic!("a record is signed");
            };
            let asked = std::cell::Cell::new(0);
            let result = job.run(&TestSigner(|input: SigningInput<'_>| {
                asked.set(asked.get() + 1);
                let signature: Signature = signer.sign(input.text());
                Ok(der(signature))
            }));
            assert_eq!(asked.get(), 1);
            let request = rules.signing_finished(&current, result).unwrap();
            assert_eq!(
                String::from_utf8(canonical(request.params())).unwrap(),
                String::from_utf8(canonical(&answer_of(&suite, route, choice)["params"])).unwrap(),
                "{choice} on {route}"
            );
        }
    }
}

/// The press names the card, the choice, the Fonso, the secret and the very
/// record to the input gate, and the question put to the person is about that
/// record.
#[test]
fn a_press_names_the_choice_the_secret_the_fonso_and_the_record() {
    let (fixture, _) = listed(9);
    let current = fixture.at(AT, &Utc);
    let mut named = Vec::new();
    for (choice, pick) in PICKS {
        let mut rules = Rules::default();
        let opening = picked(&mut rules, &current, &fixture.id, pick);
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        let said = &intent.operation().choice;
        for part in ["4:el_1", "7:agent-A", "12:github-token"] {
            assert!(said.contains(part), "{choice}: {said}");
        }
        assert!(said.contains(&format!("38:grant:{pick}")), "{said}");
        named.push(said.clone());
        let facts = intent.confirmation().unwrap();
        assert_eq!(facts.row_count(), 1);
        let _ = approve_bot_permissions(facts);
    }
    named.dedup();
    assert_eq!(named.len(), 3, "each names its own record");
}

/// Without a pick there is nothing to answer, a pick the card doesn't have is
/// none, and another pick ends what was pressed under the first. The card's
/// Decline is never this one.
#[test]
fn only_the_record_picked_last_can_be_answered() {
    let (fixture, signer) = listed(9);
    let current = fixture.at(AT, &Utc);
    let mut rules = Rules::default();
    assert!(rules.open(&current, OWNER, &fixture.id).is_err());
    for unknown in ["", "once", "17171717171717171717171717171717"] {
        assert!(
            rules
                .open_picked(&current, OWNER, &fixture.id, Some(unknown))
                .is_err()
        );
    }
    let opening = picked(&mut rules, &current, &fixture.id, HOUR_ID);
    assert!(
        rules
            .prepare(&current, &opening, Decision::Decline)
            .is_err()
    );
    let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
        panic!("a record is signed");
    };
    let result = job.run(&TestSigner(|input: SigningInput<'_>| {
        let signature: Signature = signer.sign(input.text());
        Ok(der(signature))
    }));
    let _other = picked(&mut rules, &current, &fixture.id, LASTING_ID);
    assert!(rules.signing_finished(&current, result).is_err());
}

/// A card that changed while the person was asked is answered by nothing.
#[test]
fn a_card_that_changed_meanwhile_takes_no_answer() {
    let (mut fixture, signer) = listed(9);
    let mut rules = Rules::default();
    let id = fixture.id.clone();
    let (opening, result) = {
        let current = fixture.at(AT, &Utc);
        let opening = picked(&mut rules, &current, &id, HOUR_ID);
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
            panic!("a record is signed");
        };
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            let signature: Signature = signer.sign(input.text());
            Ok(der(signature))
        }));
        (opening, result)
    };
    let mut changed = recorded();
    changed["expiresAtMs"] = json!(1_800_000_200_000_i64);
    fixture.list_record(changed);
    let current = fixture.at(AT, &Utc);
    assert!(rules.signing_finished(&current, result).is_err());
    assert!(!rules.holds(&opening));
}

/// None of the answers the service refuses from a paired device is one this
/// app makes there.
#[test]
fn no_recorded_signature_refusal_is_an_answer_this_app_makes() {
    let suite = suite();
    let made: Vec<_> = suite["answers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|one| one["route"] != "local-desktop")
        .map(|one| canonical(&one["answer"]["params"]))
        .collect();
    assert_eq!(made.len(), 12);
    let refusals = suite["signature_refusals"].as_array().unwrap();
    assert_eq!(refusals.len(), 18);
    for refused in refusals {
        let exchange = &refused["exchange"];
        assert_eq!(
            exchange["reply"]["error"]["code"],
            "elicitation_invalid_answer"
        );
        let params = canonical(&exchange["params"]);
        assert!(!made.contains(&params), "{}", refused["case"]);
    }
}
