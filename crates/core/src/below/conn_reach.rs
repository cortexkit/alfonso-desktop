//! Tests of `crate::wire::conn::reach` that need a page: its words, rows or controls.

use crate::panes::details_dialog::elsewhere::Route;
use crate::panes::details_dialog::elsewhere::bound_read;
use crate::panes::details_dialog::elsewhere::route;
use crate::panes::details_dialog::remote_actions::Offer;
use crate::wire::Op;
use crate::wire::bindings::Binding;
use crate::wire::bindings::Computer;
use crate::wire::call_options;
use crate::wire::conn::CatalogKind;
use crate::wire::conn::CatalogOp;
use crate::wire::conn::DETAILS_OFFERS;
use crate::wire::conn::DetailsCatalog;
use crate::wire::conn::LocalOnly;
use crate::wire::conn::PairedCatalogView;
use crate::wire::conn::PairedCatalogWatch;
use crate::wire::conn::Reach;
use crate::wire::conn::fake::Fake;
use crate::wire::conn::fake::paired;
use crate::wire::conn::reach_table::OPS;
use crate::wire::conn::reach_table::expected;
use crate::wire::conn::*;
use crate::wire::maybe_sent;
use crate::wire::request;
use serde_json::Value;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use subc_client_rs::CallError;
use subc_protocol::RouteTarget;

const FOLDER_JOBS: [Op; 4] = [
    Op::ProjectFolderAdd,
    Op::ProjectFolderJob,
    Op::ProjectFolderJobsWatch,
    Op::ProjectFolderCancel,
];

const FOLDER_APPROVALS: [Op; 3] = [
    Op::ProjectApproveRootConfirmed,
    Op::ProjectApproveWorkspaceRootConfirmed,
    Op::ProjectRelocateRoot,
];

fn prefrontal_offer(op: Op, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: "prefrontal",
        method: op.name(),
        kind,
    }
}

fn paired_conn(binding: &Binding) -> Conn {
    let Computer::Paired { fingerprint, link } = &binding.computer else {
        unreachable!("a paired binding")
    };
    Conn::Paired {
        fingerprint: fingerprint.clone(),
        link: link.clone(),
        name: None,
    }
}

/// The five operations that bring a project's files, by their `Op`.
const PROJECT_FILE_OPS: [Op; 5] = [
    Op::BackupComputers,
    Op::ProjectFilesSources,
    Op::ProjectFilesPreview,
    Op::BackupProjectRun,
    Op::ProjectFilesBring,
];

/// A request's parameters, as the app sends them; their content doesn't
/// matter to where the request may go.
fn project_params() -> Value {
    json!({"projectId": "example-project", "requestKey": "key-1"})
}

/// A computer's engram, as the offers its link's catalog gives: each read
/// and change that leaves through those offers is recorded and answered in
/// turn from `replies`.
#[derive(Default)]
struct Engram {
    offered: Vec<CatalogOp>,
    reads: Mutex<Vec<(CatalogOp, Vec<u8>, Duration)>>,
    changes: Mutex<Vec<Handed>>,
    replies: Mutex<VecDeque<Result<Vec<u8>, PairedError>>>,
    /// Cancelled as the change is handed over, as a closed review would.
    cancel_on_change: Option<Arc<CancelWrite>>,
}

/// A change handed to the link, and whether it was already cancelled then.
#[derive(Debug, PartialEq, Eq)]
struct Handed {
    op: CatalogOp,
    required: Vec<CatalogOp>,
    body: Vec<u8>,
    deadline: Duration,
    cancelled: bool,
}

impl Engram {
    fn offering(ops: impl IntoIterator<Item = Op>) -> Self {
        let ops: Vec<Op> = ops.into_iter().collect();
        Self {
            offered: CatalogOp::details_offers()
                .filter(|offer| ops.iter().any(|op| op.name() == offer.method))
                .collect(),
            ..Default::default()
        }
    }

    fn answering(
        mut self,
        replies: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>,
    ) -> Self {
        self.replies = Mutex::new(replies.into_iter().collect());
        self
    }

