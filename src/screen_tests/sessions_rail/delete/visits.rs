//! A sheet deletes only in the showing of the session it was opened in, and
//! only while the computer's list has said ever since that the session's row
//! names that one session and no other row does: the row is proved. Once
//! either ended, its press deletes nothing, though the window shows the very
//! same session again; a sheet opened since does. A message and a hold on
//! Stop end the same way.

use super::*;
use crate::screen_tests::sessions_rail::chat::panes::{elsewhere, renew_chats, take_chats_out};
use crate::screen_tests::sessions_rail::chat::proof::rival;
use crate::screen_tests::sessions_rail::chat::{also_listed, open, second_row, until_followed};
use crate::screen_tests::sessions_rail::isolation::listed_with_fonsos;
use crate::source::quick_sessions::deletes::{self, Asked};
use crate::state::FIRST;

/// What window 1's sheet was opened for, and the review its button acts for.
fn asked(rig: &Rig) -> (Asked, Option<u64>) {
    match &*rig.rt.state.windows.first().dialog {
        Some(Dialog::QuickDelete(opened)) => (opened.asked.clone(), opened.review),
        _ => panic!("no sheet"),
    }
}

/// Presses the button of the sheet opened for `asked`, drawn for `review`,
/// before the window draws again. Returns whether a delete went.
fn press_drawn(rig: &mut Rig, asked: &Asked, review: u64) -> bool {
    settle_gate(&mut rig.rt);
    let (asked, mut went) = (asked.clone(), false);
    rig.rt
        .update(|s, tx| went = deletes::press(s, &asked, review, tx));
    went
}

/// Asks again and deletes, with one press and one request.
fn delete_afresh(rig: &mut Rig, a: &Recorder, left: Vec<Value>) {
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    a.script.set_rows(left);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    assert_eq!(sent(a).len(), 1);
}

/// The window shows another session, or its page, with the sheet open, and
/// comes back to the session: by Back, to the same visit, before anything
/// was drawn, or by its row, in a visit of its own.
#[test]
fn a_sheet_opened_in_a_showing_since_left_deletes_nothing() {
    for (case, returns) in [
        ("another session, then Back", true),
        ("its page, then the row", false),
    ] {
        let (mut rig, a) = listed_with_fonsos();
        also_listed(&mut rig, &a, 1, second_row());
        let chat = open(&mut rig, &a, ROW);
        ask(&mut rig.rt);
        let (old, review) = asked(&rig);
        let review = review.expect("a review");
        let serial = super::super::chat::visit(&rig.rt).serial();
        a.take_captured();
        crate::gate::take_authorized();
        rig.rt.update(|s, _| {
            if returns {
                assert!(area::open_chat(s, FIRST, &row_key_of(A, "qs_b")));
                area::back(s, FIRST);
            } else {
                area::leave(s, FIRST);
                assert!(area::open_chat(s, FIRST, &row_key_of(A, ROW)));
            }
        });
        assert_eq!(shown(&rig).as_ref(), Some(&chat), "{case}");
        let now = super::super::chat::visit(&rig.rt).serial();
        assert_eq!(now == serial, returns, "{case}");
        assert!(!press_drawn(&mut rig, &old, review), "{case}: it deleted");
        rig.settle();
        assert_eq!(stage(&rig), None, "{case}: the sheet stayed");
        assert_eq!(focused(&rig.rt), Some(sheet(&rig.rt)), "{case}");
        assert!(sent(&a).is_empty() && is_listed(&rig), "{case}");
        assert!(crate::gate::take_authorized().is_empty(), "{case}");

        until_followed(&mut rig, &chat);
        delete_afresh(&mut rig, &a, vec![second_row()]);
    }
}

/// Another window takes the chat out of the group the session's panes came
/// from: the sheet over the old panes closes and deletes nothing. Where it
/// only puts another pane in the chat's place the sheet stays, but the
/// actions menu, which hangs from the old pane, closes.
#[test]
fn a_sheet_over_panes_from_elsewhere_closes() {
    let (mut rig, a) = listed_with_fonsos();
    let chat = open(&mut rig, &a, ROW);
    a.take_captured();
    click_key(&mut rig.rt, MORE);
    assert!(element(&rig.rt, PANEL).is_some());
    elsewhere(&mut rig, renew_chats);
    rig.frames(3);
    assert!(element(&rig.rt, PANEL).is_none(), "the menu stayed");

    ask(&mut rig.rt);
    elsewhere(&mut rig, renew_chats);
    rig.frames(3);
    assert_eq!(
        stage(&rig),
        Some(Stage::Asking),
        "the same visit and source"
    );
    let (old, review) = asked(&rig);
    let review = review.expect("a review");
    elsewhere(&mut rig, take_chats_out);
    assert!(!press_drawn(&mut rig, &old, review), "it deleted");
    rig.settle();
    assert_eq!(stage(&rig), None, "the sheet stayed");
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
    assert!(sent(&a).is_empty() && is_listed(&rig));
    delete_afresh(&mut rig, &a, vec![]);
}

