use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::approval_registration::{
    ApprovalKey, Keys, LocalAction, LocalTarget, Rules as Registration, Slot,
};
use crate::gate::Press;
use crate::wire::consent;
use crate::wire::paired_approval::{local::decode_local_status, registration::ApprovalPublicKey};

mod first_allow;
mod parts;
mod words;

const HERE: &str = "648aa5c579fb30f38af744d97d6ec840";
const EPOCH: u64 = 7;
/// Between the samples' filing and their deadline.
const NOW: i64 = 1_763_100_002_000;

fn statements() -> Value {
    serde_json::from_str(fixture!("config-consent-v8.0/statements.json")).unwrap()
}

fn case(name: &str) -> Value {
    statements()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()
        .clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// The card as Approvals' own samples serve one to this desktop.
fn served() -> Value {
    let sample: Value =
        serde_json::from_str(fixture!("config-plan-local-v1.1/dedup-key.json")).unwrap();
    sample["operator_reads"][0]["reply"]["result"]["records"][0].clone()
}

/// The same card, carrying the plan Connected Devices' sample `case` signed.
fn card_of(case: &Value) -> Value {
    let filed = &case["card"];
    let mut card = served();
    card["configPlan"] = filed["consent_request_params"]["config_plan"].clone();
    card["elicitationId"] = filed["elicitation_id"].clone();
    card["createdAtMs"] = filed["filed_at_ms"].clone();
    card["expiresAtMs"] = filed["expires_at_ms"].clone();
    if filed["round"] != json!(0) {
        card["round"] = filed["round"].clone();
    }
    card
}

fn read(card: &Value) -> Card {
    consent::card(card).unwrap()
}

fn key(sample: &Value) -> ApprovalKey {
    let public = bytes(&sample["public_key_b64url"]);
    ApprovalKey::from_public(match sample["form"].as_str().unwrap() {
        "p256_sec1" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
        "rsa2048_spki" => ApprovalPublicKey::Rsa(&public),
        other => panic!("{other}"),
    })
    .unwrap()
}

/// The registration the signed samples were made for, as a status reply. They
/// record it without the member that names this computer, which a status
/// carries in its own samples (`local-approval-key-v1.2-preview`).
fn status_of(sample: &Value, computer: Option<&str>) -> Value {
    let mut status = sample["status"].clone();
    if let Some(computer) = computer {
        status["computer"] = computer.into();
    }
    status
}

fn answer_status(rules: &mut Registration, status: &Value) {
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read");
    };
    rules.local_status_finished(
        &ticket,
        decode_local_status(&serde_json::to_vec(status).unwrap()).map_err(Into::into),
    );
}

