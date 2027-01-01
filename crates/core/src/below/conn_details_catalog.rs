//! Tests of `crate::wire::conn::details_catalog` that need a page: its words, rows or controls.

use crate::details_calls::Action;
use crate::panes::details_dialog::remote_actions::Check;
use crate::wire::Op;
use crate::wire::bindings::Binding;
use crate::wire::bindings::Computer;
use crate::wire::call_options;
use crate::wire::conn::CallError;
use crate::wire::conn::CancelWrite;
use crate::wire::conn::CatalogOp;
use crate::wire::conn::Conn;
use crate::wire::conn::PairedError;
use crate::wire::conn::PairedFuture;
use crate::wire::conn::PairedStream;
use crate::wire::conn::Write;
use crate::wire::conn::details_catalog::CONFIGURATION;
use crate::wire::conn::details_catalog::FOLDER_APPROVALS;
use crate::wire::conn::details_catalog::FOLDER_JOB_READS;
use crate::wire::conn::details_catalog::FOLDER_JOBS;
use crate::wire::conn::details_catalog::PLACEMENT;
use crate::wire::conn::details_catalog::operation;
use crate::wire::conn::details_catalog::*;
use crate::wire::conn::fake::Fake;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

pub(super) fn binding(link: Arc<Fake>, number: u64) -> Binding {
    Binding {
        computer: Computer::Paired {
            fingerprint: "peer".into(),
            link,
        },
        number,
    }
}

pub(super) fn conn(binding: &Binding) -> Conn {
    let Computer::Paired { fingerprint, link } = &binding.computer else {
        panic!("expected a paired computer")
    };
    Conn::Paired {
        fingerprint: fingerprint.clone(),
        link: link.clone(),
        name: None,
    }
}

#[derive(Default)]
struct View(Mutex<Vec<Change>>);

#[derive(Debug, PartialEq, Eq)]
struct Change {
    op: CatalogOp,
    required: Vec<CatalogOp>,
    body: Vec<u8>,
    deadline: Duration,
}

impl PairedCatalogView for View {
    fn generation(&self) -> u64 {
        3
    }

    fn offers(&self, op: CatalogOp) -> bool {
        op.method == "agent.archive"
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
        self.0.lock().unwrap().push(Change {
            op,
            required: required.to_vec(),
            body,
            deadline,
        });
        Box::pin(async { Err(PairedError::OperationNotShared) })
    }
}

fn actions() -> [Action; 21] {
    use Action::*;
    [
        OpenMove,
        ConfirmMove,
        Stop,
        OpenArchive,
        ConfirmArchive,
        Cancel,
        ArchiveInstead,
        OpenRetire,
        RetireHold,
        Remove,
        AddFolder,
        CheckAgain(Check::Targets),
        CheckAgain(Check::WorkPreview),
        CheckAgain(Check::Folders),
        CheckAgain(Check::WorkingFolder),
        CheckAgain(Check::Resolve),
        CheckAgain(Check::Cleanup),
        CheckAgain(Check::FolderRefresh),
        CheckAgain(Check::Browse),
        ChangePurpose,
        ChangePersona,
    ]
}

