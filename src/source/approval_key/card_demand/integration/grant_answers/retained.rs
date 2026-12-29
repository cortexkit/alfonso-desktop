//! Presses that must never answer a permission review: an ordinary card's
//! option press kept from before the review took the dialog, and a number
//! key the window handles only after a poll changed the answers the review
//! offers, before those answers were ever on screen.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};
use tokio::sync::oneshot;

use super::assisted::{answer, checking, confirmed, recorder};
use super::signing::{allow_offered, approved_here, prompt};
use super::*;
use crate::panes::ask_dialog::{decline_as_drawn, option_as_drawn};

/// An ordinary approval on this computer's own list. Its dialog draws its
/// two answers under `option-1` and `option-2`, as the permission review
/// draws Allow and Decline under the same numbers.
const ORDINARY: &str = "ordinary-review";

fn ordinary() -> Value {
    json!({
        "elicitationId": ORDINARY,
        "round": 1,
        "kind": "consent",
        "state": "pending",
        "title": "Review before installing",
        "options": [
            {"effect": "grant", "id": "approve", "label": "Allow once"},
            {"effect": "decline", "id": "decline", "label": "Decline"},
        ],
    })
}

/// What each computer check asked said, in order.
fn checks(w: &Window) -> Vec<String> {
    recorder(w)
        .asks
        .iter()
        .map(|ask| ask.summary.to_string())
        .collect()
}

/// Number key `digit` on the person's keyboard, pressed and let go. The
/// frame that takes the press is the first frame after this is called.
fn physical_number(w: &mut Window, digit: char) {
    for pressed in [true, false] {
        digit_key(w, digit, pressed);
        w.rt.frame(0.);
    }
}

/// Number key `digit` going down (`pressed`) or coming up on the person's
/// keyboard, which the next frame handles.
fn digit_key(w: &mut Window, digit: char, pressed: bool) {
    let code = match digit {
        '1' => PhysicalKeyCode::Digit1,
        '2' => PhysicalKeyCode::Digit2,
        _ => panic!("no answer has the number {digit}"),
    };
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
}

/// Changes the rows the grant driver last worked out for the first
/// window's review, as its poll would, without asking the rules. The
/// driver never takes a row away and offers it again under the same
/// binding; this stands in for that.
fn redraw_rows(s: &mut App, change: impl FnOnce(&mut Drawn)) {
    let window = s.windows.number(s.windows.first_id());
    Shown::apply(&mut s.data.approval_keys.cells.grant, |held| {
        change(held.get_mut(&window).expect("the review's rows"));
        true
    });
}

/// Lets the reply `release` holds go, and waits until it is in the app's
/// mailbox without drawing a frame, so the next frame both takes it and
/// handles whatever key the test presses first.
pub(super) fn in_the_mailbox(w: &mut Window, release: oneshot::Sender<()>) {
    let posted = w.arrivals.load(Ordering::SeqCst);
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while w.arrivals.load(Ordering::SeqCst) == posted {
        assert!(Instant::now() < deadline, "the reply never came");
        thread::sleep(Duration::from_millis(2));
    }
}

/// A review with Decline enabled and Allow disabled until the computer that
/// listed the card answers whether this desktop is registered to allow it.
fn waiting_for_allow() -> (Window, Arc<Recorder>, oneshot::Sender<()>) {
    let (mut w, a, _) = Window::paired(false);
    let release = a.pause_reply(PAIRED);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until(
        "Decline offered while the read that brings Allow is held",
        |s| {
            reads(&a) >= 2
                && drawn(s).is_some_and(|drawn| drawn.allow.is_none() && drawn.decline.is_some())
        },
    );
    settle_gate(&mut w);
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    let allow =
        w.rt.elements()
            .into_iter()
            .find(|row| !row.exiting && row.key.as_deref() == Some("permission-answer-1"))
            .expect("quiet Allow drawn alongside Decline");
    assert!(allow.disabled && !allow.focusable);
    let _ = crate::gate::take_authorized();
    crate::screen_tests::click(&mut w.rt, allow.rect);
    physical_number(&mut w, '1');
    assert!(crate::gate::take_authorized().is_empty());
    assert!(answers(&a).is_empty());
    (w, a, release)
}

