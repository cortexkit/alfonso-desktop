//! The keyboard alone on a permission review. Tab reaches each answer row,
//! and Return there answers exactly as that row's number key does: the
//! same gate operation, the same computer check, and nothing sent before
//! the check is confirmed. With no answer row holding the keyboard, Return
//! answers nothing.

use alfonso_approval_key::CheckOutcome;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

use super::assisted::{answer, checking, confirmed, recorder, waits_with};
use super::signing::{allow_offered, approved_here, prompt};
use super::*;
use crate::screen_tests::physical_return;

/// The key of the element that has the keyboard.
fn focused(w: &Window) -> Option<String> {
    w.rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.focused)
        .and_then(|element| element.key)
}

/// Presses Tab until the footer control `row` has the keyboard.
pub(super) fn tab_to(w: &mut Window, row: &str) {
    for _ in 0..16 {
        if focused(w).as_deref() == Some(row) {
            return;
        }
        w.rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        w.rt.frame(0.);
        w.rt.frame(0.);
    }
    panic!("Tab never reached {row}");
}

/// Number key `digit` on the person's keyboard, pressed and let go.
pub(super) fn physical_number(w: &mut Window, digit: char) {
    let code = match digit {
        '1' => PhysicalKeyCode::Digit1,
        '2' => PhysicalKeyCode::Digit2,
        _ => panic!("no answer has the number {digit}"),
    };
    for pressed in [true, false] {
        w.rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent::from(Key::Text(digit.to_string())),
            Some(digit),
        );
        w.rt.frame(0.);
    }
}

/// How an answer is pressed from the keyboard.
#[derive(Clone, Copy)]
enum Way {
    /// Its number key.
    Number,
    /// Tab to its row, then Return.
    Return,
}

/// Presses answer `index`, counted from 0, by `way`: on the person's own
/// keyboard (`physical`), or as a key with no physical key behind it.
fn press_answer(w: &mut Window, index: usize, way: Way, physical: bool) {
    let digit = if index == 0 { '1' } else { '2' };
    match (way, physical) {
        (Way::Number, true) => physical_number(w, digit),
        (Way::Number, false) => {
            w.rt.key(KeyEvent::from(Key::Text(digit.to_string())));
            w.rt.frame(0.);
        }
        (Way::Return, physical) => {
            tab_to(w, &format!("permission-answer-{}", index + 1));
            if physical {
                physical_return(&mut w.rt);
            } else {
                w.rt.key(KeyEvent::from(Key::Enter));
                w.rt.frame(0.);
            }
        }
    }
}

/// The operations the window's gate passed since the last look, by their
/// kind and choice. Their targets are left out: core gives every answer a
/// fresh number of its own as its target, so no two presses share one.
fn passed() -> Vec<(&'static str, String)> {
    crate::gate::take_authorized()
        .into_iter()
        .map(|operation| {
            assert!(
                !operation.target.is_empty(),
                "an operation names its answer"
            );
            (operation.kind, operation.choice)
        })
        .collect()
}

/// What a press did at once: the operations the window's gate passed, and
/// the computer checks it asked, by what each says.
#[derive(Debug, Default, PartialEq)]
struct Took {
    passed: Vec<(&'static str, String)>,
    checks: Vec<String>,
}

/// The kind of each operation that passed the gate.
fn kinds(took: &Took) -> Vec<&str> {
    took.passed.iter().map(|(kind, _)| *kind).collect()
}

fn took(w: &mut Window) -> Took {
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    Took {
        passed: passed(),
        checks: recorder(w)
            .asks
            .iter()
            .map(|ask| ask.summary.to_string())
            .collect(),
    }
}

/// Decline on a fresh review, pressed `way` on the person's own keyboard,
/// with the window able to ask the computer check: what the press did at
/// once, and the answers sent once the filing computer took it.
fn decline_by_hand(way: Way) -> (Took, Vec<Value>) {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    press_answer(&mut w, 1, way, true);
    let took = took(&mut w);
    if !took.passed.is_empty() {
        w.until("the accepted answer closes the review", |s| {
            opened_serial(s) == 0
        });
    }
    (took, answers(&a))
}

#[test]
fn return_on_a_focused_decline_answers_as_its_number_key_does() {
    let by_number = decline_by_hand(Way::Number);
    assert_eq!(
        kinds(&by_number.0),
        ["grant.answer"],
        "one operation passes the gate"
    );
    assert!(
        by_number.0.checks.is_empty(),
        "the person's own key asks no check"
    );
    assert_eq!(by_number.1, vec![decline_params()]);
    assert_eq!(
        decline_by_hand(Way::Return),
        by_number,
        "Return on the focused Decline"
    );
}

/// The answers sent, each without the signature an Allow carries, which
/// it must carry.
fn unsigned(sent: Vec<Value>) -> Vec<Value> {
    sent.into_iter()
        .map(|mut one| {
            let signature = one.as_object_mut().unwrap().remove("grantSignature");
            assert!(signature.is_some(), "a signed answer");
            one
        })
        .collect()
}

/// Allow on a fresh review, pressed `way` on the person's own keyboard:
/// what the press did at once, how often the key store asked the person,
/// and the answers sent once the person approved and the filing computer
/// took the answer.
fn allow_by_hand(way: Way) -> (Took, usize, Vec<Value>) {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());
    press_answer(&mut w, 0, way, true);
    let took = took(&mut w);
    if !took.passed.is_empty() {
        w.until("the key store’s check", |_| prompt.asked() == 1);
        prompt.answer(CheckOutcome::Approved);
        w.until("the accepted answer closes the review", |s| {
            opened_serial(s) == 0
        });
    }
    (took, prompt.asked(), unsigned(answers(&a)))
}

