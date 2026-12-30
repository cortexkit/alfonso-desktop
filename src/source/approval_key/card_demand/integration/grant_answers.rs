//! Answering a listed permission review from its window over a paired
//! computer's recorded link: the rows the grant driver draws, a press from
//! the person's own pointer, and the one answer it sends.

use alfonso_core::gate::DWELL;
use alfonso_core::wire::conn::{PairedError, PairedFailure};

use super::super::super::grant::{Drawn, Status};
use super::*;
use crate::screen_tests::{click, rect_of};

mod arriving;
mod assisted;
mod automation;
mod bundle;
mod choices;
mod cutoffs;
mod dropped;
mod keys;
mod lasting_ready;
mod lost;
mod paired_settings;
mod retained;
mod same_frame;
mod scenes;
pub(super) mod served;
mod setup;
mod sign_in;
mod signing;
mod time;
mod under_way;

const ANSWER: &str = "consent.answer";

/// What the review in the first window draws for answering.
pub(super) fn drawn(s: &App) -> Option<Drawn> {
    s.data
        .approval_keys
        .grant_drawn(s.windows.number(s.windows.first_id()), opened_serial(s))
        .cloned()
}

/// The footer's line, if it shows one.
fn status(w: &Window) -> Option<String> {
    w.rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("permission-status"))
        .and_then(|e| e.text)
}

fn answers(link: &Recorder) -> Vec<Value> {
    link.asked()
        .into_iter()
        .filter(|call| call.method == ANSWER)
        .map(|call| {
            assert!(call.write, "an answer goes as a write");
            call.params
        })
        .collect()
}

fn decline_params() -> Value {
    json!({
        "elicitationId": ID,
        "choiceId": "decline",
        "clientFeatures": ["grant-card", "grant-card-groups"],
    })
}

/// The filing computer's reply once this desktop's Decline is final there.
fn declined_here() -> Vec<u8> {
    let mut record = card(ID);
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    record["answeredAtMs"] = json!(NOW);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    serde_json::to_vec(&json!({
        "result": {"ok": true, "alreadyAnswered": false, "elicitation": record}
    }))
    .unwrap()
}

/// A window whose review of the card listed on computer A offers both
/// answers, with a gate that has been active and unmoved for the dwell
/// under the window's own number, as a person's would be.
fn reviewing() -> (Window, Arc<Recorder>) {
    let (w, a, _) = Window::paired(false);
    reviewing_over(w, a)
}

/// [`reviewing`], in a window already paired with computer A over `a`.
fn reviewing_over(mut w: Window, a: Arc<Recorder>) -> (Window, Arc<Recorder>) {
    w.list(Some(A), &[ID]);
    w.open(ID);
    // Decline is offered at once, but Allow only once the read of computer
    // A's registration that opening the review starts has answered, on the
    // link's own thread. A press on Decline keeps its row while Allow
    // arrives (`arriving`); the tests here start from the review's final
    // rows, so neither row comes or goes under them.
    w.until("both answers offered", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
    });
    settle_gate(&mut w);
    (w, a)
}

/// Gives the first window a gate that has been active and unmoved for the
/// dwell under the window's own number, as a person's would be.
fn settle_gate(w: &mut Window) {
    w.rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::default();
        crate::gate::focus(s, true, tx);
    });
    // The window's clock moves on past the gate's dwell.
    w.rt.frame(DWELL.as_secs_f64() + 0.1);
    w.rt.frame(0.);
}

fn press(w: &mut Window, key: &str) {
    let rect = rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(&mut w.rt, rect);
}

/// Reads the review to its end, as a person does before they allow it.
fn read(w: &mut Window) {
    crate::screen_tests::read_card(&mut w.rt);
}

/// However late the registration read that brings Allow answers, the
/// review [`reviewing`] hands a test already has its final rows.
#[test]
fn reviewing_returns_only_once_the_read_that_offers_allow_has_answered() {
    let (w, a, _) = Window::paired(false);
    let release = a.pause_reply(PAIRED);
    let link = a.clone();
    let late = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        while reads(&link) < 2 {
            assert!(Instant::now() < deadline, "the review never read");
            thread::sleep(Duration::from_millis(1));
        }
        // Answers well after the window could have drawn Decline alone.
        thread::sleep(Duration::from_millis(300));
        release.send(()).unwrap();
    });
    let (mut w, _a) = reviewing_over(w, a);
    late.join().unwrap();
    let held = drawn(w.state()).unwrap();
    assert!(
        held.allow.is_some() && held.decline.is_some(),
        "both answers offered: {held:?}"
    );
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(drawn(w.state()), Some(held), "the rows stay as handed over");
}