fn holding(key: ApprovalKey) -> Registration {
    let mut rules = Registration::new(Keys {
        approval: Slot::Found(key),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    rules.observe_local_check(true);
    rules
}

fn registered(case: &Value) -> Registration {
    let sample = &case["local_registered_key"];
    let mut rules = holding(key(sample));
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    answer_status(&mut rules, &status_of(sample, Some(&computer)));
    rules
}

fn named(id: &str) -> Option<String> {
    (id == "example-project").then(|| "Example project".into())
}

fn workspace_named(id: &str) -> Option<String> {
    (id == "example-workspace").then(|| "Example workspace".into())
}

fn current<'a>(card: &'a Card, registration: &'a Registration) -> Current<'a> {
    Current {
        card: Some(card),
        paired: false,
        epoch: Some(EPOCH),
        advertised: Some(true),
        registration,
        project_name: &named,
        workspace_name: &workspace_named,
        naming: false,
        now_ms: NOW,
    }
}

/// A gate that has settled and holds a press for exactly `operation`.
fn pressed(operation: Operation) -> (Gate, Instant) {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(operation, Press::Direct, now).unwrap();
    (gate, now)
}

/// Gives back a recorded signature, or why there is none.
struct Recorded(Result<Vec<u8>, SignError>);

impl Signer for Recorded {
    fn sign(&self, _: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.0.clone()
    }
}

fn params(request: &AnswerRequest) -> Value {
    let body: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(body["method"], "consent.answer");
    body["params"].clone()
}

/// Presses, and gives back the signing job.
fn press(rules: &mut Rules, current: &Current<'_>) -> SigningJob {
    let prepared = rules.review(current).unwrap().prepare(NOW).unwrap();
    let (mut gate, at) = pressed(prepared.operation());
    rules.start(current, prepared, &mut gate, at).unwrap()
}

#[test]
fn the_statement_and_the_answer_are_the_samples_byte_for_byte_for_both_key_forms() {
    for name in ["local_p256_sec1_approve", "local_rsa2048_spki_approve"] {
        let case = case(name);
        let card = read(&card_of(&case));
        let registration = registered(&case);
        let current = current(&card, &registration);
        let mut rules = Rules::default();
        let prepared = rules.review(&current).unwrap().prepare(NOW).unwrap();
        assert_eq!(
            prepared.statement.as_bytes(),
            bytes(&case["answer"]["statement"]),
            "{name}"
        );
        let operation = prepared.operation();
        assert_eq!(operation.kind, "settings_card.approve");
        assert!(
            operation
                .choice
                .contains(case["card"]["plan_digest"].as_str().unwrap()),
            "the press names the plan"
        );
        let (mut gate, at) = pressed(operation);
        let job = rules.start(&current, prepared, &mut gate, at).unwrap();
        let signer = Recorded(Ok(bytes(&case["answer"]["signature_b64url"])));
        let request = rules.signed(&current, job.run(&signer)).unwrap();
        assert_eq!(
            params(&request),
            json!({
                "choiceId": "approve",
                "clientFeatures": features(),
                "elicitationId": "el_1",
                "expectedRound": 0,
                "statement": case["answer"]["statement"],
                "signature_b64url": case["answer"]["signature_b64url"],
            }),
            "{name}"
        );
    }
}

/// Each read of a card says when it was read. A settings card read again
/// before the check and again before its answer is the same card, and its
/// statement is the recorded one.
#[test]
fn a_card_read_again_at_another_time_is_approved_with_the_same_statement() {
    let case = case("local_p256_sec1_approve");
    let registration = registered(&case);
    let read_at = |at: i64| {
        let mut card = card_of(&case);
        card["servedAtMs"] = at.into();
        read(&card)
    };
    let cards = [read_at(NOW), read_at(NOW + 1), read_at(NOW + 9_000)];
    assert_eq!(cards[0], read(&card_of(&case)));
    assert_eq!(cards[0], cards[1]);
    let mut rules = Rules::default();
    let prepared = rules
        .review(&current(&cards[0], &registration))
        .unwrap()
        .prepare(NOW)
        .unwrap();
    assert_eq!(
        prepared.statement.as_bytes(),
        bytes(&case["answer"]["statement"])
    );
    let (mut gate, at) = pressed(prepared.operation());
    let job = rules
        .start(&current(&cards[1], &registration), prepared, &mut gate, at)
        .unwrap();
    let signer = Recorded(Ok(bytes(&case["answer"]["signature_b64url"])));
    let request = rules
        .signed(&current(&cards[2], &registration), job.run(&signer))
        .unwrap();
    assert_eq!(params(&request)["statement"], case["answer"]["statement"]);
}

#[test]
fn the_answers_are_approvals_own_samples() {
    let sample = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
    let approve = sample(fixture!("config-plan-local-v1.1/local-approve.json"));
    let decline = sample(fixture!("config-plan-local-v1.1/local-decline.json"));
    let card = read(&served());
    let sent = &approve["answer"]["params"];
    // The samples come from an app that doesn't ask for a plan's files yet.
    let as_recorded = |request: AnswerRequest| {
        let mut params = params(&request);
        assert_eq!(params["clientFeatures"], json!(features()));
        params["clientFeatures"] = json!([FEATURE]);
        params
    };
    let request = AnswerRequest::signed_settings(
        &card,
        sent["statement"].as_str().unwrap(),
        sent["signature_b64url"].as_str().unwrap(),
        Arc::new(()),
    );
    assert_eq!(as_recorded(request), *sent);
    // A decline goes unsigned, which Approvals takes on either route.
    let mut unsigned = decline["answer"]["params"].clone();
    unsigned.as_object_mut().unwrap().remove("statement");
    unsigned.as_object_mut().unwrap().remove("signature_b64url");
    let request = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
    assert_eq!(as_recorded(request), unsigned);
    // The statement this app makes has the members of the sample's local
    // one, and none of the paired one's.
    let members = |sample: &Value| -> Vec<String> {
        let statement: Value =
            serde_json::from_slice(&bytes(&sample["answer"]["params"]["statement"])).unwrap();
        statement.as_object().unwrap().keys().cloned().collect()
    };
    let case = case("local_p256_sec1_approve");
    let (card, registration) = (read(&card_of(&case)), registered(&case));
    let made = Rules::default()
        .review(&current(&card, &registration))
        .unwrap()
        .prepare(NOW)
        .unwrap();
    let made: Value = serde_json::from_str(&made.statement).unwrap();
    let made: Vec<String> = made.as_object().unwrap().keys().cloned().collect();
    assert_eq!(made, members(&approve));
    assert_eq!(made.len(), 9);
    let paired = sample(fixture!(
        "config-plan-local-v1.1/paired-kind-on-local-route.json"
    ));
    assert_ne!(made, members(&paired));
}

#[test]
fn an_unsigned_approval_and_a_signed_one_kept_for_later_are_never_made() {
    let card = read(&served());
    assert!(AnswerRequest::new(&card, "approve", Vec::new()).is_err());
    let signed = AnswerRequest::signed_settings(&card, "AA", "AA", Arc::new(()));
    let mut kept = consent::AnswerRequests::default();
    assert!(kept.keep(&card, Arc::new(signed)).is_err());
    assert!(kept.get(&card, "approve").is_none());
}

#[test]
fn the_capability_is_the_sample_and_only_approvals_can_declare_it() {
    let sample: Value =
        serde_json::from_str(fixture!("config-plan-local-v1.1/capability.json")).unwrap();
    assert_eq!(sample["capabilities"]["provides"], json!([CAPABILITY]));
    let declared = |module: &str, provides: &Value| {
        let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
            "module_id": module, "ready": true, "roles": [], "control_ops": [],
            "nonce_verified": true,
            "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
        }]}));
        crate::wire::health::ModuleNames::from_catalog(&catalog.unwrap()).settings_approval()
    };
    let provides = &sample["capabilities"]["provides"];
    assert_eq!(declared("cingulate", provides), Some(true));
    assert_eq!(declared("cingulate", &json!([])), Some(false));
    assert_eq!(declared("callosum", provides), Some(false));
    assert_eq!(
        crate::wire::health::ModuleNames::default().settings_approval(),
        None
    );
}