#[test]
fn quick_double_allow_waits_for_a_quiet_keyboard_and_answers_once() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());

    let played = crate::source::approval_key::keyboard::Played::new();
    w.rt.update(|s, _| {
        s.data.approval_keys.store.played_keyboard = Some(played.keyboard.clone());
    });

    physical_number(&mut w, '1');
    until_without_sleep(&mut w, "the first key’s quiet time", |_| {
        played.waiting_until(400) || prompt.asked() > 0
    });
    assert_eq!(
        prompt.asked(),
        0,
        "the first key must not open the prompt yet"
    );

    played.at(80);
    physical_number(&mut w, '1');
    until_without_sleep(&mut w, "the second key’s quiet time", |_| {
        played.waiting_until(480) || prompt.asked() > 0
    });
    assert_eq!(prompt.asked(), 0, "the second key restarts the quiet time");
    assert!(answers(&a).is_empty());
    assert_eq!(kinds(&took(&mut w)), ["grant.answer"]);

    played.at(480);
    until_without_sleep(&mut w, "the key store’s check", |_| prompt.asked() == 1);
    prompt.answer(CheckOutcome::Approved);
    until_without_sleep(&mut w, "the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(prompt.asked(), 1);
    assert_eq!(unsigned(answers(&a)).len(), 1);
}

#[track_caller]
fn until_without_sleep(w: &mut Window, what: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ready(w.state()) {
        assert!(Instant::now() < deadline, "never saw {what}");
        w.rt.frame(0.);
        std::thread::yield_now();
    }
}

#[test]
fn return_on_a_focused_allow_answers_as_its_number_key_does() {
    let by_number = allow_by_hand(Way::Number);
    assert_eq!(
        kinds(&by_number.0),
        ["grant.answer"],
        "one operation passes the gate"
    );
    assert!(
        by_number.0.checks.is_empty(),
        "the person's own key asks no check"
    );
    assert_eq!(by_number.1, 1, "the key store asks the person once");
    assert_eq!(by_number.2.len(), 1, "one answer");
    assert_eq!(
        allow_by_hand(Way::Return),
        by_number,
        "Return on the focused Allow"
    );
}

/// Decline on a fresh review pressed `way` with no physical key behind the
/// key: what the press did at once and what had been sent by then, then,
/// once the computer check is confirmed, what passed the gate and what was
/// sent.
fn decline_unseen(way: Way) -> (Took, Vec<Value>, Took, Vec<Value>) {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    let before = drawn(w.state()).unwrap();
    press_answer(&mut w, 1, way, false);
    let asked = took(&mut w);
    let early = answers(&a);
    if asked.checks.is_empty() {
        return (asked, early, Took::default(), Vec::new());
    }
    waits_with(&mut w, &before);
    assert!(
        answer(&mut w, 0, confirmed()),
        "the window waited for the check"
    );
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    let after = Took {
        passed: passed(),
        checks: Vec::new(),
    };
    (asked, early, after, answers(&a))
}

#[test]
fn return_with_no_physical_key_asks_the_same_check_as_the_number_key() {
    let by_number = decline_unseen(Way::Number);
    assert_eq!(by_number.0.checks, ["Decline 1 permission"]);
    assert!(
        by_number.0.passed.is_empty(),
        "nothing passes before the check"
    );
    assert!(by_number.1.is_empty(), "nothing is sent before the check");
    assert_eq!(
        kinds(&by_number.2),
        ["grant.answer"],
        "one operation passes the gate once confirmed"
    );
    assert_eq!(by_number.3, vec![decline_params()]);
    assert_eq!(
        decline_unseen(Way::Return),
        by_number,
        "Return on the focused Decline"
    );
}

// Answer rows taking Return don't make Return answer by itself: with no
// answer row holding the keyboard, Return on the person's keyboard or
// without one asks nothing, passes nothing and sends nothing.
#[test]
fn return_with_no_answer_row_focused_answers_nothing() {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    let _ = crate::gate::take_attempted();
    let before = drawn(w.state()).unwrap();
    let held = focused(&w);
    assert!(
        !held
            .as_deref()
            .is_some_and(|key| key.starts_with("permission-answer-")),
        "an answer row has the keyboard: {held:?}"
    );
    physical_return(&mut w.rt);
    w.rt.key(KeyEvent::from(Key::Enter));
    let took = took(&mut w);
    assert_eq!(took, Took::default());
    assert!(crate::gate::take_attempted().is_empty());
    assert!(answers(&a).is_empty());
    assert_eq!(drawn(w.state()), Some(before), "the same rows, unanswered");
}
