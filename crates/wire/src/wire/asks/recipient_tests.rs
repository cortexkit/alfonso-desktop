//! Questions that another Fonso has instead of the person, from Agent Coordination's
//! recordings (`fixtures/ask-recipient-v1`).

use serde_json::json;

use super::*;
use crate::wire::tool_display;

fn sample(name: &str) -> Value {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ask-recipient-v1"
    );
    let bytes = std::fs::read(std::path::Path::new(dir).join(name)).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&sample(name)["reply"]).unwrap()
}

fn read(name: &str) -> (Ask, Closing) {
    closed(&reply(name)).unwrap().unwrap()
}

fn row_of(name: &str) -> Value {
    sample(name)["reply"]["result"].clone()
}

fn ada() -> Recipient {
    Recipient {
        agent: Some("agent_bbbbbbbb".into()),
        name: Some("Ada".into()),
    }
}

#[test]
fn every_read_of_an_ask_says_who_has_it() {
    for (name, id) in [
        ("get-open.json", "ask_hire"),
        ("get-answered.json", "ask_hire"),
        ("get-ended.json", "ask_ended"),
        ("get-person.json", "ask_person"),
    ] {
        let sent = &sample(name)["request"];
        assert_eq!(sent["method"], Op::CoreAskGet.name(), "{name}");
        assert_eq!(sent["params"], get_params(id), "{name}");
    }
}

#[test]
fn an_ask_with_another_fonso_reads_whole_as_open_answered_and_ended() {
    let (open, closing) = read("get-open.json");
    assert_eq!(closing, Closing::WithFonso);
    assert_eq!(open.recipient, Some(ada()));
    assert_eq!(open.q, "Should I continue?");
    assert_eq!(open.context.as_deref(), Some("Checks are green."));
    let labels: Vec<_> = open
        .options
        .iter()
        .map(|one| (&*one.label, one.rec))
        .collect();
    assert_eq!(labels, [("Continue", true), ("Wait", false)]);

    let (answered, closing) = read("get-answered.json");
    let by_ada = Closing::Answered {
        at: 2000,
        delivered: false,
    };
    assert_eq!((closing, answered.recipient), (by_ada, Some(ada())));
    assert_eq!(answered.answer.as_deref(), Some("Continue"));

    let (ended, closing) = read("get-ended.json");
    let cancelled = Closing::Cancelled {
        at: 2000,
        cause: None,
    };
    assert_eq!((closing, ended.recipient), (cancelled, Some(ada())));
}

/// The Fonso passed it on: no recipient, and its note is the end of the context.
#[test]
fn an_ask_that_was_passed_on_is_an_ordinary_one_of_the_persons() {
    let row = row(row_of("get-person.json")).unwrap();
    assert!(!row.settled);
    assert_eq!(row.ask.recipient, None);
    let context = row.ask.context.unwrap();
    assert!(
        context.ends_with("Please decide whether Birch should continue."),
        "{context}"
    );
    assert!(
        closed(&reply("get-person.json")).is_err(),
        "it hasn't ended"
    );
}

/// What a service older than the member answers, which says nothing of who has it.
#[test]
fn an_answer_of_nothing_is_an_ask_no_longer_kept() {
    assert_eq!(closed(&reply("get-without-member.json")).unwrap(), None);
}

#[test]
fn an_unknown_kind_of_recipient_reads_as_another_fonso_without_a_name() {
    for recipient in [
        json!({"kind": "team", "teamId": "team_1", "name": "Bakers"}),
        json!({"kind": "agent"}),
        json!({"kind": "agent", "agentId": 7, "name": " "}),
        json!({}),
        json!("somebody"),
    ] {
        let mut reply = sample("get-open.json")["reply"].clone();
        reply["result"]["recipient"] = recipient.clone();
        let read = closed(&serde_json::to_vec(&reply).unwrap());
        let (ask, closing) = read.unwrap().unwrap();
        assert_eq!(closing, Closing::WithFonso, "{recipient}");
        assert_eq!(ask.recipient, Some(Recipient::default()), "{recipient}");
    }
}

/// Even if a list of the asks waiting on the person had one that another Fonso has, it
/// would count nowhere: every badge, notification and row comes from this list.
#[test]
fn an_ask_with_another_fonso_never_waits_on_the_person() {
    let rows = [row_of("get-open.json"), row_of("get-person.json")];
    let (rows, unreadable) =
        pending(&serde_json::to_vec(&json!({"result": rows})).unwrap()).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let mut asks = Asks::default();
    asks.apply(Update::All { rows, at: None });
    let waiting: Vec<_> = asks
        .waiting()
        .iter()
        .map(|row| row.ask.id.clone())
        .collect();
    assert_eq!(waiting, ["ask_person"]);
    assert_eq!(asks.computer_of("ask_hire"), None);
}

/// A row's title must not depend on the answer as it arrives. The newer
/// views keep the recipient and answer inside a fixed slot instead.
#[test]
fn the_tool_views_of_ask_are_read() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ask-recipient-v1/tool-views-ask-v1"
    );
    let names = std::fs::read_dir(dir).unwrap();
    let names = names.map(|file| file.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.filter(|name| name.ends_with(".json")).collect();
    names.sort();
    assert_eq!(names.len(), 19);
    for file in ["tp1-8b330659.json", "tp2-8b330659.json"] {
        assert!(names.iter().any(|name| name == file));
    }
    let input = json!({"question": "Should I continue?", "options": ["Continue", "Wait"]});
    let view = json!({
        "call": {"phase": "answered"},
        "record": sample("record-open.json"),
        "completion": sample("record-completed.json"),
        "start": null,
    });
    let draws = |file: &str, part: &str| {
        let document = &sample(&format!("tool-views-ask-v1/{file}"))["template"][part];
        let served = json!({"result": {"template": document}});
        let digest = tool_display::template_digest(document);
        let template = tool_display::template(&serde_json::to_vec(&served).unwrap(), &digest)
            .unwrap_or_else(|error| panic!("{file} {part}: {error:?}"));
        let drawn =
            tool_display::evaluate(&template, input.clone(), view.clone(), vec![], 0, "UTC");
        drawn.map(|tree| format!("{tree:?}"))
    };
    for name in &names {
        let page = draws(name, "page").unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(page.contains("ask_hire"), "{name}");
        let row = draws(name, "row").unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(row.contains("Should I continue?"), "{name}");
        let title = match name.as_str() {
            "tp1-030bdd05.json" | "tp2-030bdd05.json" => "Asked you",
            _ => "Asked a question",
        };
        assert!(row.contains(title), "{name}: {row}");
    }
}
