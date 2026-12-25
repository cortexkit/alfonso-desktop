//! The first message's one press: what it sends, that it sends it once, and
//! what a new attempt and a retry of one that never left send.

use alfonso_core::panes::quick_sessions::OpenState;

use super::super::chat::{Runner, prompt, queue_chat, shown as chat_shown, until_drawn};
use super::*;
use crate::rail::quick_form::{MESSAGE, TEXT_ONLY};
use crate::screen_tests::physical_return;
use crate::source::quick_sessions::forms::send::{self, operation};
use crate::source::quick_sessions::recorders::{Archive, Captured, Kind, row_of};

/// How the last message of `desk`'s form stands.
fn attempt(desk: &Desk) -> Option<OpenState> {
    forms::attempt(&desk.rig.rt.state, desk.id).cloned()
}

/// Where the element that holds the keyboard lies among the others.
fn keyboard_path(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| e.path)
}

/// The exact bytes of every open `recorder` carried since last asked.
fn bodies(recorder: &Recorder) -> Vec<Vec<u8>> {
    recorder
        .take_captured()
        .into_iter()
        .filter(|got: &Captured| matches!(got.kind, Kind::Change(_)))
        .map(|got| got.body)
        .collect()
}

#[test]
fn send_opens_the_session_once_as_recorded_with_its_folder_and_no_parts() {
    for by_key in [false, true] {
        let case = format!("by key {by_key}");
        let mut desk = unplaced().on_studio().with_recorded_choices();
        desk.types("Hello");
        desk.until_sends();
        desk.next_ids(&["open-folder", "message-example"]);
        let recorded = desk
            .a
            .script
            .queue_open("open-folder", A, STUDIO, "qs_folder");
        queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
        desk.a.take_captured();
        let picks = desk.form().picks().clone();
        crate::gate::take_authorized();
        if by_key {
            settle_gate(&mut desk.rig.rt);
            focus(&mut desk.rig.rt, &words_key(desk.id));
            physical_return(&mut desk.rig.rt);
        } else {
            desk.send();
        }
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(&picks, "Hello")],
            "{case}: one press, one authorization"
        );
        desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
        desk.rig.settle();
        let sent = bodies(&desk.a);
        assert_eq!(
            sent,
            [serde_json::to_vec(&recorded).unwrap()],
            "{case}: not the recorded request, once"
        );
        let params: Value = serde_json::from_slice(&sent[0]).unwrap();
        assert_eq!(params["params"]["folder"], SECOND_FOLDER, "{case}");
        assert!(params["params"].get("parts").is_none(), "{case}: parts");
        assert!(
            params["params"]["message"].get("parts").is_none(),
            "{case}: parts"
        );

        // The session's own chat stands in the form's place, its row is in
        // the list, and Back goes to the page, never to the form again.
        let chat = chat_shown(&desk.rig).unwrap();
        assert_eq!(chat.session(), "quick-session-folder", "{case}");
        desk.rig
            .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
        assert!(forms::form(&desk.rig.rt.state, desk.id).is_none(), "{case}");
        // Once the computer reports the new session and lists it, its chat
        // is read and drawn, ready for the next message.
        desk.a
            .script
            .set_rows(vec![row_of("open-folder", A, STUDIO, "qs_folder")]);
        desk.a
            .notice(&json!({"version": 1, "changed": ["qs_folder"]}));
        until_drawn(&mut desk.rig, Runner::ModelRunner.reply());
        let path = keyboard_path(&desk.rig.rt);
        let chat_box = prompt(&desk.rig.rt);
        assert!(
            path.as_ref().is_some_and(|path| path.contains(&chat_box)),
            "{case}: the keyboard is at {path:?}, not in the chat's box"
        );
        desk.rig.rt.update(crate::rail::quick_area::back);
        settle(&mut desk.rig.rt, 2);
        assert!(
            desk.rig
                .rt
                .state
                .windows
                .first()
                .quick_sessions
                .area
                .is_none(),
            "{case}: Back to the page"
        );
        assert!(bodies(&desk.a).is_empty(), "{case}: sent again");
    }
}