#[test]
fn holding_decline_across_reopening_never_answers_the_new_review() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let old = drawn(w.state()).unwrap().decline.unwrap();
    let [x, y, width, height] = rect_of(&w.rt, "permission-answer-2").unwrap();
    let point = (x + width / 2., y + height / 2.);
    let _ = crate::gate::take_authorized();
    w.rt.pointer_down(point.0, point.1);
    w.rt.frame(0.);
    w.close();
    w.open(ID);
    w.until("new decline", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some_and(|v| v != old))
    });
    w.rt.frame(0.);
    let [x, y, width, height] = rect_of(&w.rt, "permission-answer-2").unwrap();
    assert!(
        (x..x + width).contains(&point.0) && (y..y + height).contains(&point.1),
        "the release must hit the reopened Decline to test its binding"
    );
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(0.);
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut w, "permission-answer-2");
    w.until("fresh press closes", |s| opened_serial(s) == 0);
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_pointer_press_on_decline_sends_once_to_the_filing_computer_and_accepted_closes_the_review() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    assert!(answers(&a).is_empty(), "showing the review sends nothing");
    press(&mut w, "permission-answer-2");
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
fn an_answer_still_on_its_way_shows_sending_and_its_late_reply_closes_the_review() {
    let (mut w, a) = reviewing();
    w.list(Some(A), &[ID, "second-review"]);
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("the answer on its way", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Sending))
    });
    w.rt.frame(0.);
    assert_eq!(status(&w).as_deref(), Some(Status::Sending.words()));
    assert!(rect_of(&w.rt, "permission-answer-2").is_none(), "no rows");
    assert_eq!(w.state().data.approvals.cards[ID].state, "pending");
    assert_eq!(answers(&a), vec![decline_params()]);
    // The reply comes back through the app's inbox from the runtime the
    // write went on, and only then closes the review.
    release.send(()).unwrap();
    w.until("the late reply closes the review", |s| {
        opened_serial(s) == 0
    });
    assert!(!w.state().data.approvals.cards.contains_key(ID));
    assert_eq!(
        w.state().data.approvals.cards["second-review"].state,
        "pending"
    );
    assert_eq!(answers(&a).len(), 1);
}

/// Approvals tells its lists that a card is settled before it replies to the
/// answer that settled it. The person's own answer isn't somebody else's.
#[test]
fn a_card_that_leaves_its_list_before_the_reply_closes_with_it_and_blames_nobody() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("one answer in transport", |_| answers(&a).len() == 1);
    w.list(Some(A), &[]);
    assert!(!w.state().data.approvals.cards.contains_key(ID));
    let blames = |w: &Window| {
        let words = alfonso_core::panes::ask_dialog::NO_LONGER_WAITING;
        w.rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(words))
    };
    for _ in 0..5 {
        w.rt.frame(0.);
        assert!(!blames(&w), "the reply isn't here yet");
    }
    assert_ne!(opened_serial(w.state()), 0, "the page waits for its reply");
    release.send(()).unwrap();
    w.until("the reply closes the review", |s| opened_serial(s) == 0);
    assert_eq!(answers(&a), vec![decline_params()]);
}

#[test]
fn a_late_accepted_answer_does_not_remove_a_card_filed_again_at_the_same_id() {
    let (mut w, a) = reviewing();
    let original = w.state().data.approvals.cards[ID].clone();
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("one answer in transport", |_| answers(&a).len() == 1);
    // Both lists arrive in one drain. The replacement looks identical, but
    // it has a new observation number and the receipt is not for it.
    w.list(Some(A), &[]);
    assert!(!w.state().data.approvals.cards.contains_key(ID));
    w.list(Some(A), &[ID]);
    assert_eq!(w.state().data.approvals.cards[ID], original);
    release.send(()).unwrap();
    w.until("the original answer settles", |s| {
        lost::phase(s) == Some(alfonso_core::grant_approval::SlotPhase::Settled)
    });
    served::idle(&mut w);
    assert_eq!(w.state().data.approvals.cards[ID], original);
    assert_eq!(answers(&a), vec![decline_params()]);
}

#[test]
fn a_refused_answer_leaves_no_rows_in_its_review_while_a_reopened_one_gets_fresh_ones() {
    let (mut w, a) = reviewing();
    a.refuse_when(
        ANSWER,
        json!({}),
        br#"{"code":"elicitation_invalid_answer","message":"no"}"#,
    );
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-2");
    w.until("the refusal", |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Refused))
    });
    let after = drawn(w.state()).unwrap();
    assert_eq!((after.allow, after.decline), (None, None));
    assert_eq!(status(&w).as_deref(), Some(Status::Refused.words()));
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
    assert_eq!(w.state().data.approvals.cards[ID].state, "pending");
    assert_eq!(answers(&a), vec![decline_params()]);

    // Some frames later the review still offers nothing.
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(drawn(w.state()), Some(after));

    // Opening the review again is a new review, with a fresh Decline.
    w.close();
    w.open(ID);
    w.until("the reopened review's own Decline", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status != Some(Status::Refused)
                && drawn.decline.is_some_and(|b| Some(b) != before.decline)
        })
    });
    assert_eq!(answers(&a).len(), 1, "nothing more was sent");
}

#[test]
fn an_unsent_answer_says_so_and_offers_fresh_rows() {
    let (mut w, a) = reviewing();
    a.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let before = drawn(w.state()).unwrap().decline.unwrap();
    press(&mut w, "permission-answer-2");
    w.until("the unsent note with a fresh Decline", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status == Some(Status::NotSent)
                && drawn.decline.is_some_and(|binding| binding != before)
        })
    });
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    assert_eq!(answers(&a), vec![decline_params()]);
    assert_ne!(opened_serial(w.state()), 0, "the review stays open");
}

#[test]
fn idle_frames_work_nothing_out_and_a_cover_retires_the_drawn_rows() {
    let (mut w, _a) = reviewing();
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    let projections = |w: &Window| w.state().data.approval_keys.grant.projections;
    let before = projections(&w);
    for _ in 0..10 {
        w.rt.frame(0.);
    }
    assert_eq!(projections(&w), before, "idle frames work out no rows");
    let card = &w.state().data.approvals.cards[ID];
    let timer = w.state().data.approval_keys.grant_timer();
    assert!(
        timer.is_some_and(|at| at > NOW && at <= card.expires_at.unwrap()),
        "one timer, for the next deadline ahead: {timer:?}"
    );

    let first = drawn(w.state()).unwrap().decline.unwrap();
    w.cover();
    w.until("the cover ends the review", |s| drawn(s).is_none());
    w.close();
    w.until("a fresh Decline after the cover", |s| {
        drawn(s).is_some_and(|drawn| drawn.decline.is_some_and(|binding| binding != first))
    });
}
