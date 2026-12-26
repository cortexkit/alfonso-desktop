//! How a delete ends: received, not sent, unanswered, refused, or stopped
//! by a changed link; and where the window that asked goes then.

use super::*;

/// The words the sheet says of how its delete stands.
fn says(rig: &Rig, words: &str) -> bool {
    element(&rig.rt, OUTCOME).is_some() && drawn_text(&rig.rt, words)
}

/// A delete that never left, and one whose answer was lost: the row and the
/// chat stay, the sheet says how it stands, and nothing goes again until a
/// new press on Try again, which sends the very same request.
#[test]
fn an_unsent_or_unanswered_delete_goes_again_only_by_a_press_and_under_its_key() {
    for lost in [false, true] {
        let Chat { mut rig, a, chat } = showing_chat();
        if lost {
            a.lose_next("session.delete");
        }
        ask(&mut rig.rt);
        next_key(&mut rig, "first-key");
        next_key(&mut rig, "second-key");
        confirm(&mut rig.rt);
        let (wanted, words) = if lost {
            (
                Stage::Ambiguous,
                "Studio didn\u{2019}t answer. The session may already be deleted.",
            )
        } else {
            (
                Stage::NotSent,
                "The request didn\u{2019}t reach Studio. Nothing was deleted.",
            )
        };
        until_stage(&mut rig, wanted);
        settle(&mut rig.rt, 2);
        assert!(says(&rig, words), "{wanted:?} not said");
        assert!(drawn_text(&rig.rt, "Try again"));
        let first = sent(&a);
        assert_eq!(first, [json!({"id": ROW, "request_key": "first-key"})]);
        rig.settle();
        assert!(sent(&a).is_empty(), "{wanted:?}: went again by itself");
        assert!(is_listed(&rig) && copy_of(&rig, &chat).exists());
        assert_eq!(shown(&rig).as_ref(), Some(&chat));

        // Closed and asked for again, it is still that same delete.
        click_key(&mut rig.rt, CANCEL);
        assert_eq!(stage(&rig), None);
        ask(&mut rig.rt);
        assert_eq!(stage(&rig), Some(wanted));
        assert!(says(&rig, words));

        a.script.queue_reply(Archive::QuickSessions, "delete");
        a.script.set_rows(vec![]);
        confirm(&mut rig.rt);
        rig.until("the session gone", |rig| !is_listed(rig));
        rig.settle();
        assert_eq!(sent(&a), first, "{wanted:?}: Try again changed the request");
        back_on_the_page(&rig);
        nothing_stored(&mut rig, &chat);
    }
}

/// A refused delete is over: the row stays, the sheet offers only Close,
/// and Delete session… asks afresh under a new key.
#[test]
fn a_refused_delete_ends_and_the_next_one_is_a_new_request() {
    let Chat { mut rig, a, chat } = showing_chat();
    a.script.queue_refusal("session.delete", "host_unavailable");
    next_key(&mut rig, "refused-key");
    next_key(&mut rig, "fresh-key");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    until_stage(&mut rig, Stage::Refused);
    settle(&mut rig.rt, 2);
    assert!(says(&rig, "Studio didn\u{2019}t delete this session."));
    assert!(element(&rig.rt, CONFIRM).is_none(), "a refused key retried");
    assert_eq!(
        element(&rig.rt, CANCEL).and_then(|close| close.label),
        Some("Close".to_owned())
    );
    rig.settle();
    assert_eq!(stage(&rig), Some(Stage::Refused));
    assert_eq!(sent(&a), [json!({"id": ROW, "request_key": "refused-key"})]);
    assert!(is_listed(&rig) && copy_of(&rig, &chat).exists());

    click_key(&mut rig.rt, CANCEL);
    ask(&mut rig.rt);
    assert_eq!(stage(&rig), Some(Stage::Asking), "not a fresh confirmation");
    assert!(element(&rig.rt, OUTCOME).is_none());
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    assert_eq!(sent(&a), [json!({"id": ROW, "request_key": "fresh-key"})]);
}

