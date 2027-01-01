use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use subc_client_rs::{CallError, SubscribeOptions};
use subc_protocol::{ErrorBody, RouteTarget};

use super::{Fake, LocalOnly, Op, Reach, Sent, call_options, maybe_sent, paired, request};
use crate::wire::backup::{CHECKED_WAIT, failure_of};
use crate::wire::bindings::{Binding, Computer};
use crate::wire::conn::reach_table::{OPS, expected};
use crate::wire::conn::{
    CancelWrite, CatalogKind, CatalogOp, Conn, DETAILS_OFFERS, DetailsCatalog, DetailsUnavailable,
    PairedCatalogView, PairedCatalogWatch, PairedError, PairedFailure, PairedFuture, PairedLink,
    PairedStream, paired_module,
};
use crate::wire::project_files::Refused;

mod abilities;
mod harness;
mod plugins;

#[test]
fn holder_operations_match_the_read_and_write_allowlist() {
    for &op in OPS {
        let (reach, module, _) = expected(op);
        assert_eq!((op.reach(), op.far_module()), (reach, module), "{op:?}");
        assert_eq!(paired_module(op).ok(), module, "{op:?}");
    }
}

/// A catalog review for the fleet goes to this computer's own Entorhinal by
/// its management route, and an approval of a release on a paired computer
/// goes to that computer's Entorhinal over its own link: each of the six is
/// the same `{method, params}` body either way. Only Agent Coordination
/// calls `catalog.hire_prepare` and `agent.create` when hiring from a
/// proposal.
#[test]
fn catalog_reviews_go_to_this_computer_or_to_the_paired_computer_named() {
    use subc_protocol::RouteTarget;

    for (op, name) in [
        (Op::CatalogReviewPrepare, "catalog.review_prepare"),
        (Op::CatalogReviewGet, "catalog.review_get"),
        (Op::CatalogReviewSource, "catalog.review_source"),
        (Op::CatalogReviewCompare, "catalog.review_compare"),
        (Op::CatalogReviewApply, "catalog.review_apply"),
        (Op::CatalogReviewStatus, "catalog.review_status"),
    ] {
        assert_eq!(op.name(), name);
        assert_eq!(
            (op.reach(), op.far_module(), op.module()),
            (Reach::Holder, Some("entorhinal"), "entorhinal"),
            "{op:?}"
        );
        let (target, _, _) = request(op, &json!({}));
        assert!(
            matches!(target, RouteTarget::ManagementSurface { .. }),
            "{op:?}"
        );
        assert_eq!(crate::wire::target_module(&target), "entorhinal", "{op:?}");
        assert_eq!(paired_module(op).ok(), Some("entorhinal"), "{op:?}");
    }
    for &op in OPS {
        assert!(
            !["catalog.hire_prepare", "agent.create"].contains(&op.name()),
            "{op:?}"
        );
    }
}

/// Each paired computer answers what it has installed, and whether each
/// version is ready there, over its own link, and so does the review of an
/// approval there. Checking for updates stays this computer's own.
#[tokio::test]
async fn the_installed_list_and_an_approval_review_read_over_the_paired_link() {
    let (conn, fake) = paired(Fake::default());
    let prepare = json!({
        "change": {"approve_here": {"name": "@example/hello-skill", "version": "1.0.0"}},
        "review": "v2",
    });
    for (op, params) in [
        (Op::CatalogInstalled, json!({})),
        (Op::CatalogReviewPrepare, prepare),
    ] {
        conn.call(op, &params, call_options()).await.unwrap();
        let sent = fake.sent.lock().unwrap();
        let Some(Sent::Call { module, body, .. }) = sent.last() else {
            panic!("expected a call, got {sent:?}");
        };
        assert_eq!((*module, body), ("entorhinal", &request(op, &params).2));
    }
    for op in [Op::CatalogCheckUpdates, Op::CatalogAutoUpdatesSet] {
        let refused = paired_module(op).unwrap_err();
        assert!(
            matches!(&refused, CallError::NotSent(source) if source.is::<LocalOnly>()),
            "{op:?} may travel over a paired link"
        );
    }
}

#[test]
fn setting_status_operations_cannot_travel_over_a_paired_link() {
    for op in [
        Op::CallosumFleetRecordStatus,
        Op::CallosumFleetRecordStatusWatch,
        Op::CallosumFleetComputersRead,
    ] {
        let refused = paired_module(op).unwrap_err();
        assert!(matches!(&refused, CallError::NotSent(source) if source.is::<LocalOnly>()));
        assert!(!maybe_sent(&refused));
    }
}

