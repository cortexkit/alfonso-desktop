//! A form whose Send was pressed and led to no chat: how its window keeps it
//! while the person goes elsewhere, how they come back to it, and what ends
//! it. Nothing here is sent, copied or opened on its own.

use alfonso_core::panes::quick_sessions::OpenState;
use alfonso_core::placement::WindowRecord;
use rune::clipboard::MemoryClipboard;

use super::super::chat::{Runner, queue_chat, shown as chat_shown};
use super::super::click_row;
use super::checks::{still_unanswered, takes_check};
use super::outcomes::{made, unanswered, written};
use super::sends::fresh;
use super::*;
use crate::rail::quick_area::{AREA, FORM, hints};
use crate::rail::quick_form::{
    AGAIN, CHANGE, CHECK_AGAIN, MISMATCH, SENDING, missing_words, model_words, unanswered_words,
};
use crate::source::quick_sessions::area::open_new;
use crate::source::quick_sessions::forms::send;
use crate::source::quick_sessions::recorders::Archive;
use crate::state::InWindow;

/// Back from the form to the page under it, by Escape. It asks nothing.
#[track_caller]
fn back_to_page(desk: &mut Desk) {
    press(&mut desk.rig.rt, Key::Escape);
    on_page(desk, "after Back");
}

/// Window 1 shows its page: no form, no chat and no dialog.
#[track_caller]
fn on_page(desk: &Desk, at: &str) {
    assert_eq!(shown(&desk.rig), None, "{at}: a form");
    assert_eq!(chat_shown(&desk.rig), None, "{at}: a chat");
    assert!(element(&desk.rig.rt, AREA).is_none(), "{at}: the area");
    let window = desk.rig.rt.state.windows.first();
    assert!(window.dialog.is_none(), "{at}: a dialog");
}

/// Opens a new form and goes Back from it: to a form left behind, or else to
/// the page.
fn new_and_back(desk: &mut Desk) -> Option<OpenDraftId> {
    another_and_back(desk, "")
}

/// Presses New, which shows another form than `desk`'s, saying `words`, and
/// goes Back from it.
#[track_caller]
fn another_and_back(desk: &mut Desk, words: &str) -> Option<OpenDraftId> {
    let new = open(&mut desk.rig);
    assert_ne!(new, desk.id, "a form used twice");
    let form = forms::form(&desk.rig.rt.state, new).expect("a new form");
    assert_eq!(form.words().text, words, "words copied into a new form");
    press(&mut desk.rig.rt, Key::Escape);
    desk.rig.settle();
    shown(&desk.rig)
}

/// The words core holds for `desk`'s form, while its draft is open.
fn draft_words(desk: &Desk) -> Option<String> {
    let draft = desk.rig.host().engine().open_draft(desk.id)?;
    Some(draft.text().to_owned())
}

/// `desk`'s window shows its form again, still waiting to know what became
/// of its message, with Check again there to press.
#[track_caller]
fn waits(desk: &Desk, at: &str) {
    assert_eq!(shown(&desk.rig), Some(desk.id), "{at}: another form");
    still_unanswered(desk, at);
    assert!(takes_check(&desk.rig.rt), "{at}: no Check again");
    assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)), "{at}");
    let window = InWindow::new(&desk.rig.rt.state, desk.rig.rt.state.windows.first_id());
    assert_eq!(
        hints(&window),
        Some(vec![("Return".to_owned(), CHECK_AGAIN)]),
        "{at}: the status bar's keys"
    );
}

/// The keys of the form's parts that take the keyboard, in reading order.
fn controls(rt: &Runtime<App>) -> Vec<String> {
    let [x, y, w, h] = rect_of(rt, FORM).expect("the form");
    let mut parts: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable && !e.disabled)
        .filter(|e| {
            let (left, top) = (e.rect[0], e.rect[1]);
            left >= x && left < x + w && top >= y && top < y + h
        })
        .collect();
    parts.sort_by(|a, b| {
        let at = |e: &ElementInfo| (e.rect[1], e.rect[0]);
        at(a).partial_cmp(&at(b)).unwrap()
    });
    parts
        .into_iter()
        .map(|e| {
            let part = e
                .path
                .split('/')
                .rev()
                .find(|part| part.starts_with("quick-form-"));
            part.unwrap_or(&e.path).to_owned()
        })
        .collect()
}

