//! Check again, for a message that got no clear answer: what it reads and
//! of which computer, what each read settles, and how the form waits and is
//! come back to until then. None of it writes anything.

use alfonso_core::input::{KeyChoice, SendKey};
use alfonso_core::panes::quick_sessions::OpenState;

use super::super::chat::{Runner, queue_chat, shown as chat_shown};
use super::outcomes::{made, unanswered, written};
use super::*;
use crate::rail::quick_area::AREA;
use crate::rail::quick_form::{AGAIN, MISMATCH, SENDING, unanswered_words};
use crate::screen_tests::physical_return;
use crate::source::quick_sessions::forms::Keys;
use crate::source::quick_sessions::recorders::{Archive, opening_notice, page};

/// Whether Check again takes a press.
pub(super) fn takes_check(rt: &Runtime<App>) -> bool {
    element(rt, AGAIN).is_some_and(|again| again.focusable && !again.disabled)
}

/// Whether a check of window 1's form is running.
fn checking(rig: &Rig) -> bool {
    shown(rig).is_some_and(|id| rig.host().engine().check_running(id))
}

/// Return in the form's box, as the person's own keyboard sends it.
fn return_in_box(desk: &mut Desk) {
    focus(&mut desk.rig.rt, &words_key(desk.id));
    physical_return(&mut desk.rig.rt);
}

/// `desk`'s form still waits to know what became of its message: it says
/// so and keeps the words, Send is locked, no chat opened and nothing more
/// was sent.
#[track_caller]
pub(super) fn still_unanswered(desk: &Desk, case: &str) {
    assert_eq!(
        forms::attempt(&desk.rig.rt.state, desk.id),
        Some(&OpenState::Ambiguous),
        "{case}"
    );
    assert!(
        drawn_text(&desk.rig.rt, &unanswered_words(STUDIO)),
        "{case}: not said"
    );
    assert!(!desk.sends(), "{case}: Send");
    assert_eq!(desk.box_words(), "Hello", "{case}: the words");
    assert_eq!(chat_shown(&desk.rig), None, "{case}: a chat opened");
    assert!(desk.sent().is_empty(), "{case}: a check wrote");
}

/// The recorded session's list requests, as Check again makes them: for
/// the project the message named, from the first page through each `cursor`.
fn pages_from(cursors: &[&str]) -> Vec<Value> {
    let first = json!({"limit": 50, "project_id": "proj_two_roots"});
    let next = cursors.iter().map(|cursor| {
        let mut next = first.clone();
        next["cursor"] = json!(cursor);
        next
    });
    std::iter::once(first.clone()).chain(next).collect()
}

/// Another session of the same project.
fn another() -> Value {
    let mut row = made();
    row["id"] = json!("qs_other");
    row["session"] = json!("another-session");
    row["open_request_key"] = json!("another-request");
    row
}

/// A second session under the very key of the message.
fn twin() -> Value {
    let mut row = another();
    row["id"] = json!("qs_twin");
    row["open_request_key"] = made()["open_request_key"].clone();
    row
}

