use std::cell::RefCell;
use std::future::{Ready, ready};

use cortexkit_fleet_records::{Record, Signer as Device, signing_input};
use p256::ecdsa::{Signature, SigningKey as P256, signature::Signer as _};
use serde_json::json;
use subc_control::config::ConfigControlResponse;
use subc_protocol::ErrorBody;

use super::sample::renewal;
use super::*;
use crate::approval_registration::{ApprovalKey, Keys, LocalAction, LocalTarget, Slot};
use crate::gate::Press;
use crate::wire::paired_approval::{local::decode_local_status, registration::ApprovalPublicKey};
use crate::wire::setting_status::SigningInput;
use crate::wire::setting_status::renewal::{Page, gather, joined};

fn recorded(name: &str) -> Value {
    let all: Value =
        serde_json::from_str(fixture!("fleet-renew-v1-pretag/fleet-renew.json")).unwrap();
    all[name].clone()
}

/// A recorded reply as the client decodes it.
fn page(name: &str) -> Page {
    match serde_json::from_value(recorded(name)).unwrap() {
        ConfigControlResponse::FleetRenew { renewals, next } => (renewals, next),
        other => panic!("another reply: {other:?}"),
    }
}

/// CortexKit as recorded: each request gets the reply recorded for it.
fn answer(
    asked: &RefCell<Vec<Value>>,
    signer: String,
    after: Option<String>,
) -> Ready<Result<Page, CallError>> {
    let mut request = json!({"op": "config.fleet_renew", "signer": signer});
    if let Some(after) = after {
        request["after"] = after.into();
    }
    asked.borrow_mut().push(request.clone());
    let (_, reply) = [
        ("request", "reply"),
        ("next_request", "next_reply"),
        ("empty_request", "empty_reply"),
    ]
    .into_iter()
    .find(|(asks, _)| recorded(asks) == request)
    .unwrap_or_else(|| panic!("never recorded: {request}"));
    ready(Ok(page(reply)))
}

async fn gathered(signers: &[&str]) -> (Vec<ConfigFleetRenewal>, Vec<Value>) {
    let asked = RefCell::default();
    let signers: Vec<String> = signers
        .iter()
        .map(|name| recorded(name)["signer"].as_str().unwrap().to_owned())
        .collect();
    let rows = gather(&signers, |signer, after| answer(&asked, signer, after)).await;
    (rows.unwrap(), asked.into_inner())
}

fn pointers(rows: &[ConfigFleetRenewal]) -> Vec<&str> {
    rows.iter().map(|row| row.pointer.as_str()).collect()
}

#[tokio::test]
async fn every_page_of_every_replaced_key_is_read() {
    let (rows, asked) = gathered(&["request", "empty_request"]).await;
    assert_eq!(pointers(&rows), ["/limit", "/note"]);
    assert_eq!(
        asked,
        ["request", "next_request", "empty_request"].map(recorded)
    );
}

#[tokio::test]
async fn a_key_that_signed_nothing_gives_no_settings() {
    let (rows, _) = gathered(&["empty_request"]).await;
    assert!(rows.is_empty());
    let mut step = Step::unread();
    assert!(step.begin_read(1));
    let round = Round::new(
        joined([rows]),
        &BTreeSet::new(),
        &registration(),
        &|_, _, _| true,
    )
    .unwrap();
    assert!(step.read_finished(1, Ok(round)));
    assert!(step.over() && step.round().is_none());
}

#[tokio::test]
async fn an_older_service_and_a_failed_page_leave_no_half_a_list() {
    let signers = ["key".to_owned()];
    for (code, why) in [
        ("unknown_control_op", Unread::NotOffered),
        ("fleet_unavailable", Unread::Failed),
    ] {
        let read = gather(&signers, |_, after| {
            ready(match after {
                None => Ok(page("reply")),
                Some(_) => Err(CallError::Module(ErrorBody::new(code, "no"))),
            })
        });
        assert_eq!(read.await, Err(why), "{code}");
    }
    // Pages that lead back to one another end as a failure.
    let read = gather(&signers, |_, _| ready(Ok(page("reply"))));
    assert_eq!(read.await, Err(Unread::Failed));
}

