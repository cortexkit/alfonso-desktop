//! One press on a card with several signed records: one confirmation and one
//! signature for all of them, and one answer, or nothing at all.

use std::cell::{Cell, RefCell};

use super::signing_tests::{TestSigner, canonical, der, software_p256};
use super::*;
use crate::{
    grant_review::{
        ReviewError,
        bundle_tests::{AT, alone, edit, holding, recorded, suite},
    },
    signable::TAKES_LIST,
    wire::{app_confirm::approve_bot_permissions, consent::observation::WatchItem},
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

/// `record` as a computer serves it whose services take a list of signatures.
/// The older recordings of this card don't say so.
fn taking(mut record: Value) -> Value {
    record[TAKES_LIST] = json!(true);
    record
}

/// `record` listed on the paired computer exactly as it is.
fn as_served(record: Value) -> Fixture {
    let mut fixture = Fixture::new(0, false);
    fixture.id = record["elicitationId"].as_str().unwrap().into();
    fixture.list_record(record);
    fixture
}

/// The same on a computer that takes a list of signatures.
fn unregistered(record: Value) -> Fixture {
    as_served(taking(record))
}

/// The same with the key [`signed`] signs with registered there.
fn listed(record: Value) -> Fixture {
    let mut fixture = unregistered(record);
    let _ = software_p256(&mut fixture);
    fixture
}

fn signed(input: &SigningInput<'_>) -> Vec<u8> {
    let key = SigningKey::from_slice(&[42; 32]).unwrap();
    let signature: Signature = key.sign(input.text());
    der(signature)
}

fn b64(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// One card of the recordings of the one-signature answer, by its file's name.
fn sample(card: &str) -> Value {
    let text = match card {
        "two-records" => fixture!("grant-card-batch-v2.1-pretag/two-records.json"),
        "six-records" => fixture!("grant-card-batch-v2.1-pretag/six-records.json"),
        "plugins" => fixture!("grant-card-batch-v2.1-pretag/plugins.json"),
        "most-records" => fixture!("grant-card-batch-v2.1-pretag/most-records.json"),
        "signing-input" => fixture!("grant-card-batch-v2.1-pretag/signing-input.json"),
        "rsa-answer" => fixture!("grant-card-batch-v2.1-pretag/rsa-answer.json"),
        "refusals" => fixture!("grant-card-batch-v2.1-pretag/refusals.json"),
        _ => unreachable!("no recording {card}"),
    };
    serde_json::from_str(text).unwrap()
}

/// The key of the recorded `device`, from its public half.
fn recorded_key(signing: &Value) -> ApprovalKey {
    let public = b64(&signing["public_key_b64url"]);
    let public = match signing["algorithm"].as_str().unwrap() {
        "p256" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
        _ => ApprovalPublicKey::Rsa(&public),
    };
    ApprovalKey::from_public(public).unwrap()
}

/// Every recorded device signs the very text this app makes of the served
/// card, and its recorded signature gives the recorded answer, byte for byte.
#[test]
fn the_recorded_cards_give_the_recorded_text_and_answer_on_every_device() {
    let signing = sample("signing-input");
    let mut checked = 0;
    for (card, at) in [("two-records", AT), ("six-records", NOW)] {
        let book = sample(card);
        for (device, signing) in signing[card].as_object().unwrap() {
            let answer = match device.as_str() {
                "paired-desktop-rsa" => sample("rsa-answer")[device]["answer"].take(),
                _ => book["approve"][device]["answer"].clone(),
            };
            let mut fixture = as_served(book["get"]["reply"].clone());
            fixture.register_key(recorded_key(signing));
            let current = fixture.at(at, &Utc);
            let mut rules = Rules::default();
            let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
            let asked = Cell::new(0);
            let result = keep_at(&mut rules, &current, &opening).run(&TestSigner(
                |input: SigningInput<'_>| {
                    asked.set(asked.get() + 1);
                    assert_eq!(
                        String::from_utf8_lossy(input.text()),
                        String::from_utf8_lossy(&b64(&signing["text_b64url"])),
                        "{card} on {device}"
                    );
                    Ok(b64(&signing["signature_b64url"]))
                },
            ));
            assert_eq!(asked.get(), 1, "one signature for the whole card");
            let request = rules.signing_finished(&current, result).unwrap();
            assert_eq!(canonical(request.params()), canonical(&answer["params"]));
            checked += 1;
        }
        let fixture = as_served(book["get"]["reply"].clone());
        let current = fixture.at(at, &Utc);
        let mut rules = Rules::default();
        let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
        assert_eq!(
            canonical(&declined(&mut rules, &current, &opening)),
            canonical(&book["decline"]["answer"]["params"])
        );
    }
    assert_eq!(checked, 7);
}

/// Service Connections' own card, which asks to keep what two Fonsos may do
/// with plugins. The recordings hold no text to sign for it, but a recorded
/// signature only counts when this app makes the very text it was made over.
#[test]
fn the_recorded_card_to_keep_plugins_takes_the_recorded_answers() {
    let keys = &sample("signing-input")["two-records"];
    let book = sample("plugins");
    let served = |list: &Value| list["reply"]["records"][0].clone();
    let again = &book["filed_again"];
    let known = "an_app_that_knows_the_card";
    let cards = [
        (book["get"]["reply"].clone(), &book["approve"], 0),
        (served(&again["list_pending"]), &again["answer"], 60_000),
    ];
    assert_eq!(
        canonical(&served(&book["list_pending"][known])),
        canonical(&cards[0].0)
    );
    let mut checked = 0;
    for (card, answers, later) in cards {
        let at = card["createdAtMs"].as_i64().unwrap() + 1_000;
        assert_eq!(at, 1_800_000_061_000 + later);
        let answers: Vec<(&str, &Value)> = match answers.get("params") {
            Some(_) => vec![("paired-phone", answers)],
            None => (answers.as_object().unwrap().iter())
                .map(|(device, one)| (device.as_str(), &one["answer"]))
                .collect(),
        };
        for (device, answer) in answers {
            let mut fixture = as_served(card.clone());
            fixture.register_key(recorded_key(&keys[device]));
            let current = fixture.at(at, &Utc);
            let mut rules = Rules::default();
            let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
            let recorded = &answer["params"]["grantListSignature"]["signature_b64url"];
            let result = keep_at(&mut rules, &current, &opening)
                .run(&TestSigner(|_: SigningInput<'_>| Ok(b64(recorded))));
            let request = rules
                .signing_finished(&current, result)
                .unwrap_or_else(|refusal| panic!("{device}: {refusal:?}"));
            assert_eq!(canonical(request.params()), canonical(&answer["params"]));
            checked += 1;
        }
    }
    assert_eq!(checked, 4);
    let fixture = as_served(book["get"]["reply"].clone());
    let current = fixture.at(1_800_000_061_000, &Utc);
    let mut rules = Rules::default();
    let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
    assert_eq!(
        canonical(&declined(&mut rules, &current, &opening)),
        canonical(&book["decline"]["answer"]["params"])
    );
}

/// None of the answers the service refused, nor the older one with a
/// signature for each record, is one this app makes of the same cards.
#[test]
fn no_recorded_refusal_is_an_answer_this_app_makes() {
    let made = |card: &str, device: &str| {
        let book = sample(card);
        canonical(&book["approve"][device]["answer"]["params"]["grantListSignature"])
    };
    let made = [
        made("two-records", "paired-phone"),
        made("six-records", "paired-phone"),
    ];
    let refusals = sample("refusals");
    let mut checked = 0;
    for (case, exchange) in refusals.as_object().unwrap() {
        assert_eq!(exchange["error"]["code"], "elicitation_invalid_answer");
        let params = &exchange["params"];
        let ours = params["choiceId"] == "approve"
            && params.get("grantSignature").is_none()
            && params.get("grantSignatures").is_none()
            && made.contains(&canonical(&params["grantListSignature"]))
            && params["clientFeatures"].as_array().unwrap().len() == 4;
        assert!(!ours, "{case}");
        checked += 1;
    }
    assert!(checked > 10);
}

fn keep(rules: &mut Rules, fixture: &Fixture, opening: &Opening) -> SigningJob {
    keep_at(rules, &fixture.at(AT, &Utc), opening)
}

fn keep_at(rules: &mut Rules, current: &Current<'_, Utc>, opening: &Opening) -> SigningJob {
    let intent = rules.prepare(current, opening, Decision::Allow).unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let Started::Sign(job) = rules.start(current, &mut gate, now, intent).unwrap() else {
        panic!("Keep did not start a signer job");
    };
    job
}

/// One signature is all it takes, also at the most permissions one card has,
/// and it covers them in the order of the recorded answer.
#[test]
fn the_longest_card_to_keep_plugin_permissions_is_signed_once() {
    let book = sample("most-records");
    let served = &book["get"]["reply"];
    let at = served["createdAtMs"].as_i64().unwrap() + 1_000;
    let fixture = listed(served.clone());
    let current = fixture.at(at, &Utc);
    let mut rules = Rules::default();
    let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
    let asked = Cell::new(0);
    let result =
        keep_at(&mut rules, &current, &opening).run(&TestSigner(|input: SigningInput<'_>| {
            asked.set(asked.get() + 1);
            Ok(signed(&input))
        }));
    assert_eq!(asked.get(), 1);
    let request = rules.signing_finished(&current, result).unwrap();
    let digests = |answer: &Value| answer["grantListSignature"]["digests"].clone();
    let ours = digests(request.params());
    assert_eq!(ours.as_array().map(Vec::len), Some(64));
    assert_eq!(ours, digests(&book["answer"]["params"]));
}

fn declined(rules: &mut Rules, current: &Current<'_, Utc>, opening: &Opening) -> Value {
    let intent = rules.prepare(current, opening, Decision::Decline).unwrap();
    assert!(intent.confirmation().is_none());
    let (mut gate, now) = pressed(OWNER, &intent);
    let Started::Ready(request) = rules.start(current, &mut gate, now, intent).unwrap() else {
        panic!("Decline must not create a signing job");
    };
    request.params().clone()
}

fn open(rules: &mut Rules, fixture: &Fixture, window: u64) -> Opening {
    rules
        .open(&fixture.at(AT, &Utc), window, &fixture.id)
        .unwrap()
}

#[test]
fn list_get_and_watch_open_the_same_five_rows_in_filing_order() {
    let suite = suite();
    let approved = &suite["approved"];
    let mut fixture = listed(recorded());
    let keys = |fixture: &Fixture| -> Vec<String> {
        let review = fixture.card().grant_review().expect("the card can be read");
        review.rows().map(|row| row.row_key.clone()).collect()
    };
    let filed: Vec<_> = recorded()["grant"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let key = entry["card"]["rows"][0]["row_key"].as_str();
            key.unwrap().to_owned()
        })
        .collect();
    assert_eq!(filed.len(), 5);

    fixture.observe(ReadKind::List, &approved["list"]["reply"].clone());
    assert_eq!(keys(&fixture), filed, "from the list");
    fixture.observe(
        ReadKind::Get(fixture.id.clone()),
        &approved["get"]["reply"].clone(),
    );
    assert_eq!(keys(&fixture), filed, "from its own read");
    let change = &approved["watch"]["items"][1];
    assert_eq!(change["type"], "changed");
    let card = crate::wire::consent::card_from_bytes(
        &serde_json::to_vec(&json!({"result": change["card"]})).unwrap(),
    )
    .unwrap();
    let route = fixture.routes.paired(COMPUTER).unwrap();
    fixture
        .approvals
        .watch_item(
            &route,
            route.conn().unwrap(),
            WatchItem::Changed(Box::new(card)),
            &fixture.routes,
            &fixture.registration,
        )
        .unwrap();
    assert_eq!(keys(&fixture), filed, "from the watch");
}

/// As many records as a card may hold, in either order: one check that names
/// every computer, one signature, and the digests of all of them, ascending.
#[test]
fn a_full_card_is_asked_for_once_and_signed_once_whatever_the_order() {
    let digests = |turned: bool| {
        let mut record = holding(32);
        if turned {
            record["grant"]["records"].as_array_mut().unwrap().reverse();
        }
        let expected: Vec<_> = {
            let records = record["grant"]["records"].as_array().unwrap();
            let mut digests: Vec<_> = records
                .iter()
                .map(|entry| crate::wire::upload::sha256(&b64(&entry["record_b64url"])))
                .collect();
            digests.sort();
            digests
        };
        assert_eq!(expected.len(), 32);
        let fixture = listed(record);
        let mut rules = Rules::default();
        let opening = open(&mut rules, &fixture, OWNER);
        let asked = RefCell::new(Vec::new());
        let result =
            keep(&mut rules, &fixture, &opening).run(&TestSigner(|input: SigningInput<'_>| {
                asked.borrow_mut().push(input.confirmation().summary());
                Ok(signed(&input))
            }));
        assert_eq!(
            asked.into_inner(),
            ["Keep these permissions? (32 permissions)"]
        );
        let request = rules
            .signing_finished(&fixture.at(AT, &Utc), result)
            .unwrap();
        let params = request.params();
        assert!(params.get("grantSignature").is_none() && params.get("grantSignatures").is_none());
        assert_eq!(params["grantListSignature"]["digests"], json!(expected));
        expected
    };
    assert_eq!(digests(false), digests(true));
}