#[test]
fn a_message_that_never_left_goes_again_byte_for_byte_after_a_new_press() {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.a.take_captured();
    // No answer is set for it: the link says it couldn't carry it.
    desk.send();
    desk.until_says("Your message didn\u{2019}t reach Studio. Send it again.");
    assert_eq!(attempt(&desk), Some(OpenState::NotSent));
    assert_eq!(desk.box_words(), "Hello", "the words are kept");
    let first = bodies(&desk.a);
    assert_eq!(first.len(), 1);
    desk.rig.settle();
    assert!(bodies(&desk.a).is_empty(), "sent again on its own");

    crate::gate::take_authorized();
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    desk.send();
    desk.rig.settle();
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "a press of its own"
    );
    assert_eq!(bodies(&desk.a), first, "not the same request again");

    // Any change makes it another message, with ids of its own.
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.a.take_captured();
    desk.send();
    desk.until_says("Your message didn\u{2019}t reach Studio. Send it again.");
    let first = desk.sent().pop().unwrap();
    desk.types("!");
    settle(&mut desk.rig.rt, 2);
    assert!(
        !drawn_text(
            &desk.rig.rt,
            "Your message didn\u{2019}t reach Studio. Send it again."
        ),
        "said of other words"
    );
    desk.send();
    desk.rig.settle();
    let second = desk.sent().pop().expect("the changed message");
    assert_eq!(second["message"]["text"], "Hello!");
    fresh(&first, &second);
}

/// Checks that `second` went out under none of `first`'s ids.
#[track_caller]
pub(super) fn fresh(first: &Value, second: &Value) {
    assert_ne!(first["request_key"], second["request_key"], "the key again");
    assert_ne!(
        first["message"]["client_message_id"], second["message"]["client_message_id"],
        "the message's id again"
    );
}

#[test]
fn a_press_sends_nothing_from_a_window_a_script_drives_or_for_an_earlier_review() {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    let id = desk.id;

    // Every change of what the form shows makes a new review.
    let review = |desk: &Desk| desk.form().review().expect("a review");
    let mut old = review(&desk);
    desk.types("!");
    for change in [
        |s: &mut App, id| forms::pick_folder(s, id, FIRST_FOLDER),
        |s: &mut App, id| forms::pick_persona(s, id, CHAT),
        |s: &mut App, id| forms::pick_project(s, id, "proj_example"),
    ] {
        desk.rig.until("a new review", |rig| {
            forms::form(&rig.rt.state, id).is_some_and(|form| form.review().is_some())
        });
        let new = review(&desk);
        assert_ne!(new, old);
        settle_gate(&mut desk.rig.rt);
        crate::gate::take_attempted();
        desk.rig
            .rt
            .update(move |s, tx| assert!(!send::press(s, id, old, SEND, tx)));
        assert!(
            crate::gate::take_attempted().is_empty(),
            "an earlier review reached the gate"
        );
        old = new;
        desk.rig.rt.update(move |s, _| change(s, id));
    }
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "sent for an earlier review");

    // A window a script drives has a review and sends nothing for it.
    desk.until_sends();
    let now = review(&desk);
    desk.rig.rt.update(move |s, tx| {
        s.windows.first_mut().gate.look_only();
        assert!(
            !send::press(s, id, now, SEND, tx),
            "a look-only window sent"
        );
    });
    press(&mut desk.rig.rt, Key::Enter);
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "a look-only window wrote");
    assert_eq!(attempt(&desk), None);
    assert_eq!(desk.box_words(), "Hello!");
}

#[test]
fn nothing_is_sent_before_the_form_is_whole_and_the_box_says_what_it_takes() {
    let mut desk = unplaced().on_studio();
    assert!(drawn_text(&desk.rig.rt, MESSAGE));
    assert!(desk.words_in(COMPOSER).contains(&TEXT_ONLY.to_owned()));
    desk.types("  ");
    desk.choose(PROJECT, ONE_ROOT);
    settle(&mut desk.rig.rt, 2);
    assert!(!desk.sends(), "only spaces");
    desk.types("Hello");
    desk.until_sends();
    // Return on a field opens its choices and sends nothing.
    settle_gate(&mut desk.rig.rt);
    for field in [COMPUTER, PROJECT, FOLDER, RUNNER, MODEL] {
        focus(&mut desk.rig.rt, field);
        press(&mut desk.rig.rt, Key::Enter);
        press(&mut desk.rig.rt, Key::Escape);
        assert_eq!(shown(&desk.rig), Some(desk.id), "{field}");
    }
    desk.rig.settle();
    assert!(desk.sent().is_empty());
    assert!(element(&desk.rig.rt, BAR).is_some());
}
