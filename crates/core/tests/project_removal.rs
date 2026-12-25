use alfonso_core::panes::projects::removal::{consequences, problem};
use alfonso_core::wire::projects::{
    listing,
    removal::{Failure, Plan, Target, preview},
};
use serde_json::{Value, json};
use subc_client_rs::CallError;

const LOCAL: &str = include_str!("../../../fixtures/project-remove-v1/standalone.json");
const SHARED: &str = include_str!("../../../fixtures/project-remove-v1/shared.json");
const REFUSED: &str = include_str!("../../../fixtures/project-remove-v1/refusals.json");

fn target(request: &Value) -> Target {
    if let Some(id) = request["project_id"].as_str() {
        Target::Project(id.into())
    } else {
        Target::Workspace(request["workspace_id"].as_str().unwrap().into())
    }
}

#[test]
fn both_removals_replay_the_recorded_previews_and_receipts() {
    for (records, shared, counts) in [
        (LOCAL, false, [8, 11, 3, 2, 0]),
        (SHARED, true, [3, 3, 0, 2, 3]),
    ] {
        let rows: Vec<Value> = serde_json::from_str(records).unwrap();
        let mut totals = [0; 5];
        let mut plans = Vec::<(String, Plan)>::new();
        let mut callers = std::collections::BTreeSet::new();
        for row in &rows {
            let request = &row["request"];
            let result = &row["reply"]["result"];
            let bytes = serde_json::to_vec(&row["reply"]).unwrap();
            let method = row["method"].as_str().unwrap();
            match method {
                "project.remove_preview" | "workspace.remove_preview" => {
                    totals[0] += 1;
                    let wanted = target(request);
                    assert_eq!(wanted.preview().op().name(), method);
                    assert_eq!(wanted.preview().params(), request);
                    let plan = preview(&wanted, Ok(bytes)).unwrap();
                    assert_eq!(plan.target(), wanted);
                    assert_eq!(plan.shared, shared);
                    assert_eq!(
                        plan.computers.len(),
                        result["computers"].as_array().unwrap().len()
                    );
                    if shared {
                        assert_eq!(plan.computers.iter().map(|pc| pc.folders).sum::<u64>(), 1);
                    }
                    let words = consequences(&plan).join(" ");
                    assert!(words.contains("files stay on disk"));
                    if method == "project.remove_preview" {
                        assert_eq!(
                            words.contains("back up these folders")
                                || words.contains("Future backups"),
                            plan.computers.iter().any(|pc| pc.folders > 0)
                        );
                    }
                    assert_eq!(words.contains("all your computers"), shared);
                    if let Some(total) = result["projects_total"].as_u64() {
                        assert_eq!(words.contains("No workspace"), total > 0);
                    }
                    plans.push((result["plan_digest"].as_str().unwrap().into(), plan));
                }
                "project.remove" | "workspace.remove" => {
                    totals[1] += 1;
                    if let Some(caller) = row["caller"].as_str() {
                        callers.insert(caller);
                    }
                    let plan = &plans
                        .iter()
                        .rfind(|(digest, _)| digest == &request["plan_digest"])
                        .unwrap()
                        .1;
                    let (sent, op) = plan.removal(request["request_key"].as_str().unwrap());
                    assert_eq!(op.target, target(request).id());
                    assert_eq!(op.kind, method);
                    assert_eq!(
                        serde_json::from_str::<Value>(&op.choice).unwrap(),
                        json!({"method":method,"params":request})
                    );
                    assert_eq!(sent.params(), request);
                    assert_eq!(
                        plan.receipt(Ok(bytes)),
                        Ok(result["generation"].as_u64().unwrap())
                    );
                    let mut changed = row["reply"].clone();
                    if method == "workspace.remove" {
                        changed["result"]["projects_unplaced"] = json!(7);
                    } else {
                        changed["result"]["project_id"] = json!("other");
                    }
                    assert_eq!(
                        plan.receipt(Ok(serde_json::to_vec(&changed).unwrap())),
                        Err(Failure::Unreadable)
                    );
                }
                "enumerate" => {
                    totals[2] += 1;
                    let after = listing(&bytes).unwrap();
                    assert!(after.projects.unwrap().is_empty());
                    assert_eq!(after.workspaces.unwrap().len(), 1);
                }
                "project.removals" => totals[3] += 1,
                "project.merge_preview" | "project.merge" => {
                    totals[4] += 1;
                    assert_eq!(
                        preview(&target(request), Ok(bytes)),
                        Err(Failure::Unreadable)
                    );
                }
                _ => panic!("unexpected method {method}"),
            }
        }
        if !shared {
            assert_eq!(
                callers.into_iter().collect::<Vec<_>>(),
                ["local-desktop", "paired-desktop", "paired-phone"]
            );
        }
        assert_eq!(totals, counts);
    }
}

#[test]
fn recorded_refusals_do_not_become_removal_receipts() {
    let rows: Vec<Value> = serde_json::from_str(REFUSED).unwrap();
    let mut plan = None;
    let mut counts = [0; 4];
    for row in rows {
        let req = &row["request"];
        let body = &row["reply"];
        let wanted = target(req);
        if body.get("result").is_some() {
            plan = Some(preview(&wanted, Ok(serde_json::to_vec(body).unwrap())).unwrap());
            counts[0] += 1;
            continue;
        }
        let err = CallError::Module(serde_json::from_value(body.clone()).unwrap());
        let failure = match row["method"].as_str().unwrap() {
            "project.remove_preview" | "workspace.remove_preview" => {
                preview(&wanted, Err(err)).unwrap_err()
            }
            "project.remove" => plan.as_ref().unwrap().receipt(Err(err)).unwrap_err(),
            _ => panic!(),
        };
        let code = body["code"].as_str().unwrap();
        if code == "bound_by_live_agent" {
            counts[1] += 1;
            assert_eq!(
                failure,
                Failure::InUse(vec!["agent_0000000000000001".into()])
            );
        } else {
            assert_eq!(failure, Failure::Refused(code.into()));
            if code == "folder_job_running" {
                counts[2] += 1;
                assert!(problem(&failure, true).contains("folder"));
            } else {
                counts[3] += 1;
            }
            if code == "operator_approval_stale" {
                assert!(problem(&failure, true).contains("Review"));
            }
        }
    }
    assert_eq!(counts, [2, 2, 2, 6]);
}

#[test]
fn a_computer_with_no_folders_does_not_imply_a_backup() {
    let rows: Vec<Value> = serde_json::from_str(LOCAL).unwrap();
    let first = &rows[0];
    let plan = preview(
        &target(&first["request"]),
        Ok(serde_json::to_vec(&first["reply"]).unwrap()),
    )
    .unwrap();
    assert_eq!(plan.computers.len(), 1);
    assert_eq!(plan.computers[0].folders, 0);
    assert!(
        !consequences(&plan)
            .join(" ")
            .contains("back up these folders")
    );
    assert!(!consequences(&plan).join(" ").contains("Future backups"));
}
