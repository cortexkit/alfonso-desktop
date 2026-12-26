//! A session's chat with no pointer: found in the list and opened, read,
//! written to and left; the sort menu and the session's actions over it; a
//! reply stopped; a chat whose computer can't be reached, or is another than
//! the one shown first; and that no key goes past what is open to the box
//! behind it.

use alfonso_core::input::{Does, KeyChoice, SendKey, does, shift_return_does};

use super::super::hands::*;
use super::super::isolation::listed_with_fonsos;
use super::super::{FONSOS, focused, key_of};
use super::sends::next_id;
use super::*;
use crate::chat::quick::{ALERT, CHECK_AGAIN, MORE};
use crate::dialog::{CLOSE_BUTTON, SURFACE};
use crate::rail::by_command::{SHOW_FONSOS, SHOW_SESSIONS};
use crate::rail::panel::{FILTER_BUTTON, FIRST_LINE, NEW_BUTTON, PANEL};
use crate::rail::quick_delete::CANCEL;
use crate::source::quick_sessions::Sort;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::stop::STOP;
use crate::source::quick_sessions::deletes::CONFIRM;
use crate::source::quick_sessions::tests::B;

const RETURN: Key = Key::Enter;
const WORDS: &str = "And the second shelf?";
const DETAIL: &str = "chat-detail-panel";

/// What goes out for one message of the recorded chat, answered as recorded.
fn answers_one(rig: &mut Rig, recorder: &Recorder) -> Value {
    next_id(rig, "quick-second");
    recorder
        .script
        .queue_reply(Archive::ChatV1, "model-runner-03-send")
}

/// The one message `recorder` carried is `recorded`'s, sent in `chat`.
#[track_caller]
fn sent_once(recorder: &Recorder, recorded: Value, chat: &QuickChatKey) {
    let sent = writes(recorder);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        json!({"method": sent[0].0, "params": sent[0].1}),
        for_chat(recorded, chat)
    );
}

/// Presses `presses` one after another where the keyboard is, each in a
/// window long settled.
fn taps(rt: &mut Runtime<App>, presses: &[(Key, Mods)]) {
    for (pressed, mods) in presses {
        settle_gate(rt);
        tap_with(rt, pressed.clone(), *mods);
    }
}

/// From the page to the list, to a session, to its box and out of it, a
/// message by Return, and Back. In the box Tab stays, as in every chat's;
/// Escape gives the keyboard to the pane, and from there Tab goes on to the
/// next control.
#[test]
fn a_session_is_found_read_and_written_to_by_keys_alone() {
    let (mut rig, a) = listed_with_fonsos();
    nowhere(&mut rig.rt);
    let page = rig.rt.state.windows.first().pages.shown.clone();
    tap(&mut rig.rt, Key::Tab);
    let from = at(&rig.rt);
    assert!(from.starts_with("pane-"), "{from}");

    // The other list's first row, then this one's.
    picks_command(&mut rig.rt, SHOW_FONSOS);
    let fonso = {
        let s = &rig.rt.state;
        let list = &s.windows.first().rail_list;
        crate::rail::order(&s.model, Some(list))[0].id.clone()
    };
    assert_eq!(at(&rig.rt), format!("rail-{fonso}"));
    picks_command(&mut rig.rt, SHOW_SESSIONS);
    let row = key_of(A, "qs_a");
    rig.until("the keyboard on the session's row", |rig| {
        holds(&rig.rt, &row)
    });
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    tap(&mut rig.rt, RETURN);
    let chat = shown(&rig).expect("the chat");
    until_followed(&mut rig, &chat);
    assert!(holds(&rig.rt, &row), "the keyboard stays on the row");

    let field = field(&rig.rt, &chat);
    tab_to(&mut rig.rt, &field);
    tap(&mut rig.rt, Key::Text(WORDS.into()));
    for tab in [false, true] {
        if tab {
            back_tab(&mut rig.rt);
        } else {
            tap(&mut rig.rt, Key::Tab);
        }
        assert!(holds(&rig.rt, &field), "Tab left the box, back {tab}");
        assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
    }
    a.take_captured();
    tap(&mut rig.rt, Key::Escape);
    let pane = sheet(&rig.rt);
    assert_eq!(focused(&rig.rt).as_deref(), Some(&*pane));
    let passed = round(&mut rig.rt);
    assert!(passed.len() > 3, "{passed:?}");
    assert_ne!(passed[0], pane, "Tab stayed on the pane");
    tab_to(&mut rig.rt, &field);

    let recorded = answers_one(&mut rig, &a);
    assert!(writes(&a).is_empty());
    settle_gate(&mut rig.rt);
    tap(&mut rig.rt, RETURN);
    until_accepted(&mut rig, &chat, "the message accepted");
    sent_once(&a, recorded, &chat);
    // The next message is typed right after it.
    settle(&mut rig.rt, 2);
    tap(&mut rig.rt, Key::Text("And".into()));
    assert_eq!(box_words(&rig, &chat).as_deref(), Some("And"));

    // Out of the box, and Escape again leaves the session be; the window's
    // Back key shows the page, with the keyboard where it was.
    tap(&mut rig.rt, Key::Escape);
    tap(&mut rig.rt, Key::Escape);
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
    super::super::entry::history_back(&mut rig.rt);
    assert_eq!(shown(&rig), None);
    assert_eq!(rig.rt.state.windows.first().pages.shown, page);
    assert_eq!(at(&rig.rt), from);
    rig.settle();
    assert!(writes(&a).is_empty(), "sent again");
}

