//! The system's instructions and a module's prompts in the transcript of
//! a run opened from Analytics, with the controls a person uses: each
//! shows once, from whoever sent it, with only its opening laid out, and
//! Show full text opens that very message in the Step reader by pointer or
//! by keyboard. The reader is the recorded worker's second run; every
//! message in its chat here is made up.

use alfonso_chat::list::shared::Kind;
use alfonso_chat::list::thing::key;
use alfonso_core::history::Shown as Reading;
use alfonso_core::wire::transcript::Key;
use rune::{Key as Pressed, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{SHOW_FULL, SYSTEM, show_full_key};
use crate::dialog::run_transcript::{self, PANE};
use crate::panes::analytics::runs_scenes;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{App, FIRST};

const SIZE: (f32, f32) = (1280., 800.);

/// The recorded worker's chat, which the reader of its second run reads.
fn session() -> Key {
    ("broca".to_owned(), "sample-job-session".to_owned())
}

fn text(id: &str, ordinal: u64, role: &str, words: &[&str]) -> Value {
    let parts: Vec<Value> = words
        .iter()
        .map(|words| json!({"type": "text", "text": words}))
        .collect();
    json!({"messageId": id, "ordinal": ordinal, "role": role,
           "createdAtMs": 1_792_880_000_000_u64 + 1_000 * ordinal, "parts": parts})
}

fn from_module(id: &str, ordinal: u64, words: &[&str]) -> Value {
    let mut message = text(id, ordinal, "user", words);
    message["sentBy"] = json!({"module": "magic-context"});
    message
}

/// Open the worker's second run over its detail and load the chat from
/// the beginning. The sample spending record names `m14` as that run's reply.
fn reader(messages: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| runs_scenes::transcript_finding(s));
    settle(&mut rt, 4);
    assert!(run_transcript::opened(&rt.state, FIRST).is_some());
    rt.update(move |s, _| {
        let reply = json!({"result": {"messages": messages}});
        let key = session();
        crate::panes::step_log::scene::hold(s, &key, &reply);
    });
    settle(&mut rt, 30);
    rt
}

const INSTRUCTIONS: [&str; 4] = [
    "Keep only confirmed facts.",
    "Never guess a fact.",
    "Cite each fact's id.",
    "Answer in JSON alone.",
];
const SUMMARIZE: &str = "Summarize the conversation.\nList each decision.\nName who made it.\nSay when it was made.\nLeave out small talk.";
const CHECK: &str = "Check each candidate fact.";

/// The two-turn session a module ran, its system instructions first.
fn two_turns() -> Vec<Value> {
    vec![
        text("m10", 10, "system", &INSTRUCTIONS),
        from_module("m11", 11, &[SUMMARIZE]),
        text("m12", 12, "assistant", &["The project is called Oak."]),
        from_module("m13", 13, &[CHECK]),
        text("m14", 14, "assistant", &["No new facts."]),
    ]
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|shown| shown == words)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.focused)
        .and_then(|e| e.key)
}

fn press(rt: &mut Runtime<App>, key: Pressed) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The message the Step reader on top of the window opened on, and its
/// chat.
fn step_on_top(rt: &Runtime<App>) -> Option<(String, Key)> {
    match (*rt.state.windows.get(FIRST).dialog).as_ref()?.reading()? {
        Reading::Step(step) => Some((step.origin, step.chat)),
        _ => None,
    }
}

