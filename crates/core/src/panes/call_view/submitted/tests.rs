use super::*;
use crate::panes::{
    call_dialog::{CallId, raw},
    call_view::{Body, choose},
};
use serde_json::json;

fn report(input: Value, receipt: Option<&str>) -> View {
    let part = serde_json::from_value(json!({
        "type": "tool", "tool": "submit_result", "arguments": input, "content": receipt,
    }))
    .unwrap();
    let raw = raw(
        &CallId {
            message: "report".into(),
            part: 0,
        },
        &part,
        None,
    )
    .unwrap();
    let Body::Built(view) = choose(
        &Call {
            part: &part,
            raw: &raw,
            author: None,
            record: None,
            detail: None,
            now: 0,
            zone: crate::clock::Zone::Local,
            reading_whole: false,
            runs: !crate::panes::call_dialog::has_ended(&part),
            counted: false,
            page_reading: false,
            name_of: &|_| None,
        },
        || None,
    ) else {
        panic!("the report has a view");
    };
    view
}

#[test]
fn full_report_reads_in_order_and_keeps_its_words() {
    let view = report(
        json!({
            "status":"completed", "confidence":95, "commit_sha":"ae245ba95739",
            "changed_files":["src/station.rs", "README.md"],
            "notes":["1. High — See `station.rs`.", "2. Medium — A sample is missing."],
            "least_confident":[{"path":"src/station.rs", "hunk_or_symbol":"read_gauge", "why":"Only the **coast** was checked."}],
            "mutation_evidence":[{"proof_id":"hold", "control":"Use the wrong clock", "outcome":"reddened"}, "A second **check** passed."],
            "verified":["`cargo test` passed."]
        }),
        Some("The station report was recorded."),
    );
    let head = view.head.unwrap();
    assert_eq!(head.title, "Submitted the result");
    assert_eq!(
        head.outcome.unwrap(),
        Outcome {
            label: "Completed".into(),
            tone: Tone::Muted,
            running: false
        }
    );
    assert!(
        matches!(&view.parts[0], Part::Facts(facts) if facts[0].words() == "Confidence 95" && facts[1].words() == "Commit: ae245ba9" && facts[1].copies.as_deref() == Some("ae245ba95739"))
    );
    assert_eq!(
        view.parts
            .iter()
            .filter_map(|part| match part {
                Part::Caption { label, facts, .. } => Some((label.as_str(), facts.as_slice())),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            ("Notes", &["2 notes".into()][..]),
            ("Changed files", &[]),
            ("Least confident", &[]),
            ("Mutation evidence", &[]),
            ("Verified", &[]),
            ("Output", &[]),
        ]
    );
    assert_eq!(
        view.parts
            .iter()
            .filter_map(|part| match part {
                Part::Words { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            "1. High — See `station.rs`.",
            "2. Medium — A sample is missing.",
            "src/station.rs · read_gauge\n\nOnly the **coast** was checked.",
            "A second **check** passed.",
            "`cargo test` passed.",
        ]
    );
    assert!(
        matches!(&view.parts[5], Part::Rows(rows) if rows[0] == Row { label: "station.rs".into(), detail: Some("src".into()), state: None } && rows[1].label == "README.md" && rows[1].detail.is_none())
    );
    assert!(
        matches!(&view.parts[9], Part::Table { rows, refusal: None } if rows == &[field("proof_id", "hold"), field("control", "Use the wrong clock"), field("outcome", "reddened")])
    );
    assert!(
        matches!(view.parts.last(), Some(Part::Output { text, format: Format::Literal, .. }) if text == "The station report was recorded.")
    );
}

#[test]
fn empty_report_hides_arrays_and_empty_strings() {
    let view = report(
        json!({
            "status":"blocked", "confidence":null, "commit_sha":"", "changed_files":[],
            "notes":[], "least_confident":[], "mutation_evidence":[], "verified":[],
            "sample_extension":[], "empty_extension":"",
        }),
        None,
    );
    assert_eq!(
        view.head.as_ref().unwrap().outcome.as_ref().unwrap().tone,
        Tone::Warning
    );
    assert_eq!(
        view.copy_text().as_deref(),
        Some("No commit"),
        "an empty report should only show No commit"
    );
    assert!(
        matches!(view.parts.as_slice(), [Part::Facts(facts)] if facts.len() == 1 && facts[0].copies.is_none())
    );
}

#[test]
fn report_keeps_new_fields_as_plain_fields_after_the_result() {
    let view = report(
        json!({
            "status":"Delivered in part", "notes":["The gauge was unplugged."],
            "weather_station":"coast", "readings":[1,2]
        }),
        None,
    );
    let outcome = view.head.as_ref().unwrap().outcome.as_ref().unwrap();
    assert_eq!(outcome.label, "Delivered in part");
    assert_eq!(outcome.tone, Tone::Muted);
    assert!(
        matches!(view.parts.as_slice(), [Part::Facts(commit), Part::Caption { .. }, Part::Words { .. }, Part::Facts(extra), Part::Caption { label, .. }, Part::Output { text, format: Format::Json, .. }] if commit[0].text == "No commit" && extra[0].words() == "weather_station: coast" && label == "readings" && text == "[1,2]")
    );
}

#[test]
fn failed_or_error_report_has_a_danger_outcome() {
    for word in ["failed", "error"] {
        let view = report(json!({ "status":word }), None);
        assert_eq!(view.head.unwrap().outcome.unwrap().tone, Tone::Danger);
    }
}
