//! How a first message ends: refused for one of its choices, with no clear
//! answer, with a session that isn't the one asked for, or with a session
//! whose chat opens only where the form still shows as it was sent.

use alfonso_core::panes::quick_sessions::OpenState;

use super::super::chat::{Runner, queue_chat, shown as chat_shown, until_drawn};
use super::sends::fresh;
use super::*;
use crate::rail::quick_area::AREA;
use crate::rail::quick_form::{
    AGAIN, CHOOSE_MODEL, MISMATCH, NO_FOLDER, SENDING, missing_words, model_words, no_folder_words,
    unanswered_words,
};
use crate::source::quick_sessions::recorders::{Archive, page, personas_of, row_of};

/// A form on Studio with the recorded choices made and "Hello" typed.
pub(super) fn written() -> Desk {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    desk
}

/// [`written`], with its message sent under the recorded ids: Studio made
/// session `qs_folder` for it, and the answer was lost on the way back.
pub(super) fn unanswered() -> Desk {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    desk.a.lose_next("session.open");
    desk.send();
    desk.until_says(&unanswered_words(STUDIO));
    assert_eq!(desk.sent().len(), 1);
    desk
}

/// The session `qs_folder` that message made, as Studio lists it.
pub(super) fn made() -> Value {
    row_of("open-folder", A, STUDIO, "qs_folder")
}

#[test]
fn a_failed_spending_check_only_repeats_on_a_new_press() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_refusal("session.open", "spend_check_unavailable");
    desk.send();
    desk.until_says("The chat didn’t start because your spending couldn’t be checked. Try again in a few minutes.");
    let first = desk.sent();
    assert_eq!(first.len(), 1);
    assert_eq!(desk.box_words(), "Hello");
    desk.rig.settle();
    assert!(desk.sent().is_empty());
    assert!(desk.sends());
    desk.a
        .script
        .queue_refusal("session.open", "session_open_unconfirmed");
    desk.rig.rt.frame(1.);
    settle_gate(&mut desk.rig.rt);
    desk.send();
    desk.until_says(&unanswered_words(STUDIO));
    assert_eq!(desk.sent(), first);
    assert!(!desk.sends());
}

#[test]
fn a_refused_choice_is_named_and_the_next_message_goes_under_fresh_ids() {
    let other = "Studio refused this session: refused in a test";
    for (code, says, fixes) in [
        ("model_unavailable", model_words(STUDIO), &[(MODEL, "Example Other")][..]),
        (
            "project_not_found",
            "This project isn\u{2019}t registered on Studio. Choose another project.".into(),
            &[(PROJECT, ONE_ROOT)],
        ),
        ("session_needs_folder", no_folder_words(STUDIO), &[(PROJECT, ONE_ROOT)]),
        (
            "folder_not_approved",
            "This folder isn\u{2019}t approved for the project on Studio. Choose another folder."
                .into(),
            &[(FOLDER, FIRST_FOLDER)],
        ),
        (
            "host_unavailable",
            "Model Runner can\u{2019}t start a quick session on Studio right now. Choose another runner, or pick it again to retry."
                .into(),
            &[(RUNNER, "Model Runner")],
        ),
        ("request_key_reused", other.into(), &[(FOLDER, SECOND_FOLDER)]),
    ] {
        let mut desk = written();
        desk.a.script.queue_refusal("session.open", code);
        desk.send();
        desk.until_says(&says);
        assert_eq!(desk.words_in(NOTICE), std::slice::from_ref(&says), "{code}");
        assert_eq!(desk.box_words(), "Hello", "{code}: the words are kept");
        let first = desk.sent();
        assert_eq!(first.len(), 1, "{code}");
        if code == "model_unavailable" {
            assert_eq!(desk.says(MODEL), Some(format!("Model, {CHOOSE_MODEL}")));
        }
        // Send stays locked, by the button and by Return, until a choice is
        // made; what was read again meanwhile chooses nothing.
        desk.until_read();
        assert!(!desk.sends(), "{code}: Send for the refused choice");
        settle_gate(&mut desk.rig.rt);
        focus(&mut desk.rig.rt, &words_key(desk.id));
        crate::screen_tests::physical_return(&mut desk.rig.rt);
        desk.rig.settle();
        assert!(desk.sent().is_empty(), "{code}: sent as refused");
        for (field, words) in fixes {
            desk.choose(field, words);
        }
        settle(&mut desk.rig.rt, 2);
        assert!(!drawn_text(&desk.rig.rt, &says), "{code}: still said");
        desk.send();
        desk.rig.settle();
        let second = desk.sent();
        assert_eq!(second.len(), 1, "{code}: a changed choice goes");
        fresh(&first[0], &second[0]);
    }
}