/// What window 1 would save of itself now.
fn saved(desk: &Desk) -> WindowRecord {
    crate::windows::showing(desk.rig.rt.state.windows.first()).record(None)
}

/// A key held with the one that makes it the system's own command: Command
/// on a Mac, Control elsewhere.
fn command(rt: &mut Runtime<App>, key: char) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

fn copied(clipboard: &MemoryClipboard) -> String {
    clipboard
        .content()
        .expect("something copied")
        .text()
        .to_owned()
}

/// The whole way of a message that got no answer: Back and a list switch
/// keep it, a new form is another one, the person copies its words by hand,
/// its session is listed like any other, and only its own Check again ends
/// it.
#[test]
fn an_unanswered_form_is_kept_as_it_is_until_its_own_check_settles_it() {
    let mut desk = unanswered();
    let clipboard = rune::clipboard::memory();
    desk.rig.rt.use_clipboard(&clipboard);
    clipboard.set_text("copied before");
    let record = saved(&desk);
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();

    // Nothing offers to throw the message away.
    waits(&desk, "with no answer");
    let box_key = words_key(desk.id);
    let personas = [0, 1, 2].map(persona_key);
    let mut offered = vec![COMPUTER, PROJECT, FOLDER, RUNNER, MODEL];
    offered.extend(personas.iter().map(String::as_str));
    // Change personas… changes which personas its computer offers, not the
    // message.
    offered.extend([CHANGE, AGAIN, box_key.as_str()]);
    assert_eq!(controls(&desk.rig.rt), offered);

    for list in [FONSOS, SESSIONS] {
        press_switch(&mut desk.rig, list);
        assert_eq!(shown(&desk.rig), Some(desk.id), "{list}");
        still_unanswered(&desk, list);
    }
    back_to_page(&mut desk);
    for list in [FONSOS, SESSIONS] {
        press_switch(&mut desk.rig, list);
        desk.rig.settle();
        on_page(&desk, list);
        assert_eq!(draft_words(&desk).as_deref(), Some("Hello"), "{list}");
    }

    // A new form is blank and has a draft of its own.
    let new = open(&mut desk.rig);
    assert_ne!(new, desk.id);
    let blank = forms::form(&desk.rig.rt.state, new).expect("a new form");
    assert_eq!(blank.words().text, "", "words copied into a new form");
    let picks = blank.picks();
    assert_eq!((&picks.project, &picks.folder), (&None, &None));
    assert_eq!(forms::attempt(&desk.rig.rt.state, new), None);
    assert!(!drawn_text(&desk.rig.rt, &unanswered_words(STUDIO)));
    assert!(!takes_check(&desk.rig.rt), "a check of a blank form");
    press(&mut desk.rig.rt, Key::Text("Other words".into()));
    press(&mut desk.rig.rt, Key::Escape);
    desk.rig.settle();
    waits(&desk, "Back from the new form");
    let other = forms::form(&desk.rig.rt.state, new).expect("the new form");
    assert_eq!(other.words().text, "Other words");

    // The words are copied by the person and by nobody else.
    assert_eq!(copied(&clipboard), "copied before");
    command(&mut desk.rig.rt, 'a');
    command(&mut desk.rig.rt, 'c');
    assert_eq!(copied(&clipboard), "Hello");
    waits(&desk, "after a copy");

    // Its session is listed later: one more row, and the page stays.
    back_to_page(&mut desk);
    desk.a.script.set_rows(vec![made()]);
    desk.a
        .notice(&json!({"version": 1, "changed": ["qs_folder"]}));
    desk.rig
        .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
    desk.rig.settle();
    on_page(&desk, "with its session listed");
    assert_eq!(drawn(&desk.rig), [key_of(A, "qs_folder")]);
    assert_eq!(selection(&desk.rig), None, "a row nobody chose");
    assert_eq!(draft_words(&desk).as_deref(), Some("Hello"));

    // The row opens its chat, as any other does, and settles nothing.
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut desk.rig.rt, A, "qs_folder");
    let session = |rig: &Rig| chat_shown(rig).map(|chat| chat.session().to_owned());
    assert_eq!(session(&desk.rig).as_deref(), Some("quick-session-folder"));
    desk.rig.settle();
    desk.rig.rt.update(crate::rail::quick_area::back);
    settle(&mut desk.rig.rt, 2);
    on_page(&desk, "Back from the row's chat");
    // New shows the other message, which was never sent. Back from there
    // shows the one that got no answer.
    let other = "Other words";
    assert_eq!(another_and_back(&mut desk, other), Some(desk.id));
    waits(&desk, "with its session listed");

    // Its own check settles it.
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.clicks(AGAIN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert_eq!(session(&desk.rig).as_deref(), Some("quick-session-folder"));
    assert!(forms::form(&desk.rig.rt.state, desk.id).is_none());
    assert_eq!(draft_words(&desk), None, "its draft is still open");
    desk.rig.rt.update(crate::rail::quick_area::back);
    settle(&mut desk.rig.rt, 2);
    on_page(&desk, "Back from its chat");
    let after = another_and_back(&mut desk, other);
    assert_eq!(after, None, "Back to the settled form");

    assert_eq!(copied(&clipboard), "Hello");
    assert!(desk.sent().is_empty(), "sent again");
    assert!(crate::gate::take_attempted().is_empty(), "at the gate");
    assert_eq!(saved(&desk), record, "the window's record changed");
}

