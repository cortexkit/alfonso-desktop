//! What becomes of what was pressed for in a session once its window shows
//! something else, or once the session is gone. Nothing that had not gone
//! out by then ever does, though the window comes back to the very same
//! showing of it; what had gone out settles by its own answer.

use super::super::delete::{copy_of, saved_copy};
use super::super::rect_of;
use super::files::put_recorded_picture;
use super::sends::next_id;
use super::*;
use crate::source::quick_sessions::chats::send::{SEND, press_send};
use crate::source::quick_sessions::chats::stop::STOP;
use crate::source::quick_sessions::chats::{self, Outcome};

const WORDS: &str = "What's on this picture?";

/// Queues the answers to every step of a message with the recorded picture.
fn queue_picture(a: &Recorder) {
    for step in [
        "06-upload-begin",
        "07-upload-chunk",
        "08-upload-finish",
        "09-send-picture",
    ] {
        a.script
            .queue_reply(Archive::ChatV2, &Runner::ModelRunner.sample(step));
    }
}

/// Presses Send on window 1's box over `chat`, handing off the message's
/// first step.
fn send(rig: &mut Rig, chat: &QuickChatKey) {
    settle_gate(&mut rig.rt);
    let pressed = chat.clone();
    rig.rt.update(move |s, tx| {
        let at = chats::at(s, FIRST, &pressed);
        assert!(press_send(s, &at, SEND, tx), "the first step went");
    });
}

fn methods(sent: &[(String, Value, Option<Vec<u8>>)]) -> Vec<&str> {
    sent.iter().map(|(method, ..)| method.as_str()).collect()
}

fn outcome(rig: &Rig, chat: &QuickChatKey) -> Option<Outcome> {
    rig.host().chats.draft(1, chat)?.outcome.clone()
}

/// A second session listed beside the first, and the first shown.
fn beside() -> (Rig, Arc<Recorder>, QuickChatKey) {
    let (mut rig, a) = listed(Runner::ModelRunner);
    also_listed(&mut rig, &a, 1, second_row());
    let chat = open(&mut rig, &a, "qs_a");
    (rig, a, chat)
}

#[test]
fn delivery_proof_return_obeys_pending_upload_after_an_edit() {
    let (mut rig, a, chat) = beside();
    put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
    rig.frames(2);
    type_words(&mut rig.rt, &chat, WORDS);
    a.take_captured();
    let first = a.hold_next("upload.begin");
    queue_picture(&a);
    next_id(&mut rig, "quick-picture");
    send(&mut rig, &chat);
    rig.settle();
    assert_eq!(rig.host().chats.pending(&chat).count(), 1);
    type_words(&mut rig.rt, &chat, " Include the shelf.");
    assert!(
        box_words(&rig, &chat)
            .unwrap()
            .contains("Include the shelf.")
    );
    assert!(rig.host().chats.sending(1, &chat));
    assert!(
        element(&rig.rt, SEND).is_none_or(|el| el.disabled),
        "Send is still available"
    );
    let second = a.hold_next("upload.begin");
    next_id(&mut rig, "quick-correction");
    settle_gate(&mut rig.rt);
    return_in_box(&mut rig.rt, &chat);
    rig.frames(3);
    let count = rig.host().chats.pending(&chat).count();
    let requests = writes(&a);
    drop((first, second));
    assert_eq!(
        count,
        1,
        "new attempt while Send was disabled: {:?}",
        methods(&requests)
    );
    assert_eq!(methods(&requests), ["upload.begin"]);
}

/// A message's picture is still going up when its window shows another
/// session, or the form of a new one, and comes straight back: no further
/// step of it goes. The words and the picture are still in the box, and a
/// new press sends them.
#[test]
fn no_step_of_a_message_goes_once_its_window_showed_something_else() {
    for form in [false, true] {
        let (mut rig, a, chat) = beside();
        put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
        rig.frames(2);
        type_words(&mut rig.rt, &chat, WORDS);
        a.take_captured();
        queue_picture(&a);
        next_id(&mut rig, "quick-picture");
        let serial = visit(&rig.rt).serial();
        send(&mut rig, &chat);
        rig.rt.update(move |s, tx| {
            if form {
                crate::rail::quick_area::start(s, tx);
            } else {
                assert!(area::open_chat(s, FIRST, &row_key(A, "qs_b")));
            }
            assert_ne!(shown_in(s, FIRST).as_ref(), Some(&chat));
            crate::rail::quick_area::back(s, tx);
        });
        let chat = shown(&rig).expect("the first session again");
        assert_eq!(visit(&rig.rt).serial(), serial);
        rig.until("the message settled", |rig| {
            outcome(rig, &chat) == Some(Outcome::NotSent)
        });
        rig.settle();
        assert_eq!(methods(&writes(&a)), ["upload.begin"], "form {form}");
        assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
        assert_eq!(
            rig.host().chats.draft(1, &chat).unwrap().files.staged.len(),
            1
        );

        queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
        rig.rt.update(|s, _| chats::check_again(s, FIRST));
        until_followed(&mut rig, &chat);
        a.script
            .queue_reply(Archive::ChatV2, "model-runner-06-upload-begin");
        send(&mut rig, &chat);
        until_accepted(&mut rig, &chat, "the new press accepted");
        let sent = writes(&a);
        let sends = methods(&sent)
            .iter()
            .filter(|method| **method == "session.enqueue_user_message")
            .count();
        assert_eq!(sends, 1, "form {form}: {:?}", methods(&sent));
    }
}

