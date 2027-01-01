use super::*;

const AGENT: &str = "agent_0000000000000042";
const CUT: &str = "11111111111111111111111111111111";

fn assert_request(record: &Value, op: Op, params: Value) {
    let (target, _, body) = crate::wire::request(op, &params);
    assert!(
        matches!(target, subc_protocol::RouteTarget::ManagementSurface { module_id } if module_id == "entorhinal")
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": record["op"], "params": record["request"]})
    );
}

#[test]
fn archive_paired_requests_and_replies_match_the_recording() {
    let rows = read(root("paired-app-actions-v1").join("archive.json"));
    let rows = rows.as_array().unwrap();
    let mut protection = Vec::new();
    let mut starts = Vec::new();
    let mut cancels = Vec::new();
    let mut status_reads = 0;
    let mut watches = 0;

    for row in rows {
        let response = &row["reply"];
        let request = &row["request"];
        match row["op"].as_str().unwrap() {
            "agent.archive" => {
                let key = request["request_key"].as_str().unwrap();
                let ticket =
                    (key == "remote-ticket").then(|| Ticket::from("<redacted>".to_owned()));
                assert_request(
                    row,
                    Op::AgentArchive,
                    archive_params(AGENT, key, ticket.as_ref()),
                );

                if key == "older-engram" {
                    assert_eq!(ok::<Started>(response).cut_id, CUT);
                } else {
                    let Err(Error::Refused(failure)) = reply::<Started>(Ok(bytes(response))) else {
                        panic!("archive start {key} did not decode as a refusal");
                    };
                    let expected_code = match key {
                        "remote-ticket" => "protection_not_remote",
                        "not-held" => "held_elsewhere",
                        _ => key,
                    };
                    assert_eq!(failure.code, expected_code);
                    if key == "not-held" {
                        assert_eq!(failure.detail.unwrap()["holder_name"], "Computer A");
                    }
                }
                starts.push(key);
            }
            "agent.archive_targets" => {
                assert_request(row, Op::AgentArchiveTargets, targets_params(AGENT));
                let targets = ok::<Targets>(response);
                assert_eq!(targets.agent_id, AGENT);
                assert_eq!(targets.targets.len(), 4);
                protection.push(targets.protection);
            }
            "agent.archive_cancel" => {
                assert_request(row, Kind::Archive.cancel_op(), cancel_params(CUT, "cancel"));
                let Err(Error::Refused(failure)) = reply::<Cancelled>(Ok(bytes(response))) else {
                    panic!("archive cancel did not decode as a refusal");
                };
                cancels.push(failure.code);
            }
            "agent.archive_status" => {
                assert_request(row, Kind::Archive.status_op(), cut_params(CUT));
                assert_eq!(ok::<Status>(response), done());
                status_reads += 1;
            }
            "agent.archive_watch" => {
                assert_request(row, Kind::Archive.watch_op(), cut_params(CUT));
                // This capture records only bodies, not an end-of-stream event.
                let frames = row["frames"].as_array().unwrap();
                assert_eq!(frames.len(), 1);
                assert_eq!(ok::<Status>(&frames[0]), done());
                watches += 1;
            }
            method => panic!("unaccounted paired archive operation: {method}"),
        }
    }

    assert_eq!(
        starts,
        [
            "remote-ticket",
            "not-held",
            "archive_protection_unavailable",
            "unavailable",
            "older-engram"
        ]
    );
    assert_eq!(cancels, ["operator_declined", "cancel_too_late"]);
    assert_eq!(status_reads, 1);
    assert_eq!(watches, 1);
    assert_eq!(
        protection,
        [
            TargetProtection::AccountKeys,
            TargetProtection::PasswordRequired,
            TargetProtection::Missing,
            TargetProtection::Missing
        ]
    );
}

fn done() -> Status {
    Status {
        cut_id: CUT.into(),
        agent_id: AGENT.into(),
        state: Stage::Done,
        kept_chat_copy: false,
    }
}

#[test]
fn archive_protection_keeps_synthetic_null_and_unknown_separate() {
    let rows = read(root("paired-app-actions-v1").join("archive.json"));
    let mut bare = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["op"] == "agent.archive_targets"
                && row["reply"]["result"].get("protection").is_none()
        })
        .unwrap()["reply"]["result"]
        .clone();
    let missing = ok::<Targets>(&bare);
    assert_eq!(missing.protection, TargetProtection::Missing);
    for (value, expected) in [
        (Value::Null, TargetProtection::Null),
        (json!("future_protection"), TargetProtection::Unknown),
        (
            json!({"kind": "future_protection"}),
            TargetProtection::Unknown,
        ),
    ] {
        bare["protection"] = value;
        let decoded = ok::<Targets>(&bare);
        assert_eq!(decoded.protection, expected);
        assert_eq!(decoded.targets, missing.targets);
    }
}

#[test]
fn archive_restore_is_refused_to_the_paired_caller() {
    let rows = read(root("paired-app-actions-v1").join("move.json"));
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["op"] == "agent.restore")
        .unwrap();
    // The recording probes admission without a valid restore body.
    assert_request(row, Op::AgentRestore, json!({}));
    let module_error = CallError::Module(serde_json::from_value(row["reply"].clone()).unwrap());
    assert_eq!(
        reply::<Started>(Err(module_error)),
        Err(Error::Refused(Refusal {
            code: "caller_forbidden".into(),
            detail: None
        }))
    );
}