#[test]
fn catalog_bridge_watches_the_complete_details_action_prerequisites() {
    let required: Vec<_> = actions()
        .into_iter()
        .filter_map(Action::requirements)
        .flat_map(|required| required.offers)
        .copied()
        .collect();
    assert!(required.iter().all(|&op| operation(op).is_some()));
    // Project transfers share the offer watch, not the Details actions or
    // the writes that place a project in a workspace.
    let transfers = [
        ("backup.computers", CatalogKind::Query),
        ("project_files.sources", CatalogKind::Query),
        ("project_files.preview", CatalogKind::Query),
        ("backup.project_run", CatalogKind::Mutate),
        ("project_files.bring", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "engram",
        method,
        kind,
    });
    let plugins = [
        ("plugin_access.list", CatalogKind::Query),
        ("plugin_access.grant", CatalogKind::Mutate),
        ("plugin_access.revoke", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "plexus",
        method,
        kind,
    });
    let abilities = [
        ("ability_access.list", CatalogKind::Query),
        ("ability_access.choices", CatalogKind::Query),
        ("ability_access.grant", CatalogKind::Mutate),
        ("ability_access.revoke", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "cerebellum",
        method,
        kind,
    });
    // What the Questions row reads, watches and changes on a paired holder.
    let configuration = [
        ("agent.configuration", CatalogKind::Query),
        ("agent.configuration_watch", CatalogKind::Watch),
        ("agent.configure", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "prefrontal",
        method,
        kind,
    });
    assert_eq!(
        CONFIGURATION.map(|op| operation(op).expect("a configuration offer")),
        configuration
    );
    // The hire form offers a paired computer only while it takes hires.
    let hire = [CatalogOp {
        module: "prefrontal",
        method: "agent.hire",
        kind: CatalogKind::Mutate,
    }];
    // The form of a quick session offers a paired computer only while it
    // serves all of these.
    let sessions = [
        ("chat.hosts", CatalogKind::Query),
        ("session.list", CatalogKind::Query),
        ("session.personas", CatalogKind::Query),
        ("session.open", CatalogKind::Mutate),
        ("session.set_personas", CatalogKind::Mutate),
        ("session.delete", CatalogKind::Mutate),
        ("session.watch", CatalogKind::Watch),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "prefrontal",
        method,
        kind,
    });
    // Rename is watched separately so that older computers can still open
    // and delete sessions without offering to change their names.
    let renaming = [CatalogOp {
        module: "prefrontal",
        method: "session.rename",
        kind: CatalogKind::Mutate,
    }];
    // The page with one Fonso's instructions offers them on a paired computer
    // only while it serves all of these.
    let instructions = [
        ("persona.list", CatalogKind::Query),
        ("persona.read", CatalogKind::Query),
        ("persona.request_status", CatalogKind::Query),
        ("persona.save", CatalogKind::Mutate),
        ("persona.save_for_agent", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "prefrontal",
        method,
        kind,
    });
    let workers = [
        ("worker.control_state", CatalogKind::Query),
        ("worker.control", CatalogKind::Mutate),
    ]
    .map(|(method, kind)| CatalogOp {
        module: "prefrontal",
        method,
        kind,
    });
    let other: Vec<_> = DETAILS_OFFERS
        .iter()
        .filter(|op| {
            !required.contains(op)
                && !PLACEMENT.contains(op)
                && !FOLDER_JOBS.contains(op)
                && !FOLDER_APPROVALS.contains(op)
        })
        .map(|&op| operation(op).expect("every watched offer has a route"))
        .collect();
    assert_eq!(
        other.len(),
        transfers.len()
            + plugins.len()
            + abilities.len()
            + configuration.len()
            + hire.len()
            + sessions.len()
            + renaming.len()
            + workers.len()
            + instructions.len()
    );
    for offer in transfers
        .into_iter()
        .chain(plugins)
        .chain(abilities)
        .chain(configuration)
        .chain(hire)
        .chain(sessions)
        .chain(renaming)
        .chain(workers)
        .chain(instructions)
    {
        assert!(other.contains(&offer), "missing {offer:?}");
    }
    for op in PLACEMENT.into_iter().chain(FOLDER_APPROVALS) {
        assert!(!required.contains(&op), "{op:?} is no Details action's");
        assert_eq!(
            operation(op),
            Some(CatalogOp {
                module: "entorhinal",
                method: op.name(),
                kind: CatalogKind::Mutate,
            })
        );
    }
    for (op, kind) in [
        (Op::ProjectFolderAdd, CatalogKind::Mutate),
        (Op::ProjectFolderJob, CatalogKind::Query),
        (Op::ProjectFolderJobsWatch, CatalogKind::Watch),
        (Op::ProjectFolderCancel, CatalogKind::Mutate),
    ] {
        assert!(FOLDER_JOBS.contains(&op), "{op:?}");
        assert!(!required.contains(&op), "{op:?} is no Details action's");
        assert!(!PLACEMENT.contains(&op), "{op:?}");
        assert_eq!(
            operation(op),
            Some(CatalogOp {
                module: "entorhinal",
                method: op.name(),
                kind,
            })
        );
    }
    assert_eq!(
        FOLDER_JOB_READS,
        [Op::ProjectFolderJob, Op::ProjectFolderJobsWatch]
    );
    // The GitHub reads that choose a repository for a folder job ask this
    // computer's vault, and are never a paired offer.
    for op in [Op::GithubInstallations, Op::GithubInstallationRepositories] {
        assert!(operation(op).is_none(), "{op:?}");
        assert!(CatalogOp::details_offers().all(|offer| offer.method != op.name()));
    }
    // The folder picker's listing is its own folders-only read, which the
    // catalog watches as a query of Agent Coordination; the reader's full
    // listing of files is never a Details offer.
    assert_eq!(
        operation(Op::CoreFolderBrowse),
        Some(CatalogOp {
            module: "prefrontal",
            method: "folder.browse",
            kind: CatalogKind::Query,
        })
    );
    assert!(operation(Op::CoreDirList).is_none());
    assert!(CatalogOp::details_offers().all(|op| op.method != Op::CoreDirList.name()));
    assert_eq!(
        operation(Op::ProjectAddRoot).unwrap().kind,
        CatalogKind::Mutate
    );
    assert_eq!(
        operation(Op::AgentArchiveWatch).unwrap().kind,
        CatalogKind::Watch
    );
    assert_eq!(
        operation(Op::ProjectRemoveRoot).unwrap().kind,
        CatalogKind::Mutate
    );
}