/// A message's picture is still going up when Escape ends moving between the
/// session's panes: the window still shows the session, and the message goes
/// on and arrives.
#[test]
fn a_message_goes_on_when_escape_ends_moving_between_the_panes() {
    let (mut rig, a, chat) = beside();
    put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
    rig.frames(2);
    type_words(&mut rig.rt, &chat, WORDS);
    let pane = sheet(&rig.rt);
    super::super::focus(&mut rig.rt, &pane);
    super::super::press(&mut rig.rt, Key::Text("w".into()));
    assert!(rig.rt.state.navigated_pane(FIRST).is_some());
    a.take_captured();
    queue_picture(&a);
    next_id(&mut rig, "quick-picture");
    send(&mut rig, &chat);
    assert!(rig.host().chats.sending(1, &chat), "the upload is on");
    super::super::press(&mut rig.rt, Key::Escape);
    assert_eq!(rig.rt.state.navigated_pane(FIRST), None);
    assert_eq!(shown(&rig).as_ref(), Some(&chat), "Escape left the session");
    until_accepted(&mut rig, &chat, "the message accepted");
    let sent = writes(&a);
    let sent = methods(&sent);
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert_eq!(sent.last(), Some(&"session.enqueue_user_message"));
}

/// Stop is held when its window shows another session and comes back before
/// the hold would have ended: the turn goes on.
#[test]
fn a_hold_on_stop_ends_with_the_showing_it_began_in() {
    let (mut rig, a, chat) = beside();
    running(&mut rig, &a, &chat, "run-quick");
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-04-stop");
    in_front(&mut rig.rt);
    settle_gate(&mut rig.rt);
    let [x, y, w, h] = rect_of(&rig.rt, STOP).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rig.rt.pointer_down(x, y);
    for _ in 0..8 {
        rig.rt.frame(0.05);
    }
    assert!(chats::stop::progress(&rig.rt.state, FIRST, &chat).is_some());
    rig.rt.update(|s, tx| {
        assert!(area::open_chat(s, FIRST, &row_key(A, "qs_b")));
        crate::rail::quick_area::back(s, tx);
    });
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
    for _ in 0..50 {
        rig.rt.frame(0.05);
    }
    rig.rt.pointer_up(x, y);
    rig.settle();
    assert!(writes(&a).is_empty(), "the hold outlived its showing");
}

/// The message itself went out, and its receipt comes while the window
/// shows another session: the box is empty once the window is back, unless
/// the person had typed on, whose words then stay.
#[test]
fn a_receipt_that_comes_behind_another_session_empties_only_the_words_it_was_for() {
    for typed_on in [false, true] {
        let (mut rig, a, chat) = beside();
        type_words(&mut rig.rt, &chat, "And the second shelf?");
        a.take_captured();
        next_id(&mut rig, "quick-second");
        a.script
            .queue_reply(Archive::ChatV1, "model-runner-03-send");
        send(&mut rig, &chat);
        rig.rt.update(|s, _| {
            if typed_on {
                chats::field(s, FIRST, &chat, None).insert(" Or the third?");
                chats::keep(s, FIRST, &chat);
            }
            assert!(area::open_chat(s, FIRST, &row_key(A, "qs_b")));
        });
        rig.until("the receipt taken", |rig| {
            rig.host().chats.pending(&chat).next().is_none()
        });
        assert_ne!(shown(&rig).as_ref(), Some(&chat));
        back(&mut rig.rt);
        let left = if typed_on {
            "And the second shelf? Or the third?"
        } else {
            ""
        };
        assert_eq!(box_words(&rig, &chat).as_deref(), Some(left));
        assert_eq!(writes(&a).len(), 1);
    }
}

