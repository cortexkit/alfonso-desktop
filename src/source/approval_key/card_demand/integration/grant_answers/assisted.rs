//! Presses on a permission review's answers that aren't the person's own
//! pointer or keyboard: a screen reader's, or a key with no physical key
//! behind it. Each asks the computer check first, with the rows still
//! drawn, and answers once only after it is confirmed and only if what it
//! reviewed still holds.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::approval_registration::{Keys, Rules as Registration};
use alfonso_core::gate::Press;
use alfonso_core::wire::Link;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::signing::{allow_offered, approved_here, prompt, status_is};
use super::*;
use crate::source::screen_reader::Recorder;

const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;
const CANCELLED: &str = "Action cancelled.";
const UNAVAILABLE: &str = "This computer can’t confirm the action right now. Nothing was sent.";

/// Has the window ask the computer check of a test's connection, on the
/// same epoch as the app's sign-ins. Then waits for the rows to settle.
pub(super) fn checking(w: &mut Window, epoch: Option<u64>) {
    w.rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        let current = *s.data.sign_ins_transport_epoch.get_or_insert(8);
        s.screen_reader.recorded = Some(Recorder::new(epoch.unwrap_or(current)));
    });
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    let _ = crate::gate::take_authorized();
}

/// A screen reader's press on the control drawn under `key`.
pub(super) fn assisted(w: &mut Window, key: &str) {
    assert!(
        w.rt.accessibility_action(key, rune::accesskit::Action::Click, None),
        "{key} takes a screen reader's press"
    );
    w.rt.frame(0.);
}

/// A shortcut without a physical key cannot use the exception for a screen
/// reader activating the decline button itself.
pub(super) fn unproved_decline_key(w: &mut Window) {
    w.rt.key(rune::KeyEvent::from(rune::Key::Text("2".into())));
    w.rt.frame(0.);
}

/// Extra served detail on the decline makes its effect unproved, even when
/// the permission review is otherwise valid and offers both answers.
fn reviewing_with_checked_decline() -> (Window, Arc<super::Recorder>) {
    let (mut w, a, _) = Window::paired(false);
    let mut record = card(ID);
    let decline = record["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|option| option["id"] == "decline")
        .unwrap();
    decline["detail"] = json!("The service records this decision.");
    w.rt.update(|s, _| {
        served::apply_list(s, Some(A), &served::list_of(&record));
    });
    w.open(ID);
    w.until("both answers offered", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    settle_gate(&mut w);
    (w, a)
}

pub(super) fn recorder(w: &Window) -> &Recorder {
    w.state().screen_reader.recorded.as_ref().unwrap()
}

pub(super) fn spoken(w: &Window) -> Vec<&'static str> {
    recorder(w).spoken.iter().map(|(_, words)| *words).collect()
}

/// Answers the check asked `at`-th as the system would. False when the
/// window had stopped waiting for it.
pub(super) fn answer(w: &mut Window, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&w.rt.state);
    let waiting = w.rt.state.screen_reader.recorded.as_mut().unwrap().asks[at].answer(outcome, now);
    w.rt.frame(0.);
    waiting
}

pub(super) fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

/// The review waits for the check with the same rows it drew before.
#[track_caller]
pub(super) fn waits_with(w: &mut Window, before: &Drawn) {
    w.until("the review waiting for the check", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Waiting))
    });
    w.rt.frame(0.);
    let now = drawn(w.state()).unwrap();
    assert_eq!((now.allow, now.decline), (before.allow, before.decline));
    assert_eq!(status(w).as_deref(), Some(Status::Waiting.words()));
    assert!(
        rect_of(&w.rt, "permission-answer-2").is_some(),
        "rows drawn"
    );
}

/// The review offers a Decline under a binding `before` never had, and
/// says nothing was sent.
#[track_caller]
fn fresh_decline(w: &mut Window, before: &Drawn) {
    w.until("a fresh Decline after the check ended", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status == Some(Status::NotSent)
                && drawn.decline.is_some_and(|b| Some(b) != before.decline)
        })
    });
}

#[test]
fn an_assisted_decline_asks_one_check_and_sends_once_it_is_confirmed() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    let asked = recorder(&w);
    assert_eq!(asked.asks.len(), 1);
    assert_eq!(asked.asks[0].summary, "Decline 1 permission");
    assert!(!asked.asks[0].reuse, "every check asks afresh");
    assert!(asked.admitted.is_empty());
    assert!(answers(&a).is_empty(), "nothing sent before confirmation");
    assert!(crate::gate::take_authorized().is_empty());

    assert!(answer(&mut w, 0, confirmed()));
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(recorder(&w).admitted, [Press::Assistive]);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(answers(&a).len(), 1, "nothing is sent again");
}

#[test]
fn a_number_key_with_no_physical_key_behind_it_asks_the_check_too() {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    let before = drawn(w.state()).unwrap();
    w.rt.key(rune::KeyEvent::from(rune::Key::Text("2".into())));
    waits_with(&mut w, &before);
    assert_eq!(recorder(&w).asks.len(), 1);
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty(), "no gate passed");
}

