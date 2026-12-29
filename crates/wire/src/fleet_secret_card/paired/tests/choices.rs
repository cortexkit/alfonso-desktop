//! The short durations of a permission card that offers a choice of records,
//! on a paired computer's list, against the answers Approvals recorded.

use super::*;
use crate::fleet_secret_card::decline::{self, Feed};
use crate::grant_review::choices_tests::{recorded, suite};
use crate::wire::consent::{AnswerRequest, answer_refusal_words};

/// The computer the recorded card holds on, and when it was filed there.
const THERE: &str = "10000000000000000000000000000000";
const FILED: i64 = 1_800_000_000_000;
/// What the recording signs as the paired Desktop with.
const DESKTOP_KEY: u8 = 9;

fn case() -> Case {
    Case::on(&recorded(), THERE, DESKTOP_KEY, FILED)
}

fn answer(choice: &str) -> Value {
    let mut suite = suite();
    let mut answers = suite["answers"].as_array_mut().unwrap().iter_mut();
    let found = answers.find(|one| one["route"] == "paired-desktop" && one["choice"] == choice);
    found.unwrap()["answer"].take()
}

/// One press for `duration`, signed: the operation the gate was told, what
/// goes over the link and what a record of it must show.
fn pressed(case: &Case, duration: Duration) -> (Operation, Value, Sent) {
    let facts = Facts {
        duration,
        ..case.facts()
    };
    let drawn = review(&case.card, &facts, case.now).unwrap();
    let (mut gate, now) = window_gate();
    let mut told = None;
    let issued = drawn
        .clone()
        .activate(Some(&drawn), true, case.now, |op| {
            told = Some(op.clone());
            gate.press(op, Press::Direct, now).is_ok()
        })
        .unwrap();
    let signature = sign(&case.signer, issued.bytes_to_sign());
    let signed = issued.verify(Some(&drawn), &signature, case.now).unwrap();
    let (op, params, sent) = signed.handoff(Some(&drawn), &case.live, case.now).unwrap();
    assert_eq!(op, Op::ConsentAnswer);
    (told.unwrap(), params, sent)
}

#[test]
fn the_other_choices_on_a_card_with_a_new_hour_keep_their_own_duration() {
    let source = parse(fixture!("grant-hour-v1/key-card.json"));
    let alternatives = parse(fixture!("grant-hour-v1/key-card-other-choices.json"));
    let record = &source["paired-desktop"]["get"]["reply"]["result"];
    let at = record["servedAtMs"].as_i64().unwrap();
    // The device was registered when the card was filed, not five minutes
    // later when the person chose a duration.
    let mut case = Case::on(record, F, 7, record["createdAtMs"].as_i64().unwrap());
    case.now = at;
    for (duration, choice) in [(Duration::Once, "once"), (Duration::Session, "session")] {
        let (_, params, _) = pressed(&case, duration);
        let mut expected = alternatives["paired-desktop"][choice]["answer"]["params"].clone();
        // Desktop sends the low-S representation of the recorded signature.
        let bytes = BASE64
            .decode(expected["signature_b64url"].as_str().unwrap())
            .unwrap();
        let signature = Signature::from_der(&bytes).unwrap();
        let der = signature.normalize_s().unwrap_or(signature).to_der();
        expected["signature_b64url"] = json!(BASE64.encode(der.as_bytes()));
        assert_eq!(params, expected, "{choice}");
    }
    let feed = Feed::Paired {
        computer: F.into(),
        binding: Some(LINK),
        pairing: None,
    };
    let handoff = decline::review(&case.card, feed, 1).unwrap().hand_off();
    let body: Value = serde_json::from_slice(handoff.request().body()).unwrap();
    assert_eq!(
        body["params"],
        alternatives["paired-desktop"]["decline"]["answer"]["params"]
    );
    let facts = Facts {
        duration: Duration::Hour,
        ..case.facts()
    };
    assert_eq!(
        review(&case.card, &facts, at).err(),
        Some(Refusal::Duration)
    );
}

