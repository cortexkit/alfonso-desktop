//! A press on Decline in the very frame in which Allow first enables. A
//! review offers Decline at once and Allow only once the read of the filing
//! computer's registration has answered, so the person can press Decline
//! just as Allow arrives. Decline's row keeps its binding then, and the
//! press answers once, as it would on rows that stood still. A press drawn
//! under a Decline binding the review no longer offers still does nothing.

use alfonso_core::wire::conn::{PairedError, PairedFailure};
use tokio::sync::oneshot;

use super::assisted::{answer, checking, confirmed, recorder};
use super::*;

/// A window whose review takes only Decline, with its gate settled as
/// [`reviewing`]'s is. The read of
/// computer A's registration that brings Allow is held until the test
/// sends on the channel returned.
fn declining_alone() -> (Window, Arc<Recorder>, oneshot::Sender<()>) {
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
    assert!(
        w.rt.elements().iter().any(|row| {
            row.key.as_deref() == Some("permission-answer-1") && row.disabled && !row.exiting
        }),
        "Allow is drawn but takes no press"
    );
    (w, a, release)
}

/// Lets the held registration read answer, and waits until its answer is
/// in the app's mailbox without drawing a frame, so the next frame both
/// takes it and delivers whatever press the test makes first.
fn allow_in_the_mailbox(w: &mut Window, release: oneshot::Sender<()>) {
    let posted = w.arrivals.load(Ordering::SeqCst);
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while w.arrivals.load(Ordering::SeqCst) == posted {
        assert!(
            Instant::now() < deadline,
            "the registration read never answered"
        );
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        drawn(w.state()).is_some_and(|drawn| drawn.allow.is_none()),
        "the window has not taken the answer yet"
    );
}

/// The frame just drawn took the registration read's answer, which offers
/// Allow.
#[track_caller]
fn allow_arrived(w: &Window) {
    assert!(
        proof(w.state(), Some(A)).is_some(),
        "the read that brings Allow answered in the press's frame"
    );
}

#[test]
fn a_pointer_press_on_decline_answers_once_when_allow_arrives_in_its_frame() {
    let (mut w, a, release) = declining_alone();
    a.reply_when(ANSWER, json!({}), declined_here());
    let [x, y, width, height] = rect_of(&w.rt, "permission-answer-2").unwrap();
    let point = (x + width / 2., y + height / 2.);
    let _ = crate::gate::take_authorized();
    w.rt.pointer_down(point.0, point.1);
    w.rt.frame(0.);
    allow_in_the_mailbox(&mut w, release);
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(0.);
    allow_arrived(&w);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "the press on Decline passed the gate once"
    );
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(answers(&a).len(), 1, "nothing is sent again");
}

#[test]
fn a_screen_readers_press_on_decline_answers_once_when_allow_arrives_in_its_frame() {
    let (mut w, a, release) = declining_alone();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    allow_in_the_mailbox(&mut w, release);
    assert!(
        w.rt.accessibility_action("permission-answer-2", rune::accesskit::Action::Click, None),
        "permission-answer-2 takes a screen reader's press"
    );
    w.rt.frame(0.);
    allow_arrived(&w);
    let asks: Vec<_> = recorder(&w)
        .asks
        .iter()
        .map(|ask| ask.summary.clone())
        .collect();
    assert_eq!(asks, ["Decline 1 permission"], "one computer check asked");
    assert!(answers(&a).is_empty(), "nothing sent before confirmation");
    assert!(
        answer(&mut w, 0, confirmed()),
        "the window waited for the check"
    );
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(answers(&a).len(), 1, "nothing is sent again");
}

/// Rune never delivers a held pointer's release to a row drawn under
/// another key, so this makes the older row's press directly, as that row
/// was drawn, to show the review itself refuses it.
#[test]
fn a_press_drawn_with_an_older_decline_binding_sends_nothing() {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    a.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let first = w.state().windows.first_id();
    let stale = crate::panes::ask_dialog::decline_as_drawn(w.state(), first).unwrap();
    let before = drawn(w.state()).unwrap().decline.unwrap();
    press(&mut w, "permission-answer-2");
    w.until("the unsent note with a fresh Decline", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status == Some(Status::NotSent)
                && drawn.decline.is_some_and(|binding| binding != before)
        })
    });
    assert_eq!(answers(&a).len(), 1);
    let _ = crate::gate::take_authorized();

    w.rt.update(|s, tx| stale(s, tx));
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(
        recorder(&w).asks.is_empty(),
        "no computer check for the older Decline"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(answers(&a).len(), 1, "nothing more was sent");

    // The same press made for the Decline drawn now does reach the review.
    let fresh = crate::panes::ask_dialog::decline_as_drawn(w.state(), first).unwrap();
    w.rt.update(|s, tx| fresh(s, tx));
    w.rt.frame(0.);
    assert_eq!(
        recorder(&w).asks.len(),
        1,
        "the current Decline asks its check"
    );
}