/// Each refused case of Connected Devices' samples is one this app can't
/// even make: the statement is never a paired one, never on a paired list,
/// and never signed by a key that isn't the registered one.
#[test]
fn a_replaced_key_and_either_statement_on_the_other_route_give_no_approval() {
    let replaced = case("local_key_replaced");
    let card = read(&card_of(&replaced));
    // This desktop still holds the key that was registered before.
    let mut registration = holding(key(&replaced["previous_local_key"]));
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    answer_status(
        &mut registration,
        &status_of(&replaced["local_registered_key"], Some(&computer)),
    );
    let on = current(&card, &registration);
    assert_eq!(standing(&on), Standing::Phone(Refusal::NotReady));
    assert!(Rules::default().review(&on).is_err());

    let elsewhere = case("local_statement_on_paired_route");
    let (card, registration) = (read(&card_of(&elsewhere)), registered(&elsewhere));
    let paired = Current {
        paired: true,
        ..current(&card, &registration)
    };
    assert_eq!(standing(&paired), Standing::Phone(Refusal::NotHere));
    assert_eq!(
        Rules::default().review(&paired).err(),
        Some(Refusal::NotHere)
    );

    // The signature over the paired statement doesn't verify over this one.
    let other = case("paired_statement_on_local_route");
    let (card, registration) = (read(&card_of(&other)), registered(&other));
    let on = current(&card, &registration);
    let mut rules = Rules::default();
    let job = press(&mut rules, &on);
    let signed = job.run(&Recorded(Ok(bytes(&other["answer"]["signature_b64url"]))));
    assert_eq!(
        rules.signed(&on, signed).err(),
        Some(Refusal::SignatureDoesNotVerify)
    );
}

fn sample() -> (Value, Registration) {
    let case = case("local_p256_sec1_approve");
    (card_of(&case), registered(&case))
}

fn recorded() -> Recorded {
    let case = case("local_p256_sec1_approve");
    Recorded(Ok(bytes(&case["answer"]["signature_b64url"])))
}