#[test]
fn a_refused_persona_is_named_under_the_personas() {
    for (code, says) in [
        ("persona_not_installed", missing_words("Code", STUDIO)),
        (
            "session_delivery_unsupported",
            crate::rail::quick_form::unfit_words("Code", STUDIO),
        ),
    ] {
        let mut desk = written();
        desk.a.script.queue_refusal("session.open", code);
        desk.send();
        desk.until_says(&says);
        assert_eq!(desk.words_in(PERSONA_LINE), [says], "{code}");
        assert!(element(&desk.rig.rt, NOTICE).is_none(), "{code}: said once");
        desk.until_read();
        assert!(!desk.sends(), "{code}");
        let first = desk.sent().pop().expect("the refused message");
        desk.clicks(&persona_key(0));
        desk.send();
        desk.rig.settle();
        let second = desk.sent().pop().expect("a message with another persona");
        assert_eq!(second["persona"], CHAT, "{code}");
        fresh(&first, &second);
    }
}

#[test]
fn a_missing_persona_and_a_project_with_no_folder_send_nothing_until_changed() {
    let desk = unplaced();
    desk.a
        .script
        .always("session.personas", personas_of("read-not-installed"));
    let mut desk = desk.on_studio();
    // The first of the three isn't installed; it is picked all the same, so
    // the person sees which is gone, and nothing stands in for it.
    assert_eq!(
        desk.words_in(PERSONA_LINE),
        [missing_words("session-custom", STUDIO)]
    );
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    settle(&mut desk.rig.rt, 2);
    assert!(!desk.sends());
    assert_eq!(desk.box_words(), "Hello");
    desk.clicks(&persona_key(2));
    desk.until_sends();

    desk.choose(PROJECT, NO_ROOT);
    assert_eq!(desk.words_in(NOTICE), [no_folder_words(STUDIO)]);
    assert!(
        element(&desk.rig.rt, FOLDER).is_none(),
        "no folder to choose"
    );
    assert!(drawn_text(&desk.rig.rt, NO_FOLDER));
    assert!(!desk.sends());
    settle_gate(&mut desk.rig.rt);
    focus(&mut desk.rig.rt, &words_key(desk.id));
    crate::screen_tests::physical_return(&mut desk.rig.rt);
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "sent with no approved folder");
    assert_eq!(desk.box_words(), "Hello");

    desk.choose(PROJECT, TWO_ROOTS);
    assert!(element(&desk.rig.rt, NOTICE).is_none());
    desk.send();
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["folder"], FIRST_FOLDER);
    assert_eq!(sent[0]["persona"], CODE);
}

#[test]
fn a_session_made_after_the_person_left_the_form_takes_no_page() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    let answer = desk.a.hold_next("session.open");
    desk.send();
    settle(&mut desk.rig.rt, 2);
    assert!(drawn_text(&desk.rig.rt, SENDING));
    assert!(!desk.sends(), "a second press while the first is out");
    focus(&mut desk.rig.rt, &words_key(desk.id));
    press(&mut desk.rig.rt, Key::Escape);
    assert!(element(&desk.rig.rt, AREA).is_none());
    answer.send(()).unwrap();
    desk.rig
        .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    desk.rig.settle();
    assert_eq!(chat_shown(&desk.rig), None, "the chat took the page");
    assert!(element(&desk.rig.rt, AREA).is_none());
    assert!(
        forms::form(&desk.rig.rt.state, desk.id).is_none(),
        "a form whose message went is done"
    );
    assert_eq!(desk.sent().len(), 1);
}

#[test]
fn words_changed_while_the_message_was_out_are_kept_and_no_chat_opens() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    let answer = desk.a.hold_next("session.open");
    desk.send();
    desk.types(" again");
    answer.send(()).unwrap();
    desk.rig
        .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    desk.rig.settle();
    assert_eq!(chat_shown(&desk.rig), None);
    assert_eq!(shown(&desk.rig), Some(desk.id));
    assert_eq!(desk.box_words(), "Hello again");
    let first = desk.sent().pop().expect("the first message");
    desk.send();
    desk.rig.settle();
    let second = desk
        .sent()
        .pop()
        .expect("the newer words, sent on their own");
    assert_eq!(second["message"]["text"], "Hello again");
    fresh(&first, &second);
}