/// The row stops naming the session for sure while the sheet is open: the
/// button takes no press, and the sheet doesn't say the computer is away,
/// for it isn't. Once the row is proved again the button drawn before still
/// deletes nothing; the one drawn since does, once.
#[test]
fn a_press_reviewed_before_the_proof_went_deletes_nothing() {
    let Chat { mut rig, a, chat } = showing_chat();
    let unproved = rival("qs_rival", Some("thalamus-harness"));
    ask(&mut rig.rt);
    let (old, review) = asked(&rig);
    let review = review.expect("a review");
    also_listed(&mut rig, &a, 1, unproved);
    rig.settle();
    assert_eq!(asked(&rig), (old.clone(), None));
    assert!(element(&rig.rt, CONFIRM).is_some_and(|button| button.disabled));
    assert!(!drawn_text(&rig.rt, "Studio can\u{2019}t be reached."));
    assert!(drawn_text(
        &rig.rt,
        "Alfonso can\u{2019}t confirm this session on Studio right now."
    ));
    assert!(!press_drawn(&mut rig, &old, review));
    click_key(&mut rig.rt, CANCEL);
    let more = element(&rig.rt, MORE).expect("the actions");
    assert!(more.disabled && !more.focusable);

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    a.script
        .set_rows(vec![row_of("open-chat", A, "Studio", ROW)]);
    a.notice(&json!({"version": 2, "changed": [ROW], "deleted": ["qs_rival"]}));
    until_followed(&mut rig, &chat);
    ask(&mut rig.rt);
    let (again, fresh) = asked(&rig);
    assert_eq!(again, old, "the same showing");
    let fresh = fresh.expect("a new review");
    assert_ne!(fresh, review);
    assert!(
        !press_drawn(&mut rig, &old, review),
        "the old button deleted"
    );
    assert!(sent(&a).is_empty());
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    assert!(press_drawn(&mut rig, &again, fresh));
    assert!(!press_drawn(&mut rig, &again, fresh), "one press, twice");
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    assert_eq!(sent(&a).len(), 1);
    back_on_the_page(&rig);
}

/// The row stops being proved and is proved again before the window draws,
/// so nothing drawn ever showed it: the button drawn before is dead all the
/// same.
#[test]
fn a_proof_that_went_for_an_instant_ends_the_review() {
    let Chat { mut rig, a, chat } = showing_chat();
    ask(&mut rig.rt);
    let (old, review) = asked(&rig);
    let review = review.expect("a review");
    rig.rt
        .update(|s, _| s.data.quick_sessions.chats.withdraw(&chat));
    assert!(!press_drawn(&mut rig, &old, review), "it deleted");
    rig.settle();
    let (_, fresh) = asked(&rig);
    assert!(fresh.is_some_and(|fresh| fresh != review));
    assert!(sent(&a).is_empty() && is_listed(&rig));
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    assert_eq!(sent(&a).len(), 1);
}

/// The window goes to another session while its delete is out: the request
/// was sent and stands, so its receipt still takes the session away. The
/// window stays where it is.
#[test]
fn leaving_the_session_calls_no_sent_delete_back() {
    let (mut rig, a) = listed_with_fonsos();
    also_listed(&mut rig, &a, 1, second_row());
    let chat = open(&mut rig, &a, ROW);
    a.take_captured();
    let receipt = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    assert_eq!(stage(&rig), Some(Stage::Deleting));
    assert_eq!(sent(&a).len(), 1);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key_of(A, "qs_b")));
    });
    rig.settle();
    assert_eq!(stage(&rig), None, "the sheet stayed over another session");
    let other = shown(&rig);
    assert_ne!(other.as_ref(), Some(&chat));
    a.script.set_rows(vec![second_row()]);
    receipt.send(()).unwrap();
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    assert_eq!(shown(&rig), other);
    assert!(sent(&a).is_empty(), "a delete went again");
}
