//! What a sheet has to do with everything around it: the form it was opened
//! from, whose persona no save moves; other windows, whose saves reach a
//! draft only as another read; and the link it was reviewed on.

use alfonso_core::panes::quick_sessions::OpenState;

use super::super::super::chat::{self, Runner, queue_chat, until_accepted};
use super::super::outcomes::{made, unanswered};
use super::super::unresolved::second_window;
use super::*;
use crate::rail::quick_form::{AGAIN, unanswered_words};
use crate::source::quick_sessions::area::open_new;
use crate::source::quick_sessions::recorders::row_of;

/// A second window with a form of its own on Studio, whole and with Code
/// picked. Gives the window's key and the form.
pub(super) fn beside(desk: &mut Desk) -> (String, OpenDraftId) {
    let other = second_window(&mut desk.rig);
    let id = desk
        .rig
        .rt
        .with_window(&other, |rt| {
            let mut id = None;
            rt.update(|s, tx| id = open_new(s, tx.window_key()));
            id.expect("the second window's form")
        })
        .expect("the second window");
    desk.rig
        .rt
        .update(move |s, _| forms::pick_computer(s, id, &key(A)));
    desk.rig.until("the second form's lists", |rig| {
        let s = &rig.rt.state;
        forms::form(s, id).is_some_and(|form| form.picks().model.is_some())
            && forms::slots(s, id).is_some_and(|(_, now)| now)
    });
    desk.rig.settle();
    desk.rig.rt.update(move |s, _| {
        forms::pick_project(s, id, "proj_two_roots");
        forms::pick_persona(s, id, CODE);
        forms::words_mut(s, id).unwrap().insert("Other words");
        forms::edited(s, id);
    });
    (other, id)
}

/// Whether form `id`'s Send may be pressed.
pub(super) fn may_send(desk: &Desk, id: OpenDraftId) -> bool {
    forms::form(&desk.rig.rt.state, id).is_some_and(|form| form.review().is_some())
}

/// Saves `three` from a sheet over form `id` in the window keyed `other`.
pub(super) fn saved_elsewhere(
    rig: &mut Rig,
    other: &str,
    id: OpenDraftId,
    three: [&'static str; 3],
) {
    let went = rig.rt.with_window(other, |rt| {
        let mut went = false;
        rt.update(|s, tx| {
            let window = s.windows.id_of(tx.window_key());
            saves::open(s, id, tx);
            for (at, selector) in three.into_iter().enumerate() {
                assert!(saves::choose(s, window, at, selector));
            }
            let settled = alfonso_core::gate::Gate::settled(crate::gate::now(s));
            *s.windows.get_mut(window).gate = settled;
            let review = sheet_in(s, window).expect("a sheet").review();
            went = saves::press(s, review.expect("a review"), tx);
        });
        went
    });
    assert_eq!(went, Some(true), "the other window saves");
}

/// Waits until Studio's three are `three`, read or received on its link.
#[track_caller]
fn until_three(desk: &mut Desk, three: [&'static str; 3]) {
    let id = desk.id;
    desk.rig.until("the new three", |rig| {
        forms::slots(&rig.rt.state, id).is_some_and(|(slots, now)| {
            now && slots.each_ref().map(|slot| slot.slot.persona.as_str()) == three
        })
    });
}

/// The persona picked is an exact selector. A save from this window and one
/// from another put it in another place among the three, and it is still what
/// the message goes out with.
#[test]
fn no_save_from_any_window_moves_the_persona_a_message_goes_out_with() {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    let (other, second) = beside(&mut desk);
    // Code goes from the second place to the third, then to the first.
    desk.with_recorded_three();
    accepts(&desk.a.script, RECORDED);
    desk.saves();
    desk.until_closed();
    until_three(&mut desk, RECORDED);
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));
    accepts(&desk.a.script, [CODE, FORK, CHAT]);
    saved_elsewhere(&mut desk.rig, &other, second, [CODE, FORK, CHAT]);
    until_three(&mut desk, [CODE, FORK, CHAT]);
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));

    desk.a.take_captured();
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    desk.send();
    desk.rig.until("its chat", |rig| chat_shown(rig).is_some());
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["persona"], CODE);
    // The other window's own form keeps the same one.
    let picks = forms::form(&desk.rig.rt.state, second).unwrap().picks();
    assert_eq!(picks.persona.as_deref(), Some(CODE));
}