/// Every Return in a session's box does what the person set it to do in every
/// chat's: it sends, or starts a new line. A message goes at most once.
#[test]
fn every_return_in_a_sessions_box_does_what_the_person_set() {
    for plain in SendKey::Return.choices().iter().copied() {
        for (name, mods) in RETURNS {
            let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
            rig.rt
                .update(|s, _| s.pick_send_key(SendKey::Return, plain));
            type_words(&mut rig.rt, &chat, WORDS);
            let keys = rig.rt.state.input.keys();
            let wanted = match name {
                "Return" => does(plain, false),
                "Shift+Return" => shift_return_does(plain),
                "Command+Return" => does(keys.of(SendKey::Command), false),
                _ => does(keys.of(SendKey::Option), false),
            };
            let case = format!("{name}, Return set to {plain:?}");
            a.take_captured();
            let recorded = answers_one(&mut rig, &a);
            settle_gate(&mut rig.rt);
            tap_with(&mut rig.rt, RETURN, mods);
            if wanted == Does::NewLine {
                rig.settle();
                assert!(writes(&a).is_empty(), "{case}: sent");
                let words = format!("{WORDS}\n");
                assert_eq!(box_words(&rig, &chat), Some(words), "{case}");
            } else {
                until_accepted(&mut rig, &chat, &case);
                rig.settle();
                sent_once(&a, recorded, &chat);
            }
            let field = field(&rig.rt, &chat);
            assert!(holds(&rig.rt, &field), "{case}: at {}", at(&rig.rt));
        }
    }
}

/// While its computer can't be reached no Return in the box sends anything or
/// reaches the input gate, whatever the person set it to do. The words stay.
/// Check again is reached by Tab.
#[test]
fn no_return_sends_from_a_chat_out_of_reach() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    type_words(&mut rig.rt, &chat, WORDS);
    rig.link("fa", None);
    rig.until("the chat away", |rig| element(&rig.rt, ALERT).is_some());
    a.take_captured();
    crate::gate::take_attempted();
    let field = field(&rig.rt, &chat);
    for plain in [KeyChoice::Queue, KeyChoice::NewLine] {
        rig.rt
            .update(|s, _| s.pick_send_key(SendKey::Return, plain));
        for (name, mods) in RETURNS {
            let case = format!("{name}, Return set to {plain:?}");
            assert!(holds(&rig.rt, &field), "{case}: at {}", at(&rig.rt));
            settle_gate(&mut rig.rt);
            tap_with(&mut rig.rt, RETURN, mods);
            rig.settle();
            assert!(writes(&a).is_empty(), "{case}: sent");
            assert!(crate::gate::take_attempted().is_empty(), "{case}");
            if box_words(&rig, &chat).as_deref() != Some(WORDS) {
                assert_eq!(box_words(&rig, &chat), Some(format!("{WORDS}\n")), "{case}");
                tap(&mut rig.rt, Key::Backspace);
            }
            assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS), "{case}");
        }
    }
    tap(&mut rig.rt, Key::Escape);
    tab_to(&mut rig.rt, CHECK_AGAIN);
    settle_gate(&mut rig.rt);
    tap(&mut rig.rt, RETURN);
    rig.settle();
    assert!(element(&rig.rt, ALERT).is_some());
    assert!(a.take_captured().is_empty(), "an away chat used its link");
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
}

