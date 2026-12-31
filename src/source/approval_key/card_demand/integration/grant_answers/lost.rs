//! An answer whose reply this computer never got, so it may have arrived:
//! the one card read it gets by itself, Check again, and what the review
//! says meanwhile. A read only tells the rules where the card stands; the
//! answer is never sent again.

use alfonso_core::gate::Press;
use alfonso_core::grant_approval::SlotPhase;
use alfonso_core::panes::ask_dialog::approval::permission::unavailable_status;
use alfonso_core::permission_words::ANSWERED;
use alfonso_core::wire::conn::{PairedError, PairedFailure};

use super::served::{list_of, list_reply, unknown_payload};
use super::*;
use crate::source::approval_key::grant::{self, CheckAgain};
use crate::state::WindowId;

pub(super) const GET: &str = "consent.get";
pub(super) const CHECK_AGAIN: &str = "permission-check-again";
/// The window [`Window::open_other`] opens.
const OTHER: &str = "second-review-window";

/// Every answer goes out and its reply is lost on the way back.
pub(super) fn lose_answers(link: &Recorder) {
    link.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
}

/// The card reads asked of `link`, by their parameters.
pub(super) fn gets(link: &Recorder) -> Vec<Value> {
    link.asked()
        .into_iter()
        .filter(|call| call.method == GET)
        .map(|call| {
            assert!(!call.write, "a card read writes nothing");
            call.params
        })
        .collect()
}

pub(super) fn get_params() -> Value {
    json!({
        "elicitationId": ID,
        "clientFeatures": ["grant-card", "grant-card-groups", "grant-card-secrets", "grant-card-batch", "grant-card-alternatives", "served-time"],
    })
}

/// A card read's reply while the card is still waiting for an answer.
pub(super) fn still_pending() -> Vec<u8> {
    serde_json::to_vec(&json!({"result": card(ID)})).unwrap()
}

/// A card read's reply once this desktop's Decline is final there.
fn answered() -> Vec<u8> {
    let mut record = card(ID);
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    record["answeredAtMs"] = json!(NOW);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    serde_json::to_vec(&json!({"result": record})).unwrap()
}

pub(super) fn phase(s: &App) -> Option<SlotPhase> {
    s.data.approval_keys.grant_phase(A, ID)
}

/// What the review in the window `which` draws for answering.
fn drawn_in(s: &App, which: WindowId) -> Option<Drawn> {
    let serial = match Shown::peek(&s.windows.get(which).dialog) {
        Some(Dialog::Ask(opened)) => opened.serial(),
        _ => return None,
    };
    s.data
        .approval_keys
        .grant_drawn(s.windows.number(which), serial)
        .cloned()
}

fn other(s: &App) -> WindowId {
    s.windows.id_of(Some(OTHER))
}

/// Check again as the first window draws it, once it does.
#[track_caller]
pub(super) fn offered(w: &mut Window) -> CheckAgain {
    w.until("Check again offered", |s| {
        drawn(s).is_some_and(|drawn| drawn.check_again.is_some())
    });
    w.rt.frame(0.);
    drawn(w.state()).unwrap().check_again.unwrap()
}

/// A press of `control` in the window `which`, as `press`.
fn check_again(
    w: &mut Window,
    which: impl Fn(&App) -> WindowId,
    press: Press,
    control: CheckAgain,
) {
    w.rt.update(|s, _| {
        let which = which(s);
        grant::check_again(s, which, press, control);
    });
    for _ in 0..3 {
        w.rt.frame(0.);
    }
}

/// Decline pressed on a review whose answer is lost, then the card read
/// that follows by itself fails: the answer is unconfirmed.
fn unconfirmed() -> (Window, Arc<Recorder>, CheckAgain) {
    let (mut w, a) = reviewing();
    lose_answers(&a);
    press(&mut w, "permission-answer-2");
    let control = offered(&mut w);
    assert_eq!(phase(w.state()), Some(SlotPhase::Unconfirmed));
    assert_eq!(gets(&a), vec![get_params()]);
    assert_eq!(answers(&a), vec![decline_params()]);
    (w, a, control)
}

#[test]
fn a_lost_answer_gets_one_card_read_and_a_pending_card_then_takes_only_a_fresh_press() {
    let (mut w, a) = reviewing();
    lose_answers(&a);
    a.reply_when(GET, json!({}), still_pending());
    let release = a.pause_reply(GET);
    let before = drawn(w.state()).unwrap().decline.unwrap();
    press(&mut w, "permission-answer-2");
    w.until("the card read under way", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Checking))
    });
    w.until("one card read asked", |_| !gets(&a).is_empty());
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(status(&w).as_deref(), Some(Status::Checking.words()));
    assert!(rect_of(&w.rt, "permission-answer-2").is_none(), "no rows");
    assert!(rect_of(&w.rt, CHECK_AGAIN).is_none());
    assert_eq!(gets(&a), vec![get_params()], "one read by itself");

    // The card is still waiting: the answer never arrived, and the card is
    // free again, for a press under a binding no earlier press had.
    release.send(()).unwrap();
    w.until("a fresh Decline", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status != Some(Status::Checking) && drawn.decline.is_some_and(|b| b != before)
        })
    });
    assert_eq!(phase(w.state()), Some(SlotPhase::Free));
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(gets(&a).len(), 1);
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent again");
}