// A press made by Rune for an ordinary card's answer row names only the
// row's number. Kept from the ordinary card's dialog and made once the
// permission review stands in its place, with no pointer and no physical
// key behind it, as a screen reader's press or a Return would come, it
// must answer nothing there: not ask the computer check, not pass the
// gate, not send. The review's own Decline, made the same way, still asks
// its check, so the test would see a press that reached the review.
#[test]
fn an_ordinary_option_press_kept_across_the_move_to_a_review_never_answers_it() {
    for index in 0..2 {
        let (mut w, a, _) = Window::paired(false);
        w.rt.update(|s, _| display(s, None, vec![decode(&ordinary())]));
        w.open(ORDINARY);
        w.rt.frame(0.);
        let row = format!("option-{}", index + 1);
        assert!(
            rect_of(&w.rt, &row).is_some(),
            "the ordinary card draws {row}"
        );
        let kept = option_as_drawn(index);
        w.close();
        let (mut w, a) = reviewing_over(w, a);
        checking(&mut w, None);
        a.reply_when(ANSWER, json!({}), declined_here());
        let before = drawn(w.state()).unwrap();
        let _ = crate::gate::take_authorized();

        w.rt.update(|s, tx| kept(s, tx));
        for _ in 0..3 {
            w.rt.frame(0.);
        }
        assert_eq!(
            checks(&w),
            Vec::<String>::new(),
            "{row}: the kept ordinary press asked a check"
        );
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{row}: the kept ordinary press passed the gate"
        );
        assert!(answers(&a).is_empty(), "{row}: an answer was sent");
        assert_eq!(
            drawn(w.state()),
            Some(before),
            "{row}: the review's rows changed"
        );

        let first = w.state().windows.first_id();
        let own = decline_as_drawn(w.state(), first).unwrap();
        w.rt.update(|s, tx| own(s, tx));
        w.rt.frame(0.);
        assert_eq!(checks(&w), ["Decline 1 permission"], "{row}");
        assert!(answer(&mut w, 0, confirmed()), "{row}: no check waited");
        w.until("the accepted answer closes the review", |s| {
            opened_serial(s) == 0
        });
        assert_eq!(answers(&a), vec![decline_params()], "{row}");
    }
}

// Rune polls the app at the start of a frame and handles the keys that
// came since the last frame after that poll. A '1' pressed while the
// review draws a disabled Allow, handled in the frame whose poll takes the
// read that brings Allow, must not answer that Allow: the person never saw
// an enabled Allow. Once Allow is enabled, '1' answers it.
#[test]
fn a_one_pressed_while_allow_is_quiet_never_answers_the_allow_its_frame_enables() {
    let (mut w, a, release) = waiting_for_allow();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    let _ = crate::gate::take_authorized();
    in_the_mailbox(&mut w, release);
    assert!(
        drawn(w.state()).is_some_and(|drawn| drawn.allow.is_none()),
        "the window has not taken the read yet"
    );
    physical_number(&mut w, '1');
    assert!(
        proof(w.state(), Some(A)).is_some(),
        "the key's frame took the read that brings Allow"
    );
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(
        crate::gate::take_authorized().is_empty(),
        "'1' passed the gate for an Allow not yet enabled"
    );
    assert_eq!(prompt.asked(), 0, "'1' asked the key store to sign");
    assert!(answers(&a).is_empty(), "an answer was sent");

    assert!(
        w.rt.elements().iter().any(|row| !row.exiting
            && row.key.as_deref() == Some("permission-answer-1")
            && !row.disabled
            && row.focusable),
        "Allow enabled"
    );
    physical_number(&mut w, '1');
    w.until("the key store's check", |_| prompt.asked() == 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    prompt.answer(CheckOutcome::Approved);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a).len(), 1);
}

