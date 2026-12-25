//! A Fonso's own request for a secret (fixtures/grant-card-alternatives-v1.1),
//! allowed for longer through the window's own grant driver: the duration
//! picks one of the card's prepared records, and one press asks the person
//! once and sends that record's one signature, or nothing at all.

use alfonso_approval_key::CheckOutcome;

use super::lost::GET;
use super::served::{answered_here, closes, idle, list_of, list_reply, review_of, settle_gate};
use super::signing::{Prompt, prompt};
use super::*;

/// A second after the card was filed.
const AT: i64 = 1_800_000_001_000;
const HOUR: &str = "16161616161616161616161616161616";
const LASTING: &str = "23232323232323232323232323232323";
const WORKERS: &str = "24242424242424242424242424242424";
const FEATURES: [&str; 4] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-alternatives",
];
const ALLOW: &str = "option-1";
const BOX: &str = "vault-also-workers";

fn recorded() -> Value {
    let mut suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-card-alternatives-v1.1/cases.json"
    ))
    .unwrap();
    suite["served"]["get"]["reply"]["result"].take()
}

/// The recorded card open with `duration` picked, its Allow drawn from the
/// record behind it, and every check held open.
fn picking(duration: &str) -> (Window, Arc<Recorder>, Prompt) {
    let record = recorded();
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    a.reply(GET, serde_json::to_vec(&json!({"result": record})).unwrap());
    let prompt = prompt(&mut w);
    pick(&mut w, &format!("vault-duration-{duration}"));
    let _ = crate::gate::take_authorized();
    (w, a, prompt)
}

/// Presses a duration or the box, and waits until Allow is offered again for
/// what is picked now.
fn pick(w: &mut Window, key: &str) {
    let before = drawn(w.state()).and_then(|drawn| drawn.allow);
    press(w, key);
    w.until("Allow for the new pick", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.allow != before)
    });
    w.rt.frame(1.);
    w.rt.frame(0.);
}

/// The record picked now; none while no record is behind what is picked.
fn picked(s: &App) -> Option<String> {
    let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
        panic!("the card is open")
    };
    let (id, by_person) = opened.offered_record(s).unwrap();
    by_person.then(|| id.to_owned())
}

fn asked(w: &mut Window, prompt: &Prompt) {
    w.until("the one check", |s| {
        prompt.asked() == 1 && drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Waiting))
    });
    w.rt.frame(0.);
}

/// Each longer choice asks the person once and sends one answer: the choice's
/// ID, and exactly the one signature of its record.
#[test]
fn a_longer_duration_asks_once_and_sends_its_records_one_signature() {
    for (duration, workers, grant_id) in [
        ("For an hour", false, HOUR),
        ("Until you revoke it", false, LASTING),
        ("Until you revoke it", true, WORKERS),
    ] {
        let (mut w, a, prompt) = picking(duration);
        assert_eq!(rect_of(&w.rt, BOX).is_some(), grant_id != HOUR);
        if workers {
            assert_eq!(picked(w.state()).as_deref(), Some(LASTING));
            pick(&mut w, BOX);
        }
        assert_eq!(picked(w.state()).as_deref(), Some(grant_id));
        let choice = format!("grant:{grant_id}");
        a.reply_when(ANSWER, json!({}), answered_here(&recorded(), &choice, AT));
        press(&mut w, ALLOW);
        asked(&mut w, &prompt);
        assert!(answers(&a).is_empty(), "nothing is sent before the check");
        assert!(rect_of(&w.rt, ALLOW).is_some(), "Allow keeps its place");
        prompt.answer(CheckOutcome::Approved);
        closes(&mut w, "the accepted answer closes the card");
        idle(&mut w);
        assert_eq!(prompt.asked(), 1, "{duration}");
        let sent = answers(&a);
        let [answer] = &sent[..] else {
            panic!("one answer: {sent:?}")
        };
        assert_eq!(answer["choiceId"], choice.as_str());
        assert_eq!(answer["clientFeatures"], json!(FEATURES));
        assert_eq!(answer.as_object().unwrap().len(), 4, "{answer}");
        let [signed] = &answer["grantSignatures"].as_array().unwrap()[..] else {
            panic!("one signature: {answer}")
        };
        assert_eq!(signed["grant_id"], grant_id);
        assert_eq!(signed["signer"], w.approval.as_str());
        let spent = crate::gate::take_authorized();
        assert_eq!(spent.len(), 1, "one press spent");
        assert!(spent[0].choice.contains(grant_id), "{:?}", spent[0]);
    }
}

/// While the person is asked nothing on the card can change what they are
/// asked about, and turning the check down sends nothing and leaves the card
/// as it was.
#[test]
fn a_check_turned_down_sends_nothing_and_leaves_the_pick() {
    let (mut w, a, prompt) = picking("For an hour");
    press(&mut w, ALLOW);
    asked(&mut w, &prompt);
    press(&mut w, "vault-duration-Once");
    prompt.answer(CheckOutcome::CancelledOrDeclined);
    w.until("Allow again", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some())
    });
    idle(&mut w);
    assert!(answers(&a).is_empty());
    assert!(rect_of(&w.rt, ALLOW).is_some());
    assert_eq!(picked(w.state()).as_deref(), Some(HOUR));
}

/// A card that changed while the person was asked sends nothing.
#[test]
fn a_card_that_changed_during_the_check_sends_nothing() {
    let (mut w, a, prompt) = picking("For an hour");
    press(&mut w, ALLOW);
    asked(&mut w, &prompt);
    let mut changed = recorded();
    changed["expiresAtMs"] = json!(1_800_000_200_000_i64);
    let changed = list_of(&changed);
    w.rt.update(|s, _| {
        list_reply(s, Some(A), &changed);
    });
    prompt.answer(CheckOutcome::Approved);
    idle(&mut w);
    assert!(answers(&a).is_empty());
}

/// A card whose options and records don't belong together says that it can't be
/// checked, and takes only the plain Decline.
#[test]
fn an_unreadable_card_takes_only_its_decline() {
    let mut record = recorded();
    record["options"][0]["id"] = json!("week");
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), answered_here(&record, "decline", AT));
    w.until("only Decline", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_none() && drawn.decline.is_some())
    });
    settle_gate(&mut w);
    assert!(rect_of(&w.rt, "permission-unreviewable").is_some());
    assert!(rect_of(&w.rt, ALLOW).is_none());
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 0);
    let sent = answers(&a);
    assert_eq!(
        sent,
        [json!({
            "elicitationId": "el_1",
            "choiceId": "decline",
            "clientFeatures": FEATURES,
        })]
    );
}