#[test]
fn check_again_opens_one_watch_then_reads_the_project_page_by_page_and_writes_nothing() {
    let mut desk = unanswered();
    // The rail shows Fonsos, so no list of Studio is held, and Studio is
    // paired again since the message went.
    press_switch(&mut desk.rig, FONSOS);
    let a = desk.a.clone();
    desk.rig
        .until("Studio's list let go", |_| a.open_watches() == 0);
    let again = Recorder::new();
    serve(&again.script);
    again.script.hold_silent(true);
    desk.rig.link("fa", Some(&again));
    desk.rig.ready_again(A, &again);
    desk.rig.until("Check again", |rig| takes_check(&rig.rt));
    desk.rig.settle();
    assert_eq!(again.script.watches(), 0, "a watch before the press");
    desk.a.take_captured();
    for (rows, next) in [
        (vec![another()], Some("page-2")),
        (vec![], Some("page-3")),
        (vec![made()], None),
    ] {
        again.script.queue_page(page(&rows, next));
    }
    again.script.set_rows(vec![made(), another()]);
    queue_chat(&again, Runner::ModelRunner, Archive::ChatV1);

    desk.clicks(AGAIN);
    desk.rig.until("the watch", |_| again.script.watches() == 1);
    desk.rig.settle();
    assert_eq!(
        again.script.lists(),
        0,
        "a list read before the watch's first notice"
    );
    // One check at a time, whichever way it is asked for.
    assert!(!takes_check(&desk.rig.rt), "a second press");
    assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)));
    physical_return(&mut desk.rig.rt);
    desk.rig.settle();
    assert_eq!(again.script.watches(), 1);

    again.notice(&opening_notice());
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    let asked: Vec<String> = again
        .script
        .sent()
        .into_iter()
        .filter(|line| !line.starts_with("session.personas"))
        .take(4)
        .collect();
    assert_eq!(asked[0], "session.watch {}");
    let pages: Vec<Value> = asked[1..]
        .iter()
        .map(|line| {
            serde_json::from_str(line.strip_prefix("session.list ").expect("a page")).unwrap()
        })
        .collect();
    assert_eq!(pages, pages_from(&["page-2", "page-3"]));
    desk.rig.settle();
    assert!(writes(&again).is_empty(), "a check wrote");
    assert!(
        desk.a.take_captured().is_empty(),
        "the link Studio had before was asked"
    );
    assert_eq!(
        chat_shown(&desk.rig).unwrap().session(),
        "quick-session-folder"
    );
    // The session is in the Sessions list, like any other.
    press_switch(&mut desk.rig, SESSIONS);
    desk.rig.until("the row", |rig| {
        rig.rows(1, A).contains(&"qs_folder".into())
    });
}

#[test]
fn check_again_asks_the_computer_the_message_went_to_over_the_watch_it_has() {
    let mut desk = unanswered();
    let b = desk.rig.pair("fb", B);
    serve(&b.script);
    desk.rig.ready_paired(B, &b);
    desk.choose(COMPUTER, WORKSHOP);
    desk.rig.settle();
    let says = unanswered_words(STUDIO);
    assert_eq!(
        desk.words_in(NOTICE).first(),
        Some(&says),
        "of the computer the form is on now"
    );
    let (watches, lists) = (desk.a.script.watches(), desk.a.script.lists());
    desk.a.script.set_rows(vec![made()]);
    b.take_captured();
    desk.clicks(AGAIN);
    desk.rig
        .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    desk.rig.settle();
    assert_eq!(desk.a.script.watches(), watches, "a second watch");
    assert_eq!(desk.a.script.list_params()[lists..], pages_from(&[]));
    let asked = asked_for_a_form(&b);
    assert!(asked.is_empty(), "Workshop was asked: {asked:?}");
    assert!(desk.sent().is_empty(), "a check wrote");
    // The form changed since, so it stays as it is and no chat opens.
    assert_eq!(chat_shown(&desk.rig), None);
    assert_eq!(shown(&desk.rig), Some(desk.id));
    assert_eq!(desk.box_words(), "Hello");
    assert!(!drawn_text(&desk.rig.rt, &says));
}

#[test]
fn a_match_on_an_early_page_settles_nothing_until_the_last_one_agrees() {
    let mut elsewhere = made();
    elsewhere["folder"] = json!(FIRST_FOLDER);
    for (case, first, last, listed) in [
        (
            "a second session of the message's",
            vec![made()],
            vec![twin()],
            &["qs_folder", "qs_twin"][..],
        ),
        (
            "one session, in another folder",
            vec![],
            vec![elsewhere],
            &["qs_folder"][..],
        ),
    ] {
        let mut desk = unanswered();
        let lists = desk.a.script.lists();
        desk.a.script.queue_page(page(&first, Some("page-2")));
        desk.a.script.queue_page(page(&last, None));
        let one = desk.a.hold_next("session.list");
        let two = desk.a.hold_next("session.list");
        desk.clicks(AGAIN);
        one.send(()).unwrap();
        let a = desk.a.clone();
        desk.rig
            .until("the last page", |_| a.script.lists() == lists + 2);
        desk.rig.settle();
        still_unanswered(&desk, case);
        assert!(!takes_check(&desk.rig.rt), "{case}: while it runs");

        two.send(()).unwrap();
        desk.until_says(MISMATCH);
        desk.rig.settle();
        assert_eq!(desk.words_in(NOTICE), [MISMATCH], "{case}");
        assert_eq!(chat_shown(&desk.rig), None, "{case}: a chat opened");
        assert_eq!(shown(&desk.rig), Some(desk.id), "{case}");
        assert_eq!(desk.box_words(), "Hello", "{case}");
        assert!(!desk.sends(), "{case}: the same message again");
        assert!(desk.sent().is_empty(), "{case}: a check wrote");
        assert_eq!(desk.rig.rows(1, A), listed, "{case}: deleted a session");
    }
}