#[tokio::test]
async fn catalog_bridge_only_dispatches_the_operation_that_the_action_confirms() {
    use Action::*;
    use CatalogKind::*;

    let ent = |method, kind| CatalogOp {
        module: "entorhinal",
        method,
        kind,
    };
    let core = |method| CatalogOp {
        module: "prefrontal",
        method,
        kind: Query,
    };
    let start_move = ent("agent.move", Mutate);
    let abort = ent("agent.move_abort", Mutate);
    let start_archive = ent("agent.archive", Mutate);
    let cancel = ent("agent.archive_cancel", Mutate);
    let remove = ent("remove_root", Mutate);
    let targets = ent("agent.archive_targets", Query);
    let move_offers = [
        targets,
        start_move,
        ent("agent.moves", Query),
        ent("agent.move_status", Query),
        abort,
    ];
    let archive_offers = [
        targets,
        start_archive,
        ent("agent.archive_status", Query),
        ent("agent.archive_watch", Watch),
        cancel,
        core("agent.open_work"),
    ];
    let folder_offers = [
        ent("enumerate", Query),
        ent("resolve", Query),
        remove,
        core("agent.details"),
    ];
    let add = ent("add_root", Mutate);
    let add_offers = [ent("enumerate", Query), core("folder.browse"), add];
    let allowed: [(Action, Op, CatalogOp, &[CatalogOp]); 6] = [
        (ConfirmMove, Op::AgentMove, start_move, &move_offers),
        (Stop, Op::AgentMoveAbort, abort, &[abort]),
        (
            ConfirmArchive,
            Op::AgentArchive,
            start_archive,
            &archive_offers,
        ),
        (Cancel, Op::AgentArchiveCancel, cancel, &[cancel]),
        (Remove, Op::ProjectRemoveRoot, remove, &folder_offers),
        (AddFolder, Op::ProjectAddRoot, add, &add_offers),
    ];

    let current = binding(Arc::new(Fake::default()), 42);
    let view = Arc::new(View::default());
    let catalog = DetailsCatalog::seen(current.clone(), Some(view.clone()));
    let write = Write::new(conn(&current), Arc::default());
    for action in actions() {
        for op in DETAILS_OFFERS
            .iter()
            .copied()
            .chain([Op::AgentDispose, Op::CoreDirList])
        {
            let body = crate::wire::conn::management_body(op, &());
            let error = write
                .send_details(
                    &current,
                    &catalog,
                    action,
                    (op, body.clone()),
                    call_options(),
                )
                .await
                .unwrap_err();
            assert!(
                matches!(error, CallError::NotSent(ref error) if error.is::<DetailsUnavailable>())
            );
            let sent = std::mem::take(&mut *view.0.lock().unwrap());
            if let Some((_, _, expected, required)) =
                allowed.iter().find(|row| row.0 == action && row.1 == op)
            {
                assert_eq!(
                    sent,
                    [Change {
                        op: *expected,
                        required: required.to_vec(),
                        body,
                        deadline: call_options().timeout,
                    }],
                    "{action:?} / {op:?}"
                );
            } else {
                assert!(sent.is_empty(), "{action:?} must not dispatch {op:?}");
            }
        }
    }
}
