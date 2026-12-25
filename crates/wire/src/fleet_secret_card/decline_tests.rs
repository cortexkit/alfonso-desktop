use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::decline::{self, Declined, Feed, Handoff, Pairing};
use super::paired::{AttemptKey, Attempts};
use super::samples::{V19, card, record, recording};
use super::{MOST_SAFE, Route};
use crate::wire::consent::{self, AnswerRequest, Card};

/// The device the recorded paired Desktop's answers were made under.
const RECORDED_DEVICE: &str = "55555555555555555555555555555555";
/// This desktop's device on the pairing in these tests: not the recorded one.
const DEVICE: &str = "e802086ad6a1e16b78352ad7296d2aab";
/// The paired phone's device in the recordings.
const PHONE: &str = "11111111111111111111111111111111";
/// The fingerprint serving the paired computer's list.
const COMPUTER: &str = "vm-fingerprint";

const BOTH: [&str; 2] = ["secret-use-approval", "secret-use-envelope"];

fn local() -> Feed {
    Feed::Local { epoch: 4 }
}

/// The paired computer's list, with this desktop answering there as
/// `device` when the pairing is known.
fn paired(device: Option<&str>) -> Feed {
    Feed::Paired {
        computer: COMPUTER.into(),
        binding: Some(1),
        pairing: device.map(|device| Pairing {
            id: "pairing-1".into(),
            device: device.into(),
            incarnation: 1,
        }),
    }
}

/// The record a v1.9 local list served second: the card the recorded
/// local Declines answer.
fn declined_here(list: &str) -> Value {
    recording(V19, list)["reply"]["result"]["records"][1].clone()
}

fn handoff(card: &Card, feed: Feed) -> Handoff {
    decline::review(card, feed, 0)
        .unwrap_or_else(|| panic!("{}: no Decline", card.id))
        .hand_off()
}

fn sent(request: &AnswerRequest) -> Value {
    serde_json::from_slice(request.body()).unwrap()
}

