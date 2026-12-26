//! The permissions of approval cards, against Approvals' recorded cards: what
//! is read, said, asked, signed and sent, and that a card which says one thing
//! and carries another can only be declined.

use chrono::Utc;

use super::*;
use crate::permission_sign::answer::{
    self, Answer, Attempt, Current as Now, NotPicked, OnCard, Second, Started, Ticks,
};
use crate::permission_sign::permission::{Known, Permission, Words};
use crate::permission_sign::samples::cards::{
    ALWAYS, INSTALL, NOW as THEN, edit, key as recorded_key, recorded as case, served, tapped,
};
use crate::wire::card_picks::Selections;
use crate::wire::consent::{AnswerRequest, Card, card_from_bytes, list_features};

const STUDIO: &str = "10000000000000000000000000000000";
const LAPTOP: &str = "20000000000000000000000000000000";

fn fonso(id: &str) -> Option<String> {
    Some(match id {
        "agent-cedar" => "Cedar".into(),
        "agent-marble" => "Marble".into(),
        "agent-birch" => "Birch".into(),
        _ => return None,
    })
}

fn computer(id: &str) -> Option<String> {
    Some(match id {
        STUDIO => "Studio".into(),
        LAPTOP => "Laptop".into(),
        _ => return None,
    })
}

fn known() -> Known<'static> {
    Known {
        fonso: &fonso,
        computer: &computer,
    }
}

pub(super) fn read_card(served: &Value) -> Card {
    card_from_bytes(&answer(served.clone())).unwrap()
}

/// The recorded card, whose answers carry permissions this app reads.
fn card(name: &str) -> Card {
    read_card(&served(&case(name)))
}

pub(super) fn on(card: &Card) -> &OnCard {
    let lasting = card.lasting.as_ref().expect("a card with permissions");
    lasting.as_ref().expect("a readable one")
}

fn words(permission: &Permission, known: &Known<'_>) -> Words {
    permission.words(known, &Utc).unwrap()
}

/// This desktop with the key that signed `case` registered here.
pub(super) fn signs_as(case: &Value) -> Key {
    let mut rules = Registration::new(Keys {
        approval: Slot::Found(recorded_key(case)),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: "1".repeat(32),
        epoch: EPOCH,
    }));
    rules.observe_local_check(true);
    let registered = json!({"registered": true, "registered_at_ms": 100,
        "fingerprint": hex::encode(recorded_key(case).fingerprint())});
    status(&mut rules, &registered);
    Key::Here(rules.signing_key().unwrap())
}

pub(super) fn at<'a>(card: &'a Card, key: &'a Key) -> Now<'a, Utc> {
    Now {
        card: Some(card),
        computer: None,
        key: Some(key),
        known: known(),
        second: Second::default(),
        zone: &Utc,
        now_ms: THEN,
    }
}

/// The signature Approvals recorded, over the text that was recorded with it.
pub(super) struct Recorded<'a>(pub(super) &'a Value);

impl Signer for Recorded<'_> {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        assert_eq!(input.text(), decoded(&self.0["signed"]["text_b64url"]));
        let params = &self.0["answer"]["params"];
        let signature = match params.get("grantListSignature") {
            Some(list) => &list["signature_b64url"],
            None => &params["grantSignatures"][0]["signature_b64url"],
        };
        Ok(decoded(signature))
    }
}

pub(super) fn selections(params: &Value) -> Selections {
    serde_json::from_value(params["selections"].clone()).unwrap_or_default()
}

/// What Approvals was asked about the ticks of `case`, and what it answered.
pub(super) fn picked(case: &Value, card: &Card) -> Option<Vec<Permission>> {
    let read = case.get("picked_grants")?;
    let ticks = Ticks::of(card, &selections(&read["params"])).unwrap();
    let mut asked = answer::picked_params(&card.id, &ticks);
    // This app also declares the `option-group` feature.
    let features = asked["clientFeatures"].as_array_mut().unwrap();
    assert_eq!(features.remove(0), "option-group");
    assert_eq!(asked, read["params"]);
    let reply = super::answer(read["reply"].clone());
    Some(on(card).picked(&ticks, Ok(&reply)).unwrap())
}