#[tokio::test]
async fn setting_publish_is_a_local_cingulate_management_call() {
    let op = Op::FleetSettingPublish;
    assert_eq!(op.name(), "fleet.setting_publish");
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (Reach::ThisComputer, None, "cingulate")
    );
    let params = json!({});
    let (target, _, body) = request(op, &params);
    assert_eq!(
        target,
        subc_protocol::RouteTarget::ManagementSurface {
            module_id: "cingulate".into(),
        }
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
        json!({"method": "fleet.setting_publish", "params": {}})
    );

    let (conn, fake) = paired(Fake::default());
    let refused = conn.call(op, &params, call_options()).await.unwrap_err();
    assert!(matches!(&refused, CallError::NotSent(source)
        if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)));
    assert!(!maybe_sent(&refused));
    assert!(fake.sent.lock().unwrap().is_empty());
}

/// A plugin's server tools are this computer's own: Service Connections
/// lists and changes them for the connections it holds here, so neither the
/// list nor a change may travel over a paired computer's link.
#[test]
fn server_tool_operations_go_only_to_this_computers_service_connections() {
    use subc_client_rs::CallError;
    use subc_protocol::RouteTarget;

    for (op, name) in [
        (Op::ConnectionsTools, "connections.tools"),
        (Op::ConnectionsToolsApprove, "connections.tools.approve"),
        (Op::ConnectionsToolsSet, "connections.tools.set"),
    ] {
        assert_eq!(op.name(), name);
        assert_eq!(
            (op.reach(), op.far_module(), op.module()),
            (Reach::ThisComputer, None, "plexus"),
            "{op:?}"
        );
        let (target, _, _) = crate::wire::request(op, &serde_json::json!({}));
        assert!(
            matches!(target, RouteTarget::ManagementSurface { .. }),
            "{op:?}"
        );
        assert_eq!(crate::wire::target_module(&target), "plexus", "{op:?}");
        let refused = crate::wire::conn::paired_module(op).unwrap_err();
        assert!(
            matches!(&refused, CallError::NotSent(source)
                if source.is::<crate::wire::conn::LocalOnly>()),
            "{op:?} may travel over a paired link"
        );
        assert!(!crate::wire::maybe_sent(&refused), "{op:?}");
    }
}

/// AI Model Routing's own settings page changes this computer's settings
/// alone: neither the page, its simulation nor the choices for a task's
/// order leaves over a paired computer's link, and a paired computer is
/// never listed as offering them.
#[tokio::test]
async fn the_routing_settings_page_stays_on_this_computer() {
    for (op, name) in [
        (Op::RoutingSettingsPage, "route.settings_page"),
        (Op::RoutingSettingsSimulate, "route.settings_simulate"),
        (Op::RoutingLadderChoices, "route.ladder_choices"),
    ] {
        assert_eq!(op.name(), name);
        assert_eq!(
            (op.reach(), op.far_module(), op.module()),
            (Reach::ThisComputer, None, "striatum"),
            "{op:?}"
        );
        assert_eq!(
            request(op, &json!({})).0,
            RouteTarget::ManagementSurface {
                module_id: "striatum".into(),
            }
        );
        let (conn, fake) = paired(Fake::default());
        let refused = conn.call(op, &json!({}), call_options()).await.unwrap_err();
        assert!(
            matches!(&refused, CallError::NotSent(source)
                if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)),
            "{op:?}"
        );
        assert!(!maybe_sent(&refused), "{op:?}");
        assert!(
            fake.sent.lock().unwrap().is_empty(),
            "{op:?} reached the link"
        );
        assert!(!DETAILS_OFFERS.contains(&op), "{op:?}");
    }
}