/// Return checks again in the box and on the button, also where the person
/// set Return to start a new line. A list read to its end without the
/// session leaves everything as it was, to be checked again.
#[test]
fn a_list_without_the_session_keeps_the_message_and_return_checks_again() {
    let mut desk = unanswered();
    desk.a.script.set_rows(vec![another()]);
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();
    let mut lists = desk.a.script.lists();
    for (case, own_line) in [
        ("in the box", false),
        ("on the button", false),
        ("in the box, where Return starts a new line", true),
    ] {
        if own_line {
            desk.rig
                .rt
                .update(|s, _| s.pick_send_key(SendKey::Return, KeyChoice::NewLine));
        }
        if case == "on the button" {
            focus(&mut desk.rig.rt, AGAIN);
            physical_return(&mut desk.rig.rt);
        } else {
            return_in_box(&mut desk);
        }
        let a = desk.a.clone();
        desk.rig
            .until(case, |rig| a.script.lists() == lists + 1 && !checking(rig));
        lists += 1;
        desk.rig.settle();
        still_unanswered(&desk, case);
        assert!(takes_check(&desk.rig.rt), "{case}: Check again went");
        assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)), "{case}");
        assert_eq!(desk.a.script.lists(), lists, "{case}: read on its own");
    }
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a check at the gate"
    );
}

#[test]
fn a_check_cut_short_settles_nothing_and_can_be_made_again() {
    let cases: [Case; 4] = [
        ("a lost page", |desk| {
            desk.a.script.queue_page(page(&[made()], None));
            desk.a.lose_next("session.list");
        }),
        ("a row it can't read", |desk| {
            desk.a
                .script
                .queue_page(page(&[made(), json!({"id": "qs_broken"})], None));
        }),
        ("a page that leads to itself", |desk| {
            for rows in [vec![made()], vec![]] {
                desk.a.script.queue_page(page(&rows, Some("page-2")));
            }
        }),
        // A change that never reached the app may be the session itself.
        ("a missed notice", |desk| {
            desk.a.script.queue_page(page(&[made()], None));
        }),
    ];
    for (case, spoil) in cases {
        let mut desk = unanswered();
        spoil(&desk);
        let held = (case == "a missed notice").then(|| desk.a.hold_next("session.list"));
        let lists = desk.a.script.lists();
        desk.clicks(AGAIN);
        if let Some(held) = held {
            let a = desk.a.clone();
            desk.rig
                .until("the page asked for", |_| a.script.lists() > lists);
            desk.a.notice(&json!({"version": 7, "changed": []}));
            desk.rig.until("the check ended", |rig| !checking(rig));
            held.send(()).unwrap();
        }
        let a = desk.a.clone();
        desk.rig.until("the check ended", |rig| {
            a.script.lists() > lists && !checking(rig)
        });
        desk.rig.settle();
        still_unanswered(&desk, case);
        assert!(takes_check(&desk.rig.rt), "{case}: Check again went");

        desk.a.script.set_rows(vec![made()]);
        queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
        desk.clicks(AGAIN);
        desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
        assert!(desk.sent().is_empty(), "{case}: a check wrote");
    }
}