// The same frame for '2': Decline was on screen and keeps its binding when
// Allow arrives, so '2' answers it once.
#[test]
fn a_two_pressed_as_allow_arrives_answers_the_decline_that_was_drawn() {
    let (mut w, a, release) = waiting_for_allow();
    a.reply_when(ANSWER, json!({}), declined_here());
    let _ = crate::gate::take_authorized();
    in_the_mailbox(&mut w, release);
    physical_number(&mut w, '2');
    assert!(
        proof(w.state(), Some(A)).is_some(),
        "the key's frame took the read that brings Allow"
    );
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
}

// A number key answers a row only as a frame painted it. A row the footer
// left out of one drawing and drew again under the same binding, in the
// frame that handles '2', had not been painted again, so '2' answers
// nothing. Once painted, a row drawn again unchanged in the key's frame
// keeps its paint, and '2' answers it once.
#[test]
fn a_row_left_out_and_drawn_again_answers_its_number_only_once_painted_again() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let decline = drawn(w.state()).unwrap().decline;
    let _ = crate::gate::take_authorized();

    w.rt.update(|s, _| redraw_rows(s, |rows| rows.decline = None));
    w.rt.frame(0.);
    assert!(
        rect_of(&w.rt, "permission-answer-2").is_none(),
        "Decline left out"
    );
    digit_key(&mut w, '2', true);
    w.rt.update(|s, _| redraw_rows(s, |rows| rows.decline = decline));
    w.rt.frame(0.);
    digit_key(&mut w, '2', false);
    w.rt.frame(0.);
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(
        crate::gate::take_authorized().is_empty(),
        "'2' passed the gate for a row not yet painted again"
    );
    assert!(answers(&a).is_empty(), "an answer was sent");

    // Painted now. A drawing that changes no row, in the key's frame,
    // keeps it painted.
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    digit_key(&mut w, '2', true);
    w.rt.update(|s, _| redraw_rows(s, |_| {}));
    w.rt.frame(0.);
    digit_key(&mut w, '2', false);
    w.rt.frame(0.);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
}

/// While an answer is on its way the review draws no rows. Number key
/// `digit`, handled in the frame whose poll takes the reply that nothing
/// was sent, which brings fresh rows, must answer nothing: the person never
/// saw those rows. Once they are drawn, the same key answers.
fn number_while_sending(digit: char) {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let release = a.pause_reply(ANSWER);
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-2");
    w.until("the answer on its way", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Sending))
    });
    w.rt.frame(0.);
    assert!(
        rect_of(&w.rt, "permission-answer-1").is_none()
            && rect_of(&w.rt, "permission-answer-2").is_none(),
        "rows drawn while sending"
    );
    assert_eq!(answers(&a).len(), 1);
    let _ = crate::gate::take_authorized();

    in_the_mailbox(&mut w, release);
    physical_number(&mut w, digit);
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    // What the key did, all at once: the operations that passed the gate,
    // how often the key store asked the person, and how many answers went.
    let passed: Vec<_> = crate::gate::take_authorized()
        .into_iter()
        .map(|operation| (operation.kind, operation.choice))
        .collect();
    assert_eq!(
        (passed, prompt.asked(), answers(&a).len()),
        (vec![], 0, 1),
        "'{digit}' answered rows never drawn"
    );

    let fresh = drawn(w.state()).unwrap();
    assert_eq!(fresh.status, Some(Status::NotSent));
    assert!(
        fresh.allow.is_some_and(|b| Some(b) != before.allow)
            && fresh.decline.is_some_and(|b| Some(b) != before.decline),
        "fresh rows {fresh:?}"
    );
    physical_number(&mut w, digit);
    if digit == '1' {
        w.until("the key store's check", |_| prompt.asked() == 1);
    } else {
        w.until("the second Decline", |_| answers(&a).len() == 2);
    }
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_one_pressed_while_an_answer_was_on_its_way_never_answers_the_fresh_allow_its_frame_brings() {
    number_while_sending('1');
}

#[test]
fn a_two_pressed_while_an_answer_was_on_its_way_never_answers_the_fresh_decline_its_frame_brings() {
    number_while_sending('2');
}