/// The media check reads what an Alfonso's media would meet on this
/// computer: it goes only to this computer's Spending Tracker, as the
/// status read does. Its request names whom it is for and nothing else, so
/// nothing in it could make, reserve or change anything, and building it
/// leaves what it was built from as it was.
#[test]
fn the_media_check_is_a_local_read_of_exactly_whom_it_is_for() {
    use crate::wire::spend_limits::CheckParams;
    use serde_json::{Value, json};
    use subc_client_rs::CallError;
    use subc_protocol::RouteTarget;

    let op = Op::SpendLimitsMediaCheck;
    let status = Op::SpendLimitsStatus;
    assert_eq!(op.name(), "spend.limits.media_check");
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (status.reach(), status.far_module(), status.module())
    );
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (Reach::ThisComputer, None, "astrocyte")
    );
    let refused = crate::wire::conn::paired_module(op).unwrap_err();
    assert!(matches!(&refused, CallError::NotSent(source)
        if source.is::<crate::wire::conn::LocalOnly>()));
    assert!(!crate::wire::maybe_sent(&refused));

    for (project, params) in [
        (None, json!({"agent_id": "example-agent"})),
        (
            Some("example-project"),
            json!({"agent_id": "example-agent", "project_id": "example-project"}),
        ),
    ] {
        let asked = CheckParams::new("example-agent", project).unwrap();
        let kept = asked.clone();
        let (target, _, body) = crate::wire::request(op, &asked);
        assert!(matches!(target, RouteTarget::ManagementSurface { .. }));
        assert_eq!(crate::wire::target_module(&target), "astrocyte");
        let body: Value = serde_json::from_slice(&body).unwrap();
        // Exactly these members: no project member at all without a
        // project, never one sent as null.
        assert_eq!(
            body,
            json!({"method": "spend.limits.media_check", "params": params}),
            "{project:?}"
        );
        assert_eq!(asked, kept);
        assert_eq!(
            (asked.agent_id(), asked.project_id()),
            ("example-agent", project)
        );
    }
    // No check without an Alfonso, and a project that was named is never
    // dropped for being blank: either would check someone else.
    assert_eq!(CheckParams::new("", None), None);
    assert_eq!(CheckParams::new("  ", Some("example-project")), None);
    assert_eq!(CheckParams::new("example-agent", Some(" ")), None);
}

/// A server the person adds is added to this computer's Service
/// Connections alone: the add never chooses a paired computer, so a call
/// made through a paired link is refused before anything reaches the link,
/// and its outcome reads as not sent rather than as lost.
#[tokio::test]
async fn adding_a_server_goes_only_to_this_computers_service_connections() {
    use subc_protocol::RouteTarget;

    use crate::wire::connections::add_mcp::{self, Auth, Outcome};

    let op = Op::ConnectionsAddMcp;
    assert_eq!(op.name(), "connections.add_mcp");
    assert_eq!(
        (op.reach(), op.far_module(), op.module()),
        (Reach::ThisComputer, None, "plexus")
    );
    let (target, _, _) = request(op, &json!({}));
    assert!(matches!(target, RouteTarget::ManagementSurface { .. }));
    assert_eq!(crate::wire::target_module(&target), "plexus");

    let (conn, fake) = paired(Fake::default());
    let params = json!({
        "auth": "none",
        "name": "Team docs",
        "picks": [],
        "url": "http://[::1]:8080/mcp",
    });
    let refused = conn
        .call(op, &params, add_mcp::options())
        .await
        .unwrap_err();
    assert!(
        fake.sent.lock().unwrap().is_empty(),
        "the add reached the paired link"
    );
    assert!(matches!(&refused, CallError::NotSent(source)
        if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)));
    assert!(!maybe_sent(&refused));
    assert!(matches!(
        add_mcp::reply(Auth::Anonymous, Err(refused)),
        Outcome::NotSent { .. }
    ));
}

const PLACEMENT: [Op; 3] = [
    Op::ProjectRegister,
    Op::ProjectAssignWorkspace,
    Op::ProjectSetWorkspaceRoot,
];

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

#[tokio::test]
async fn folder_approvals_do_not_use_generic_paired_routes() {
    let (conn, fake) = paired(Fake::default());
    let write = crate::wire::conn::Write::new(conn.clone(), Arc::default());
    for (op, method, params) in [
        (
            Op::ProjectRelocateRoot,
            "project.relocate_root",
            json!({"projectId": "pj-x", "fromRoot": "/old", "toRoot": "/new"}),
        ),
        (
            Op::ProjectApproveRootConfirmed,
            "approve_root_confirmed",
            json!({"root": "/fixture/single"}),
        ),
        (
            Op::ProjectApproveWorkspaceRootConfirmed,
            "approve_workspace_root_confirmed",
            json!({"workspaceId": "wk-studio"}),
        ),
    ] {
        assert_eq!((op.name(), op.module()), (method, "entorhinal"));
        let (target, _, body) = request(op, &params);
        assert!(matches!(target, RouteTarget::ManagementSurface { .. }));
        let errors = [
            conn.call(op, &params, call_options()).await.err(),
            conn.watch(op, &params, SubscribeOptions::default())
                .await
                .err(),
            write.send(op, body, call_options()).await.err(),
        ];
        for error in errors {
            let error = error.expect("the generic paired route must refuse the approval");
            assert!(
                matches!(&error, CallError::NotSent(source) if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)),
                "{op:?}: {error:?}"
            );
        }
    }
    assert!(fake.sent.lock().unwrap().is_empty());
}