/// Check again, pressed by Return, reads the chat its computer couldn't be
/// asked for. Its line goes with that, and a Return pressed then sends
/// nothing: the keyboard is not on Send.
#[test]
fn check_again_by_return_reads_the_chat_and_a_second_return_sends_nothing() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let row = key_of(A, "qs_a");
    picks_command(&mut rig.rt, SHOW_FONSOS);
    picks_command(&mut rig.rt, SHOW_SESSIONS);
    rig.until("the row", |rig| holds(&rig.rt, &row));
    // Nothing answers the chat's first read.
    tap(&mut rig.rt, RETURN);
    rig.until("the chat away", |rig| element(&rig.rt, ALERT).is_some());
    let chat = shown(&rig).expect("the chat");
    let field = field(&rig.rt, &chat);
    tab_to(&mut rig.rt, &field);
    tap(&mut rig.rt, Key::Text(WORDS.into()));
    tap(&mut rig.rt, Key::Escape);
    tab_to(&mut rig.rt, CHECK_AGAIN);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    crate::gate::take_attempted();
    tap(&mut rig.rt, RETURN);
    until_followed(&mut rig, &chat);
    assert!(element(&rig.rt, ALERT).is_none());
    assert!(!holds(&rig.rt, SEND), "the keyboard went on to Send");
    settle_gate(&mut rig.rt);
    tap(&mut rig.rt, RETURN);
    rig.settle();
    let sent = writes(&a);
    let at = super::super::hands::at(&rig.rt);
    assert!(
        sent.is_empty(),
        "the second Return sent {sent:?}, with the keyboard at {at}"
    );
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
    // From where it is, Tab leads back to the box.
    tab_to(&mut rig.rt, &field);
}

/// Stop is reached by Shift+Tab, as everything past the box is, and held by
/// Return. A short press stops
/// nothing, and one held on sends the one stop.
#[test]
fn stop_is_reached_and_held_by_keys() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    running(&mut rig, &a, &chat, "run-quick");
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    in_front(&mut rig.rt);
    let field = field(&rig.rt, &chat);
    tab_to(&mut rig.rt, &field);
    tap(&mut rig.rt, Key::Escape);
    back_to(&mut rig.rt, STOP);
    a.take_captured();
    settle_gate(&mut rig.rt);
    holds_return(&mut rig.rt, 0.5);
    rig.settle();
    assert!(writes(&a).is_empty(), "a short press stopped it");
    assert!(holds(&rig.rt, STOP), "at {}", at(&rig.rt));

    next_id(&mut rig, "quick-stop");
    let recorded = a
        .script
        .queue_reply(Archive::ChatV1, "model-runner-04-stop");
    settle_gate(&mut rig.rt);
    holds_return(&mut rig.rt, 2.);
    rig.until("the stop sent", |rig| {
        crate::source::quick_sessions::chats::stop::asked(&rig.rt.state, &chat).is_some()
    });
    rig.settle();
    sent_once(&a, recorded, &chat);
}

/// The sort menu over a session's chat: opened, left and picked from by key.
/// The chat, its words and the page stay, nothing is asked of the computer,
/// and the keyboard is back on the button.
#[test]
fn the_list_is_sorted_by_keys_over_a_sessions_chat() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    type_words(&mut rig.rt, &chat, WORDS);
    tap(&mut rig.rt, Key::Escape);
    a.take_captured();
    let sort = |rig: &Rig| rig.rt.state.windows.first().quick_sessions.sort;
    for (leaves, wanted) in [(true, Sort::MostRecent), (false, Sort::Folder)] {
        back_to(&mut rig.rt, FILTER_BUTTON);
        tap(&mut rig.rt, RETURN);
        assert!(holds(&rig.rt, FIRST_LINE), "at {}", at(&rig.rt));
        tap(&mut rig.rt, Key::Down);
        tap(&mut rig.rt, if leaves { Key::Escape } else { RETURN });
        assert!(element(&rig.rt, PANEL).is_none());
        assert_eq!(sort(&rig), wanted);
        assert!(holds(&rig.rt, FILTER_BUTTON), "at {}", at(&rig.rt));
        assert_eq!(shown(&rig).as_ref(), Some(&chat));
    }
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
    assert!(writes(&a).is_empty());
}

