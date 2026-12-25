use std::cell::Cell;

use super::*;
use crate::wire::projects::ApprovalState;

const ROOT: &str = "/fixture/single";
const EPOCH: &str = "00000000000000000000000000000001";
const WORKSPACE: &str = "wk-studio";
const WORKSPACE_ROOT: &str = "/fixture/studio";
const FILE_ID: &str = "unix:1:103";

fn approvals() -> Vec<Value> {
    rows(fixture!("projects-place-v1/paired-folder-approval.json"))
}

fn sample<'a>(rows: &'a [Value], case: &str) -> &'a Value {
    rows.iter().find(|row| row["case"] == case).unwrap()
}

fn project() -> Write {
    Write::approve_paired_root(ROOT, EPOCH)
}

fn workspace() -> Write {
    Write::approve_workspace_root(WORKSPACE, WORKSPACE_ROOT, FILE_ID)
}

#[tokio::test]
async fn sends_only_one_recorded_approval_with_its_read_and_mutation_offers_and_checked_wait() {
    let rows = rows(fixture!("projects-place-v1/approve-confirmed.json"));
    let checked_workspace =
        || Write::approve_workspace_root(WORKSPACE, WORKSPACE_ROOT, "unix:1:101");
    for (case, write) in [
        ("root-checked-match-desktop", project()),
        ("root-checked-match-phone", project()),
        ("workspace-checked-match-desktop", checked_workspace()),
        ("workspace-checked-match-phone", checked_workspace()),
        ("root-checked-already-approved-phone", project()),
        (
            "workspace-checked-already-approved-phone",
            checked_workspace(),
        ),
        ("root-checked-on-same-path-phone", project()),
        (
            "workspace-checked-on-same-path-phone",
            Write::approve_workspace_root(WORKSPACE, ROOT, "unix:1:100"),
        ),
    ] {
        let row = sample(&rows, case);
        let view = Arc::new(Replay::answering([reply(row)]));
        let (catalog, current) = observed(&view);
        let op = write.request().op();
        assert_eq!(catalog.offer(&current, op), Offer::Shared);
        let mut pending = Pending::one(write);
        assert_eq!(pending.ops(), [op]);
        let checks = Cell::new(0);
        let cancel = CancelWrite::default();
        pending
            .send_paired_checked(&catalog, &current, &cancel, |step| {
                assert_eq!(step, 0);
                checks.set(checks.get() + 1);
                std::future::ready(true)
            })
            .await
            .unwrap();
        assert_eq!(checks.get(), 1);
        assert_eq!(pending.confirmed(), 1);
        if op == Op::ProjectApproveWorkspaceRootConfirmed {
            let receipt = pending.workspace_root().unwrap();
            assert_eq!(receipt.workspace_id, WORKSPACE);
            let expected = if case == "workspace-checked-on-same-path-phone" {
                ROOT
            } else {
                WORKSPACE_ROOT
            };
            assert_eq!(receipt.root.as_deref(), Some(expected));
            assert_eq!(
                receipt.approval.as_ref().unwrap().state,
                ApprovalState::Approved
            );
        } else {
            assert!(pending.workspace_root().is_none());
        }
        assert_eq!(pending.next_op(), None);
        pending
            .send_paired(&catalog, &current, &cancel)
            .await
            .unwrap();
        let changes = view.sent.lock().unwrap();
        let [change] = changes.as_slice() else {
            panic!("expected one handoff for {case}: {changes:?}");
        };
        assert_eq!(change.op, entorhinal(op));
        assert_eq!(
            change.required,
            [entorhinal(Op::ProjectsEnumerate), change.op]
        );
        assert_eq!(change.deadline, CHECKED_WAIT);
        assert_eq!(
            serde_json::from_slice::<Value>(&change.body).unwrap(),
            row["request"],
            "{case}"
        );
    }
}

#[test]
fn the_gate_and_request_both_name_the_expected_folder_identity() {
    for (write, different, params) in [
        (
            project(),
            Write::approve_paired_root(ROOT, "another-registration"),
            json!({"root": ROOT, "expected_registration_epoch": EPOCH}),
        ),
        (
            workspace(),
            Write::approve_workspace_root(WORKSPACE, WORKSPACE_ROOT, "unix:1:303"),
            json!({"workspaceId": WORKSPACE, "expected_file_id": FILE_ID}),
        ),
    ] {
        let operation = write.operation();
        assert_eq!(write.request().params(), &params);
        assert_ne!(different.request(), write.request());
        assert_ne!(different.operation(), operation);
        assert_eq!(Pending::one(write).operation(), Some(operation));
    }
    assert_ne!(project().operation(), Write::approve(ROOT).operation());
    assert_ne!(
        project().operation(),
        Write::approve_paired_root("/other/root", EPOCH).operation()
    );
    assert_ne!(
        workspace().operation(),
        Write::approve_workspace_root("wk-other", WORKSPACE_ROOT, FILE_ID).operation()
    );
    assert_ne!(
        workspace().operation(),
        Write::approve_workspace_root(WORKSPACE, "/other/folder", FILE_ID).operation()
    );
}