#[test]
fn closing_the_review_while_its_answer_is_out_still_gets_the_one_read_and_reopening_offers_check_again()
 {
    let (mut w, a) = reviewing();
    lose_answers(&a);
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("the answer on its way", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Sending))
    });
    w.close();
    let _ = release.send(());
    // The read goes out with no window showing the card. Nothing answers
    // it here, so it fails.
    w.until("the one card read and its failure", |s| {
        gets(&a).len() == 1 && phase(s) == Some(SlotPhase::Unconfirmed)
    });
    w.open(ID);
    let control = offered(&mut w);
    assert_eq!(control.serial, opened_serial(w.state()));
    assert_eq!(drawn(w.state()).unwrap().status, Some(Status::Unconfirmed));
    assert_eq!(status(&w).as_deref(), Some(Status::Unconfirmed.words()));
    assert!(rect_of(&w.rt, CHECK_AGAIN).is_some());
    assert!(rect_of(&w.rt, "permission-answer-2").is_none(), "no rows");
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(gets(&a), vec![get_params()], "no second read by itself");
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent again");
}

/// Check again shares the answer rows' keyboard handling. Even when a
/// screen reader activates the button, it must only read the card.
#[test]
fn check_again_by_keyboard_or_screen_reader_never_repeats_the_answer() {
    for screen_reader in [false, true] {
        let (mut w, a, _) = unconfirmed();
        assisted::checking(&mut w, None);
        a.reply_when(GET, json!({}), still_pending());
        let release = a.pause_reply(GET);
        if screen_reader {
            assisted::assisted(&mut w, CHECK_AGAIN);
        } else {
            keys::tab_to(&mut w, CHECK_AGAIN);
            crate::screen_tests::physical_return(&mut w.rt);
        }
        w.until("one more read of the same card", |s| {
            gets(&a).len() >= 2 && drawn(s).is_some_and(|d| d.status == Some(Status::Checking))
        });
        assert_eq!(gets(&a), vec![get_params(); 2]);
        assert!(rect_of(&w.rt, CHECK_AGAIN).is_none());
        release.send(()).unwrap();
        w.until("a new decision is available", |s| {
            drawn(s).is_some_and(|d| d.decline.is_some() && d.check_again.is_none())
        });
        assert_eq!(phase(w.state()), Some(SlotPhase::Free));
        assert!(assisted::recorder(&w).asks.is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(gets(&a), vec![get_params(); 2]);
        assert_eq!(answers(&a), vec![decline_params()]);
    }
}

#[test]
fn check_again_reads_once_without_the_gate_and_a_failed_read_offers_it_anew() {
    let (mut w, a, first) = unconfirmed();
    // Redraws keep the number Check again was drawn under.
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(drawn(w.state()).unwrap().check_again, Some(first));

    // A press drawn under another number, or one the gate doesn't count,
    // reads nothing.
    let stale = CheckAgain {
        token: first.token + 1_000,
        ..first
    };
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, stale);
    check_again(&mut w, |s| s.windows.first_id(), Press::Refused, first);
    assert_eq!(gets(&a).len(), 1);

    let _ = crate::gate::take_authorized();
    let release = a.pause_reply(GET);
    press(&mut w, CHECK_AGAIN);
    w.until("the read Check again asked for", |s| {
        gets(&a).len() >= 2
            && drawn(s).is_some_and(|drawn| {
                drawn.status == Some(Status::Checking) && drawn.check_again.is_none()
            })
    });
    w.rt.frame(0.);
    assert_eq!(gets(&a), vec![get_params(); 2]);
    assert!(
        rect_of(&w.rt, CHECK_AGAIN).is_none(),
        "not drawn while held"
    );
    assert_eq!(status(&w).as_deref(), Some(Status::Checking.words()));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "Check again spends no authorization"
    );
    // Held while its read is out: the earlier control reads nothing.
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, first);
    assert_eq!(gets(&a).len(), 2);

    // The read fails too: the answer is unconfirmed again, under a number
    // the earlier control never had.
    release.send(()).unwrap();
    w.until("Check again offered anew", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status == Some(Status::Unconfirmed)
                && drawn
                    .check_again
                    .is_some_and(|again| again.token != first.token)
        })
    });
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, first);
    assert_eq!(gets(&a).len(), 2);
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent again");
    assert_eq!(phase(w.state()), Some(SlotPhase::Unconfirmed));
}