/// The model may stop being offered while the message waits. The form goes on
/// showing what was sent, so its check still opens the chat it finds.
#[test]
fn a_choice_no_longer_offered_stays_while_its_message_has_no_answer() {
    let mut desk = unanswered();
    let id = desk.id;
    let sent = desk.form().picks().clone();
    desk.a
        .script
        .always(MODELS, models_reply(&[("example", "example-other", false)]));
    desk.rig.rt.update(move |s, _| forms::read_again(s, id));
    desk.rig.settle();
    assert_eq!(*desk.form().picks(), sent);
    waits(&desk, "with its model no longer offered");

    desk.a.script.set_rows(vec![made()]);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.clicks(AGAIN);
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert!(forms::form(&desk.rig.rt.state, id).is_none());
}

/// Two messages with the same words and choices are two attempts: the
/// second one's session opens its own chat, and the first still waits.
#[test]
fn another_message_settles_its_own_form_and_not_the_one_left_waiting() {
    let mut desk = unanswered();
    let first = desk.id;
    desk.id = open(&mut desk.rig);
    let second = desk.id;
    let mut desk = desk.on_studio().with_recorded_choices();
    desk.types("Hello");
    let mut row = made();
    row["id"] = json!("qs_second");
    row["session"] = json!("second-session");
    row["open_request_key"] = json!("second-request");
    let answer = row.clone();
    desk.next_ids(&["second-request", "second-message"]);
    desk.a
        .script
        .queue_altered(Archive::QuickSessions, "open-folder", move |reply| {
            reply["result"]["session"] = answer;
        });
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.send();
    desk.rig.until("the second chat", |rig| {
        chat_shown(rig).is_some_and(|chat| chat.session() == "second-session")
    });
    let sent = desk.sent();
    assert_eq!(sent.len(), 1, "one message: {sent:?}");
    assert_eq!(sent[0]["request_key"], "second-request");
    assert!(forms::form(&desk.rig.rt.state, second).is_none());

    desk.id = first;
    desk.rig.rt.update(crate::rail::quick_area::back);
    desk.rig.settle();
    waits(&desk, "Back from the second's chat");
    desk.a.script.set_rows(vec![row, made()]);
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.clicks(AGAIN);
    desk.rig.until("the first chat", |rig| {
        chat_shown(rig).is_some_and(|chat| chat.session() == "quick-session-folder")
    });
    assert!(forms::form(&desk.rig.rt.state, first).is_none());
    assert!(desk.sent().is_empty(), "sent again");
}