/// Studio's session is deleted, as its watch says or as its whole list no
/// longer has it, while window 1 shows it or has it behind Back. Its saved
/// copy goes and the words stay. In a session shown, a message a step of
/// which was out may have arrived, and one whose first step never went is
/// not sent; neither goes on or can go again. Back makes nothing of the
/// session again.
#[test]
fn a_session_that_is_gone_takes_its_copy_and_leaves_the_words() {
    for (named, behind) in [(true, false), (true, true), (false, false), (false, true)] {
        let case = format!("named by the watch {named}, behind Back {behind}");
        let (mut rig, a, chat) = beside();
        type_words(&mut rig.rt, &chat, "the first window's");
        assert!(saved_copy(&mut rig, &chat).exists());
        let mut pressed = None;
        if behind {
            open(&mut rig, &a, "qs_b");
        } else {
            // One message in each of two windows, the first one's on its way.
            rig.rt.update(|s, _| {
                s.open_test_window("w2");
                let w2 = s.windows.id(Some("w2")).unwrap();
                assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
                chats::field(s, w2, &chat, None).insert("the second window’s");
                chats::keep(s, w2, &chat);
                let [out, unsent] = [s.windows.first_id(), w2].map(|window| {
                    let at = chats::at(s, window, &chat);
                    let (from, route) = chats::review(s, window, &at).unwrap();
                    chats::begin_send(s, &from, &route).unwrap()
                });
                assert!(chats::dispatch_step(s, &out, &chats::Step::Send).is_some());
                pressed = Some((out, unsent));
            });
        }
        rig.rt
            .update(|s, _| drop(s.data.quick_sessions.chats.take_settled()));
        a.script.set_rows(vec![second_row()]);
        let mut version = 2;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rig.host().chats.sendable(&chat) {
            assert!(std::time::Instant::now() < deadline, "{case}: still there");
            a.notice(&if named {
                json!({"version": version, "deleted": ["qs_a"]})
            } else {
                json!({"version": version, "changed": ["qs_b"]})
            });
            version += 1;
            rig.settle();
        }
        assert!(
            !copy_of(&rig, &chat).exists(),
            "{case}: the saved copy stayed"
        );
        assert!(rig.host().chats.pending(&chat).next().is_none(), "{case}");
        if let Some((out, unsent)) = &pressed {
            rig.rt.update(|s, _| {
                let mut settled = s.data.quick_sessions.chats.take_settled();
                settled.sort_by_key(|settled| format!("{settled:?}"));
                assert_eq!(
                    settled,
                    [
                        chats::Settled::NotSent(unsent.clone()),
                        chats::Settled::PossiblyReceived(out.clone())
                    ],
                    "{case}"
                );
            });
            assert_eq!(outcome(&rig, &chat), Some(Outcome::PossiblyReceived));
        } else {
            back(&mut rig.rt);
        }
        a.take_captured();
        rig.settle();
        assert_eq!(shown(&rig).as_ref(), Some(&chat), "{case}");
        assert_eq!(
            box_words(&rig, &chat).as_deref(),
            Some("the first window's"),
            "{case}"
        );
        assert!(identity(&rig.rt).ends_with(crate::chat::quick::LAST_KNOWN));
        // The copy the first window shows stays while it shows it; behind
        // Back there is none left, and the Chat says so. The panes beside it
        // read nothing in this test, and say so in either case.
        let chat_pane = format!("/{}/", sheet(&rig.rt));
        let said = rig.rt.elements().into_iter().any(|e| {
            !e.exiting
                && e.path.contains(&chat_pane)
                && e.text.as_deref() == Some(crate::source::quick_sessions::look::UNAVAILABLE)
        });
        assert_eq!(said, behind, "{case}: {:?}", drawn_texts(&rig.rt));
        settle_gate(&mut rig.rt);
        return_in_box(&mut rig.rt, &chat);
        rig.settle();
        assert_eq!(chat_requests(&a), Vec::<String>::new(), "{case}");
        // A chat is saved when it is left.
        back(&mut rig.rt);
        rig.settle();
        assert!(!copy_of(&rig, &chat).exists(), "{case}: saved again");
    }
}

/// Studio's watch ends and starts again: that is no word on any session. The
/// chat keeps its copy, its name says it is only the last known until the
/// list is read again, and then it is read on.
#[test]
fn a_watch_that_ends_deletes_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    let named = identity(&rig.rt);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    // The next watch waits a second after this one's end.
    a.end_watch();
    rig.until("the name marked", |rig| {
        identity(&rig.rt).ends_with(crate::chat::quick::LAST_KNOWN)
    });
    assert!(rig.host().chats.sendable(&chat), "the session retired");
    assert!(drawn_text(&rig.rt, Runner::ModelRunner.reply()), "the copy");
    rig.until("the list read again", |rig| identity(&rig.rt) == named);
    until_followed(&mut rig, &chat);
    assert!(writes(&a).is_empty());
}