type Change = fn(&mut Value);

/// Every part of the card the press was made on, changed alone.
const CHANGES: [(&str, Change); 10] = [
    ("digest", |card| {
        card["configPlan"]["plan_digest"] = format!("sha256:{}", "0".repeat(64)).into();
    }),
    ("base revision", |card| {
        card["configPlan"]["base_revision"] = "8".into();
    }),
    ("round", |card| card["round"] = 1.into()),
    ("id", |card| card["elicitationId"] = "el_2".into()),
    ("value", |card| {
        card["configPlan"]["changes"][0]["new"] = "other".into();
    }),
    ("project", |card| {
        card["configPlan"]["changes"][0]["project_id"] = Value::Null;
        card["configPlan"]["changes"][0]["new_source"] = "user".into();
    }),
    // Not a part of what is signed, but of what the person read.
    ("words", |card| {
        let mut row = card["configPlan"]["changes"][0].clone();
        for (name, words) in [
            ("module_name", "Example"),
            ("title", "Another title"),
            ("from", "One"),
            ("to", "Another"),
        ] {
            row[name] = words.into();
        }
        card["fieldTexts"] = json!([row]);
    }),
    ("state", |card| card["state"] = "answered".into()),
    ("deadline", |card| card["expiresAtMs"] = NOW.into()),
    ("filing", |card| card["createdAtMs"] = 1.into()),
];

/// Changes made straight in the settings files wait on one card for as long as
/// it takes, so the card has no end and can be approved days later.
#[test]
fn a_card_without_an_end_can_be_approved_however_old_it_is() {
    let (served, registration) = sample();
    let mut open_ended = served.clone();
    open_ended.as_object_mut().unwrap().remove("expiresAtMs");
    let card = read(&open_ended);
    assert!(waits_for_an_answer(&card));
    assert!(!waits_for_an_answer(&read(&served)));

    let week_later = NOW + 7 * 24 * 60 * 60 * 1_000;
    let mut at = current(&card, &registration);
    at.now_ms = week_later;
    let mut rules = Rules::default();
    let prepared = rules.review(&at).unwrap().prepare(week_later).unwrap();
    let (mut gate, pressed_at) = pressed(prepared.operation());
    assert!(rules.start(&at, prepared, &mut gate, pressed_at).is_ok());

    // The same card with an end is over by then.
    let ends = read(&served);
    let mut late = current(&ends, &registration);
    late.now_ms = week_later;
    assert!(matches!(
        Rules::default().review(&late),
        Err(Refusal::NotPending)
    ));
}

#[test]
fn a_card_that_moves_between_the_press_and_the_check_asks_no_one_and_spends_the_press() {
    let (served, registration) = sample();
    for (what, change) in CHANGES {
        let before = read(&served);
        let mut moved = served.clone();
        change(&mut moved);
        let after = read(&moved);
        let mut rules = Rules::default();
        let prepared = rules
            .review(&current(&before, &registration))
            .unwrap()
            .prepare(NOW)
            .unwrap();
        let again = rules
            .review(&current(&before, &registration))
            .unwrap()
            .prepare(NOW)
            .unwrap();
        let (mut gate, at) = pressed(prepared.operation());
        assert!(
            rules
                .start(&current(&after, &registration), prepared, &mut gate, at)
                .is_err(),
            "{what}"
        );
        // The card coming back doesn't bring the press back with it.
        assert!(
            matches!(
                rules.start(&current(&before, &registration), again, &mut gate, at),
                Err(Refusal::Gate(_))
            ),
            "{what}"
        );
    }
}

#[test]
fn a_card_that_moves_during_the_check_sends_nothing_and_frees_its_round() {
    let (served, registration) = sample();
    for (what, change) in CHANGES {
        let before = read(&served);
        let mut moved = served.clone();
        change(&mut moved);
        let after = read(&moved);
        let mut rules = Rules::default();
        let job = press(&mut rules, &current(&before, &registration));
        assert_eq!(rules.round(&before), Some(RoundState::Checking));
        assert!(
            rules
                .signed(&current(&after, &registration), job.run(&recorded()))
                .is_err(),
            "{what}"
        );
        assert_eq!(rules.round(&before), None, "{what}");
    }
    // Withdrawn, on another connection, or no longer offered.
    let card = read(&served);
    let gone = Current {
        card: None,
        ..current(&card, &registration)
    };
    let elsewhere = Current {
        epoch: Some(EPOCH + 1),
        ..current(&card, &registration)
    };
    let withdrawn = Current {
        advertised: Some(false),
        ..current(&card, &registration)
    };
    let renamed = Current {
        project_name: &|_| Some("Another name".into()),
        ..current(&card, &registration)
    };
    for after in [gone, elsewhere, withdrawn, renamed] {
        let mut rules = Rules::default();
        let job = press(&mut rules, &current(&card, &registration));
        assert!(rules.signed(&after, job.run(&recorded())).is_err());
    }
}