/// A save that takes the picked persona away leaves the pick as it is and
/// locks Send, with nothing in its place, until the person picks one.
#[test]
fn a_persona_saved_away_locks_send_until_another_is_picked() {
    for own in [true, false] {
        let case = if own { "its own save" } else { "another's" };
        let mut desk = unplaced().on_studio().with_recorded_choices();
        desk.clicks(&persona_key(2));
        desk.types("Hello");
        desk.until_sends();
        let three = [CHAT, CODE, CUSTOM];
        if own {
            desk.change_personas();
            desk.puts(2, CUSTOM);
            accepts(&desk.a.script, three);
            desk.saves();
            desk.until_closed();
        } else {
            let (other, second) = beside(&mut desk);
            accepts(&desk.a.script, three);
            saved_elsewhere(&mut desk.rig, &other, second, three);
        }
        until_three(&mut desk, three);
        desk.until_says(&missing_words("Code and web", STUDIO));
        assert_eq!(desk.form().picks().persona.as_deref(), Some(WEB), "{case}");
        assert!(!desk.sends(), "{case}");
        desk.a.take_captured();
        focus(&mut desk.rig.rt, &words_key(desk.id));
        settle_gate(&mut desk.rig.rt);
        press(&mut desk.rig.rt, Key::Enter);
        desk.rig.settle();
        assert!(desk.sent().is_empty(), "{case}: Return sent it");

        focus(&mut desk.rig.rt, &persona_key(2));
        press(&mut desk.rig.rt, Key::Enter);
        assert_eq!(
            desk.form().picks().persona.as_deref(),
            Some(CUSTOM),
            "{case}"
        );
        assert!(!drawn_text(
            &desk.rig.rt,
            &missing_words("Code and web", STUDIO)
        ));
        desk.send();
        desk.rig.settle();
        let sent = desk.sent();
        assert_eq!(sent.len(), 1, "{case}");
        assert_eq!(sent[0]["persona"], CUSTOM, "{case}");
    }
}