#[test]
fn no_clear_answer_locks_send_and_check_again_only_reads() {
    let mut desk = unanswered();
    assert!(!desk.sends());
    // A changed form can't go either, until it is known.
    desk.types("!");
    settle(&mut desk.rig.rt, 2);
    assert!(!desk.sends());
    press(&mut desk.rig.rt, Key::Backspace);
    assert_eq!(desk.box_words(), "Hello");

    // Return in the box checks again, as the button does; a list without
    // the session settles nothing.
    let lists = desk.a.script.lists();
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();
    focus(&mut desk.rig.rt, &words_key(desk.id));
    crate::screen_tests::physical_return(&mut desk.rig.rt);
    let a = desk.a.clone();
    desk.rig.until("the list answered", |rig| {
        a.script.lists() > lists && !rig.host().engine().check_running(shown(rig).unwrap())
    });
    desk.rig.settle();
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a check at the gate"
    );
    assert!(desk.sent().is_empty(), "a check wrote");
    assert!(matches!(
        forms::attempt(&desk.rig.rt.state, desk.id),
        Some(OpenState::Ambiguous)
    ));

    // Once the list has it, its chat opens.
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.a
        .script
        .set_rows(vec![row_of("open-folder", A, STUDIO, "qs_folder")]);
    desk.clicks(AGAIN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert!(desk.sent().is_empty());
}

#[test]
fn a_session_that_is_not_the_one_asked_for_opens_nothing_and_keeps_the_words() {
    let mut desk = unanswered();
    let mut row = made();
    row["folder"] = json!("/Projects/Elsewhere");
    desk.a.script.set_rows(vec![row.clone()]);
    desk.a.script.queue_page(page(&[row], None));
    desk.clicks(AGAIN);
    desk.until_says(MISMATCH);
    assert_eq!(chat_shown(&desk.rig), None);
    assert_eq!(desk.box_words(), "Hello");
    assert!(!desk.sends(), "the same message again");
    assert!(desk.sent().is_empty(), "a check wrote");
}

#[test]
fn a_session_deleted_before_its_chat_opened_leaves_the_words_and_says_so() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    let answer = desk.a.hold_next("session.open");
    desk.send();
    settle(&mut desk.rig.rt, 2);
    desk.a
        .notice(&json!({"version": 1, "deleted": ["qs_folder"]}));
    desk.rig.settle();
    answer.send(()).unwrap();
    desk.until_says("This session was deleted. Your message is still here to copy.");
    desk.rig.settle();
    assert_eq!(chat_shown(&desk.rig), None);
    assert_eq!(desk.box_words(), "Hello");
    assert!(!desk.sends());
    assert_eq!(desk.sent().len(), 1);
}

/// An answer that never came, one that is no receipt, a receipt for another
/// computer's session or for another request, and an error that can come after
/// the runner took the message: none says what became of the message, so nothing more is sent, whatever the person presses or
/// changes.
#[test]
fn an_answer_that_settles_nothing_locks_send_and_no_second_message_goes() {
    let cases: [Case; 8] = [
        ("spending check still pending", |desk| {
            desk.a.script.queue_refused("session.open", json!({
                "code":"session_open_unconfirmed", "message":"pending",
                "detail":{"send_awaits":{"reason":"spend_check","since_ms":123,"deadline_ms":987}}
            }));
        }),
        ("the computer's store failed", |desk| {
            (desk.a.script).queue_refusal("session.open", "session_store_unavailable");
        }),
        ("the runner didn't say", |desk| {
            (desk.a.script).queue_refusal("session.open", "session_open_unconfirmed");
        }),
        ("a code of tomorrow", |desk| {
            (desk.a.script).queue_refusal("session.open", "a_code_of_tomorrow");
        }),
        ("lost", |desk| {
            desk.a
                .script
                .queue_open("open-folder", A, STUDIO, "qs_folder");
            desk.a.lose_next("session.open");
        }),
        ("no receipt", |desk| {
            desk.a
                .script
                .queue_made("session.open", json!({"result": {}}));
        }),
        ("another computer's", |desk| {
            desk.a
                .script
                .queue_open("open-folder", B, STUDIO, "qs_folder");
        }),
        ("another request's", |desk| {
            desk.a.script.queue_open("open-chat", A, STUDIO, "qs_chat");
        }),
    ];
    for (case, answer) in cases {
        let mut desk = written();
        desk.next_ids(&["open-folder", "message-example"]);
        answer(&desk);
        desk.send();
        desk.until_says(&unanswered_words(STUDIO));
        assert_eq!(desk.sent().len(), 1, "{case}");
        assert!(!desk.sends(), "{case}: Send");
        settle_gate(&mut desk.rig.rt);
        crate::gate::take_authorized();
        for _ in 0..2 {
            focus(&mut desk.rig.rt, &words_key(desk.id));
            crate::screen_tests::physical_return(&mut desk.rig.rt);
            desk.rig.settle();
            desk.clicks(SEND);
            desk.types("!");
            desk.choose(FOLDER, FIRST_FOLDER);
            assert!(!desk.sends(), "{case}: Send for a changed form");
        }
        desk.rig.settle();
        assert!(desk.sent().is_empty(), "{case}: sent again");
        assert!(crate::gate::take_authorized().is_empty(), "{case}");
        assert_eq!(desk.box_words(), "Hello!!", "{case}: the words are kept");
        assert_eq!(
            forms::attempt(&desk.rig.rt.state, desk.id),
            Some(&OpenState::Ambiguous),
            "{case}"
        );
        assert_eq!(chat_shown(&desk.rig), None, "{case}");
        assert_eq!(shown(&desk.rig), Some(desk.id), "{case}");
    }
}

