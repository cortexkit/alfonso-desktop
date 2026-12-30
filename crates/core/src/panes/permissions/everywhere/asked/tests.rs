use serde_json::{Value, json};

use super::super::tests::{read, row};
use super::*;
use crate::permission_sign::samples::{FOUR, four, lift_alone, list_for, list_of, recorded};

const EPOCH: u64 = 3;

fn module(id: &str) -> String {
    format!("Module {id}")
}

fn at(ms: i64) -> String {
    crate::clock::from_minute(ms, 0, crate::clock::Zone::Utc)
}

fn view(asked: &Asked) -> AskedView {
    asked.view(CanSign::Yes, &module, &at)
}

fn words(view: &AskedView) -> Vec<&str> {
    let sentences = view.groups.iter().flat_map(|group| &group.sentences);
    sentences.map(|one| one.words.as_str()).collect()
}

fn note(asked: &Asked) -> Option<String> {
    view(asked).note.map(|note| note.words)
}

/// The dialog for the rows `pressed` of the recorded exchange `asked`, and
/// the list they stand in.
fn open(action: Action, exchange: &Value, pressed: &[&str]) -> (Asked, Inventory) {
    let inventory = read(&list_for(exchange));
    let pressed: Vec<RowId> = pressed.iter().map(|id| row(id)).collect();
    (Asked::new(action, &pressed, &inventory).unwrap(), inventory)
}

fn answer(asked: &mut Asked, reply: &Value) {
    let (number, targets) = asked.begin_read().expect("it is to be prepared");
    let body = serde_json::to_vec(reply).unwrap();
    let answer = prepare::read(asked.action(), targets, EPOCH, Ok(&body));
    assert!(asked.read_finished(number, answer));
}

#[test]
fn a_row_is_confirmed_with_the_whole_record_it_belongs_to() {
    let one = recorded("confirm", "/one_permission/prepare");
    let (mut asked, _) = open(Action::Confirm, &one, &["mail-1-agent-cedar"]);
    assert_eq!(view(&asked).title, "Confirm this permission?");
    assert_eq!(note(&asked).as_deref(), Some(PREPARING));
    assert!(!view(&asked).main.unwrap().ready);
    answer(&mut asked, &one["reply"]);
    let shown = view(&asked);
    assert_eq!(shown.after, Some(IT_COUNTS));
    assert_eq!((shown.together, shown.note), (None, None));
    assert_eq!(shown.groups[0].computers, "Studio and Laptop");
    assert!(shown.main.unwrap().ready);

    let pair = recorded("confirm", "/several_rows_of_one_record/prepare");
    let (mut asked, _) = open(Action::Confirm, &pair, &["mail-2-agent-cedar"]);
    answer(&mut asked, &pair["reply"]);
    let more = view(&asked);
    assert_eq!(more.title, "Confirm 2 permissions?");
    assert_eq!(more.together, Some("These belong together."));
    assert_eq!(more.after, Some(THEY_COUNT));
    assert_eq!(
        words(&more),
        [
            "Cedar may send email with Gmail to anna@example.com.",
            "Marble may send email with Gmail to anna@example.com."
        ]
    );
    // Both rows of the record pressed: nothing stands there unasked.
    let (mut asked, _) = open(Action::Confirm, &pair, &FOUR[2..]);
    answer(&mut asked, &pair["reply"]);
    assert_eq!(view(&asked).together, None);
    assert_eq!(words(&view(&asked)).len(), 2);
}