#[test]
fn computers_that_name_one_setting_give_it_once_as_the_newest() {
    let older = page("reply").0;
    let mut newer = older.clone();
    newer[0].plan.record["generation"] = json!(9);
    for answers in [
        [older.clone(), newer.clone(), page("next_reply").0],
        [newer.clone(), page("next_reply").0, older.clone()],
    ] {
        let rows = joined(answers);
        assert_eq!(pointers(&rows), ["/limit", "/note"]);
        assert_eq!(rows[0].plan.record["generation"], 9);
    }
}

fn secret() -> P256 {
    P256::from_slice(&[42; 32]).unwrap()
}

fn registration() -> Registration {
    let point = secret().verifying_key().to_encoded_point(false);
    let point = point.as_bytes().try_into().unwrap();
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap();
    let status = json!({"registered": true, "registered_at_ms": 100,
        "fingerprint": hex::encode(key.fingerprint())});
    let mut rules = Registration::new(Keys {
        approval: Slot::Found(key),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: "1".repeat(32),
        epoch: 7,
    }));
    rules.observe_local_check(true);
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read");
    };
    let status = decode_local_status(&serde_json::to_vec(&status).unwrap());
    rules.local_status_finished(&ticket, status.map_err(Into::into));
    rules
}

fn made(count: u32) -> Vec<ConfigFleetRenewal> {
    let one = |at| renewal("a", &format!("/limit-{at:03}"), json!(at), at, 200).unwrap();
    joined([(1..=count).map(one).collect()])
}

fn step(count: u32, rules: &Registration) -> Step {
    Step::of(Round::new(made(count), &BTreeSet::new(), rules, &|_, _, _| true).unwrap())
}

/// The key, signing whatever it is asked to and noting each text.
#[derive(Default)]
struct Key {
    texts: RefCell<Vec<Vec<u8>>>,
    wrong: bool,
}

impl Signer for Key {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.texts.borrow_mut().push(input.as_bytes().to_vec());
        let text = if self.wrong {
            b"other"
        } else {
            input.as_bytes()
        };
        let signature: Signature = secret().sign(text);
        let signature = signature.normalize_s().unwrap_or(signature);
        Ok(signature.to_der().as_bytes().to_vec())
    }
}

/// Presses Confirm as it stands in `step`.
fn press(step: &mut Step, rules: &Registration) -> SigningJob {
    let drawn = step.operation(rules).unwrap();
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(drawn.clone(), Press::Direct, now).unwrap();
    step.press(&drawn, rules, &mut gate, now).unwrap()
}

fn sent(step: &mut Step, rules: &Registration) -> Vec<Publication> {
    let result = press(step, rules).run(&Key::default(), false);
    step.signed(result, rules).unwrap()
}

#[test]
fn one_signature_covers_a_list_only_where_every_computer_reads_it() {
    let rules = registration();
    // The library takes no longer list than a round's longest.
    assert_eq!(AT_ONCE, cortexkit_fleet_records::MAX_DIGESTS);
    let cases = [(10, true, 1), (10, false, 10), (1, true, 1), (64, true, 1)];
    for (count, all_read_lists, expected) in cases {
        let mut step = step(count, &rules);
        let key = Key::default();
        let signed = press(&mut step, &rules).run(&key, all_read_lists);
        let calls = step.signed(signed, &rules).unwrap();
        assert_eq!(key.texts.borrow().len(), expected);
        assert_eq!(calls.len(), count as usize);
        let mut seen: Vec<_> = step
            .round()
            .unwrap()
            .settings
            .iter()
            .map(|row| row.plan.record_key().digest().to_owned())
            .collect();
        seen.sort_unstable();
        for call in &calls {
            let body: Value = serde_json::from_slice(&call.request.2).unwrap();
            let list = body["params"].get("digests");
            if count > 1 && expected == 1 {
                assert_eq!(list, Some(&json!(seen)));
            } else {
                assert!(list.is_none());
            }
        }
    }
}

#[test]
fn declining_the_list_does_not_try_separate_signatures_or_publish() {
    struct Declines(RefCell<usize>);
    impl Signer for Declines {
        fn sign(&self, _: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            *self.0.borrow_mut() += 1;
            Err(SignError::Failed)
        }
    }
    let rules = registration();
    let mut step = step(10, &rules);
    let signer = Declines(RefCell::new(0));
    let signed = press(&mut step, &rules).run(&signer, true);
    assert_eq!(step.signed(signed, &rules).err(), Some(Refusal::NotSigned));
    assert_eq!(*signer.0.borrow(), 1);
}