pub(super) fn press(
    drawn: &Answer,
    now: Result<Answer, Refusal>,
    draft: crate::wire::consent::Draft,
) -> Result<(Started, Option<Attempt>), Refusal> {
    let (mut gate, at) = pressed(drawn.operation());
    answer::start(now, drawn.clone(), Ok(draft), &mut gate, at)
}

pub(super) fn body(request: &AnswerRequest) -> Value {
    serde_json::from_slice(request.body()).unwrap()
}

#[test]
fn each_recorded_answer_is_signed_once_and_sent_as_recorded() {
    let _offered = offer_for_tests(true);
    for (name, choice) in [
        ("option", ALWAYS),
        ("option_that_replaces", ALWAYS),
        ("option_with_check", ALWAYS),
        ("option_with_two_rows", ALWAYS),
        ("section", INSTALL),
        ("nine_sections", INSTALL),
    ] {
        let case = case(name);
        let card = card(name);
        let params = &case["answer"]["params"];
        let ticks = selections(params);
        let permissions = picked(&case, &card);
        let key = signs_as(&case);
        let now = || Answer::of(&at(&card, &key), choice, &ticks, permissions.as_deref());
        let drawn = now().unwrap();
        let picks = card.picks.is_some().then_some(&ticks);
        let draft = AnswerRequest::draft(&card, choice, Vec::new(), picks, None).unwrap();
        let (Started::Sign(job), Some(attempt)) = press(&drawn, now(), draft).unwrap() else {
            panic!("{name}: it signs");
        };
        let (request, after) = attempt.signed(now(), job.run(&Recorded(&case))).unwrap();
        assert!(after.is_none(), "{name}: nothing about a second key");
        let mut sent = body(&request)["params"].clone();
        let features = sent["clientFeatures"].as_array_mut().unwrap();
        assert_eq!(features.remove(0), "option-group");
        assert_eq!(sent, *params, "{name}");
        // Its signature took the place of Approvals' own check.
        assert_eq!(request.timeout(), crate::wire::call_options().timeout);
        assert!(request.is_lasting());
        let mut kept = crate::wire::consent::AnswerRequests::default();
        assert!(kept.keep(&card, Arc::new(request)).is_err(), "{name}");
    }
}

#[test]
fn an_answer_says_what_the_signed_bytes_say_and_never_only_the_label() {
    let _offered = offer_for_tests(true);
    let mut served = served(&case("option_that_replaces"));
    served["options"][1]["label"] = json!("Allow for one hour");
    let card = read_card(&served);
    let permission = on(&card).answer(ALWAYS).unwrap();
    let said = words(permission, &known());
    assert_eq!(
        said.sentences[0].words,
        "Cedar may send an email with Gmail."
    );
    let labels: Vec<_> = said.computers.iter().map(|one| &one.label).collect();
    assert_eq!(labels, ["Studio", "Laptop"]);
    assert_eq!(said.lasts, "Until you revoke it");
    assert_eq!(said.replaces.len(), 1);
    assert!(said.also.is_empty());

    // One that ends says when.
    edit(&mut served, 1, |payload, _, _| {
        payload["expires_at_ms"] = json!(1_800_000_000_000_i64);
    });
    let card = read_card(&served);
    let said = words(on(&card).answer(ALWAYS).unwrap(), &known());
    assert_eq!(said.lasts, "Until 15 January 2027 at 08:00");
}