/// Adding a project or a workspace on a paired computer goes over that
/// computer's link, and so does a folder job made there. The directory of
/// computers, its notices, a project's kind and the GitHub reads stay this
/// computer's own.
#[tokio::test]
async fn only_placement_changes_and_folder_jobs_join_projects_on_the_paired_link() {
    for op in PLACEMENT.into_iter().chain(FOLDER_JOBS) {
        assert_eq!(paired_module(op).ok(), Some("entorhinal"), "{op:?}");
        let (conn, fake) = paired(Fake::default());
        let params = json!({"projectId": "pj-x", "workspaceId": "wk-x"});
        conn.call(op, &params, call_options()).await.unwrap();
        let sent = fake.sent.lock().unwrap();
        let [Sent::Call { module, body, .. }] = sent.as_slice() else {
            panic!("expected one call for {op:?}, got {sent:?}");
        };
        assert_eq!((*module, body), ("entorhinal", &request(op, &params).2));
    }
    for op in [
        Op::ProjectComputers,
        Op::ProjectComputersWatch,
        Op::ProjectSetDomain,
        Op::GithubInstallations,
        Op::GithubInstallationRepositories,
    ] {
        let (conn, fake) = paired(Fake::default());
        let call = conn.call(op, &json!({}), call_options()).await;
        let watch = conn
            .watch(op, &json!({}), SubscribeOptions::default())
            .await;
        assert!(
            fake.sent.lock().unwrap().is_empty(),
            "{op:?} reached the link"
        );
        for error in [call.err().unwrap(), watch.err().unwrap()] {
            assert!(
                matches!(&error, CallError::NotSent(source) if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)),
                "{op:?}"
            );
            assert!(!maybe_sent(&error));
        }
    }
    assert_eq!(Op::ProjectComputersWatch.name(), "project.computers_watch");
    assert_eq!(Op::ProjectComputersWatch.module(), "entorhinal");
}