/// A card that changes while the person is asked takes no second question
/// before the first has ended.
#[test]
fn one_check_at_a_time_for_a_card_even_when_it_changes() {
    let (served, registration) = sample();
    let before = read(&served);
    let mut moved = served.clone();
    moved["round"] = 1.into();
    let after = read(&moved);
    let mut rules = Rules::default();
    let job = press(&mut rules, &current(&before, &registration));
    let on = current(&after, &registration);
    assert_eq!(rules.review(&on).err(), Some(Refusal::RoundSpent));
    assert!(rules.signed(&on, job.run(&recorded())).is_err());
    assert!(rules.review(&on).is_ok());
}

#[test]
fn a_registration_read_differently_since_the_press_sends_nothing() {
    let (served, _) = sample();
    let card = read(&served);
    let case = case("local_p256_sec1_approve");
    let sample = &case["local_registered_key"];
    let first = statements()["computer"].as_str().unwrap().to_owned();
    let mut later = status_of(sample, Some(&first));
    later["registered_at_ms"] = 1_763_100_000_001_i64.into();
    let second = "02".repeat(32);
    for (what, statuses) in [
        ("another computer", vec![status_of(sample, Some(&second))]),
        ("no computer", vec![status_of(sample, None)]),
        ("registered again", vec![later]),
        (
            "turned off",
            vec![json!({"registered": false, "computer": first})],
        ),
        // Even back to what the press was made on.
        (
            "there and back",
            vec![
                status_of(sample, Some(&second)),
                status_of(sample, Some(&first)),
            ],
        ),
    ] {
        let mut registration = registered(&case);
        let mut rules = Rules::default();
        let job = press(&mut rules, &current(&card, &registration));
        for status in &statuses {
            answer_status(&mut registration, status);
        }
        assert_eq!(
            rules
                .signed(&current(&card, &registration), job.run(&recorded()))
                .err(),
            Some(Refusal::Changed),
            "{what}"
        );
    }
}

#[test]
fn a_declined_check_sends_nothing_and_a_new_press_may_follow() {
    let (served, registration) = sample();
    let card = read(&served);
    let on = current(&card, &registration);
    let mut rules = Rules::default();
    for why in [
        SignError::Cancelled,
        SignError::Unavailable,
        SignError::Failed,
    ] {
        let job = press(&mut rules, &on);
        assert_eq!(
            rules.signed(&on, job.run(&Recorded(Err(why)))).err(),
            Some(Refusal::Unsigned(why))
        );
        assert_eq!(rules.round(&card), None);
    }
}

#[test]
fn a_round_is_spent_once_whatever_came_back() {
    let (served, registration) = sample();
    let card = read(&served);
    let on = current(&card, &registration);
    let mut rules = Rules::default();
    let job = press(&mut rules, &on);
    // Meanwhile no other window can start one.
    assert_eq!(rules.review(&on).err(), Some(Refusal::RoundSpent));
    let request = rules.signed(&on, job.run(&recorded())).unwrap();
    assert_eq!(rules.round(&card), Some(RoundState::Sent));
    assert_eq!(rules.review(&on).err(), Some(Refusal::RoundSpent));
    rules.answered(&request);
    assert_eq!(rules.round(&card), Some(RoundState::Spent));
    assert_eq!(rules.review(&on).err(), Some(Refusal::RoundSpent));
    // An answer already spent can't be given back.
    rules.never_left(&request);
    assert_eq!(rules.round(&card), Some(RoundState::Spent));

    // One that never reached the connection leaves the round free.
    let mut rules = Rules::default();
    let job = press(&mut rules, &on);
    let request = rules.signed(&on, job.run(&recorded())).unwrap();
    rules.never_left(&request);
    assert_eq!(rules.round(&card), None);
    assert!(rules.review(&on).is_ok());
}

