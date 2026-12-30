//! When a press alone gives a permission, and the one check that sets that
//! up, against Approvals' recorded cards (`option-grant-v1.1`).

use std::cell::{Cell, RefCell};

use p256::ecdsa::SigningKey as Secret;

use super::answer::{Recorded, at, body, on, picked, press, read_card, selections};
use super::*;
use crate::permission_sign::Second as Signed;
use crate::permission_sign::answer::{After, Answer, Attempt, LocalCheck, Second, Started};
use crate::permission_sign::permission::Permission;
use crate::permission_sign::samples::cards::{
    ALWAYS, INSTALL, edit, key as recorded_key, served, tapped,
};
use crate::second_key::tests::{made, offer, ready};
use crate::second_key::{self, Offer, Statement, TapKey};
use crate::wire::card_picks::Selections;
use crate::wire::consent::{AnswerRequest, Card};

/// The second key that signed the recorded taps.
fn tap_key() -> TapKey {
    ready(recorded_key(
        &json!({"signed": tapped("option")["signed_with_tap"]}),
    ))
}

fn first_key() -> Key {
    Key::Here(registration().signing_key().unwrap())
}

fn of(
    card: &Card,
    second: Second<'_>,
    choice: &str,
    ticks: &Selections,
    permissions: Option<&[Permission]>,
) -> Answer {
    let key = first_key();
    let mut now = at(card, &key);
    now.second = second;
    Answer::of(&now, choice, ticks, permissions).unwrap()
}

/// The always-answer of `card` with a second key that counts there.
fn always(card: &Card, second: Second<'_>) -> Answer {
    of(card, second, ALWAYS, &Selections::new(), None)
}

fn begin(card: &Card, second: Second<'_>) -> (SigningJob, Attempt) {
    let draft = AnswerRequest::draft(card, ALWAYS, Vec::new(), None, None).unwrap();
    let now = || Ok(always(card, second));
    match press(&always(card, second), now(), draft).unwrap() {
        (Started::Sign(job), Some(attempt)) => (*job, attempt),
        _ => panic!("it signs"),
    }
}

/// The vault as it was recorded: it signs, and asks nobody.
struct Vault<'a>(&'a Value);

impl Signer for Vault<'_> {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        let signed = &self.0["signed_with_tap"];
        assert_eq!(input.text(), decoded(&signed["text_b64url"]));
        assert_eq!(input.public(), decoded(&signed["public_key_b64url"]));
        let call = input.vault_call(None).expect("the vault keeps the key");
        let (op, params) = call.for_test_connection(None).unwrap();
        assert_eq!(op.name(), "approver.tap_sign");
        let grant = &served(self.0)["options"][1]["grant"];
        assert_eq!(params["input_b64url"], signed["text_b64url"]);
        assert_eq!(params["statement_b64url"], grant["record_b64url"]);
        assert_eq!(params["payload_b64url"], grant["payload_b64url"]);
        Ok(decoded(
            &self.0["answer"]["params"]["grantSignatures"][0]["signature_b64url"],
        ))
    }
}

#[test]
fn the_recorded_press_is_signed_without_a_question_and_sent_as_recorded() {
    let case = tapped("option");
    let card = read_card(&served(&case));
    let second = tap_key();
    let second = Second {
        ready: Some(&second),
        offer: None,
    };
    let drawn = always(&card, second);
    assert!(drawn.by_press() && drawn.signs() && !drawn.sets_up());
    // The gate asks before such a press that isn't the person's own, since
    // nothing after it does.
    let operation = drawn.operation();
    assert_eq!(operation.kind, "lasting_card.press");
    assert!(crate::gate::unasked::why(&operation, true).is_none());

    let (job, attempt) = begin(&card, second);
    assert!(!job.asks());
    let (request, after) = attempt.signed(Ok(drawn), job.run(&Vault(&case))).unwrap();
    assert!(after.is_none());
    let mut sent = body(&request)["params"].clone();
    assert_eq!(
        sent["clientFeatures"].as_array_mut().unwrap().remove(0),
        "option-group"
    );
    assert_eq!(sent, case["answer"]["params"]);
}

#[test]
fn the_local_check_policy_only_overrides_answers_for_this_computer() {
    let card = read_card(&served(&tapped("option")));
    let second = tap_key();
    let first = first_key();
    let mut now = at(&card, &first);
    now.second.ready = Some(&second);
    for (machine, permits_tap, expected) in [
        (
            Some("10000000000000000000000000000000"),
            false,
            "lasting_card.allow",
        ),
        (
            Some("10000000000000000000000000000000"),
            true,
            "lasting_card.press",
        ),
        (None, false, "lasting_card.allow"),
        (
            Some("30000000000000000000000000000000"),
            false,
            "lasting_card.press",
        ),
    ] {
        now.local_check = LocalCheck {
            machine,
            permits_tap,
        };
        let answer = Answer::of(&now, ALWAYS, &Selections::new(), None).unwrap();
        assert_eq!(answer.operation().kind, expected);
    }
}

