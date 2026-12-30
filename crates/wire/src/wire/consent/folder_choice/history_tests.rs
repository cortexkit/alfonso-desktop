use serde_json::Value;

use super::{Entry, page};

#[test]
fn recorded_folder_answer_history_names_the_permission_once() {
    let answers: Value = serde_json::from_str(fixture!("folder-choice-v1/answers.json")).unwrap();
    for (story, folder) in [
        (
            "narrower",
            "~/Work/orchard/plans/2027/may/week-two-inventory-archive",
        ),
        ("suggested", "~/Work/orchard"),
        ("wider", "~/Work"),
    ] {
        let recording = &answers[story];
        let reply = &recording["history"]["reply"];
        let id = recording["answer"]["request"]["params"]["elicitationId"]
            .as_str()
            .unwrap();
        let recorded = reply["result"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        let (history, skipped) = page(reply.to_string().as_bytes()).unwrap();
        assert!(skipped.is_empty(), "{story}: {skipped:?}");
        let row = history.entries.iter().find(|row| row.id == id).unwrap();
        assert!(row.standing);
        assert_eq!(row.answer, recorded["choice"]["answer"]);
        assert!(row.details.is_empty());
        assert!(row.answer_label.is_none(), "the full Covers fact is enough");
        let covers = row
            .facts
            .iter()
            .find(|fact| fact.label == "Covers")
            .unwrap();
        assert_eq!(covers.value, format!("{folder} and everything in it"));
    }
}

fn older_tool_row(recording: &str) -> Entry {
    let recording: Value = serde_json::from_str(recording).unwrap();
    recording["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|step| {
            let (page, _) = page(step["reply"].to_string().as_bytes()).ok()?;
            page.entries.into_iter().find(|row| row.id == "acc_9")
        })
        .unwrap()
}

#[test]
fn folder_history_keeps_specific_older_permissions_but_does_not_repeat_the_answer() {
    let generic = older_tool_row(fixture!("answer-history-v1.1/pages.json"));
    assert_eq!(generic.answer, "Allowed for this task");
    assert!(generic.answer_label.is_none());

    let file = older_tool_row(fixture!("answer-history-v1.4-pretag/pages.json"));
    assert_eq!(file.answer, "Always allowed");
    assert_eq!(
        file.answer_label.as_deref(),
        Some("Always allow changes to plan.md")
    );
}
