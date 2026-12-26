//! What setup says from CortexKit service 0.25.37 on.

use serde_json::{Value, json};

use super::super::state::SetupState;
use super::super::*;
use super::replay;

fn event(line: Value) -> Event {
    decode_line(line.to_string().as_bytes()).unwrap().event
}

fn protection(member: Option<Value>) -> Option<Protection> {
    let mut line = json!({"schema": SCHEMA, "seq": 1, "type": "summary",
        "settings_path": null, "log_path": null});
    if let Some(member) = member {
        line["settings_protection"] = member;
    }
    let Event::Summary(summary) = event(line) else {
        panic!("a summary with a member the app can't read is still one")
    };
    summary.settings_protection
}

#[test]
fn the_end_says_whether_settings_protection_is_on() {
    let end = |stdout: &str| replay(stdout).summary.unwrap().settings_protection;
    assert_eq!(
        end(fixture!(
            "ck-setup-stream-v1-0.25.37-pretag/protection-on.jsonl"
        )),
        Some(Protection::On)
    );
    for (stdout, reason) in [
        (
            fixture!("ck-setup-stream-v1-0.25.37-pretag/protection-nobody-to-ask.jsonl"),
            "Nobody can be asked on this computer yet.",
        ),
        (
            fixture!("ck-setup-stream-v1-0.25.37-pretag/protection-not-standard.jsonl"),
            "Agent Foundational Toolkit starts with settings that somebody added by hand.",
        ),
    ] {
        assert_eq!(end(stdout), Some(Protection::Off(Some(reason.into()))));
    }
    // A service that doesn't say, and a word from a later one.
    assert_eq!(end(fixture!("ck-setup-stream-v1/full-install.jsonl")), None);
    for member in [
        None,
        Some(Value::Null),
        Some(json!({"state": "half"})),
        Some(json!(1)),
    ] {
        assert_eq!(protection(member.clone()), None, "{member:?}");
    }
    assert_eq!(
        protection(Some(json!({"state": "off", "reason": " "}))),
        Some(Protection::Off(None))
    );
}

#[test]
fn a_question_names_its_headings_by_their_places() {
    let headings = |member: Option<Value>| {
        let mut line = json!({"schema": SCHEMA, "seq": 1, "type": "question", "id": 2,
            "kind": "operator_prompt", "title": "Two things", "body": ["First", "Second"],
            "choices": [], "selected": 0, "leave": "Not now"});
        if let Some(member) = member {
            line["headings"] = member;
        }
        let Event::Question(question) = event(line) else {
            panic!("a question with a member the app can't read is still one")
        };
        question.headings
    };
    assert_eq!(headings(Some(json!([0, 1]))), Some(vec![0, 1]));
    assert_eq!(headings(Some(json!([1, "2", -1]))), Some(vec![1]));
    assert_eq!(headings(Some(json!([]))), Some(Vec::new()));
    for member in [None, Some(Value::Null), Some(json!("1"))] {
        assert_eq!(headings(member.clone()), None, "{member:?}");
    }
}

/// The app has one row for a part: what setup says of it next replaces what it
/// said before, while setup stays at work on it.
#[test]
fn a_new_text_for_a_part_at_work_replaces_the_old_one() {
    let stdout = fixture!("ck-setup-stream-v1-0.25.37-pretag/operator-prompt-all-three.jsonl");
    let mut state = SetupState::default();
    let mut said = Vec::new();
    for line in stdout.lines() {
        state.apply(decode_line(line.as_bytes()));
        let parts = state.parts.iter();
        let mut rows = parts.filter(|part| part.plan.component == "operator_prompt");
        if let Some(part) = rows.next()
            && part.state == Some(PartState::Working)
            && said.last() != part.text.as_ref()
        {
            said.extend(part.text.clone());
        }
        assert!(rows.next().is_none());
    }
    assert_eq!(
        said,
        [
            "Waiting for the administrator's password.",
            "Installing bubblewrap. This can take a few minutes.",
        ]
    );
}

#[test]
fn an_update_that_fails_before_setup_ends_it_with_the_updates_error() {
    let state = replay(fixture!(
        "ck-setup-stream-v1-0.25.37-pretag/update-first-failed.jsonl"
    ));
    assert_eq!(state.failed_part().unwrap().plan.component, "claustrum");
    let error = state.error.as_ref().unwrap();
    assert_eq!(error.code.as_deref(), Some("download_failed"));
    assert!(state.confirmed());
}