/// Every case but the one above takes the first key, whatever else holds.
#[test]
fn a_press_is_enough_only_when_everything_says_so() {
    let second = tap_key();
    let first = offer(key());
    let both = Second {
        ready: Some(&second),
        offer: None,
    };
    let may = Second {
        ready: None,
        offer: Some(&first),
    };
    let asks = |card: &Value, why: &str| {
        let card = read_card(card);
        for second in [both, may] {
            let answer = always(&card, second);
            assert!(answer.signs() && !answer.by_press(), "{why}");
            assert!(!answer.sets_up(), "{why}: nothing is set up by it");
            assert_eq!(answer.operation().kind, "lasting_card.allow", "{why}");
        }
    };
    let tap = served(&tapped("option"));
    let with = |change: &dyn Fn(&mut Value)| {
        let mut card = tap.clone();
        change(&mut card);
        card
    };
    for word in [json!("check"), json!("Tap"), json!(true), Value::Null] {
        let card = with(&|card| card["options"][1]["grant"]["signing"] = word.clone());
        asks(&card, &format!("signing {word}"));
    }
    asks(
        &with(&|card| {
            let grant = card["options"][1]["grant"].as_object_mut().unwrap();
            grant.remove("signing");
        }),
        "no word about signing",
    );
    asks(
        &served(&tapped("option_on_card_with_check")),
        "the card asks",
    );
    let changed = &tapped("option_after_stricter_setting")["list_again"]["reply"]["result"];
    asks(&changed["records"][0], "the setting is stricter now");
    // The filer's own request counts even where the service says otherwise.
    asks(
        &with(&|card| card["requirePresence"] = json!(true)),
        "the card asks",
    );
    asks(
        &with(&|card| card["options"][1]["require_presence"] = json!(true)),
        "the answer asks",
    );
    let mut everyone = tap.clone();
    edit(&mut everyone, 1, |payload, card, _| {
        payload["rows"][0]["holder"] = json!({"kind": "computer"});
        card["rows"][0]["holder"] =
            json!({"id": "computer", "name": null, "name_source": "unknown"});
    });
    everyone["options"][1]["grant"]["signing"] = json!("tap");
    asks(&everyone, "it isn't an everyday permission");

    // No second key, or one that isn't said to count there.
    let card = read_card(&tap);
    let answer = always(&card, Second::default());
    assert!(!answer.by_press() && !answer.sets_up());
    // The first key is this computer's no more: nothing signs.
    let first_one = first_key();
    let mut now = at(&card, &first_one);
    now.key = None;
    now.second = both;
    let refused = Answer::of(&now, ALWAYS, &Selections::new(), None).err();
    assert_eq!(refused, Some(Refusal::NoKey));
}

/// One tick is one permission. With each more, or with one behind the answer
/// as well, a press isn't enough any more.
#[test]
fn a_press_never_signs_two() {
    let second = tap_key();
    let first = offer(key());
    for (name, alone) in [
        ("sections_with_one_everyday", [true, false]),
        ("sections_with_two_everyday", [true, true]),
    ] {
        let case = tapped(name);
        let mut answered = case["answer"]["reply"]["result"]["elicitation"].clone();
        answered["signatureList"] = json!(true);
        let mut pending = read_card(&answered);
        pending.state = "pending".into();
        let ticks = selections(&case["picked_grants"]["params"]);
        let permissions = picked(&case, &pending).unwrap();
        let both = of(
            &pending,
            Second {
                ready: Some(&second),
                offer: Some(&first),
            },
            INSTALL,
            &ticks,
            Some(&permissions),
        );
        assert!(!both.by_press() && !both.sets_up(), "{name}");
        for (at, key) in ["gmail", "chat"].into_iter().enumerate() {
            let only = Selections::from([(key.to_owned(), vec!["cedar".to_owned()])]);
            let one = of(
                &pending,
                Second {
                    ready: Some(&second),
                    offer: None,
                },
                INSTALL,
                &only,
                Some(&permissions[at..=at]),
            );
            assert_eq!(one.by_press(), alone[at], "{name}: {key}");
            assert!(on(&pending).lists().any(|list| list == key));
        }
    }
}