    fn reply(&self) -> Result<Vec<u8>, PairedError> {
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(br#"{"result":{}}"#.to_vec()))
    }

    fn changes(&self) -> usize {
        self.changes.lock().unwrap().len()
    }
}

impl PairedCatalogView for Engram {
    fn generation(&self) -> u64 {
        1
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.offered.contains(&op)
    }

    fn recheck(&self, _required: &[CatalogOp]) -> Result<(), PairedError> {
        panic!("unexpected separate check")
    }

    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        self.reads.lock().unwrap().push((op, body, deadline));
        let reply = self.reply();
        Box::pin(async move { reply })
    }

    fn watch(
        &self,
        _op: CatalogOp,
        _params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("nothing that brings a project's files is watched")
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        self.changes.lock().unwrap().push(Handed {
            op,
            required: required.to_vec(),
            body,
            deadline,
            cancelled: cancel.cancelled(),
        });
        if let Some(cancel) = &self.cancel_on_change {
            cancel.cancel();
        }
        let reply = self.reply();
        Box::pin(async move { reply })
    }
}

/// A paired computer's link whose catalog gives `engram`'s offers once,
/// or never when it has none.
struct EngramLink(Option<Arc<Engram>>);

struct Offers(Option<Arc<Engram>>);

impl PairedCatalogWatch for Offers {
    fn next(&mut self) -> PairedFuture<'_, Option<Arc<dyn PairedCatalogView>>> {
        let view = self.0.take();
        Box::pin(async move {
            match view {
                Some(view) => Some(view as Arc<dyn PairedCatalogView>),
                None => std::future::pending().await,
            }
        })
    }
}

impl PairedLink for EngramLink {
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.0
            .clone()
            .map(|engram| Box::new(Offers(Some(engram))) as Box<dyn PairedCatalogWatch>)
    }

    fn call(
        &self,
        _module: &'static str,
        _body: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a request went round the computer's offers")
    }

    fn watch(
        &self,
        _module: &'static str,
        _method: &'static str,
        _params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("a watch went round the computer's offers")
    }
}

/// The binding of a computer whose link offers what `engram` offers, and
/// the offers observed on it.
async fn observed(engram: &Arc<Engram>) -> (Binding, DetailsCatalog) {
    let binding = Binding {
        computer: Computer::Paired {
            fingerprint: "destination".into(),
            link: Arc::new(EngramLink(Some(engram.clone()))),
        },
        number: 7,
    };
    let catalog = binding.details_catalog().next().await;
    (binding, catalog)
}

/// The app's answer to its last check before a change leaves, counted.
fn answering(asked: &AtomicUsize, answer: bool) -> impl FnOnce() -> std::future::Ready<bool> + '_ {
    move || {
        asked.fetch_add(1, Ordering::SeqCst);
        std::future::ready(answer)
    }
}

fn never_left(error: &CallError) -> bool {
    matches!(error, CallError::NotSent(_))
}

/// `op` with any parameters, sent through `catalog` on `binding`.
async fn send_files<Checked>(
    catalog: &DetailsCatalog,
    binding: &Binding,
    op: Op,
    may_send: impl FnOnce() -> Checked,
    cancel: &CancelWrite,
) -> Result<Vec<u8>, CallError>
where
    Checked: std::future::Future<Output = bool>,
{
    let body = request(op, &project_params()).2;
    catalog
        .send_project_files(binding, (op, body), may_send, cancel)
        .await
}

/// The hub's members are read from this computer's own Entorhinal, as its
/// `node.self` is: only this computer's view says which member it is. The
/// read never travels over a paired link, and no other operation reads the
/// hub's members.
#[tokio::test]
async fn hub_members_is_a_local_entorhinal_read_like_node_self() {
    let op = Op::HubMembers;
    let node = Op::NodeSelf;
    assert_eq!(op.name(), "hub.members");
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (node.reach(), node.far_module(), node.module())
    );
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (Reach::ThisComputer, None, "entorhinal")
    );
    assert_eq!(expected(op), expected(node));
    assert_eq!((route(op), route(node)), (Route::Nowhere, Route::Nowhere));
    let (target, _, body) = request(op, &json!({}));
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "entorhinal".into(),
        }
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "hub.members", "params": {}})
    );
    let named: Vec<_> = OPS.iter().filter(|op| op.name() == "hub.members").collect();
    assert_eq!(named, [&Op::HubMembers]);

    let (conn, fake) = paired(Fake::default());
    let refused = conn.call(op, &json!({}), call_options()).await.unwrap_err();
    assert!(matches!(&refused, CallError::NotSent(source)
        if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)));
    assert!(!maybe_sent(&refused));
    assert!(fake.sent.lock().unwrap().is_empty());
}

