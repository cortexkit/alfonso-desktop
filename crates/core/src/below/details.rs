//! Tests of `crate::wire::details` that need a page: its words, rows or controls.

use crate::wire::details::work_row;
use serde_json::Value;

#[test]
fn work_routes_the_chat_by_harness_but_keeps_the_context_runner() {
    use crate::panes::work_side::{Opening, Worker, opening};
    for harness in ["antigravity", "opencode2", "pi", "claude-code"] {
        let session = serde_json::json!({"runner":"thalamus-harness", "harness":harness, "session":"worker-chat"});
        for kind in ["mason", "sidekick"] {
            let mut row =
                serde_json::json!({"kind":kind,"id":"work","title":"Recorder","status":"done"});
            if kind == "mason" {
                row["session"] = session.clone();
            } else {
                row["executions"] = serde_json::json!([session]);
            }
            let item = work_row(&row, false).unwrap();
            let Some(Opening::Transcript(opened)) = opening(&item) else {
                panic!("missing {kind} transcript");
            };
            let chat = opened.readable_session().unwrap();
            assert_eq!(
                chat,
                &(harness.to_owned(), "worker-chat".to_owned()),
                "{kind}"
            );
            let worker = Worker::from_work(&opened).unwrap();
            assert_eq!(&worker.key, chat);
            let context = worker.context_session();
            assert_eq!(context.harness, harness);
            assert_eq!(context.runner, "thalamus-harness");
            assert_eq!(context.session, "worker-chat");
        }
    }
}

#[test]
fn an_accounting_execution_cannot_stand_in_for_an_unregistered_mason_chat() {
    let reply: Value =
        serde_json::from_str(fixture!("agent-details-v1/no-session-work.json")).unwrap();
    let work = work_row(&reply["reply"]["result"]["work"][0], false).unwrap();
    assert_eq!(work.executions.len(), 1);
    assert!(work.session.is_none());
    assert!(crate::panes::work_side::opening(&work).is_none());
}