#[test]
fn rows_that_changed_leave_and_the_rest_is_prepared_and_pressed_again() {
    let exchange = four();
    let (mut asked, _) = open(Action::Confirm, &exchange, &FOUR);
    let refused = json!({"outcome": "refused", "code": "row_changed",
        "targets": [{"module": "plexus", "id": FOUR[2]}, {"module": "plexus", "id": FOUR[3]}]});
    answer(&mut asked, &refused);
    let shown = view(&asked);
    assert_eq!(shown.title, "Confirm 2 permissions?");
    assert_eq!(
        shown.left_out,
        ["2 of them changed meanwhile and aren\u{2019}t in here any more."]
    );
    assert!(!shown.main.unwrap().ready, "the rest isn't prepared yet");
    answer(
        &mut asked,
        &recorded("confirm", "/two_records/prepare/reply"),
    );
    assert!(view(&asked).main.unwrap().ready);
    assert_eq!(asked.rows(), [row(FOUR[0]), row(FOUR[1])]);

    // The list shows another record for one, then nothing of the other.
    let one = recorded("confirm", "/one_permission/prepare");
    assert!(asked.compare(Some(&read(&list_for(&one))), Some(EPOCH)));
    let shown = view(&asked);
    assert_eq!(shown.title, "Confirm this permission?");
    assert_eq!(
        shown.left_out,
        ["3 of them changed meanwhile and aren\u{2019}t in here any more."]
    );
    assert!(asked.ready().is_none(), "what was prepared is gone");
    assert!(asked.compare(Some(&read(&list_of(&[]))), Some(EPOCH)));
    let shown = view(&asked);
    assert_eq!(shown.title, "Confirm 4 permissions?");
    assert_eq!(
        shown.left_out,
        ["All of them changed meanwhile. Nothing was signed."]
    );
    assert!(shown.groups.is_empty() && shown.main.is_none() && shown.after.is_none());
    assert!(asked.begin_read().is_none());
}

#[test]
fn a_module_that_cannot_prepare_its_rows_is_named() {
    for (code, count, line) in [
        (
            "module_unreachable",
            1,
            "1 of them isn\u{2019}t in here any more. Module plexus doesn\u{2019}t answer right \
             now.",
        ),
        (
            "module_unreachable",
            2,
            "2 of them aren\u{2019}t in here any more. Module plexus doesn\u{2019}t answer right \
             now.",
        ),
        (
            "not_a_provider",
            4,
            "Module plexus needs an update before this can be done here. Nothing was signed.",
        ),
        (
            "record_not_ready",
            4,
            "You can take this back in a moment. Nothing was signed.",
        ),
        (
            "record_not_ready",
            1,
            "1 of them isn\u{2019}t in here any more. You can take this back in a moment.",
        ),
    ] {
        let (mut asked, _) = open(Action::Confirm, &four(), &FOUR);
        let rows = FOUR[..count].iter();
        let rows: Vec<Value> = rows
            .map(|id| json!({"module": "plexus", "id": id}))
            .collect();
        let refused = json!({"outcome": "refused", "code": code, "targets": rows});
        answer(&mut asked, &refused);
        assert_eq!(view(&asked).left_out, [line]);
    }
}

/// The recorded "no" is dated two hours and ten seconds ahead: 02:00:10.
#[test]
fn a_no_from_a_wrong_clock_says_from_when_it_can_be_taken_back() {
    let case = recorded("refusals", "/prepare_a_lift_of_a_denial_dated_ahead");
    let (mut asked, _) = open(Action::Lift, &case, &["no-4"]);
    answer(&mut asked, &case["reply"]);
    assert_eq!(
        view(&asked).left_out,
        [
            "The device that didn\u{2019}t allow this has a wrong clock. You can take it back from \
             02:01. Nothing was signed."
        ]
    );
}

#[test]
fn what_was_prepared_goes_with_its_connection_or_once_covered() {
    let one = recorded("confirm", "/one_permission/prepare");
    let (mut asked, inventory) = open(Action::Confirm, &one, &[FOUR[0]]);
    answer(&mut asked, &one["reply"]);
    assert!(
        !asked.compare(Some(&inventory), Some(EPOCH)),
        "nothing changed"
    );
    assert!(!asked.compare(None, Some(EPOCH)));
    for at in [None, Some(EPOCH + 1)] {
        assert!(asked.compare(Some(&inventory), at));
        assert!(asked.ready().is_none());
        assert_eq!(note(&asked).as_deref(), Some(PREPARING));
        answer(&mut asked, &one["reply"]);
    }
    assert!(asked.put_aside());
    assert!(asked.ready().is_none());
    // An answer that was already on its way then is for nobody.
    let (number, _) = asked.begin_read().unwrap();
    asked.put_aside();
    assert!(!asked.read_finished(number, Err(prepare::Refusal::Failed)));
    answer(&mut asked, &one["reply"]);

    // The person is being asked: the signature isn't wanted any more.
    let opening = Arc::new(());
    asked.check_started(opening.clone(), false);
    assert_eq!(note(&asked).as_deref(), Some(WAITING));
    assert_eq!(Arc::strong_count(&opening), 2);
    assert!(asked.compare(Some(&inventory), None));
    assert_eq!(Arc::strong_count(&opening), 1);
    assert!(asked.checking().is_none());
    assert_eq!(note(&asked).as_deref(), Some(CHANGED));
}

