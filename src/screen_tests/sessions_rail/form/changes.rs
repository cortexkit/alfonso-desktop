//! What happens to a form when what it chose from, its computer's link or
//! its answers change under it.

use super::super::chat::shown as chat_shown;
use super::*;
use crate::rail::quick_form::{AGAIN, CHOOSE_FOLDER, CHOOSE_MODEL, model_words};
use crate::source::quick_sessions::forms::send;

/// A form on Studio with the recorded choices made and "Hello" typed.
fn written() -> Desk {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    desk
}

/// Reads the form's lists again, as coming back to it does.
fn read_again(desk: &mut Desk) {
    let id = desk.id;
    desk.rig.rt.update(move |s, _| forms::read_again(s, id));
}

#[test]
fn a_model_no_longer_offered_voids_the_press_and_is_picked_anew() {
    let mut desk = written();
    let id = desk.id;
    let old = desk.form().review().expect("a review");
    desk.a
        .script
        .always(MODELS, models_reply(&[("example", "example-other", false)]));
    read_again(&mut desk);
    desk.until_says(&model_words(STUDIO));
    assert_eq!(desk.says(MODEL), Some(format!("Model, {CHOOSE_MODEL}")));
    assert_eq!(desk.box_words(), "Hello");
    assert!(!desk.sends());
    // The press drawn before the read authorises nothing any more.
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_authorized();
    desk.rig.rt.update(move |s, tx| {
        assert!(!send::press(s, id, old, SEND, tx));
    });
    focus(&mut desk.rig.rt, &words_key(id));
    crate::screen_tests::physical_return(&mut desk.rig.rt);
    desk.rig.settle();
    assert!(crate::gate::take_authorized().is_empty());
    assert!(desk.sent().is_empty(), "sent with a model not offered");

    desk.choose(MODEL, "Example Other");
    assert!(!drawn_text(&desk.rig.rt, &model_words(STUDIO)));
    desk.send();
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["model"]["model"], "example-other");
}

#[test]
fn a_folder_no_longer_approved_is_taken_back_and_nothing_stands_in_for_it() {
    let mut desk = written();
    desk.a.script.always(
        PROJECTS,
        projects_reply(&[(
            "proj_two_roots",
            "Two folders",
            Some("CortexKit"),
            &[(FIRST_FOLDER, true), (SECOND_FOLDER, false)],
        )]),
    );
    read_again(&mut desk);
    desk.until_says(
        "This folder isn\u{2019}t approved for the project on Studio. Choose another folder.",
    );
    assert_eq!(desk.says(FOLDER), Some(format!("Folder, {CHOOSE_FOLDER}")));
    assert!(!desk.sends());
    desk.choose(FOLDER, FIRST_FOLDER);
    desk.send();
    desk.rig.settle();
    assert_eq!(desk.sent()[0]["folder"], FIRST_FOLDER);
}

#[test]
fn lists_that_cannot_be_read_say_so_and_check_again_reads_them() {
    for (list, says) in [
        (PROJECTS, "Couldn\u{2019}t read the projects on Studio."),
        (MODELS, "Couldn\u{2019}t read the models on Studio."),
    ] {
        let mut desk = written();
        desk.a.script.never(list);
        read_again(&mut desk);
        desk.until_says(says);
        assert!(!desk.sends(), "{list}");
        serve(&desk.a.script);
        desk.clicks(AGAIN);
        desk.until_sends();
        assert!(!drawn_text(&desk.rig.rt, says), "{list}");
        // The choices made before stand: the list still has them.
        assert_eq!(desk.form().picks().folder.as_deref(), Some(SECOND_FOLDER));
        assert!(desk.sent().is_empty(), "{list}: a check wrote");
    }
}