/// How a message ends after the person left its form: what Studio answers,
/// what the form says of it, and whether it then takes Send or Check again.
struct End {
    case: &'static str,
    answer: fn(&Desk),
    says: String,
    sends: bool,
    checks: bool,
}

fn ends() -> Vec<End> {
    let end = |case, answer, says: &str| End {
        case,
        answer,
        says: says.to_owned(),
        sends: false,
        checks: false,
    };
    vec![
        End {
            checks: true,
            ..end(
                "no receipt",
                |desk| {
                    desk.a
                        .script
                        .queue_made("session.open", json!({"result": {}}));
                },
                &unanswered_words(STUDIO),
            )
        },
        end(
            "another session than asked for",
            |desk| {
                desk.a
                    .script
                    .queue_altered(Archive::QuickSessions, "open-folder", |reply| {
                        let row = &mut reply["result"]["session"];
                        *row = made();
                        row["folder"] = json!(FIRST_FOLDER);
                    });
            },
            MISMATCH,
        ),
        end(
            "the model refused",
            |desk| {
                desk.a
                    .script
                    .queue_refusal("session.open", "model_unavailable");
            },
            &model_words(STUDIO),
        ),
        end(
            "the persona refused",
            |desk| {
                desk.a
                    .script
                    .queue_refusal("session.open", "persona_not_installed");
            },
            &missing_words("Code", STUDIO),
        ),
        // With no answer prepared, the stand-in for Studio's connection
        // reports that the message was never sent.
        End {
            sends: true,
            ..end(
                "never left",
                |_| {},
                "Your message didn\u{2019}t reach Studio. Send it again.",
            )
        },
        end(
            "deleted before its chat could open",
            |desk| {
                desk.a
                    .script
                    .queue_open("open-folder", A, STUDIO, "qs_folder");
                desk.a
                    .notice(&json!({"version": 1, "deleted": ["qs_folder"]}));
            },
            "This session was deleted. Your message is still here to copy.",
        ),
    ]
}

/// Waits until a message starting a session reached Studio, and gives that
/// request's params. Fails if more than one did since last asked.
#[track_caller]
fn carried(desk: &mut Desk) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let mut sent = desk.sent();
        if let Some(open) = sent.pop() {
            assert!(sent.is_empty(), "more than one message: {sent:?}");
            return open;
        }
        assert!(std::time::Instant::now() < deadline, "no message went");
        desk.rig.settle();
    }
}

/// The page over a form whose message is on its way, with the answer
/// `answer` prepares. Gives the message too, and what lets that answer come.
fn left_sending(answer: fn(&Desk)) -> (Desk, Value, tokio::sync::oneshot::Sender<()>) {
    let mut desk = written();
    desk.next_ids(&["open-folder", "message-example"]);
    answer(&desk);
    desk.rig.settle();
    let held = desk.a.hold_next("session.open");
    desk.send();
    desk.until_says(SENDING);
    let message = carried(&mut desk);
    back_to_page(&mut desk);
    (desk, message, held)
}

/// Lets the answer come and waits until core took it.
fn answered(desk: &mut Desk, held: tokio::sync::oneshot::Sender<()>) {
    held.send(()).unwrap();
    let id = desk.id;
    desk.rig
        .until("the answer", |rig| !forms::sending(&rig.rt.state, id));
    desk.rig.settle();
}

#[test]
fn a_message_that_came_to_nothing_after_its_form_was_left_is_come_back_to_and_says_so() {
    for end in ends() {
        let case = end.case;
        let (mut desk, _, held) = left_sending(end.answer);
        answered(&mut desk, held);
        on_page(&desk, case);
        for at in ["once", "twice"] {
            assert_eq!(new_and_back(&mut desk), Some(desk.id), "{case}: {at}");
            assert!(drawn_text(&desk.rig.rt, &end.says), "{case}: not said {at}");
            assert_eq!(desk.box_words(), "Hello", "{case}: the words {at}");
            assert_eq!(desk.sends(), end.sends, "{case}: Send {at}");
            assert_eq!(takes_check(&desk.rig.rt), end.checks, "{case}: {at}");
            back_to_page(&mut desk);
        }
        assert!(desk.sent().is_empty(), "{case}: sent again");
    }
}

