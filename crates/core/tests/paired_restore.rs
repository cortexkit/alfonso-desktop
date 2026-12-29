//! Connected Devices forwards the service's list of local recovery actions.
//! The paired report can show the same progress without offering those actions.

use alfonso_core::{panes::backup::replacement::Report, wire::restore_run::paired};
use serde_json::Value;

#[test]
fn paired_status_keeps_the_checklist_but_never_offers_local_recovery() {
    let cases: Vec<Value> = serde_json::from_slice(include_bytes!(
        "../../../fixtures/restore-status-v1/cases.json"
    ))
    .unwrap();
    let mut read = Vec::new();
    for case in &cases {
        if case["request"]["method"] != "callosum.restore_read" {
            continue;
        }
        let name = case["case"].as_str().unwrap();
        read.push(name);
        let body = &case["response"];
        let snapshot = paired(&serde_json::to_vec(body).unwrap()).unwrap();
        let report = Report::from_snapshot(&snapshot);
        if name == "empty" {
            assert!(report.is_none());
            continue;
        }
        let report = report.unwrap();
        assert_eq!(report.computer, "Fern Study");
        assert!(report.actions.is_empty(), "{name}");
        if let Some(run) = &snapshot.run {
            assert!(!body["run"]["can"].as_array().unwrap().is_empty());
            assert_eq!(report.rows.len(), 2);
            assert_eq!(report.rows.len(), run.modules.len());
            assert_eq!(report.rows[1].complete, name == "partial-with-todo");
            assert!(snapshot.finished().is_none());
        } else {
            assert_eq!(name, "done");
            assert_eq!(report.rows.len(), 1);
            assert!(snapshot.finished().is_some());
        }
        if name == "running" {
            assert!(snapshot.todo.is_none());
            continue;
        }
        let todo = snapshot.todo.as_ref().unwrap();
        let run = snapshot
            .run
            .as_ref()
            .map(|r| &r.run)
            .unwrap_or_else(|| &snapshot.finished().unwrap().0.run);
        assert_eq!(&todo.run, run);
        let [task] = todo.rows.as_slice() else {
            panic!("expected one task")
        };
        assert_eq!(task.id, "todo_1");
        assert_eq!(task.code, "switch_on");
        assert_eq!(task.group, "settings");
        assert_eq!(task.values["count"], 3);
        assert!(!task.done);
    }
    assert_eq!(read, ["empty", "running", "partial-with-todo", "done"]);
}