#[test]
fn each_way_a_press_ends_says_so_in_its_own_words() {
    let one = recorded("confirm", "/one_permission/prepare");
    let pressed = || {
        let (mut asked, _) = open(Action::Confirm, &one, &[FOUR[0]]);
        answer(&mut asked, &one["reply"]);
        asked.check_started(Arc::new(()), false);
        asked
    };
    for (why, words) in [
        (Refusal::Unsigned(SignError::Cancelled), DECLINED_APPROVAL),
        (Refusal::Unsigned(SignError::Unavailable), CANT_CONFIRM_NOW),
        (Refusal::Unsigned(SignError::NoPassword), NO_PASSWORD),
        (Refusal::Unsigned(SignError::Failed), NOT_SIGNED),
        (Refusal::SignatureDoesNotVerify, NOT_SIGNED),
        (Refusal::NoKey, NOT_SET_UP),
    ] {
        let mut asked = pressed();
        asked.refused(why);
        assert_eq!(note(&asked).as_deref(), Some(words), "{why:?}");
        assert!(
            view(&asked).main.unwrap().ready,
            "the person can press again"
        );
    }
    let mut asked = pressed();
    asked.refused(Refusal::Changed);
    assert_eq!(note(&asked).as_deref(), Some(CHANGED));
    assert!(
        !view(&asked).main.unwrap().ready,
        "it is prepared again first"
    );

    for (outcome, words) in [(Outcome::Refused, REFUSED), (Outcome::NotSent, NOT_SENT)] {
        let mut asked = pressed();
        asked.sending();
        assert_eq!(note(&asked).as_deref(), Some(SENDING));
        assert!(!asked.sent(outcome));
        assert_eq!(note(&asked).as_deref(), Some(words));
        assert!(asked.begin_read().is_some());
    }
    let mut asked = pressed();
    asked.sending();
    assert!(
        !asked.compare(Some(&read(&list_of(&[]))), None),
        "it is on its way"
    );
    assert!(!asked.put_aside());
    assert!(!asked.sent(Outcome::Unknown));
    assert_eq!(note(&asked).as_deref(), Some(UNKNOWN));
    assert_eq!(view(&asked).main, None, "nothing is pressed a second time");
    assert!(asked.begin_read().is_none() && !asked.try_again());
    let mut asked = pressed();
    asked.sending();
    assert!(asked.sent(Outcome::Taken));
}

#[test]
fn without_a_way_to_sign_the_dialog_says_why_and_takes_no_press() {
    let one = recorded("confirm", "/one_permission/prepare");
    let (mut asked, _) = open(Action::Confirm, &one, &[FOUR[0]]);
    answer(&mut asked, &one["reply"]);
    for (sign, words) in [
        (CanSign::Checking, READING),
        (CanSign::NotSetUp, NOT_SET_UP),
        (CanSign::NotNow, CANT_CONFIRM_NOW),
        (CanSign::Refused(Refusal::VaultTooOld), VAULT_TOO_OLD),
        (CanSign::Refused(Refusal::Unaskable), TOO_MANY),
        (CanSign::Refused(Refusal::Expired), EXPIRED),
    ] {
        let shown = asked.view(sign, &module, &at);
        assert_eq!(shown.note.unwrap().words, words);
        assert!(!shown.main.unwrap().ready, "{sign:?}");
        assert_eq!(shown.groups.len(), 1, "what it asks for still stands there");
    }
}

#[test]
fn an_answer_that_cannot_be_read_can_be_asked_for_once_more() {
    let one = recorded("confirm", "/one_permission/prepare");
    let (mut asked, _) = open(Action::Confirm, &one, &[FOUR[0]]);
    answer(&mut asked, &json!({}));
    let shown = view(&asked);
    assert_eq!(shown.note.unwrap().words, NOT_PREPARED);
    assert!(shown.try_again && shown.main.is_none());
    assert!(asked.begin_read().is_none(), "never by itself");
    assert!(asked.try_again());
    answer(&mut asked, &one["reply"]);
    assert!(view(&asked).main.unwrap().ready);
}