#[test]
fn a_new_link_voids_the_press_and_only_a_press_made_on_it_sends() {
    let mut desk = written();
    let id = desk.id;
    let old = desk.form().review().expect("a review");
    // Studio is paired again: its first link carries nothing more.
    let again = Recorder::new();
    serve(&again.script);
    desk.rig.link("fa", Some(&again));
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_authorized();
    desk.rig.rt.update(move |s, tx| {
        assert!(
            !send::press(s, id, old, SEND, tx),
            "a press on the old link"
        );
    });
    desk.until_says("Studio can\u{2019}t be reached.");
    assert!(!desk.sends());
    assert_eq!(desk.box_words(), "Hello");
    assert_eq!(desk.form().picks().folder.as_deref(), Some(SECOND_FOLDER));
    desk.rig.ready_again(A, &again);
    desk.until_sends();
    assert!(crate::gate::take_authorized().is_empty());
    assert!(desk.sent().is_empty(), "written on the old link");
    assert!(opens(&again).is_empty(), "written with no new press");
    desk.send();
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "written on the old link");
    assert_eq!(opens(&again).len(), 1);
}

#[test]
fn a_link_changed_while_the_message_is_out_leaves_it_possibly_received() {
    let mut desk = written();
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    let answer = desk.a.hold_next("session.open");
    desk.send();
    // The form starts showing Sending before the old link has the request.
    // Replace that link while only its reply is still outstanding.
    desk.rig.until("the first link received session.open", |_| {
        desk.a.received_change("session.open")
    });
    assert!(forms::sending(&desk.rig.rt.state, desk.id));
    let again = Recorder::new();
    serve(&again.script);
    desk.rig.link("fa", Some(&again));
    desk.rig.ready_again(A, &again);
    desk.until_says("Studio didn\u{2019}t answer. Check whether the session opened.");
    assert!(!forms::sending(&desk.rig.rt.state, desk.id));
    // The late answer, over the old link, settles nothing.
    let _ = answer.send(());
    desk.rig.settle();
    assert_eq!(chat_shown(&desk.rig), None);
    assert!(!desk.sends());
    assert_eq!(desk.sent().len(), 1, "one request on the old link");
    assert!(opens(&again).is_empty(), "a request on the new one");
    assert_eq!(desk.box_words(), "Hello");
}

#[test]
fn a_form_in_one_window_is_apart_from_one_in_another_and_goes_with_its_window() {
    let mut desk = written();
    desk.rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let id = s.windows.id(Some("w2")).unwrap();
        let window = s.windows.get_mut(id);
        window.on_screen = true;
        window.quick_sessions.sessions = true;
    });
    let mut other = None;
    desk.rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        other = crate::source::quick_sessions::area::open_new(s, w2);
    });
    let other = other.expect("w2's form");
    desk.rig.rt.update(move |s, _| {
        forms::pick_computer(s, other, &key(A));
        forms::words_mut(s, other).unwrap().insert("Other words");
        forms::edited(s, other);
    });
    desk.rig.settle();
    assert_eq!(desk.box_words(), "Hello");
    let form = |rig: &Rig, id| forms::form(&rig.rt.state, id).map(|form| form.words().text.clone());
    assert_eq!(form(&desk.rig, other).as_deref(), Some("Other words"));
    desk.rig
        .rt
        .update(|s, _| crate::placement::forget_window(s, Some("w2")));
    desk.rig.settle();
    assert_eq!(form(&desk.rig, other), None);
    assert!(desk.rig.host().engine().open_draft(other).is_none());
    assert_eq!(desk.box_words(), "Hello");
    desk.until_sends();
}

#[test]
fn a_steady_form_reads_and_reviews_nothing_again() {
    let mut desk = written();
    desk.rig.settle();
    desk.a.take_captured();
    let review = desk.form().review();
    let personas = desk.a.script.persona_reads();
    desk.rig.settle();
    assert_eq!(
        desk.form().review(),
        review,
        "a review made of the same form"
    );
    assert_eq!(desk.a.script.persona_reads(), personas);
    let asked = asked_for_a_form(&desk.a);
    assert!(asked.is_empty(), "a steady form asked for more: {asked:?}");
    assert!(
        !desk.rig.poll_once(),
        "a steady form asked to be drawn again"
    );
    assert_eq!(HERE.len(), A.len());
}
