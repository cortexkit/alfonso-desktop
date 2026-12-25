//! What a read-only reader of each kind shows of one chat. Only a run's
//! transcript opened from Analytics has entries for the system's
//! instructions and each module's prompt, and an `ask` names whom its chat
//! asks. Every id and word here is made up.

use alfonso_chat::rows::live::checked::read_at_every_cut;
use alfonso_core::wire::transcript::{Key, Message, page};
use serde_json::{Value, json};

use super::super::items::{Entry, Item, Mark, Party, Sign};
use super::super::subject::{Speaker, Subject};
use super::{Identity, Origins};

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
    alfonso_core::module_names::label("magic-context")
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

fn project(messages: &[Message], identity: &Identity) -> (Vec<Item>, Origins) {
    read_at_every_cut(messages, identity, &chat())
}

/// The subjects whose chats are read-only readers, each with the identity
/// it projects its chat under; only the first is a run's transcript.
fn readers() -> [(Subject, &'static str); 4] {
    [
        (
            Subject::Run {
                key: "runs-transcript:sample".into(),
                speaker: Speaker {
                    agent: None,
                    runner: "Model Runner".into(),
                    workload: None,
                },
            },
            "run",
        ),
        (Subject::Alfonso("agent_sample".into()), "chat"),
        (
            Subject::Step {
                key: "chart-step:sample".into(),
                agent: "agent_sample".into(),
                label: "Summary".into(),
            },
            "chart step",
        ),
        (
            Subject::work("agent_sample", "item_sample", &chat(), "worker"),
            "delegated work",
        ),
    ]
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

#[test]
fn only_a_runs_transcript_shows_the_prompts_as_entries() {
    for (subject, what) in readers() {
        let identity = subject.identity("Summary", &|_| None);
        assert_eq!(identity.prompts, what == "run", "{what}");
    }
}

/// A separate module message does not turn the preceding answer into
/// commentary, even in a chat that hides stretches of work.
#[test]
fn other_chats_show_both_notices_and_both_answers_without_system_instructions() {
    for (subject, what) in readers().into_iter().skip(1) {
        let (items, _) = project(&two_turns(), &subject.identity("Summary", &|_| None));
        assert_eq!(
            kinds(&items),
            ["arrivals", "said", "arrivals", "said"],
            "{what}"
        );
        for (index, body) in [
            (0, "List the confirmed facts."),
            (2, "Which facts are new?"),
        ] {
            let Item::Arrivals(arrivals) = &items[index] else {
                unreachable!()
            };
            assert_eq!(arrivals.rows.len(), 1, "{what}");
            let notice = &arrivals.rows[0];
            assert!(
                matches!(notice.from, Party::Mark(Mark::Notice, None)),
                "{what}"
            );
            assert_eq!(notice.subject.as_deref(), Some(module()), "{what}");
            assert_eq!(notice.text, body, "{what}");
        }
    }
}

/// The titles of the rows of `items`' `ask` calls, in order.
fn ask_titles(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| match entry {
            Entry::Call(call) if call.icon == Sign::Question => Some(call.title.as_str()),
            _ => None,
        })
        .collect()
}

/// A recorded chat that files two asks, read as each kind of transcript.
/// A worker's asks go to the Alfonso that launched it, by its name once
/// this computer knows it; an Alfonso's own chat, and a run of one from
/// Analytics, asked the person.
#[test]
fn an_asks_row_names_the_person_only_in_an_alfonsos_own_chat() {
    let recorded = page(include_bytes!(
        "../../../fixtures/phone-reader-simple-v8/01-newest-page.json"
    ))
    .expect("the page reads")
    .messages;
    let name_of = |id: &str| (id == "agent_clio").then(|| "Clio".to_owned());
    let run = |workload: &str| Subject::Run {
        key: "runs-transcript:sample".into(),
        speaker: Speaker {
            agent: Some("agent_clio".into()),
            runner: "Model Runner".into(),
            workload: Some(workload.into()),
        },
    };
    let step = Subject::Step {
        key: "chart-step:sample".into(),
        agent: "agent_clio".into(),
        label: "Summary".into(),
    };
    for (subject, title) in [
        (
            Subject::work("agent_clio", "item_sample", &chat(), "Mason"),
            "Asked Clio",
        ),
        (step, "Asked Clio"),
        (run("mason"), "Asked Clio"),
        (
            Subject::work("agent_elsewhere", "item_sample", &chat(), "Mason"),
            "Asked its Fonso",
        ),
        (Subject::Alfonso("agent_clio".into()), "Asked you"),
        (run("interactive"), "Asked you"),
    ] {
        let (items, _) = project(&recorded, &subject.identity("Summary", &name_of));
        assert_eq!(ask_titles(&items), [title, title], "{}", subject.key());
    }
}