#[test]
fn a_read_held_in_one_window_holds_check_again_in_the_window_the_review_moves_to() {
    let (mut w, a, one) = unconfirmed();
    let _ = crate::gate::take_authorized();
    let release = a.pause_reply(GET);
    press(&mut w, CHECK_AGAIN);
    w.until("the read Check again asked for", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Checking))
    });
    // An ask's dialog is held by one window at a time. Shown in another
    // window while the read is out, the review offers no Check again there
    // either.
    w.close();
    w.open_other(ID);
    w.until("the second window checking", |s| {
        drawn_in(s, other(s)).is_some_and(|drawn| {
            drawn.status == Some(Status::Checking) && drawn.check_again.is_none()
        })
    });
    check_again(&mut w, other, Press::Direct, one);
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, one);
    assert_eq!(gets(&a), vec![get_params(); 2]);

    // The read fails: the second window offers Check again under its own
    // window and a new number, which the first window's control never had.
    release.send(()).unwrap();
    w.until("Check again in the second window", |s| {
        drawn_in(s, other(s)).is_some_and(|drawn| {
            drawn.status == Some(Status::Unconfirmed) && drawn.check_again.is_some()
        })
    });
    let two = drawn_in(w.state(), other(w.state()))
        .unwrap()
        .check_again
        .unwrap();
    assert_ne!(one.window, two.window);
    assert_ne!(one.token, two.token);
    check_again(&mut w, other, Press::Direct, one);
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, two);
    assert_eq!(gets(&a).len(), 2);

    // A screen reader's press there reads once more, with no computer
    // check and no authorization.
    check_again(&mut w, other, Press::Assistive, two);
    w.until("the third read", |_| gets(&a).len() == 3);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent again");
}

#[test]
fn a_card_read_that_finds_the_answer_final_settles_it_with_nothing_to_press() {
    let (mut w, a) = reviewing();
    lose_answers(&a);
    a.reply_when(GET, json!({}), answered());
    press(&mut w, "permission-answer-2");
    w.until("the answer settled", |s| {
        phase(s) == Some(SlotPhase::Settled)
    });
    // Whatever the read did to the dialog, a review of the card listed as
    // waiting once more offers nothing and says it can't be answered.
    w.close();
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("the settled review", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Settled))
    });
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    let drawn = drawn(w.state()).unwrap();
    assert_eq!(
        (drawn.allow, drawn.decline, drawn.check_again),
        (None, None, None)
    );
    assert_eq!(status(&w).as_deref(), Some(ANSWERED));
    assert!(rect_of(&w.rt, CHECK_AGAIN).is_none());
    assert_ne!(opened_serial(w.state()), 0, "not closed as answered here");
    assert_eq!(gets(&a), vec![get_params()], "a settled answer is not read");
    assert_eq!(answers(&a), vec![decline_params()]);
}

#[test]
fn an_unconfirmed_answer_is_let_go_at_its_slot_deadline_by_the_timer_alone() {
    let (mut w, a) = reviewing();
    // The slot is kept until the card's own deadline. The app's clock
    // stands just before it, so the timer set for it is due soon.
    let deadline = w.state().data.approvals.cards[ID].expires_at.unwrap();
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(deadline - 400);
        Shown::touch(&s.data.approvals);
    });
    w.until("Decline offered just before the deadline", |s| {
        drawn(s).is_some_and(|drawn| drawn.decline.is_some())
    });
    lose_answers(&a);
    press(&mut w, "permission-answer-2");
    offered(&mut w);
    assert_eq!(gets(&a).len(), 1);
    assert_eq!(phase(w.state()), Some(SlotPhase::Unconfirmed));
    w.until("the timer set for the deadline", |s| {
        s.data.approval_keys.grant_timer() == Some(deadline)
    });

    // Nothing but the timer wakes the app once the deadline has passed.
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(deadline + 1));
    let gone =
        |s: &App| phase(s).is_none() && drawn(s).is_none_or(|drawn| drawn.check_again.is_none());
    let until = Instant::now() + Duration::from_secs(8);
    while !gone(w.state()) {
        assert!(
            Instant::now() < until,
            "Check again never went at the deadline: slot {:?}, timer {:?}, deadline {deadline}",
            phase(w.state()),
            w.state().data.approval_keys.grant_timer(),
        );
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, CHECK_AGAIN).is_none());
    assert_eq!(gets(&a).len(), 1);
    assert_eq!(answers(&a), vec![decline_params()]);
}