#[test]
fn a_message_that_never_left_goes_again_as_it_was_after_coming_back_and_is_then_done() {
    let (mut desk, first, held) = left_sending(|_| {});
    answered(&mut desk, held);
    assert_eq!(new_and_back(&mut desk), Some(desk.id));
    assert!(desk.sent().is_empty(), "sent on its own");
    desk.a
        .script
        .queue_open("open-folder", A, STUDIO, "qs_folder");
    queue_chat(&desk.a, Runner::ModelRunner, Archive::ChatV1);
    desk.send();
    desk.rig.until("the chat", |rig| chat_shown(rig).is_some());
    assert_eq!(desk.sent(), [first], "not the same request, with its ids");
    desk.rig.rt.update(crate::rail::quick_area::back);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(new_and_back(&mut desk), None, "Back to a form that is done");
}

#[test]
fn a_refused_form_changed_since_is_come_back_to_and_goes_as_another_message() {
    let (mut desk, first, held) = left_sending(|desk| {
        desk.a
            .script
            .queue_refusal("session.open", "model_unavailable");
    });
    answered(&mut desk, held);
    assert_eq!(new_and_back(&mut desk), Some(desk.id));
    desk.choose(MODEL, "Example Other");
    desk.types("!");
    back_to_page(&mut desk);
    assert_eq!(new_and_back(&mut desk), Some(desk.id), "changed since");
    assert_eq!(desk.box_words(), "Hello!");
    assert!(desk.sent().is_empty(), "sent on its own");
    desk.send();
    let second = carried(&mut desk);
    assert_eq!(second["message"]["text"], "Hello!");
    fresh(&first, &second);
}

/// A second window of the app, opened as the person opens one, with its
/// Sessions list shown. Gives its key.
pub(super) fn second_window(rig: &mut Rig) -> String {
    crate::windows::let_tests_open_windows();
    rig.rt.update(crate::windows::new_window);
    settle(&mut rig.rt, 2);
    let key = rig.rt.shared_window_keys()[0].to_owned();
    let opened = key.clone();
    rig.rt.update(move |s, _| {
        let window = s.windows.get_mut(Some(opened.as_str()));
        window.on_screen = true;
        window.quick_sessions.sessions = true;
    });
    key
}