fn reply(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

fn module(code: &str, detail: Option<Value>) -> CallError {
    let mut refusal = subc_protocol::ErrorBody::new(code, "refused");
    refusal.detail = detail;
    CallError::Module(refusal)
}

/// A legacy secret-use card, served under `id`.
fn legacy(id: &str) -> Value {
    let mut record =
        recording("desktop-dev-cards-v1", "secret-use-list.json")["reply"]["result"]["records"][0]
            .clone();
    record["elicitationId"] = json!(id);
    record
}

#[test]
fn a_fleet_decline_sends_the_recorded_two_feature_answer_on_either_route() {
    for (list, answer) in [
        (
            "local-desktop-v4-list.json",
            "local-desktop-v4-decline.json",
        ),
        (
            "local-desktop-local-v2-list.json",
            "local-desktop-local-v2-decline.json",
        ),
    ] {
        let card = card(&declined_here(list));
        let frame = recording(V19, answer);
        let built = crate::wire::vault_answer::envelopes_built();
        let sent = sent(handoff(&card, local()).request());
        assert_eq!(
            sent,
            json!({"method": frame["method"], "params": frame["params"]}),
            "{answer}"
        );
        assert_eq!(sent["params"]["clientFeatures"], json!(BOTH));
        assert_eq!(
            crate::wire::vault_answer::envelopes_built(),
            built,
            "{answer}: an envelope was built"
        );
    }
    let frame = recording(V19, "paired-desktop-v4-decline.json")["answer"].clone();
    let filed_there = card(&record("v4-get.json"));
    for device in [None, Some(DEVICE)] {
        assert_eq!(
            sent(handoff(&filed_there, paired(device)).request()),
            json!({"method": frame["method"], "params": frame["params"]}),
            "{device:?}"
        );
    }
    // A card naming no Fonso, and a marked card that can't be read, decline
    // the same way.
    let mut unreadable = record("v4-get.json");
    unreadable["secretUse"]["computer"]
        .as_object_mut()
        .unwrap()
        .remove("clash");
    for record in [record("null-agent-v4-get.json"), unreadable] {
        let card = card(&record);
        assert!(card.fleet.is_some(), "{}", card.id);
        for feed in [local(), paired(None)] {
            assert_eq!(
                sent(handoff(&card, feed).request())["params"],
                json!({"choiceId": "decline", "clientFeatures": BOTH, "elicitationId": card.id}),
            );
        }
    }
}

/// A card that isn't marked, even one whose statement can't be decoded at
/// all, declines as before, with the one feature.
#[test]
fn an_unmarked_card_declines_with_the_one_feature() {
    let mut record = legacy("el_3");
    record["secretUse"]["items"][0]["statement_b64url"] = json!("not-a-statement");
    for record in [legacy("el_3"), record] {
        let card = card(&record);
        assert!(card.fleet.is_none(), "{record}");
        assert!(decline::review(&card, local(), 0).is_none());
        let request = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
        assert_eq!(
            sent(&request)["params"],
            json!({"choiceId": "decline", "clientFeatures": ["secret-use-approval"], "elicitationId": "el_3"})
        );
    }
}

#[test]
fn a_decline_needs_the_filings_own_deadline_and_a_clock_before_it() {
    let served = declined_here("local-desktop-v4-list.json");
    for (why, deadline) in [
        ("missing", None),
        ("null", Some(Value::Null)),
        ("text", Some(json!("1700000600000"))),
        ("fraction", Some(json!(1_700_000_600_000.5))),
        ("negative", Some(json!(-1))),
        ("unsafe", Some(json!(MOST_SAFE + 1))),
    ] {
        let mut record = served.clone();
        match deadline {
            None => {
                record.as_object_mut().unwrap().remove("expiresAtMs");
            }
            Some(deadline) => record["expiresAtMs"] = deadline,
        }
        let card = card(&record);
        assert!(card.fleet.is_some(), "{why}: still marked");
        assert!(decline::review(&card, local(), 0).is_none(), "{why}");
        assert!(!super::declines_with(&card, "decline"), "{why}");
        let _on = super::allow_for_tests();
        assert!(!super::offers_allow(&card, Route::Local), "{why}");
    }
    let deadline = served["expiresAtMs"].as_i64().unwrap();
    let review = decline::review(&card(&served), local(), 0).unwrap();
    assert!(review.open_at(deadline - 1));
    assert!(!review.open_at(deadline), "the deadline's own millisecond");
    assert!(!review.open_at(deadline + 1));
    assert!(!review.open_at(-1), "a clock before 1970");
    assert!(!review.open_at(i64::MIN));
}

/// Statements and card disagreeing on the deadline make the card one that
/// can't be read, so Allow is never offered; its Decline follows the card's
/// own deadline whichever comes first.
#[test]
fn a_decline_follows_the_cards_deadline_when_its_statement_names_another() {
    let served = declined_here("local-desktop-v4-list.json");
    let inner = super::samples::statement(&served)["request_expires_at_ms"]
        .as_i64()
        .unwrap();
    assert_eq!(served["expiresAtMs"].as_i64(), Some(inner));
    for outer in [inner + 60_000, inner - 60_000] {
        let mut record = served.clone();
        record["expiresAtMs"] = json!(outer);
        let card = card(&record);
        assert!(
            card.fleet.is_some() && matches!(card.vault, Some(Err(_))),
            "{outer}"
        );
        {
            let _on = super::allow_for_tests();
            assert!(!super::offers_allow(&card, Route::Local), "{outer}");
        }
        let review = decline::review(&card, local(), 0).unwrap();
        assert!(review.open_at(outer - 1), "{outer}");
        assert!(!review.open_at(outer), "{outer}");
        // After the statement's own deadline, before the card's.
        assert_eq!(review.open_at(inner), outer > inner, "{outer}");
    }
}

/// Two reviews of the same card are one only under the same route, link,
/// pairing and list.
#[test]
fn a_review_is_bound_to_where_the_card_was_served() {
    let card = card(&record("v4-get.json"));
    let review = |feed: Feed, list: u64| decline::review(&card, feed, list).unwrap();
    let drawn = review(paired(Some(DEVICE)), 1);
    assert_eq!(drawn, review(paired(Some(DEVICE)), 1));
    let mut relinked = paired(Some(DEVICE));
    if let Feed::Paired { binding, .. } = &mut relinked {
        *binding = Some(2);
    }
    for (why, other) in [
        ("the list changed", review(paired(Some(DEVICE)), 2)),
        ("another link", review(relinked, 1)),
        ("the pairing went", review(paired(None), 1)),
        ("another device", review(paired(Some(PHONE)), 1)),
        ("this computer's list", review(local(), 1)),
    ] {
        assert_ne!(drawn, other, "{why}");
    }
    let mut refreshed = record("v4-get.json");
    refreshed["noAnswer"] = json!("Nothing happens.");
    assert_ne!(
        drawn,
        decline::review(&super::samples::card(&refreshed), paired(Some(DEVICE)), 1).unwrap(),
        "an in-place refresh"
    );
}

/// Each change to a recorded reply that keeps it from proving this very
/// Decline, or proves it of another filing.
fn unproven_by(recorded: &Value, sent: &Handoff, record_at: &str) {
    type Change = fn(&mut Value);
    let changes: [(&str, Change); 14] = [
        ("an answering device", |r| {
            r["answeredDevice"] = json!(PHONE)
        }),
        ("a null device", |r| r["answeredDevice"] = Value::Null),
        ("a null paired answer", |r| {
            r["secretUseAnswer"] = Value::Null
        }),
        ("a signature", |r| r["signature_b64url"] = json!("AQID")),
        ("an envelope", |r| r["envelope_b64url"] = json!("AQID")),
        ("another card", |r| r["elicitationId"] = json!("el_9")),
        ("an explicit round", |r| r["round"] = json!(0)),
        ("still pending", |r| r["state"] = json!("pending")),
        ("another choice", |r| r["answeredChoiceId"] = json!("allow")),
        ("another deadline", |r| r["expiresAtMs"] = json!(1)),
        ("another statement", |r| {
            r["secretUse"]["items"][0]["statement_b64url"] = json!("e30")
        }),
        ("another filer", |r| {
            r["requesterLabel"] = json!("reserved:aft")
        }),
        ("another subject", |r| {
            r["subject"]["agentId"] = json!("agent-B")
        }),
        ("a control", |r| r["appliesTo"] = json!("every_computer")),
    ];
    for (why, change) in changes {
        let mut changed = recorded.clone();
        change(changed.pointer_mut(record_at).unwrap());
        assert_eq!(sent.returned(&reply(&changed)), Declined::Unproven, "{why}");
    }
    let mut no_record = recorded.clone();
    no_record["result"]
        .as_object_mut()
        .unwrap()
        .remove("elicitation");
    let mut beside = recorded.clone();
    beside["error"] = json!({"code": "conflict"});
    let mut inside = recorded.clone();
    inside["result"]["error"] = json!({"code": "conflict"});
    let mut extra = recorded.clone();
    extra["result"]["extra"] = json!(1);
    let mut not_ok = recorded.clone();
    not_ok["result"]["ok"] = json!(false);
    for (why, changed) in [
        ("no record", no_record),
        ("bare ok", json!({"result": {"ok": true}})),
        (
            "already answered, no record",
            json!({"result": {"ok": true, "alreadyAnswered": true}}),
        ),
        ("an error beside it", beside),
        ("an error inside it", inside),
        ("an unknown member", extra),
        ("not taken, no code", not_ok),
        ("a list", json!([recorded["result"]])),
    ] {
        assert_eq!(sent.returned(&reply(&changed)), Declined::Unproven, "{why}");
    }
    for (why, body) in [
        ("unreadable", b"{".to_vec()),
        (
            "a member twice",
            br#"{"result":{"ok":true,"ok":true}}"#.to_vec(),
        ),
    ] {
        assert_eq!(sent.returned(&Ok(body)), Declined::Unproven, "{why}");
    }
    assert_eq!(
        sent.returned(&Err(CallError::OutcomeUnknown("lost reply".into()))),
        Declined::Unproven
    );
    assert_eq!(
        sent.returned(&Err(crate::wire::no_link())),
        Declined::NotSent
    );
    assert_eq!(
        sent.returned(&Err(CallError::NotSent(
            "the last attempt never left".into()
        ))),
        Declined::Unproven,
        "an earlier attempt may have arrived"
    );
}

#[test]
fn only_a_record_of_this_filing_answered_here_confirms_a_local_decline() {
    for (list, answer) in [
        (
            "local-desktop-v4-list.json",
            "local-desktop-v4-decline.json",
        ),
        (
            "local-desktop-local-v2-list.json",
            "local-desktop-local-v2-decline.json",
        ),
    ] {
        let card = card(&declined_here(list));
        let sent = handoff(&card, local());
        let recorded = recording(V19, answer)["reply"].clone();
        assert_eq!(
            sent.returned(&reply(&recorded)),
            Declined::Taken,
            "{answer}"
        );
        assert_eq!(
            sent.returned(&reply(&recorded["result"])),
            Declined::Taken,
            "{answer}: bare"
        );
        let mut again = recorded.clone();
        again["result"]["alreadyAnswered"] = json!(true);
        assert_eq!(sent.returned(&reply(&again)), Declined::Taken, "{answer}");
        unproven_by(&recorded, &sent, "/result/elicitation");
        for (why, surface) in [("none", None), ("another", Some(json!("phone")))] {
            let mut changed = recorded.clone();
            let record = changed["result"]["elicitation"].as_object_mut().unwrap();
            match surface {
                None => {
                    record.remove("answeredSurface");
                }
                Some(surface) => {
                    record.insert("answeredSurface".into(), surface);
                }
            }
            assert_eq!(sent.returned(&reply(&changed)), Declined::Unproven, "{why}");
        }
        // The same receipt never confirms the Decline on a paired route.
        assert_eq!(
            handoff(&card, paired(Some(DEVICE))).returned(&reply(&recorded)),
            Declined::Unproven
        );
    }
}

#[test]
fn only_this_desktops_record_of_this_filing_confirms_a_paired_decline() {
    let card = card(&record("v4-get.json"));
    let recorded = recording(V19, "paired-desktop-v4-decline.json")["answer"]["reply"].clone();
    // The recording is the wire oracle for the device it names.
    assert_eq!(
        handoff(&card, paired(Some(RECORDED_DEVICE))).returned(&reply(&recorded)),
        Declined::Taken
    );
    // This desktop answers as another device: the recorded reply isn't its.
    let ours = handoff(&card, paired(Some(DEVICE)));
    assert_eq!(ours.returned(&reply(&recorded)), Declined::Unproven);
    // Synthetic: the recorded reply naming this desktop's device.
    let mut synthetic = recorded.clone();
    synthetic["result"]["elicitation"]["answeredDevice"] = json!(DEVICE);
    assert_eq!(ours.returned(&reply(&synthetic)), Declined::Taken);
    // Without the pairing when it was handed on, nothing confirms it.
    assert_eq!(
        handoff(&card, paired(None)).returned(&reply(&synthetic)),
        Declined::Unproven
    );
    // A device fingerprint not as Approvals records one confirms nothing.
    let upper = DEVICE.to_uppercase();
    let shouted = handoff(&card, paired(Some(upper.as_str())));
    let mut loud = synthetic.clone();
    loud["result"]["elicitation"]["answeredDevice"] = json!(upper);
    assert_eq!(shouted.returned(&reply(&loud)), Declined::Unproven);
    // The phone's Decline of the same filing is another device's.
    let phone = recording(V19, "paired-phone-v4-decline.json")["answer"]["reply"].clone();
    assert_eq!(
        phone["result"]["elicitation"]["answeredDevice"],
        json!(PHONE)
    );
    assert_eq!(ours.returned(&reply(&phone)), Declined::Unproven);
    // This computer's operator app beside the paired evidence.
    let mut both = synthetic.clone();
    both["result"]["elicitation"]["answeredSurface"] = json!("operator_app");
    assert_eq!(ours.returned(&reply(&both)), Declined::Unproven);
    type Change = fn(&mut Value);
    let answers: [(&str, Change); 9] = [
        ("an Allow", |a| a["decision"] = json!("allow")),
        ("an item allowed", |a| {
            a["items"][0]["decision"] = json!("allow")
        }),
        ("another request", |a| {
            a["items"][0]["request_id"] = json!("01HF7YAT000000000000000009")
        }),
        ("an extra item", |a| {
            let first = a["items"][0].clone();
            a["items"].as_array_mut().unwrap().push(first);
        }),
        ("no item", |a| a["items"] = json!([])),
        ("no items", |a| {
            a.as_object_mut().unwrap().remove("items");
        }),
        ("an envelope", |a| a["envelope_b64url"] = json!("AQID")),
        ("a duration", |a| a["duration"] = json!("once")),
        ("an item's signature", |a| {
            a["items"][0]["signature_b64url"] = json!("AQID")
        }),
    ];
    for (why, change) in answers {
        let mut changed = synthetic.clone();
        change(&mut changed["result"]["elicitation"]["secretUseAnswer"]);
        assert_eq!(ours.returned(&reply(&changed)), Declined::Unproven, "{why}");
    }
    let mut unanswered = synthetic.clone();
    unanswered["result"]["elicitation"]
        .as_object_mut()
        .unwrap()
        .remove("secretUseAnswer");
    assert_eq!(ours.returned(&reply(&unanswered)), Declined::Unproven);
    let mut changed = synthetic.clone();
    changed["result"]["elicitation"]
        .as_object_mut()
        .unwrap()
        .remove("answeredDevice");
    assert_eq!(ours.returned(&reply(&changed)), Declined::Unproven);
    unproven_by(&synthetic, &ours, "/result/elicitation");
}

/// A marked card that can't be read: only a receipt naming its raw items
/// as served confirms its Decline.
#[test]
fn an_unreadable_cards_receipt_must_name_its_raw_items() {
    let mut served = record("v4-get.json");
    served["secretUse"]["computer"]
        .as_object_mut()
        .unwrap()
        .remove("clash");
    let card = card(&served);
    assert!(card.fleet.is_some() && matches!(card.vault, Some(Err(_))));
    let ours = handoff(&card, paired(Some(DEVICE)));
    let mut receipt = recording(V19, "paired-desktop-v4-decline.json")["answer"]["reply"].clone();
    receipt["result"]["elicitation"]["answeredDevice"] = json!(DEVICE);
    receipt["result"]["elicitation"]["secretUse"] = served["secretUse"].clone();
    assert_eq!(ours.returned(&reply(&receipt)), Declined::Taken);
    // The readable card's record is another filing.
    let mut readable = receipt.clone();
    readable["result"]["elicitation"]["secretUse"] = record("v4-get.json")["secretUse"].clone();
    assert_eq!(ours.returned(&reply(&readable)), Declined::Unproven);
    let mut other_item = receipt.clone();
    other_item["result"]["elicitation"]["secretUse"]["items"][0]["statement_b64url"] = json!("e30");
    assert_eq!(ours.returned(&reply(&other_item)), Declined::Unproven);
}

/// A refusal says why, an ending says how the filing ended, and neither
/// claims this Decline was taken; a conflict proves an ending only for a
/// record of this very filing.
#[test]
fn a_refusal_or_an_ending_claims_no_answer() {
    // Served labels swapped: the words come from the validated action.
    let mut served = record("v4-get.json");
    served["options"][0]["label"] = json!("Decline");
    served["options"][1]["label"] = json!("Allow");
    let card = card(&served);
    let ours = handoff(&card, paired(Some(DEVICE)));
    let conflict = |change: fn(&mut Value)| {
        let mut record = served.clone();
        change(&mut record);
        json!({"result": {"ok": false, "code": "conflict", "message": "already", "elicitation": record}})
    };
    type Change = fn(&mut Value);
    let endings: [(Change, String); 4] = [
        (
            |r| {
                r["state"] = json!("answered");
                r["answeredChoiceId"] = json!("allow");
                r["answeredDevice"] = json!(PHONE);
            },
            consent::answered_first(Some("Allow")),
        ),
        (
            |r| {
                r["state"] = json!("answered");
                r["answeredChoiceId"] = json!("decline");
                r["answeredSurface"] = json!("operator_app");
            },
            consent::answered_first(Some("Decline")),
        ),
        (
            |r| r["state"] = json!("expired"),
            consent::EXPIRED_FIRST.into(),
        ),
        (
            |r| r["state"] = json!("withdrawn"),
            consent::WITHDRAWN_FIRST.into(),
        ),
    ];
    for (change, words) in endings {
        let ended = conflict(change);
        assert_eq!(
            ours.returned(&reply(&ended)),
            Declined::Ended(words.clone())
        );
        assert_eq!(
            ours.returned(&reply(&ended["result"])),
            Declined::Ended(words)
        );
    }
    assert_eq!(
        consent::answered_first(Some("Allow")),
        "This approval was already answered with \u{201c}Allow\u{201d}."
    );
    for (why, unproven) in [
        ("still pending", conflict(|r| r["state"] = json!("pending"))),
        (
            "another filing",
            conflict(|r| {
                r["state"] = json!("expired");
                r["expiresAtMs"] = json!(1);
            }),
        ),
        (
            "another card",
            conflict(|r| {
                r["state"] = json!("expired");
                r["elicitationId"] = json!("el_9");
            }),
        ),
        (
            "no record",
            json!({"result": {"ok": false, "code": "conflict"}}),
        ),
        (
            "a refusal with a record",
            json!({"result": {"ok": false, "code": "elicitation_invalid_answer", "elicitation": served}}),
        ),
        (
            "an error claiming an answer",
            json!({"error": {"code": "elicitation_invalid_answer", "detail": {"elicitation": served}}}),
        ),
        (
            "an error beside an answer",
            json!({"error": {"code": "elicitation_invalid_answer"}, "result": {"ok": true}}),
        ),
    ] {
        assert_eq!(
            ours.returned(&reply(&unproven)),
            Declined::Unproven,
            "{why}"
        );
    }
    let refused = consent::answer_refusal_words("elicitation_invalid_answer", None);
    for shape in [
        json!({"error": {"code": "elicitation_invalid_answer", "message": "no"}}),
        json!({"result": {"error": {"code": "elicitation_invalid_answer", "message": "no"}}}),
        json!({"result": {"ok": false, "code": "elicitation_invalid_answer", "message": "no"}}),
    ] {
        assert_eq!(
            ours.returned(&reply(&shape)),
            Declined::Refused(refused.clone()),
            "{shape}"
        );
    }
    assert_eq!(
        ours.returned(&Err(module("elicitation_invalid_answer", None))),
        Declined::Refused(refused)
    );
    assert_eq!(
        ours.returned(&Err(module("elicitation_expired", None))),
        Declined::Ended(consent::EXPIRED_FIRST.into())
    );
    assert_eq!(
        ours.returned(&Err(module("not_found", None))),
        Declined::Ended("This approval is gone.".into())
    );
    for (why, error) in [
        ("a conflict naming no filing", module("conflict", None)),
        (
            "a refusal claiming an answer",
            module("elicitation_invalid_answer", Some(json!({"ok": true}))),
        ),
    ] {
        assert_eq!(ours.returned(&Err(error)), Declined::Unproven, "{why}");
    }
}

/// A Decline pressed while the pairing isn't known holds against every
/// pairing with that computer for the same card and round, and one held
/// under a known pairing holds against one pressed while it isn't known.
/// An explicit zero round and an omitted one are the same first round to
/// hold against, in both directions. Other cards, later rounds and other
/// computers stay free.
#[test]
fn a_paired_decline_without_its_pairing_holds_against_every_pairing() {
    let key = |pairing: Option<&str>| AttemptKey::new(COMPUTER, pairing, "el_1", None);
    // A first Decline with no pairing known.
    let mut held = Attempts::default();
    assert!(held.decline(&key(None)));
    assert!(!held.decline(&key(None)), "a second time");
    for pairing in [None, Some("pairing-1"), Some("pairing-2")] {
        assert!(!held.declines(&key(pairing)), "{pairing:?}");
        let zero = AttemptKey::new(COMPUTER, pairing, "el_1", Some(0));
        assert!(!held.declines(&zero), "{pairing:?} with an explicit zero");
    }
    for other in [
        AttemptKey::new(COMPUTER, None, "el_2", None),
        AttemptKey::new(COMPUTER, None, "el_1", Some(1)),
        AttemptKey::new("another computer", None, "el_1", None),
    ] {
        assert!(held.declines(&other), "{other:?}");
    }
    // Held under an explicit zero, it holds the omitted round too.
    let mut held = Attempts::default();
    assert!(held.decline(&AttemptKey::new(COMPUTER, None, "el_1", Some(0))));
    assert!(!held.declines(&key(Some("pairing-1"))));
    // Letting go stays exact: the round spelled the other way frees none.
    held.undecline(&key(None));
    assert!(!held.declines(&key(None)));
    // A Decline under a known pairing, then that pairing is lost.
    let mut held = Attempts::default();
    assert!(held.decline(&key(Some("pairing-1"))));
    assert!(!held.declines(&key(None)));
    assert!(!held.declines(&key(Some("pairing-1"))));
    // One that never reached the transport frees only itself.
    let mut held = Attempts::default();
    assert!(held.decline(&key(Some("pairing-1"))));
    assert!(held.decline(&AttemptKey::new(COMPUTER, None, "el_2", None)));
    held.undecline(&key(Some("pairing-1")));
    assert!(held.declines(&key(None)));
    assert!(!held.declines(&AttemptKey::new(COMPUTER, Some("pairing-1"), "el_2", None)));
}

/// The key a review holds its Decline under follows the pairing it was made
/// with, and none is a paired key on this computer's list.
#[test]
fn a_reviews_paired_key_names_the_pairing_it_was_made_with() {
    let card = card(&record("v4-get.json"));
    let review = |feed| decline::review(&card, feed, 0).unwrap();
    assert!(review(local()).paired_key().is_none());
    assert_eq!(
        review(paired(Some(DEVICE))).paired_key(),
        Some(AttemptKey::new(COMPUTER, Some("pairing-1"), "el_1", None))
    );
    assert_eq!(
        review(paired(None)).paired_key(),
        Some(AttemptKey::new(COMPUTER, None, "el_1", None))
    );
}
