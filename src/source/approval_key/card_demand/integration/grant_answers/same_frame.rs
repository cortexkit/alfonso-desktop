//! What a window shows in the very frame that takes the reply that settles
//! where a permission review's card stands. The card read that follows a
//! lost answer is taken by the grant driver late in the window's poll:
//! after the frame's model, whose pending list is drawn from the listed
//! cards, was built, and after reviews of cards that changed were closed.
//! What the read applied to the listed cards still has to show in that
//! frame, because a window at rest may draw no other for a while.

use alfonso_core::grant_approval::SlotPhase;
use tokio::sync::oneshot;

use super::lost::{GET, get_params, gets, lose_answers, phase};
use super::*;

/// What one frame showed of the card listed under [`ID`].
#[derive(Debug, PartialEq)]
struct Frame {
    /// The card's deadline, if the card is listed.
    listed: Option<Option<i64>>,
    /// The same, from the model the frame drew the pending list from.
    pending_list: Option<Option<i64>>,
    /// Whether the review stayed open in the first window.
    review_open: bool,
    /// Whether the frame drew the review.
    review_drawn: bool,
}

fn frame(w: &Window) -> Frame {
    let s = w.state();
    Frame {
        listed: s.data.approvals.cards.get(ID).map(|card| card.expires_at),
        pending_list: s
            .model
            .asks
            .iter()
            .find(|ask| ask.id == ID)
            .map(|ask| ask.expires),
        review_open: opened_serial(s) != 0,
        review_drawn: rect_of(&w.rt, "permission-body").is_some(),
    }
}

/// A card read's reply carrying `record`.
fn read_reply(record: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": record})).unwrap()
}

/// The card as paired computer [`A`], which filed it, holds it once this
/// desktop's Decline answer is final there.
fn answered() -> Value {
    let mut record = card(ID);
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    record["answeredAtMs"] = json!(NOW);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    record
}

/// The card as computer A holds it once its deadline passed unanswered.
fn expired() -> Value {
    let mut record = card(ID);
    record["state"] = json!("expired");
    record
}

/// The card still waiting, under a deadline a minute earlier than listed.
fn earlier_deadline() -> Value {
    let mut record = card(ID);
    let listed = record["expiresAtMs"].as_i64().unwrap();
    record["expiresAtMs"] = json!(listed - 60_000);
    record
}

/// A review whose Decline answer went out and whose reply was lost, with
/// the one card read that follows by itself held at the recorded link to
/// [`A`] until the returned sender releases its reply, `readback`.
fn checking(readback: Value) -> (Window, Arc<Recorder>, oneshot::Sender<()>) {
    let (mut w, a) = reviewing();
    lose_answers(&a);
    a.reply_when(GET, json!({}), read_reply(readback));
    let release = a.pause_reply(GET);
    press(&mut w, "permission-answer-2");
    w.until("the card read held at the link", |s| {
        gets(&a).len() == 1 && drawn(s).is_some_and(|d| d.status == Some(Status::Checking))
    });
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(frame(&w).review_drawn, "the review shows its card checking");
    (w, a, release)
}

/// Draws one frame at a time until one changes what is listed under [`ID`],
/// and returns what that very frame showed.
#[track_caller]
fn frame_that_changes_the_card(w: &mut Window) -> Frame {
    let before = w.state().data.approvals.cards.get(ID).cloned();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        w.rt.frame(0.);
        if w.state().data.approvals.cards.get(ID) != before.as_ref() {
            return frame(w);
        }
        assert!(Instant::now() < deadline, "the card read never landed");
        thread::sleep(Duration::from_millis(2));
    }
}