/// Another read of the personas while the sheet is open starts the draft
/// again on it: what the person chose is put back by its exact selector,
/// the rest shows what Studio has now, and a press for the draft before
/// sends nothing.
#[test]
fn what_was_chosen_is_carried_to_a_later_read_by_its_selector() {
    let mut desk = unplaced().on_studio();
    let id = desk.id;
    let read = |desk: &mut Desk, body: Value| {
        desk.a.script.always("session.personas", body);
        let reads = desk.a.script.persona_reads();
        desk.rig.rt.update(move |s, _| forms::read_again(s, id));
        desk.rig.until("another read", |rig| {
            desk.a.script.persona_reads() > reads
                && forms::slots(&rig.rt.state, id).is_some_and(|(_, now)| now)
        });
        desk.rig.settle();
    };
    desk.change_personas();
    desk.puts(2, CUSTOM);
    let old = sheet(&desk.rig).unwrap().review().expect("a review");
    read(&mut desk, read_of([CODE, FORK, CHAT]));
    assert_eq!(
        names(&desk.rig),
        ["Code", "Forked code helper", "My code helper"]
    );
    assert!(desk.words_in(&row_key(2)).contains(&replaces_words("Chat")));
    desk.a.take_captured();
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();
    desk.rig.rt.update(move |s, tx| {
        assert!(!saves::press(s, old, tx), "a press for the draft before");
    });
    assert!(crate::gate::take_attempted().is_empty());

    // One Studio no longer lists isn't put back, and nothing stands in.
    let mut without = read_of([CODE, FORK, CHAT]);
    without["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .retain(|candidate| candidate["persona"] != CUSTOM);
    read(&mut desk, without);
    assert_eq!(names(&desk.rig)[2], "My code helper");
    assert_eq!(
        desk.words_in(&about_key(2)),
        [problem_words(Problem::Missing, STUDIO)]
    );
    assert!(!takes(&desk.rig.rt, SAVE));
    // It is, once Studio lists it again.
    read(&mut desk, read_of([CODE, FORK, CHAT]));
    assert!(takes(&desk.rig.rt, SAVE));

    // Two windows can choose one persona: this draft then has it twice.
    read(&mut desk, read_of(RECORDED));
    assert_eq!(names(&desk.rig)[0], names(&desk.rig)[2]);
    assert!(drawn_text(&desk.rig.rt, SAME));
    assert!(!takes(&desk.rig.rt, SAVE));
    read(&mut desk, read_of([CODE, FORK, CHAT]));
    assert!(wrote(&desk.a).is_empty(), "a read stored something");

    accepts(&desk.a.script, [CODE, FORK, CUSTOM]);
    desk.saves();
    desk.until_closed();
    assert_eq!(wrote(&desk.a), [stores([CODE, FORK, CUSTOM])]);
}

/// Studio takes one save at a time: while another window's is out, this
/// sheet says so and its Save waits, with its draft kept.
#[test]
fn another_windows_save_holds_this_one_back() {
    let mut desk = unplaced().on_studio();
    let (other, second) = beside(&mut desk);
    desk.change_personas();
    desk.puts(2, CUSTOM);
    assert!(takes(&desk.rig.rt, SAVE));
    desk.a.take_captured();
    let held = desk.a.hold_next("session.set_personas");
    desk.a
        .script
        .queue_reply(Archive::Personas, "set-wrong-count");
    saved_elsewhere(&mut desk.rig, &other, second, [FORK, CODE, WEB]);
    desk.until_says("Another window is changing the personas on Studio.");
    assert!(!takes(&desk.rig.rt, SAVE));
    held.send(()).unwrap();
    desk.rig.until("Save again", |rig| takes(&rig.rt, SAVE));
    assert!(
        element(&desk.rig.rt, LINE).is_none(),
        "it says nothing here"
    );
    assert_eq!(names(&desk.rig), ["Chat", "Code", "My code helper"]);
    assert_eq!(wrote(&desk.a), [stores([FORK, CODE, WEB])]);
}

/// The link is replaced while the save is out: whether it arrived can't be
/// told, nothing goes over either link after that, and the late answer
/// settles nothing. The new link's own read shows what Studio has.
#[test]
fn a_save_out_as_the_link_changes_is_never_sent_again() {
    let mut desk = unplaced().on_studio();
    desk.types("Hello");
    desk.with_recorded_three();
    desk.a.take_captured();
    let held = desk.a.hold_next("session.set_personas");
    desk.a.script.queue_reply(Archive::Personas, "set-accepted");
    desk.saves();
    assert!(sheet(&desk.rig).unwrap().saving());
    let again = Recorder::new();
    serve(&again.script);
    again
        .script
        .always("session.personas", read_of([CODE, FORK, CHAT]));
    desk.rig.link("fa", Some(&again));
    desk.until_says("Studio can\u{2019}t be reached.");
    assert!(!sheet(&desk.rig).unwrap().saving(), "it still says Saving…");
    desk.rig.ready_again(A, &again);
    let says = "Studio didn\u{2019}t confirm the change. These are its three personas now.";
    desk.until_says(says);
    assert_eq!(
        names(&desk.rig),
        ["Code", "Forked code helper", "Chat"],
        "not the draft that may have been saved"
    );
    let _ = held.send(());
    desk.rig.settle();
    assert!(drawn_text(&desk.rig.rt, says));
    assert!(!takes(&desk.rig.rt, SAVE));
    assert_eq!(wrote(&desk.a), [stores(RECORDED)]);
    assert!(wrote(&again).is_empty(), "sent again on the new link");
}

/// A press made for a review on a link since replaced, or in a window a
/// script drives, stores nothing.
#[test]
fn a_press_on_a_replaced_link_or_in_a_look_only_window_stores_nothing() {
    let mut desk = unplaced().on_studio();
    desk.with_recorded_three();
    desk.a.take_captured();
    let old = sheet(&desk.rig).unwrap().review().expect("a review");
    let again = Recorder::new();
    serve(&again.script);
    desk.rig.link("fa", Some(&again));
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();
    desk.rig.rt.update(move |s, tx| {
        assert!(!saves::press(s, old, tx), "a press on the old link");
    });
    assert!(crate::gate::take_attempted().is_empty());
    desk.until_says("Studio can\u{2019}t be reached.");
    desk.rig.ready_again(A, &again);
    // The draft is carried to the new link's read, under a new review.
    desk.rig.until("Save again", |rig| takes(&rig.rt, SAVE));
    assert_eq!(names(&desk.rig), RECORDED_NAMES);
    assert_ne!(sheet(&desk.rig).unwrap().review(), Some(old));

    settle_gate(&mut desk.rig.rt);
    desk.rig
        .rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    desk.clicks(SAVE);
    desk.rig.settle();
    assert!(!sheet(&desk.rig).unwrap().saving());
    assert!(wrote(&desk.a).is_empty() && wrote(&again).is_empty());
}

/// A form whose message has no clear answer keeps what it was sent with
/// through a save that takes its persona away, and its own check still
/// finds its session.
#[test]
fn a_form_waiting_for_its_answer_is_not_touched_by_a_save() {
    let mut desk = unanswered();
    let picks = desk.form().picks().clone();
    assert_eq!(picks.persona.as_deref(), Some(CODE));
    desk.change_personas();
    desk.puts(1, CUSTOM);
    accepts(&desk.a.script, [CHAT, CUSTOM, WEB]);
    desk.a.take_captured();
    desk.saves();
    desk.until_closed();
    desk.rig.settle();
    assert_eq!(wrote(&desk.a), [stores([CHAT, CUSTOM, WEB])]);
    assert_eq!(desk.form().picks(), &picks);
    assert_eq!(desk.box_words(), "Hello");
    assert_eq!(
        forms::attempt(&desk.rig.rt.state, desk.id),
        Some(&OpenState::Ambiguous)
    );
    assert!(drawn_text(&desk.rig.rt, &unanswered_words(STUDIO)));
    desk.a.script.set_rows(vec![made()]);
    desk.clicks(AGAIN);
    desk.rig.until("its chat", |rig| chat_shown(rig).is_some());
    assert!(wrote(&desk.a).is_empty());
}

/// The session a message made opens its chat in the form's place, also with
/// the sheet open over it. The sheet goes with the form, and the chat has
/// the keyboard.
#[test]
fn the_sheet_goes_with_the_form_it_was_opened_from() {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    let held = desk.a.hold_next("session.open");
    desk.send();
    desk.change_personas();
    desk.puts(2, CUSTOM);
    held.send(()).unwrap();
    desk.rig.until("its chat", |rig| chat_shown(rig).is_some());
    desk.until_closed();
    let chat = desk.rig.rt.state.windows.first();
    assert!(chat.quick_visit.is_some());
    let pane = crate::holder::pane_key(chat::pane(&desk.rig.rt));
    let keyboard = desk
        .rig
        .rt
        .elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .expect("something has the keyboard");
    assert!(keyboard.path.contains(&pane), "{}", keyboard.path);
    assert_eq!(desk.sent().len(), 1);
}

/// A chat already open keeps the persona it started with: while a save left
/// Studio's personas to be read again, and even while they can't be, its
/// next message goes.
#[test]
fn an_unconfirmed_save_never_locks_a_chat_already_open() {
    let mut desk = unplaced().on_studio();
    let (other, second) = beside(&mut desk);
    desk.a.script.set_rows(vec![row_of(
        Runner::ModelRunner.receipt(),
        A,
        STUDIO,
        "qs_a",
    )]);
    desk.a.notice(&json!({"version": 1, "changed": ["qs_a"]}));
    desk.rig.until("the row", |rig| rig.rows(1, A) == ["qs_a"]);
    desk.rig.frames(3);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut desk.rig.rt, A, "qs_a");
    let chat = chat_shown(&desk.rig).expect("the row's chat shows");
    chat::until_followed(&mut desk.rig, &chat);

    // The other window's save has no answer, and the read after it doesn't
    // come.
    let read = desk.a.hold_next("session.personas");
    desk.a.lose_next("session.set_personas");
    accepts(&desk.a.script, [FORK, CODE, WEB]);
    saved_elsewhere(&mut desk.rig, &other, second, [FORK, CODE, WEB]);
    desk.rig.until("nothing confirmed", |rig| {
        forms::slots(&rig.rt.state, second).is_some_and(|(_, now)| !now)
    });
    assert!(!may_send(&desk, second), "a new session can start");

    desk.a.take_captured();
    // The recorded receipt is for a message of this id.
    desk.rig.rt.update(|s, _| {
        let ids = &mut s.data.quick_sessions.chats.next_ids;
        ids.push_back("quick-second".into());
    });
    let recorded = desk
        .a
        .script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    chat::type_words(&mut desk.rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut desk.rig.rt);
    desk.clicks(crate::source::quick_sessions::chats::send::SEND);
    until_accepted(&mut desk.rig, &chat, "the message accepted");
    let sent = wrote(&desk.a);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, recorded["method"]);
    assert!(element(&desk.rig.rt, "attach").is_some(), "files too");
    drop(read);
}