#[test]
fn a_lift_is_for_one_row_and_says_where_the_no_goes_away() {
    let exchange = lift_alone("no-1");
    let (mut asked, inventory) = open(Action::Lift, &exchange, &["no-1"]);
    assert_eq!(note(&asked).as_deref(), Some(PREPARING_LIFT));
    answer(&mut asked, &exchange["reply"]);
    let shown = view(&asked);
    assert_eq!(shown.title, "Let these Fonsos ask again?");
    assert_eq!(
        words(&shown),
        ["No Fonso may send email with Gmail to press@example.com."]
    );
    assert_eq!(
        shown.groups[0].computers,
        "This \u{201c}no\u{201d} goes away on Studio and Laptop. They will ask you the next time."
    );
    assert_eq!(
        (shown.after, shown.main.unwrap().words),
        (None, "Allow again")
    );

    // A Fonso's own permission that this "no" stops counts again without a
    // question, so "they will ask" alone would be wrong.
    let mut stopping = list_for(&exchange);
    let grants = stopping["modules"][0]["grants"].as_array_mut().unwrap();
    let mut own = grants[0].clone();
    own["id"] = "own-yes".into();
    own["stopped_by"] = "no-1".into();
    // Only a "no" names its effect.
    for name in ["effect", "fleet"] {
        own.as_object_mut().unwrap().remove(name);
    }
    grants.push(own);
    let said = |asked: &Asked| view(asked).groups[0].computers.clone();
    let before = said(&asked);
    assert!(asked.compare(Some(&read(&stopping)), Some(EPOCH)));
    assert_eq!(said(&asked), format!("{before} {FREES}"));
    assert!(asked.compare(Some(&read(&list_for(&exchange))), Some(EPOCH)));
    assert_eq!(said(&asked), before);

    // Once the list names none of them, no words stand for all computers.
    let mut unnamed = list_for(&exchange);
    let row_ = &mut unnamed["modules"][0]["grants"][0];
    row_["fleet"].as_object_mut().unwrap().remove("states");
    row_["fleet_status_unavailable"] = true.into();
    assert!(asked.compare(Some(&read(&unnamed)), Some(EPOCH)));
    assert!(asked.ready().is_some(), "its record is still the same");
    assert_eq!(
        view(&asked).groups[0].computers,
        "This \u{201c}no\u{201d} goes away on every computer it holds on. They will ask you the \
         next time."
    );

    // Two pressed at once: a lift is signed by itself, so one is taken.
    let both = recorded("lift", "/two_denials_of_the_same_computers/prepare");
    let both = read(&list_for(&both));
    let two = Asked::new(Action::Lift, &[row("no-1"), row("no-2")], &both).unwrap();
    assert_eq!(two.rows(), [row("no-1")]);
    assert!(Asked::new(Action::Confirm, &[row("no-1")], &inventory).is_none());
    assert!(Asked::new(Action::Lift, &[row("gone")], &inventory).is_none());
}

/// The dialog a Save opens for the plugins it switches on, over Service
/// Connections' recorded answer.
#[test]
fn plugins_that_are_switched_on_are_confirmed_like_rows_of_the_page() {
    use crate::permission_sign::plugins::{Fonso, read, sort};
    use crate::permission_sign::samples::plugins::{ADA, NOTES, answer_for, recorded};

    const MAPS: &str = "@example/plugin-maps";
    let ada = || Fonso {
        id: ADA.into(),
        name: Some("Ada".into()),
    };
    let maps = answer_for(ADA, MAPS, "Maps (@example)", &"0b".repeat(16));
    let replies = [(NOTES, recorded("prepare")["reply"].clone()), (MAPS, maps)];
    let sorted = |of: &[(&str, Value)]| {
        let answers = of.iter().map(|(package, reply)| {
            let body = serde_json::to_vec(reply).unwrap();
            let answer = read(&ada(), package, Ok(&body));
            ((*package).to_owned(), answer)
        });
        sort(&ada(), EPOCH, answers.collect())
    };
    let prepared = |of| sorted(of).prepared.unwrap();

    let one = Asked::switching(ada(), prepared(&replies[..1]), false);
    let shown = view(&one);
    assert_eq!(shown.title, "Confirm this permission?");
    assert_eq!(
        words(&shown),
        ["Ada may read, and change things after asking you, with Notes (@example)."]
    );
    assert_eq!(shown.groups[0].sentences[0].service.as_deref(), Some(NOTES));
    assert_eq!(shown.groups[0].computers, "Studio and Laptop");
    assert_eq!((shown.after, shown.together), (Some(IT_COUNTS), None));
    assert!(shown.note.is_none() && shown.main.unwrap().ready);

    let mut two = Asked::switching(ada(), prepared(&replies), true);
    let shown = view(&two);
    assert_eq!(shown.title, "Confirm 2 permissions?");
    assert_eq!((shown.after, shown.together), (Some(THEY_COUNT), None));
    assert_eq!(note(&two).as_deref(), Some(CHANGED_SINCE));

    // No list has them, so none can take them out of the dialog; another
    // connection has them prepared again, and only all of them count.
    assert!(!two.compare(Some(&super::super::tests::read(&list_of(&[]))), Some(EPOCH)));
    assert!(two.compare(None, Some(EPOCH + 1)));
    let (number, _) = two.begin_read().unwrap();
    assert!(two.read_finished(number, sorted(&replies[..1]).whole()));
    assert!(two.ready().is_none() && view(&two).try_again);
    assert!(two.try_again());
    let (number, _) = two.begin_read().unwrap();
    assert!(two.read_finished(number, sorted(&replies).whole()));
    assert!(two.ready().is_some());

    assert!(two.leaves());
    let shown = view(&two);
    assert_eq!(
        shown.left_out,
        ["All of them changed meanwhile. Nothing was signed."]
    );
    assert!(shown.main.is_none() && !two.leaves());
}