/// Draws idle frames and returns what the last one showed.
fn idle(w: &mut Window) -> Frame {
    for _ in 0..10 {
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
    frame(w)
}

/// Checks what the frame that took the card read showed, then that idle
/// frames after it show the same, write neither the model nor the listed
/// cards, and send nothing more.
#[track_caller]
fn shown_at_once(w: &mut Window, a: &Recorder, taken: Frame, expected: Frame) {
    let after = idle(w);
    assert_eq!(taken, expected, "the frame that took the read");
    assert_eq!(after, expected, "idle frames after it");
    let model = crate::shown::ShownBy::version(&w.state().model);
    let approvals = Shown::version(&w.state().data.approvals);
    assert_eq!(idle(w), expected);
    assert_eq!(crate::shown::ShownBy::version(&w.state().model), model);
    assert_eq!(Shown::version(&w.state().data.approvals), approvals);
    assert_eq!(gets(a), vec![get_params()], "one card read");
    assert_eq!(answers(a), vec![decline_params()], "one answer");
}

/// The card read finds this desktop's answer final: the card leaves the
/// list, and in that same frame the pending list drops it and its review
/// closes.
#[test]
fn a_card_read_finding_the_answer_final_shows_in_the_frame_that_takes_it() {
    let (mut w, a, release) = checking(answered());
    release.send(()).unwrap();
    let taken = frame_that_changes_the_card(&mut w);
    assert_eq!(phase(w.state()), Some(SlotPhase::Settled));
    let gone = Frame {
        listed: None,
        pending_list: None,
        review_open: false,
        review_drawn: false,
    };
    shown_at_once(&mut w, &a, taken, gone);
}

/// The card read finds the card expired: it leaves the list in that same
/// frame too.
#[test]
fn a_card_read_finding_the_card_expired_shows_in_the_frame_that_takes_it() {
    let (mut w, a, release) = checking(expired());
    release.send(()).unwrap();
    let taken = frame_that_changes_the_card(&mut w);
    let gone = Frame {
        listed: None,
        pending_list: None,
        review_open: false,
        review_drawn: false,
    };
    shown_at_once(&mut w, &a, taken, gone);
}

/// The card read finds the card still waiting under another deadline: the
/// pending list shows the new deadline in that frame, and the review of
/// the card as it was closes, as for any replaced card.
#[test]
fn a_card_read_finding_a_replaced_deadline_shows_in_the_frame_that_takes_it() {
    let (mut w, a, release) = checking(earlier_deadline());
    let listed = w.state().data.approvals.cards[ID].expires_at.unwrap();
    release.send(()).unwrap();
    let taken = frame_that_changes_the_card(&mut w);
    let replaced = Frame {
        listed: Some(Some(listed - 60_000)),
        pending_list: Some(Some(listed - 60_000)),
        review_open: false,
        review_drawn: false,
    };
    shown_at_once(&mut w, &a, taken, replaced);
}

/// A review whose Decline answer paired computer [`A`], which filed the
/// card, accepted in the answer's own reply, with no event on its pending
/// list's watch after it. Returns the window, the recorded link to [`A`]
/// and what the very frame that took the reply showed.
fn accepted_at_once() -> (Window, Arc<Recorder>, Frame) {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("the answer on its way", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Sending))
    });
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        w.rt.frame(0.);
        // Taking the accepted reply closes the review it was sent from.
        if opened_serial(w.state()) == 0 {
            let taken = frame(&w);
            return (w, a, taken);
        }
        assert!(Instant::now() < deadline, "the reply never landed");
        thread::sleep(Duration::from_millis(2));
    }
}

/// No later watch event is needed to remove a confirmed answer from both
/// lists in the frame that closes the review.
#[test]
fn an_accepted_answer_shows_in_the_frame_that_takes_its_reply() {
    let (mut w, a, taken) = accepted_at_once();
    assert_eq!(phase(w.state()), Some(SlotPhase::Settled));
    assert_eq!(taken.listed, None, "no card waits after acceptance");
    assert_eq!(taken.pending_list, None, "no stale row in the model");
    assert!(
        !taken.review_drawn,
        "the review closed before the frame drew"
    );
    assert_eq!(
        taken.pending_list, taken.listed,
        "the pending list as listed"
    );
    assert_eq!(idle(&mut w), taken, "idle frames show the same");
    assert!(gets(&a).is_empty(), "an accepted answer is not read");
    assert_eq!(answers(&a), vec![decline_params()], "one answer");
}