#[test]
fn a_status_that_doesnt_name_this_computer_offers_neither_approve_nor_set_up() {
    let (served, _) = sample();
    let card = read(&served);
    let case = case("local_p256_sec1_approve");
    let sample = &case["local_registered_key"];
    let long = "01".repeat(33);
    let upper = "AB".repeat(32);
    for computer in [None, Some(""), Some(HERE), Some(&*long), Some(&*upper)] {
        let mut registration = holding(key(sample));
        answer_status(&mut registration, &status_of(sample, computer));
        let on = current(&card, &registration);
        assert_eq!(standing(&on), Standing::Phone(Refusal::NotReady));
        assert_eq!(Rules::default().review(&on).err(), Some(Refusal::NotReady));
        let mut absent = json!({"registered": false});
        if let Some(computer) = computer {
            absent["computer"] = computer.into();
        }
        let mut registration = holding(key(sample));
        answer_status(&mut registration, &absent);
        assert_eq!(
            standing(&current(&card, &registration)),
            Standing::Phone(Refusal::NotReady)
        );
    }
}

#[test]
fn a_card_stands_where_the_registration_and_approvals_do() {
    let (served, registration) = sample();
    let card = read(&served);
    assert_eq!(standing(&current(&card, &registration)), Standing::Ready);
    let case = case("local_p256_sec1_approve");
    let sample = &case["local_registered_key"];
    let mut unread = holding(key(sample));
    assert_eq!(
        standing(&current(&card, &unread)),
        Standing::Registration(LocalState::Reading)
    );
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    answer_status(
        &mut unread,
        &json!({"registered": false, "computer": computer}),
    );
    assert_eq!(
        standing(&current(&card, &unread)),
        Standing::Registration(LocalState::Off)
    );
    for (advertised, expected) in [
        (Some(false), Standing::Phone(Refusal::NotOffered)),
        (None, Standing::Registration(LocalState::Reading)),
    ] {
        let on = Current {
            advertised,
            ..current(&card, &registration)
        };
        assert_eq!(standing(&on), expected);
        assert_eq!(
            Rules::default().review(&on).err(),
            Some(Refusal::NotOffered)
        );
    }
    let naming = Current {
        project_name: &|_| None,
        naming: true,
        ..current(&card, &registration)
    };
    assert_eq!(
        standing(&naming),
        Standing::Registration(LocalState::Reading)
    );
    assert!(Rules::default().review(&naming).is_err());
}

