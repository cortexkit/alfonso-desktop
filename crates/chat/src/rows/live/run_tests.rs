//! A run's transcript opened from Analytics shows the system's instructions
//! and each module's prompt as entries of their own, from whoever sent
//! them, while other chats show the module messages as notices. Every id and
//! word here is made up.

use std::collections::HashMap;

use crate::transcript::{Key, Message, page};
use serde_json::{Value, json};

use super::super::items::{Item, Mark, Party, Prompt, PromptFrom};
use super::checked::read_at_every_cut;
use super::{Identity, Origins};
use crate::chat_levels::Level;
use crate::rows::rows;

/// The identity a run's transcript is read under.
fn run_reader() -> Identity<'static> {
    Identity {
        prompts: true,
        ..Identity::alfonso("Summary")
    }
}

fn project(messages: &[Message], identity: &Identity) -> (Vec<Item>, Origins) {
    read_at_every_cut(messages, identity, &chat())
}

fn chat() -> Key {
    ("broca".into(), "sample-run-session".into())
}

fn messages(rows: Vec<Value>) -> Vec<Message> {
    let reply = json!({"result": {"messages": rows}});
    page(reply.to_string().as_bytes())
        .expect("the page reads")
        .messages
}

fn text(id: &str, ordinal: u64, role: &str, words: &[&str]) -> Value {
    let parts: Vec<Value> = words
        .iter()
        .map(|words| json!({"type": "text", "text": words}))
        .collect();
    json!({"messageId": id, "ordinal": ordinal, "role": role,
           "createdAtMs": 1_000 * ordinal, "parts": parts})
}

fn from_module(id: &str, ordinal: u64, words: &[&str]) -> Value {
    let mut message = text(id, ordinal, "user", words);
    message["sentBy"] = json!({"module": "magic-context"});
    message
}

/// The name the app shows for the module that sends the prompts here.
fn module() -> &'static str {
    crate::module_names::label("magic-context")
}

/// The two-turn session a module ran: its system instructions, then two
/// prompts of the module's, each answered.
fn two_turns() -> Vec<Message> {
    messages(vec![
        text("instructions", 1, "system", &["Keep only confirmed facts."]),
        from_module("prompt1", 2, &["List the confirmed facts."]),
        text("answer1", 3, "assistant", &["The project is called Oak."]),
        from_module("prompt2", 4, &["Which facts are new?"]),
        text("answer2", 5, "assistant", &["No new facts."]),
    ])
}

fn kinds(items: &[Item]) -> Vec<&'static str> {
    items
        .iter()
        .map(|item| match item {
            Item::Prompt(_) => "prompt",
            Item::User(_) => "user",
            Item::Said(_) => "said",
            Item::Reply(_) => "reply",
            Item::Commentary { .. } => "commentary",
            Item::Work { .. } => "work",
            Item::Message(_) => "message",
            Item::Arrivals(_) => "arrivals",
            _ => "other",
        })
        .collect()
}

fn prompt(item: &Item) -> &Prompt {
    match item {
        Item::Prompt(prompt) => prompt,
        other => panic!("{other:?} is not a prompt"),
    }
}

#[test]
fn a_run_transcript_keeps_the_instructions_each_prompt_and_each_answer() {
    let (items, origins) = project(&two_turns(), &run_reader());
    assert_eq!(
        kinds(&items),
        ["prompt", "prompt", "said", "prompt", "said"]
    );
    let system = prompt(&items[0]);
    assert_eq!(system.from, PromptFrom::System);
    assert_eq!(system.time, "");
    assert_eq!(system.excerpt, "Keep only confirmed facts.");
    assert!(!system.more);
    for (at, words) in [
        (1, "List the confirmed facts."),
        (3, "Which facts are new?"),
    ] {
        let asked = prompt(&items[at]);
        assert_eq!(asked.from, PromptFrom::Module(module().into()));
        assert_eq!(asked.excerpt, words);
        assert!(!asked.time.is_empty(), "a module's prompt says when");
    }
    // Every item stands for exactly the message it came from.
    let came_from: Vec<_> = items
        .iter()
        .map(|item| origins.get(item.id()).map(String::as_str))
        .collect();
    assert_eq!(
        came_from,
        ["instructions", "prompt1", "answer1", "prompt2", "answer2"].map(Some)
    );
    for item in &items[..2] {
        assert_eq!(
            Some(prompt(item).message.as_str()),
            origins.get(item.id()).map(String::as_str)
        );
    }
}

#[test]
fn the_persons_own_words_stay_theirs_in_a_run_transcript() {
    let session = messages(vec![
        text("instructions", 1, "system", &["Keep only confirmed facts."]),
        text("asked1", 2, "user", &["List the confirmed facts."]),
        text("answer1", 3, "assistant", &["The project is called Oak."]),
        text(
            "asked2",
            4,
            "user",
            &["> The project is called Oak.\nIs that new?"],
        ),
        text("answer2", 5, "assistant", &["No new facts."]),
    ]);
    let (items, _) = project(&session, &run_reader());
    assert_eq!(kinds(&items), ["prompt", "user", "said", "user", "said"]);
    let Item::User(asked) = &items[3] else {
        unreachable!()
    };
    assert_eq!(asked.quote.as_deref(), Some("The project is called Oak."));
    assert_eq!(asked.text, "Is that new?");
}

