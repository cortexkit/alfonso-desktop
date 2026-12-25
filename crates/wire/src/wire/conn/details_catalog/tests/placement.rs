//! A project or workspace change a Projects form sends to the paired
//! computer it names, replayed from that computer's recorded replies.

use std::collections::VecDeque;

use serde_json::{Value, json};

use super::*;
use crate::wire::projects::{
    Failure, NewProject, NewWorkspace, PairedRefusal, PairedStop, Pending, Write,
};

mod folder_approvals;

/// A computer's offers that answer each change from a queue and record
/// what was sent. It doesn't check `cancel` itself, so every recorded change
/// is one the sender let go.
#[derive(Default)]
struct Replay {
    sent: Mutex<Vec<Change>>,
    replies: Mutex<VecDeque<Result<Vec<u8>, PairedError>>>,
    missing: Option<CatalogOp>,
    /// Cancelled while a change is on its way, as closing its form would.
    cancel_on_send: Option<Arc<CancelWrite>>,
}

impl Replay {
    fn answering(replies: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            ..Default::default()
        }
    }

    fn sent(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

impl PairedCatalogView for Replay {
    fn generation(&self) -> u64 {
        1
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.missing != Some(op)
    }

    fn recheck(&self, _required: &[CatalogOp]) -> Result<(), PairedError> {
        panic!("unexpected separate check")
    }

    fn call(
        &self,
        _op: CatalogOp,
        _body: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("unexpected read")
    }

    fn watch(
        &self,
        _op: CatalogOp,
        _params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("unexpected watch")
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        if !self.offers(op) || !required.iter().all(|required| self.offers(*required)) {
            return Box::pin(async { Err(PairedError::OperationNotShared) });
        }
        self.sent.lock().unwrap().push(Change {
            op,
            required: required.to_vec(),
            body,
            deadline,
        });
        if let Some(cancel) = &self.cancel_on_send {
            cancel.cancel();
        }
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("a reply for every change sent");
        Box::pin(async move { reply })
    }
}

/// The offers `view` answers for one paired computer, observed on the
/// binding the change was reviewed on, and that binding.
fn observed(view: &Arc<Replay>) -> (DetailsCatalog, Binding) {
    let current = binding(Arc::new(Fake::default()), 42);
    let catalog = DetailsCatalog {
        binding: current.clone(),
        view: Some(view.clone()),
    };
    (catalog, current)
}

fn rows(file: &str) -> Vec<Value> {
    serde_json::from_str(file).unwrap()
}

fn recorded() -> Vec<Value> {
    rows(fixture!(
        "paired-app-actions-v1/project-placement-v1.1.json"
    ))
}

fn reply(row: &Value) -> Result<Vec<u8>, PairedError> {
    let reply = &row["reply"];
    match reply.get("code") {
        None => Ok(serde_json::to_vec(reply).unwrap()),
        Some(code) => Err(PairedError::Refused {
            code: code.as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: reply.get("detail").cloned(),
        }),
    }
}

fn entorhinal(op: Op) -> CatalogOp {
    let kind = match op {
        Op::ProjectsEnumerate => CatalogKind::Query,
        _ => CatalogKind::Mutate,
    };
    CatalogOp {
        module: "entorhinal",
        method: op.name(),
        kind,
    }
}

/// The method and parameters of each change sent, and the operations the
/// computer had to offer for it to leave.
fn sent(view: &Replay) -> Vec<(Value, Vec<CatalogOp>)> {
    view.sent
        .lock()
        .unwrap()
        .iter()
        .map(|change| {
            let body: Value = serde_json::from_slice(&change.body).unwrap();
            assert_eq!(change.op.method, body["method"]);
            assert_eq!(change.op.kind, CatalogKind::Mutate);
            (body, change.required.clone())
        })
        .collect()
}

/// The recorded request as the app sends it: a register names its
/// workspace, null when it has none.
fn params(row: &Value) -> Value {
    let mut params = row["request"].clone();
    if row["op"] == "register" && params.get("workspaceId").is_none() {
        params["workspaceId"] = Value::Null;
    }
    params
}

/// The recorded rootless project made first, then the workspace made with
/// it, then that workspace's folder.
fn garden() -> Pending {
    Pending::add_workspace(
        NewProject {
            id: "pj-planting",
            name: "Planting Plan",
            folder: None,
            key: "planting",
        },
        NewWorkspace {
            id: "wk-garden",
            name: "Garden",
            key: "planting-place",
            folder: Some(("/holder/garden", "garden-root-set")),
        },
    )
}

#[tokio::test]
async fn a_new_workspace_with_its_first_project_replays_in_order_on_the_named_computer() {
    let rows = recorded();
    let view = Arc::new(Replay::answering(rows[1..4].iter().map(reply)));
    let (catalog, current) = observed(&view);
    let mut pending = garden();
    let cancel = CancelWrite::default();
    assert_eq!(
        pending.send_paired(&catalog, &current, &cancel).await,
        Ok(())
    );
    use Op::*;
    let expected = [
        (
            &rows[1],
            vec![
                ProjectsEnumerate,
                ProjectRegister,
                ProjectAssignWorkspace,
                ProjectSetWorkspaceRoot,
            ],
        ),
        (
            &rows[2],
            vec![
                ProjectsEnumerate,
                ProjectAssignWorkspace,
                ProjectSetWorkspaceRoot,
            ],
        ),
        (&rows[3], vec![ProjectsEnumerate, ProjectSetWorkspaceRoot]),
    ];
    let sent = sent(&view);
    assert_eq!(sent.len(), expected.len());
    for ((body, required), (row, ops)) in sent.iter().zip(expected) {
        assert_eq!(body["method"], row["op"]);
        assert_eq!(body["params"], params(row));
        assert_eq!(
            *required,
            ops.into_iter().map(entorhinal).collect::<Vec<_>>()
        );
    }
    let registered = pending.registered().expect("the register was confirmed");
    assert_eq!(registered.project_id, "pj-planting");
    assert_eq!(registered.roots, Some(vec![]));
    assert_eq!(pending.next_op(), None);
}

#[tokio::test]
async fn a_project_with_a_folder_and_a_cleared_workspace_folder_replay_alone() {
    let rows = recorded();
    let cases = [
        (
            &rows[0],
            Write::register(
                "pj-field-notes",
                "Field Notes",
                Some("/holder/field-notes"),
                None,
                "field-notes",
            ),
        ),
        (
            &rows[4],
            Write::workspace_root("wk-garden", None, Some("garden-root-clear")),
        ),
    ];
    for (row, write) in cases {
        let op = write.request().op();
        let view = Arc::new(Replay::answering([reply(row)]));
        let (catalog, current) = observed(&view);
        let mut pending = Pending::one(write);
        assert_eq!(
            pending
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await,
            Ok(()),
            "{op:?}"
        );
        let sent = sent(&view);
        assert_eq!(
            sent,
            [(
                json!({"method": row["op"], "params": params(row)}),
                vec![entorhinal(Op::ProjectsEnumerate), entorhinal(op)]
            )]
        );
    }
}

#[tokio::test]
async fn a_recorded_refusal_carries_its_code_and_stops_the_change() {
    let refusals = rows(fixture!(
        "paired-app-actions-v1/project-placement-refusals-v1.1.json"
    ));
    let codes: Vec<_> = refusals
        .iter()
        .map(|row| row["reply"]["code"].clone())
        .collect();
    assert_eq!(
        codes,
        [
            "operator_declined",
            "operator_presence_unavailable",
            "write_not_permitted"
        ]
    );
    // Only the recorded `no_key` reason says no approval key is set up.
    let missing_key = [false, true, false];
    for (row, missing_key) in refusals.iter().zip(missing_key) {
        let code = row["reply"]["code"].as_str().unwrap();
        let view = Arc::new(Replay::answering([reply(row)]));
        let (catalog, current) = observed(&view);
        let mut pending = garden();
        assert_eq!(
            pending
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await,
            Err(PairedStop::Refused(PairedRefusal {
                failure: Failure::Refusal(code.into()),
                missing_key,
            })),
            "{code}"
        );
        assert_eq!(view.sent(), 1, "{code}");
        assert_eq!(pending.registered(), None);
        assert_eq!(pending.next_op(), Some(Op::ProjectRegister));
    }
}

#[tokio::test]
async fn only_a_missing_approval_key_should_suggest_setup() {
    let row = rows(fixture!(
        "paired-app-actions-v1/project-placement-refusals-v1.1.json"
    ))[1]
        .clone();
    assert_eq!(row["reply"]["detail"]["reason"], "no_key");
    let mut stops = vec![];
    for reason in [json!("no_key"), json!("not_connected"), Value::Null] {
        let mut response = row.clone();
        response["reply"]["detail"]["reason"] = reason;
        let view = Arc::new(Replay::answering([reply(&response)]));
        let (catalog, current) = observed(&view);
        stops.push(
            garden()
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await
                .unwrap_err(),
        );
        assert_eq!(view.sent(), 1);
    }
    assert_eq!(stops[1], stops[2]);
    assert_ne!(stops[0], stops[1], "lost the explicit missing-key fact");
}

#[tokio::test]
async fn a_clear_receipt_cannot_confirm_setting_a_workspace_folder() {
    let rows = recorded();
    let view = Arc::new(Replay::answering([
        reply(&rows[1]),
        reply(&rows[2]),
        reply(&rows[4]),
    ]));
    let (catalog, current) = observed(&view);
    let mut pending = garden();
    let result = pending
        .send_paired(&catalog, &current, &CancelWrite::default())
        .await;
    assert_eq!(view.sent(), 3);
    assert_eq!(result, Err(PairedStop::Failed(Failure::Unanswered)));
    assert_eq!(pending.next_op(), Some(Op::ProjectSetWorkspaceRoot));
}

/// The same id registered under another name is not the project that was
/// reviewed, so nothing builds on it: the change stops, uncertain, with
/// its register still to confirm.
#[tokio::test]
async fn a_register_reply_under_another_name_confirms_nothing() {
    let rows = recorded();
    let mut renamed = rows[1].clone();
    renamed["reply"]["result"]["name"] = "Another Plan".into();
    let view = Arc::new(Replay::answering([reply(&renamed)]));
    let (catalog, current) = observed(&view);
    let mut pending = garden();
    assert_eq!(
        pending
            .send_paired(&catalog, &current, &CancelWrite::default())
            .await,
        Err(PairedStop::Failed(Failure::Unanswered))
    );
    assert_eq!(view.sent(), 1);
    assert_eq!(pending.registered(), None);
    assert_eq!(pending.next_op(), Some(Op::ProjectRegister));
    // What a later press may send is the reviewed plan, untouched.
    assert_eq!(pending, garden());
}

/// A paired computer's receipt sets a workspace folder only if it names a
/// folder, however it spells it, and clears one only if it names none. This
/// computer's own receipts are read as before.
#[tokio::test]
async fn a_workspace_folder_receipt_confirms_only_its_own_kind_of_change() {
    let rows = recorded();
    let (set, clear) = (&rows[3], &rows[4]);
    let mut resolved = set.clone();
    resolved["reply"]["result"]["root"] = "/private/holder/garden".into();
    let without_root = |row: &Value| {
        let mut row = row.clone();
        row["reply"]["result"]
            .as_object_mut()
            .unwrap()
            .remove("root");
        row
    };
    let set_write =
        || Write::workspace_root("wk-garden", Some("/holder/garden"), Some("garden-root-set"));
    let clear_write = || Write::workspace_root("wk-garden", None, Some("garden-root-clear"));
    let cases = [
        (set_write(), set.clone(), true),
        (set_write(), resolved, true),
        (set_write(), clear.clone(), false),
        (set_write(), without_root(set), false),
        (clear_write(), clear.clone(), true),
        (clear_write(), set.clone(), false),
        (clear_write(), without_root(clear), false),
    ];
    for (write, receipt, confirmed) in cases {
        let bytes = serde_json::to_vec(&receipt["reply"]).unwrap();
        assert!(write.accept(Ok(bytes)).is_ok(), "{receipt}");
        let view = Arc::new(Replay::answering([reply(&receipt)]));
        let (catalog, current) = observed(&view);
        let expected = if confirmed {
            Ok(())
        } else {
            Err(PairedStop::Failed(Failure::Unanswered))
        };
        assert_eq!(
            Pending::one(write)
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await,
            expected,
            "{receipt}"
        );
        assert_eq!(view.sent(), 1);
    }
}

#[tokio::test]
async fn a_step_that_never_left_is_unsent_and_one_unconfirmed_is_uncertain() {
    let rows = recorded();
    let other_project = {
        let mut row = rows[2].clone();
        row["reply"]["result"]["projectId"] = "pj-other".into();
        reply(&row)
    };
    let cases = [
        (
            Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            PairedStop::Unsent,
        ),
        (
            Err(PairedError::NotSent(PairedFailure::TimedOut)),
            PairedStop::Unsent,
        ),
        (
            Err(PairedError::NotSent(PairedFailure::ReadNotShared)),
            PairedStop::Unsent,
        ),
        (Err(PairedError::OperationNotShared), PairedStop::Unsent),
        (
            Err(PairedError::Failed(PairedFailure::TimedOut)),
            PairedStop::Failed(Failure::Unanswered),
        ),
        (
            Err(PairedError::Failed(PairedFailure::CannotBeReached)),
            PairedStop::Failed(Failure::Unanswered),
        ),
        (Ok(b"{}".to_vec()), PairedStop::Failed(Failure::Unanswered)),
        (
            Ok(b"not json".to_vec()),
            PairedStop::Failed(Failure::Unanswered),
        ),
        (other_project, PairedStop::Failed(Failure::Unanswered)),
    ];
    for (second, stop) in cases {
        let view = Arc::new(Replay::answering([reply(&rows[1]), second.clone()]));
        let (catalog, current) = observed(&view);
        let mut pending = garden();
        assert_eq!(
            pending
                .send_paired(&catalog, &current, &CancelWrite::default())
                .await,
            Err(stop),
            "{second:?}"
        );
        // The register stays confirmed, and the folder is never sent.
        assert_eq!(view.sent(), 2, "{second:?}");
        assert!(pending.registered().is_some());
        assert_eq!(pending.next_op(), Some(Op::ProjectAssignWorkspace));
    }
}

#[tokio::test]
async fn a_cancelled_change_sends_nothing_more_and_says_nothing() {
    let rows = recorded();
    // Cancelled before the first step: nothing leaves.
    let view = Arc::new(Replay::default());
    let (catalog, current) = observed(&view);
    let cancel = CancelWrite::default();
    cancel.cancel();
    let mut pending = garden();
    assert_eq!(
        pending.send_paired(&catalog, &current, &cancel).await,
        Err(PairedStop::Cancelled)
    );
    assert_eq!(view.sent(), 0);
    assert_eq!(pending.next_op(), Some(Op::ProjectRegister));

    // Cancelled while the register is on its way: its answer still counts,
    // and nothing after it leaves. A step the link held back because of
    // the cancel was never sent either. One the link lost is uncertain.
    let cases = [
        (reply(&rows[1]), Err(PairedStop::Cancelled), true),
        (
            Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            Err(PairedStop::Cancelled),
            false,
        ),
        (
            Err(PairedError::Failed(PairedFailure::TimedOut)),
            Err(PairedStop::Failed(Failure::Unanswered)),
            false,
        ),
    ];
    for (answer, outcome, confirmed) in cases {
        let cancel = Arc::new(CancelWrite::default());
        let view = Arc::new(Replay {
            cancel_on_send: Some(cancel.clone()),
            ..Replay::answering([answer.clone()])
        });
        let (catalog, current) = observed(&view);
        let mut pending = garden();
        assert_eq!(
            pending.send_paired(&catalog, &current, &cancel).await,
            outcome,
            "{answer:?}"
        );
        assert_eq!(view.sent(), 1, "{answer:?}");
        assert_eq!(pending.registered().is_some(), confirmed, "{answer:?}");
    }
}

#[tokio::test]
async fn only_the_reviewed_binding_and_the_three_placement_changes_are_sent() {
    let view = Arc::new(Replay::default());
    let (catalog, current) = observed(&view);
    let cancel = CancelWrite::default();
    for other in [
        binding(Arc::new(Fake::default()), 42),
        Binding {
            number: 43,
            ..current.clone()
        },
    ] {
        let mut pending = garden();
        assert_eq!(
            pending.send_paired(&catalog, &other, &cancel).await,
            Err(PairedStop::Unsent)
        );
    }
    let unobserved = DetailsCatalog {
        binding: current.clone(),
        view: None,
    };
    assert_eq!(
        garden().send_paired(&unobserved, &current, &cancel).await,
        Err(PairedStop::Unsent)
    );
    // No other Projects change goes over a pairing, even before or after a
    // placement change.
    for write in [
        Write::domain("pj-planting", Some("software"), "kind"),
        Write::add_root("pj-planting", "/holder/second"),
        Write::approve("/holder/second"),
    ] {
        let op = write.request().op();
        assert_eq!(
            Pending::one(write)
                .send_paired(&catalog, &current, &cancel)
                .await,
            Err(PairedStop::Unsent),
            "{op:?}"
        );
    }
    let mut kind_after = Pending::add_project(
        NewProject {
            id: "pj-planting",
            name: "Planting Plan",
            folder: None,
            key: "planting",
        },
        "wk-garden",
        Some(("software", "kind")),
    );
    assert_eq!(
        kind_after.send_paired(&catalog, &current, &cancel).await,
        Err(PairedStop::Unsent)
    );
    assert_eq!(view.sent(), 0);
}