#[test]
fn a_second_activation_while_checking_changes_nothing_and_the_first_answers_once() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    assisted(&mut w, "permission-answer-2");
    assert_eq!(spoken(&w), [ALREADY_OPEN]);
    waits_with(&mut w, &before);
    assert_eq!(recorder(&w).asks.len(), 1, "one check");

    assert!(answer(&mut w, 0, confirmed()));
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(recorder(&w).admitted, [Press::Assistive], "one admission");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_declined_check_sends_nothing_and_a_fresh_press_then_answers() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    assert!(answer(
        &mut w,
        0,
        Outcome::Declined {
            reason: "the person said no".into(),
            retry_after_ms: None,
        }
    ));
    fresh_decline(&mut w, &before);
    w.rt.frame(0.);
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
    assert_eq!(spoken(&w), [CANCELLED], "the ordinary words");
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    press(&mut w, "permission-answer-2");
    w.until("the fresh press closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_check_that_cannot_be_asked_sends_nothing_and_offers_a_new_binding() {
    let (mut w, a) = reviewing_with_checked_decline();
    // The connection is on another epoch than the app's sign-ins.
    checking(&mut w, Some(999));
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    assert_eq!(spoken(&w), [UNAVAILABLE]);
    fresh_decline(&mut w, &before);
    assert!(recorder(&w).asks.is_empty());
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_direct_press_overtaking_the_check_answers_once_and_the_late_confirmation_does_nothing() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    press(&mut w, "permission-answer-2");
    w.until("the direct press closes the review", |s| {
        opened_serial(s) == 0
    });
    assert!(!answer(&mut w, 0, confirmed()), "the check had ended");
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(recorder(&w).admitted.len(), 1);
}

#[test]
fn a_card_changed_and_changed_back_while_checking_ends_the_check_unsent() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    // Two arrivals in one drain: the card changes, then is put back.
    w.rt.update(|s, _| {
        let cards = &mut Shown::quiet(&mut s.data.approvals).cards;
        let original = cards[ID].clone();
        cards.get_mut(ID).unwrap().state = "answered".into();
        s.screen_reader.arrived(&s.data, &s.model);
        *Shown::quiet(&mut s.data.approvals)
            .cards
            .get_mut(ID)
            .unwrap() = original;
        s.screen_reader.arrived(&s.data, &s.model);
    });
    w.rt.frame(0.);
    fresh_decline(&mut w, &before);
    assert!(!answer(&mut w, 0, confirmed()), "the check had ended");
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(recorder(&w).admitted.is_empty());
}

#[test]
fn a_change_to_the_approval_key_never_ends_an_assisted_decline() {
    let (mut w, a) = reviewing_with_checked_decline();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    w.rt.update(|s, _| {
        s.data.approval_keys.registration.observe_keys(Keys {
            approval: Slot::Missing,
            deposit: Slot::Missing,
        });
        s.screen_reader.arrived(&s.data, &s.model);
    });
    assert!(answer(&mut w, 0, confirmed()));
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
}

#[test]
fn an_assisted_allow_asks_the_check_then_the_signature_prompt_and_sends_once() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-1");
    waits_with(&mut w, &before);
    assert_eq!(recorder(&w).asks[0].summary, "Allow 1 permission");
    assert_eq!(prompt.asked(), 0, "the signature prompt comes second");

    assert!(answer(&mut w, 0, confirmed()));
    w.until("the key store’s check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);
    assert!(answers(&a).is_empty());
    prompt.answer(CheckOutcome::Approved);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a).len(), 1);
    assert_eq!(recorder(&w).asks.len(), 1);
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_registration_lost_and_put_back_while_checking_ends_an_assisted_allow() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-1");
    waits_with(&mut w, &before);
    // The registration goes and comes back exactly as it was, in one drain.
    w.rt.update(|s, _| {
        let none = Registration::new(Keys {
            approval: Slot::Missing,
            deposit: Slot::Missing,
        });
        let held = std::mem::replace(&mut s.data.approval_keys.registration, none);
        s.screen_reader.arrived(&s.data, &s.model);
        s.data.approval_keys.registration = held;
        s.screen_reader.arrived(&s.data, &s.model);
    });
    w.rt.frame(0.);
    assert!(!answer(&mut w, 0, confirmed()), "the check had ended");
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(prompt.asked(), 0, "never signed");
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(recorder(&w).admitted.is_empty());
}

#[test]
fn another_computers_registration_changing_while_checking_keeps_an_assisted_allow() {
    let (mut w, a, _b) = Window::paired(true);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::default();
        crate::gate::focus(s, true, tx);
    });
    w.rt.frame(DWELL.as_secs_f64() + 0.1);
    w.until("both answers offered", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
    });
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-1");
    waits_with(&mut w, &before);
    w.rt.update(|s, _| {
        let registration = &mut s.data.approval_keys.registration;
        registration.unpair(B);
        assert!(registration.pairing_identity(B).is_none());
        s.screen_reader.arrived(&s.data, &s.model);
    });
    assert!(answer(&mut w, 0, confirmed()));
    w.until("the key store’s check", |_| prompt.asked() == 1);
    prompt.answer(CheckOutcome::Approved);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a).len(), 1);
}