#[test]
fn a_name_counts_only_for_the_id_this_app_knows_by_it() {
    let _offered = offer_for_tests(true);
    let card = card("option");
    let permission = on(&card).answer(ALWAYS).unwrap();
    let nobody = |_: &str| None;
    let maple = |id: &str| (id == "agent-cedar").then(|| "Maple".to_owned());
    let studio = |id: &str| (id == STUDIO).then(|| "Studio".to_owned());

    let said = words(
        permission,
        &Known {
            fonso: &nobody,
            computer: &studio,
        },
    );
    assert_eq!(
        said.sentences[0].words,
        "Cedar \u{2039}agent-cedar\u{203a} may send an email with Gmail."
    );
    assert!(said.also.is_empty());
    let labels: Vec<_> = said.computers.iter().map(|one| &one.label).collect();
    assert_eq!(labels, ["Studio", "Laptop \u{b7} 20000000"]);

    let said = words(
        permission,
        &Known {
            fonso: &maple,
            computer: &computer,
        },
    );
    assert_eq!(
        said.also,
        ["Cedar \u{2039}agent-cedar\u{203a} is Maple on this computer"]
    );
    // What this app calls its own computers counts, not what the card does.
    let den = |id: &str| (id == LAPTOP).then(|| "Den".to_owned());
    let said = words(
        permission,
        &Known {
            fonso: &fonso,
            computer: &den,
        },
    );
    let labels: Vec<_> = said.computers.iter().map(|one| &one.label).collect();
    assert_eq!(labels, ["Studio \u{b7} 10000000", "Den"]);
}