/// Where the filing computer's services don't take one signature for a list,
/// Allow is not offered and nothing says how to go back to several.
#[test]
fn a_card_whose_computer_does_not_take_a_list_can_only_be_declined() {
    for said in [
        None,
        Some(json!(false)),
        Some(json!("true")),
        Some(json!(1)),
    ] {
        let mut fixture = listed(recorded());
        let mut record = recorded();
        if let Some(said) = said {
            record[TAKES_LIST] = said;
        }
        fixture.list_record(record);
        let current = fixture.at(AT, &Utc);
        let mut rules = Rules::default();
        let opening = open(&mut rules, &fixture, OWNER);
        assert!(rules.prepare(&current, &opening, Decision::Allow).is_err());
        assert!(matches!(
            rules.setup_readiness(&current, &opening),
            SetupReadiness::Unavailable
        ));
        assert!(rules.needs_update(&current, &opening));
        assert_eq!(
            declined(&mut rules, &current, &opening),
            suite()["declined"]["answer"]["params"]
        );
    }
    // One record needs nothing new of the computer.
    let mut fixture = Fixture::new(0, false);
    let record = alone(0);
    fixture.id = record["elicitationId"].as_str().unwrap().into();
    fixture.list_record(record);
    let _ = software_p256(&mut fixture);
    let mut rules = Rules::default();
    let opening = open(&mut rules, &fixture, OWNER);
    let current = fixture.at(AT, &Utc);
    assert!(rules.prepare(&current, &opening, Decision::Allow).is_ok());
    assert!(!rules.needs_update(&current, &opening));
}