/// The dialog for one plugin whose permission the second key may sign.
fn turning_on(again: bool) -> Asked {
    use crate::permission_sign::plugins::{read, sort};
    use crate::permission_sign::samples::plugins::{CEDAR, MAIL, recorded};
    let fonso = Fonso {
        id: CEDAR.into(),
        name: Some("Cedar".into()),
    };
    let body = serde_json::to_vec(&recorded("prepare-tap")["reply"]).unwrap();
    let answer = read(&fonso, MAIL, Ok(&body));
    let sorted = sort(&fonso, EPOCH, vec![(MAIL.to_owned(), answer)]);
    Asked::switching(fonso, sorted.prepared.unwrap(), again)
}

#[test]
fn where_the_press_is_enough_the_button_says_what_it_does() {
    let main = |asked: &Asked, sign| {
        let main = asked.view(sign, &module, &at).main.unwrap();
        (main.words, main.ready, main.checks)
    };
    let mut asked = turning_on(false);
    assert!(!asked.asks_check());
    assert_eq!(main(&asked, CanSign::ByPress), ("Turn on", true, false));
    assert_eq!(main(&asked, CanSign::Yes), ("Confirm", true, true));
    // Nobody is asked, so nothing says that anybody is.
    asked.check_started(Arc::new(()), true);
    assert_eq!(note(&asked).as_deref(), Some(SENDING));
    assert_eq!(main(&asked, CanSign::Checking), ("Turn on", false, false));
    asked.sending();
    assert_eq!(main(&asked, CanSign::Checking), ("Turn on", false, false));

    // It is prepared again after it didn't count: with the check, always.
    let again = turning_on(true);
    assert!(again.asks_check());
    assert_eq!(
        note(&again).as_deref(),
        Some("Something changed after you confirmed. Read this again before you turn it on.")
    );
}

#[test]
fn a_press_that_wasnt_enough_asks_for_the_check_from_then_on() {
    let pressed = |by_press| {
        let mut asked = turning_on(false);
        asked.check_started(Arc::new(()), by_press);
        asked
    };
    for why in [
        Refusal::Unsigned(SignError::Failed),
        Refusal::Unsigned(SignError::NotSignable),
        Refusal::SignatureDoesNotVerify,
    ] {
        let mut asked = pressed(true);
        assert!(asked.refused(why), "{why:?}");
        assert_eq!(note(&asked).as_deref(), Some(CHECK_NOW));
        assert!(asked.asks_check() && asked.ready().is_some());
        let mut asked = pressed(false);
        assert!(!asked.refused(why) && !asked.asks_check(), "{why:?}");
    }
    // What changed says nothing against the key.
    let mut asked = pressed(true);
    assert!(!asked.refused(Refusal::Changed) && !asked.asks_check());
    for (by_press, outcome, words, checks) in [
        (true, Outcome::Refused, CHECK_NOW, true),
        (true, Outcome::NotSent, NOT_SENT, false),
        (false, Outcome::Refused, REFUSED, false),
    ] {
        let mut asked = pressed(by_press);
        asked.sending();
        assert!(!asked.sent(outcome));
        assert_eq!(note(&asked).as_deref(), Some(words));
        assert_eq!(asked.asks_check(), checks);
    }
}