/// Details, Projects, and the Plugins and Abilities tabs share a list of
/// paired operations. The same catalog observation also sees the email
/// offers, but they are not part of this dispatch table.
#[test]
fn paired_offers_list_only_the_shared_operations_with_their_exact_kinds() {
    use Op::*;
    assert_eq!(
        DETAILS_OFFERS,
        [
            AgentArchiveTargets,
            AgentMoves,
            AgentMoveStatus,
            AgentArchiveStatus,
            CoreAgentOpenWork,
            CoreAgentDetails,
            ProjectsEnumerate,
            ProjectResolve,
            CoreFolderBrowse,
            BackupComputers,
            ProjectFilesSources,
            ProjectFilesPreview,
            ProjectFolderJob,
            CoreAgentPersonaChoices,
            CorePersonaList,
            CorePersonaRead,
            CorePersonaRequestStatus,
            PluginAccessList,
            AbilityAccessList,
            AbilityAccessChoices,
            CoreAgentConfiguration,
            CoreSessionList,
            CoreSessionPersonas,
            CoreChatHosts,
            CoreWorkerControlState,
            AgentMove,
            AgentMoveAbort,
            AgentArchive,
            AgentArchiveCancel,
            ProjectRemoveRoot,
            ProjectAddRoot,
            ProjectRegister,
            ProjectAssignWorkspace,
            ProjectSetWorkspaceRoot,
            ProjectApproveRootConfirmed,
            ProjectApproveWorkspaceRootConfirmed,
            ProjectRelocateRoot,
            BackupProjectRun,
            ProjectFilesBring,
            ProjectFolderAdd,
            ProjectFolderCancel,
            CoreAgentSetPurpose,
            CoreAgentSetPersona,
            PluginAccessGrant,
            PluginAccessRevoke,
            CorePersonaSave,
            CorePersonaSaveForAgent,
            AbilityAccessGrant,
            AbilityAccessRevoke,
            CoreAgentConfigure,
            CoreAgentHire,
            CoreSessionOpen,
            CoreSessionSetPersonas,
            CoreSessionDelete,
            CoreSessionRename,
            CoreWorkerControl,
            AgentArchiveWatch,
            ProjectFolderJobsWatch,
            CoreAgentConfigurationWatch,
            CoreSessionWatch,
        ]
    );
    let offers: Vec<CatalogOp> = CatalogOp::details_offers().collect();
    // Permission and login operations are observed with Details, but have
    // their own dispatch paths. Dismissing a notice is not a revocation.
    let permissions = [
        (PermissionsList, CatalogKind::Query),
        (PermissionsRevoke, CatalogKind::Mutate),
        (PermissionsWentBackSeen, CatalogKind::Mutate),
    ];
    let logins = [
        (ConnectorsList, CatalogKind::Query),
        (VaultManageLogout, CatalogKind::Mutate),
        (VaultManageRemove, CatalogKind::Mutate),
        (VaultManageReactivate, CatalogKind::Mutate),
        (VaultManageSetPlan, CatalogKind::Mutate),
        (VaultManageClearCondition, CatalogKind::Mutate),
    ];
    assert_eq!(
        offers.len(),
        DETAILS_OFFERS.len() + permissions.len() + logins.len()
    );
    for (op, kind) in permissions {
        assert!(
            offers.contains(&CatalogOp {
                module: "cingulate",
                method: op.name(),
                kind,
            }),
            "{op:?}"
        );
    }
    for (op, kind) in logins {
        let offer = CatalogOp {
            module: "claustrum",
            method: op.name(),
            kind,
        };
        assert!(offers.contains(&offer), "{offer:?}");
        // Details itself never sends one.
        assert!(!expected(op).2);
    }
    let kinds = PLACEMENT
        .into_iter()
        .chain(FOLDER_APPROVALS)
        .map(|op| (op, CatalogKind::Mutate))
        .chain([
            (ProjectFolderAdd, CatalogKind::Mutate),
            (ProjectFolderJob, CatalogKind::Query),
            (ProjectFolderJobsWatch, CatalogKind::Watch),
            (ProjectFolderCancel, CatalogKind::Mutate),
        ]);
    for (op, kind) in kinds {
        let offered: Vec<_> = offers
            .iter()
            .filter(|offer| offer.method == op.name())
            .collect();
        assert_eq!(
            offered,
            [&CatalogOp {
                module: "entorhinal",
                method: op.name(),
                kind,
            }],
            "{op:?}"
        );
    }
    for (method, kind) in PROJECT_FILE_OFFERS {
        let offer = CatalogOp {
            module: "engram",
            method,
            kind,
        };
        assert_eq!(
            offers
                .iter()
                .filter(|offered| offered.method == method)
                .count(),
            1,
            "{method}"
        );
        assert!(offers.contains(&offer), "{offer:?}");
    }
    // The personas an Alfonso may take are read from its holder, and its
    // purpose and persona are changed there, each once, by Prefrontal. So
    // is what it is configured with read, watched and changed there. A hire
    // is made by the computer its form names.
    for (op, kind) in [
        (CoreAgentPersonaChoices, CatalogKind::Query),
        (CoreAgentSetPurpose, CatalogKind::Mutate),
        (CoreAgentSetPersona, CatalogKind::Mutate),
        (CoreAgentConfiguration, CatalogKind::Query),
        (CoreAgentConfigurationWatch, CatalogKind::Watch),
        (CoreAgentConfigure, CatalogKind::Mutate),
        (CoreAgentHire, CatalogKind::Mutate),
        (CoreChatHosts, CatalogKind::Query),
        (CoreWorkerControlState, CatalogKind::Query),
        (CoreWorkerControl, CatalogKind::Mutate),
    ] {
        let offered: Vec<_> = offers
            .iter()
            .filter(|offer| offer.method == op.name())
            .collect();
        assert_eq!(
            offered,
            [&CatalogOp {
                module: "prefrontal",
                method: op.name(),
                kind,
            }],
            "{op:?}"
        );
    }
    // The hire is offered for the hire form, which names its computer.
    // Details itself still never sends one.
    assert!(!expected(CoreAgentHire).2);
    assert!(
        offers
            .iter()
            .filter(|offer| offer.module == "engram")
            .all(|offer| offer.kind != CatalogKind::Watch)
    );
    for op in [
        ProjectComputers,
        ProjectComputersWatch,
        ProjectSetDomain,
        BackupOverview,
        BackupOverviewWatch,
        BackupHistory,
        BackupRestoreStart,
        GithubInstallations,
        GithubInstallationRepositories,
    ] {
        assert!(
            offers.iter().all(|offer| offer.method != op.name()),
            "{op:?}"
        );
    }
}

#[test]
fn reach_automation_restore_uses_the_named_computers_query_and_mutation() {
    let [status, resume] = CatalogOp::automation_restore();
    assert_eq!(
        (status.module, status.method, status.kind),
        ("basal", "flow.restore_status", CatalogKind::Query)
    );
    assert_eq!(
        (resume.module, resume.method, resume.kind),
        ("basal", "flow.restore_resume", CatalogKind::Mutate)
    );
    assert_eq!(
        paired_module(Op::BasalFlowRestoreStatus).ok(),
        Some("basal")
    );
    assert_eq!(
        paired_module(Op::BasalFlowRestoreResume).ok(),
        Some("basal")
    );
}

/// The five operations that bring a project's files between computers, by
/// method, and whether each is a read or a change.
const PROJECT_FILE_OFFERS: [(&str, CatalogKind); 5] = [
    ("backup.computers", CatalogKind::Query),
    ("project_files.sources", CatalogKind::Query),
    ("project_files.preview", CatalogKind::Query),
    ("backup.project_run", CatalogKind::Mutate),
    ("project_files.bring", CatalogKind::Mutate),
];