fn published(step: &Step, at: usize) -> Vec<u8> {
    let settings = step.round().unwrap().settings();
    let id = settings[at].plan.record_key().id();
    serde_json::to_vec(&json!({"result": {"outcome": "published", "record_id": id}})).unwrap()
}

/// The recorded records themselves are what is signed, each by itself, and
/// what goes out holds their very bytes.
#[tokio::test]
async fn the_recorded_records_are_signed_and_sent_byte_for_byte() {
    let rules = registration();
    let (rows, _) = gathered(&["request"]).await;
    let mut step =
        Step::of(Round::new(joined([rows]), &BTreeSet::new(), &rules, &|_, _, _| true).unwrap());
    let settings = step.round().unwrap().settings();
    assert_eq!(settings[0].value, 9);
    assert_eq!(settings[1].value, "shared");
    let drawn = step.operation(&rules).unwrap();
    assert_eq!(drawn.kind, KIND);
    let fingerprint = drawn.choice;
    let key = Key::default();
    let result = press(&mut step, &rules).run(&key, false);
    let calls = step.signed(result, &rules).unwrap();
    let texts = key.texts.into_inner();
    assert_eq!((calls.len(), texts.len()), (2, 2));
    for ((call, name), text) in calls.iter().zip(["reply", "next_reply"]).zip(&texts) {
        let row = &recorded(name)["renewals"][0];
        let record = Record::decode(&serde_jcs::to_vec(&row["record"]).unwrap()).unwrap();
        let device = Device::Device {
            fingerprint: fingerprint.clone(),
        };
        assert_eq!(*text, signing_input(&record, &device));
        let body: Value = serde_json::from_slice(&call.request.2).unwrap();
        assert_eq!(body["method"], "fleet.setting_publish");
        assert_eq!(body["params"]["record_b64url"], row["record_b64url"]);
        assert_eq!(body["params"]["payload_b64url"], row["payload_b64url"]);
        assert_eq!(body["params"]["signer"], fingerprint);
    }
}

/// A row whose bytes aren't what its readable half says is never offered, and
/// keeps the step from counting as done.
#[test]
fn a_record_that_says_two_things_is_left_out() {
    let rules = registration();
    let mut rows = made(2);
    rows[0].plan.record["generation"] = json!(3);
    let mut step = Step::of(Round::new(rows, &BTreeSet::new(), &rules, &|_, _, _| true).unwrap());
    assert_eq!(step.round().unwrap().waiting(), 1);
    let calls = sent(&mut step, &rules);
    let reply = published(&step, 0);
    let Next::Over(outcome) = step.answered(calls[0].at, Ok(&reply)) else {
        panic!("the one call was answered");
    };
    assert_eq!((outcome.left, outcome.done), (0, false));
}

#[test]
fn a_press_names_every_ticked_record_and_nothing_else() {
    let rules = registration();
    let mut step = step(3, &rules);
    let whole = step.operation(&rules).unwrap();
    assert!(step.toggle(1));
    let two = step.operation(&rules).unwrap();
    assert_eq!(whole.target.split(',').count(), 3);
    assert_eq!(two.target.split(',').count(), 2);
    // A press drawn before the tick changed signs nothing, and is spent.
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(whole.clone(), Press::Direct, now).unwrap();
    let refused = step.press(&whole, &rules, &mut gate, now).err();
    assert_eq!(refused, Some(Refusal::Changed));
    let calls = sent(&mut step, &rules);
    assert_eq!(calls.iter().map(|one| one.at).collect::<Vec<_>>(), [0, 2]);
    assert!(!step.toggle(0), "what is on its way stays as it is");
}

#[test]
fn nothing_ticked_is_nothing_to_sign() {
    let rules = registration();
    let mut step = step(1, &rules);
    step.toggle(0);
    assert_eq!(step.operation(&rules), Err(Refusal::NothingTicked));
}

#[test]
fn a_wrong_signature_or_a_closed_dialog_sends_nothing() {
    let rules = registration();
    let mut step = step(2, &rules);
    let wrong = Key {
        wrong: true,
        ..Key::default()
    };
    let result = press(&mut step, &rules).run(&wrong, false);
    assert_eq!(step.signed(result, &rules).err(), Some(Refusal::NotSigned));
    step.refused(Refusal::NotSigned);
    assert!(step.ready() && step.note() == Some(Note::NotSigned));

    // Covered while the person was asked: the key signs nothing.
    let job = press(&mut step, &rules);
    assert!(step.put_aside());
    let key = Key::default();
    let result = job.run(&key, false);
    assert!(key.texts.borrow().is_empty());
    assert_eq!(step.signed(result, &rules).err(), Some(Refusal::Changed));
}