fn secret_of(byte: u8) -> Secret {
    Secret::from_slice(&[byte; 32]).unwrap()
}

fn signature(secret: &Secret, text: &[u8]) -> Vec<u8> {
    let signature: Signature = secret.sign(text);
    let low = signature.normalize_s().unwrap_or(signature);
    low.to_der().as_bytes().to_vec()
}

/// One key store and one person: how many texts each question covered.
#[derive(Default)]
struct Person {
    questions: RefCell<Vec<usize>>,
    /// The system asks at every signature.
    each: bool,
    /// What the vault makes; none for a service that can't be reached.
    makes: Option<Vec<u8>>,
    declines: Cell<bool>,
}

impl Person {
    fn made(&self, input: &SigningInput<'_>) -> Option<Statement> {
        let offer = input.second_key().expect("what was pressed said so");
        offer.statement(Ok(self.makes.as_ref()?))
    }

    fn asked(&self, texts: usize) -> Result<(), SignError> {
        self.questions.borrow_mut().push(texts);
        if self.declines.get() {
            return Err(SignError::Cancelled);
        }
        Ok(())
    }
}

impl Signer for Person {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.asked(1)?;
        Ok(signature(&secret(), input.text()))
    }

    fn sign_with_second(
        &self,
        input: SigningInput<'_>,
    ) -> Result<(Vec<u8>, Option<Signed>), SignError> {
        let Some(statement) = self.made(&input) else {
            return self.sign(input).map(|signature| (signature, None));
        };
        if self.each {
            return self
                .sign(input)
                .map(|signature| (signature, Some(Signed::Ask(statement))));
        }
        self.asked(2)?;
        let own = signature(&secret(), statement.text());
        let signed = Signed::Signed(statement, own);
        Ok((signature(&secret(), input.text()), Some(signed)))
    }
}

impl second_key::Signer for Person {
    fn sign(&self, input: second_key::SigningInput<'_>) -> Option<Vec<u8>> {
        assert_eq!(input.public(), key().public());
        self.asked(1).ok()?;
        Some(signature(&secret(), input.text()))
    }
}

fn card() -> Card {
    read_card(&served(&tapped("option")))
}

fn makes() -> Option<Vec<u8>> {
    Some(made(&secret(), &secret_of(52)))
}

/// The answer of a press whose check offers the second key, and what is left
/// to do for that.
fn pressed_with(
    person: &Person,
    now: Second<'_>,
) -> Result<(AnswerRequest, Option<After>), Refusal> {
    let card = card();
    let first: Offer = offer(key());
    let second = Second {
        ready: None,
        offer: Some(&first),
    };
    let drawn = always(&card, second);
    assert!(drawn.sets_up() && !drawn.by_press());
    let named = drawn.operation();
    assert_eq!(named.kind, "lasting_card.allow");
    // What the row said is part of what the press authorizes.
    assert_ne!(named, always(&card, Second::default()).operation());
    let (job, attempt) = begin(&card, second);
    assert!(job.asks());
    attempt.signed(Ok(always(&card, now)), job.run(person))
}

fn signer(request: &AnswerRequest) -> Value {
    body(request)["params"]["grantSignatures"][0]["signer"].clone()
}

#[test]
fn the_first_everyday_permission_asks_once_for_both() {
    let person = Person {
        makes: makes(),
        ..Person::default()
    };
    let (request, after) = pressed_with(&person, Second::default()).unwrap();
    assert_eq!(*person.questions.borrow(), [2]);
    assert_eq!(signer(&request), json!(hex::encode(key().fingerprint())));
    assert!(matches!(after, Some(After::Register(_))));

    // Where the system asks at every signature, the permission goes first.
    let hello = Person {
        each: true,
        makes: makes(),
        ..Person::default()
    };
    let (_, after) = pressed_with(&hello, Second::default()).unwrap();
    assert_eq!(*hello.questions.borrow(), [1]);
    let Some(After::Ask(job)) = after else {
        panic!("the second question is still to come");
    };
    assert!(job.run(&hello).is_some());
    assert_eq!(*hello.questions.borrow(), [1, 1]);
    // A no to it registers nothing, and the permission has gone already.
    let (_, after) = pressed_with(&hello, Second::default()).unwrap();
    hello.declines.set(true);
    let Some(After::Ask(job)) = after else {
        panic!("the second question is still to come");
    };
    assert!(job.run(&hello).is_none());
}