/// Every way a card can carry a permission it may not carry, by what is wrong.
fn bad_cards() -> Vec<(&'static str, Value)> {
    type Edit = fn(&mut Value);
    let edits: [(&'static str, Edit); 15] = [
        ("a decline carries it", |card| {
            card["options"][2]["grant"] = card["options"][1]["grant"].clone();
        }),
        ("two answers have one id", |card| {
            card["options"][0]["id"] = card["options"][1]["id"].clone();
        }),
        ("an answer has no id", |card| {
            card["options"][0].as_object_mut().unwrap().remove("id");
        }),
        ("the card isn't an ordinary one", |card| {
            card["kind"] = json!("package");
        }),
        ("the card also signs in", |card| {
            card["signIn"] = json!({});
        }),
        ("two answers carry one permission", |card| {
            card["options"][0]["grant"] = card["options"][1]["grant"].clone();
        }),
        ("the permission has the card's id", |card| {
            card["elicitationId"] = json!("01".repeat(16));
        }),
        ("another module issues it", |card| {
            card["requesterLabel"] = json!("reserved:cerebellum");
        }),
        ("the card outlasts its delivery", |card| {
            card["expiresAtMs"] = json!(card["expiresAtMs"].as_i64().unwrap() + 604_800_001);
        }),
        ("the card has no end", |card| {
            card.as_object_mut().unwrap().remove("expiresAtMs");
        }),
        ("it keeps what is there", |card| {
            edit(card, 1, |payload, _, _| {
                payload["decision"] = json!("keep_existing");
            });
        }),
        ("it is for two Fonsos", |card| {
            edit(card, 1, |payload, _, _| {
                let mut row = payload["rows"][0].clone();
                row["holder"]["agent_id"] = json!("agent-marble");
                payload["rows"].as_array_mut().unwrap().push(row);
            });
        }),
        ("it ended before it was issued", |card| {
            edit(card, 1, |payload, _, _| {
                payload["expires_at_ms"] = json!(9_999)
            });
        }),
        ("its contents aren't those the record names", |card| {
            let grant = &mut card["options"][1]["grant"];
            let mut payload = decoded(&grant["payload_b64url"]);
            let at = payload.len() / 2;
            payload[at] ^= 1;
            grant["payload_b64url"] = json!(URL_SAFE_NO_PAD.encode(payload));
        }),
        ("a list says neither yes nor no", |card| {
            card["cardPicks"] = json!({"sections": [{"key": "gmail", "label": "Which?", "min": 0,
                "max": 1, "options": [{"id": "cedar", "label": "Cedar"}], "signsGrants": "yes"}]});
            card["picksDigest"] = json!("one");
        }),
    ];
    let mut cards = Vec::new();
    for (what, wrong) in edits {
        let mut served = served(&case("option"));
        wrong(&mut served);
        cards.push((what, served));
    }
    cards
}

#[test]
fn a_card_that_carries_what_it_may_not_can_only_be_declined() {
    let _offered = offer_for_tests(true);
    // The unchanged card can be read, so each of these fails for its change.
    on(&card("option"));
    for (what, served) in bad_cards() {
        let card = read_card(&served);
        assert_eq!(card.lasting, Some(Err(answer::Unreadable)), "{what}");
        assert!(!card.can_grant(), "{what}");
        for option in &card.options {
            let sent = AnswerRequest::new(&card, &option.id, Vec::new());
            assert_eq!(
                sent.is_ok(),
                option.effect == "decline",
                "{what}: {option:?}"
            );
        }
        let declines = card.options.iter().filter(|one| one.effect == "decline");
        assert_eq!(declines.count(), 1, "{what}");
    }
}

#[test]
fn nothing_that_counts_everywhere_goes_unsigned_and_the_other_answers_stay() {
    let _offered = offer_for_tests(true);
    let card = card("option");
    assert!(AnswerRequest::new(&card, ALWAYS, Vec::new()).is_err());
    for choice in ["send", "decline"] {
        let sent = AnswerRequest::new(&card, choice, Vec::new()).unwrap();
        assert_eq!(
            body(&sent)["params"]["clientFeatures"],
            json!(["option-group"])
        );
        assert!(
            AnswerRequest::draft(&card, choice, Vec::new(), None, None).is_ok()
                == (choice == "send")
        );
    }
    let card = self::card("section");
    let ticks: Selections = [("gmail".to_owned(), vec!["cedar".to_owned()])].into();
    assert!(AnswerRequest::picked(&card, INSTALL, &ticks).is_err());
    let nobody = AnswerRequest::picked(&card, INSTALL, &Selections::new()).unwrap();
    assert!(!nobody.is_lasting());
}

#[test]
fn ticks_that_need_no_permission_send_the_answer_at_once_and_say_so() {
    let _offered = offer_for_tests(true);
    let card = card("section");
    let ticks: Selections = [("gmail".to_owned(), vec!["cedar".to_owned()])].into();
    let key = signs_as(&case("section"));
    let current = Now {
        key: None,
        ..at(&card, &key)
    };
    let now = || Answer::of(&current, INSTALL, &ticks, Some(&[]));
    let drawn = now().unwrap();
    assert!(!drawn.signs());
    // Nothing asks the person again, so the press is one like any answer's.
    assert_eq!(drawn.operation().kind, "ask.answer");
    let draft = AnswerRequest::draft(&card, INSTALL, Vec::new(), Some(&ticks), None).unwrap();
    let (Started::Send(request), None) = press(&drawn, now(), draft).unwrap() else {
        panic!("nothing to sign");
    };
    let params = &body(&request)["params"];
    assert!(params.get("grantSignatures").is_none() && params.get("grantListSignature").is_none());
    // Approvals refuses it if something ticked had a permission after all.
    assert!(
        params["clientFeatures"]
            .as_array()
            .unwrap()
            .contains(&json!("option-grant"))
    );
}

#[test]
fn a_press_stands_for_exactly_what_it_named() {
    let _offered = offer_for_tests(true);
    let case = case("nine_sections");
    let card = card("nine_sections");
    let ticks = selections(&case["answer"]["params"]);
    let permissions = picked(&case, &card).unwrap();
    let key = signs_as(&case);
    let of = |card: &Card, ticks: &Selections, permissions: &[Permission]| {
        Answer::of(&at(card, &key), INSTALL, ticks, Some(permissions))
    };
    let drawn = of(&card, &ticks, &permissions).unwrap();
    let operation = drawn.operation();
    assert_eq!(operation.kind, "lasting_card.allow");
    for part in [INSTALL, "calendar", "cedar"] {
        assert!(operation.choice.contains(&format!("{}:{part}", part.len())));
    }
    let review = drawn.review.as_ref().unwrap();
    assert_eq!(review.digests().count(), 9);
    assert!(
        review
            .digests()
            .all(|digest| operation.choice.contains(digest))
    );

    // Without the ticks' own permissions there is nothing to press for.
    let none = Answer::of(&at(&card, &key), INSTALL, &ticks, None);
    assert!(none.is_err_and(|why| why == Refusal::Changed));
    let mut fewer = ticks.clone();
    fewer.remove("tasks");
    let other = of(&card, &fewer, &permissions[..8]).unwrap();
    assert_ne!(other.operation(), operation);

    // The press is used up, and nothing is signed, once anything differs.
    let draft = || AnswerRequest::draft(&card, INSTALL, Vec::new(), Some(&ticks), None).unwrap();
    let refused = press(&drawn, Ok(other), draft()).err();
    assert_eq!(refused, Some(Refusal::Changed));
    let refused = press(&drawn, Err(Refusal::Expired), draft()).err();
    assert_eq!(refused, Some(Refusal::Expired));
    // So is an answer that says something else than the press.
    let draft = AnswerRequest::draft(&card, INSTALL, Vec::new(), Some(&fewer), None).unwrap();
    let refused = press(&drawn, Ok(drawn.clone()), draft).err();
    assert_eq!(refused, Some(Refusal::Changed));

    // A computer whose services take no signature over several records.
    let mut old = served(&case);
    old.as_object_mut().unwrap().remove("signatureList");
    let refused = of(&read_card(&old), &ticks, &permissions).err();
    assert_eq!(refused, Some(Refusal::NoList));
    let mut alone = Selections::new();
    alone.insert("calendar".into(), vec!["cedar".into()]);
    assert!(of(&read_card(&old), &alone, &permissions[..1]).is_ok());
}

#[test]
fn a_changed_card_or_key_or_another_text_after_the_check_sends_nothing() {
    let _offered = offer_for_tests(true);
    let case = case("option");
    let card = card("option");
    let key = signs_as(&case);
    let none = Selections::new();
    let now = |card: &Card, key: &Key| Answer::of(&at(card, key), ALWAYS, &none, None);
    let begin = || {
        let drawn = now(&card, &key).unwrap();
        let draft = AnswerRequest::draft(&card, ALWAYS, Vec::new(), None, None).unwrap();
        let (Started::Sign(job), Some(attempt)) = press(&drawn, now(&card, &key), draft).unwrap()
        else {
            panic!("it signs");
        };
        (job, attempt)
    };
    let mut changed = served(&case);
    changed["prompt"] = json!("Cedar wants to send another email.");
    let (job, attempt) = begin();
    let result = job.run(&Recorded(&case));
    let refused = attempt
        .signed(now(&read_card(&changed), &key), result)
        .err();
    assert_eq!(refused, Some(Refusal::Changed));

    let (job, attempt) = begin();
    let other = Key::Here(registration().signing_key().unwrap());
    let result = job.run(&Recorded(&case));
    let refused = attempt.signed(now(&card, &other), result).err();
    assert_eq!(refused, Some(Refusal::Changed));

    // The dialog closed: the signer is told that nothing is wanted any more.
    let (job, attempt) = begin();
    drop(attempt);
    struct Never;
    impl Signer for Never {
        fn sign(&self, _: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            panic!("nobody waits for it");
        }
    }
    let result = job.run(&Never);
    let (_, attempt) = begin();
    let refused = attempt.signed(now(&card, &key), result).err();
    assert_eq!(refused, Some(Refusal::Changed));

    let (job, attempt) = begin();
    let pen = Pen {
        refuses: Some(SignError::Cancelled),
        ..Pen::default()
    };
    struct Cancels(Pen);
    impl Signer for Cancels {
        fn sign(&self, _: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            Err(self.0.refuses.unwrap())
        }
    }
    let refused = attempt
        .signed(now(&card, &key), job.run(&Cancels(pen)))
        .err();
    assert_eq!(refused, Some(Refusal::Unsigned(SignError::Cancelled)));
}

#[test]
fn ticks_get_only_the_permissions_of_exactly_these_ticks() {
    let _offered = offer_for_tests(true);
    let case = case("nine_sections");
    let card = card("nine_sections");
    let read = &case["picked_grants"];
    let ticks = Ticks::of(&card, &selections(&read["params"])).unwrap();
    let ask = |ticks: &Ticks, reply: &Value| on(&card).picked(ticks, Ok(&answer(reply.clone())));
    assert_eq!(ask(&ticks, &read["reply"]).unwrap().len(), 9);

    let mut fewer = ticks.clone();
    fewer.selections.insert("chat".into(), Vec::new());
    assert_eq!(ask(&fewer, &read["reply"]).err(), Some(NotPicked::Failed));
    let mut older = ticks.clone();
    older.digest = "another".into();
    assert_eq!(ask(&older, &read["reply"]).err(), Some(NotPicked::Failed));
    let wrong = |change: fn(&mut Vec<Value>)| {
        let mut reply = read["reply"].clone();
        change(reply["result"]["grants"].as_array_mut().unwrap());
        ask(&ticks, &reply).err()
    };
    assert_eq!(wrong(|all| all.swap(0, 1)), Some(NotPicked::Failed));
    assert_eq!(
        wrong(|all| all[1] = all[0].clone()),
        Some(NotPicked::Failed)
    );
    assert_eq!(
        wrong(|all| all[0]["section"] = json!("elsewhere")),
        Some(NotPicked::Failed)
    );
    assert_eq!(
        wrong(|all| all[0]["grant_id"] = json!("ff".repeat(16))),
        Some(NotPicked::Failed)
    );
    assert_eq!(
        wrong(|all| {
            let one = all[0].clone();
            all.resize(TICKED_AT_ONCE + 1, one);
        }),
        Some(NotPicked::TooMany)
    );
    let error = CallError::Module(ErrorBody {
        code: "elicitation_card_changed".into(),
        message: String::new(),
        detail: None,
    });
    assert_eq!(
        on(&card).picked(&ticks, Err(&error)).err(),
        Some(NotPicked::Failed)
    );
}

/// Without a second key that counts there, a card on which a press would be
/// enough is signed by the first one, which Approvals always takes.
#[test]
fn a_press_is_not_enough_without_a_second_key() {
    let _offered = offer_for_tests(true);
    let case = tapped("option");
    let card = read_card(&served(&case));
    assert_eq!(
        served(&case)["options"][1]["grant"]["signing"],
        json!("tap")
    );
    let key = Key::Here(registration().signing_key().unwrap());
    let drawn = Answer::of(&at(&card, &key), ALWAYS, &Selections::new(), None).unwrap();
    assert!(drawn.signs());
    assert_eq!(drawn.operation().kind, "lasting_card.allow");
}

/// While the app doesn't offer it, Approvals is asked as before, and a card
/// that carried a permission all the same would be read as before, too.
#[test]
fn switched_off_nothing_is_asked_or_read_otherwise() {
    assert!(!offered());
    let asked = crate::wire::consent::asked_features_for_tests();
    assert_eq!(asked, list_features());
    assert!(!asked.contains(&answer::FEATURE));
    for (_, served) in bad_cards() {
        let card = read_card(&served);
        assert_eq!(card.lasting, None);
    }
    let card = card("option");
    let sent = AnswerRequest::new(&card, ALWAYS, Vec::new()).unwrap();
    assert_eq!(
        body(&sent)["params"],
        json!({"choiceId": ALWAYS, "clientFeatures": ["option-group"], "elicitationId": "el_1"})
    );
    let _offered = offer_for_tests(true);
    let asked = crate::wire::consent::asked_features_for_tests();
    assert_eq!(asked.last(), Some(&answer::FEATURE));
}