/// The connection an answer went over breaks, which is the usual way to lose
/// one, and the filing computer comes back over another. Nothing is sent and no
/// button offered while it is away; the one read by itself, and Check again
/// after it, then go over the connection there is.
#[test]
fn a_lost_answer_is_read_over_the_connection_its_computer_came_back_on() {
    for by_itself in [true, false] {
        let (mut w, a) = reviewing();
        lose_answers(&a);
        let release = a.pause_reply(ANSWER);
        press(&mut w, "permission-answer-2");
        w.until("the answer on its way", |s| {
            drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Sending))
        });
        w.rt.update(|s, _| {
            s.data
                .links
                .stand_in(&[(A, "box-a")], vec![(A.to_owned(), None)]);
        });
        let _ = release.send(());
        w.until("the read is due", |s| phase(s) == Some(SlotPhase::Checking));
        for _ in 0..10 {
            w.rt.frame(0.);
        }
        assert!(gets(&a).is_empty(), "nothing to read over");
        // Without a link the review holds nothing to answer.
        assert_eq!(drawn(w.state()), None);
        assert!(rect_of(&w.rt, CHECK_AGAIN).is_none(), "no dead button");

        let b = paired(&w.approval);
        if by_itself {
            b.reply_when(GET, json!({}), still_pending());
        }
        w.rt.update(|s, _| links(s, &b, None));
        w.until("the one read, over the new connection", |_| {
            gets(&b).len() == 1
        });
        if !by_itself {
            // Nothing answered it.
            w.until("the answer unconfirmed", |s| {
                phase(s) == Some(SlotPhase::Unconfirmed)
            });
            w.close();
            w.list(Some(A), &[ID]);
            w.open(ID);
            let control = offered(&mut w);
            b.reply_when(GET, json!({}), still_pending());
            check_again(&mut w, |s| s.windows.first_id(), Press::Direct, control);
        }
        w.until("the card free again", |s| phase(s) == Some(SlotPhase::Free));
        w.close();
        w.list(Some(A), &[ID]);
        w.open(ID);
        w.until("a fresh Decline", |s| {
            drawn(s).is_some_and(|drawn| drawn.decline.is_some())
        });
        assert_eq!(gets(&b), vec![get_params(); if by_itself { 1 } else { 2 }]);
        assert!(gets(&a).is_empty());
        assert_eq!(answers(&a), vec![decline_params()]);
        assert!(answers(&b).is_empty(), "nothing is sent again");
    }
}

/// The filing computer lists a new request under the same id while this
/// computer's answer to the earlier one is unconfirmed. The answer slot,
/// and the one read the earlier answer may still ask for, stay the earlier
/// request's: the new request's review offers nothing to press and says it
/// can't be answered here, never how the earlier answer stands, and its
/// window gets no Check again. Listed as it was, the earlier request's
/// review offers Check again once more, and that reads.
#[test]
fn a_new_request_under_the_same_id_shows_nothing_of_the_earlier_ones_unconfirmed_answer() {
    let (mut w, a, earlier) = unconfirmed();
    let mut renewed = card(ID);
    unknown_payload(&mut renewed);
    w.rt.update(|s, _| {
        list_reply(s, Some(A), &list_of(&renewed));
    });
    w.until("the earlier request’s review closed", |s| {
        opened_serial(s) == 0
    });
    w.open(ID);
    w.until("the new request’s review", |s| drawn(s).is_some());
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    let shown = drawn(w.state()).unwrap();
    assert_eq!(
        (shown.allow, shown.decline, shown.status, shown.check_again),
        (None, None, None, None),
        "nothing of the earlier answer: {shown:?}"
    );
    assert_eq!(status(&w).as_deref(), Some(unavailable_status(false)));
    assert!(rect_of(&w.rt, CHECK_AGAIN).is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_none(), "no rows");
    // Check again as the earlier review drew it reads nothing here.
    check_again(&mut w, |s| s.windows.first_id(), Press::Direct, earlier);
    assert_eq!(phase(w.state()), Some(SlotPhase::Unconfirmed));
    assert_eq!(gets(&a), vec![get_params()], "no read for the new request");
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent");

    w.list(Some(A), &[ID]);
    w.until("the new request’s review closed", |s| {
        opened_serial(s) == 0
    });
    w.open(ID);
    let again = offered(&mut w);
    assert_ne!(again.token, earlier.token);
    assert_eq!(status(&w).as_deref(), Some(Status::Unconfirmed.words()));
    let _ = crate::gate::take_authorized();
    press(&mut w, CHECK_AGAIN);
    w.until("the read Check again asked for", |_| gets(&a).len() == 2);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(answers(&a), vec![decline_params()], "nothing is sent again");
}
