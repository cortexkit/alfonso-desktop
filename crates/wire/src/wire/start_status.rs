//! Prefrontal's account of a hired Fonso whose chat has not started yet.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StartStatus {
    Waiting {
        code: Option<String>,
        text: Option<String>,
        detail: Option<String>,
        retrying: Option<bool>,
    },
    Failed {
        code: String,
        text: String,
        detail: Option<String>,
        retrying: Option<bool>,
    },
}

pub(super) fn read(value: &Value) -> Result<Option<StartStatus>, serde_json::Error> {
    Option::deserialize(value)
}

pub(super) fn fleet_status<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<StartStatus>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(read(&value).unwrap_or_else(|error| {
        log_line!("fleet: ignored unreadable chat start status: {error}");
        None
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{details, hire, residence};
    use serde_json::json;

    #[test]
    fn chat_start_status_fleet_and_details_report_the_same_failure() {
        let fleet: Value = serde_json::from_str(fixture!(
            "fleet-start-status-1225-pretag/fleet-status-v1/response.start-failed.json"
        ))
        .unwrap();
        let row: residence::Residence = serde_json::from_value(fleet["agents"][0].clone()).unwrap();
        let record: Value = serde_json::from_str(fixture!(
            "fleet-start-status-1225-pretag/agent-details-v1/start-failed.json"
        ))
        .unwrap();
        let (detail, skipped) =
            details::details(&serde_json::to_vec(&record["reply"]).unwrap()).unwrap();
        assert!(skipped.is_empty(), "{skipped:?}");
        assert!(
            matches!(&row.status, Some(StartStatus::Failed { code, text, retrying: Some(true), .. })
            if code == "start_failed" && text.ends_with("It's tried again automatically.")),
            "fleet didn't keep the recorded chat start failure"
        );
        assert_eq!(detail.status, row.status);
    }

    #[test]
    fn chat_start_status_watch_preserves_the_row_and_clears_the_status() {
        let mut held = residence::Residences::default();
        let id = "cedar";
        let update = |kind, row| {
            residence::Update::Notice(residence::notice_for_tests(
                &serde_json::to_vec(
                    &json!({"kind":kind,"cursor":"next","final":true,"agents":[row]}),
                )
                .unwrap(),
            ))
        };
        held.apply(update("resync", json!({"agentId":id,"activity":"idle"})));
        let before = held.rows[id].clone();
        for status in [
            json!({"state":"waiting","text":"Waiting for its persona.","futureMember":true}),
            json!({"state":"failed","code":"missing_folder","text":"Its folder is gone.","retrying":false}),
        ] {
            let changed = held.apply(update("changes", json!({"agentId":id,"status":status})));
            assert_eq!(changed.agents, [id]);
            assert!(held.rows[id].status.is_some());
        }
        assert!(
            held.apply(update(
                "changes",
                json!({"agentId":id,"pendingAskCount":null})
            ))
            .agents
            .is_empty()
        );
        assert!(
            held.rows[id].status.is_some(),
            "omitting status isn't clearing it"
        );
        assert_eq!(
            held.apply(update("changes", json!({"agentId":id,"status":null})))
                .agents,
            [id]
        );
        assert_eq!(held.rows[id], before);
    }

    #[test]
    fn chat_start_status_bad_status_does_not_hide_the_row() {
        for status in [
            json!({"state":"new"}),
            json!(9),
            json!({"state":"waiting","text":false}),
            json!({"state":"failed","code":"missing_folder","retrying":false}),
        ] {
            let row: residence::Residence = serde_json::from_value(
                json!({"agentId":"cedar","activity":"idle","status":status}),
            )
            .unwrap();
            assert_eq!(row.status, None);
            let (detail, skipped) = details::details(
                &serde_json::to_vec(
                    &json!({"result":{"purpose":"Help with the project.","status":status}}),
                )
                .unwrap(),
            )
            .unwrap();
            assert_eq!(detail.status, None);
            assert_eq!(detail.purpose.as_deref(), Some("Help with the project."));
            assert_eq!(skipped.len(), 1);
            assert!(skipped[0].starts_with("chat start status:"));
        }
    }

    #[test]
    fn chat_start_status_related_hire_replies_keep_their_own_states() {
        let record: Value = serde_json::from_str(fixture!(
            "fleet-start-status-1225-pretag/hire-app-v1/samples.json"
        ))
        .unwrap();
        for (case, expected) in [
            (
                "hire-rootless-workspace-unavailable",
                "rootless_workspace_unavailable",
            ),
            ("hire-runner-unsupported", "runner_unsupported"),
            ("hire-start-failed", "start_failed"),
            ("hire-start-persona-capability-unserved", "start_failed"),
        ] {
            let reply = serde_json::to_vec(&record[case]["reply"]).unwrap();
            assert!(
                matches!(hire::hire_reply(Ok(reply)).unwrap(), hire::Hired::Failed { code, agent: Some(_), .. }
                if code == expected),
                "{case}"
            );
        }
        for case in [
            "catalog-workspace-head-install-pending",
            "catalog-workspace-head-install-started",
        ] {
            let reply = serde_json::to_vec(&record[case]["reply"]).unwrap();
            assert!(
                matches!(
                    hire::hire_reply(Ok(reply)).unwrap(),
                    hire::Hired::Started { .. }
                ),
                "{case}"
            );
        }
    }
}