/// The session's actions and the sheet that deletes it: each way out by key
/// gives the keyboard back to the button that opened them, with nothing sent,
/// and Return on the red button deletes once. A Return held on the button only
/// opens the actions.
#[test]
fn a_session_is_deleted_only_by_return_on_the_red_button() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV1);
    nowhere(&mut rig.rt);
    tab_to(&mut rig.rt, MORE);
    a.take_captured();
    crate::gate::take_attempted();
    settle_gate(&mut rig.rt);
    holds_return(&mut rig.rt, 1.5);
    assert!(holds(&rig.rt, FIRST_LINE), "at {}", at(&rig.rt));
    assert!(rig.rt.state.windows.first().dialog.is_none());
    tap(&mut rig.rt, Key::Escape);
    assert!(element(&rig.rt, PANEL).is_none());
    assert!(holds(&rig.rt, MORE), "at {}", at(&rig.rt));

    let asks = |rig: &mut Rig| {
        tap(&mut rig.rt, RETURN);
        // Held on the line, Return opens the sheet and goes no further.
        settle_gate(&mut rig.rt);
        holds_return(&mut rig.rt, 1.5);
        assert!(holds(&rig.rt, SURFACE), "at {}", at(&rig.rt));
        assert!(element(&rig.rt, CONFIRM).is_some());
    };
    let nothing_else: Vec<(Key, Mods)> = RETURNS
        .into_iter()
        .map(|(_, mods)| (RETURN, mods))
        .chain([Key::Delete, Key::Backspace].map(|key| (key, Mods::default())))
        .collect();
    for way in ["Escape", CANCEL, CLOSE_BUTTON] {
        asks(&mut rig);
        taps(&mut rig.rt, &nothing_else);
        assert!(element(&rig.rt, CONFIRM).is_some(), "{way}: it closed");
        if way == "Escape" {
            tap(&mut rig.rt, Key::Escape);
        } else {
            tab_to(&mut rig.rt, way);
            // Any other than a plain Return acts on no button.
            taps(&mut rig.rt, &nothing_else[1..]);
            assert!(element(&rig.rt, CONFIRM).is_some(), "{way}: it closed");
            tap(&mut rig.rt, RETURN);
        }
        assert!(element(&rig.rt, CONFIRM).is_none(), "{way}");
        assert!(holds(&rig.rt, MORE), "{way}: at {}", at(&rig.rt));
        assert!(shown(&rig).is_some(), "{way}: left the session");
    }
    rig.settle();
    assert!(writes(&a).is_empty());
    assert!(crate::gate::take_attempted().is_empty());

    asks(&mut rig);
    tab_to(&mut rig.rt, CONFIRM);
    taps(&mut rig.rt, &nothing_else[1..]);
    rig.settle();
    assert!(writes(&a).is_empty(), "deleted by another key");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    settle_gate(&mut rig.rt);
    holds_return(&mut rig.rt, 1.5);
    rig.until("the session gone", |rig| rig.rows(1, A).is_empty());
    rig.settle();
    let sent = writes(&a);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.delete");
    assert_eq!(shown(&rig), None, "Back to the page");
}

/// With a message ready to go in the box, no key pressed over what is open in
/// front of it sends the message: the rail's menus, the session's actions, the
/// sheet that deletes it and the chat's detail panel. Return on a menu's line
/// picks that line, so there only the other keys are pressed.
#[test]
fn no_key_goes_past_what_is_open_to_the_box_behind_it() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    type_words(&mut rig.rt, &chat, WORDS);
    let field = field(&rig.rt, &chat);
    tap(&mut rig.rt, Key::Escape);
    a.take_captured();
    crate::gate::take_attempted();
    // Send now is the chat's own shortcut, and s its key on the pane.
    let send_now = Mods {
        shift: true,
        ..COMMAND
    };
    let mut others: Vec<(Key, Mods)> = RETURNS[1..]
        .iter()
        .map(|(_, mods)| (RETURN, *mods))
        .collect();
    others.push((RETURN, send_now));
    for pressed in [Key::Text("s".into()), Key::Delete, Key::Backspace] {
        others.push((pressed, Mods::default()));
    }
    let mut every = others.clone();
    every.push((RETURN, Mods::default()));

    // The detail panel, from the chat itself.
    tap(&mut rig.rt, Key::Text("d".into()));
    assert!(element(&rig.rt, DETAIL).is_some());
    taps(&mut rig.rt, &every);
    assert!(element(&rig.rt, DETAIL).is_some(), "it closed");
    tap(&mut rig.rt, Key::Escape);

    for (control, sheet) in [
        (FILTER_BUTTON, false),
        (NEW_BUTTON, false),
        (MORE, false),
        (MORE, true),
    ] {
        goes_to(&mut rig.rt, control, &field);
        tap(&mut rig.rt, RETURN);
        assert!(element(&rig.rt, PANEL).is_some(), "{control}");
        if sheet {
            tap(&mut rig.rt, RETURN);
            assert!(holds(&rig.rt, SURFACE), "at {}", at(&rig.rt));
        }
        taps(&mut rig.rt, if sheet { &every } else { &others });
        let open = if sheet { CONFIRM } else { PANEL };
        assert!(element(&rig.rt, open).is_some(), "{control}: it closed");
        tap(&mut rig.rt, Key::Escape);
        assert!(element(&rig.rt, open).is_none(), "{control}");
        assert!(holds(&rig.rt, control), "at {}", at(&rig.rt));
    }
    rig.settle();
    assert!(writes(&a).is_empty(), "the message went");
    let attempted = crate::gate::take_attempted();
    assert!(attempted.is_empty(), "{attempted:?}");
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
    assert_eq!(shown(&rig).as_ref(), Some(&chat));
}

