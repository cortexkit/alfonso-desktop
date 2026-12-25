//! One piece of delegated work from Prefrontal, independent of any loaded page.

mod lookups;
pub use lookups::{Lookup, WorkLookups};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::CallError;

use super::{Op, call_options, conn::Conn, decode, describe_core, details};
use crate::model::Work;

#[derive(Serialize)]
pub struct Request<'a> {
    pub id: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub work: Work,
    pub owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Found(Box<Found>),
    NotFound,
    Failed(String),
}

#[derive(Deserialize)]
struct Owner {
    // Only the single-row read names the agent that delegated the work.
    // Prefrontal omits it when no agent launched the work; treat null the same.
    #[serde(default, rename = "ownerAgentId")]
    agent: Option<String>,
}

pub async fn read(conn: &Conn, request: &Request<'_>) -> Outcome {
    let result = conn.call(Op::CoreWorkRow, request, call_options()).await;
    reply(result)
}

fn found(bytes: &[u8]) -> Result<Found, String> {
    let row: Value = decode(bytes).map_err(|error| error.to_string())?;
    let owner = Owner::deserialize(&row).map_err(|error| error.to_string())?;
    Ok(Found {
        work: details::work_row(&row, false)?,
        owner: owner.agent,
    })
}

pub fn reply(result: Result<Vec<u8>, CallError>) -> Outcome {
    match result {
        Ok(bytes) => match found(&bytes) {
            Ok(row) => Outcome::Found(Box::new(row)),
            Err(reason) => {
                crate::log_line!("work.row: {reason}");
                Outcome::Failed(
                    concat!(
                        crate::module_name!(PREFRONTAL),
                        " sent an answer this app can’t read."
                    )
                    .into(),
                )
            }
        },
        Err(CallError::Module(ref refusal)) if refusal.code == "not_found" => Outcome::NotFound,
        Err(error) => Outcome::Failed(describe_core(&error, "this work item", false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = include_str!("../../../../fixtures/work-row-v1/worker-by-item.json");

    fn sample(capture: &str) -> Value {
        let capture: Value = serde_json::from_str(capture).unwrap();
        let (_, _, body) = super::super::request(
            Op::CoreWorkRow,
            &Request {
                id: capture["request"]["params"]["id"].as_str().unwrap(),
            },
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            capture["request"]
        );
        capture["reply"].clone()
    }

    fn ok(reply: &Value) -> Box<Found> {
        let Outcome::Found(row) = super::reply(Ok(serde_json::to_vec(reply).unwrap())) else {
            panic!("the captured reply did not open a row");
        };
        row
    }

    #[test]
    fn work_row_decodes_each_tagged_success_and_its_execution_identity() {
        let worker = ok(&sample(ITEM));
        assert_eq!(worker.work.spend_limit, None);
        assert_eq!(worker.work.id, "wi_bg_native");
        assert_eq!(
            worker.work.executions[0].execution_id.as_deref(),
            Some("bg_native")
        );
        assert_eq!(
            worker,
            ok(&sample(include_str!(
                "../../../../fixtures/work-row-v1/worker-by-execution.json"
            )))
        );

        let sidekick = ok(&sample(include_str!(
            "../../../../fixtures/work-row-v1/sidekick-by-request.json"
        )));
        assert_eq!(sidekick.work.id, "sk_research");
        assert_eq!(sidekick.work.executions[0].execution_id, None);
        assert_eq!(sidekick.work.tasks()[0].key.1, "alfonso:sidekick-lead");
        assert_eq!(
            sidekick.work.tasks()[0].label,
            "Find the design constraints for the agent page."
        );

        let consult = ok(&sample(include_str!(
            "../../../../fixtures/work-row-v1/athena-consult.json"
        )));
        assert_eq!(consult.work.run.as_deref(), Some("ct_athena"));
        assert_eq!(
            consult.work.executions[0].run_ids,
            ["run-sid-consult-classify"]
        );
        assert_eq!(consult.work.executions[0].execution_id, None);
    }

    #[test]
    fn a_spending_limit_pause_reads_on_a_work_row_with_or_without_a_card() {
        for (record, card) in [
            (
                include_str!("../../../../fixtures/work-row-v1/spend-limit-with-card.json"),
                Some("example-card"),
            ),
            (
                include_str!("../../../../fixtures/work-row-v1/spend-limit-no-card.json"),
                None,
            ),
        ] {
            let found = ok(&sample(record));
            assert_eq!(found.work.paused, None);
            let pause = found
                .work
                .spend_limit
                .as_ref()
                .expect("the spending limit in work.row");
            assert_eq!(pause.card_id.as_deref(), card);
            assert_eq!(pause.limit.id.as_deref(), Some("example-project"));
        }
    }

    #[test]
    fn work_row_sidekick_tasks_are_numbered_and_keep_their_session_keys() {
        let reply = sample(include_str!(
            "../../../../fixtures/work-row-v1/sidekick-task-retries.json"
        ));
        let long = reply["result"]["executions"][0]["label"].as_str().unwrap();
        assert_eq!(long.chars().count(), 300);
        let retries = ok(&reply);
        assert_eq!(retries.work.id, "sk_release_demo");
        let tasks = retries.work.tasks();
        assert_eq!(tasks.len(), 4);
        assert_eq!(
            tasks
                .iter()
                .map(|task| task.label.as_str())
                .collect::<Vec<_>>(),
            [
                format!("1. {long}").as_str(),
                format!("1. {long} · attempt 2").as_str(),
                "2. Find tests for the paged work list.",
                "3. staged",
            ]
        );
        assert_eq!(
            tasks.iter().map(|task| task.released).collect::<Vec<_>>(),
            [true, false, false, false]
        );
        assert_eq!(
            tasks
                .iter()
                .map(|task| (task.key.0.as_str(), task.key.1.as_str()))
                .collect::<Vec<_>>(),
            [
                ("broca", "alfonso:sidekick-map-first"),
                ("broca", "alfonso:sidekick-map-retry"),
                ("broca", "alfonso:sidekick-explore-list"),
                ("broca", "alfonso:sidekick-review-staged"),
            ]
        );
    }

    #[test]
    fn work_row_sidekick_attempts_follow_task_positions_not_labels() {
        let mut reply = sample(include_str!(
            "../../../../fixtures/work-row-v1/sidekick-task-retries.json"
        ));
        let executions = reply["result"]["executions"].as_array_mut().unwrap();
        executions[0]["label"] = "Map the work list".into();
        executions[1]["label"] = "Map the work list again".into();
        executions[2]["label"] = "Map the work list".into();
        executions[3]["task"] = 1.into();
        let row = ok(&reply);
        let tasks = row.work.tasks();
        assert_eq!(tasks[1].label, "1. Map the work list again · attempt 2");
        assert_eq!(tasks[2].label, "2. Map the work list");
        assert_eq!(tasks[3].label, "1. staged · attempt 3");
    }

    #[test]
    fn work_row_sidekick_without_task_positions_still_counts_repeated_labels() {
        let mut reply = sample(include_str!(
            "../../../../fixtures/work-row-v1/sidekick-by-request.json"
        ));
        let row = reply["result"].as_object_mut().unwrap();
        // The captured call names just one session. Let the row offer its
        // execution list instead, with a second session for the same task.
        row.remove("session");
        let executions = row.get_mut("executions").unwrap().as_array_mut().unwrap();
        let mut retry = executions[0].clone();
        retry["session"] = "alfonso:sidekick-lead-retry".into();
        executions.push(retry);
        let row = ok(&reply);
        let tasks = row.work.tasks();
        let legacy = "Repository worktree: /fixture/repo Find the design constraints for the agent page. Cite the files you read.";
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].label, legacy);
        assert_eq!(tasks[1].label, format!("{legacy} · attempt 2"));
        assert!(tasks.iter().all(|task| !task.released));
    }

    #[test]
    fn work_row_distinguishes_missing_work_from_a_refused_read() {
        let refusal = |fixture| {
            let error = serde_json::from_value(sample(fixture)).unwrap();
            reply(Err(CallError::Module(error)))
        };
        assert_eq!(
            refusal(include_str!(
                "../../../../fixtures/work-row-v1/not-found.json"
            )),
            Outcome::NotFound
        );
        assert_eq!(
            refusal(include_str!(
                "../../../../fixtures/work-row-v1/refused-non-operator.json"
            )),
            Outcome::Failed("This computer didn’t let this app read this work item.".into())
        );
    }

    #[test]
    fn work_row_names_the_agent_that_delegated_the_work() {
        // A worker names the agent that launched it.
        assert_eq!(ok(&sample(ITEM)).owner.as_deref(), Some("agent_aaaaaaaa"));

        // A campaign's slice names the campaign's owner. In this sample the
        // owner is a different agent from the one that launched the slice.
        let slice = ok(&sample(include_str!(
            "../../../../fixtures/work-row-v1/campaign-slice-by-item.json"
        )));
        assert_eq!(slice.work.id, "wi_slice_demo");
        assert_eq!(slice.owner.as_deref(), Some("agent_bbbbbbbb"));
    }

    #[test]
    fn work_no_agent_launched_is_a_row_without_an_owner() {
        // A module's own sidekick request: found, with no owner member and
        // no sessions. The dialog then opens under the Alfonso whose chat or
        // document the person pressed in.
        let module = ok(&sample(include_str!(
            "../../../../fixtures/work-row-v1/module-sidekick-no-agent.json"
        )));
        assert_eq!(module.work.id, "sk_module_row");
        assert_eq!(module.owner, None);
        assert!(module.work.executions.is_empty());

        // Prefrontal omits the member and never sends null; a null must not
        // turn a found row into an unreadable answer.
        let mut reply = sample(ITEM);
        reply["result"]["ownerAgentId"] = Value::Null;
        assert_eq!(ok(&reply).owner, None);
    }

    #[test]
    fn work_row_fails_when_prefrontal_answers_with_an_unreadable_row() {
        assert_eq!(
            reply(Ok(br#"{"result":{"kind":"mason"}}"#.to_vec())),
            Outcome::Failed(
                concat!(
                    crate::module_name!(PREFRONTAL),
                    " sent an answer this app can’t read."
                )
                .into()
            )
        );
    }
}