#[test]
fn check_again_takes_no_press_without_the_link_and_does_once_it_is_back() {
    let mut desk = unanswered();
    desk.a.script.queue_page(page(&[made()], None));
    let late = desk.a.hold_next("session.list");
    desk.clicks(AGAIN);
    assert!(checking(&desk.rig));
    let keys = |rig: &Rig| rig.rt.state.windows.first().quick_sessions.form_keys;
    assert_eq!(keys(&desk.rig), Keys::Checks, "while it runs");
    desk.rig.link("fa", None);
    desk.rig.until("the link gone", |rig| !checking(rig));
    let _ = late.send(());
    desk.rig.settle();
    still_unanswered(&desk, "with no link");
    assert!(!takes_check(&desk.rig.rt), "Check again with no link");
    assert_eq!(keys(&desk.rig), Keys::Locked, "a key that does nothing");
    let lists = desk.a.script.lists();
    return_in_box(&mut desk);
    desk.rig.settle();
    assert!(!checking(&desk.rig));
    assert_eq!(desk.a.script.lists(), lists);

    let again = Recorder::new();
    serve(&again.script);
    again.script.set_rows(vec![made()]);
    queue_chat(&again, Runner::ModelRunner, Archive::ChatV1);
    desk.rig.link("fa", Some(&again));
    desk.rig.ready_again(A, &again);
    desk.rig.until("Check again", |rig| takes_check(&rig.rt));
    desk.rig.settle();
    assert_eq!(keys(&desk.rig), Keys::Checks);
    still_unanswered(&desk, "with the link back");
    let filtered = |link: &Recorder| {
        let params = link.script.list_params();
        params
            .iter()
            .filter(|params| params.get("project_id").is_some())
            .count()
    };
    assert_eq!(filtered(&again), 0, "a check nobody pressed for");
    return_in_box(&mut desk);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert_eq!(filtered(&again), 1);
    assert!(writes(&again).is_empty(), "a check wrote");
    assert!(desk.sent().is_empty());
}

#[test]
fn a_session_found_by_a_check_takes_over_no_page_the_person_went_on_to() {
    for to_form in [false, true] {
        let case = if to_form { "a new form" } else { "the page" };
        let mut desk = unanswered();
        desk.a.script.set_rows(vec![made()]);
        let answer = desk.a.hold_next("session.list");
        desk.clicks(AGAIN);
        assert!(checking(&desk.rig), "{case}");
        let to = if to_form {
            let new = open(&mut desk.rig);
            press(&mut desk.rig.rt, Key::Text("Other words".into()));
            Some(new)
        } else {
            press(&mut desk.rig.rt, Key::Escape);
            None
        };
        answer.send(()).unwrap();
        desk.rig
            .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
        desk.rig.settle();
        assert_eq!(chat_shown(&desk.rig), None, "{case}: the chat took over");
        assert_eq!(shown(&desk.rig), to, "{case}");
        assert_eq!(element(&desk.rig.rt, AREA).is_some(), to_form, "{case}");
        assert!(
            forms::form(&desk.rig.rt.state, desk.id).is_none(),
            "{case}: a form whose message went is done"
        );
        if let Some(to) = to {
            let words = &forms::form(&desk.rig.rt.state, to).unwrap().words().text;
            assert_eq!(words, "Other words");
            press(&mut desk.rig.rt, Key::Escape);
            assert_eq!(shown(&desk.rig), None, "Back to the settled form");
        }
        assert!(desk.sent().is_empty(), "{case}: a check wrote");
    }
}

#[test]
fn a_session_found_already_deleted_opens_no_chat_and_leaves_the_words() {
    let mut desk = unanswered();
    desk.a
        .notice(&json!({"version": 1, "deleted": ["qs_folder"]}));
    desk.rig.settle();
    desk.a.script.queue_page(page(&[made()], None));
    desk.clicks(AGAIN);
    desk.until_says("This session was deleted. Your message is still here to copy.");
    desk.rig.settle();
    assert_eq!(chat_shown(&desk.rig), None);
    assert_eq!(shown(&desk.rig), Some(desk.id));
    assert_eq!(desk.box_words(), "Hello");
    assert!(!desk.sends());
    assert!(desk.rig.rows(1, A).is_empty(), "the row came back");
    assert!(desk.sent().is_empty(), "sent again");
}