/// Words the person wrote over a message that did make its session were
/// never sent, so they are a draft like any other: New opens them again, and
/// Back from them leaves the area. Before New did that, they were kept where
/// nothing led back to them. They may be written before the answer comes, or
/// after another window's frame took it and before this window's next one.
#[test]
fn newer_words_over_a_message_that_went_are_a_draft_that_new_opens() {
    for after in [false, true] {
        let case = format!("written after the answer {after}");
        let mut desk = written();
        let other = second_window(&mut desk.rig);
        desk.next_ids(&["open-folder", "message-example"]);
        desk.a
            .script
            .queue_open("open-folder", A, STUDIO, "qs_folder");
        let held = desk.a.hold_next("session.open");
        desk.send();
        desk.until_says(SENDING);
        let id = desk.id;
        let went = |s: &App| matches!(forms::attempt(s, id), Some(OpenState::Confirmed { .. }));
        let write = |rt: &mut Runtime<App>| {
            rt.update(move |s, _| {
                forms::words_mut(s, id).unwrap().insert(" again");
                forms::edited(s, id);
            });
        };
        if !after {
            write(&mut desk.rig.rt);
        }
        held.send(()).unwrap();
        let took = desk.rig.rt.with_window(&other, |rt| {
            for _ in 0..1000 {
                if went(&rt.state) {
                    return true;
                }
                rt.frame(1. / 60.);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            false
        });
        assert_eq!(took, Some(true), "{case}: the other window took the answer");
        if after {
            write(&mut desk.rig.rt);
        }
        desk.rig.settle();
        assert_eq!(chat_shown(&desk.rig), None, "{case}: a chat over them");
        assert_eq!(desk.box_words(), "Hello again", "{case}");
        back_to_page(&mut desk);
        assert_eq!(open(&mut desk.rig), id, "{case}");
        assert_eq!(desk.box_words(), "Hello again", "{case}: as it was left");
        back_to_page(&mut desk);
        assert_eq!(desk.sent().len(), 1, "{case}");
    }
}

/// The second window's form is its own: the first window's new form has no
/// Back step to it, and it goes when its window closes, with nothing asked.
/// What comes for it after that only lists the session.
#[test]
fn an_unsettled_form_is_its_own_windows_and_closes_with_it() {
    for checking in [false, true] {
        let case = if checking {
            "a check out"
        } else {
            "its message out"
        };
        let mut desk = unplaced();
        press(&mut desk.rig.rt, Key::Escape);
        let other = second_window(&mut desk.rig);
        desk.rig.settle();
        let id = desk
            .rig
            .rt
            .with_window(&other, |rt| {
                let mut id = None;
                rt.update(|s, tx| id = open_new(s, tx.window_key()));
                id.expect("the second window's form")
            })
            .expect("the second window");
        desk.id = id;
        desk.rig
            .rt
            .update(move |s, _| forms::pick_computer(s, id, &key(A)));
        desk.until_read();
        desk.rig.rt.update(move |s, _| {
            forms::pick_project(s, id, "proj_two_roots");
            forms::pick_folder(s, id, SECOND_FOLDER);
            forms::pick_persona(s, id, CODE);
            forms::words_mut(s, id).unwrap().insert("Hello");
            forms::edited(s, id);
        });
        let review = desk.form().review().expect("a message to send");
        desk.a.take_captured();
        desk.next_ids(&["open-folder", "message-example"]);
        let mut held = None;
        if checking {
            desk.a
                .script
                .queue_made("session.open", json!({"result": {}}));
        } else {
            desk.a
                .script
                .queue_open("open-folder", A, STUDIO, "qs_folder");
            held = Some(desk.a.hold_next("session.open"));
        }
        let went = desk.rig.rt.with_window(&other, |rt| {
            let mut went = false;
            rt.update(|s, tx| {
                let settled = alfonso_core::gate::Gate::settled(crate::gate::now(s));
                *s.windows.get_mut(tx.window_key()).gate = settled;
                went = send::press(s, id, review, SEND, tx);
            });
            went
        });
        assert_eq!(went, Some(true), "{case}: sent");
        carried(&mut desk);
        if checking {
            desk.rig.until("no clear answer", |rig| {
                forms::attempt(&rig.rt.state, id) == Some(&OpenState::Ambiguous)
            });
            held = Some(desk.a.hold_next("session.list"));
            desk.a.script.set_rows(vec![made()]);
            desk.rig.rt.update(move |s, _| send::check_again(s, id));
            assert!(desk.rig.host().engine().check_running(id));
        }

        assert_eq!(new_and_back(&mut desk), None, "{case}: in another window");
        // Its words may never have arrived, so the window asks first.
        assert!(!desk.rig.rt.request_close_window(&other), "{case}");
        desk.rig
            .rt
            .with_window(&other, |window| {
                settle(window, 3);
                click_key(window, crate::dialog::before_closing::CLOSE_ANYWAY);
            })
            .unwrap();
        desk.rig.settle();
        assert!(
            desk.rig.rt.shared_window_keys().is_empty(),
            "{case}: its window asks before it closes"
        );
        assert!(forms::form(&desk.rig.rt.state, id).is_none(), "{case}");
        assert_eq!(draft_words(&desk), None, "{case}: its draft is still open");

        // A check let go of may have stopped waiting for its page already.
        let _ = held.unwrap().send(());
        if !checking {
            desk.rig
                .until("the row", |rig| rig.rows(1, A) == ["qs_folder"]);
        }
        desk.rig.settle();
        on_page(&desk, case);
        assert_eq!(new_and_back(&mut desk), None, "{case}: after it closed");
        assert!(desk.sent().is_empty(), "{case}: sent again");
    }
}