/// Both short durations send the recorded answer, byte for byte, signature
/// included, over the vault's one unchanged statement; and the press named the
/// choice, the Fonso, the secret and the statement.
#[test]
fn both_short_durations_give_the_recorded_answer() {
    let _scope = allow_for_tests();
    let case = case();
    let statement = recorded()["grant"]["local_statement_b64url"].clone();
    let statement = BASE64.decode(statement.as_str().unwrap()).unwrap();
    let digest = hex::encode(Sha256::digest(&statement));
    for (duration, choice) in [(Duration::Once, "once"), (Duration::Session, "session")] {
        let (told, params, _) = pressed(&case, duration);
        assert_eq!(params, answer(choice)["params"], "{choice}");
        assert_eq!(told.kind, "fleet_secret_card.allow");
        for part in [
            format!("{}:{choice}", choice.len()),
            "7:agent-A".into(),
            "12:github-token".into(),
            format!("64:{digest}"),
        ] {
            assert!(told.choice.contains(&part), "{choice}: {told:?}");
        }
    }
}

/// The two longer durations have no statement to answer with: they are never
/// this answer.
#[test]
fn a_record_is_never_answered_by_an_envelope() {
    let _scope = allow_for_tests();
    let case = case();
    for duration in [Duration::Hour, Duration::Permanent] {
        let facts = Facts {
            duration,
            ..case.facts()
        };
        assert_eq!(
            review(&case.card, &facts, FILED).err(),
            Some(Refusal::Duration)
        );
    }
}

/// The recorded receipt settles the answer when it names this desktop. The
/// record doesn't carry what was signed, so one that was there before proves
/// nothing, and nor does another choice's.
#[test]
fn the_recorded_receipt_settles_only_a_fresh_answer_of_this_very_choice() {
    let _scope = allow_for_tests();
    let case = case();
    let (_, _, sent) = pressed(&case, Duration::Once);
    let device = case.rules.pairing_identity(THERE).unwrap();
    let mut reply = answer("once")["reply"].take();
    let returned = |reply: &Value| sent.returned(&Ok(serde_json::to_vec(reply).unwrap()));
    assert_eq!(returned(&reply), Allowed::Unproven, "another device's");
    reply["result"]["elicitation"]["answeredDevice"] = json!(device.device_fingerprint());
    assert_eq!(returned(&reply), Allowed::Taken);
    let mut other = reply.clone();
    other["result"]["elicitation"]["answeredChoiceId"] = json!("session");
    assert_ne!(returned(&other), Allowed::Taken);
    reply["result"]["alreadyAnswered"] = json!(true);
    assert_eq!(returned(&reply), Allowed::Unproven);
}

/// Each recorded refusal of a short choice says why and leaves the card
/// waiting; none is taken for an answer.
#[test]
fn every_recorded_signature_refusal_says_why() {
    let _scope = allow_for_tests();
    let case = case();
    let (_, params, sent) = pressed(&case, Duration::Once);
    let mut checked = 0;
    for refused in suite()["signature_refusals"].as_array().unwrap() {
        let exchange = &refused["exchange"];
        assert_ne!(exchange["params"], params, "{}", refused["case"]);
        assert_eq!(
            sent.returned(&Ok(serde_json::to_vec(&exchange["reply"]).unwrap())),
            Allowed::Invalid(answer_refusal_words("elicitation_invalid_answer", None)),
            "{}",
            refused["case"]
        );
        checked += 1;
    }
    assert_eq!(checked, 18);
}

/// Decline is the recorded one on either list, with no signature, and also on
/// a card that can't be read.
#[test]
fn decline_is_the_recorded_answer_wherever_the_card_is_listed() {
    let expected = answer("decline")["params"].take();
    let sent = |request: &AnswerRequest| -> Value {
        let body: Value = serde_json::from_slice(request.body()).unwrap();
        body["params"].clone()
    };
    let card = crate::fleet_secret_card::samples::card(&recorded());
    for feed in [
        Feed::Local { epoch: 3 },
        Feed::Paired {
            computer: THERE.into(),
            binding: Some(LINK),
            pairing: None,
        },
    ] {
        let handoff = decline::review(&card, feed, 1).unwrap().hand_off();
        assert_eq!(sent(handoff.request()), expected);
    }
    let ordinary = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
    assert_eq!(sent(&ordinary), expected);
    assert!(AnswerRequest::new(&card, "allow", Vec::new()).is_err());
}