/// With a message ready to go, a Return on any other control the chat's header
/// or the rail's gives sends nothing.
#[test]
fn a_return_on_another_control_never_sends_the_message() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    type_words(&mut rig.rt, &chat, WORDS);
    let field = field(&rig.rt, &chat);
    tap(&mut rig.rt, Key::Escape);
    a.take_captured();
    crate::gate::take_attempted();
    let controls = [
        // The levels are one stop of Tab: the one the chat shows.
        "level-work",
        "chat-detail-open",
        MORE,
        FILTER_BUTTON,
        NEW_BUTTON,
        FONSOS,
        SESSIONS,
    ];
    for control in controls {
        for (name, mods) in RETURNS {
            goes_to(&mut rig.rt, control, &field);
            settle_gate(&mut rig.rt);
            tap_with(&mut rig.rt, RETURN, mods);
            let case = format!("{name} on {control}");
            let detail = element(&rig.rt, DETAIL).is_some();
            if detail || rig.rt.state.windows.first().rail_panel.is_open() {
                assert_eq!(name, "Return", "{case}: opened something");
                tap(&mut rig.rt, Key::Escape);
            }
            // The detail panel, which every chat has, gives the keyboard to
            // the chat's pane, however it was opened.
            let back = if detail {
                sheet(&rig.rt)
            } else {
                control.to_owned()
            };
            assert!(holds(&rig.rt, &back), "{case}: at {}", at(&rig.rt));
            assert_eq!(shown(&rig).as_ref(), Some(&chat), "{case}");
        }
    }
    rig.settle();
    assert!(writes(&a).is_empty(), "sent");
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(box_words(&rig, &chat).as_deref(), Some(WORDS));
}

/// A session of another paired computer, reached by the arrows, is written to
/// over that computer's link alone.
#[test]
fn another_computers_session_is_reached_and_written_to_by_keys() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let b = rig.pair("fb", B);
    let mut row = row_of(Runner::ModelRunner.receipt(), B, "Workshop", "qs_b");
    row["created_at_ms"] = json!(1);
    b.script.set_rows(vec![row]);
    rig.until("Workshop's row", |rig| rig.rows(1, B) == ["qs_b"]);
    rig.ready_paired(B, &b);
    nowhere(&mut rig.rt);
    picks_command(&mut rig.rt, SHOW_FONSOS);
    picks_command(&mut rig.rt, SHOW_SESSIONS);
    let (first, last) = (key_of(A, "qs_a"), key_of(B, "qs_b"));
    rig.until("the first row", |rig| holds(&rig.rt, &first));
    rig.until("both rows", |rig| element(&rig.rt, &last).is_some());
    tap(&mut rig.rt, Key::Down);
    assert!(holds(&rig.rt, &last), "at {}", at(&rig.rt));
    queue_chat(&b, Runner::ModelRunner, Archive::ChatV1);
    tap(&mut rig.rt, RETURN);
    let chat = shown(&rig).expect("the chat");
    assert_eq!(chat.computer(), B);
    until_followed(&mut rig, &chat);
    assert!(identity(&rig.rt).contains("Workshop"));
    a.take_captured();
    b.take_captured();
    let recorded = answers_one(&mut rig, &b);
    let field = field(&rig.rt, &chat);
    tab_to(&mut rig.rt, &field);
    tap(&mut rig.rt, Key::Text(WORDS.into()));
    settle_gate(&mut rig.rt);
    tap(&mut rig.rt, RETURN);
    until_accepted(&mut rig, &chat, "the message accepted");
    sent_once(&b, recorded, &chat);
    assert!(writes(&a).is_empty(), "sent to the other computer");
}