#[test]
fn copy_message_keeps_the_parts_beyond_the_visible_excerpt() {
    use crate::screen_tests::menus;
    let parts = ["  Heading", "    Indented", "", "  More text\r\n"];
    let mut rt = reader(vec![
        from_module("m13", 13, &parts),
        text("m14", 14, "assistant", &["No new facts."]),
    ]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(!texts(&rt).iter().any(|text| text.contains("More text")));
    let visible = menus::words(&rt, "  Heading\n    Indented");
    menus::secondary(&mut rt, visible.rect);
    menus::pick(&mut rt, "Copy message");
    assert_eq!(clipboard.content().unwrap().text(), parts.join("\n"));
}

#[test]
fn each_input_shows_once_from_its_sender_and_opens_whole_by_pointer_or_keyboard() {
    let mut rt = reader(two_turns());
    for words in [
        SYSTEM,
        "The project is called Oak.",
        CHECK,
        "No new facts.",
        "Summarize the conversation.\nList each decision.\nName who made it.",
    ] {
        assert!(shows(&rt, words), "{words} is shown");
    }
    let shown = texts(&rt);
    assert_eq!(
        shown
            .iter()
            .filter(|words| *words == alfonso_core::module_names::label("magic-context"))
            .count(),
        2
    );
    // Only the opening reaches the list: the long instructions are one
    // line, and the prompt stops after its third line.
    assert!(!shown.iter().any(|words| words.contains(INSTRUCTIONS[0])));
    assert!(
        !shown
            .iter()
            .any(|words| words.contains("Say when it was made."))
    );
    // Show full text only where there is more than the opening.
    let more = format!("{SHOW_FULL} \u{203a}");
    assert_eq!(shown.iter().filter(|words| **words == more).count(), 2);
    assert!(rect_of(&rt, &show_full_key("m13:arrival")).is_none());

    let prompt = rect_of(&rt, &show_full_key("m11:arrival")).expect("the prompt offers its whole");
    click(&mut rt, prompt);
    settle(&mut rt, 3);
    assert_eq!(step_on_top(&rt), Some(("m11".to_owned(), session())));

    press(&mut rt, Pressed::Escape);
    assert!(run_transcript::opened(&rt.state, FIRST).is_some());
    let instructions = show_full_key("m10:instructions");
    for _ in 0..40 {
        if focused(&rt).as_deref() == Some(instructions.as_str()) {
            break;
        }
        press(&mut rt, Pressed::Tab);
    }
    assert_eq!(focused(&rt), Some(instructions));
    press(&mut rt, Pressed::Enter);
    assert_eq!(step_on_top(&rt), Some(("m10".to_owned(), session())));
}

/// A module's prompt whose text parts start blank has nothing to show in
/// its opening, and still offers its whole, which opens by its own id.
#[test]
fn a_prompt_whose_opening_is_blank_still_offers_its_whole() {
    let mut rt = reader(vec![
        from_module("m13", 13, &["", "  ", "", CHECK]),
        text("m14", 14, "assistant", &["No new facts."]),
    ]);
    assert!(shows(&rt, "No new facts."));
    assert!(!texts(&rt).iter().any(|words| words.contains(CHECK)));
    let more = rect_of(&rt, &show_full_key("m13:arrival")).expect("the prompt offers its whole");
    click(&mut rt, more);
    settle(&mut rt, 3);
    assert_eq!(step_on_top(&rt), Some(("m13".to_owned(), session())));
}

/// A press reaches [`super::open`] with what its row was drawn for. Only
/// the transcript the window shows, and the message its row stands for,
/// open: a press drawn for another transcript, for a row that stands for
/// another message, or after the reader closed opens nothing.
#[test]
fn a_press_drawn_for_another_transcript_or_message_opens_nothing() {
    let mut rt = reader(two_turns());
    let (subject, _) = run_transcript::shown_chat(&rt.state, FIRST).expect("the reader's chat");
    let subject = subject.key().to_owned();
    let other = format!("{subject}:another");
    for (subject, item, message) in [
        (other.as_str(), "m11:arrival", "m11"),
        (subject.as_str(), "m11:arrival", "m13"),
        (subject.as_str(), "m13:arrival", "m11"),
    ] {
        rt.update(|s, tx| super::open(s, PANE, subject, item, message, "Worker", tx));
        settle(&mut rt, 3);
        assert_eq!(step_on_top(&rt), None, "{subject} {item} {message}");
    }
    rt.update(|s, tx| super::open(s, PANE, &subject, "m13:arrival", "m13", "Worker", tx));
    settle(&mut rt, 3);
    assert_eq!(step_on_top(&rt), Some(("m13".to_owned(), session())));

    press(&mut rt, Pressed::Escape);
    let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).expect("the reader's Close");
    click(&mut rt, close);
    settle(&mut rt, 3);
    assert!(run_transcript::opened(&rt.state, FIRST).is_none());
    rt.update(|s, tx| super::open(s, PANE, &subject, "m13:arrival", "m13", "Worker", tx));
    settle(&mut rt, 3);
    assert_eq!(step_on_top(&rt), None);
}

/// The run's reply is the second of two call-only replies whose calls
/// make one row of work. Both ids find that row, and the reply's call
/// keeps the reply's own id, by which its Step opens.
#[test]
fn a_reply_inside_a_row_of_two_replies_work_is_found_and_opened_by_its_own_id() {
    let call = |id: &str, ordinal: u64| {
        json!({"messageId": id, "ordinal": ordinal, "role": "assistant", "parts": [
            {"type": "tool", "tool": "bash", "status": "completed",
             "arguments": {"command": format!("echo {id}"), "description": format!("Echo {id}")}},
        ]})
    };
    let call_of = |id: &str| key(&format!("{id}#k0"), Kind::Call);
    let result = |id: &str, ordinal: u64| json!({"messageId": id, "ordinal": ordinal, "role": "tool", "parts": []});
    let mut rt = reader(vec![
        from_module("m11", 11, &[CHECK]),
        call("m12", 12),
        result("m13", 13),
        call("m14", 14),
        result("m15", 15),
        text("m16", 16, "assistant", &["Checked."]),
    ]);
    let (subject, _) = run_transcript::shown_chat(&rt.state, FIRST).expect("the reader's chat");
    let chat = rt
        .state
        .chat_of(FIRST, PANE, &subject)
        .expect("the reader's rows");
    let parts = rt
        .state
        .chat_parts(FIRST, PANE, subject.key())
        .expect("the reader's chat");
    let row = chat
        .row_for("m14", &parts)
        .expect("a row shows the run's reply");
    assert_eq!(chat.row_for("m12", &parts), Some(row));
    assert_eq!(chat.origin_of(&call_of("m14"), &parts), Some("m14"));
    assert_eq!(chat.origin_of(&call_of("m12"), &parts), Some("m12"));
    drop(parts);
    assert!(shows(&rt, "Checked."), "the reader shows the run's chat");
    rt.update(|s, tx| {
        crate::dialog::step::open(s, PANE, session(), "m14".into(), "Worker".into(), tx);
    });
    settle(&mut rt, 3);
    assert_eq!(step_on_top(&rt), Some(("m14".to_owned(), session())));
}