/// The program that runs the chat doesn't answer, so the computer finishes the
/// delete by itself: the sheet says so and offers no second press. Once its
/// watch says that the session is gone, the window that asked goes Back.
#[test]
fn a_delete_the_computer_finishes_by_itself_needs_no_second_press() {
    let Chat { mut rig, a, chat } = showing_chat();
    a.script
        .queue_refusal("session.delete", "session_delete_waiting");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    until_stage(&mut rig, Stage::Continues);
    settle(&mut rig.rt, 2);
    assert!(says(&rig, quick_delete::CONTINUES));
    assert!(element(&rig.rt, CONFIRM).is_none());
    assert_eq!(sent(&a).len(), 1);

    // Asked for again, it is still that delete.
    click_key(&mut rig.rt, CANCEL);
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
    click_key(&mut rig.rt, MORE);
    click_key(&mut rig.rt, FIRST_LINE);
    settle(&mut rig.rt, 2);
    assert_eq!(stage(&rig), Some(Stage::Continues));
    assert!(
        element(&rig.rt, CONFIRM).is_none(),
        "nothing to press again"
    );
    assert!(sent(&a).is_empty());

    deleted_elsewhere(&a);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    back_on_the_page(&rig);
    nothing_stored(&mut rig, &chat);
}

/// While its request is out the sheet takes no second press; Cancel closes
/// it, and the receipt then takes the window Back only where it still shows
/// that session, once.
#[test]
fn the_deleting_window_goes_back_once_and_only_from_that_sessions_chat() {
    // The window moved on to another session: its page stays.
    let Chat { mut rig, a, chat } = showing_chat();
    a.script.set_rows(vec![
        row_of("open-chat", A, "Studio", ROW),
        row_of("open-code-web", A, "Studio", "qs_other"),
    ]);
    a.notice(&json!({"version": 1, "changed": ["qs_other"]}));
    rig.until("both listed", |rig| rig.rows(1, A).len() == 2);
    let release = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    assert_eq!(stage(&rig), Some(Stage::Deleting));
    assert!(drawn_text(&rig.rt, quick_delete::DELETING));
    assert!(element(&rig.rt, CONFIRM).is_some_and(|button| button.disabled));
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, CONFIRM);
    rig.settle();
    assert_eq!(sent(&a).len(), 1, "a second press while one is out");
    click_key(&mut rig.rt, CANCEL);
    queue_chat(&a, Runner::OpenCode, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_other");
    let other = shown(&rig).expect("the other session");
    assert_ne!(other, chat);
    a.script
        .set_rows(vec![row_of("open-code-web", A, "Studio", "qs_other")]);
    release.send(()).unwrap();
    rig.until("the session gone", |rig| rig.rows(1, A) == ["qs_other"]);
    rig.settle();
    assert_eq!(shown(&rig), Some(other), "the receipt moved another page");
    nothing_stored(&mut rig, &chat);
    // Back passes over the deleted session, to the page.
    back(&mut rig.rt);
    back_on_the_page(&rig);

    // The window shows it over another session: Back goes there, not
    // further, however many frames follow.
    let Chat { mut rig, a, chat } = showing_chat();
    a.script.set_rows(vec![
        row_of("open-chat", A, "Studio", ROW),
        row_of("open-code-web", A, "Studio", "qs_other"),
    ]);
    a.notice(&json!({"version": 1, "changed": ["qs_other"]}));
    rig.until("both listed", |rig| rig.rows(1, A).len() == 2);
    queue_chat(&a, Runner::OpenCode, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_other");
    let other = shown(&rig).expect("the other session");
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, ROW);
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    a.script
        .set_rows(vec![row_of("open-code-web", A, "Studio", "qs_other")]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| rig.rows(1, A) == ["qs_other"]);
    rig.settle();
    assert_eq!(shown(&rig), Some(other), "Back went other than once");
}

/// The first request's receipt comes after its link was replaced and Try
/// again sent the same request: the session goes once, the window goes Back
/// once, and the second receipt changes nothing.
#[test]
fn a_receipt_that_races_a_retry_removes_the_session_once() {
    let Chat { mut rig, a, chat } = showing_chat();
    let first = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    assert_eq!(stage(&rig), Some(Stage::Deleting));
    let went = sent(&a);

    // The computer is paired again over a new link.
    let again = Recorder::new();
    again
        .script
        .set_rows(vec![row_of("open-chat", A, "Studio", ROW)]);
    rig.link("fa", Some(&again));
    until_stage(&mut rig, Stage::Ambiguous);
    rig.settle();
    assert!(sent(&again).is_empty(), "the delete went over the new link");
    rig.ready_again(A, &again);
    rig.until("a new review", |rig| {
        element(&rig.rt, CONFIRM).is_some_and(|button| !button.disabled)
    });
    let second = again.hold_next("session.delete");
    again.script.queue_reply(Archive::QuickSessions, "delete");
    confirm(&mut rig.rt);
    assert_eq!(sent(&again), went, "the retry is another request");

    again.script.set_rows(vec![]);
    first.send(()).unwrap();
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    back_on_the_page(&rig);
    nothing_stored(&mut rig, &chat);
    // The second receipt finds the session gone already.
    second.send(()).unwrap();
    rig.settle();
    back_on_the_page(&rig);
    assert!(sent(&a).is_empty() && sent(&again).is_empty());
}