#[test]
fn a_plan_with_any_part_the_card_cant_show_is_never_approved_here() {
    let (served, registration) = sample();
    let refused = |what: &str, change: &dyn Fn(&mut Value), why: Unreadable| {
        let mut card = served.clone();
        change(&mut card);
        let card = read(&card);
        assert_eq!(
            standing(&current(&card, &registration)),
            Standing::Phone(Refusal::Unreadable(why)),
            "{what}"
        );
    };
    let plan = |name: &'static str, value: Value| {
        move |card: &mut Value| card["configPlan"][name] = value.clone()
    };
    let change = |name: &'static str, value: Value| {
        move |card: &mut Value| card["configPlan"]["changes"][0][name] = value.clone()
    };
    let apply = |name: &'static str, value: Value| {
        move |card: &mut Value| card["configPlan"]["apply"][name] = value.clone()
    };
    let top = |name: &'static str, value: Value| move |card: &mut Value| card[name] = value.clone();
    use Unreadable as U;
    refused("no plan", &top("configPlan", Value::Null), U::Plan);
    refused("new plan member", &plan("scope", json!("fleet")), U::Plan);
    refused(
        "digest",
        &plan("plan_digest", json!("sha256:00")),
        U::Digest,
    );
    refused(
        "bare digest",
        &plan("plan_digest", json!("ab".repeat(32))),
        U::Digest,
    );
    refused("number", &plan("base_revision", json!(7)), U::BaseRevision);
    refused(
        "word",
        &plan("base_revision", json!("seven")),
        U::BaseRevision,
    );
    refused("no changes", &plan("changes", json!([])), U::Change);
    refused("new change member", &change("scope", json!("x")), U::Change);
    refused("no module", &change("module_id", json!("")), U::Change);
    refused("no path", &change("path", Value::Null), U::Change);
    refused(
        "unknown effect",
        &change("apply", json!("reboot")),
        U::Change,
    );
    refused(
        "hidden value",
        &change("new", json!({"redacted": true})),
        U::Value,
    );
    refused(
        "hidden inside",
        &change("old", json!([{"redacted": true}])),
        U::Value,
    );
    refused("blank value", &change("new", json!("  ")), U::Value);
    refused(
        "reordered text",
        &change("new", json!("a\u{202e}b")),
        U::Value,
    );
    refused(
        "unseen character",
        &change("new", json!("a\u{200b}b")),
        U::Value,
    );
    refused(
        "a value taken away with nothing said of what follows",
        &change("new", Value::Null),
        U::Value,
    );
    refused(
        "a workspace's value",
        &change("new_source", json!("workspace")),
        U::Source,
    );
    refused(
        "a workspace's old value",
        &change("old_source", json!("workspace")),
        U::Source,
    );
    refused(
        "unknown source",
        &change("new_source", json!("fleet")),
        U::Source,
    );
    refused("no source", &change("new_source", Value::Null), U::Source);
    refused(
        "a project's value for no project",
        &change("project_id", Value::Null),
        U::Source,
    );
    refused(
        "a project without a name",
        &change("project_id", json!("other")),
        U::Project,
    );
    refused("apply missing", &plan("apply", Value::Null), U::Apply);
    refused(
        "a restart",
        &apply("modules", json!(["example-module"])),
        U::Apply,
    );
    refused(
        "a rollback",
        &apply("operation", json!("rollback")),
        U::Apply,
    );
    refused("back to", &apply("rollback_to", json!("6")), U::Apply);
    refused("a review", &apply("review", json!({"note": "x"})), U::Apply);
    refused("new apply member", &apply("force", json!(true)), U::Apply);
    refused(
        "another filer",
        &top("requesterLabel", json!("reserved:cingulate")),
        U::Card,
    );
    refused("no default", &top("default", Value::Null), U::Card);
    refused(
        "silence approves",
        &top("onExpiry", json!("allow")),
        U::Card,
    );
    refused("a list to pick from", &top("cardPicks", json!([])), U::Card);
    refused("text to type", &top("inputs", json!([{}])), U::Card);
    refused(
        "every computer",
        &top("appliesTo", json!("every_computer")),
        U::Card,
    );
    refused(
        "a third choice",
        &|card| {
            let options = card["options"].as_array_mut().unwrap();
            options.push(json!({"id": "always", "effect": "choose", "label": "Always"}));
        },
        U::Card,
    );

    // Taken away for the module's own default, which the card says.
    let mut removed = served.clone();
    removed["configPlan"]["changes"][0]["new"] = Value::Null;
    removed["configPlan"]["changes"][0]["new_source"] = "default".into();
    let removed = read(&removed);
    assert_eq!(standing(&current(&removed, &registration)), Standing::Ready);
}

#[test]
fn two_projects_of_one_name_cant_be_told_apart() {
    let (mut served, registration) = sample();
    let mut other = served["configPlan"]["changes"][0].clone();
    other["project_id"] = "second-project".into();
    served["configPlan"]["changes"]
        .as_array_mut()
        .unwrap()
        .push(other);
    let card = read(&served);
    let same = Current {
        project_name: &|_| Some("Example project".into()),
        ..current(&card, &registration)
    };
    assert_eq!(
        standing(&same),
        Standing::Phone(Refusal::Unreadable(Unreadable::Project))
    );
    let told = Current {
        project_name: &|id| Some(id.to_owned()),
        ..current(&card, &registration)
    };
    assert_eq!(standing(&told), Standing::Ready);
}

/* -------------------- plans of more than settings at once, from their samples */

fn later() -> Value {
    serde_json::from_str(fixture!("config-consent-v8.1/cases.json")).unwrap()
}