async fn assert_unconfirmed(write: Write, answer: Value, case: &str) {
    let view = Arc::new(Replay::answering([
        Ok(serde_json::to_vec(&answer).unwrap()),
    ]));
    let (catalog, current) = observed(&view);
    let mut pending = Pending::one(write);
    assert_eq!(
        pending
            .send_paired(&catalog, &current, &CancelWrite::default())
            .await,
        Err(PairedStop::Failed(Failure::Unanswered)),
        "{case}",
    );
    assert_eq!(pending.confirmed(), 0, "{case}");
    assert!(pending.workspace_root().is_none(), "{case}");
    assert_eq!(view.sent(), 1, "{case}");
}

#[tokio::test]
async fn a_project_approval_reply_must_confirm_the_exact_canonical_root_and_registration() {
    let rows = approvals();
    let receipt = &sample(&rows, "desktop-approve-root")["reply"];
    for (case, field, value) in [
        (
            "wrong canonical root",
            "canonicalRoot",
            Some(json!("/other/root")),
        ),
        ("missing canonical root", "canonicalRoot", None),
        (
            "wrong registration",
            "registrationEpoch",
            Some(json!("00000000000000000000000000000002")),
        ),
        ("empty registration", "registrationEpoch", Some(json!(""))),
        ("missing registration", "registrationEpoch", None),
        (
            "malformed registration",
            "registrationEpoch",
            Some(json!(1)),
        ),
    ] {
        assert_unconfirmed(project(), changed(receipt, field, value), case).await;
    }
    assert_unconfirmed(
        project(),
        sample(&rows, "desktop-approve-workspace-root")["reply"].clone(),
        "workspace receipt",
    )
    .await;
    let mut other = receipt.clone();
    other["result"]["canonicalRoot"] = json!("/canonicalized/root");
    let reply = Ok(serde_json::to_vec(&other).unwrap());
    // Local approval can still resolve the path to a different canonical root.
    assert!(Write::approve(ROOT).accept(reply).is_ok());
}

#[tokio::test]
async fn a_workspace_approval_reply_must_confirm_the_exact_workspace_root_and_approved_state() {
    let rows = approvals();
    let receipt = &sample(&rows, "desktop-approve-workspace-root")["reply"];
    for (case, field, value) in [
        ("wrong workspace", "workspaceId", Some(json!("wk-other"))),
        ("missing workspace", "workspaceId", None),
        ("wrong workspace root", "root", Some(json!("/other/root"))),
        ("missing workspace root", "root", None),
        ("cleared workspace root", "root", Some(Value::Null)),
        ("missing approval", "approval", None),
        ("missing state", "approval", Some(json!({"journalSeq": 21}))),
        (
            "unapproved state",
            "approval",
            Some(json!({"state": "unapproved"})),
        ),
        (
            "unknown state",
            "approval",
            Some(json!({"state": "unknown"})),
        ),
    ] {
        assert_unconfirmed(workspace(), changed(receipt, field, value), case).await;
    }
    assert_unconfirmed(
        workspace(),
        sample(&rows, "desktop-approve-root")["reply"].clone(),
        "project receipt",
    )
    .await;
}

fn changed(wrapped: &Value, field: &str, value: Option<Value>) -> Value {
    let mut changed = wrapped.clone();
    let result = changed["result"].as_object_mut().unwrap();
    if let Some(value) = value {
        result.insert(field.into(), value);
    } else {
        result.remove(field);
    }
    changed
}

#[tokio::test]
async fn folder_approvals_hold_back_if_either_offer_or_the_reviewed_binding_is_gone() {
    let cancel = CancelWrite::default();
    for write in [project(), workspace()] {
        for missing in [
            entorhinal(Op::ProjectsEnumerate),
            entorhinal(write.request().op()),
        ] {
            let view = Arc::new(Replay {
                missing: Some(missing),
                ..Replay::default()
            });
            let (catalog, current) = observed(&view);
            assert_eq!(
                Pending::one(write.clone())
                    .send_paired(&catalog, &current, &cancel)
                    .await,
                Err(PairedStop::Unsent),
                "{missing:?}",
            );
            assert_eq!(view.sent(), 0);
        }
        let view = Arc::new(Replay::default());
        let (catalog, current) = observed(&view);
        for other in [
            binding(Arc::new(Fake::default()), current.number),
            Binding {
                number: current.number + 1,
                ..current.clone()
            },
            Binding {
                computer: crate::wire::bindings::Computer::Here,
                ..current.clone()
            },
        ] {
            assert_eq!(
                Pending::one(write.clone())
                    .send_paired(&catalog, &other, &cancel)
                    .await,
                Err(PairedStop::Unsent),
            );
        }
        assert_eq!(view.sent(), 0);
    }
}

