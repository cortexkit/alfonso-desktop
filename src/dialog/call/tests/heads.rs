//! A call reached by stepping through the dialog, or opened again through
//! history, has the same head as when it opens from its own row in the chat.

use alfonso_core::{panes::call_view, wire::transcript::Message};
use rune::Key;
use serde_json::{Value, json};

use super::{FIRST, Heading, SECOND, hit, opened, press, reached, window_with_message};
use crate::chat::tools;

/// A read that went well, then a command that failed.
fn reading_then_failing() -> Message {
    serde_json::from_value(
        json!({"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[
            {"type":"tool","tool":"read","status":"completed","input":{"path":"north.csv"},
                "startedAtMs":1_000,"finishedAtMs":1_026},
            {"type":"tool","tool":"bash","status":"error","isError":true,
                "input":{"command":"./print-station south","description":"Print the south station"},
                "content":"no such station","startedAtMs":2_000,"finishedAtMs":2_040},
        ]}),
    )
    .unwrap()
}

/// The words a head draws and whether it draws them as a failure. Its icon
/// is compared apart, by identity.
fn said(heading: &Heading) -> String {
    format!(
        "{:?} {:?} {:?} failed: {}",
        heading.title, heading.subtitle, heading.trailing, heading.failed
    )
}

#[test]
fn a_failed_call_stepped_to_or_opened_again_is_headed_as_its_row_heads_it() {
    let mut rt = window_with_message((1180., 800.), reading_then_failing());
    hit(&mut rt, SECOND);
    let from_row = opened(&rt).heading.clone();
    assert!(from_row.failed, "the failed call's row says it failed");
    press(&mut rt, Key::Escape);
    hit(&mut rt, FIRST);
    press(&mut rt, Key::Right);
    assert_eq!(opened(&rt).id.part, 1, "the step reached the failed call");
    let stepped = &opened(&rt).heading;
    assert_eq!(
        said(stepped),
        said(&from_row),
        "the failed call is headed otherwise when stepped to"
    );
    assert!(std::ptr::eq(stepped.icon, from_row.icon));
    // Opened again as Back or Forward opens it.
    let (chat, id) = (opened(&rt).chat.clone().unwrap(), opened(&rt).id.clone());
    press(&mut rt, Key::Escape);
    rt.update(|s, tx| assert!(super::super::reopen_stored(s, &chat, &id, tx)));
    super::settle(&mut rt, 2);
    assert_eq!(
        said(&opened(&rt).heading),
        said(&from_row),
        "the failed call is headed otherwise when opened again through history"
    );
}

fn assert_keeper_words(sample: &str, title: &str, working: &str) {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let input = sample["arguments"].as_object().unwrap();
    let reply = sample["reply"].as_str().unwrap();
    let language = sentences::Language::English;
    let row = tools::row(
        "ctx_memory",
        input,
        &tools::AskTo::Person,
        &|_| None,
        language,
    );
    assert_eq!(row.title, title, "keeper tool row title");
    assert_eq!(
        tools::doing(
            "ctx_memory",
            &row,
            &tools::sum("ctx_memory", input),
            language
        ),
        working
    );

    let message = serde_json::from_value(json!({
        "messageId": "dialog-step", "ordinal": 7, "role": "assistant", "parts": [{
            "type": "tool", "tool": "ctx_memory", "status": "completed",
            "input": input, "content": reply
        }]
    }))
    .unwrap();
    let mut rt = window_with_message((1180., 800.), message);
    hit(&mut rt, FIRST);
    reached(&mut rt, |rt| {
        matches!(opened(rt).view(&rt.state), call_view::Body::Built(_))
    });
    let detail = opened(&rt);
    assert_eq!(detail.heading.title, title);
    let call_view::Body::Built(view) = detail.view(&rt.state) else {
        panic!("the detail should draw a body for the tool call");
    };
    assert!(
        view.head.is_none(),
        "the body doesn't replace the row's title"
    );
    assert!(view.parts.iter().any(|part| matches!(part,
        call_view::Part::Facts(facts) if facts.iter().any(|fact|
            fact.label.as_deref() == Some("content") && fact.text.is_empty())
    )));
    assert!(view.parts.iter().any(|part| matches!(part,
        call_view::Part::Output { text, .. } if text == &sample["arguments"]["ids"].to_string()
    )));
    assert!(view.parts.iter().any(|part| matches!(part,
        call_view::Part::Output { text, .. } if text == reply
    )));
}

#[test]
fn accepting_a_proposed_memory_change_names_the_action_without_reshaping_the_detail() {
    assert_keeper_words(
        include_str!("../../../../fixtures/mc-user-commands-samples-v10/keeper-accept.json"),
        "Accept a proposed memory change",
        "Accepting a proposed memory change",
    );
}

#[test]
fn keeping_a_memory_unchanged_names_the_action_without_reshaping_the_detail() {
    assert_keeper_words(
        include_str!("../../../../fixtures/mc-user-commands-samples-v10/keeper-keep.json"),
        "Keep a memory unchanged",
        "Keeping a memory unchanged",
    );
}