/// Whatever goes wrong with the second key, the permission is signed and sent
/// by the first one, as without it.
#[test]
fn setting_it_up_never_costs_the_permission() {
    let refused = br#"{"result":{"error":{"class":"permanent","code":"not_found"}}}"#;
    for makes in [
        None,
        Some(refused.to_vec()),
        // A statement for another approval key.
        Some(made(&secret_of(43), &secret_of(52))),
    ] {
        let person = Person {
            makes,
            ..Person::default()
        };
        let (request, after) = pressed_with(&person, Second::default()).unwrap();
        assert_eq!(*person.questions.borrow(), [1]);
        assert_eq!(signer(&request), json!(hex::encode(key().fingerprint())));
        assert!(after.is_none());
    }
    // A signature of the statement that doesn't verify registers nothing.
    struct Wrong(Person);
    impl Signer for Wrong {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            Signer::sign(&self.0, input)
        }
        fn sign_with_second(
            &self,
            input: SigningInput<'_>,
        ) -> Result<(Vec<u8>, Option<Signed>), SignError> {
            let (own, signed) = self.0.sign_with_second(input)?;
            Ok(match signed {
                Some(Signed::Signed(statement, _)) => {
                    (own, Some(Signed::Signed(statement, vec![0; 70])))
                }
                other => (own, other),
            })
        }
    }
    let card = card();
    let first = offer(key());
    let second = Second {
        ready: None,
        offer: Some(&first),
    };
    let (job, attempt) = begin(&card, second);
    let wrong = Wrong(Person {
        makes: makes(),
        ..Person::default()
    });
    let (_, after) = attempt
        .signed(Ok(always(&card, second)), job.run(&wrong))
        .unwrap();
    assert!(after.is_none());

    // A no to the one question gives neither.
    let person = Person {
        makes: makes(),
        declines: Cell::new(true),
        ..Person::default()
    };
    let refused = pressed_with(&person, Second::default()).err();
    assert_eq!(refused, Some(Refusal::Unsigned(SignError::Cancelled)));
}

/// The row said that the press is enough, and then it isn't, or the other way
/// round: nothing is signed for what the person didn't read.
#[test]
fn a_press_counts_only_for_what_the_row_said() {
    let second = tap_key();
    let enough = Second {
        ready: Some(&second),
        offer: None,
    };
    let card = card();
    let stricter = &tapped("option_after_stricter_setting")["list_again"]["reply"]["result"];
    let stricter = read_card(&stricter["records"][0]);
    let draft = || AnswerRequest::draft(&card, ALWAYS, Vec::new(), None, None).unwrap();
    for (drawn, now) in [
        (always(&card, enough), always(&card, Second::default())),
        (always(&card, enough), always(&stricter, enough)),
        (always(&card, Second::default()), always(&card, enough)),
    ] {
        let refused = press(&drawn, Ok(now), draft()).err();
        assert_eq!(refused, Some(Refusal::Changed));
    }
    // It changes while the vault signs: nothing is sent.
    let case = tapped("option");
    let (job, attempt) = begin(&card, enough);
    let signed = job.run(&Vault(&case));
    let refused = attempt.signed(Ok(always(&stricter, enough)), signed).err();
    assert_eq!(refused, Some(Refusal::Changed));
    // A signature by the wrong key never goes out.
    let (job, attempt) = begin(&card, enough);
    let signed = job.run(&Person::default());
    let refused = attempt.signed(Ok(always(&card, enough)), signed).err();
    assert_eq!(refused, Some(Refusal::SignatureDoesNotVerify));
}

/// The recorded check of a card whose setting got stricter, by the first key.
#[test]
fn after_a_refused_press_the_check_is_sent_as_recorded() {
    let mut case = tapped("option_after_stricter_setting");
    case["signed"] = case["signed_with_check"].clone();
    let card = read_card(&case["list_again"]["reply"]["result"]["records"][0]);
    let key = super::answer::signs_as(&case);
    let second = tap_key();
    let now = || {
        let mut now = at(&card, &key);
        now.second = Second {
            ready: Some(&second),
            offer: None,
        };
        Answer::of(&now, ALWAYS, &Selections::new(), None)
    };
    let drawn = now().unwrap();
    assert!(!drawn.by_press());
    let draft = AnswerRequest::draft(&card, ALWAYS, Vec::new(), None, None).unwrap();
    let (Started::Sign(job), Some(attempt)) = press(&drawn, now(), draft).unwrap() else {
        panic!("it signs");
    };
    assert!(job.asks());
    let (request, _) = attempt.signed(now(), job.run(&Recorded(&case))).unwrap();
    assert_eq!(
        body(&request)["params"]["grantSignatures"],
        case["answer"]["params"]["grantSignatures"]
    );
}
