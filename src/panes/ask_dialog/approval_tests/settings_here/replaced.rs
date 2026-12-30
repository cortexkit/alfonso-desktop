//! An open settings card that a newer one replaces: the page goes over to the
//! newer card, and nothing pressed on the old one reaches it.

use alfonso_core::gate::DWELL;
use alfonso_core::panes::ask_dialog::NO_LONGER_WAITING;
use alfonso_core::panes::ask_dialog::approval::replaced::{
    CHANGED, CHANGED_BEFORE_ANSWER, WAIT, WITHDRAWN,
};
use alfonso_core::wire::consent::WITHDRAWN_FIRST;

use super::*;

const STUDIO: &str = "studio";

/// The open card as its list serves it now, with these members instead.
fn send(w: &mut Window, computer: Option<&'static str>, with: serde_json::Value) {
    w.rt.update(move |s, _| {
        let mut card = served(s.app_clock_ms());
        for (key, value) in with.as_object().unwrap() {
            card[key] = value.clone();
        }
        let update = Update::Changed(Box::new(consent::card(&card).unwrap()));
        match computer {
            Some(at) => s.data.approvals.apply_there(at, update),
            None => s.data.approvals.apply(update),
        };
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut w.rt, 2);
}

fn withdraw(w: &mut Window, id: &str) {
    send(w, None, json!({"elicitationId": id, "state": "withdrawn"}));
}

/// The card is over although nobody answered it. Its changes stand in the
/// settings files and still wait, so the page must not read as a "no", nor as
/// the end of them. A card with an end promises nothing of the kind.
#[test]
fn a_card_without_an_end_that_ended_unanswered_says_that_its_changes_wait() {
    use alfonso_core::settings_card_approval::ENDED_UNANSWERED;
    for (with, line, other) in [
        (
            json!({"expiresAtMs": null, "state": "expired"}),
            ENDED_UNANSWERED,
            NO_LONGER_WAITING,
        ),
        (
            json!({"state": "expired"}),
            NO_LONGER_WAITING,
            ENDED_UNANSWERED,
        ),
    ] {
        let mut w = window(CheckOutcome::Approved, true, None);
        send(&mut w, None, with);
        assert!(w.says(line) && !w.says(other));
        number(&mut w.rt, "1");
        assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
    }
}

fn replace(w: &mut Window, id: &str, replaces: &[&str]) {
    let with = json!({"elicitationId": id, "replaces": replaces, "prompt": format!("Now {id}?")});
    send(w, None, with);
}

fn open_id(w: &Window) -> String {
    opened(&w.rt).id.clone()
}

fn wait(w: &mut Window, time: std::time::Duration) {
    w.rt.frame(time.as_secs_f64() + 0.05);
    settle(&mut w.rt, 2);
}

#[test]
fn the_open_page_goes_over_to_the_newer_card_and_says_so() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let old = w.id.clone();
    let serial = opened(&w.rt).serial();
    number(&mut w.rt, "2");
    assert!(opened(&w.rt).armed.is_some(), "Decline is readied");
    withdraw(&mut w, &old);
    assert_eq!(open_id(&w), old);
    assert!(!w.says(NO_LONGER_WAITING) && !w.says(CHANGED));
    assert!(
        w.drawn(APPROVE) && w.drawn(DECLINE),
        "the page stays as it is"
    );
    for digit in ["1", "2", "2"] {
        number(&mut w.rt, digit);
    }
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));

    replace(&mut w, "second", &[&old]);
    assert_eq!(open_id(&w), "second");
    assert!(w.says(CHANGED) && w.says("Now second?"));
    assert_ne!(opened(&w.rt).serial(), serial);
    assert!(
        opened(&w.rt).armed.is_none(),
        "nothing readied carries over"
    );
    assert_eq!(permission::focused_key(&w.rt).as_deref(), Some(SURFACE));
    // The buttons are new: a press this soon was meant for the old ones.
    number(&mut w.rt, "1");
    number(&mut w.rt, "2");
    assert!(w.planned() == 0 && opened(&w.rt).armed.is_none());
    assert!(w.says(CHANGED), "and it doesn't take the line away");
    wait(&mut w, DWELL);
    number(&mut w.rt, "2");
    assert!(w.sent.borrow().is_empty(), "Decline takes its two presses");
    assert!(!w.says(CHANGED), "the person has seen it");
    number(&mut w.rt, "1");
    assert_eq!(w.planned(), 1, "the new card can be approved");

    // Only the newer card is listed.
    let cards = &w.rt.state.data.approvals.cards;
    assert_eq!(cards.keys().collect::<Vec<_>>(), ["second"]);
}