#[test]
fn only_projects_picks_the_computers_for_a_removal() {
    for (op, module, method) in [
        (
            Op::OccipitalRemovalPreview,
            "occipital",
            "chats.removal_preview",
        ),
        (
            Op::OccipitalRemovalStatus,
            "occipital",
            "chats.removal_status",
        ),
        (
            Op::McProjectRemovalStatus,
            "magic-context",
            "project.removal_status",
        ),
        (
            Op::McProjectRemovalReview,
            "magic-context",
            "project.removal_review",
        ),
        (
            Op::CoreProjectRemovalStatus,
            "prefrontal",
            "project.removal_status",
        ),
        (
            Op::CoreProjectRemovalReview,
            "prefrontal",
            "project.removal_review",
        ),
    ] {
        assert_eq!(
            route(op),
            Route::Nowhere,
            "{op:?} followed the selected Fonso"
        );
        assert_eq!(op.name(), method);
        assert_eq!(op.far_module(), Some(module));
        assert_eq!(op.reach(), Reach::Holder);
        let target = request(op, &json!({})).0;
        match target {
            RouteTarget::InternalService {
                module_id,
                service_id,
            } => {
                assert_eq!(module, "magic-context");
                assert_eq!(module_id, module);
                assert_eq!(service_id, "mc-app-read");
            }
            RouteTarget::ManagementSurface { module_id } => {
                if module == "occipital" {
                    assert_eq!(module_id, module);
                    continue;
                }
                assert_eq!(module, "prefrontal");
                // The paired name is fixed, but a local request uses the
                // service id learned from this computer's catalog.
                assert!(crate::wire::is_prefrontal(&module_id));
            }
            other => panic!("unexpected route {other:?}"),
        }
    }
}

#[test]
fn live_details_routes_and_read_bindings_stay_unchanged() {
    let unbound = [
        Op::AgentMoves,
        Op::AgentMoveStatus,
        Op::ProjectGetPack,
        Op::BasalFlowTemplates,
        Op::ArchiveList,
    ];
    for &op in OPS {
        let destination = match op {
            Op::AgentRename
            | Op::AgentSetAvatar
            | Op::ProjectGetPack
            | Op::AgentMoves
            | Op::AgentMoveStatus
            | Op::AgentMoveAbort => Route::Here,
            _ if expected(op).2 => Route::Holder,
            _ => Route::Nowhere,
        };
        assert_eq!(
            (route(op), bound_read(op)),
            (destination, !unbound.contains(&op)),
            "{op:?}"
        );
    }
    // Projects names the computer for its folder jobs and approvals; they
    // never follow the Alfonso selected in Details.
    for op in FOLDER_JOBS.into_iter().chain(FOLDER_APPROVALS) {
        assert_eq!(route(op), Route::Nowhere, "{op:?}");
    }
}