/// The same card read again can say that its computer no longer takes a list.
/// It is still the same card, so the review stays open and Decline works, but
/// a press that was under way signs nothing.
#[test]
fn a_computer_that_stops_taking_lists_ends_the_press_but_not_the_review() {
    let mut fixture = listed(recorded());
    let mut rules = Rules::default();
    let opening = open(&mut rules, &fixture, OWNER);
    let job = keep(&mut rules, &fixture, &opening);
    let mut now = recorded();
    now[TAKES_LIST] = json!(false);
    fixture.observe(
        ReadKind::Get(fixture.id.clone()),
        &json!({"result": now.clone()}),
    );
    rules.recheck(&fixture.at(AT, &Utc));
    let result = job.run(&TestSigner(|_: SigningInput<'_>| panic!("asked")));
    let current = fixture.at(AT, &Utc);
    assert_eq!(
        rules.signing_finished(&current, result).err(),
        Some(Refusal::Unavailable)
    );
    assert!(rules.holds(&opening), "still the card that was opened");
    assert!(rules.needs_update(&current, &opening));
    fixture.observe(
        ReadKind::Get(fixture.id.clone()),
        &json!({"result": taking(recorded())}),
    );
    let result = keep(&mut rules, &fixture, &opening)
        .run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
    assert!(
        rules
            .signing_finished(&fixture.at(AT, &Utc), result)
            .is_ok()
    );
}

/// Every one of two to five records changed, left out or doubled once the
/// person has pressed: nothing can be sent.
#[test]
fn a_record_changed_removed_or_doubled_after_the_press_ends_it() {
    for count in 2..=5 {
        for index in 0..count {
            for change in ["changed", "removed", "doubled"] {
                let mut fixture = listed(holding(count));
                let mut rules = Rules::default();
                let opening = open(&mut rules, &fixture, OWNER);
                let job = keep(&mut rules, &fixture, &opening);
                let result = job.run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
                let mut now = holding(count);
                match change {
                    "changed" => edit(&mut now, index, |_, record| {
                        record["deliver_until_ms"] = json!(1_800_000_200_000_i64);
                    }),
                    "removed" => {
                        let records = now["grant"]["records"].as_array_mut().unwrap();
                        records.remove(index);
                    }
                    _ => {
                        let records = now["grant"]["records"].as_array_mut().unwrap();
                        records.push(records[index].clone());
                    }
                }
                fixture.list_record(taking(now));
                assert_eq!(
                    rules.signing_finished(&fixture.at(AT, &Utc), result).err(),
                    Some(Refusal::Unavailable),
                    "record {index} of {count} {change}"
                );
            }
        }
    }
}

#[test]
fn the_one_check_counts_every_row_of_every_record() {
    let mut record = recorded();
    edit(&mut record, 0, |payload, _| {
        let mut second = payload["rows"][0].clone();
        second["subject"]["id"] = json!("zz-second-token");
        payload["rows"].as_array_mut().unwrap().push(second);
    });
    let fixture = listed(record);
    let mut rules = Rules::default();
    let opening = open(&mut rules, &fixture, OWNER);
    let intent = rules
        .prepare(&fixture.at(AT, &Utc), &opening, Decision::Allow)
        .unwrap();
    let facts = intent.confirmation().unwrap();
    assert_eq!(facts.summary(), "Keep these permissions? (6 permissions)");
    assert_eq!((facts.row_count(), facts.signed_things()), (6, 5));
}

#[test]
fn a_cancelled_check_sends_nothing_and_the_next_press_asks_again() {
    let fixture = listed(recorded());
    let mut rules = Rules::default();
    let opening = open(&mut rules, &fixture, OWNER);
    let asked = Cell::new(0);
    for press in 1..=2 {
        let result =
            keep(&mut rules, &fixture, &opening).run(&TestSigner(|_: SigningInput<'_>| {
                asked.set(asked.get() + 1);
                Err(SignError::Cancelled)
            }));
        assert_eq!(asked.get(), press);
        assert_eq!(
            rules.signing_finished(&fixture.at(AT, &Utc), result).err(),
            Some(Refusal::Signing(SignError::Cancelled))
        );
        assert_eq!(
            rules.slot_phase(COMPUTER, &fixture.id),
            Some(SlotPhase::Free)
        );
        assert!(rules.holds(&opening), "the review stays open");
    }
    let result = keep(&mut rules, &fixture, &opening)
        .run(&TestSigner(|input: SigningInput<'_>| Ok(signed(&input))));
    assert!(
        rules
            .signing_finished(&fixture.at(AT, &Utc), result)
            .is_ok()
    );
}

/// Runs the job and lets `change` happen while the check is open. The signer
/// can tell before it signs, and nothing can be sent, even from
/// one that signed all the same.
fn ended_by(change: impl Fn(&mut Rules, &mut Fixture, Opening)) {
    let fixture = RefCell::new(listed(recorded()));
    let rules = RefCell::new(Rules::default());
    let opening = open(&mut rules.borrow_mut(), &fixture.borrow(), OWNER);
    let job = keep(&mut rules.borrow_mut(), &fixture.borrow(), &opening);
    let opening = Cell::new(Some(opening));
    let result = job.run(&TestSigner(|input: SigningInput<'_>| {
        assert!(input.is_reserved());
        let opening = opening.take().unwrap();
        change(&mut rules.borrow_mut(), &mut fixture.borrow_mut(), opening);
        assert!(!input.is_reserved(), "told before it signs");
        Ok(signed(&input))
    }));
    let fixture = fixture.borrow();
    assert_eq!(
        rules
            .borrow_mut()
            .signing_finished(&fixture.at(AT, &Utc), result)
            .err(),
        Some(Refusal::Unavailable)
    );
}

#[test]
fn a_closed_window_a_changed_card_or_key_or_a_passed_deadline_ends_the_check() {
    ended_by(|_, _, opening| drop(opening));
    ended_by(|rules, fixture, opening| {
        let mut record = recorded();
        edit(&mut record, 2, |_, record| {
            record["deliver_until_ms"] = json!(1_800_000_200_000_i64);
        });
        fixture.list_record(taking(record));
        rules.recheck(&fixture.at(AT, &Utc));
        assert!(!rules.holds(&opening));
    });
    ended_by(|rules, fixture, opening| {
        let deadline = fixture.card().expires_at.unwrap();
        assert_eq!(
            rules.next_boundary(&fixture.approvals, AT),
            Some(deadline),
            "the app wakes for the deadline"
        );
        rules.recheck(&fixture.at(deadline, &Utc));
        assert!(!rules.holds(&opening));
    });
    ended_by(|rules, fixture, opening| {
        fixture.registration.observe_keys(missing_keys());
        rules.recheck(&fixture.at(AT, &Utc));
        assert!(rules.holds(&opening), "the card itself didn't change");
        std::mem::forget(opening);
    });
}

/// A job whose press lost its card before it ran asks for nothing.
#[test]
fn a_card_given_back_before_the_check_is_never_asked_for() {
    let fixture = listed(recorded());
    let mut rules = Rules::default();
    let opening = open(&mut rules, &fixture, OWNER);
    let job = keep(&mut rules, &fixture, &opening);
    drop(opening);
    let result = job.run(&TestSigner(|_: SigningInput<'_>| panic!("asked")));
    assert_eq!(
        rules.signing_finished(&fixture.at(AT, &Utc), result).err(),
        Some(Refusal::Unavailable)
    );
}

#[test]
fn a_signature_over_anything_but_the_whole_list_is_refused() {
    let fixture = listed(recorded());
    let alternate = SigningKey::from_slice(&[43; 32]).unwrap();
    for (made, refusal) in [
        ("another key", Refusal::UnverifiedSignature),
        ("one digest left out", Refusal::UnverifiedSignature),
        ("nothing", Refusal::UnverifiedSignature),
        ("a failure", Refusal::Signing(SignError::Failed)),
    ] {
        let mut rules = Rules::default();
        let opening = open(&mut rules, &fixture, OWNER);
        let result =
            keep(&mut rules, &fixture, &opening).run(&TestSigner(|input: SigningInput<'_>| {
                match made {
                    "another key" => {
                        let signature: Signature = alternate.sign(input.text());
                        Ok(der(signature))
                    }
                    "one digest left out" => {
                        let mut list: Value = serde_json::from_slice(input.text()).unwrap();
                        list["digests"].as_array_mut().unwrap().pop();
                        let key = SigningKey::from_slice(&[42; 32]).unwrap();
                        let signature: Signature = key.sign(&canonical(&list));
                        Ok(der(signature))
                    }
                    "nothing" => Ok(Vec::new()),
                    _ => Err(SignError::Failed),
                }
            }));
        assert_eq!(
            rules.signing_finished(&fixture.at(AT, &Utc), result).err(),
            Some(refusal),
            "{made}"
        );
        assert_eq!(
            rules.slot_phase(COMPUTER, &fixture.id),
            Some(SlotPhase::Free)
        );
    }
}

#[test]
fn a_second_window_finds_the_slot_taken() {
    let fixture = listed(recorded());
    let mut rules = Rules::default();
    let first = open(&mut rules, &fixture, OWNER);
    let second = open(&mut rules, &fixture, OWNER + 1);
    let current = fixture.at(AT, &Utc);
    let late = rules.prepare(&current, &second, Decision::Allow).unwrap();
    let job = keep(&mut rules, &fixture, &first);
    let (mut gate, now) = pressed(OWNER + 1, &late);
    assert_eq!(
        rules.start(&current, &mut gate, now, late).err(),
        Some(Refusal::Busy)
    );
    drop(job);
    assert_eq!(
        rules.slot_phase(COMPUTER, &fixture.id),
        Some(SlotPhase::Free)
    );
}

#[test]
fn decline_carries_no_signature_and_works_on_a_card_that_cannot_be_reviewed() {
    let mut over = recorded();
    over["expiresAtMs"] = json!(1_800_000_100_001_i64);
    for (record, reviewed) in [(recorded(), true), (over, false)] {
        let fixture = listed(record.clone());
        assert_eq!(
            crate::grant_review::GrantReview::decode(&record).err(),
            (!reviewed).then_some(ReviewError::Bundle)
        );
        let mut rules = Rules::default();
        let opening = open(&mut rules, &fixture, OWNER);
        let current = fixture.at(AT, &Utc);
        assert_eq!(
            rules.prepare(&current, &opening, Decision::Allow).is_ok(),
            reviewed
        );
        assert_eq!(
            declined(&mut rules, &current, &opening),
            suite()["declined"]["answer"]["params"],
            "as recorded"
        );
    }
}

/// The recorded signature of each record of the five, which its own card
/// takes: a card with one record is signed and answered as it always was.
fn recorded_signatures() -> Vec<Vec<u8>> {
    let suite = suite();
    let signatures = suite["approved_rsa_2048"]["approve"]["params"]["grantSignatures"]
        .as_array()
        .unwrap();
    let recorded = recorded();
    let records = recorded["grant"]["records"].as_array().unwrap();
    records
        .iter()
        .map(|entry| {
            let id = &entry["card"]["expert"]["grant_id"];
            let found = signatures.iter().find(|one| one["grant_id"] == *id);
            b64(&found.unwrap()["signature_b64url"])
        })
        .collect()
}

#[test]
fn one_record_that_keeps_a_permission_takes_one_check_and_one_signature() {
    let signatures = recorded_signatures();
    for (index, signature) in signatures.iter().enumerate() {
        let mut fixture = unregistered(alone(index));
        fixture.register_key(
            ApprovalKey::from_public(ApprovalPublicKey::Rsa(&b64(
                &suite()["approved_rsa_2048"]["signers"][0]["signer_public_key_spki_b64url"]
            )))
            .unwrap(),
        );
        let mut rules = Rules::default();
        let opening = open(&mut rules, &fixture, OWNER);
        let job = keep(&mut rules, &fixture, &opening);
        let asked = Cell::new(0);
        let result = job.run(&TestSigner(|input: SigningInput<'_>| {
            asked.set(asked.get() + 1);
            let action = approve_bot_permissions(input.confirmation());
            let action =
                serde_json::to_value(subc_control::AppConfirmRequest::new(action)).unwrap();
            assert_eq!(action["summary"], "Keep these permissions? (1 permission)");
            Ok(signature.clone())
        }));
        assert_eq!(asked.get(), 1);
        let request = rules
            .signing_finished(&fixture.at(AT, &Utc), result)
            .expect("a record alone is signed as it always was");
        let secrets = ["grant-card", "grant-card-secrets"];
        let groups = ["grant-card", "grant-card-groups", "grant-card-secrets"];
        assert_eq!(
            *request.params(),
            json!({
                "elicitationId": fixture.id,
                "choiceId": "approve",
                "clientFeatures": if index == 4 { json!(groups) } else { json!(secrets) },
                "grantSignature": {
                    "signer": suite()["approved_rsa_2048"]["signers"][0]["signer"],
                    "signature_b64url": URL_SAFE_NO_PAD.encode(signature),
                },
            })
        );
    }
}