/// A form whose message is still out, got no clear answer or made another
/// session is come back to from a new one, also after Back to the page,
/// with its words and what it said. The new form is blank and its own.
#[test]
fn an_unsettled_form_is_come_back_to_from_a_new_one_as_it_was() {
    for case in [SENDING, &unanswered_words(STUDIO), MISMATCH] {
        let (mut desk, _held) = match case {
            SENDING => {
                let mut desk = written();
                let held = desk.a.hold_next("session.open");
                desk.send();
                desk.until_says(SENDING);
                assert_eq!(desk.sent().len(), 1);
                (desk, Some(held))
            }
            MISMATCH => {
                let mut desk = unanswered();
                desk.a.script.queue_page(page(&[made(), twin()], None));
                desk.clicks(AGAIN);
                desk.until_says(MISMATCH);
                (desk, None)
            }
            _ => (unanswered(), None),
        };
        let as_it_was = |desk: &Desk, at: &str| {
            assert_eq!(shown(&desk.rig), Some(desk.id), "{case}: {at}");
            assert!(drawn_text(&desk.rig.rt, case), "{case}: not said {at}");
            assert_eq!(desk.box_words(), "Hello", "{case}: {at}");
            assert!(!desk.sends(), "{case}: Send {at}");
            assert_eq!(
                takes_check(&desk.rig.rt),
                case == unanswered_words(STUDIO),
                "{case}: Check again {at}"
            );
        };
        for list in [FONSOS, SESSIONS] {
            press_switch(&mut desk.rig, list);
            as_it_was(&desk, list);
        }
        for at in ["straight from it", "after Back to the page"] {
            let new = open(&mut desk.rig);
            assert_ne!(new, desk.id, "{case}: {at}");
            let form = forms::form(&desk.rig.rt.state, new).expect("a new form");
            assert_eq!(form.words().text, "", "{case}: words copied {at}");
            assert_eq!(forms::attempt(&desk.rig.rt.state, new), None);
            assert!(!drawn_text(&desk.rig.rt, case), "{case}: said {at}");
            press(&mut desk.rig.rt, Key::Escape);
            as_it_was(&desk, at);
            assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)), "{at}");
            press(&mut desk.rig.rt, Key::Escape);
            assert_eq!(shown(&desk.rig), None, "{case}: the page, {at}");
        }
        desk.rig.settle();
        assert!(desk.sent().is_empty(), "{case}: sent again");
    }
}

/// New opens a message that was written and never sent, with everything
/// picked for it. It used to open a blank form over it, by a rule this test
/// held: the draft was then kept where nothing led back to it, and still
/// counted as unfinished before a restart. The one written last comes first,
/// and once it went, the one before it.
#[test]
fn new_opens_the_last_message_written_and_never_sent() {
    let mut desk = unplaced();
    let first = desk.id;
    desk.types("Earlier");
    // From a form with words, New is another message.
    desk.id = open(&mut desk.rig);
    assert_ne!(desk.id, first);
    assert_eq!(desk.box_words(), "");
    let mut desk = desk.on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    let picks = desk.form().picks().clone();
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), Some(first), "Back to the form before");
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), None);

    assert_eq!(open(&mut desk.rig), desk.id);
    assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)));
    assert_eq!(desk.box_words(), "Hello");
    assert_eq!(*desk.form().picks(), picks);
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), None, "Back from it leaves the area");
    assert!(desk.sent().is_empty(), "nothing goes by coming back");

    open(&mut desk.rig);
    desk.next_ids(&["open-folder", "message-example"]);
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.send();
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert_eq!(open(&mut desk.rig), first);
    desk.id = first;
    assert_eq!(desk.box_words(), "Earlier");
}

/// A form with no words goes when its area closes: nothing opens it again, so
/// it would only be looked at by every pass until the window closed.
#[test]
fn a_blank_form_goes_with_its_area() {
    let mut desk = unplaced();
    let second = open(&mut desk.rig);
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), Some(desk.id));
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), None);
    for id in [desk.id, second] {
        assert!(forms::form(&desk.rig.rt.state, id).is_none());
        assert!(desk.rig.host().engine().open_draft(id).is_none());
    }
    let new = open(&mut desk.rig);
    assert!(new != desk.id && new != second, "an id used twice");
}

#[test]
fn a_row_listed_later_for_the_message_is_an_ordinary_one_and_takes_no_page() {
    let mut desk = unanswered();
    let new = open(&mut desk.rig);
    desk.a.script.set_rows(vec![made()]);
    desk.a
        .notice(&json!({"version": 1, "changed": ["qs_folder"]}));
    desk.rig
        .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    desk.rig.settle();
    assert_eq!(drawn(&desk.rig), [key_of(A, "qs_folder")]);
    assert_eq!(chat_shown(&desk.rig), None, "the chat took over");
    assert_eq!(shown(&desk.rig), Some(new));
    press(&mut desk.rig.rt, Key::Escape);
    desk.rig.settle();
    assert_eq!(shown(&desk.rig), Some(desk.id));
    still_unanswered(&desk, "the row listed");
    // Only the person's own press settles it.
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.clicks(AGAIN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert!(desk.sent().is_empty());
}
