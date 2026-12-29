use alfonso_wire::wire::answer_history;
use serde_json::Value;

fn history(reply: &Value, effects: &[&str]) {
    let records = reply["result"]["entries"].as_array().unwrap();
    let (page, omitted) = answer_history::page(&serde_json::to_vec(reply).unwrap()).unwrap();
    assert!(omitted.is_empty(), "{omitted:?}");
    assert_eq!(page.entries.len(), effects.len());
    assert_eq!(records.len(), effects.len());
    let mut unmarked = reply.clone();
    for (i, (entry, was)) in page.entries.iter().zip(effects).enumerate() {
        assert_eq!(entry.kind, "permission_removed");
        assert_eq!(records[i]["was"], *was);
        assert_eq!(records[i]["summary"], entry.summary);
        assert_eq!(
            entry.answer,
            if *was == "allow" {
                "Revoked"
            } else {
                "Removed"
            }
        );
        unmarked["result"]["entries"][i]
            .as_object_mut()
            .unwrap()
            .remove("was")
            .unwrap();
    }
    let (old, omitted) = answer_history::page(&serde_json::to_vec(&unmarked).unwrap()).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(old, page);
}

#[test]
fn a_new_removal_member_does_not_hide_the_served_answer() {
    let file: Value = serde_json::from_str(include_str!(
        "../../../fixtures/answer-history-v1.4-pretag/removed.json"
    ))
    .unwrap();
    let step = file["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["story"] == "the removals")
        .unwrap();
    history(&step["reply"], &["deny", "allow", "allow"]);
    for (name, was) in [
        ("plugin-off", "allow"),
        ("denial-removed", "deny"),
        ("ability-reduced", "allow"),
        ("duplicate-permission", "allow"),
        ("repeat", "allow"),
        ("server-removed", "allow"),
        ("without-by", "allow"),
    ] {
        let path = format!("../../fixtures/approvals-history-removals-v1/{name}.json");
        let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        history(&file["history"]["reply"], &[was]);
    }
}

/// What the person set on a page by themselves is their choice; what they said
/// to a request is their answer.
#[test]
fn a_permission_given_or_taken_away_on_a_page_is_a_choice() {
    let read = |path: &str| {
        let path = format!("../../fixtures/{path}");
        let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let (page, omitted) =
            answer_history::page(&serde_json::to_vec(&file["history"]["reply"]).unwrap()).unwrap();
        assert!(omitted.is_empty(), "{omitted:?}");
        page.entries
    };
    for (name, kinds) in [
        ("plugin-on", &["permission_given"][..]),
        ("server-added", &["permission_given"]),
        ("denial-here", &["denial_given"]),
        ("denial-everywhere-without-by", &["denial_given"]),
        ("ends-with-holder", &["permission_given"]),
        ("calendar-swap", &["permission_removed", "permission_given"]),
        ("more-choices", &["permission_given"]),
    ] {
        let entries = read(&format!("approvals-history-given-v1/{name}.json"));
        let found: Vec<_> = entries.iter().map(|entry| entry.kind.as_str()).collect();
        assert_eq!(found, kinds, "{name}");
        for entry in &entries {
            assert!(entry.is_choice(), "{name}");
            assert!(
                !entry.summary.is_empty() && !entry.answer.is_empty(),
                "{name}"
            );
        }
    }
    let worker = &read("approvals-history-given-v1/ends-with-holder.json")[0];
    assert_eq!(worker.answer, "Allowed");
    let denial = read("approvals-history-removals-v1/denial-removed.json");
    assert!(denial.iter().all(answer_history::Entry::is_choice));

    let mut asked = worker.clone();
    asked.kind = "permission_answered".into();
    assert!(
        !asked.is_choice(),
        "an unknown kind is an answer to a request"
    );
}

#[test]
fn tagged_permission_histories_keep_every_entry() {
    for (folder, names) in [
        (
            "approvals-history-given-v1.2",
            &[
                "calendar-swap",
                "commands",
                "denial-everywhere-without-by",
                "denial-here",
                "ends-with-holder",
                "more-choices",
                "plugin-on",
                "server-added",
            ][..],
        ),
        (
            "approvals-history-removals-v1.1",
            &[
                "ability-reduced",
                "denial-removed",
                "duplicate-permission",
                "plugin-off",
                "repeat",
                "server-removed",
                "without-by",
            ],
        ),
    ] {
        for name in names {
            let path = format!("../../fixtures/{folder}/{name}.json");
            let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let reply = &file["history"]["reply"];
            let (page, omitted) =
                answer_history::page(&serde_json::to_vec(reply).unwrap()).unwrap();
            assert!(omitted.is_empty(), "{path}: {omitted:?}");
            let entries = reply["result"]["entries"].as_array().unwrap();
            assert_eq!(page.entries.len(), entries.len(), "{path}");
            for (record, entry) in entries.iter().zip(&page.entries) {
                assert_eq!(entry.summary, record["summary"], "{path}");
                assert_eq!(entry.answer, record["choice"]["answer"], "{path}");
            }
        }
    }
    let path = "../../fixtures/approvals-history-removals-v1.1/refusals.json";
    let files: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(!files.is_empty());
    for file in files {
        let (page, omitted) =
            answer_history::page(&serde_json::to_vec(&file["history"]["reply"]).unwrap()).unwrap();
        assert!(omitted.is_empty() && page.entries.is_empty());
    }
}

#[test]
fn tagged_filed_settings_answers_keep_the_recorded_history() {
    for name in [
        "own-file",
        "own-file-with-decline-does",
        "service-settings",
        "service-settings-with-decline-does",
        "project-file",
        "project-file-with-decline-does",
        "program-before-write",
    ] {
        let path = format!("../../fixtures/config-plan-filed-v1.1/{name}.json");
        let sample: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for answer in sample["answers"].as_array().unwrap() {
            let reply = &answer["history"]["reply"];
            let (page, omitted) =
                answer_history::page(&serde_json::to_vec(reply).unwrap()).unwrap();
            assert!(omitted.is_empty(), "{path}: {omitted:?}");
            let entries = reply["result"]["entries"].as_array().unwrap();
            assert_eq!(page.entries.len(), entries.len(), "{path}");
            for (record, entry) in entries.iter().zip(&page.entries) {
                assert_eq!(entry.summary, record["summary"], "{path}");
                assert_eq!(entry.answer, record["choice"]["answer"], "{path}");
            }
        }
    }
}