/// The five operations that bring a project's files, by their `Op`.
const PROJECT_FILE_OPS: [Op; 5] = [
    Op::BackupComputers,
    Op::ProjectFilesSources,
    Op::ProjectFilesPreview,
    Op::BackupProjectRun,
    Op::ProjectFilesBring,
];

/// The recorded engram frame `name` of the `engram-project-files-v1` set.
fn engram_sample(name: &str) -> Value {
    let all: Value =
        serde_json::from_str(fixture!("engram-project-files-v1/replies.json")).unwrap();
    let sample = all["samples"][name].clone();
    assert!(sample.is_object(), "no sample {name}");
    sample
}

/// The recorded refusal `name` as engram answers it.
fn engram_refusal(name: &str) -> ErrorBody {
    let sample = engram_sample(name);
    assert_eq!(sample["frame"], "error", "{name}");
    let reply = &sample["reply"];
    ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: reply.get("detail").cloned(),
    }
}

/// How another computer's backup stands and the three operations that turn it
/// on, which go to the computer the Backup & Restore place names.
const BACKUP_SETUP_OPS: [Op; 5] = [
    Op::BackupOverview,
    Op::BackupOverviewWatch,
    Op::BackupEnable,
    Op::BackupJoin,
    Op::BackupEnableCancel,
];

/// A request's parameters, as the app sends them; their content doesn't
/// matter to where the request may go.
fn project_params() -> Value {
    json!({"projectId": "example-project", "requestKey": "key-1"})
}

/// Of engram's operations, a paired computer is sent only the account's
/// computer list, the four that bring a project's files, and those that say
/// how its backup stands and turn it on, and they go to engram there. Every
/// other one, such as pausing or restoring on the Backup & Restore place,
/// stays on this computer, and the app has no operation for the files' watch
/// or a route's bind.
#[tokio::test]
async fn only_project_files_and_turning_on_backup_reach_engram_on_the_paired_link() {
    for op in PROJECT_FILE_OPS.into_iter().chain(BACKUP_SETUP_OPS) {
        assert_eq!(
            (paired_module(op).ok(), op.module()),
            (Some("engram"), "engram"),
            "{op:?}"
        );
        let (target, _, body) = request(op, &project_params());
        assert!(
            matches!(&target, RouteTarget::ManagementSurface { module_id } if module_id == "engram"),
            "{op:?}"
        );
        let (conn, fake) = paired(Fake::default());
        conn.call(op, &project_params(), call_options())
            .await
            .unwrap();
        let sent = fake.sent.lock().unwrap();
        let [
            Sent::Call {
                module,
                body: sent_body,
                ..
            },
        ] = sent.as_slice()
        else {
            panic!("expected one call for {op:?}, got {sent:?}");
        };
        assert_eq!((*module, sent_body), ("engram", &body), "{op:?}");
    }
    for &op in OPS.iter().filter(|op| op.module() == "engram") {
        if PROJECT_FILE_OPS.contains(&op) || BACKUP_SETUP_OPS.contains(&op) {
            continue;
        }
        let (conn, fake) = paired(Fake::default());
        let error = conn.call(op, &json!({}), call_options()).await.unwrap_err();
        assert!(
            fake.sent.lock().unwrap().is_empty(),
            "{op:?} reached the link"
        );
        assert!(
            matches!(&error, CallError::NotSent(source) if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op)),
            "{op:?}"
        );
    }
    for method in ["project_files.watch", "route.bind"] {
        assert!(
            OPS.iter().all(|op| op.name() != method),
            "{method} is an operation of the app"
        );
    }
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