#[test]
fn a_run_keeps_indentation_and_blank_lines_in_system_and_module_text() {
    let parts = ["  first\r\n    second  ", "", "  third", "    fourth\n"];
    let rows = messages(vec![
        text("system-example", 1, "system", &parts),
        from_module("request-example", 2, &parts),
        text("reply-example", 3, "assistant", &["Received."]),
    ]);
    let (items, _) = project(&rows, &run_reader());
    assert_eq!(kinds(&items), ["prompt", "prompt", "said"]);
    for item in &items[..2] {
        let asked = prompt(item);
        assert_eq!(
            &*asked.whole,
            parts.join("\n"),
            "verbatim text for Copy message"
        );
        assert!(asked.more);
        assert!(asked.excerpt.starts_with("  first\r\n    second"));
    }
}

/// Blank parts before a message's words stay in what Copy message copies.
/// They can fill the whole opening, and the entry still offers the rest.
/// The entry is named by its first part with words, and a message with no
/// words in any part makes no entry.
#[test]
fn leading_blank_parts_stay_and_a_message_of_blanks_alone_makes_no_entry() {
    let parts = ["", "   ", "\n", "Check the facts."];
    let rows = messages(vec![
        text("system-example", 1, "system", &parts),
        from_module("request-example", 2, &parts),
        text("system-blank", 3, "system", &["", "  "]),
        from_module("request-blank", 4, &[" ", "\n"]),
        text("reply-example", 5, "assistant", &["Received."]),
    ]);
    let (items, origins) = project(&rows, &run_reader());
    assert_eq!(kinds(&items), ["prompt", "prompt", "said"]);
    for (item, message) in items[..2].iter().zip(["system-example", "request-example"]) {
        let asked = prompt(item);
        assert_eq!(asked.id, format!("{message}:3"));
        assert_eq!(origins.get(&asked.id).map(String::as_str), Some(message));
        assert_eq!(&*asked.whole, parts.join("\n"));
        assert!(asked.excerpt.trim().is_empty(), "{:?}", asked.excerpt);
        assert!(asked.more);
    }
}

#[test]
fn a_prompt_of_many_short_parts_is_one_entry_bounded_across_its_parts() {
    let parts = [
        "Check each candidate fact.",
        "Abstain where it is already recorded.",
        "Answer in JSON.",
        "Name the fact's id.",
        "Keep the decisions in fact order.",
    ];
    let session = messages(vec![
        from_module("prompt", 1, &parts),
        text("answer", 2, "assistant", &["{\"decisions\":[]}"]),
    ]);
    let (items, origins) = project(&session, &run_reader());
    assert_eq!(kinds(&items), ["prompt", "said"]);
    let asked = prompt(&items[0]);
    assert_eq!(asked.id, "prompt:0");
    assert_eq!(asked.message, "prompt");
    assert_eq!(origins.get("prompt:0").map(String::as_str), Some("prompt"));
    assert_eq!(asked.excerpt, parts[..3].join("\n"));
    assert!(asked.more);
    assert_eq!(&*asked.whole, parts.join("\n"));
}

/// A standalone notice keeps its card. A message carried by a module
/// still names the Alfonso who wrote it.
#[test]
fn notices_and_carried_messages_keep_their_rows_in_a_run_transcript() {
    let mut notice = text("notice", 1, "user", &["It is 10:00."]);
    notice["notice"] = json!({"sender": "prefrontal"});
    let mut carried = text("carried", 2, "user", &["Please check the facts."]);
    carried["speaksFor"] = json!({"agentId": "agent_sample"});
    let session = messages(vec![
        notice,
        carried,
        text("answer", 3, "assistant", &["Checked."]),
    ]);
    let (items, _) = project(&session, &run_reader());
    assert_eq!(kinds(&items), ["arrivals", "message", "said"]);
    let Item::Arrivals(arrivals) = &items[0] else {
        unreachable!()
    };
    assert_eq!(arrivals.rows.len(), 1);
    assert_eq!(arrivals.rows[0].text, "It is 10:00.");
    assert!(matches!(
        arrivals.rows[0].from,
        Party::Mark(Mark::Notice, None)
    ));
}

/// Two replies containing only tool calls make one row of work. Each id finds that
/// row, and each entry in it keeps the message it came from, so the
/// second reply is found and opened by its own id although the row starts
/// with the first.
#[test]
fn a_row_of_two_replies_work_is_found_by_either_and_keeps_each_ones_id() {
    let call = |id: &str, ordinal: u64| {
        json!({"messageId": id, "ordinal": ordinal, "role": "assistant", "parts": [
            {"type": "tool", "tool": "bash", "status": "completed",
             "arguments": {"command": format!("echo {id}"), "description": format!("Echo {id}")}},
        ]})
    };
    let result = |id: &str, ordinal: u64| json!({"messageId": id, "ordinal": ordinal, "role": "tool", "parts": []});
    let session = messages(vec![
        from_module("prompt", 1, &["Check the facts."]),
        call("first", 2),
        result("first-result", 3),
        call("selected", 4),
        result("selected-result", 5),
        text("answer", 6, "assistant", &["Checked."]),
    ]);
    let (items, origins) = project(&session, &run_reader());
    assert_eq!(kinds(&items), ["prompt", "work", "said"]);
    let Item::Work { entries, .. } = &items[1] else {
        unreachable!()
    };
    let came_from: Vec<_> = entries
        .iter()
        .map(|entry| origins.get(entry.id()).map(String::as_str))
        .collect();
    assert_eq!(came_from, [Some("first"), Some("selected")]);
    let view = Level::Everything.view();
    let rows = rows(&items, &view, &HashMap::new(), false);
    let row_of = |message: &str| {
        rows.iter()
            .find(|row| row.represents(message, &origins))
            .map(|row| row.key.clone())
    };
    assert!(row_of("selected").is_some());
    assert_eq!(row_of("first"), row_of("selected"));
}