#[tokio::test]
async fn folder_approvals_hold_back_on_a_no_or_a_cancel_at_either_side_of_the_app_check() {
    for write in [project(), workspace()] {
        for (already_cancelled, cancel_in_check, want) in [
            (false, false, PairedStop::Unsent),
            (true, false, PairedStop::Cancelled),
            (false, true, PairedStop::Cancelled),
        ] {
            let view = Arc::new(Replay::default());
            let (catalog, current) = observed(&view);
            let cancel = CancelWrite::default();
            if already_cancelled {
                cancel.cancel();
            }
            let mut pending = Pending::one(write.clone());
            assert_eq!(
                pending
                    .send_paired_checked(&catalog, &current, &cancel, |step| {
                        assert_eq!(step, 0);
                        async {
                            assert!(
                                !already_cancelled,
                                "a cancelled approval does not wait on the app"
                            );
                            if cancel_in_check {
                                cancel.cancel();
                            }
                            cancel_in_check
                        }
                    })
                    .await,
                Err(want),
            );
            assert_eq!(pending.confirmed(), 0);
            assert_eq!(view.sent(), 0);
        }
    }
}

#[tokio::test]
async fn folder_approvals_do_not_retry_a_refusal_or_a_lost_reply() {
    let rows = approvals();
    for (write, case) in [
        (project(), "desktop-refuses-changed-registration"),
        (workspace(), "phone-refuses-changed-workspace-file"),
        (project(), "unpaired-refuses-root-approval"),
    ] {
        let row = sample(&rows, case);
        let view = Arc::new(Replay::answering([reply(row)]));
        let (catalog, current) = observed(&view);
        let mut pending = Pending::one(write);
        assert_eq!(
            pending
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await,
            Err(PairedStop::Refused(PairedRefusal {
                failure: Failure::Refusal(row["reply"]["code"].as_str().unwrap().into()),
                missing_key: false,
            })),
            "{case}",
        );
        assert_eq!(pending.confirmed(), 0);
        assert_eq!(view.sent(), 1);
    }
    let cancel = Arc::new(CancelWrite::default());
    let view = Arc::new(Replay {
        cancel_on_send: Some(cancel.clone()),
        ..Replay::answering([Err(PairedError::Failed(PairedFailure::TimedOut))])
    });
    let (catalog, current) = observed(&view);
    let mut pending = Pending::one(project());
    assert_eq!(
        pending.send_paired(&catalog, &current, &cancel).await,
        Err(PairedStop::Failed(Failure::Unanswered)),
    );
    assert_eq!(pending.confirmed(), 0);
    assert_eq!(view.sent(), 1);
}

#[tokio::test]
async fn folder_approvals_are_not_placement_steps_or_existing_paired_folder_changes() {
    let view = Arc::new(Replay::default());
    let (catalog, current) = observed(&view);
    let cancel = CancelWrite::default();
    for write in [project(), workspace()] {
        let op = write.request().op();
        for (first, later) in [(op, Op::ProjectRegister), (Op::ProjectRegister, op)] {
            assert!(matches!(
                catalog
                    .place(
                        &current,
                        first,
                        &[later],
                        write.request().body(),
                        CHECKED_WAIT,
                        &cancel
                    )
                    .await,
                Err(PairedError::OperationNotShared),
            ));
        }
    }
    for row in rows(fixture!("paired-app-actions-v1/folders.json")) {
        let method = row["op"].as_str().unwrap();
        let op = match method {
            "add_root" => Op::ProjectAddRoot,
            "remove_root" => Op::ProjectRemoveRoot,
            "attach_root" => {
                assert!(CatalogOp::details_offers().all(|offer| offer.method != method));
                continue;
            }
            other => panic!("unexpected recorded folder change: {other}"),
        };
        let body =
            serde_json::to_vec(&json!({"method": method, "params": row["request"]})).unwrap();
        assert!(matches!(
            catalog.approve_folder(&current, op, body, &cancel).await,
            Err(PairedError::OperationNotShared),
        ));
        if row["reply"].get("result").is_some() {
            assert_unconfirmed(project(), row["reply"].clone(), method).await;
            assert_unconfirmed(workspace(), row["reply"].clone(), method).await;
        }
    }
    let offers: Vec<_> = CatalogOp::details_offers().collect();
    for method in [
        "approve_project",
        "approve_projects",
        "approve_root",
        "approve_workspace_root",
        "approve_root_checked",
        "approve_workspace_root_checked",
    ] {
        assert!(offers.iter().all(|offer| offer.method != method));
    }
    for write in [
        Write::approve(ROOT),
        Write::approve_paired_root(ROOT, ""),
        Write::approve_workspace_root(WORKSPACE, "", FILE_ID),
        Write::approve_workspace_root(WORKSPACE, WORKSPACE_ROOT, ""),
    ] {
        assert_eq!(
            Pending::one(write)
                .send_paired(&catalog, &current, &cancel)
                .await,
            Err(PairedStop::Unsent)
        );
    }
    assert_eq!(view.sent(), 0);
}