/// The runner had the message although its computer answered with an error of
/// its own. Check again finds the session by the ids the message went with, and
/// its chat opens: one message, one session.
#[test]
fn a_message_that_arrived_behind_an_error_is_found_by_its_first_ids() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    (desk.a.script).queue_refusal("session.open", "session_store_unavailable");
    desk.send();
    desk.until_says(&unanswered_words(STUDIO));
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["request_key"], "open-folder");
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.a.script.set_rows(vec![made()]);
    desk.clicks(AGAIN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert!(desk.sent().is_empty(), "sent again");
}

#[test]
fn a_receipt_with_other_details_opens_nothing_and_holds_the_same_message() {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_altered(Archive::QuickSessions, "open-folder", |reply| {
            let row = &mut reply["result"]["session"];
            *row = made();
            row["folder"] = json!(FIRST_FOLDER);
        });
    desk.send();
    desk.until_says(MISMATCH);
    let first = desk.sent().pop().expect("the message");
    desk.rig.settle();
    assert_eq!(desk.words_in(NOTICE), [MISMATCH]);
    assert!(element(&desk.rig.rt, AGAIN).is_none(), "nothing to check");
    assert_eq!(chat_shown(&desk.rig), None, "a chat opened");
    assert_eq!(shown(&desk.rig), Some(desk.id));
    assert!(desk.rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(desk.box_words(), "Hello");
    assert!(!desk.sends(), "the same message again");
    // The session it made is there, in the one Sessions list.
    assert_eq!(desk.rig.rows(1, A), ["qs_folder"]);

    // Another message may go. The same one, typed again, may not.
    desk.types("!");
    desk.until_sends();
    press(&mut desk.rig.rt, Key::Backspace);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(desk.words_in(NOTICE), [MISMATCH]);
    assert!(!desk.sends(), "the same message after a change undone");
    desk.types("!");
    desk.send();
    desk.rig.settle();
    let second = desk.sent().pop().expect("the changed message");
    assert_eq!(second["message"]["text"], "Hello!");
    fresh(&first, &second);
}

#[test]
fn a_persona_updated_before_the_session_started_is_said_once_in_its_chat() {
    let says = "Code changed from version 1.0.0 to 1.1.0 before this session started.";
    let mut row = made();
    row["persona_version"] = json!("1.1.0");
    let answer = row.clone();
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_altered(Archive::QuickSessions, "open-folder", move |reply| {
            reply["result"]["session"] = answer;
        });
    desk.a.script.set_rows(vec![row]);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.send();
    desk.until_says(says);
    let chat = chat_shown(&desk.rig).expect("the chat");
    let made_here = |rig: &Rig| {
        let visit = crate::source::quick_sessions::area::visit(&rig.rt.state, FIRST);
        visit.expect("a visit").made_here
    };
    assert!(made_here(&desk.rig));
    // Once the computer lists the session its chat is read, and the line
    // stays under its box.
    desk.a
        .notice(&json!({"version": 1, "changed": ["qs_folder"]}));
    until_drawn(&mut desk.rig, Runner::ModelRunner.reply());
    let lines = |rig: &Rig| {
        let said = |e: &ElementInfo| {
            !e.exiting
                && e.text
                    .as_ref()
                    .is_some_and(|text| text.replace(['\u{2066}', '\u{2069}'], "") == says)
        };
        rig.rt.elements().into_iter().filter(said).count()
    };
    assert_eq!(lines(&desk.rig), 1, "one line");

    // Back from a new form to this chat finds the line there.
    let form = open(&mut desk.rig);
    assert_eq!(lines(&desk.rig), 0, "in the form {form:?}");
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(chat_shown(&desk.rig), Some(chat.clone()));
    assert_eq!(lines(&desk.rig), 1, "after Back");

    // Chosen in the list later, the chat says nothing of it.
    desk.rig.rt.update(crate::rail::quick_area::back);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(chat_shown(&desk.rig), None);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    super::super::click_row(&mut desk.rig.rt, A, "qs_folder");
    assert_eq!(chat_shown(&desk.rig), Some(chat));
    until_drawn(&mut desk.rig, Runner::ModelRunner.reply());
    assert_eq!(lines(&desk.rig), 0, "in a later visit");
    assert!(!made_here(&desk.rig));
    assert_eq!(desk.sent().len(), 1);
}