fn engram_offer(op: Op, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: "engram",
        method: op.name(),
        kind,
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

/// The three reads go through the computer's offers as reads; its two
/// writes never do.
#[tokio::test]
async fn project_file_reads_leave_only_as_their_own_offered_query() {
    let engram = Arc::new(Engram::offering(PROJECT_FILE_OPS));
    let (binding, catalog) = observed(&engram).await;
    let Computer::Paired { fingerprint, link } = &binding.computer else {
        unreachable!()
    };
    let conn = Conn::Paired {
        fingerprint: fingerprint.clone(),
        link: link.clone(),
        name: None,
    };
    for op in PROJECT_FILE_OPS {
        let options = call_options();
        let result = conn
            .call_details(&binding, &catalog, op, &project_params(), options.clone())
            .await;
        let reads = std::mem::take(&mut *engram.reads.lock().unwrap());
        if matches!(op, Op::BackupProjectRun | Op::ProjectFilesBring) {
            let error = result.unwrap_err();
            assert!(
                matches!(&error, CallError::NotSent(source) if source.is::<DetailsUnavailable>()),
                "{op:?}"
            );
            assert!(reads.is_empty(), "{op:?} was read");
        } else {
            assert_eq!(result.unwrap(), br#"{"result":{}}"#, "{op:?}");
            assert_eq!(
                reads,
                [(
                    engram_offer(op, CatalogKind::Query),
                    request(op, &project_params()).2,
                    options.timeout
                )],
                "{op:?}"
            );
        }
    }
    assert_eq!(engram.changes(), 0);
}

/// Of every operation the app has, the send for a project's files hands
/// over only its two writes, each once, as a change that needs its own
/// offer and the computer's listing of projects, after the app's last
/// check, and with engram's wait for the receiving computer's confirmation.
#[tokio::test]
async fn the_project_file_send_hands_over_only_its_two_writes_once_each() {
    let engram = Arc::new(Engram::offering(DETAILS_OFFERS.iter().copied()));
    let (binding, catalog) = observed(&engram).await;
    for &op in OPS {
        let asked = AtomicUsize::new(0);
        let body = request(op, &project_params()).2;
        let result = catalog
            .send_project_files(
                &binding,
                (op, body.clone()),
                answering(&asked, true),
                &CancelWrite::default(),
            )
            .await;
        let handed = std::mem::take(&mut *engram.changes.lock().unwrap());
        if matches!(op, Op::BackupProjectRun | Op::ProjectFilesBring) {
            let offer = engram_offer(op, CatalogKind::Mutate);
            let listing = CatalogOp {
                module: "entorhinal",
                method: Op::ProjectsEnumerate.name(),
                kind: CatalogKind::Query,
            };
            assert_eq!(result.unwrap(), br#"{"result":{}}"#, "{op:?}");
            assert_eq!(
                handed,
                [Handed {
                    op: offer,
                    required: vec![listing, offer],
                    body,
                    deadline: CHECKED_WAIT,
                    cancelled: false,
                }],
                "{op:?}"
            );
            assert_eq!(asked.load(Ordering::SeqCst), 1, "{op:?}");
        } else {
            let error = result.unwrap_err();
            assert!(
                matches!(&error, CallError::NotSent(source) if source.is::<DetailsUnavailable>()),
                "{op:?}"
            );
            assert!(handed.is_empty(), "{op:?} was handed over");
            assert_eq!(asked.load(Ordering::SeqCst), 0, "{op:?}");
        }
    }
    assert!(engram.reads.lock().unwrap().is_empty());
}

/// A write leaves only while the computer offers that very write, on the
/// binding its offers were observed on. Every other offer, the other write
/// included, doesn't stand in for it.
#[tokio::test]
async fn the_project_file_send_needs_its_own_write_offered_on_the_observed_binding() {
    for op in [Op::BackupProjectRun, Op::ProjectFilesBring] {
        let others = DETAILS_OFFERS
            .iter()
            .copied()
            .filter(|offered| *offered != op);
        let engram = Arc::new(Engram::offering(others));
        let (binding, catalog) = observed(&engram).await;
        let asked = AtomicUsize::new(0);
        let cancel = CancelWrite::default();
        let error = send_files(&catalog, &binding, op, answering(&asked, true), &cancel)
            .await
            .unwrap_err();
        assert!(never_left(&error), "{op:?}");
        assert_eq!((engram.changes(), asked.load(Ordering::SeqCst)), (0, 0));

        let engram = Arc::new(Engram::offering(DETAILS_OFFERS.iter().copied()));
        let (binding, catalog) = observed(&engram).await;
        let replaced = Binding {
            number: 8,
            ..binding.clone()
        };
        let relinked = Binding {
            computer: Computer::Paired {
                fingerprint: "destination".into(),
                link: Arc::new(EngramLink(Some(engram.clone()))),
            },
            number: 7,
        };
        let unobserved = Binding {
            computer: Computer::Paired {
                fingerprint: "destination".into(),
                link: Arc::new(EngramLink(None)),
            },
            number: 7,
        };
        let without = unobserved.details_catalog().next().await;
        for (binding, catalog) in [
            (&replaced, &catalog),
            (&relinked, &catalog),
            (&unobserved, &without),
        ] {
            let error = send_files(catalog, binding, op, answering(&asked, true), &cancel)
                .await
                .unwrap_err();
            assert!(never_left(&error) && !maybe_sent(&error), "{op:?}");
        }
        assert_eq!((engram.changes(), asked.load(Ordering::SeqCst)), (0, 0));
    }
}

/// The app is asked last, right before the hand-over. A refusal, or a
/// cancel before the hand-over, sends nothing and says it never left; once
/// handed over, only the link can say it didn't leave.
#[tokio::test]
async fn the_project_file_send_asks_the_app_last_and_holds_back_on_a_no_or_a_cancel() {
    for op in [Op::BackupProjectRun, Op::ProjectFilesBring] {
        let engram = Arc::new(Engram::offering(DETAILS_OFFERS.iter().copied()));
        let (binding, catalog) = observed(&engram).await;

        let asked = AtomicUsize::new(0);
        let unasked = CancelWrite::default();
        let error = send_files(&catalog, &binding, op, answering(&asked, false), &unasked)
            .await
            .unwrap_err();
        assert!(never_left(&error) && !maybe_sent(&error), "{op:?}");
        assert_eq!((engram.changes(), asked.load(Ordering::SeqCst)), (0, 1));

        let cancelled = CancelWrite::default();
        cancelled.cancel();
        let error = send_files(&catalog, &binding, op, answering(&asked, true), &cancelled)
            .await
            .unwrap_err();
        assert!(never_left(&error) && !maybe_sent(&error), "{op:?}");
        assert_eq!((engram.changes(), asked.load(Ordering::SeqCst)), (0, 1));

        // Cancelled while the app is asked: the app's yes comes too late.
        let cancel = CancelWrite::default();
        let closing = cancel.clone();
        let close_then_agree = move || {
            closing.cancel();
            std::future::ready(true)
        };
        let error = send_files(&catalog, &binding, op, close_then_agree, &cancel)
            .await
            .unwrap_err();
        assert!(never_left(&error) && !maybe_sent(&error), "{op:?}");
        assert_eq!(engram.changes(), 0, "{op:?}");
    }

    // Once handed over, a cancel no longer holds it back, and what the link
    // answers decides whether it may have left.
    for (reply, left) in [
        (Err(PairedError::Failed(PairedFailure::TimedOut)), true),
        (
            Err(PairedError::Failed(PairedFailure::CannotBeReached)),
            true,
        ),
        (
            Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            false,
        ),
    ] {
        let cancel = Arc::new(CancelWrite::default());
        let engram = Arc::new(Engram {
            cancel_on_change: Some(cancel.clone()),
            ..Engram::offering(DETAILS_OFFERS.iter().copied()).answering([reply.clone()])
        });
        let (binding, catalog) = observed(&engram).await;
        let asked = AtomicUsize::new(0);
        let error = send_files(
            &catalog,
            &binding,
            Op::ProjectFilesBring,
            answering(&asked, true),
            &cancel,
        )
        .await
        .unwrap_err();
        assert_eq!(engram.changes(), 1, "{reply:?}");
        assert!(cancel.cancelled());
        assert_eq!(
            (maybe_sent(&error), !never_left(&error)),
            (left, left),
            "{reply:?}"
        );
    }
}

/// engram's `busy` on either write is its answer, which comes back to the
/// caller after the one dispatch, on a paired computer as on this one.
#[tokio::test]
async fn a_recorded_busy_comes_back_after_one_dispatch_here_and_paired() {
    for (op, name) in [
        (Op::BackupProjectRun, "project-run-busy"),
        (Op::ProjectFilesBring, "bring-busy"),
    ] {
        assert_eq!(engram_sample(name)["method"], op.name());
        let ErrorBody {
            code,
            message,
            detail,
        } = engram_refusal(name);
        // Paired: handed to the computer's link once.
        let engram = Arc::new(
            Engram::offering(DETAILS_OFFERS.iter().copied()).answering([Err(
                PairedError::Refused {
                    code,
                    message,
                    detail,
                },
            )]),
        );
        let (binding, catalog) = observed(&engram).await;
        let asked = AtomicUsize::new(0);
        let cancel = CancelWrite::default();
        let error = send_files(&catalog, &binding, op, answering(&asked, true), &cancel)
            .await
            .unwrap_err();
        assert_eq!(engram.changes(), 1, "{name}");
        assert!(!maybe_sent(&error), "{name}");
        let refusal = failure_of(error);
        assert_eq!(
            refusal.refusal().map(Refused::of),
            Some(Refused::Busy),
            "{name}"
        );

        // Here: `wire::call` sends a request again only for prefrontal's
        // `store_busy`, so engram's refusal comes back from the one send.
        let (target, _, _) = request(op, &project_params());
        let busy = Err(CallError::Module(engram_refusal(name)));
        assert_eq!(crate::wire::target_module(&target), "engram", "{name}");
        assert_eq!(
            crate::wire::busy_wait(crate::wire::target_module(&target), &busy),
            None,
            "{name}"
        );
    }
}