fn later_case(name: &str) -> Value {
    let samples = later();
    let mut case = samples["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()
        .clone();
    case["local_registered_key"] = samples["local_registered_key"].clone();
    case
}

#[test]
fn every_later_plan_is_signed_as_connected_devices_accepted_it() {
    let samples = later();
    let names: Vec<_> = samples["cases"].as_array().unwrap().iter().collect();
    assert_eq!(names.len(), 11);
    for name in names.iter().map(|case| case["name"].as_str().unwrap()) {
        let case = later_case(name);
        let (card, registration) = (read(&card_of(&case)), registered(&case));
        let on = current(&card, &registration);
        assert_eq!(standing(&on), Standing::Ready, "{name}");
        let mut rules = Rules::default();
        let job = press(&mut rules, &on);
        let signer = Recorded(Ok(bytes(&case["answer"]["signature_b64url"])));
        let sent = params(&rules.signed(&on, job.run(&signer)).unwrap());
        assert_eq!(sent["statement"], case["answer"]["statement"], "{name}");
    }
}

/// Every variation of the restarts and hidden values above that the card has
/// no words for.
#[test]
fn an_effect_the_card_has_no_words_for_stays_on_the_phone() {
    let refused = |name: &str, change: &dyn Fn(&mut Value), why: Unreadable| {
        let case = later_case(name);
        let mut card = card_of(&case);
        change(&mut card["configPlan"]);
        let (card, registration) = (read(&card), registered(&case));
        assert_eq!(
            standing(&current(&card, &registration)),
            Standing::Phone(Refusal::Unreadable(why)),
            "{name}: {:?}",
            card.plan
        );
    };
    use Unreadable as U;
    refused(
        "module_restart",
        &|plan| plan["other_sections"] = json!([]),
        U::Plan,
    );
    let module = |name: &'static str, value: Value| {
        move |plan: &mut Value| plan["apply"]["modules"][0][name] = value.clone()
    };
    for (name, value) in [
        ("transition", json!("daemon_restart")),
        ("transition", json!("live")),
        ("transition", json!("next_supervision")),
        ("waits_for_daemon_restart", json!(true)),
        ("waits_for_next_start", json!(true)),
        ("whole_generation", json!(false)),
        ("deferred_live_fields", json!(["/limit"])),
        ("explanation", json!("Something else happens too.")),
        ("module_id", json!("another-module")),
        ("scope", json!("fleet")),
    ] {
        refused("module_restart", &module(name, value), U::Apply);
    }
    refused(
        "module_restart",
        &|plan| {
            let mut other = plan["apply"]["modules"][0].clone();
            other["module_id"] = "another-module".into();
            plan["apply"]["modules"].as_array_mut().unwrap().push(other);
        },
        U::Apply,
    );
    // Hidden, with nothing changed that can be said or something more in it.
    refused(
        "credential_reference",
        &|plan| plan["changes"][0]["new"] = plan["changes"][0]["old"].clone(),
        U::Value,
    );
    refused(
        "credential_reference",
        &|plan| plan["changes"][0]["new"]["note"] = "x".into(),
        U::Value,
    );
}

/// A card without an end that is over although nobody answered it is no
/// "no": its changes go on waiting, and the page says so, on this computer's
/// list and a paired one's.
#[test]
fn a_card_that_ended_without_an_answer_never_reads_as_a_no() {
    use crate::wire::consent::{Answered, Approvals, EXPIRED_FIRST, Update, answered};

    let without_end = |mut card: Value| {
        card.as_object_mut().unwrap().remove("expiresAtMs");
        card
    };
    for (filed, waits) in [(without_end(served()), true), (served(), false)] {
        let mut over = filed.clone();
        over["state"] = "expired".into();
        let (filed, left) = (read(&filed), read(&over));
        for computer in [None, Some("mac-garden")] {
            let mut held = Approvals::default();
            let mut apply = |update| match computer {
                None => held.apply(update),
                Some(there) => held.apply_there(there, update),
            };
            apply(Update::All(vec![filed.clone()]));
            assert!(apply(Update::Changed(Box::new(left.clone()))));
            assert_eq!(held.ended_unanswered(&left.id), waits);
            held.apply(Update::Changed(Box::new(filed.clone())));
            assert!(!held.ended_unanswered(&left.id), "asked again");
        }
        // An answer that came too late says the same.
        let late = json!({"result": {"ok": false, "code": "conflict", "elicitation": over}});
        let (outcome, _) = answered(late.to_string().as_bytes()).unwrap();
        let words = if waits {
            ENDED_UNANSWERED
        } else {
            EXPIRED_FIRST
        };
        assert!(matches!(outcome, Answered::Closed(said) if said == words));
    }
}