#[test]
fn another_key_ends_what_was_read_for_the_one_before() {
    let mut rules = registration();
    let mut step = step(2, &rules);
    assert!(!step.compare(&rules));
    rules.observe_local_target(None);
    assert_eq!(step.operation(&rules), Err(Refusal::Changed));
    assert!(step.compare(&rules) && step.reading());
}

#[test]
fn sixty_four_go_at_once_and_the_rest_is_read_anew() {
    let rules = registration();
    let mut step = step(70, &rules);
    let round = step.round().unwrap();
    assert_eq!((round.settings().len(), round.later()), (AT_ONCE, 6));
    assert_eq!(round.waiting(), 70);
    let calls = sent(&mut step, &rules);
    assert_eq!(calls.len(), AT_ONCE);
    for call in &calls[1..] {
        let reply = published(&step, call.at);
        assert_eq!(step.answered(call.at, Ok(&reply)), Next::Wait);
    }
    let reply = published(&step, 0);
    let Next::Over(outcome) = step.answered(0, Ok(&reply)) else {
        panic!("every call was answered");
    };
    assert_eq!((outcome.left, outcome.later, outcome.done), (0, 6, false));
    assert_eq!(outcome.confirmed.len(), AT_ONCE);
    assert!(step.due(), "the second round");
}

#[test]
fn what_was_taken_out_is_not_offered_again_and_does_not_hold_the_end_up() {
    let rules = registration();
    let mut step = step(2, &rules);
    step.toggle(1);
    let calls = sent(&mut step, &rules);
    let reply = published(&step, 0);
    let Next::Over(outcome) = step.answered(calls[0].at, Ok(&reply)) else {
        panic!("the one call was answered");
    };
    assert!(outcome.done && step.over());
    let alone: BTreeSet<String> = outcome.left_alone.into_iter().collect();
    let round = Round::new(made(2), &alone, &rules, &|_, _, _| true).unwrap();
    assert_eq!(round.waiting(), 1);
    assert_eq!(round.settings()[0].pointer, "/limit-001");
}

/// A lost answer leads to one read of what this computer holds. A record of
/// ours there did arrive; anything else stays to be confirmed by a new press.
#[test]
fn a_lost_answer_is_looked_for_and_never_counts_by_itself() {
    let rules = registration();
    for found in [true, false] {
        let mut step = step(2, &rules);
        let calls = sent(&mut step, &rules);
        let error = CallError::OutcomeUnknown("the reply was lost".into());
        assert_eq!(step.answered(calls[0].at, Err(&error)), Next::Wait);
        let reply = published(&step, 1);
        assert_eq!(step.answered(calls[1].at, Ok(&reply)), Next::Prove);
        let setting = &step.round().unwrap().settings()[0];
        let key = setting.plan.record_key();
        let rows: Vec<ConfigFleetSubject> = serde_json::from_value(json!([{
            "module_id": "a", "pointer": setting.pointer, "subject_key": setting.subject,
            "record_id": key.id(), "record_digest": key.digest(), "generation": 2,
            "state": "applied", "overridden": []
        }]))
        .unwrap();
        let Next::Over(outcome) = step.proved(found.then_some(&rows)) else {
            panic!("one read settles it");
        };
        assert_eq!((outcome.left, outcome.done), (usize::from(!found), found));
        assert_eq!(step.over(), found);
        assert_eq!(step.note(), (!found).then_some(Note::Left(1)));
        assert_eq!(step.answered(0, Err(&error)), Next::Wait, "nothing waits");
    }
}

/// What the app has no words for is no row anybody could tick. It is counted,
/// waits for nobody, and the replaced key is kept for an app that knows it.
#[test]
fn a_setting_without_words_is_never_offered() {
    let rules = registration();
    let round = Round::new(made(3), &BTreeSet::new(), &rules, &|_, pointer, _| {
        !pointer.ends_with('1')
    })
    .unwrap();
    assert_eq!((round.settings().len(), round.unshown()), (2, 1));
    assert_eq!(round.waiting(), 2);
    let none = Round::new(made(2), &BTreeSet::new(), &rules, &|_, _, _| false).unwrap();
    assert_eq!((none.waiting(), none.unshown()), (0, 2));
}