#[test]
fn a_press_that_went_down_on_the_old_card_sends_nothing_on_the_new_one() {
    for option in [APPROVE, DECLINE] {
        let mut w = window(CheckOutcome::Approved, true, None);
        let old = w.id.clone();
        let [x, y, wide, high] = rect_of(&w.rt, &send::option_key(option)).unwrap();
        let (x, y) = (x + wide / 2., y + high / 2.);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        w.rt.frame(0.);
        withdraw(&mut w, &old);
        replace(&mut w, "second", &[&old]);
        assert_eq!(open_id(&w), "second");
        // Held down for longer than a new page waits.
        wait(&mut w, DWELL);
        let [_, top, _, high] = rect_of(&w.rt, &send::option_key(option)).unwrap();
        let y = top + high / 2.;
        w.rt.pointer_move(x, y);
        w.rt.pointer_up(x, y);
        settle(&mut w.rt, 3);
        assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
        assert!(opened(&w.rt).armed.is_none());
        assert!(w.says(CHANGED));
    }
}

#[test]
fn nobody_replaces_it_and_the_page_says_so_after_the_second() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let old = w.id.clone();
    crate::screen_tests::quiet_motion(&mut w.rt);
    withdraw(&mut w, &old);
    assert!(!w.says(NO_LONGER_WAITING) && !w.says(WITHDRAWN));
    let clock = w.rt.state.gate_clock;
    let due = w.rt.wake_deadline().expect("the window asks for a frame");
    assert!(due <= clock + WAIT.as_secs_f64() + 0.1, "{due} at {clock}");
    wait(&mut w, WAIT);
    assert_eq!(open_id(&w), old);
    assert!(w.says(WITHDRAWN) && !w.says(NO_LONGER_WAITING) && !w.says(CHANGED));
    // A card that comes later still takes the place.
    wait(&mut w, WAIT * 5);
    replace(&mut w, "second", &[&old]);
    assert_eq!(open_id(&w), "second");
    assert!(w.says(CHANGED) && !w.says(WITHDRAWN));
}

#[test]
fn two_replacements_in_a_row_and_a_list_read_end_on_the_newest() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let old = w.id.clone();
    withdraw(&mut w, &old);
    replace(&mut w, "second", &[&old]);
    withdraw(&mut w, "second");
    assert_eq!(open_id(&w), "second");
    replace(&mut w, "third", &["second", &old]);
    assert_eq!(open_id(&w), "third");
    assert!(w.says(CHANGED));
    // A full read of the list, without a word about the withdrawal.
    w.rt.update(|s, _| {
        let mut card = served(s.app_clock_ms());
        card["elicitationId"] = "fourth".into();
        card["replaces"] = json!(["third", "second"]);
        let cards = vec![consent::card(&card).unwrap()];
        s.data.approvals.apply(Update::All(cards));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut w.rt, 2);
    assert_eq!(open_id(&w), "fourth");
}

#[test]
fn a_card_of_another_computer_does_not_take_the_place() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let old = w.id.clone();
    w.rt.update(|s, _| s.data.scene_paired(STUDIO));
    withdraw(&mut w, &old);
    let with = json!({"elicitationId": "elsewhere", "replaces": [old]});
    send(&mut w, Some(STUDIO), with);
    assert_eq!(open_id(&w), old);
    wait(&mut w, WAIT);
    assert_eq!(open_id(&w), old);
    assert!(w.says(WITHDRAWN));
}

/// An answer on its way belongs to the old card. The page waits for its reply:
/// one that says the card was withdrawn first takes the page over with the
/// line that says so, and a lost one is told as on any card.
#[test]
fn an_answer_on_its_way_is_told_for_the_old_card() {
    for lost in [false, true] {
        let mut w = window(CheckOutcome::Approved, true, None);
        let old = w.id.clone();
        hit(&mut w.rt, &send::option_key(APPROVE), 0.);
        w.check();
        assert_eq!(w.sent.borrow().len(), 1);
        withdraw(&mut w, &old);
        replace(&mut w, "second", &[&old]);
        wait(&mut w, WAIT * 3);
        assert_eq!(open_id(&w), old, "the reply isn't back");
        assert!(!w.says(NO_LONGER_WAITING));
        w.answer(if lost {
            AnswerDelivery::Uncertain("the reply was lost".into())
        } else {
            AnswerDelivery::Settled(consent::Answered::Closed(WITHDRAWN_FIRST.into()))
        });
        if lost {
            assert_eq!(open_id(&w), old);
            assert!(w.says(NO_LONGER_WAITING));
        } else {
            assert_eq!(open_id(&w), "second");
            assert!(w.says(CHANGED_BEFORE_ANSWER) && !w.says(CHANGED));
        }
        assert_eq!(w.sent.borrow().len(), 1, "nothing is sent again");
    }
}
