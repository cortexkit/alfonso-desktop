//! An Approve whose press set this computer's approvals up first: it signs
//! only the card that was pressed, read again after the registration.

use super::*;
use crate::approval_registration::first_allow::{CHAIN, Carried, FirstAllow, Reviewed as _};
use crate::settings_card_approval::first_allow::{Reviewed, reviewed};

/// This computer with no key registered, as a read that names it said.
fn off(case: &Value) -> Registration {
    let mut rules = holding(key(&case["local_registered_key"]));
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    answer_status(
        &mut rules,
        &json!({"registered": false, "computer": computer}),
    );
    rules
}

/// One press on `card` as it stands, whose set-up then went through.
fn set_up(
    registration: &mut Registration,
    rules: &Rules,
    case: &Value,
    card: &Card,
) -> (Carried<Reviewed>, Instant) {
    let shown = reviewed(&current(card, registration), rules).unwrap();
    let press = FirstAllow::new(registration.prepare_local_setup().unwrap(), shown).unwrap();
    let (mut gate, at) = pressed(press.operation());
    let (action, carried) = registration
        .start_first_allow(press, &mut gate, at)
        .unwrap();
    let LocalAction::Register(ticket, _) = action else {
        panic!("the key is in the store, so it is registered at once");
    };
    let sample = &case["local_registered_key"];
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    let said = serde_json::to_vec(&status_of(sample, Some(&computer))).unwrap();
    let receipt = crate::wire::paired_approval::local::decode_local_register(&said).unwrap();
    let Some(LocalAction::Status(read, _)) =
        registration.local_register_finished(&ticket, Ok(receipt), at)
    else {
        panic!("one read follows the registration");
    };
    registration.local_status_finished(&read, decode_local_status(&said).map_err(Into::into));
    (carried, at)
}

#[test]
fn the_pressed_card_goes_on_into_the_ordinary_signature() {
    let case = case("local_p256_sec1_approve");
    let card = read(&card_of(&case));
    let mut registration = off(&case);
    let mut rules = Rules::default();
    let (carried, at) = set_up(&mut registration, &rules, &case, &card);
    let current = current(&card, &registration);
    let job = rules.start_carried(&current, carried, &card, at).unwrap();
    assert_eq!(rules.under_way(&card.id), Some(RoundState::Checking));
    assert_eq!(
        job.prepared.statement.as_bytes(),
        bytes(&case["answer"]["statement"]),
        "the statement of an ordinary press"
    );
    let signer = Recorded(Ok(bytes(&case["answer"]["signature_b64url"])));
    let request = rules.signed(&current, job.run(&signer)).unwrap();
    assert_eq!(params(&request)["choiceId"], "approve");
}

#[test]
fn the_press_names_the_card_its_round_the_answer_and_the_plan() {
    let case = case("local_p256_sec1_approve");
    let card = read(&card_of(&case));
    let registration = off(&case);
    let operation = reviewed(&current(&card, &registration), &Rules::default())
        .unwrap()
        .operation();
    assert_eq!(operation.kind, "settings_card.approve");
    assert_eq!(operation.target, card.id);
    let digest = case["card"]["plan_digest"].as_str().unwrap();
    assert_eq!(
        operation.choice,
        format!("7:approve{}:{digest}1:0", digest.len())
    );
}

/// The card held now or the one read again differs from the pressed one, or
/// the press is too old: nothing is signed and the round stays free.
#[test]
fn another_card_or_a_press_too_long_ago_signs_nothing() {
    let case = case("local_p256_sec1_approve");
    let raw = card_of(&case);
    let card = read(&raw);
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut other = raw.clone();
        change(&mut other);
        read(&other)
    };
    let round = changed(&|card| card["round"] = json!(1));
    let words = changed(&|card| card["title"] = json!("Another title"));
    let later = changed(&|card| {
        card["expiresAtMs"] = json!(card["expiresAtMs"].as_i64().unwrap() + 1);
    });
    for (what, held, fresh, late) in [
        ("another round", &round, &round, false),
        ("other words", &words, &words, false),
        ("another end", &later, &later, false),
        ("changed on the list only", &card, &words, false),
        ("changed here only", &words, &card, false),
        ("too long ago", &card, &card, true),
    ] {
        let mut registration = off(&case);
        let mut rules = Rules::default();
        let (carried, at) = set_up(&mut registration, &rules, &case, &card);
        let at = if late {
            at + CHAIN + std::time::Duration::from_millis(1)
        } else {
            at
        };
        let current = current(held, &registration);
        assert_eq!(
            rules.start_carried(&current, carried, fresh, at).err(),
            Some(Refusal::Changed),
            "{what}"
        );
        assert_eq!(rules.under_way(&card.id), None, "{what}");
        assert!(rules.review(&current).is_ok(), "{what}: Approve again");
    }
}

/// The time at which Approvals says it built a reply is no part of the
/// card, so a later read of the same card still is the same card.
#[test]
fn the_time_a_reply_was_built_is_no_change_of_the_card() {
    let case = case("local_p256_sec1_approve");
    let mut served = card_of(&case);
    served["servedAtMs"] = json!(NOW);
    let pressed_on = read(&served);
    served["servedAtMs"] = json!(NOW + 4_000);
    let again = read(&served);
    let mut registration = off(&case);
    let mut rules = Rules::default();
    let (carried, at) = set_up(&mut registration, &rules, &case, &pressed_on);
    let current = current(&pressed_on, &registration);
    assert!(rules.start_carried(&current, carried, &again, at).is_ok());
}

#[test]
fn a_card_answered_expired_or_gone_meanwhile_signs_nothing() {
    let case = case("local_p256_sec1_approve");
    let raw = card_of(&case);
    let card = read(&raw);
    let mut answered = raw.clone();
    answered["state"] = json!("answered");
    let answered = read(&answered);
    for what in ["answered", "gone", "expired"] {
        let mut registration = off(&case);
        let mut rules = Rules::default();
        let (carried, at) = set_up(&mut registration, &rules, &case, &card);
        let mut current = current(&card, &registration);
        match what {
            "answered" => current.card = Some(&answered),
            "gone" => current.card = None,
            _ => current.now_ms = card.expires_at.unwrap(),
        }
        assert_eq!(
            rules.start_carried(&current, carried, &card, at).err(),
            Some(Refusal::NotPending),
            "{what}"
        );
    }
}

/// A key that replaced the pressed one, or a lost connection, can't sign for
/// that press even if this computer is ready to approve again.
#[test]
fn only_the_key_the_press_registered_signs() {
    let case = case("local_p256_sec1_approve");
    let card = read(&card_of(&case));
    let mut registration = off(&case);
    let mut rules = Rules::default();
    let (carried, at) = set_up(&mut registration, &rules, &case, &card);
    registration.observe_local_target(None);
    registration.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    registration.observe_local_check(true);
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    let status = status_of(&case["local_registered_key"], Some(&computer));
    answer_status(&mut registration, &status);
    let current = current(&card, &registration);
    assert!(rules.review(&current).is_ok(), "ready for a new press");
    assert_eq!(
        rules.start_carried(&current, carried, &card, at).err(),
        Some(Refusal::Changed)
    );
}