/// A paired holder takes an Alfonso's configuration change only through
/// the offers observed on its session, and only while that session shares
/// the read, the watch and the change together.
#[tokio::test]
async fn a_paired_configuration_change_needs_its_read_watch_and_change_on_the_observed_session() {
    use crate::autonomy_level::{Change, Level};
    use crate::wire::agent_configuration as configuration;
    use crate::wire::conn::Write;
    const READ: Op = Op::CoreAgentConfiguration;
    const WATCH: Op = Op::CoreAgentConfigurationWatch;
    const CONFIGURE: Op = Op::CoreAgentConfigure;
    let level = Level::parse_text("0.372").unwrap();
    let request = configuration::configure_autonomy("agent_1", Change::Set(level), 6, "key-1");
    for missing in [READ, WATCH, CONFIGURE] {
        let peer = Arc::new(Engram::offering(
            DETAILS_OFFERS.iter().copied().filter(|op| *op != missing),
        ));
        let (binding, catalog) = observed(&peer).await;
        assert_eq!(
            catalog.configuration(&binding),
            Offer::Absent,
            "{missing:?}"
        );
        let write = Write::new(paired_conn(&binding), Arc::default());
        let sent = write
            .send_configuration_change(&binding, &catalog, &request)
            .await;
        assert!(never_left(&sent.unwrap_err()), "{missing:?}");
        assert_eq!(peer.changes(), 0);
    }

    let peer = Arc::new(
        Engram::offering([READ, WATCH, CONFIGURE])
            .answering([Ok(br#"{"result":{"revision":7}}"#.to_vec())]),
    );
    let (binding, catalog) = observed(&peer).await;
    assert_eq!(catalog.configuration(&binding), Offer::Shared);
    // A replaced link, even to the same computer under the same binding
    // number, has offers of its own that nobody has observed yet.
    let (replacement, _) = observed(&peer).await;
    assert_eq!(catalog.configuration(&replacement), Offer::Unknown);
    let write = Write::new(paired_conn(&binding), Arc::default());
    for wrong in [
        configuration::read("agent_1"),
        crate::wire::agent_details::rename("agent_1", "Other", "test"),
    ] {
        let sent = write
            .send_configuration_change(&binding, &catalog, &wrong)
            .await;
        assert!(never_left(&sent.unwrap_err()));
    }
    let sent = write
        .send_configuration_change(&replacement, &catalog, &request)
        .await;
    assert!(never_left(&sent.unwrap_err()));
    assert_eq!(peer.changes(), 0);

    let sent = write
        .send_configuration_change(&binding, &catalog, &request)
        .await;
    assert_eq!(
        configuration::configure_reply(sent),
        Ok(configuration::Configured { revision: 7 })
    );
    let handed = peer.changes.lock().unwrap();
    let [one] = handed.as_slice() else {
        panic!("expected one change, got {handed:?}")
    };
    assert_eq!(one.op, prefrontal_offer(CONFIGURE, CatalogKind::Mutate));
    assert_eq!(
        one.required,
        [
            prefrontal_offer(READ, CatalogKind::Query),
            prefrontal_offer(WATCH, CatalogKind::Watch),
            prefrontal_offer(CONFIGURE, CatalogKind::Mutate),
        ]
    );
    assert_eq!(one.body, request.body());
    assert!(!one.cancelled);
}

/// A computer whose engram doesn't offer these operations shows only them
/// as not shared: its placement, folder and details offers stand, and a
/// placement change still leaves.
#[tokio::test]
async fn a_computer_without_the_project_file_offers_keeps_its_other_offers() {
    let others = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| !PROJECT_FILE_OPS.contains(op));
    let engram = Arc::new(Engram::offering(others));
    let (binding, catalog) = observed(&engram).await;
    for &op in DETAILS_OFFERS {
        let expected = if PROJECT_FILE_OPS.contains(&op) {
            Offer::Absent
        } else {
            Offer::Shared
        };
        assert_eq!(catalog.offer(&binding, op), expected, "{op:?}");
    }
    let asked = AtomicUsize::new(0);
    let cancel = CancelWrite::default();
    for op in [Op::BackupProjectRun, Op::ProjectFilesBring] {
        let error = send_files(&catalog, &binding, op, answering(&asked, true), &cancel)
            .await
            .unwrap_err();
        assert!(never_left(&error), "{op:?}");
    }
    assert_eq!((engram.changes(), asked.load(Ordering::SeqCst)), (0, 0));
    let body = request(Op::ProjectRegister, &project_params()).2;
    catalog
        .place(
            &binding,
            Op::ProjectRegister,
            &[],
            body,
            call_options().timeout,
            &CancelWrite::default(),
        )
        .await
        .unwrap();
    assert_eq!(engram.changes(), 1);
}