/// A session of this computer is deleted over its own connection, and the
/// sheet calls it "This computer", not by its name.
#[test]
fn a_session_of_this_computer_goes_over_its_own_connection() {
    use crate::source::quick_sessions::recorders::row;
    use crate::source::quick_sessions::tests::HERE;
    let mut rig = super::super::chat::connected((1280., 800.));
    let script = rig.service().script.clone();
    rig.until("this computer watched", |_| script.watches() > 0);
    rig.settle();
    script.set_rows(vec![row(HERE, "Studio", ROW)]);
    rig.service()
        .notice(json!({"version": 1, "changed": [ROW]}));
    rig.until("the row listed", |rig| rig.rows(1, HERE) == [ROW]);
    assert!(rig.rail(1).unwrap().rows[0].here, "the rail names it");
    rig.ready_here();
    click_row(&mut rig.rt, HERE, ROW);
    assert!(shown(&rig).is_some());
    let asked = |rig: &Rig| -> Vec<Value> {
        rig.service()
            .received()
            .into_iter()
            .filter(|got| got.op == "session.delete")
            .map(|got| got.body["params"].clone())
            .collect()
    };
    script.queue_refusal("session.delete", "host_unavailable");
    next_key(&mut rig, "refused-key");
    next_key(&mut rig, "delete-chat");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    until_stage(&mut rig, Stage::Refused);
    settle(&mut rig.rt, 2);
    assert!(says(
        &rig,
        "This computer didn\u{2019}t delete this session."
    ));
    click_key(&mut rig.rt, CANCEL);
    ask(&mut rig.rt);
    script.queue_reply(Archive::QuickSessions, "delete");
    script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| rig.rows(1, HERE).is_empty());
    rig.settle();
    assert_eq!(
        asked(&rig),
        [
            json!({"id": ROW, "request_key": "refused-key"}),
            json!({"id": ROW, "request_key": "delete-chat"}),
        ]
    );
    back_on_the_page(&rig);
}

/// The sheet was reviewed over one link; the computer is paired again before
/// the press. That press sends nothing over either link, and only a new
/// press on the new link's review does.
#[test]
fn a_press_reviewed_over_a_replaced_link_deletes_nothing() {
    let Chat { mut rig, a, .. } = showing_chat();
    ask(&mut rig.rt);
    let (stale, session) = match &*rig.rt.state.windows.first().dialog {
        Some(Dialog::QuickDelete(opened)) => (opened.review.unwrap(), opened.asked.clone()),
        _ => panic!("no sheet"),
    };
    let again = Recorder::new();
    again
        .script
        .set_rows(vec![row_of("open-chat", A, "Studio", ROW)]);
    rig.link("fa", Some(&again));
    rig.until("the computer away", |rig| {
        says(rig, "Studio can\u{2019}t be reached.")
    });
    assert!(element(&rig.rt, CONFIRM).is_some_and(|button| button.disabled));
    rig.ready_again(A, &again);
    rig.until("a new review", |rig| {
        element(&rig.rt, CONFIRM).is_some_and(|button| !button.disabled)
    });
    a.script.queue_reply(Archive::QuickSessions, "delete");
    again.script.queue_reply(Archive::QuickSessions, "delete");
    settle_gate(&mut rig.rt);
    crate::gate::take_authorized();
    rig.rt.update(move |s, tx| {
        use crate::source::quick_sessions::deletes::press;
        assert!(!press(s, &session, stale, tx), "a stale review deleted");
    });
    rig.settle();
    assert!(sent(&a).is_empty() && sent(&again).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(is_listed(&rig));

    again.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    assert!(sent(&a).is_empty());
    assert_eq!(sent(&again).len(), 1);
}
