//! The app's daemon surface without a UI: every operation it sends, how a
//! request is built and a reply's body unwrapped, how calls are sent and
//! retried, and how a failure reads in words for the person.

pub mod ability_access;
pub mod access_request;
pub mod account_choices;
pub mod agent_configuration;
pub mod agent_details;
pub mod agent_move;
pub mod allowance;
pub mod analytics;
pub mod answer_history;
pub mod app_confirm;
pub mod approvers;
pub mod archive;
pub mod artifacts;
pub mod ask_again;
pub mod ask_calls;
pub mod ask_keep;
pub mod ask_reopen;
pub mod asks;
pub mod avatars;
pub mod awaited;
pub mod backup;
pub mod bindings;
pub mod board;
pub mod bot_setup;
pub mod browser_detect;
pub mod cache_why;
#[cfg(test)]
mod callosum_recordings;
pub mod card_picks;
pub mod catalog;
mod catalog_title;
pub mod change_move;
pub mod cloud_catalog;
pub mod commands;
pub mod companion;
pub mod computer_add;
pub mod computer_ids;
pub mod computer_name;
pub mod computers;
pub mod conn;
pub mod connect;
pub mod connection_rules;
pub mod connections;
pub mod connectors;
pub mod consent;
pub mod context;
pub mod context_head;
pub mod copy_refused;
pub mod delivery;
pub mod details;
pub mod device_access;
pub mod device_approvals;
pub mod device_removal;
pub mod disk;
pub mod dnd;
pub mod download;
pub mod files;
pub mod fleet;
pub mod flows;
pub mod folder_browse;
pub mod folders;
pub mod graph;
pub mod harness_programs;
pub mod harness_switch;
pub mod head_model;
pub mod health;
pub mod hire;
pub mod identity;
pub mod import_run;
pub mod ladder_choices;
pub mod login;
pub mod mail;
pub mod map_states;
pub mod mc_import;
pub mod mcp_adapter;
pub mod media;
pub mod memories;
pub mod misses;
pub mod model_change;
pub mod model_names;
pub mod notes;
pub mod notices;
pub mod operator_confirmation;
pub mod outbox;
pub mod page;
pub mod paid_extras;
pub mod paired_approval;
pub mod pairing;
pub mod peers;
pub mod permission_setup;
pub mod permissions;
pub mod persona_authoring;
pub mod persona_flows;
pub mod phone_code;
pub mod picture_cache;
pub mod places;
pub mod plan_change;
pub mod plan_view;
pub mod plans;
pub mod plugin_access;
pub mod presence;
pub mod preview;
pub mod profile;
pub mod project_files;
pub mod projects;
pub mod quick_chat;
pub mod quick_sessions;
pub mod quota;
pub mod recognition;
pub mod reconnect;
pub mod recovery;
pub mod released;
pub mod remote_builds_eligibility;
pub mod remote_pairing;
pub mod remote_pairing_batch;
pub mod reporting;
pub mod residence;
pub mod restore_folder;
pub mod restore_run;
pub mod review_moves;
pub mod reviews;
pub mod rooms;
pub mod route_preview;
mod route_refusal;
pub mod routing_page;
pub mod runs;
pub mod saved_reset;
pub mod score_report;
pub mod sealed;
pub mod secret_rule;
pub mod secrets;
pub mod served;
pub mod session_facts;
pub mod sessions;
pub mod setting_status;
pub mod settings;
pub mod shared_permissions_use;
pub mod shells;
pub mod snapshot;
pub mod speech_models;
pub mod spend_limits;
pub mod start_anew;
pub mod start_status;
pub mod steps;
pub mod stop;
pub mod stop_all;
pub mod summarizer;
pub mod sync;
pub mod tool_display;
pub mod transcript;
pub mod trust_keys;
pub mod unsent;
pub mod updates;
pub mod upload;
pub mod usage_speed;
pub mod user_notices;
pub mod vault_answer;
pub mod vault_approval;
pub mod vault_cards;
pub mod voice;
pub mod wake;
pub mod work_row;
pub mod worker_control;
pub mod worker_roles;

/// A name or confirmation shown on one line must not change the line
/// breaks or reading order of the surrounding text. Each caller checks its
/// own length and spacing rules. A literal escape supplied by the service
/// stays visible as written.
pub fn disguises_text(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

use std::time::Duration;

use serde::Serialize;
use subc_client_rs::{CallOptions, CallReply, ConsumerOptions, SubcConsumer};
pub use subc_protocol::{BindIdentity, RouteTarget};

mod verification;
pub use verification::{OperationPrompt, operation_options, operation_prompt};

pub use conn::Reach;

/// Every operation the app sends to a module. Calls name one of these, never
/// a string, so the app's whole daemon surface is this list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// End one part's existing drain over the local connection's control channel.
    SupervisorDrainNow,
    ApproverList,
    ApproverDecide,
    MailAssignmentsRead,
    MailAssignmentsWatch,
    MailPrepare,
    MailCommit,
    MailResult,
    GmailSourceAddresses,
    GmailSourceState,
    GmailSourceStateWatch,
    GmailGapSeen,
    AppleMailSourceAddresses,
    AppleMailSourceState,
    AppleMailSourceStateWatch,
    AppleMailGapSeen,
    UsageStepsSubscribe,
    UsageStepsHosts,
    UsageStepsSummary,
    UsageStepsRead,
    UsageCacheSteps,
    /// How many tokens a second this computer's models wrote over the last
    /// minute, five minutes and hour.
    UsageSpeedRead,
    /// Spending Tracker's executions over a range, one row per job or
    /// standalone run, with their figures and the range's totals.
    UsageRunsList,
    /// The current state of executions already on screen, by key, over the
    /// list's own range and filters.
    UsageRunsRows,
    /// One execution in full, with a page of its calls.
    UsageRunsDetail,
    /// A notice when calls, charges or rebuilt summaries change the Runs ledger.
    UsageRunsSubscribe,
    SpendQuotaHistory,
    SpendFirstRecorded,
    SpendReport,
    SpendMultiplierReport,
    /// What was spent against each spend limit on this computer, today and
    /// this month.
    SpendLimitsStatus,
    /// What remains of each requested key's monthly allowance.
    AllowanceLeft,
    /// Which spending limits apply to each kind of media an Alfonso asks
    /// for, including any project limits. This read reserves nothing.
    SpendLimitsMediaCheck,
    /// The times a spend limit turned work away.
    SpendLimitsEvents,
    /// A notice when the spend limits' status or events change.
    SpendLimitsSubscribe,
    AgentFleetIdentity,
    /// Entorhinal's push of fleet identity changes, resumed from a read's
    /// token.
    AgentFleetIdentityWatch,
    AgentRename,
    AgentSetAvatar,
    AgentDispose,
    AgentArchive,
    AgentArchiveStatus,
    AgentArchiveWatch,
    AgentArchiveCancel,
    AgentArchiveTargets,
    AgentArchives,
    AgentRestore,
    AgentRestoreStatus,
    AgentRestoreWatch,
    AgentRestoreCancel,
    /// Entorhinal's move of an Alfonso to another computer: its start, the
    /// list of moves, one move's status and its stop.
    AgentMove,
    AgentMoves,
    AgentMoveStatus,
    AgentMoveAbort,
    ArchiveList,
    ArchiveRead,
    ArchiveTicket,
    ArchiveImportBegin,
    ArchiveImportAppend,
    ArchiveImportStatus,
    ArchiveImportCommit,
    ArchiveDelete,
    /// Backup and Restore's (engram's) app operations for the Backup &
    /// Restore place: how backups stand, storage, restore points, what one
    /// holds, computers and past runs, as reads, and the overview as a watch.
    BackupOverview,
    BackupOverviewWatch,
    BackupUsage,
    BackupList,
    BackupBrowse,
    BackupComputers,
    BackupHistory,
    BackupPause,
    BackupResume,
    /// A restore or an export runs as a job: started, read, cancelled and
    /// watched by its id.
    BackupRestoreStart,
    BackupRestoreStatus,
    BackupRestoreCancel,
    BackupExportStart,
    BackupExportStatus,
    BackupExportCancel,
    BackupJobWatch,
    /// Deleting restore points, previewed first, and changing the account's
    /// storage limit.
    BackupDeleteRestorePoints,
    BackupQuotaSet,
    /// Moving the account's recovery copy to the vault's recovery key.
    BackupRecoveryMove,
    BackupRevoke,
    /// Turning on backup for a computer: starting the setup with a storage
    /// limit, using the backups the account already has, and stopping either.
    BackupEnable,
    BackupJoin,
    BackupEnableCancel,
    /// Bringing a project's backed-up files from its folder on one computer
    /// to its folder on another: a backup of every folder of the project on
    /// the source, the source and destination folders of earlier copies,
    /// what a copy would change there, and the copy itself.
    BackupProjectRun,
    ProjectFilesSources,
    ProjectFilesPreview,
    ProjectFilesBring,
    ProjectsEnumerate,
    /// Which computers report a folder, without the paths or approvals.
    ProjectComputers,
    /// Notices that `ProjectComputers` may have changed and should be read
    /// again. Each names only a cursor, never a computer or a folder.
    ProjectComputersWatch,
    ProjectResolve,
    ProjectContext,
    UserGet,
    ProjectGetPack,
    ProjectCatalogDefaults,
    /// The projects the person removed, each with the name it had.
    ProjectRemoved,
    ProjectRegister,
    ProjectRegisterMany,
    ProjectApproveRoot,
    ProjectRebindRoot,
    ProjectRelocateRoot,
    ProjectApproveRootConfirmed,
    ProjectApproveWorkspaceRootConfirmed,
    ProjectAddRoot,
    ProjectRemoveRoot,
    ProjectAssignWorkspace,
    ProjectSetWorkspaceRoot,
    /// Removing a registration, never the folders it names. Only the exact
    /// preview the person saw can supply the digest for the write.
    ProjectRemovePreview,
    ProjectRemove,
    WorkspaceRemovePreview,
    WorkspaceRemove,
    /// A job that makes a new folder in a workspace's folder, empty or
    /// cloned from a repository, and adds it as a project: its start, one
    /// job's status by id, notices that statuses may have changed, and its
    /// cancel. A Projects form sends them to the computer it names.
    ProjectFolderAdd,
    ProjectFolderJob,
    ProjectFolderJobsWatch,
    ProjectFolderCancel,
    ProjectSetDomain,
    ProjectSetPack,
    ProjectClearPack,
    ProjectPackChangePreview,
    /// The kinds of project this computer knows, each with its default
    /// memory pack (Entorhinal 0.1.123 and later).
    ProjectKinds,
    /// The catalog packages this computer has recorded, and what uses each
    /// (Entorhinal 0.1.123 and later).
    CatalogInstalled,
    CatalogInstalledWatch,
    /// Ask this computer to check registries for updates, without changing its installs.
    CatalogCheckUpdates,
    /// Change automatic package updates only for the reviewed fleet and revision.
    CatalogAutoUpdatesSet,
    /// What uses one installed package, across the fleet: each Alfonso,
    /// project, computer or kind of project, with the module that reported
    /// the use.
    CatalogUsedBy,
    /// What removing a package from every user would detach, before the
    /// person confirms it.
    CatalogRemovePreview,
    /// Removes a package from everything that uses it, then uninstalls it,
    /// exactly as the preview the person confirmed said.
    CatalogRemoveFromAll,
    /// Prepares a review of adding or updating one package for the fleet,
    /// without changing anything: every package the change brings, each
    /// module's facts about it and the scripts it runs.
    CatalogReviewPrepare,
    /// Reads a prepared review again by its id.
    CatalogReviewGet,
    /// The permissions a review with these ticks would have signed. A read.
    CatalogReviewPickedGrants,
    /// One range of a script a review names, by the review's handle for it.
    CatalogReviewSource,
    /// The files an update review changes in one package, compared from the
    /// two archives the review names.
    CatalogReviewCompare,
    /// Applies the review the person read, named by its id and digest, under
    /// the request key of that one press. The only write of the six.
    CatalogReviewApply,
    /// How an apply sent under a request key ended, when its answer was
    /// lost.
    CatalogReviewStatus,
    /// Checks a prepared release folder for publication, without changing
    /// anything: each package it holds, at its version with its archive's
    /// digest, and the digest of the whole release, which a publish quotes.
    CatalogPreviewRelease,
    /// Signs and uploads the release the person reviewed, named by the
    /// digest its preview gave, under the request key of that one press.
    CatalogPublishRelease,
    /// The publisher names this computer may publish under, as the Catalog
    /// service verified them, without changing anything.
    CatalogPublishableScopes,
    AgentForSession,
    AgentSessionForRunner,
    /// A session's binding, including the runner that hosts it, if any.
    AgentSessionForHarness,
    /// Open session bindings and their incremental changes, per Alfonso.
    AgentSessions,
    AgentSessionsWatch,
    AgentAvatarRead,
    /// Where each of several Alfonsos lives, by Entorhinal's placement claims.
    AgentWhereMany,
    /// Notices to read the places again when Entorhinal's view changes.
    AgentWhereWatch,
    /// This computer's name among the computers that share an identity log.
    NodeSelf,
    /// This computer's own view of the hub's members, read to know every
    /// computer a shared project's removal must review. Never sent to a
    /// paired computer: only this computer's view names this computer.
    HubMembers,
    /// Prefrontal's fleet view: every Alfonso's session, activity, board
    /// summary, running work and ask count, then their changes, pushed.
    CoreFleetStatusWatch,
    CoreDndSet,
    CoreDndClear,
    CorePersonaFlowsList,
    CorePersonaFlowsOverride,
    /// An Alfonso's board.
    CoreBoardState,
    /// Full snapshots of the jobs that have an approval card on this computer.
    CoreAwaitedApprovalsWatch,
    /// The asks waiting on the person, and their changes, pushed; and what
    /// the person does with one: answer it, ask the agent about it, dismiss it.
    CoreAsksPending,
    CoreAsksWatch,
    CoreAskAnswer,
    CoreAskClarify,
    /// Dismisses a question only at the revision the person saw; a question
    /// the agent changed since is refused and stays open.
    CoreAskDismissChecked,
    /// Parks a question, with an optional note, or unparks it.
    CoreAskKeepForLater,
    /// Opens a closed question at the revision the person saw.
    CoreAskReopen,
    /// One ask by id, open or closed, with how it ended.
    CoreAskGet,
    /// The messages two Alfonsos wrote to each other, newest first.
    CorePeerThread,
    /// The notices agents and the system send the person, their changes,
    /// and what the person does with one: mark it read, dismiss it, or mute
    /// its sender or its kind for a while.
    CoreNoticeList,
    CoreNoticeWatch,
    CoreNoticeRead,
    CoreNoticeDismiss,
    CoreNoticeMute,
    CoreNoticeUnmute,
    /// Uploading a file for an ask answer or a question about an ask.
    CoreAttachmentBegin,
    CoreAttachmentAppend,
    CoreAttachmentStatus,
    CoreAttachmentCommit,
    /// An Alfonso's delegated work and timeline.
    CoreAgentDetails,
    CoreAgentPersonaChoices,
    CoreAgentSetPersona,
    /// What an Alfonso is made of, as its persona lets the person change
    /// it: the read, the hint after which the app reads again, and one
    /// batch of changes.
    CoreAgentConfiguration,
    CoreAgentConfigurationWatch,
    CoreAgentConfigure,
    /// Which role each kind of worker an Alfonso starts runs.
    CoreWorkerRoles,
    /// Hiring an Alfonso: its making, step by step, under one request key,
    /// and changing what a hire is in charge of afterwards.
    CoreAgentHire,
    /// Open a session with its first message on the owning computer.
    CoreSessionOpen,
    /// List sessions on the owning computer.
    CoreSessionList,
    /// Watch session changes on the owning computer.
    CoreSessionWatch,
    /// Delete a session from the owning computer.
    CoreSessionDelete,
    CoreSessionRename,
    /// Change the model a session's next message uses, on the owning
    /// computer.
    CoreSessionSetModel,
    /// Ask the owning computer what this selection would change in the current turn.
    CoreSessionModelChangeCosts,
    /// Read the owning computer's quick-session persona choices.
    CoreSessionPersonas,
    /// Programs registered for a new Fonso or quick session on the chosen computer.
    CoreChatHosts,
    /// Replace the owning computer's three quick-session persona choices.
    CoreSessionSetPersonas,
    /// The person's private personas on one computer: the versions it keeps,
    /// one version in full, saving a new one (made, edited or copied from
    /// another), deleting one version, and the instructions a draft or a
    /// kept version would give, without saving anything.
    CorePersonaList,
    /// Streams changes to `persona.list` on this computer, by snapshots or hints.
    CorePersonaListWatch,
    CorePersonaRead,
    CorePersonaRequestStatus,
    CorePersonaSave,
    /// Save a private persona and give it to the named Fonso together.
    CorePersonaSaveForAgent,
    CorePersonaDelete,
    CorePersonaPreview,
    /// Writes one kept private version, at its exact digest, as a release
    /// folder for the Catalog, and answers the folder's path with the
    /// manifest it wrote. It publishes nothing.
    CorePersonaPublishPrepare,
    CoreAgentSetPurpose,
    /// Changing which workspace head a head reports to, or putting it back
    /// under the person. Prefrontal asks for the computer's check first.
    CoreAgentSetSupervisor,
    CoreAgentOpenWork,
    CoreWorkScoreReport,
    /// One piece of delegated work, even outside an Alfonso's loaded pages.
    CoreWorkRow,
    CoreWorkerControlState,
    CoreWorkerControl,
    /// Changing the model, effort and service tier of an Alfonso a runner
    /// hosts, from its next run.
    CoreRunnerHeadSetModel,
    /// Ask the owning computer what this selection would change in the current turn.
    CoreRunnerHeadModelChangeCosts,
    /// What waits in a newer plan for an Alfonso a runner hosts, and
    /// applying it at once.
    CoreRunnerHeadPendingChanges,
    CoreRunnerHeadFlush,
    /// Moving an Alfonso to another harness (the program its chat runs in):
    /// the start, the stop, and the move's progress read once or followed.
    CoreAgentSwitchHarness,
    CoreAgentSwitchHarnessCancel,
    CoreAgentSwitchStatus,
    CoreAgentSwitchStatusWatch,
    /// The harnesses a move may go to, each with whether it is offered.
    CoreAgentSwitchTargets,
    /// Bringing chats and project knowledge from Magic Context 0.49 into
    /// the stack: the start, a row's Try again, and the run read once,
    /// listed or followed.
    CoreImportStart,
    CoreImportRetry,
    CoreImportStatus,
    CoreImportList,
    CoreImportWatch,
    /// What Magic Context 0.49 left on this computer, for that import: its
    /// chats, and the projects with memories or notes still to bring.
    McImportScan,
    McImportProjects,
    /// The models, efforts and tiers an Alfonso on a given runner may choose.
    RoutingHeadChoices,
    /// How a consult or campaign ran, step by step.
    CoreWorkGraph,
    CoreWorkGraphWatch,
    /// An Alfonso's reviews, and an artifact's size and bytes.
    CoreReviewList,
    /// Every artifact and review the Alfonsos own, or a workspace's, a
    /// project's or one Alfonso's, newest first and paged.
    CoreArtifactListForUser,
    CoreArtifactListForUserWatch,
    CoreReviewListForUser,
    CoreReviewListForUserWatch,
    CoreArtifactStat,
    CoreArtifactRange,
    /// What an artifact is, file or link, before the reader shows it.
    CoreArtifactGet,
    /// A page of a file on this computer, for the reader a file link opens.
    CoreFileRead,
    CoreFileReadRange,
    /// The immediate children of a folder opened in the reader.
    CoreDirList,
    /// Agent Coordination's folders-only listing on a paired computer, for
    /// the folder picker that adds one of that computer's folders to a
    /// project: its home and drives, or one page of a folder's subfolders.
    /// It lists no files, and it is only ever asked of the paired computer
    /// that holds the Alfonso whose details are open.
    CoreFolderBrowse,
    /// Agent Coordination reviews only the chats on its own computer. A
    /// removal receipt is shared, but each computer reports its own results.
    CoreProjectRemovalReview,
    CoreProjectRemovalStatus,
    /// An agent's HTML page sealed with the files it references, for the
    /// page view.
    CorePageBundle,
    /// Approval cards waiting on the person, pushed, and the person's answer
    /// to one.
    ConsentList,
    ConsentGet,
    /// The permissions an answer with these ticks would have signed. A read.
    ConsentPickedGrants,
    /// The text a card keeps in Approvals' memory only (its temporary
    /// preview), with the challenge an approve of that card must carry.
    ConsentPreviewOpen,
    ConsentWatch,
    ConsentAnswer,
    /// The answers given on one computer, and deleting them all there.
    ConsentHistory,
    ConsentHistoryDelete,
    /// The vault's grant of secret access.
    VaultSecretApprove,
    /// The same with this computer's signature, which a paired computer's
    /// vault takes too. An unsigned one never leaves this computer.
    VaultSecretApproveSigned,
    VaultSecretDelete,
    VaultAccessApprove,
    VaultPhoneKeysRegister,
    VaultSecretHome,
    VaultSecretList,
    VaultSecretCopiesCheck,
    VaultSecretCopies,
    ConnectorsList,
    ConnectorsWatch,
    /// The local MCP servers' own list, from the adapter that starts them:
    /// each server's state and sandbox, and the sandboxes this computer can
    /// offer. The watch says when to read the list again.
    McpAdapterList,
    McpAdapterWatch,
    /// The programs other makers' sign-ins and models work through, such as
    /// Claude Code: how each stands on this computer, installing one, and
    /// removing CortexKit's own copy.
    HarnessStatus,
    HarnessInstall,
    HarnessRemove,
    HarnessChooseFolder,
    /// The Local AI Engine's models that turn speech into text on this
    /// computer: its list, a download and how it stands, stopping one, and
    /// removing a model.
    SpeechModels,
    SpeechModelDownload,
    SpeechModelStatus,
    SpeechModelStop,
    SpeechModelRemove,
    VaultOperator,
    /// Asking the vault to give a part of CortexKit a permission. The vault
    /// files an approval card for it, which the person answers.
    VaultAccessRequest,
    /// Keeping one value of a synced name that two computers saved differently.
    VaultSyncResolve,
    /// Changing a login on the paired computer that keeps it, from a computer
    /// that only has a copy. The vault there asks the person on this one. This
    /// computer's own logins are changed with [`Op::VaultOperator`].
    VaultManageLogout,
    VaultManageRemove,
    VaultManageReactivate,
    VaultManageSetPlan,
    VaultManageClearCondition,
    /// Telling the vault which approval key this desktop has here, and that
    /// it has none any more. The vault takes only the key Connected Devices
    /// names for this computer.
    VaultDesktopKeyRegister,
    VaultDesktopKeyRemove,
    /// The approval key that the vault keeps for this desktop, on a computer
    /// whose system has no key store: whether there is one, making it, signing
    /// with it after the CortexKit service checked the person, and removing it.
    VaultApproverKeyStatus,
    VaultApproverKeyCreate,
    VaultApproverSign,
    VaultApproverTransferAllow,
    VaultApproverKeyDelete,
    /// The second key that the vault keeps for this desktop, which signs an
    /// everyday permission without asking the person: whether there is one,
    /// making it, and one signature.
    VaultApproverTapKeyStatus,
    VaultApproverTapKeyCreate,
    VaultApproverTapSign,
    VaultLoginProviders,
    VaultLoginStart,
    VaultLoginComplete,
    VaultLoginCancel,
    VaultLoginWatch,
    /// Adding a company AI gateway's key with its fixed settings, and a
    /// plain key kept under a name the vault's catalog doesn't know.
    VaultGatewayCreate,
    VaultApiKeyCreate,
    /// What an install card's providers need and whether each is connected,
    /// a key saved with the fields a provider lists, and approving several
    /// vault requests with one check.
    VaultConnectDescribe,
    VaultKeyCreate,
    VaultSecretApproveBatch,
    /// The vault's recovery key: its state, making new words and keeping
    /// them once the person has written them down, and throwing away a
    /// change to it that didn't finish.
    VaultRecoveryStatus,
    VaultRecoveryPrepare,
    VaultRecoveryConfirm,
    VaultRecoveryLockConfirm,
    VaultRecoveryDiscard,
    /// A passkey file: a small copy of the recovery key sealed so that one
    /// passkey opens it. The vault prepares the passkey's input, then seals
    /// the file with what the passkey answered, after this computer's check.
    VaultRecoveryPasskeyPrepare,
    VaultRecoveryPasskeySeal,
    VaultRecoveryPasswordFileCreate,
    /// Taking the recovery key the person's other computers keep onto this
    /// computer, from its 24 words, a passkey file or a password file, after
    /// this computer's check.
    VaultRecoveryImport,
    VaultRecoveryTransferStatus,
    VaultRecoveryTransferStart,
    VaultRecoveryTransferCancel,
    /// The GitHub accounts this computer's vault is connected to, and one
    /// page of the repositories one of them can see. They read this
    /// computer's own vault, whichever computer a new folder is made on.
    GithubInstallations,
    GithubInstallationRepositories,
    /// The standing permissions the person gave, and revoking one.
    PermissionsList,
    PermissionsRevoke,
    PermissionsWentBackSeen,
    FleetSettingPublish,
    PermissionsPrepare,
    FleetRecordPublish,
    /// Which plugins installed on this computer an Alfonso may use, and
    /// turning one on (after this computer's own check, which Service
    /// Connections asks for) or off.
    PluginAccessList,
    /// What the person would sign so that a plugin turned on for an Alfonso
    /// counts on all of their computers. A read: it keeps nothing.
    PluginAccessPrepare,
    PluginAccessGrant,
    PluginAccessRevoke,
    /// The abilities installed on this computer that an Alfonso may turn on,
    /// such as reading its calendars: the list with the Alfonso's access to
    /// each, what one may reach, turning one on with what it may reach
    /// (after this computer's own check, which Browser and Computer Use
    /// asks for), and turning one off.
    AbilityAccessList,
    AbilityAccessChoices,
    AbilityAccessGrant,
    AbilityAccessRevoke,
    /// Whether Browser and Computer Use finds the stable version of Google
    /// Chrome on this computer, under the settings it runs with now. The
    /// module never starts Chrome to answer.
    BrowserDetect,
    /// What macOS allows a module's programs now, for the rows of the
    /// permission inventory it is asked about. A read: it asks macOS for
    /// nothing.
    PermissionStatus,
    /// Ask macOS about one permission of the verified Browser and Computer Use process.
    PermissionRequest,
    RemoteBuildsEligibility,
    /// What Service Connections knows of the services outside this computer:
    /// each connection's health, each Alfonso's GitHub bot, and each web
    /// search provider's searches this month; and a watch that names the
    /// overview's digest whenever it changes.
    ConnectionsOverview,
    GithubBot,
    GithubCoverage,
    ConnectionsSignInScopes,
    ConnectionsWatch,
    /// Change whether a plugin connection asks for more access.
    ConnectionsAskForAccessSet,
    /// The tools a plugin's server lists through one of Service Connections'
    /// connections, each with its state and label; approving one held tool at
    /// the revision the person saw; and switching one tool off or on, or
    /// changing its label. Approving, switching on and labelling read only
    /// make Service Connections ask this computer's own check first.
    ConnectionsTools,
    ConnectionsToolsApprove,
    ConnectionsToolsSet,
    /// Adding a server the person names by its address to Service
    /// Connections on this computer, with the Alfonsos picked to use it,
    /// after this computer's own check, which Service Connections asks for.
    ConnectionsAddMcp,
    /// Removing an added server with all access to it, and accepting the
    /// changed settings entry of a local one. Service Connections asks this
    /// computer's own check for both.
    ConnectionsRemoveMcp,
    ConnectionsAcceptMcpChange,
    /// Setting or clearing one search provider's monthly limit.
    SearchSetMonthlyLimit,
    /// What Alfonsos may do with one of Service Connections' connections:
    /// each action's setting with the connection's rules, and the history of
    /// what Alfonsos did through it; changing one action's setting (moving it
    /// to Allow after this computer's own check, which Service Connections
    /// asks for), adding a rule (an allowing one after that check), and
    /// removing a rule by its id.
    ConnectionPoliciesList,
    ConnectionAuditList,
    ConnectionPolicySet,
    /// What the person would sign so that an allowing rule counts on all of
    /// their computers. A read: it keeps nothing.
    ConnectionRulePrepare,
    ConnectionRuleAdd,
    ConnectionRuleRevoke,
    /// Where the person is: whether this app is in use and which Alfonsos'
    /// chats it shows, so Prefrontal can send an ask to the desktop, the phone
    /// or nowhere.
    PresenceReport,
    /// A model's facts from Fusiform's catalog: here its context window and
    /// the most it writes per request.
    FusiformCatalogGet,
    FusiformPlanPrices,
    /// One review with its notes and their threads.
    CoreReviewGet,
    /// The person's own review of a file or an attachment: opening one with
    /// its first notes, and a later round of notes on another version, with
    /// their replies and the states they gave notes.
    CoreReviewCreate,
    CoreReviewRound,
    /// The files a code change under review touches, with their hunks.
    CoreReviewDiff,
    /// The rooms the person can see, and their changes, pushed.
    CoreRoomsList,
    CoreRoomsWatch,
    /// One room's events and members, and a post or a signal, such as
    /// agreement, to it as the person.
    CoreRoomRead,
    CoreRoomPostsWatch,
    CoreRoomRepair,
    CoreRoomDismissRejected,
    CoreRoomPost,
    CoreRoomSignal,
    /// Adding an Alfonso to a room, and taking one out, as the person.
    CoreRoomInvite,
    CoreRoomRemove,
    /// Making a room with the person as its human creator, taking a seat in
    /// one, leaving one, and adjourning one.
    CoreRoomCreate,
    CoreRoomJoin,
    CoreRoomLeave,
    CoreRoomAdjourn,
    /// Moving the person's read position in a room forward.
    CoreRoomMarkRead,
    /// Where Prefrontal sent approval cards, asks or room mentions: to this
    /// desktop, to the phone, or nowhere; read once, or followed as Prefrontal
    /// decides.
    CorePresenceDeliveryGet,
    CorePresenceDeliveryWatch,
    /// The account's other computers this one can pair with, and unpairing
    /// one.
    CallosumCandidates,
    CallosumCandidatesWatch,
    CallosumUnpair,
    /// Turning a sharing switch of a paired computer on or off.
    CallosumSharingSet,
    /// Renaming this computer in the account's device list.
    CallosumRename,
    /// The account's pending device joins and removals, and answering one.
    CallosumDeviceApprovalsRead,
    CallosumDeviceApprovalsWatch,
    CallosumDeviceApprovalAnswer,
    CallosumApprovalKeyConfirm,
    CallosumConsentKeyStatus,
    /// Removes this desktop's own approval key from a paired computer.
    CallosumConsentKeyRemove,
    /// This desktop's second key, as a paired computer has it registered:
    /// reading that, and registering it.
    CallosumTapKeyStatus,
    CallosumTapKeyRegister,
    CallosumPresenceWatch,
    CallosumPresenceAnswer,
    /// This computer's own registration of this desktop's approval key, which
    /// lets the desktop approve requests from this computer: reading it,
    /// registering a key and removing it.
    CallosumLocalApprovalKeyStatus,
    CallosumLocalApprovalKeyRegister,
    CallosumLocalApprovalKeyRemove,
    /// The same of this computer's own registration of the second key.
    CallosumLocalTapKeyStatus,
    CallosumLocalTapKeyRegister,
    /// The installed flows, one in full, and uninstalling one.
    BasalFlowOverview,
    BasalFlowOverviewWatch,
    BasalFlowDetails,
    BasalFlowUninstall,
    BasalFlowDisable,
    BasalFlowEnable,
    BasalFlowTemplates,
    BasalFlowRestoreStatus,
    BasalFlowRestoreResume,
    /// Pairing with one of them: opening a window, its states, pushed, the
    /// person's answer to the code, and cancelling.
    CallosumPairOpen,
    CallosumPairWatch,
    CallosumPairConfirm,
    CallosumPairCancel,
    /// Ask this computer to introduce two of its paired computers.
    CallosumIntroduce,
    CallosumStartAnew,
    CallosumSharedPermissionsUse,
    /// Adding a phone to this computer by a code it scans: opening the
    /// code's window, its states, pushed, the four words the person typed,
    /// and ending it.
    CallosumPhoneCodeOpen,
    CallosumPhoneCodeWatch,
    CallosumPhoneCodeConfirm,
    CallosumPhoneCodeCancel,
    /// Begin adding a new computer by the code it shows.
    CallosumComputerAddOpen,
    CallosumComputerAddConfirm,
    CallosumComputerAddDecline,
    CallosumComputerAddRead,
    CallosumComputerAddWatch,
    CallosumComputerAddTakeBack,
    /// Ask this computer for the app enrollment authorized by adding it by code.
    CallosumCompanionAuthorize,
    CallosumDeviceRemovalOtherStart,
    CallosumDeviceRemovalOtherState,
    CallosumDeviceRemovalOtherConfirm,
    CallosumDeviceRemovalOtherCancel,
    /// Adding a phone or app to an already paired computer, and managing who may do it.
    CallosumRemotePairingCandidatesRead,
    CallosumRemotePairingOpen,
    CallosumRemotePairingWatch,
    CallosumRemotePairingConfirm,
    CallosumRemotePairingCancel,
    CallosumRemotePairingPermissionSet,
    /// Pairing a phone or app with several of this computer's computers at
    /// once: opening the batch, its states, pushed, and cancelling it.
    CallosumRemotePairingBatchOpen,
    CallosumRemotePairingBatchWatch,
    CallosumRemotePairingBatchCancel,
    /// This app's own side of such a batch when this computer confirms it:
    /// the offer it receives, accepting it, and reporting each exchange.
    CallosumRemotePairingOfferWatch,
    CallosumRemotePairingOfferAccept,
    CallosumRemotePairingOfferReport,
    CallosumVaultHoldClear,
    /// The inventory of paired devices and their tunnels, whole on each
    /// change, and once.
    CallosumDevicesWatch,
    CallosumDevicesRead,
    /// The Connected Devices identity of the computer running this app.
    CallosumIdentityRead,
    /// The local Connected Devices enrollment, independent of the machine key.
    CallosumAccountRead,
    /// This computer and the paired ones, each with its machine id beside its
    /// fingerprint and its name.
    CallosumComputersRead,
    /// What forms of shared settings the computers in this account can read.
    CallosumFleetComputersRead,
    /// Delivery of shared settings, each identified by its record id and digest.
    CallosumFleetRecordStatus,
    /// The same full delivery snapshot on open and whenever it changes.
    CallosumFleetRecordStatusWatch,
    /// What a paired phone or app may use on this computer.
    CallosumDeviceAccessRead,
    CallosumDeviceAccessWatch,
    CallosumDeviceAccessPreview,
    CallosumDeviceAccessSave,
    CallosumDeviceAccessReset,
    /// Every provider account's quota reading, and a push when one changes.
    InsulaUsageGet,
    InsulaUsageWatch,
    InsulaUseSavedReset,
    /// The reader from Occipital, the apps' chat server, for the
    /// sessions a runner hosts: Broca's workers and the heads on Thalamus's
    /// runners. Also a message from the person into one, stopping its
    /// running turn, and stopping everything its Alfonso started.
    OccipitalTranscriptPage,
    /// The session's effective attachment bounds, including runner limits.
    OccipitalSessionDetails,
    OccipitalRemovalPreview,
    OccipitalRemovalStatus,
    /// Display names for model ids, including the models in fallback claims.
    OccipitalModelNames,
    /// Commands the person can preview and run through Occipital's relay.
    OccipitalCommandsList,
    OccipitalCommandsPreview,
    OccipitalCommandsRun,
    /// A chat as one list of finished entries: a watch that opens with the
    /// newest of them or with what changed since a number the app names, and
    /// a read of any other part.
    OccipitalChatWatch,
    OccipitalChatRead,
    /// Takes messages of the person's off such a list that were refused, or
    /// that may never have arrived.
    OccipitalChatTakeBack,
    OccipitalSendMessage,
    /// Atomically replace one terminal quota refusal on the selected model.
    OccipitalRetryUnsent,
    /// "Send now": a message waiting behind the running turn moves into it.
    OccipitalPromoteSend,
    OccipitalStop,
    OccipitalStopAll,
    /// The system text and tools a session's model is given, from the plan
    /// in force on the session ([`plan_view`]).
    OccipitalRequestContext,
    /// Uploading a file into a session Occipital serves, for a message to name
    /// by its path: starting it, a chunk of its bytes, how much has landed,
    /// and placing it once all has.
    OccipitalUploadBegin,
    OccipitalUploadChunk,
    OccipitalUploadStatus,
    OccipitalUploadFinish,
    /// Placing a file Occipital holds for the model's prompt in the
    /// session's project instead.
    OccipitalUploadPlace,
    /// An image a chat references, by its digest: a thumbnail, or a piece of
    /// the original.
    OccipitalMedia,
    OccipitalToolViews,
    OccipitalToolTemplate,
    OccipitalToolDetail,
    OccipitalViewRead,
    /// Command rows and their printed output, followed only in the open call.
    ShellsWatch,
    ShellsOutput,
    /// The person's Stop on a running command: AFT ends it as the agent's own
    /// kill would, and says how it ended.
    ShellsStop,
    /// Magic Context's app read service: one session's data by section,
    /// what each message is in context, and a watch that names the sessions
    /// that changed.
    McSessionData,
    McContextStates,
    McContextWatch,
    /// The messages Magic Context puts ahead of a session's conversation, as
    /// the model reads them.
    McContextHead,
    /// One chunk of one section of that head: its text, or the memory
    /// image's data.
    McContextHeadSection,
    /// Why Magic Context built particular versions of a session's view.
    McContextCacheWhy,
    /// The person's memories, pending observations and candidate facts.
    McMemoriesStats,
    McMemoriesPage,
    McMemoriesGet,
    /// Which of a project's memories a new context for one of its
    /// Alfonsos, or for any at a given limit, would hold, in rank order.
    McMemoriesFit,
    McObservationsPage,
    McFactsPage,
    /// Every project that has a memory or a note in Magic Context's store, of
    /// those that exist and of those that were removed.
    McProjectsList,
    /// Dreamer schedules and recorded runs, and managed sessions and notes.
    McDreamerStatus,
    McDreamerRuns,
    McDreamerRun,
    McSessionsPage,
    McNotesPage,
    /// Magic Context's review and recorded outcomes for one computer.
    McProjectRemovalReview,
    McProjectRemovalStatus,
    /// Settings checks what a voice message model needs on this computer.
    ColliculusEngines,
    /// Tells Voice & Media that a recording has begun, so that its model is
    /// ready when the recording ends. Starts no job.
    ColliculusPrepare,
    /// Turning a voice message into text through Voice & Media: an
    /// Alfonso's word list and privacy, the recording's upload, the job
    /// that transcribes it, its state and its text.
    ColliculusContextForAgent,
    ColliculusUploadBegin,
    ColliculusUploadAppend,
    ColliculusUploadCommit,
    ColliculusSubmit,
    ColliculusStatus,
    ColliculusResult,
    /// Routing's pick of the engine that transcribes a voice message.
    RoutingSelect,
    /// Settings reads Routing's task list when the person opens Check a task.
    RoutingDescribe,
    /// Settings’ read-only check of a typical task against the saved rules.
    RoutingWhatIf,
    /// Settings reads the accounts a preferred account order can name.
    RoutingAccountChoices,
    /// Settings reads the models and efforts allowed for one task.
    RoutingLadderChoices,
    /// AI Model Routing's settings page, as saved or with the person's
    /// changes so far. Asking for it saves nothing.
    RoutingSettingsPage,
    /// Which model would get a job of a given difficulty, under the settings
    /// that page shows. Nothing is run or saved.
    RoutingSettingsSimulate,
}

/// Which earlier changes a change to a paired computer waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeOrder {
    /// None: it goes out at once, even while an earlier one has no answer.
    Now,
    /// The earlier ones of the same module that go in turn, until the
    /// outcome of each is known.
    InTurn,
}

impl Op {
    /// Third-Party Harnesses distinguishes the person from a chat by a route
    /// that names no session. Even a folder choice for a particular chat uses
    /// that route: the request body names the chat, not the caller identity.
    fn is_for_no_session(self) -> bool {
        matches!(
            self,
            Self::HarnessStatus
                | Self::HarnessInstall
                | Self::HarnessRemove
                | Self::HarnessChooseFolder
        )
    }

    /// When this change goes out to a paired computer, compared with the
    /// app's other changes there. This is the one place that decides it.
    ///
    /// Only what stops running work goes at once: the person presses it
    /// because something is under way, so it must not wait for that. None of
    /// these needs an earlier change to have arrived, because each is about
    /// what ran when it was pressed: the stop of a turn names that turn, the
    /// stop of a command its task, and Stop everything the running turn when
    /// there is one. A message still on its way starts a later turn, which
    /// they are not meant for. An interrupt, which sends a message and then
    /// stops the turn, waits for the message's own answer before its stop.
    ///
    /// Everything else goes in turn, in particular:
    /// - "Send now" ([`Op::OccipitalPromoteSend`]) moves a waiting message
    ///   into the running turn, so it needs the message to be there first.
    ///   So does taking a message back ([`Op::OccipitalChatTakeBack`]).
    /// - The pieces of an upload, which are taken one after the other.
    /// - The cancels of a job (an archive, a move, a new folder), which act
    ///   on a job an earlier change of the same module started.
    pub fn change_order(self) -> ChangeOrder {
        match self {
            Self::OccipitalStop | Self::OccipitalStopAll | Self::ShellsStop => ChangeOrder::Now,
            _ => ChangeOrder::InTurn,
        }
    }

    /// Which operations the transport can carry over a paired link. The caller
    /// still chooses the destination for each operation.
    pub fn reach(self) -> Reach {
        match self {
            Self::HarnessStatus => Reach::Holder,
            Self::OccipitalTranscriptPage
            | Self::OccipitalChatWatch
            | Self::OccipitalChatRead
            | Self::OccipitalChatTakeBack
            | Self::OccipitalSessionDetails
            | Self::OccipitalRemovalPreview
            | Self::OccipitalRemovalStatus
            | Self::OccipitalRequestContext
            | Self::OccipitalMedia
            | Self::OccipitalToolViews
            | Self::OccipitalToolTemplate
            | Self::OccipitalToolDetail
            | Self::OccipitalViewRead
            | Self::OccipitalCommandsList
            | Self::OccipitalCommandsPreview
            | Self::OccipitalCommandsRun
            | Self::OccipitalSendMessage
            | Self::OccipitalRetryUnsent
            | Self::OccipitalPromoteSend
            | Self::OccipitalStop
            | Self::OccipitalStopAll
            | Self::OccipitalUploadBegin
            | Self::OccipitalUploadChunk
            | Self::OccipitalUploadStatus
            | Self::OccipitalUploadFinish
            | Self::OccipitalUploadPlace
            | Self::AgentSessions
            | Self::AgentSessionsWatch
            | Self::AgentSessionForHarness
            | Self::AgentForSession
            | Self::CoreBoardState
            | Self::CoreAwaitedApprovalsWatch
            | Self::CoreAskAnswer
            | Self::CoreAskClarify
            | Self::CoreAsksPending
            | Self::CoreAsksWatch
            | Self::CoreAskDismissChecked
            | Self::CoreAskKeepForLater
            | Self::CoreAskReopen
            | Self::CoreAskGet
            | Self::CoreDndSet
            | Self::CoreDndClear
            | Self::CoreAgentPersonaChoices
            | Self::CoreAgentHire
            | Self::CoreSessionOpen
            | Self::CoreSessionList
            | Self::CoreSessionWatch
            | Self::CoreSessionDelete
            | Self::CoreSessionRename
            | Self::CoreSessionSetModel
            | Self::CoreSessionModelChangeCosts
            | Self::CoreSessionPersonas
            | Self::CoreChatHosts
            | Self::CoreSessionSetPersonas
            | Self::CorePersonaList
            | Self::CorePersonaListWatch
            | Self::CorePersonaRead
            | Self::CorePersonaRequestStatus
            | Self::CorePersonaSave
            | Self::CorePersonaSaveForAgent
            | Self::CorePersonaDelete
            | Self::CorePersonaPreview
            // A release folder is written on the computer that keeps the
            // private persona, and is checked and published from there.
            | Self::CorePersonaPublishPrepare
            | Self::CatalogPreviewRelease
            | Self::CatalogPublishRelease
            // So are the publisher names it may publish under.
            | Self::CatalogPublishableScopes
            | Self::CoreArtifactListForUser
            | Self::CoreArtifactListForUserWatch
            | Self::CoreReviewListForUser
            | Self::CoreReviewListForUserWatch
            | Self::CoreReviewList
            | Self::CoreArtifactStat
            | Self::CoreArtifactRange
            | Self::CoreArtifactGet
            | Self::CorePageBundle
            | Self::CoreReviewGet
            | Self::CoreReviewCreate
            | Self::CoreReviewRound
            | Self::CoreReviewDiff
            | Self::CoreAttachmentBegin
            | Self::CoreAttachmentAppend
            | Self::CoreAttachmentStatus
            | Self::CoreAttachmentCommit
            | Self::CoreRunnerHeadSetModel
            | Self::CoreRunnerHeadModelChangeCosts
            | Self::RoutingHeadChoices
            | Self::CoreAgentDetails
            | Self::CoreWorkRow
            | Self::CoreWorkerControlState
            | Self::CoreWorkerControl
            | Self::CoreWorkGraph
            | Self::CoreWorkGraphWatch
            // What an Alfonso is made of, its move to another harness and
            // whom it reports to are read and changed on the computer that
            // holds it, which serves them to a paired app.
            | Self::CoreAgentConfiguration
            | Self::CoreAgentConfigurationWatch
            | Self::CoreAgentConfigure
            | Self::CoreAgentSetSupervisor
            | Self::CoreAgentSwitchHarness
            | Self::CoreAgentSwitchHarnessCancel
            | Self::CoreAgentSwitchStatus
            | Self::CoreAgentSwitchStatusWatch
            | Self::CoreAgentSwitchTargets
            // An Alfonso's purpose and persona are changed on the computer
            // that holds it, which offers the personas it may take and both
            // changes to a paired app. The hire form's own list of personas
            // still goes only to the computer it names.
            | Self::CoreAgentSetPersona
            | Self::CoreAgentSetPurpose
            | Self::McSessionData
            | Self::McContextStates
            | Self::McContextWatch
            | Self::McContextHead
            | Self::McContextHeadSection
            | Self::McContextCacheWhy
            | Self::McNotesPage
            // A paired computer's Magic Context answers these reads of the
            // Fonsos it holds; none of them changes anything there.
            | Self::McMemoriesStats
            | Self::McMemoriesPage
            | Self::McMemoriesGet
            | Self::McMemoriesFit
            | Self::McDreamerStatus
            | Self::McDreamerRuns
            | Self::McProjectRemovalReview
            | Self::McProjectRemovalStatus
            | Self::UsageStepsSubscribe
            | Self::UsageStepsHosts
            | Self::UsageStepsSummary
            | Self::UsageStepsRead
            | Self::UsageCacheSteps
            | Self::UsageSpeedRead
            // A paired computer's approval cards are read, watched and
            // answered there, as the phone does.
            | Self::ConsentList
            | Self::ConsentGet
            | Self::ConsentPickedGrants
            | Self::ConsentPreviewOpen
            | Self::ConsentWatch
            | Self::ConsentAnswer
            // Each computer keeps the answers given on it.
            | Self::ConsentHistory
            | Self::ConsentHistoryDelete
            | Self::CallosumConsentKeyStatus
            | Self::CallosumConsentKeyRemove
            | Self::CallosumTapKeyStatus
            | Self::CallosumTapKeyRegister
            | Self::CallosumPresenceWatch
            | Self::CallosumPresenceAnswer
            | Self::VaultPhoneKeysRegister
            // A paired computer's vault access card is answered by that
            // computer's vault, over this desktop's own route there.
            | Self::VaultAccessApprove
            // So is an automation's request for connections, with this
            // desktop's own signature.
            | Self::VaultSecretApproveSigned
            // A login is read and changed on the paired computer that keeps
            // it, which its copy here names. This computer's own list is read
            // over its own connection.
            | Self::ConnectorsList
            | Self::VaultManageLogout
            | Self::VaultManageRemove
            | Self::VaultManageReactivate
            | Self::VaultManageSetPlan
            | Self::VaultManageClearCondition
            // The agent details dialog chooses the holder or the computer
            // that started the operation. This list only permits a paired link.
            | Self::AgentArchive
            | Self::AgentArchiveStatus
            | Self::AgentArchiveWatch
            | Self::AgentArchiveCancel
            | Self::AgentArchiveTargets
            | Self::AgentMove
            | Self::AgentMoves
            | Self::AgentMoveStatus
            | Self::AgentMoveAbort
            | Self::CoreAgentOpenWork
            | Self::ProjectsEnumerate
            | Self::ProjectResolve
            | Self::ProjectRemoveRoot
            // The folder picker of an Alfonso a paired computer holds lists
            // that computer's folders, and its one confirmed Add goes there.
            | Self::CoreFolderBrowse
            | Self::CoreProjectRemovalReview
            | Self::CoreProjectRemovalStatus
            | Self::ProjectAddRoot
            // A Projects form that names a paired computer adds the project
            // or workspace there, over that computer's own link.
            | Self::ProjectRegister
            | Self::ProjectAssignWorkspace
            | Self::ProjectSetWorkspaceRoot
            | Self::ProjectRemovePreview
            | Self::ProjectRemove
            | Self::WorkspaceRemovePreview
            | Self::WorkspaceRemove
            // So may a job that makes a project's new folder there, its
            // status, its notices and its cancel.
            | Self::ProjectFolderAdd
            | Self::ProjectFolderJob
            | Self::ProjectFolderJobsWatch
            | Self::ProjectFolderCancel
            // Each paired computer says what it has installed and whether
            // each version is ready there, for the result of a saved choice.
            | Self::CatalogInstalled
            | Self::CatalogInstalledWatch
            // A release that still needs approval on a paired computer is
            // approved there: its review is prepared, read and applied over
            // that computer's own link, and its status read the same way.
            // An install or an update for the fleet still goes to this
            // computer's own Fonsos and Projects, by its own connection.
            | Self::CatalogReviewPrepare
            | Self::CatalogReviewGet
            | Self::CatalogReviewPickedGrants
            | Self::CatalogReviewSource
            | Self::CatalogReviewCompare
            | Self::CatalogReviewApply
            | Self::CatalogReviewStatus
            // Bringing a project's files between computers reads the
            // destination's backup account and folder pairs from past copies.
            // The destination previews and copies the files. The source backs
            // up the project. Each operation uses that computer's own link.
            | Self::BackupComputers
            | Self::BackupProjectRun
            // Backup is turned on for each computer by its own daemon, and
            // its overview says how that stands.
            | Self::BackupOverview
            | Self::BackupOverviewWatch
            | Self::BackupEnable
            | Self::BackupJoin
            | Self::BackupEnableCancel
            | Self::ProjectFilesSources
            | Self::ProjectFilesPreview
            | Self::ProjectFilesBring
            // Only the computer running the Fonso knows which plan changes
            // are still pending. Read the changes and send Apply now there.
            | Self::CoreFleetStatusWatch
            | Self::CoreRunnerHeadPendingChanges
            | Self::CoreRunnerHeadFlush
            | Self::BasalFlowOverview
            | Self::BasalFlowOverviewWatch
            | Self::BasalFlowDetails
            | Self::BasalFlowUninstall
            | Self::BasalFlowDisable
            | Self::BasalFlowEnable
            | Self::BasalFlowTemplates
            | Self::BasalFlowRestoreStatus
            | Self::BasalFlowRestoreResume => Reach::Holder,
            Self::UsageRunsList
            | Self::UsageRunsRows
            | Self::UsageRunsDetail
            | Self::UsageRunsSubscribe
            | Self::SpendQuotaHistory
            | Self::SpendFirstRecorded
            | Self::SpendReport
            | Self::SpendMultiplierReport
            | Self::SpendLimitsStatus
            | Self::AllowanceLeft
            | Self::SpendLimitsMediaCheck
            | Self::SpendLimitsEvents
            | Self::SpendLimitsSubscribe
            | Self::MailAssignmentsRead
            | Self::MailAssignmentsWatch
            | Self::MailPrepare
            | Self::MailCommit
            | Self::MailResult
            | Self::GmailSourceAddresses
            | Self::GmailSourceState
            | Self::GmailSourceStateWatch
            | Self::GmailGapSeen
            | Self::AppleMailSourceAddresses
            | Self::AppleMailSourceState
            | Self::AppleMailSourceStateWatch
            | Self::AppleMailGapSeen
            | Self::AgentFleetIdentity
            | Self::AgentFleetIdentityWatch
            | Self::AgentRename
            | Self::AgentSetAvatar
            | Self::AgentDispose
            | Self::AgentArchives
            | Self::AgentRestore
            | Self::AgentRestoreStatus
            | Self::AgentRestoreWatch
            | Self::AgentRestoreCancel
            | Self::ArchiveList
            | Self::ArchiveRead
            | Self::ArchiveTicket
            | Self::ArchiveImportBegin
            | Self::ArchiveImportAppend
            | Self::ArchiveImportStatus
            | Self::ArchiveImportCommit
            | Self::ArchiveDelete
            | Self::BackupUsage
            | Self::BackupList
            | Self::BackupBrowse
            | Self::BackupHistory
            | Self::BackupPause
            | Self::BackupResume
            | Self::BackupRestoreStart
            | Self::BackupRestoreStatus
            | Self::BackupRestoreCancel
            | Self::BackupExportStart
            | Self::BackupExportStatus
            | Self::BackupExportCancel
            | Self::BackupJobWatch
            | Self::BackupDeleteRestorePoints
            | Self::BackupQuotaSet
            | Self::BackupRecoveryMove
            | Self::BackupRevoke
            | Self::CoreWorkerRoles
            | Self::CoreWorkScoreReport
            | Self::ProjectContext
            | Self::ProjectComputers
            | Self::ProjectComputersWatch
            | Self::UserGet
            | Self::ProjectGetPack
            | Self::ProjectCatalogDefaults
            | Self::ProjectRemoved
            | Self::ProjectRegisterMany
            | Self::ProjectApproveRoot
            | Self::ProjectRebindRoot
            | Self::ProjectRelocateRoot
            | Self::ProjectApproveRootConfirmed
            | Self::ProjectApproveWorkspaceRootConfirmed
            | Self::ProjectSetDomain
            | Self::ProjectSetPack
            | Self::ProjectClearPack
            | Self::ProjectPackChangePreview
            | Self::ProjectKinds
            | Self::CatalogCheckUpdates
            | Self::CatalogAutoUpdatesSet
            | Self::CatalogUsedBy
            | Self::CatalogRemovePreview
            | Self::CatalogRemoveFromAll
            | Self::AgentSessionForRunner
            | Self::AgentAvatarRead
            | Self::AgentWhereMany
            | Self::AgentWhereWatch
            | Self::NodeSelf
            | Self::HubMembers
            | Self::CorePeerThread
            | Self::CoreNoticeList
            | Self::CoreNoticeWatch
            | Self::CoreNoticeRead
            | Self::CoreNoticeDismiss
            | Self::CoreNoticeMute
            | Self::CoreNoticeUnmute
            | Self::CoreImportStart
            | Self::CoreImportRetry
            | Self::CoreImportStatus
            | Self::CoreImportList
            | Self::CoreImportWatch
            | Self::McImportScan
            | Self::McImportProjects
            | Self::CoreFileRead
            | Self::CoreFileReadRange
            | Self::CoreDirList
            | Self::VaultSecretApprove
            | Self::VaultSecretDelete
            | Self::VaultSecretHome
            | Self::VaultSecretList
            | Self::VaultSecretCopiesCheck
            | Self::VaultSecretCopies
            | Self::ConnectorsWatch
            | Self::McpAdapterList
            | Self::McpAdapterWatch
            | Self::HarnessInstall
            | Self::HarnessRemove
            | Self::HarnessChooseFolder
            | Self::SpeechModels
            | Self::SpeechModelDownload
            | Self::SpeechModelStatus
            | Self::SpeechModelStop
            | Self::SpeechModelRemove
            | Self::VaultOperator
            | Self::VaultAccessRequest
            | Self::VaultSyncResolve
            | Self::VaultDesktopKeyRegister
            | Self::VaultDesktopKeyRemove
            | Self::VaultApproverKeyStatus
            | Self::VaultApproverKeyCreate
            | Self::VaultApproverSign
            | Self::VaultApproverTransferAllow
            | Self::VaultApproverKeyDelete
            | Self::VaultApproverTapKeyStatus
            | Self::VaultApproverTapKeyCreate
            | Self::VaultApproverTapSign
            | Self::VaultLoginProviders
            | Self::VaultLoginStart
            | Self::VaultLoginComplete
            | Self::VaultLoginCancel
            | Self::VaultLoginWatch
            | Self::VaultGatewayCreate
            | Self::VaultApiKeyCreate
            | Self::VaultConnectDescribe
            | Self::VaultKeyCreate
            | Self::VaultSecretApproveBatch
            | Self::VaultRecoveryStatus
            | Self::VaultRecoveryPrepare
            | Self::VaultRecoveryConfirm
            | Self::VaultRecoveryLockConfirm
            | Self::VaultRecoveryDiscard
            | Self::VaultRecoveryPasskeyPrepare
            | Self::VaultRecoveryPasskeySeal
            | Self::VaultRecoveryPasswordFileCreate
            | Self::VaultRecoveryImport
            | Self::VaultRecoveryTransferStatus
            | Self::VaultRecoveryTransferStart
            | Self::VaultRecoveryTransferCancel
            | Self::GithubInstallations
            | Self::GithubInstallationRepositories
            | Self::PermissionsList
            | Self::PermissionsRevoke
            | Self::PermissionsWentBackSeen
            | Self::FleetSettingPublish
            | Self::PermissionsPrepare
            | Self::FleetRecordPublish
            | Self::PluginAccessList
            | Self::PluginAccessPrepare
            | Self::PluginAccessGrant
            | Self::PluginAccessRevoke
            | Self::AbilityAccessList
            | Self::AbilityAccessChoices
            | Self::AbilityAccessGrant
            | Self::AbilityAccessRevoke
            | Self::BrowserDetect
            | Self::PermissionStatus
            | Self::PermissionRequest
            | Self::RemoteBuildsEligibility
            | Self::ConnectionsOverview
            | Self::GithubBot
            | Self::GithubCoverage
            | Self::ConnectionsSignInScopes
            | Self::ConnectionsWatch
            | Self::ConnectionsAskForAccessSet
            | Self::ConnectionsTools
            | Self::ConnectionsToolsApprove
            | Self::ConnectionsToolsSet
            | Self::ConnectionsAddMcp
            | Self::ConnectionsRemoveMcp
            | Self::ConnectionsAcceptMcpChange
            | Self::SearchSetMonthlyLimit
            | Self::ConnectionPoliciesList
            | Self::ConnectionAuditList
            | Self::ConnectionPolicySet
            | Self::ConnectionRulePrepare
            | Self::ConnectionRuleAdd
            | Self::ConnectionRuleRevoke
            | Self::PresenceReport
            | Self::FusiformCatalogGet
            | Self::FusiformPlanPrices
            | Self::CoreRoomsList
            | Self::CoreRoomsWatch
            | Self::CoreRoomRead
            | Self::CoreRoomPostsWatch
            | Self::CoreRoomRepair
            | Self::CoreRoomDismissRejected
            | Self::CoreRoomPost
            | Self::CoreRoomSignal
            | Self::CoreRoomInvite
            | Self::CoreRoomRemove
            | Self::CoreRoomCreate
            | Self::CoreRoomJoin
            | Self::CorePersonaFlowsList
            | Self::CorePersonaFlowsOverride
            | Self::CoreRoomLeave
            | Self::CoreRoomAdjourn
            | Self::CoreRoomMarkRead
            | Self::CorePresenceDeliveryGet
            | Self::CorePresenceDeliveryWatch
            | Self::CallosumCandidates
            | Self::CallosumCandidatesWatch
            | Self::CallosumUnpair
            | Self::CallosumIntroduce
            | Self::CallosumStartAnew
            | Self::CallosumSharedPermissionsUse
            | Self::CallosumSharingSet
            | Self::CallosumRename
            | Self::CallosumDeviceApprovalsRead
            | Self::CallosumDeviceApprovalsWatch
            | Self::CallosumDeviceApprovalAnswer
            | Self::CallosumApprovalKeyConfirm
            // The desktop's approval key for this computer is registered
            // with this computer's own Connected Devices, never over a
            // pairing.
            | Self::CallosumLocalApprovalKeyStatus
            | Self::CallosumLocalApprovalKeyRegister
            | Self::CallosumLocalApprovalKeyRemove
            | Self::CallosumLocalTapKeyStatus
            | Self::CallosumLocalTapKeyRegister
            | Self::CallosumPairOpen
            | Self::CallosumPairWatch
            | Self::CallosumPairConfirm
            | Self::CallosumPairCancel
            | Self::CallosumPhoneCodeOpen
            | Self::CallosumPhoneCodeWatch
            | Self::CallosumPhoneCodeConfirm
            | Self::CallosumPhoneCodeCancel
            | Self::CallosumComputerAddOpen
            | Self::CallosumComputerAddConfirm
            | Self::CallosumComputerAddDecline
            | Self::CallosumComputerAddRead
            | Self::CallosumComputerAddWatch
            | Self::CallosumComputerAddTakeBack
            | Self::CallosumCompanionAuthorize
            | Self::CallosumDeviceRemovalOtherStart
            | Self::CallosumDeviceRemovalOtherState
            | Self::CallosumDeviceRemovalOtherConfirm
            | Self::CallosumDeviceRemovalOtherCancel
            | Self::CallosumRemotePairingCandidatesRead
            | Self::CallosumRemotePairingOpen
            | Self::CallosumRemotePairingWatch
            | Self::CallosumRemotePairingConfirm
            | Self::CallosumRemotePairingCancel
            | Self::CallosumRemotePairingPermissionSet
            | Self::CallosumRemotePairingBatchOpen
            | Self::CallosumRemotePairingBatchWatch
            | Self::CallosumRemotePairingBatchCancel
            | Self::CallosumRemotePairingOfferWatch
            | Self::CallosumRemotePairingOfferAccept
            | Self::CallosumRemotePairingOfferReport
            | Self::CallosumDeviceAccessRead
            | Self::CallosumDeviceAccessWatch
            | Self::CallosumDeviceAccessPreview
            | Self::CallosumDeviceAccessSave
            | Self::CallosumDeviceAccessReset
            | Self::CallosumVaultHoldClear
            | Self::CallosumDevicesWatch
            | Self::CallosumDevicesRead
            | Self::CallosumIdentityRead
            | Self::CallosumAccountRead
            | Self::CallosumComputersRead
            | Self::CallosumFleetComputersRead
            | Self::CallosumFleetRecordStatus
            | Self::CallosumFleetRecordStatusWatch
            | Self::InsulaUsageGet
            | Self::InsulaUsageWatch
            | Self::InsulaUseSavedReset
            | Self::OccipitalModelNames
            | Self::ShellsWatch
            | Self::ShellsOutput
            | Self::ShellsStop
            | Self::McObservationsPage
            | Self::McProjectsList
            | Self::McFactsPage
            | Self::McDreamerRun
            | Self::McSessionsPage
            | Self::ColliculusEngines
            | Self::ColliculusPrepare
            | Self::ColliculusContextForAgent
            | Self::ColliculusUploadBegin
            | Self::ColliculusUploadAppend
            | Self::ColliculusUploadCommit
            | Self::ColliculusSubmit
            | Self::ColliculusStatus
            | Self::ColliculusResult
            | Self::RoutingSelect
            | Self::RoutingDescribe
            | Self::RoutingWhatIf
            | Self::RoutingAccountChoices
            | Self::RoutingLadderChoices
            | Self::RoutingSettingsPage
            | Self::RoutingSettingsSimulate
            | Self::SupervisorDrainNow
            | Self::ApproverList
            | Self::ApproverDecide => Reach::ThisComputer,
        }
    }

    /// The module on the selected paired computer, independent of local routes.
    pub fn far_module(self) -> Option<&'static str> {
        match self {
            Self::HarnessStatus => Some(harness_programs::MODULE_ID),
            Self::OccipitalTranscriptPage
            | Self::OccipitalChatWatch
            | Self::OccipitalChatRead
            | Self::OccipitalChatTakeBack
            | Self::OccipitalSessionDetails
            | Self::OccipitalRemovalPreview
            | Self::OccipitalRemovalStatus
            | Self::OccipitalRequestContext
            | Self::OccipitalMedia
            | Self::OccipitalToolViews
            | Self::OccipitalToolTemplate
            | Self::OccipitalToolDetail
            | Self::OccipitalViewRead
            | Self::OccipitalCommandsList
            | Self::OccipitalCommandsPreview
            | Self::OccipitalCommandsRun
            | Self::OccipitalSendMessage
            | Self::OccipitalRetryUnsent
            | Self::OccipitalPromoteSend
            | Self::OccipitalStop
            | Self::OccipitalStopAll
            | Self::OccipitalUploadBegin
            | Self::OccipitalUploadChunk
            | Self::OccipitalUploadStatus
            | Self::OccipitalUploadFinish
            | Self::OccipitalUploadPlace => Some("occipital"),
            Self::AgentSessions
            | Self::AgentSessionsWatch
            | Self::AgentSessionForHarness
            | Self::AgentForSession
            | Self::AgentArchive
            | Self::AgentArchiveStatus
            | Self::AgentArchiveWatch
            | Self::AgentArchiveCancel
            | Self::AgentArchiveTargets
            | Self::AgentMove
            | Self::AgentMoves
            | Self::AgentMoveStatus
            | Self::AgentMoveAbort
            | Self::ProjectsEnumerate
            | Self::ProjectResolve
            | Self::ProjectRemoveRoot
            | Self::ProjectAddRoot
            | Self::ProjectRegister
            | Self::ProjectAssignWorkspace
            | Self::ProjectSetWorkspaceRoot
            | Self::ProjectRemovePreview
            | Self::ProjectRemove
            | Self::WorkspaceRemovePreview
            | Self::WorkspaceRemove
            | Self::ProjectFolderAdd
            | Self::ProjectFolderJob
            | Self::ProjectFolderJobsWatch
            | Self::ProjectFolderCancel
            | Self::CatalogInstalled
            | Self::CatalogInstalledWatch
            | Self::CatalogReviewPrepare
            | Self::CatalogReviewGet
            | Self::CatalogReviewPickedGrants
            | Self::CatalogReviewSource
            | Self::CatalogReviewCompare
            | Self::CatalogReviewApply
            | Self::CatalogReviewStatus
            | Self::CatalogPreviewRelease
            | Self::CatalogPublishRelease
            | Self::CatalogPublishableScopes => Some("entorhinal"),
            Self::BackupComputers
            | Self::BackupProjectRun
            | Self::BackupOverview
            | Self::BackupOverviewWatch
            | Self::BackupEnable
            | Self::BackupJoin
            | Self::BackupEnableCancel
            | Self::ProjectFilesSources
            | Self::ProjectFilesPreview
            | Self::ProjectFilesBring => Some("engram"),
            Self::CoreBoardState
            | Self::CoreAwaitedApprovalsWatch
            | Self::CoreAskAnswer
            | Self::CoreAskClarify
            | Self::CoreAsksPending
            | Self::CoreAsksWatch
            | Self::CoreAskDismissChecked
            | Self::CoreAskKeepForLater
            | Self::CoreAskReopen
            | Self::CoreAskGet
            | Self::CoreDndSet
            | Self::CoreDndClear
            | Self::CoreArtifactListForUser
            | Self::CoreArtifactListForUserWatch
            | Self::CoreReviewListForUser
            | Self::CoreReviewListForUserWatch
            | Self::CoreReviewList
            | Self::CoreArtifactStat
            | Self::CoreArtifactRange
            | Self::CoreArtifactGet
            | Self::CorePageBundle
            | Self::CoreReviewGet
            | Self::CoreReviewCreate
            | Self::CoreReviewRound
            | Self::CoreReviewDiff
            | Self::CoreAttachmentBegin
            | Self::CoreAttachmentAppend
            | Self::CoreAttachmentStatus
            | Self::CoreAttachmentCommit
            | Self::CoreRunnerHeadSetModel
            | Self::CoreRunnerHeadModelChangeCosts
            | Self::CoreAgentDetails
            | Self::CoreAgentOpenWork
            | Self::CoreWorkRow
            | Self::CoreWorkerControlState
            | Self::CoreWorkerControl
            | Self::CoreWorkGraph
            | Self::CoreWorkGraphWatch
            | Self::CoreAgentConfiguration
            | Self::CoreAgentConfigurationWatch
            | Self::CoreAgentConfigure
            | Self::CoreAgentSetSupervisor
            | Self::CoreAgentSwitchHarness
            | Self::CoreAgentSwitchHarnessCancel
            | Self::CoreAgentSwitchStatus
            | Self::CoreAgentSwitchStatusWatch
            | Self::CoreAgentSwitchTargets
            | Self::CoreAgentPersonaChoices
            | Self::CoreAgentSetPersona
            | Self::CoreAgentSetPurpose
            | Self::CoreAgentHire
            | Self::CoreFolderBrowse
            | Self::CoreProjectRemovalReview
            | Self::CoreProjectRemovalStatus
            | Self::CoreFleetStatusWatch
            | Self::CoreRunnerHeadPendingChanges
            | Self::CoreRunnerHeadFlush
            | Self::CoreSessionOpen
            | Self::CoreSessionList
            | Self::CoreSessionWatch
            | Self::CoreSessionDelete
            | Self::CoreSessionRename
            | Self::CoreSessionSetModel
            | Self::CoreSessionModelChangeCosts
            | Self::CoreSessionPersonas
            | Self::CoreChatHosts
            | Self::CoreSessionSetPersonas
            | Self::CorePersonaList
            | Self::CorePersonaListWatch
            | Self::CorePersonaRead
            | Self::CorePersonaRequestStatus
            | Self::CorePersonaSave
            | Self::CorePersonaSaveForAgent
            | Self::CorePersonaDelete
            | Self::CorePersonaPreview
            | Self::CorePersonaPublishPrepare => Some("prefrontal"),
            Self::RoutingHeadChoices => Some("striatum"),
            Self::McSessionData
            | Self::McContextStates
            | Self::McContextWatch
            | Self::McContextHead
            | Self::McContextHeadSection
            | Self::McContextCacheWhy
            | Self::McNotesPage
            | Self::McMemoriesStats
            | Self::McMemoriesPage
            | Self::McMemoriesGet
            | Self::McMemoriesFit
            | Self::McDreamerStatus
            | Self::McDreamerRuns
            | Self::McProjectRemovalReview
            | Self::McProjectRemovalStatus => Some("magic-context"),
            Self::UsageStepsSubscribe
            | Self::UsageStepsHosts
            | Self::UsageStepsSummary
            | Self::UsageStepsRead
            | Self::UsageCacheSteps
            | Self::UsageSpeedRead => Some("astrocyte"),
            Self::ConsentList
            | Self::ConsentGet
            | Self::ConsentPickedGrants
            | Self::ConsentPreviewOpen
            | Self::ConsentWatch
            | Self::ConsentAnswer
            | Self::ConsentHistory
            | Self::ConsentHistoryDelete => Some("cingulate"),
            Self::CallosumConsentKeyStatus
            | Self::CallosumConsentKeyRemove
            | Self::CallosumTapKeyStatus
            | Self::CallosumTapKeyRegister
            | Self::CallosumPresenceWatch
            | Self::CallosumPresenceAnswer => Some("callosum"),
            Self::VaultPhoneKeysRegister
            | Self::VaultAccessApprove
            | Self::VaultSecretApproveSigned
            | Self::ConnectorsList
            | Self::VaultManageLogout
            | Self::VaultManageRemove
            | Self::VaultManageReactivate
            | Self::VaultManageSetPlan
            | Self::VaultManageClearCondition => Some("claustrum"),
            Self::BasalFlowOverview
            | Self::BasalFlowOverviewWatch
            | Self::BasalFlowDetails
            | Self::BasalFlowUninstall
            | Self::BasalFlowDisable
            | Self::BasalFlowEnable
            | Self::BasalFlowTemplates
            | Self::BasalFlowRestoreStatus
            | Self::BasalFlowRestoreResume => Some("basal"),
            Self::UsageRunsList
            | Self::UsageRunsRows
            | Self::UsageRunsDetail
            | Self::UsageRunsSubscribe
            | Self::SpendQuotaHistory
            | Self::SpendFirstRecorded
            | Self::SpendReport
            | Self::SpendMultiplierReport
            | Self::SpendLimitsStatus
            | Self::AllowanceLeft
            | Self::SpendLimitsMediaCheck
            | Self::SpendLimitsEvents
            | Self::SpendLimitsSubscribe
            | Self::MailAssignmentsRead
            | Self::MailAssignmentsWatch
            | Self::MailPrepare
            | Self::MailCommit
            | Self::MailResult
            | Self::GmailSourceAddresses
            | Self::GmailSourceState
            | Self::GmailSourceStateWatch
            | Self::GmailGapSeen
            | Self::AppleMailSourceAddresses
            | Self::AppleMailSourceState
            | Self::AppleMailSourceStateWatch
            | Self::AppleMailGapSeen
            | Self::AgentFleetIdentity
            | Self::AgentFleetIdentityWatch
            | Self::AgentRename
            | Self::AgentSetAvatar
            | Self::AgentDispose
            | Self::AgentArchives
            | Self::AgentRestore
            | Self::AgentRestoreStatus
            | Self::AgentRestoreWatch
            | Self::AgentRestoreCancel
            | Self::ArchiveList
            | Self::ArchiveRead
            | Self::ArchiveTicket
            | Self::ArchiveImportBegin
            | Self::ArchiveImportAppend
            | Self::ArchiveImportStatus
            | Self::ArchiveImportCommit
            | Self::ArchiveDelete
            | Self::BackupUsage
            | Self::BackupList
            | Self::BackupBrowse
            | Self::BackupHistory
            | Self::BackupPause
            | Self::BackupResume
            | Self::BackupRestoreStart
            | Self::BackupRestoreStatus
            | Self::BackupRestoreCancel
            | Self::BackupExportStart
            | Self::BackupExportStatus
            | Self::BackupExportCancel
            | Self::BackupJobWatch
            | Self::BackupDeleteRestorePoints
            | Self::BackupQuotaSet
            | Self::BackupRecoveryMove
            | Self::BackupRevoke
            | Self::CoreWorkerRoles
            | Self::CoreWorkScoreReport
            | Self::ProjectContext
            | Self::ProjectComputers
            | Self::ProjectComputersWatch
            | Self::UserGet
            | Self::ProjectGetPack
            | Self::ProjectCatalogDefaults
            | Self::ProjectRemoved
            | Self::ProjectRegisterMany
            | Self::ProjectApproveRoot
            | Self::ProjectApproveRootConfirmed
            | Self::ProjectApproveWorkspaceRootConfirmed
            | Self::ProjectRebindRoot
            | Self::ProjectRelocateRoot
            | Self::ProjectSetDomain
            | Self::ProjectSetPack
            | Self::ProjectClearPack
            | Self::ProjectPackChangePreview
            | Self::ProjectKinds
            | Self::CatalogCheckUpdates
            | Self::CatalogAutoUpdatesSet
            | Self::CatalogUsedBy
            | Self::CatalogRemovePreview
            | Self::CatalogRemoveFromAll
            | Self::AgentSessionForRunner
            | Self::AgentAvatarRead
            | Self::AgentWhereMany
            | Self::AgentWhereWatch
            | Self::NodeSelf
            | Self::HubMembers
            | Self::CorePeerThread
            | Self::CoreNoticeList
            | Self::CoreNoticeWatch
            | Self::CoreNoticeRead
            | Self::CoreNoticeDismiss
            | Self::CoreNoticeMute
            | Self::CoreNoticeUnmute
            | Self::CoreImportStart
            | Self::CoreImportRetry
            | Self::CoreImportStatus
            | Self::CoreImportList
            | Self::CoreImportWatch
            | Self::McImportScan
            | Self::McImportProjects
            | Self::CoreFileRead
            | Self::CoreFileReadRange
            | Self::CoreDirList
            | Self::VaultSecretApprove
            | Self::VaultSecretDelete
            | Self::VaultSecretHome
            | Self::VaultSecretList
            | Self::VaultSecretCopiesCheck
            | Self::VaultSecretCopies
            | Self::ConnectorsWatch
            | Self::McpAdapterList
            | Self::McpAdapterWatch
            | Self::HarnessInstall
            | Self::HarnessRemove
            | Self::HarnessChooseFolder
            | Self::SpeechModels
            | Self::SpeechModelDownload
            | Self::SpeechModelStatus
            | Self::SpeechModelStop
            | Self::SpeechModelRemove
            | Self::VaultOperator
            | Self::VaultAccessRequest
            | Self::VaultSyncResolve
            | Self::VaultDesktopKeyRegister
            | Self::VaultDesktopKeyRemove
            | Self::VaultApproverKeyStatus
            | Self::VaultApproverKeyCreate
            | Self::VaultApproverSign
            | Self::VaultApproverTransferAllow
            | Self::VaultApproverKeyDelete
            | Self::VaultApproverTapKeyStatus
            | Self::VaultApproverTapKeyCreate
            | Self::VaultApproverTapSign
            | Self::VaultLoginProviders
            | Self::VaultLoginStart
            | Self::VaultLoginComplete
            | Self::VaultLoginCancel
            | Self::VaultLoginWatch
            | Self::VaultGatewayCreate
            | Self::VaultApiKeyCreate
            | Self::VaultConnectDescribe
            | Self::VaultKeyCreate
            | Self::VaultSecretApproveBatch
            | Self::VaultRecoveryStatus
            | Self::VaultRecoveryPrepare
            | Self::VaultRecoveryConfirm
            | Self::VaultRecoveryLockConfirm
            | Self::VaultRecoveryDiscard
            | Self::VaultRecoveryPasskeyPrepare
            | Self::VaultRecoveryPasskeySeal
            | Self::VaultRecoveryPasswordFileCreate
            | Self::VaultRecoveryImport
            | Self::VaultRecoveryTransferStatus
            | Self::VaultRecoveryTransferStart
            | Self::VaultRecoveryTransferCancel
            | Self::GithubInstallations
            | Self::GithubInstallationRepositories
            | Self::PermissionsList
            | Self::PermissionsRevoke
            | Self::PermissionsWentBackSeen
            | Self::FleetSettingPublish
            | Self::PermissionsPrepare
            | Self::FleetRecordPublish
            | Self::PluginAccessList
            | Self::PluginAccessPrepare
            | Self::PluginAccessGrant
            | Self::PluginAccessRevoke
            | Self::AbilityAccessList
            | Self::AbilityAccessChoices
            | Self::AbilityAccessGrant
            | Self::AbilityAccessRevoke
            | Self::BrowserDetect
            | Self::PermissionStatus
            | Self::PermissionRequest
            | Self::RemoteBuildsEligibility
            | Self::ConnectionsOverview
            | Self::GithubBot
            | Self::GithubCoverage
            | Self::ConnectionsSignInScopes
            | Self::ConnectionsWatch
            | Self::ConnectionsAskForAccessSet
            | Self::ConnectionsTools
            | Self::ConnectionsToolsApprove
            | Self::ConnectionsToolsSet
            | Self::ConnectionsAddMcp
            | Self::ConnectionsRemoveMcp
            | Self::ConnectionsAcceptMcpChange
            | Self::SearchSetMonthlyLimit
            | Self::ConnectionPoliciesList
            | Self::ConnectionAuditList
            | Self::ConnectionPolicySet
            | Self::ConnectionRulePrepare
            | Self::ConnectionRuleAdd
            | Self::ConnectionRuleRevoke
            | Self::PresenceReport
            | Self::FusiformCatalogGet
            | Self::FusiformPlanPrices
            | Self::CoreRoomsList
            | Self::CoreRoomsWatch
            | Self::CoreRoomRead
            | Self::CoreRoomPostsWatch
            | Self::CoreRoomRepair
            | Self::CoreRoomDismissRejected
            | Self::CoreRoomPost
            | Self::CoreRoomSignal
            | Self::CoreRoomInvite
            | Self::CoreRoomRemove
            | Self::CoreRoomCreate
            | Self::CoreRoomJoin
            | Self::CorePersonaFlowsList
            | Self::CorePersonaFlowsOverride
            | Self::CoreRoomLeave
            | Self::CoreRoomAdjourn
            | Self::CoreRoomMarkRead
            | Self::CorePresenceDeliveryGet
            | Self::CorePresenceDeliveryWatch
            | Self::CallosumCandidates
            | Self::CallosumCandidatesWatch
            | Self::CallosumUnpair
            | Self::CallosumIntroduce
            | Self::CallosumStartAnew
            | Self::CallosumSharedPermissionsUse
            | Self::CallosumSharingSet
            | Self::CallosumRename
            | Self::CallosumDeviceApprovalsRead
            | Self::CallosumDeviceApprovalsWatch
            | Self::CallosumDeviceApprovalAnswer
            | Self::CallosumApprovalKeyConfirm
            | Self::CallosumLocalApprovalKeyStatus
            | Self::CallosumLocalApprovalKeyRegister
            | Self::CallosumLocalApprovalKeyRemove
            | Self::CallosumLocalTapKeyStatus
            | Self::CallosumLocalTapKeyRegister
            | Self::CallosumPairOpen
            | Self::CallosumPairWatch
            | Self::CallosumPairConfirm
            | Self::CallosumPairCancel
            | Self::CallosumPhoneCodeOpen
            | Self::CallosumPhoneCodeWatch
            | Self::CallosumPhoneCodeConfirm
            | Self::CallosumPhoneCodeCancel
            | Self::CallosumComputerAddOpen
            | Self::CallosumComputerAddConfirm
            | Self::CallosumComputerAddDecline
            | Self::CallosumComputerAddRead
            | Self::CallosumComputerAddWatch
            | Self::CallosumComputerAddTakeBack
            | Self::CallosumCompanionAuthorize
            | Self::CallosumDeviceRemovalOtherStart
            | Self::CallosumDeviceRemovalOtherState
            | Self::CallosumDeviceRemovalOtherConfirm
            | Self::CallosumDeviceRemovalOtherCancel
            | Self::CallosumRemotePairingCandidatesRead
            | Self::CallosumRemotePairingOpen
            | Self::CallosumRemotePairingWatch
            | Self::CallosumRemotePairingConfirm
            | Self::CallosumRemotePairingCancel
            | Self::CallosumRemotePairingPermissionSet
            | Self::CallosumRemotePairingBatchOpen
            | Self::CallosumRemotePairingBatchWatch
            | Self::CallosumRemotePairingBatchCancel
            | Self::CallosumRemotePairingOfferWatch
            | Self::CallosumRemotePairingOfferAccept
            | Self::CallosumRemotePairingOfferReport
            | Self::CallosumDeviceAccessRead
            | Self::CallosumDeviceAccessWatch
            | Self::CallosumDeviceAccessPreview
            | Self::CallosumDeviceAccessSave
            | Self::CallosumDeviceAccessReset
            | Self::CallosumVaultHoldClear
            | Self::CallosumDevicesWatch
            | Self::CallosumDevicesRead
            | Self::CallosumIdentityRead
            | Self::CallosumAccountRead
            | Self::CallosumComputersRead
            | Self::CallosumFleetComputersRead
            | Self::CallosumFleetRecordStatus
            | Self::CallosumFleetRecordStatusWatch
            | Self::InsulaUsageGet
            | Self::InsulaUsageWatch
            | Self::InsulaUseSavedReset
            | Self::OccipitalModelNames
            | Self::ShellsWatch
            | Self::ShellsOutput
            | Self::ShellsStop
            | Self::McObservationsPage
            | Self::McProjectsList
            | Self::McFactsPage
            | Self::McDreamerRun
            | Self::McSessionsPage
            | Self::ColliculusEngines
            | Self::ColliculusPrepare
            | Self::ColliculusContextForAgent
            | Self::ColliculusUploadBegin
            | Self::ColliculusUploadAppend
            | Self::ColliculusUploadCommit
            | Self::ColliculusSubmit
            | Self::ColliculusStatus
            | Self::ColliculusResult
            | Self::RoutingSelect
            | Self::RoutingDescribe
            | Self::RoutingWhatIf
            | Self::RoutingAccountChoices
            | Self::RoutingLadderChoices
            | Self::RoutingSettingsPage
            | Self::RoutingSettingsSimulate
            | Self::SupervisorDrainNow
            | Self::ApproverList
            | Self::ApproverDecide => None,
        }
    }

    /// The module that serves the operation.
    pub fn module(self) -> &'static str {
        match self {
            Op::SupervisorDrainNow | Op::ApproverList | Op::ApproverDecide => "subconscious",
            Op::UsageStepsSubscribe
            | Op::UsageStepsHosts
            | Op::UsageStepsSummary
            | Op::UsageStepsRead
            | Op::UsageCacheSteps
            | Op::UsageSpeedRead
            | Op::UsageRunsList
            | Op::UsageRunsRows
            | Op::UsageRunsDetail
            | Op::UsageRunsSubscribe
            | Op::SpendQuotaHistory
            | Op::SpendFirstRecorded
            | Op::SpendReport
            | Op::SpendMultiplierReport
            | Op::SpendLimitsStatus
            | Op::AllowanceLeft
            | Op::SpendLimitsMediaCheck
            | Op::SpendLimitsEvents
            | Op::SpendLimitsSubscribe => "astrocyte",
            Op::MailAssignmentsRead
            | Op::MailAssignmentsWatch
            | Op::MailPrepare
            | Op::MailCommit
            | Op::MailResult
            | Op::AgentFleetIdentity
            | Op::AgentFleetIdentityWatch
            | Op::AgentRename
            | Op::AgentSetAvatar
            | Op::AgentDispose
            | Op::AgentArchive
            | Op::AgentArchiveStatus
            | Op::AgentArchiveWatch
            | Op::AgentArchiveCancel
            | Op::AgentArchiveTargets
            | Op::AgentArchives
            | Op::AgentRestore
            | Op::AgentRestoreStatus
            | Op::AgentRestoreWatch
            | Op::AgentRestoreCancel
            | Op::AgentMove
            | Op::AgentMoves
            | Op::AgentMoveStatus
            | Op::AgentMoveAbort
            | Op::ProjectsEnumerate
            | Op::ProjectComputers
            | Op::ProjectComputersWatch
            | Op::ProjectResolve
            | Op::ProjectContext
            | Op::UserGet
            | Op::ProjectGetPack
            | Op::ProjectCatalogDefaults
            | Op::ProjectRemoved
            | Op::ProjectRegister
            | Op::ProjectRegisterMany
            | Op::ProjectApproveRoot
            | Op::ProjectRebindRoot
            | Op::ProjectRelocateRoot
            | Op::ProjectApproveRootConfirmed
            | Op::ProjectApproveWorkspaceRootConfirmed
            | Op::ProjectAddRoot
            | Op::ProjectRemoveRoot
            | Op::ProjectAssignWorkspace
            | Op::ProjectSetWorkspaceRoot
            | Op::ProjectRemovePreview
            | Op::ProjectRemove
            | Op::WorkspaceRemovePreview
            | Op::WorkspaceRemove
            | Op::ProjectFolderAdd
            | Op::ProjectFolderJob
            | Op::ProjectFolderJobsWatch
            | Op::ProjectFolderCancel
            | Op::ProjectSetDomain
            | Op::ProjectSetPack
            | Op::ProjectClearPack
            | Op::ProjectPackChangePreview
            | Op::ProjectKinds
            | Op::CatalogInstalled
            | Op::CatalogInstalledWatch
            | Op::CatalogCheckUpdates
            | Op::CatalogAutoUpdatesSet
            | Op::CatalogUsedBy
            | Op::CatalogRemovePreview
            | Op::CatalogRemoveFromAll
            | Op::CatalogReviewPrepare
            | Op::CatalogReviewGet
            | Op::CatalogReviewPickedGrants
            | Op::CatalogReviewSource
            | Op::CatalogReviewCompare
            | Op::CatalogReviewApply
            | Op::CatalogReviewStatus
            | Op::CatalogPreviewRelease
            | Op::CatalogPublishRelease
            | Op::CatalogPublishableScopes
            | Op::AgentForSession
            | Op::AgentSessionForRunner
            | Op::AgentSessionForHarness
            | Op::AgentSessions
            | Op::AgentSessionsWatch
            | Op::AgentAvatarRead
            | Op::AgentWhereMany
            | Op::AgentWhereWatch
            | Op::NodeSelf
            | Op::HubMembers => "entorhinal",
            Op::CoreFleetStatusWatch
            | Op::CoreBoardState
            | Op::CoreAwaitedApprovalsWatch
            | Op::CoreAsksPending
            | Op::CoreAsksWatch
            | Op::CoreAskAnswer
            | Op::CoreAskClarify
            | Op::CoreAskDismissChecked
            | Op::CoreAskKeepForLater
            | Op::CoreAskReopen
            | Op::CoreAskGet
            | Op::CorePeerThread
            | Op::CoreNoticeList
            | Op::CoreNoticeWatch
            | Op::CoreNoticeRead
            | Op::CoreNoticeDismiss
            | Op::CoreNoticeMute
            | Op::CoreNoticeUnmute
            | Op::CoreAttachmentBegin
            | Op::CoreAttachmentAppend
            | Op::CoreAttachmentStatus
            | Op::CoreAttachmentCommit
            | Op::CoreAgentDetails
            | Op::CoreAgentPersonaChoices
            | Op::CoreAgentSetPersona
            | Op::CoreAgentConfiguration
            | Op::CoreAgentConfigurationWatch
            | Op::CoreAgentConfigure
            | Op::CoreWorkerRoles
            | Op::CoreAgentHire
            | Op::CoreSessionOpen
            | Op::CoreSessionList
            | Op::CoreSessionWatch
            | Op::CoreSessionDelete
            | Op::CoreSessionRename
            | Op::CoreSessionSetModel
            | Op::CoreSessionModelChangeCosts
            | Op::CoreSessionPersonas
            | Op::CoreChatHosts
            | Op::CoreSessionSetPersonas
            | Op::CorePersonaList
            | Op::CorePersonaListWatch
            | Op::CorePersonaRead
            | Op::CorePersonaRequestStatus
            | Op::CorePersonaSave
            | Op::CorePersonaSaveForAgent
            | Op::CorePersonaDelete
            | Op::CorePersonaPreview
            | Op::CorePersonaPublishPrepare
            | Op::CoreAgentSetPurpose
            | Op::CoreAgentSetSupervisor
            | Op::CoreAgentOpenWork
            | Op::CoreWorkScoreReport
            | Op::CoreWorkRow
            | Op::CoreWorkerControlState
            | Op::CoreWorkerControl
            | Op::CoreRunnerHeadSetModel
            | Op::CoreRunnerHeadModelChangeCosts
            | Op::CoreRunnerHeadPendingChanges
            | Op::CoreRunnerHeadFlush
            | Op::CoreAgentSwitchHarness
            | Op::CoreAgentSwitchHarnessCancel
            | Op::CoreAgentSwitchStatus
            | Op::CoreAgentSwitchStatusWatch
            | Op::CoreAgentSwitchTargets
            | Op::CoreImportStart
            | Op::CoreImportRetry
            | Op::CoreImportStatus
            | Op::CoreImportList
            | Op::CoreImportWatch
            | Op::CoreWorkGraph
            | Op::CoreWorkGraphWatch
            | Op::CoreReviewList
            | Op::CoreArtifactListForUser
            | Op::CoreArtifactListForUserWatch
            | Op::CoreReviewListForUser
            | Op::CoreReviewListForUserWatch
            | Op::CoreArtifactStat
            | Op::CoreArtifactRange
            | Op::CoreArtifactGet
            | Op::CoreFileRead
            | Op::CoreFileReadRange
            | Op::CoreDirList
            | Op::CoreFolderBrowse
            | Op::CoreProjectRemovalReview
            | Op::CoreProjectRemovalStatus
            | Op::CorePageBundle
            | Op::CoreReviewGet
            | Op::CoreReviewCreate
            | Op::CoreReviewRound
            | Op::CoreReviewDiff
            | Op::CoreRoomsList
            | Op::CoreRoomsWatch
            | Op::CoreRoomRead
            | Op::CoreRoomPostsWatch
            | Op::CoreRoomRepair
            | Op::CoreRoomDismissRejected
            | Op::CoreRoomPost
            | Op::CoreRoomSignal
            | Op::CoreRoomInvite
            | Op::CoreRoomRemove
            | Op::CoreRoomCreate
            | Op::CoreRoomJoin
            | Op::CoreDndSet
            | Op::CoreDndClear
            | Op::CorePersonaFlowsList
            | Op::CorePersonaFlowsOverride
            | Op::CoreRoomLeave
            | Op::CoreRoomAdjourn
            | Op::CoreRoomMarkRead
            | Op::CorePresenceDeliveryGet
            | Op::CorePresenceDeliveryWatch => PREFRONTAL,
            Op::OccipitalTranscriptPage
            | Op::OccipitalSessionDetails
            | Op::OccipitalRemovalPreview
            | Op::OccipitalRemovalStatus
            | Op::OccipitalModelNames
            | Op::OccipitalChatWatch
            | Op::OccipitalChatRead
            | Op::OccipitalChatTakeBack
            | Op::OccipitalSendMessage
            | Op::OccipitalRetryUnsent
            | Op::OccipitalPromoteSend
            | Op::OccipitalStop
            | Op::OccipitalStopAll
            | Op::OccipitalRequestContext
            | Op::OccipitalUploadBegin
            | Op::OccipitalUploadChunk
            | Op::OccipitalUploadStatus
            | Op::OccipitalUploadFinish
            | Op::OccipitalUploadPlace
            | Op::OccipitalMedia
            | Op::OccipitalToolViews
            | Op::OccipitalToolTemplate
            | Op::OccipitalToolDetail
            | Op::OccipitalViewRead
            | Op::OccipitalCommandsList
            | Op::OccipitalCommandsPreview
            | Op::OccipitalCommandsRun => "occipital",
            Op::ShellsWatch | Op::ShellsOutput | Op::ShellsStop => "aft",
            Op::CallosumCandidates
            | Op::CallosumCandidatesWatch
            | Op::CallosumUnpair
            | Op::CallosumIntroduce
            | Op::CallosumStartAnew
            | Op::CallosumSharedPermissionsUse
            | Op::CallosumSharingSet
            | Op::CallosumRename
            | Op::CallosumDeviceApprovalsRead
            | Op::CallosumDeviceApprovalsWatch
            | Op::CallosumDeviceApprovalAnswer
            | Op::CallosumApprovalKeyConfirm
            | Op::CallosumConsentKeyStatus
            | Op::CallosumConsentKeyRemove
            | Op::CallosumTapKeyStatus
            | Op::CallosumTapKeyRegister
            | Op::CallosumPresenceWatch
            | Op::CallosumPresenceAnswer
            | Op::CallosumLocalApprovalKeyStatus
            | Op::CallosumLocalApprovalKeyRegister
            | Op::CallosumLocalApprovalKeyRemove
            | Op::CallosumLocalTapKeyStatus
            | Op::CallosumLocalTapKeyRegister
            | Op::CallosumPairOpen
            | Op::CallosumPairWatch
            | Op::CallosumPairConfirm
            | Op::CallosumPairCancel
            | Op::CallosumPhoneCodeOpen
            | Op::CallosumPhoneCodeWatch
            | Op::CallosumPhoneCodeConfirm
            | Op::CallosumPhoneCodeCancel
            | Op::CallosumComputerAddOpen
            | Op::CallosumComputerAddConfirm
            | Op::CallosumComputerAddDecline
            | Op::CallosumComputerAddRead
            | Op::CallosumComputerAddWatch
            | Op::CallosumComputerAddTakeBack
            | Op::CallosumCompanionAuthorize
            | Op::CallosumDeviceRemovalOtherStart
            | Op::CallosumDeviceRemovalOtherState
            | Op::CallosumDeviceRemovalOtherConfirm
            | Op::CallosumDeviceRemovalOtherCancel
            | Op::CallosumRemotePairingCandidatesRead
            | Op::CallosumRemotePairingOpen
            | Op::CallosumRemotePairingWatch
            | Op::CallosumRemotePairingConfirm
            | Op::CallosumRemotePairingCancel
            | Op::CallosumRemotePairingPermissionSet
            | Op::CallosumRemotePairingBatchOpen
            | Op::CallosumRemotePairingBatchWatch
            | Op::CallosumRemotePairingBatchCancel
            | Op::CallosumRemotePairingOfferWatch
            | Op::CallosumRemotePairingOfferAccept
            | Op::CallosumRemotePairingOfferReport
            | Op::CallosumDeviceAccessRead
            | Op::CallosumDeviceAccessWatch
            | Op::CallosumDeviceAccessPreview
            | Op::CallosumDeviceAccessSave
            | Op::CallosumDeviceAccessReset
            | Op::CallosumVaultHoldClear
            | Op::CallosumDevicesWatch
            | Op::CallosumDevicesRead
            | Op::CallosumIdentityRead
            | Op::CallosumAccountRead
            | Op::CallosumComputersRead
            | Op::CallosumFleetComputersRead
            | Op::CallosumFleetRecordStatus
            | Op::CallosumFleetRecordStatusWatch => "callosum",
            Op::InsulaUsageGet | Op::InsulaUsageWatch | Op::InsulaUseSavedReset => "insula",
            Op::BasalFlowOverview
            | Op::BasalFlowOverviewWatch
            | Op::BasalFlowDetails
            | Op::BasalFlowTemplates
            | Op::BasalFlowUninstall
            | Op::BasalFlowDisable
            | Op::BasalFlowEnable
            | Op::BasalFlowRestoreStatus
            | Op::BasalFlowRestoreResume => "basal",
            Op::ConsentList
            | Op::ConsentGet
            | Op::ConsentPickedGrants
            | Op::ConsentPreviewOpen
            | Op::ConsentWatch
            | Op::ConsentAnswer
            | Op::ConsentHistory
            | Op::ConsentHistoryDelete
            | Op::PermissionsList
            | Op::PermissionsRevoke
            | Op::PermissionsWentBackSeen
            | Op::FleetSettingPublish
            | Op::PermissionsPrepare
            | Op::FleetRecordPublish
            | Op::PresenceReport => "cingulate",
            Op::GmailSourceAddresses
            | Op::GmailSourceState
            | Op::GmailSourceStateWatch
            | Op::GmailGapSeen
            | Op::PluginAccessList
            | Op::PluginAccessPrepare
            | Op::PluginAccessGrant
            | Op::PluginAccessRevoke
            | Op::ConnectionsOverview
            | Op::GithubBot
            | Op::GithubCoverage
            | Op::ConnectionsSignInScopes
            | Op::ConnectionsWatch
            | Op::ConnectionsAskForAccessSet
            | Op::ConnectionsTools
            | Op::ConnectionsToolsApprove
            | Op::ConnectionsToolsSet
            | Op::ConnectionsAddMcp
            | Op::ConnectionsRemoveMcp
            | Op::ConnectionsAcceptMcpChange
            | Op::SearchSetMonthlyLimit
            | Op::ConnectionPoliciesList
            | Op::ConnectionAuditList
            | Op::ConnectionPolicySet
            | Op::ConnectionRulePrepare
            | Op::ConnectionRuleAdd
            | Op::ConnectionRuleRevoke => "plexus",
            Op::AppleMailSourceAddresses
            | Op::AppleMailSourceState
            | Op::AppleMailSourceStateWatch
            | Op::AppleMailGapSeen
            | Op::AbilityAccessList
            | Op::AbilityAccessChoices
            | Op::AbilityAccessGrant
            | Op::AbilityAccessRevoke
            | Op::BrowserDetect
            | Op::PermissionStatus
            | Op::PermissionRequest => "cerebellum",
            Op::RemoteBuildsEligibility => "motor",
            Op::VaultSecretApprove
            | Op::VaultSecretApproveSigned
            | Op::VaultSecretDelete
            | Op::VaultAccessApprove
            | Op::VaultPhoneKeysRegister
            | Op::VaultSecretHome
            | Op::VaultSecretList
            | Op::VaultSecretCopiesCheck
            | Op::VaultSecretCopies
            | Op::ConnectorsList
            | Op::ConnectorsWatch
            | Op::VaultOperator
            | Op::VaultAccessRequest
            | Op::VaultSyncResolve
            | Op::VaultManageLogout
            | Op::VaultManageRemove
            | Op::VaultManageReactivate
            | Op::VaultManageSetPlan
            | Op::VaultManageClearCondition
            | Op::VaultDesktopKeyRegister
            | Op::VaultDesktopKeyRemove
            | Op::VaultApproverKeyStatus
            | Op::VaultApproverKeyCreate
            | Op::VaultApproverSign
            | Op::VaultApproverTransferAllow
            | Op::VaultApproverKeyDelete
            | Op::VaultApproverTapKeyStatus
            | Op::VaultApproverTapKeyCreate
            | Op::VaultApproverTapSign
            | Op::VaultLoginProviders
            | Op::VaultLoginStart
            | Op::VaultLoginComplete
            | Op::VaultLoginCancel
            | Op::VaultLoginWatch
            | Op::VaultGatewayCreate
            | Op::VaultApiKeyCreate
            | Op::VaultConnectDescribe
            | Op::VaultKeyCreate
            | Op::VaultSecretApproveBatch
            | Op::VaultRecoveryStatus
            | Op::VaultRecoveryPrepare
            | Op::VaultRecoveryConfirm
            | Op::VaultRecoveryLockConfirm
            | Op::VaultRecoveryDiscard
            | Op::VaultRecoveryPasskeyPrepare
            | Op::VaultRecoveryPasskeySeal
            | Op::VaultRecoveryPasswordFileCreate
            | Op::VaultRecoveryImport
            | Op::VaultRecoveryTransferStatus
            | Op::VaultRecoveryTransferStart
            | Op::VaultRecoveryTransferCancel
            | Op::GithubInstallations
            | Op::GithubInstallationRepositories => "claustrum",
            Op::McpAdapterList | Op::McpAdapterWatch => mcp_adapter::MODULE_ID,
            Op::HarnessStatus
            | Op::HarnessInstall
            | Op::HarnessRemove
            | Op::HarnessChooseFolder => harness_programs::MODULE_ID,
            Op::SpeechModels
            | Op::SpeechModelDownload
            | Op::SpeechModelStatus
            | Op::SpeechModelStop
            | Op::SpeechModelRemove => speech_models::MODULE_ID,
            Op::FusiformCatalogGet | Op::FusiformPlanPrices => "fusiform",
            // Named for the record only: [`call_routing`] sends it to whichever
            // module provides routing. AI Model Routing's settings page alone
            // asks this id itself for a task's choices ([`routing_page`]).
            Op::RoutingHeadChoices
            | Op::RoutingSelect
            | Op::RoutingDescribe
            | Op::RoutingWhatIf
            | Op::RoutingAccountChoices
            | Op::RoutingLadderChoices => "striatum",
            // Always sent to this id, never to another module that took over
            // routing: that module's settings are not the ones on the page.
            Op::RoutingSettingsPage | Op::RoutingSettingsSimulate => "striatum",
            Op::ColliculusEngines
            | Op::ColliculusPrepare
            | Op::ColliculusContextForAgent
            | Op::ColliculusUploadBegin
            | Op::ColliculusUploadAppend
            | Op::ColliculusUploadCommit
            | Op::ColliculusSubmit
            | Op::ColliculusStatus
            | Op::ColliculusResult => "colliculus",
            Op::McSessionData
            | Op::McContextStates
            | Op::McContextWatch
            | Op::McContextHead
            | Op::McContextHeadSection
            | Op::McContextCacheWhy
            | Op::McMemoriesStats
            | Op::McMemoriesPage
            | Op::McMemoriesGet
            | Op::McMemoriesFit
            | Op::McObservationsPage
            | Op::McProjectsList
            | Op::McFactsPage
            | Op::McDreamerStatus
            | Op::McDreamerRuns
            | Op::McDreamerRun
            | Op::McSessionsPage
            | Op::McNotesPage
            | Op::McProjectRemovalReview
            | Op::McProjectRemovalStatus
            | Op::McImportScan
            | Op::McImportProjects => "magic-context",
            Op::ArchiveList
            | Op::ArchiveRead
            | Op::ArchiveTicket
            | Op::ArchiveImportBegin
            | Op::ArchiveImportAppend
            | Op::ArchiveImportStatus
            | Op::ArchiveImportCommit
            | Op::ArchiveDelete
            | Op::BackupOverview
            | Op::BackupOverviewWatch
            | Op::BackupUsage
            | Op::BackupList
            | Op::BackupBrowse
            | Op::BackupComputers
            | Op::BackupHistory
            | Op::BackupPause
            | Op::BackupResume
            | Op::BackupRestoreStart
            | Op::BackupRestoreStatus
            | Op::BackupRestoreCancel
            | Op::BackupExportStart
            | Op::BackupExportStatus
            | Op::BackupExportCancel
            | Op::BackupJobWatch
            | Op::BackupDeleteRestorePoints
            | Op::BackupQuotaSet
            | Op::BackupRecoveryMove
            | Op::BackupRevoke
            | Op::BackupEnable
            | Op::BackupJoin
            | Op::BackupEnableCancel
            | Op::BackupProjectRun
            | Op::ProjectFilesSources
            | Op::ProjectFilesPreview
            | Op::ProjectFilesBring => "engram",
        }
    }

    /// Where the operation is routed: a module's management surface, for
    /// Magic Context its app read service, and for Fusiform's catalog its tool
    /// provider.
    pub fn target(self) -> RouteTarget {
        let module_id = self.module().into();
        match self {
            Op::SupervisorDrainNow | Op::ApproverList | Op::ApproverDecide => {
                panic!(
                    "{} uses the control channel, not a module route",
                    self.name()
                )
            }
            Op::McSessionData
            | Op::McContextStates
            | Op::McContextWatch
            | Op::McContextHead
            | Op::McContextHeadSection
            | Op::McContextCacheWhy
            | Op::McMemoriesStats
            | Op::McMemoriesPage
            | Op::McMemoriesGet
            | Op::McMemoriesFit
            | Op::McObservationsPage
            | Op::McProjectsList
            | Op::McFactsPage
            | Op::McDreamerStatus
            | Op::McDreamerRuns
            | Op::McDreamerRun
            | Op::McSessionsPage
            | Op::McNotesPage
            | Op::McProjectRemovalReview
            | Op::McProjectRemovalStatus => RouteTarget::InternalService {
                module_id,
                service_id: "mc-app-read".into(),
            },
            // The import service admits the desktop app for its two listings,
            // and Prefrontal for everything.
            Op::McImportScan | Op::McImportProjects => RouteTarget::InternalService {
                module_id,
                service_id: "mc-import/v1".into(),
            },
            Op::FusiformCatalogGet | Op::FusiformPlanPrices => {
                RouteTarget::ToolProvider { module_id }
            }
            Op::CallosumApprovalKeyConfirm
            | Op::CallosumConsentKeyStatus
            | Op::CallosumConsentKeyRemove
            | Op::CallosumTapKeyStatus
            | Op::CallosumTapKeyRegister
            | Op::CallosumPresenceWatch
            | Op::CallosumPresenceAnswer
            | Op::CallosumLocalApprovalKeyStatus
            | Op::CallosumLocalApprovalKeyRegister
            | Op::CallosumLocalApprovalKeyRemove
            | Op::CallosumLocalTapKeyStatus
            | Op::CallosumLocalTapKeyRegister
            | Op::VaultPhoneKeysRegister => RouteTarget::ManagementSurface { module_id },
            Op::CoreSessionOpen
            | Op::CoreSessionList
            | Op::CoreSessionWatch
            | Op::CoreSessionDelete
            | Op::CoreSessionRename
            | Op::CoreSessionSetModel
            | Op::CoreSessionModelChangeCosts
            | Op::CoreSessionPersonas
            | Op::CoreChatHosts
            | Op::CoreSessionSetPersonas => RouteTarget::ManagementSurface { module_id },
            _ => RouteTarget::ManagementSurface { module_id },
        }
    }

    /// The operation's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Op::SupervisorDrainNow => health::SUPERVISOR_DRAIN_NOW,
            Op::ApproverList => subc_control::approver::LIST,
            Op::ApproverDecide => subc_control::approver::DECIDE,
            Op::MailAssignmentsRead => "mail.assignments_read",
            Op::MailAssignmentsWatch => "mail.assignments_watch",
            Op::MailPrepare => "mail.prepare",
            Op::MailCommit => "mail.commit",
            Op::MailResult => "mail.result",
            Op::GmailSourceAddresses | Op::AppleMailSourceAddresses => "mail.source_addresses",
            Op::GmailSourceState | Op::AppleMailSourceState => "mail.source_state",
            Op::GmailSourceStateWatch | Op::AppleMailSourceStateWatch => "mail.source_state_watch",
            Op::GmailGapSeen | Op::AppleMailGapSeen => "mail.gap_seen",
            Op::OccipitalCommandsList => "commands.list",
            Op::OccipitalCommandsPreview => "commands.preview",
            Op::OccipitalCommandsRun => "commands.run",
            Op::ShellsWatch => "shells.watch",
            Op::ShellsOutput => "shells.output",
            Op::ShellsStop => "shells.stop",
            Op::UsageStepsSubscribe => cortexkit_usage_steps::OP_SUBSCRIBE,
            Op::UsageStepsHosts => "usage.steps.hosts",
            Op::UsageStepsSummary => "usage.steps.summary",
            Op::UsageStepsRead => cortexkit_usage_steps::OP_READ,
            Op::UsageCacheSteps => "usage.cache.steps",
            Op::UsageSpeedRead => "usage.speed.read",
            Op::UsageRunsList => "usage.runs.list",
            Op::UsageRunsRows => "usage.runs.rows",
            Op::UsageRunsDetail => "usage.runs.detail",
            Op::UsageRunsSubscribe => "usage.runs.subscribe",
            Op::SpendQuotaHistory => "spend.quota.history",
            Op::SpendFirstRecorded => "spend.first_recorded",
            Op::SpendReport => "spend.report",
            Op::SpendMultiplierReport => "spend.multiplier.report",
            Op::SpendLimitsStatus => "spend.limits.status",
            Op::AllowanceLeft => "allowance.left",
            Op::SpendLimitsMediaCheck => "spend.limits.media_check",
            Op::SpendLimitsEvents => "spend.limits.events",
            Op::SpendLimitsSubscribe => "spend.limits.subscribe",
            Op::AgentFleetIdentity => "agent.fleet_identity",
            Op::AgentFleetIdentityWatch => "agent.fleet_identity_watch",
            Op::AgentRename => "agent.rename",
            Op::AgentSetAvatar => "agent.set_avatar",
            Op::AgentDispose => "agent.dispose",
            Op::AgentArchive => "agent.archive",
            Op::AgentArchiveStatus => "agent.archive_status",
            Op::AgentArchiveWatch => "agent.archive_watch",
            Op::AgentArchiveCancel => "agent.archive_cancel",
            Op::AgentArchiveTargets => "agent.archive_targets",
            Op::AgentArchives => "agent.archives",
            Op::AgentRestore => "agent.restore",
            Op::AgentRestoreStatus => "agent.restore_status",
            Op::AgentRestoreWatch => "agent.restore_watch",
            Op::AgentRestoreCancel => "agent.restore_cancel",
            Op::AgentMove => "agent.move",
            Op::AgentMoves => "agent.moves",
            Op::AgentMoveStatus => "agent.move_status",
            Op::AgentMoveAbort => "agent.move_abort",
            Op::ArchiveList => "archive.list",
            Op::ArchiveRead => "archive.read",
            Op::ArchiveTicket => "archive.ticket",
            Op::ArchiveImportBegin => "archive.import_begin",
            Op::ArchiveImportAppend => "archive.import_append",
            Op::ArchiveImportStatus => "archive.import_status",
            Op::ArchiveImportCommit => "archive.import_commit",
            Op::ArchiveDelete => "archive.delete",
            Op::BackupOverview => "backup.overview",
            Op::BackupOverviewWatch => "backup.overview_watch",
            Op::BackupUsage => "backup.usage",
            Op::BackupList => "backup.list",
            Op::BackupBrowse => "backup.browse",
            Op::BackupComputers => "backup.computers",
            Op::BackupHistory => "backup.history",
            Op::BackupPause => "backup.pause",
            Op::BackupResume => "backup.resume",
            Op::BackupRestoreStart => "restore.start",
            Op::BackupRestoreStatus => "restore.status",
            Op::BackupRestoreCancel => "restore.cancel",
            Op::BackupExportStart => "export.start",
            Op::BackupExportStatus => "export.status",
            Op::BackupExportCancel => "export.cancel",
            Op::BackupJobWatch => "job.watch",
            Op::BackupDeleteRestorePoints => "backup.delete_restore_points",
            Op::BackupQuotaSet => "engram.quota_set",
            Op::BackupRecoveryMove => "engram.recovery_move",
            Op::BackupRevoke => "engram.revoke",
            Op::BackupEnable => "engram.backup_enable",
            Op::BackupJoin => "engram.backup_join",
            Op::BackupEnableCancel => "engram.backup_enable_cancel",
            Op::BackupProjectRun => "backup.project_run",
            Op::ProjectFilesSources => "project_files.sources",
            Op::ProjectFilesPreview => "project_files.preview",
            Op::ProjectFilesBring => "project_files.bring",
            Op::ProjectsEnumerate => "enumerate",
            Op::ProjectComputers => "project.computers",
            Op::ProjectComputersWatch => "project.computers_watch",
            Op::ProjectResolve => "resolve",
            Op::ProjectContext => "context.project",
            Op::UserGet => "user.get",
            Op::ProjectGetPack => "project.get_pack",
            Op::ProjectCatalogDefaults => "catalog.defaults",
            Op::ProjectRemoved => "project.removed",
            Op::ProjectRegister => "register",
            Op::ProjectRegisterMany => "project.register_many",
            Op::ProjectApproveRoot => "approve_root",
            Op::ProjectRebindRoot => "rebind_root",
            Op::ProjectRelocateRoot => "project.relocate_root",
            Op::ProjectApproveRootConfirmed => "approve_root_confirmed",
            Op::ProjectApproveWorkspaceRootConfirmed => "approve_workspace_root_confirmed",
            Op::ProjectAddRoot => "add_root",
            Op::ProjectRemoveRoot => "remove_root",
            Op::ProjectAssignWorkspace => "assign_workspace",
            Op::ProjectSetWorkspaceRoot => "set_workspace_root",
            Op::ProjectRemovePreview => "project.remove_preview",
            Op::ProjectRemove => "project.remove",
            Op::WorkspaceRemovePreview => "workspace.remove_preview",
            Op::WorkspaceRemove => "workspace.remove",
            Op::ProjectFolderAdd => "project.folder_add",
            Op::ProjectFolderJob => "project.folder_job",
            Op::ProjectFolderJobsWatch => "project.folder_jobs_watch",
            Op::ProjectFolderCancel => "project.folder_cancel",
            Op::ProjectSetDomain => "project.set_domain",
            Op::ProjectSetPack => "project.set_pack",
            Op::ProjectClearPack => "project.clear_pack",
            Op::ProjectPackChangePreview => "project.pack_change_preview",
            Op::ProjectKinds => "project.kinds",
            Op::CatalogInstalled => "catalog.installed",
            Op::CatalogInstalledWatch => "catalog.installed_watch",
            Op::CatalogCheckUpdates => "catalog.check_updates",
            Op::CatalogAutoUpdatesSet => "catalog.auto_updates_set",
            Op::CatalogUsedBy => "catalog.used_by",
            Op::CatalogRemovePreview => "catalog.remove_from_all_preview",
            Op::CatalogRemoveFromAll => "catalog.remove_from_all",
            Op::CatalogReviewPrepare => "catalog.review_prepare",
            Op::CatalogReviewGet => "catalog.review_get",
            Op::CatalogReviewPickedGrants => "catalog.review_picked_grants",
            Op::CatalogReviewSource => "catalog.review_source",
            Op::CatalogReviewCompare => "catalog.review_compare",
            Op::CatalogReviewApply => "catalog.review_apply",
            Op::CatalogReviewStatus => "catalog.review_status",
            Op::CatalogPreviewRelease => "catalog.preview_release",
            Op::CatalogPublishRelease => "catalog.publish_release",
            Op::CatalogPublishableScopes => "catalog.publishable_scopes",
            Op::AgentForSession => "agent.for_session",
            Op::AgentSessionForRunner => "agent.session_for_runner",
            Op::AgentSessionForHarness => "agent.session_for_harness",
            Op::AgentSessions => "agent.sessions",
            Op::AgentSessionsWatch => "agent.sessions_watch",
            Op::CoreFleetStatusWatch => "fleet.status_watch",
            Op::CoreDndSet => "dnd.set",
            Op::CoreDndClear => "dnd.clear",
            Op::CorePersonaFlowsList => "persona.flows.list",
            Op::CorePersonaFlowsOverride => "persona.flows.override",
            Op::AgentAvatarRead => "agent.avatar_read",
            Op::AgentWhereMany => "agent.where_many",
            Op::AgentWhereWatch => "agent.where_watch",
            Op::NodeSelf => "node.self",
            Op::HubMembers => "hub.members",
            Op::CoreBoardState => "board.state",
            Op::CoreAwaitedApprovalsWatch => "awaited_work.approvals_watch",
            Op::CoreAsksPending => "ask.list_pending_for_user",
            Op::CoreAsksWatch => "ask.watch_pending_for_user",
            Op::CoreAskAnswer => "ask.persist_answer",
            Op::CoreAskClarify => "ask.request_clarification",
            Op::CoreAskDismissChecked => "ask.resolve_user_ask_checked",
            Op::CoreAskKeepForLater => "ask.keep_for_later",
            Op::CoreAskReopen => "ask.reopen",
            Op::CoreAskGet => "ask.get",
            Op::CorePeerThread => "peer.thread",
            Op::CoreNoticeList => "notice.list",
            Op::CoreNoticeWatch => "notice.watch",
            Op::CoreNoticeRead => "notice.read",
            Op::CoreNoticeDismiss => "notice.dismiss",
            Op::CoreNoticeMute => "notice.mute",
            Op::CoreNoticeUnmute => "notice.unmute",
            Op::OccipitalSendMessage => "session.enqueue_user_message",
            Op::OccipitalRetryUnsent => "session.retry_unsent",
            Op::CoreAttachmentBegin => "attachment.begin",
            Op::CoreAttachmentAppend => "attachment.append",
            Op::CoreAttachmentStatus => "attachment.status",
            Op::CoreAttachmentCommit => "attachment.commit",
            Op::OccipitalStop => "session.stop",
            Op::OccipitalPromoteSend => "session.promote_send",
            Op::OccipitalStopAll => "session.stop_all",
            Op::OccipitalRequestContext => "session.request_context",
            Op::OccipitalUploadBegin => "upload.begin",
            Op::OccipitalUploadChunk => "upload.chunk",
            Op::OccipitalUploadStatus => "upload.status",
            Op::OccipitalUploadFinish => "upload.finish",
            Op::OccipitalUploadPlace => "upload.place",
            Op::OccipitalMedia => "session.media",
            Op::OccipitalToolViews => "display.views",
            Op::OccipitalToolTemplate => "display.template",
            Op::OccipitalToolDetail => "session.tool_detail",
            Op::OccipitalViewRead => "session.view_read",
            Op::CoreAgentDetails => "agent.details",
            Op::CoreAgentPersonaChoices => "agent.persona_choices",
            Op::CoreAgentSetPersona => "agent.set_persona",
            Op::CoreAgentConfiguration => "agent.configuration",
            Op::CoreAgentConfigurationWatch => "agent.configuration_watch",
            Op::CoreAgentConfigure => "agent.configure",
            Op::CoreWorkerRoles => "worker.roles",
            Op::CoreAgentHire => "agent.hire",
            Op::CoreSessionOpen => "session.open",
            Op::CoreSessionList => "session.list",
            Op::CoreSessionWatch => "session.watch",
            Op::CoreSessionDelete => "session.delete",
            Op::CoreSessionRename => "session.rename",
            Op::CoreSessionSetModel => "session.set_model",
            Op::CoreSessionModelChangeCosts => "session.model_change_costs",
            Op::CoreSessionPersonas => "session.personas",
            Op::CoreChatHosts => "chat.hosts",
            Op::CoreSessionSetPersonas => "session.set_personas",
            Op::CorePersonaList => "persona.list",
            Op::CorePersonaListWatch => "persona.list_watch",
            Op::CorePersonaRead => "persona.read",
            Op::CorePersonaRequestStatus => "persona.request_status",
            Op::CorePersonaSave => "persona.save",
            Op::CorePersonaSaveForAgent => "persona.save_for_agent",
            Op::CorePersonaDelete => "persona.delete",
            Op::CorePersonaPreview => "persona.preview",
            Op::CorePersonaPublishPrepare => "persona.publish_prepare",
            Op::CoreAgentSetPurpose => "agent.set_purpose",
            Op::CoreAgentSetSupervisor => "agent.set_supervisor",
            Op::CoreAgentOpenWork => "agent.open_work",
            Op::CoreWorkRow => "work.row",
            Op::CoreWorkerControlState => worker_control::CONTROL_STATE_METHOD,
            Op::CoreWorkerControl => worker_control::CONTROL_METHOD,
            Op::CoreWorkScoreReport => "work.score_report",
            Op::CoreRunnerHeadSetModel => "runner_head.set_model",
            Op::CoreRunnerHeadModelChangeCosts => "runner_head.model_change_costs",
            Op::CoreRunnerHeadPendingChanges => "runner_head.pending_changes",
            Op::CoreRunnerHeadFlush => "runner_head.flush",
            Op::CoreAgentSwitchHarness => "agent.switch_harness",
            Op::CoreAgentSwitchHarnessCancel => "agent.switch_harness_cancel",
            Op::CoreAgentSwitchStatus => "agent.switch_status",
            Op::CoreAgentSwitchStatusWatch => "agent.switch_status_watch",
            Op::CoreAgentSwitchTargets => "agent.switch_targets",
            Op::CoreImportStart => "import.start",
            Op::CoreImportRetry => "import.retry",
            Op::CoreImportStatus => "import.status",
            Op::CoreImportList => "import.list",
            Op::CoreImportWatch => "import.watch",
            Op::McImportScan => "import.scan",
            Op::McImportProjects => "import.projects",
            Op::RoutingHeadChoices => "route.head_choices",
            Op::CoreWorkGraph => "work.graph",
            Op::CoreWorkGraphWatch => "work.graph_watch",
            Op::CoreReviewList => "review.list",
            Op::CoreArtifactListForUser => "artifact.list_for_user",
            Op::CoreArtifactListForUserWatch => "artifact.list_for_user_watch",
            Op::CoreReviewListForUser => "review.list_for_user",
            Op::CoreReviewListForUserWatch => "review.list_for_user_watch",
            Op::CoreArtifactStat => "artifact.stat",
            Op::CoreArtifactRange => "artifact.read_range",
            Op::CoreArtifactGet => "artifact.get",
            Op::CoreFileRead => "operator.file_read",
            Op::CoreFileReadRange => "operator.file_read_range",
            Op::CoreDirList => "operator.dir_list",
            Op::CoreFolderBrowse => "folder.browse",
            Op::CoreProjectRemovalReview => "project.removal_review",
            Op::CoreProjectRemovalStatus => "project.removal_status",
            Op::CorePageBundle => "page.bundle",
            Op::ConsentList => "consent.list_pending",
            Op::ConsentGet => "consent.get",
            Op::ConsentPickedGrants => "consent.picked_grants",
            Op::ConsentPreviewOpen => "consent.preview_open",
            Op::ConsentWatch => "consent.watch_pending",
            Op::ConsentAnswer => "consent.answer",
            Op::ConsentHistory => "consent.history",
            Op::ConsentHistoryDelete => "consent.history_delete",
            Op::VaultSecretApprove | Op::VaultSecretApproveSigned => "secret.approve",
            Op::VaultSecretDelete => "secret.delete",
            Op::VaultAccessApprove => "access.approve",
            Op::VaultPhoneKeysRegister => "secret.phone_keys_register",
            Op::VaultSecretHome => "secret.home",
            Op::VaultSecretList => "secret.list",
            Op::VaultSecretCopiesCheck => "secret.copies_check",
            Op::VaultSecretCopies => "secret.copies",
            Op::ConnectorsList => "connectors.list",
            Op::ConnectorsWatch => "connectors.watch",
            Op::McpAdapterList => "connectors.list",
            Op::McpAdapterWatch => "connectors.watch",
            Op::HarnessStatus => "harness.status",
            Op::HarnessInstall => "harness.install",
            Op::HarnessRemove => "harness.remove",
            Op::HarnessChooseFolder => "agent_streams.choose_folder",
            Op::SpeechModels => "models.catalog",
            Op::SpeechModelDownload => "models.download",
            Op::SpeechModelStatus => "model.status",
            Op::SpeechModelStop => "models.download.cancel",
            Op::SpeechModelRemove => "models.remove",
            Op::VaultOperator => "operator.op",
            Op::VaultAccessRequest => "operator.request",
            Op::VaultSyncResolve => "sync.resolve",
            Op::VaultManageLogout => "manage.logout",
            Op::VaultManageRemove => "manage.remove",
            Op::VaultManageReactivate => "manage.reactivate",
            Op::VaultManageSetPlan => "manage.set_plan",
            Op::VaultManageClearCondition => "manage.clear_condition",
            Op::VaultDesktopKeyRegister => "fleet.desktop_key_register",
            Op::VaultDesktopKeyRemove => "fleet.desktop_key_remove",
            Op::VaultApproverKeyStatus => "approver.key_status",
            Op::VaultApproverKeyCreate => "approver.key_create",
            Op::VaultApproverSign => "approver.sign",
            Op::VaultApproverTransferAllow => "approver.transfer_allow",
            Op::VaultApproverKeyDelete => "approver.key_delete",
            Op::VaultApproverTapKeyStatus => "approver.tap_key_status",
            Op::VaultApproverTapKeyCreate => "approver.tap_key_create",
            Op::VaultApproverTapSign => "approver.tap_sign",
            Op::VaultLoginProviders => "login.providers",
            Op::VaultLoginStart => "login.start",
            Op::VaultLoginComplete => "login.complete",
            Op::VaultLoginCancel => "login.cancel",
            Op::VaultLoginWatch => "login.watch",
            Op::VaultGatewayCreate => "gateway.create",
            Op::VaultApiKeyCreate => "apikey.create",
            Op::VaultConnectDescribe => "connect.describe",
            Op::VaultKeyCreate => "key.create",
            Op::VaultSecretApproveBatch => "secret.approve_batch",
            Op::VaultRecoveryStatus => "recovery.status",
            Op::VaultRecoveryPrepare => "recovery.key_create_prepare",
            Op::VaultRecoveryConfirm => "recovery.key_create_confirm",
            Op::VaultRecoveryLockConfirm => "recovery.lock_confirm",
            Op::VaultRecoveryDiscard => "recovery.key_change_discard",
            Op::VaultRecoveryPasskeyPrepare => "recovery.passkey_prepare",
            Op::VaultRecoveryPasskeySeal => "recovery.passkey_seal",
            Op::VaultRecoveryPasswordFileCreate => "recovery.password_file_create",
            Op::VaultRecoveryImport => "recovery.key_import",
            Op::VaultRecoveryTransferStatus => "recovery.transfer_status",
            Op::VaultRecoveryTransferStart => "recovery.transfer_start",
            Op::VaultRecoveryTransferCancel => "recovery.transfer_cancel",
            Op::GithubInstallations => "github.installations",
            Op::GithubInstallationRepositories => "github.installation_repositories",
            Op::PermissionsList => "permissions.list_all",
            Op::PermissionsRevoke => "permissions.revoke",
            Op::PermissionsWentBackSeen => "permissions.went_back_seen",
            Op::FleetSettingPublish => "fleet.setting_publish",
            Op::PermissionsPrepare => "permissions.prepare",
            Op::FleetRecordPublish => "fleet.record_publish",
            Op::PluginAccessList => "plugin_access.list",
            Op::PluginAccessPrepare => "plugin_access.prepare",
            Op::PluginAccessGrant => "plugin_access.grant",
            Op::PluginAccessRevoke => "plugin_access.revoke",
            Op::AbilityAccessList => "ability_access.list",
            Op::AbilityAccessChoices => "ability_access.choices",
            Op::AbilityAccessGrant => "ability_access.grant",
            Op::AbilityAccessRevoke => "ability_access.revoke",
            Op::BrowserDetect => "browser.detect",
            Op::PermissionStatus => "permission.status",
            Op::PermissionRequest => "permission.request",
            Op::RemoteBuildsEligibility => "remote_builds.eligibility",
            Op::ConnectionsOverview => "connections.overview",
            Op::GithubBot => "github.bot",
            Op::GithubCoverage => "github.coverage",
            Op::ConnectionsSignInScopes => "connections.sign_in_scopes",
            Op::ConnectionsWatch => "connections.watch",
            Op::ConnectionsAskForAccessSet => "connections.ask_for_access.set",
            Op::ConnectionsTools => "connections.tools",
            Op::ConnectionsToolsApprove => "connections.tools.approve",
            Op::ConnectionsToolsSet => "connections.tools.set",
            Op::ConnectionsAddMcp => "connections.add_mcp",
            Op::ConnectionsRemoveMcp => "connections.remove_mcp",
            Op::ConnectionsAcceptMcpChange => "connections.accept_mcp_change",
            Op::SearchSetMonthlyLimit => "search.set_monthly_limit",
            Op::ConnectionPoliciesList => "policies.list",
            Op::ConnectionAuditList => "audit.list",
            Op::ConnectionPolicySet => "policies.set",
            Op::ConnectionRulePrepare => "rules.prepare",
            Op::ConnectionRuleAdd => "rules.add",
            // Service Connections' own end of the Permissions revoke, which
            // takes the rule's id alone.
            Op::ConnectionRuleRevoke => "permissions.revoke",
            Op::PresenceReport => "presence.report",
            Op::FusiformCatalogGet => "catalog.get",
            Op::FusiformPlanPrices => "plan.prices",
            Op::CoreReviewGet => "review.get",
            Op::CoreReviewCreate => "review.create",
            Op::CoreReviewRound => "review.round",
            Op::CoreReviewDiff => "review.diff",
            Op::CoreRoomsList => "rooms.list_for_user",
            Op::CoreRoomsWatch => "rooms.watch_for_user",
            Op::CoreRoomRead => "rooms.read_for_user",
            Op::CoreRoomPostsWatch => "rooms.posts_watch",
            Op::CoreRoomRepair => "rooms.repair",
            Op::CoreRoomDismissRejected => "rooms.dismiss_rejected",
            Op::CoreRoomPost => "rooms.post",
            Op::CoreRoomSignal => "rooms.signal",
            Op::CoreRoomInvite => "rooms.invite",
            Op::CoreRoomRemove => "rooms.remove",
            Op::CoreRoomMarkRead => "rooms.mark_read",
            Op::CoreRoomCreate => "rooms.create",
            Op::CoreRoomJoin => "rooms.join",
            Op::CoreRoomLeave => "rooms.leave",
            Op::CoreRoomAdjourn => "rooms.adjourn",
            Op::CorePresenceDeliveryGet => "presence.delivery_get",
            Op::CorePresenceDeliveryWatch => "presence.delivery_watch",
            Op::CallosumCandidates => "callosum.pairing_candidates_read",
            Op::CallosumCandidatesWatch => "callosum.pairing_candidates_watch",
            Op::CallosumUnpair => "callosum.unpair",
            Op::CallosumIntroduce => "callosum.introduce",
            Op::CallosumStartAnew => start_anew::KIND,
            Op::CallosumSharedPermissionsUse => shared_permissions_use::KIND,
            Op::CallosumSharingSet => "callosum.sharing_set",
            Op::CallosumRename => "callosum.rename",
            Op::CallosumDeviceApprovalsRead => "callosum.device_approvals_read",
            Op::CallosumDeviceApprovalsWatch => "callosum.device_approvals_watch",
            Op::CallosumDeviceApprovalAnswer => "callosum.device_approval_answer",
            Op::CallosumApprovalKeyConfirm => "callosum.approval_key_confirm",
            Op::CallosumConsentKeyStatus => "callosum.consent_key_status",
            Op::CallosumConsentKeyRemove => "callosum.consent_key_remove",
            Op::CallosumTapKeyStatus => "callosum.tap_key_status",
            Op::CallosumTapKeyRegister => "callosum.tap_key_register",
            Op::CallosumPresenceWatch => "callosum.presence_watch",
            Op::CallosumPresenceAnswer => "callosum.presence_answer",
            Op::CallosumLocalApprovalKeyStatus => "callosum.local_approval_key_status",
            Op::CallosumLocalApprovalKeyRegister => "callosum.local_approval_key_register",
            Op::CallosumLocalApprovalKeyRemove => "callosum.local_approval_key_remove",
            Op::CallosumLocalTapKeyStatus => "callosum.local_tap_key_status",
            Op::CallosumLocalTapKeyRegister => "callosum.local_tap_key_register",
            Op::BasalFlowOverview => "flow.overview",
            Op::BasalFlowOverviewWatch => "flow.overview_watch",
            Op::BasalFlowDetails => "flow.details",
            Op::BasalFlowUninstall => "flow.uninstall",
            Op::BasalFlowDisable => "flow.disable",
            Op::BasalFlowEnable => "flow.enable",
            Op::BasalFlowTemplates => "flow.templates",
            Op::BasalFlowRestoreStatus => "flow.restore_status",
            Op::BasalFlowRestoreResume => "flow.restore_resume",
            Op::CallosumPairOpen => "callosum.pairing_computer_open",
            Op::CallosumPairWatch => "callosum.pairing_computer_watch",
            Op::CallosumPairConfirm => "callosum.pairing_computer_confirm",
            Op::CallosumPairCancel => "callosum.pairing_cancel",
            Op::CallosumPhoneCodeOpen => "callosum.pairing_qr_open",
            Op::CallosumPhoneCodeWatch => "callosum.pairing_qr_watch",
            Op::CallosumPhoneCodeConfirm => "callosum.pairing_qr_confirm",
            Op::CallosumPhoneCodeCancel => "callosum.pairing_qr_cancel",
            Op::CallosumComputerAddOpen => "callosum.computer_add_open",
            Op::CallosumComputerAddConfirm => "callosum.computer_add_confirm",
            Op::CallosumComputerAddDecline => "callosum.computer_add_decline",
            Op::CallosumComputerAddRead => "callosum.computer_add_read",
            Op::CallosumComputerAddWatch => "callosum.computer_add_watch",
            Op::CallosumComputerAddTakeBack => "callosum.computer_add_take_back",
            Op::CallosumCompanionAuthorize => "callosum.companion_authorize",
            Op::CallosumDeviceRemovalOtherStart => "callosum.device_removal_other_start",
            Op::CallosumDeviceRemovalOtherState => "callosum.device_removal_other_state",
            Op::CallosumDeviceRemovalOtherConfirm => "callosum.device_removal_other_confirm",
            Op::CallosumDeviceRemovalOtherCancel => "callosum.device_removal_other_cancel",
            Op::CallosumRemotePairingCandidatesRead => "callosum.remote_pairing_candidates_read",
            Op::CallosumRemotePairingOpen => "callosum.remote_pairing_open",
            Op::CallosumRemotePairingWatch => "callosum.remote_pairing_watch",
            Op::CallosumRemotePairingConfirm => "callosum.remote_pairing_confirm",
            Op::CallosumRemotePairingCancel => "callosum.remote_pairing_cancel",
            Op::CallosumRemotePairingPermissionSet => "callosum.remote_pairing_permission_set",
            Op::CallosumRemotePairingBatchOpen => "callosum.remote_pairing_batch_open",
            Op::CallosumRemotePairingBatchWatch => "callosum.remote_pairing_batch_watch",
            Op::CallosumRemotePairingBatchCancel => "callosum.remote_pairing_batch_cancel",
            Op::CallosumRemotePairingOfferWatch => "callosum.remote_pairing_offer_watch",
            Op::CallosumRemotePairingOfferAccept => "callosum.remote_pairing_offer_accept",
            Op::CallosumRemotePairingOfferReport => "callosum.remote_pairing_offer_report",
            Op::CallosumDeviceAccessRead => "callosum.device_access_read",
            Op::CallosumDeviceAccessWatch => "callosum.device_access_watch",
            Op::CallosumDeviceAccessPreview => "callosum.device_access_preview",
            Op::CallosumDeviceAccessSave => "callosum.device_access_save",
            Op::CallosumDeviceAccessReset => "callosum.device_access_reset",
            Op::CallosumVaultHoldClear => "callosum.vault_hold_clear",
            Op::CallosumDevicesWatch => "callosum.devices_watch",
            Op::CallosumDevicesRead => "callosum.devices_read",
            Op::CallosumIdentityRead => "callosum.identity_read",
            Op::CallosumAccountRead => "callosum.account_read",
            Op::CallosumComputersRead => "callosum.computers_read",
            Op::CallosumFleetComputersRead => "callosum.fleet_computers_read",
            Op::CallosumFleetRecordStatus => "callosum.fleet_record_status",
            Op::CallosumFleetRecordStatusWatch => "callosum.fleet_record_status_watch",
            Op::InsulaUsageGet => "usage.get",
            Op::InsulaUsageWatch => "usage.watch",
            Op::InsulaUseSavedReset => "usage.use_saved_reset",
            Op::OccipitalTranscriptPage => "session.transcript_page",
            Op::OccipitalSessionDetails => "session.details",
            Op::OccipitalRemovalPreview => "chats.removal_preview",
            Op::OccipitalRemovalStatus => "chats.removal_status",
            Op::OccipitalModelNames => "display.model_names",
            Op::OccipitalChatWatch => "session.chat_watch",
            Op::OccipitalChatRead => "session.chat_read",
            Op::OccipitalChatTakeBack => "session.chat_take_back",
            Op::McSessionData => "session_data.read",
            Op::McContextStates => "context.states",
            Op::McContextWatch => "context.watch",
            Op::McContextHead => "context.head",
            Op::McContextHeadSection => "context.head_section",
            Op::McContextCacheWhy => "context.cache_why",
            Op::McMemoriesStats => "memories.stats",
            Op::McMemoriesPage => "memories.page",
            Op::McMemoriesGet => "memories.get",
            Op::McMemoriesFit => "memories.fit",
            Op::McObservationsPage => "observations.page",
            Op::McProjectsList => "projects.list",
            Op::McFactsPage => "facts.page",
            Op::McDreamerStatus => "dreamer.status",
            Op::McDreamerRuns => "dreamer.runs",
            Op::McDreamerRun => "dreamer.run",
            Op::McSessionsPage => "sessions.page",
            Op::McNotesPage => "notes.page",
            Op::McProjectRemovalReview => "project.removal_review",
            Op::McProjectRemovalStatus => "project.removal_status",
            Op::ColliculusEngines => "colliculus.engines",
            Op::ColliculusPrepare => "media.prepare",
            Op::ColliculusContextForAgent => "context.for_agent",
            Op::ColliculusUploadBegin => "media.upload_begin",
            Op::ColliculusUploadAppend => "media.upload_append",
            Op::ColliculusUploadCommit => "media.upload_commit",
            Op::ColliculusSubmit => "media.submit",
            Op::ColliculusStatus => "media.status",
            Op::ColliculusResult => "media.result",
            Op::RoutingSelect => "route.select",
            Op::RoutingDescribe => "role.describe",
            Op::RoutingWhatIf => "route.what_if",
            Op::RoutingAccountChoices => "route.account_choices",
            Op::RoutingLadderChoices => "route.ladder_choices",
            Op::RoutingSettingsPage => "route.settings_page",
            Op::RoutingSettingsSimulate => "route.settings_simulate",
        }
    }
}

/// Route, bind identity and wire body of a request without secret material.
pub type Request = (RouteTarget, BindIdentity, Vec<u8>);

/// Where `op` goes, who the app says it is, and the request body.
///
/// The daemon stamps a plain local process as a direct caller whatever the
/// bind says, so these labels only name the app in the daemon's logs. A route
/// names no project folder: the app speaks for the person, not for one
/// project, and the modules it calls treat a direct route without one as
/// project-free.
pub fn request(op: Op, params: &impl Serialize) -> Request {
    let (target, identity) = request_route(op);
    // A tool provider takes a tool call, `{name, arguments}`; every other
    // surface takes `{method, params}`.
    let body = match target {
        RouteTarget::ToolProvider { .. } => {
            serde_json::json!({ "name": op.name(), "arguments": params })
        }
        // The adapter that runs local MCP servers takes its two operations by
        // `op` alone: neither has parameters.
        _ if matches!(op, Op::McpAdapterList | Op::McpAdapterWatch) => {
            serde_json::json!({ "op": op.name() })
        }
        _ => serde_json::json!({ "method": op.name(), "params": params }),
    };
    let body = serde_json::to_vec(&body).expect("a request encodes");
    (target, identity, body)
}

fn request_route(op: Op) -> (RouteTarget, BindIdentity) {
    let mut identity = app_identity();
    if op.is_for_no_session() {
        identity.session = String::new();
    }
    (op.target(), identity)
}

fn app_identity() -> BindIdentity {
    BindIdentity::new(
        "alfonso-desktop",
        format!("alfonso-desktop-{}", std::process::id()),
    )
}

pub fn result_or_bare(body: &[u8]) -> serde_json::Result<serde_json::Value> {
    let mut reply: serde_json::Value = serde_json::from_slice(body)?;
    Ok(reply
        .get_mut("result")
        .map(serde_json::Value::take)
        .unwrap_or(reply))
}

pub use alfonso_chat::decode;

/// The failure of a call the app never made, as it has no link to this
/// computer's daemon. [`maybe_sent`] knows that it wasn't sent.
pub fn no_link() -> subc_client_rs::CallError {
    subc_client_rs::CallError::NotSent(Box::new(conn::NoLink))
}

/// The failure of a call the app never made, as it has no link to the paired
/// computer the call was for. [`maybe_sent`] knows that it wasn't sent.
pub fn no_paired_link() -> subc_client_rs::CallError {
    conn::PairedError::NotSent(conn::PairedFailure::CannotBeReached).into()
}

/// The failure of a call the app itself decided not to make, because `why`:
/// what the person reviewed has changed, say, or the connection it was for
/// was replaced. [`maybe_sent`] knows that it wasn't sent, and
/// [`waiting_helps`] that it must not go again by itself. Only for a call
/// that had not left. `why` goes to the log, never to the person. A missing
/// link has its own errors, [`no_link`] and [`no_paired_link`].
pub fn withheld(why: &'static str) -> subc_client_rs::CallError {
    subc_client_rs::CallError::NotSent(Box::new(conn::Withheld(why)))
}

/// Whether a failed write may have reached the module and must keep its request id.
/// `NotSent` describes the final attempt, not the whole call: only
/// [`subc_client_rs::CallError::never_forwarded`] returning `Some(true)` proves
/// that no attempt was forwarded. Missing evidence is not safe to resend as a
/// new request. The app's own errors for a call it never made ([`no_link`],
/// [`no_paired_link`], [`withheld`] and those a paired link gives) are proof too,
/// and an answered module refusal is separate.
pub fn maybe_sent(error: &subc_client_rs::CallError) -> bool {
    use subc_client_rs::CallError;
    match error {
        CallError::NotSent(source) => {
            !source.is::<conn::NoLink>()
                && !source.is::<conn::Withheld>()
                && !source.is::<conn::LocalOnly>()
                && !source.is::<conn::PairedNotSent>()
                && !source.is::<conn::TooOld>()
                && !source.is::<conn::DetailsUnavailable>()
                && !source.is::<conn::ReadNotShared>()
                && error.never_forwarded() != Some(true)
        }
        // The router rejected the current frame; an earlier attempt may have arrived.
        CallError::RouteDead(_) => true,
        CallError::OutcomeUnknown(_) | CallError::SubscriptionBackpressure(_) => true,
        CallError::Module(_)
        | CallError::DaemonTooOld { .. }
        | CallError::StaleRouteHandle(_)
        | CallError::CapabilityUnprovided { .. }
        | CallError::CapabilityAmbiguous { .. }
        | CallError::InvalidCapabilityIdentifier { .. } => false,
    }
}

/// Whether a write that never left could go through after a wait: the
/// module or this computer couldn't be reached, or the module wasn't
/// running. A daemon too old for the app, a capability no one module answers
/// for, or an operation not shared with this app won't change by waiting. A
/// write the app itself held back ([`withheld`]) needs a new press.
/// Only for an error [`maybe_sent`] calls unsent.
pub fn waiting_helps(error: &subc_client_rs::CallError) -> bool {
    use subc_client_rs::CallError;
    match error {
        CallError::NotSent(source) => {
            !source.is::<conn::Withheld>()
                && !source.is::<conn::LocalOnly>()
                && !source.is::<conn::ReadNotShared>()
                && !source.is::<conn::DetailsUnavailable>()
        }
        CallError::StaleRouteHandle(_) | CallError::CapabilityUnprovided { .. } => true,
        _ => false,
    }
}

/// Whether the same read may go through later with nothing changed but time:
/// `module` or its computer couldn't be reached, is starting or busy, or took
/// too long. Not after an answer about what was asked for, nor where this app
/// or the other computer is too old or isn't let in.
pub fn waiting_helps_a_read(module: &str, error: &subc_client_rs::CallError) -> bool {
    use subc_client_rs::CallError;
    match error {
        CallError::Module(refusal) => {
            transient_refusal(refusal.detail.as_ref())
                || busy_wait_for_error(module, error).is_some()
                || matches!(
                    refusal.code.as_str(),
                    "module_reloading"
                        | "module_warming"
                        | "target_unavailable"
                        | "route_busy"
                        | "busy"
                        | "transient"
                        | "unavailable"
                        | "rate_limited"
                        | "store_busy"
                        | "store_unavailable"
                        | "fed_busy"
                        | "fed_peer_unreachable"
                        | "fed_target_unavailable"
                )
        }
        CallError::NotSent(source)
            if source.is::<conn::Withheld>()
                || source.is::<conn::LocalOnly>()
                || source.is::<conn::ReadNotShared>()
                || source.is::<conn::DetailsUnavailable>()
                || source.is::<conn::TooOld>() =>
        {
            false
        }
        CallError::DaemonTooOld { .. }
        | CallError::CapabilityAmbiguous { .. }
        | CallError::InvalidCapabilityIdentifier { .. } => false,
        _ => error
            .route_open_refusal()
            .is_none_or(|body| !route_refusal::not_let_in(body)),
    }
}

/// How long a module that refused a write as busy asked the app to wait,
/// when its refusal says (`retryAfterMs`).
pub fn asked_to_wait(error: &subc_client_rs::CallError) -> Option<Duration> {
    let subc_client_rs::CallError::Module(refusal) = error else {
        return None;
    };
    asked_to_wait_in(refusal.detail.as_ref())
}

/// [`asked_to_wait`], from the refusal's `detail`.
fn asked_to_wait_in(detail: Option<&serde_json::Value>) -> Option<Duration> {
    let millis = detail?.get("retryAfterMs")?.as_u64()?;
    Some(Duration::from_millis(millis))
}

#[cfg(test)]
fn route_dead_for_test() -> subc_client_rs::CallError {
    subc_client_rs::CallError::RouteDead(Box::new(subc_protocol::ErrorBody::new(
        "unknown_channel",
        "the route is no longer open",
    )))
}

/// How long a read that failed waits before it may be sent again.
pub const RETRY_AFTER: Duration = Duration::from_secs(30);

/// The longest [`retry_wait`] waits.
pub const RETRY_MAX: Duration = Duration::from_secs(600);

/// How long a read waits before it may be sent again after `failures` reads
/// of it failed in a row: 30 s, doubling each time, at most ten minutes. A
/// read that timed out still cost the module its whole work, so asking again
/// at a steady pace would add to whatever made it slow.
pub fn retry_wait(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    (RETRY_AFTER * (1 << doublings)).min(RETRY_MAX)
}

/// Why a read from Prefrontal failed, in words for the person.
pub fn describe_core(error: &subc_client_rs::CallError, what: &str, retries: bool) -> String {
    match error {
        subc_client_rs::CallError::Module(refusal) => read_refusal(
            "prefrontal",
            what,
            &refusal.code,
            &refusal.message,
            retries,
            None,
        ),
        other => out_of_reach("prefrontal", other),
    }
}

pub const BUSY_WRITE: &str =
    "A service on this computer is starting or busy. Try again in a moment.";

#[cfg(test)]
mod write_refusal_tests;

#[cfg(test)]
mod read_refusal_tests;

#[cfg(test)]
mod fed_app_reads_tests;

#[cfg(test)]
mod round_send_tests;

#[cfg(test)]
mod review_vectors_tests;

const IS_BUSY: &str = " is starting or busy. Try again in a moment.";

/// [`BUSY_WRITE`] for a service of the paired computer `name`.
pub fn busy_on(name: &str) -> String {
    format!("A service on {name}{IS_BUSY}")
}

/// Whether a write's app-chosen reason describes a temporary refusal.
pub fn busy_write(reason: &str) -> bool {
    reason == BUSY_WRITE || reason.ends_with(IS_BUSY)
}

fn refusal_class(detail: Option<&serde_json::Value>) -> Option<&str> {
    detail?.get("class")?.as_str()
}

pub(crate) fn transient_refusal(detail: Option<&serde_json::Value>) -> bool {
    refusal_class(detail) == Some("transient")
}

pub fn refusal_words(detail: Option<&serde_json::Value>, fallback: &'static str) -> &'static str {
    if transient_refusal(detail) {
        BUSY_WRITE
    } else {
        fallback
    }
}

/// Whether a paired computer's refusal says that it holds its vault back from
/// this app (`code` `fed_not_exposed` and `detail.reason` `"vault_hold"`). A plain `fed_not_exposed` without that reason (an older
/// computer, or one that could not read the hold) is not known to be a hold.
pub fn vault_hold_refusal(code: &str, detail: Option<&serde_json::Value>) -> bool {
    code == "fed_not_exposed"
        && detail
            .and_then(|detail| detail.get("reason"))
            .and_then(serde_json::Value::as_str)
            == Some("vault_hold")
}

/// [`vault_hold_refusal`] on a failed call's error.
pub fn call_is_vault_hold(error: &subc_client_rs::CallError) -> bool {
    matches!(error, subc_client_rs::CallError::Module(refusal)
        if vault_hold_refusal(&refusal.code, refusal.detail.as_ref()))
}

fn log_write_refusal(module: &str, operation: &str, refusal: &subc_protocol::ErrorBody) {
    log_write_refusal_parts(
        module,
        operation,
        &refusal.code,
        &refusal.message,
        refusal.detail.as_ref(),
    );
}

fn log_write_refusal_parts(
    module: &str,
    operation: &str,
    code: &str,
    message: &str,
    detail: Option<&serde_json::Value>,
) {
    let class = refusal_class(detail);
    let part = |key| detail?.get(key)?.as_str();
    let runner_code = part("runnerCode");
    // The reasons for a provider refusing a reset used to be printed in the
    // pane. Keep those reasons with the refusal, not the provider's excerpt.
    let provider = if operation == Op::InsulaUseSavedReset.name() && code == "provider_refused" {
        format!(" result={:?} reason={:?}", part("result"), part("reason"))
    } else {
        String::new()
    };
    // Debug strings keep even a multiline module message on one log line.
    crate::log_line!(
        "{module} {operation} refused: code={code:?} class={class:?} runnerCode={runner_code:?} message={message:?}{provider}"
    );
}

fn describe_prefrontal_write(
    error: &subc_client_rs::CallError,
    operation: &str,
    fallback: &'static str,
) -> String {
    use subc_client_rs::CallError;
    match error {
        CallError::Module(refusal) => {
            log_write_refusal("prefrontal", operation, refusal);
            refusal_words(refusal.detail.as_ref(), fallback).into()
        }
        other => out_of_reach("prefrontal", other),
    }
}

/// What is said in place of something the computer that holds an Alfonso
/// doesn't share with this app yet, by that computer's name when known.
pub fn not_shared(computer: Option<&str>) -> String {
    let computer = computer.unwrap_or("The other computer");
    format!("{computer} doesn’t share this with this app yet.")
}

/// The words for a change on a paired computer that ran there, when only its
/// answer is missing here.
pub const PAIRED_ANSWER_GONE: &str =
    "The change ran on the other computer, but its answer is missing.";

mod damaged_read;
pub use damaged_read::DamagedRead;

/// Why the named module could not be asked, in words for the person, for a call the
/// module never answered, as when it is restarting: the client's own wording
/// of the failure goes to the log, not into a pane. The log line is written
/// when the module's failure changes, so a read retried through an outage is
/// logged once.
pub fn out_of_reach(module_id: &str, error: &subc_client_rs::CallError) -> String {
    use subc_client_rs::CallError;

    if let Some(refusal) = conn::ReadNotShared::from_call(error) {
        log_link_detail(module_id, error.to_string());
        return not_shared(refusal.computer.as_deref());
    }
    if let Some(too_old) = conn::TooOld::from_call(error) {
        log_link_detail(module_id, error.to_string());
        return too_old.words();
    }

    // `conn::paired_module` logs a local-only operation it rejects, once per
    // operation, so it is not logged again here.
    if !matches!(error, CallError::NotSent(source) if source.is::<conn::LocalOnly>()) {
        log_link_detail(module_id, error.to_string());
    }
    let who = crate::module_names::label(module_id);
    match error {
        // It runs, and refuses every call until its data is repaired or put
        // back: "right now" would promise that waiting helps.
        CallError::Module(refusal) if damaged_read::is_damaged(&refusal.code) => {
            damaged_read::fallback(who, None)
        }
        CallError::NotSent(source)
            if source
                .downcast_ref::<conn::PairedNotSent>()
                .is_some_and(|reason| reason.0 == conn::PairedFailure::Restoring) =>
        {
            "The other computer is being brought back from a backup.".into()
        }
        CallError::NotSent(source)
            if source
                .downcast_ref::<conn::PairedNotSent>()
                .is_some_and(|reason| reason.0 == conn::PairedFailure::TimedOut) =>
        {
            format!("{who} didn\u{2019}t answer in time.")
        }
        CallError::OutcomeUnknown(source)
            if source.downcast_ref::<conn::PairedFailure>()
                == Some(&conn::PairedFailure::AnswerGone) =>
        {
            PAIRED_ANSWER_GONE.into()
        }
        CallError::OutcomeUnknown(source)
            if source.downcast_ref::<conn::PairedFailure>()
                != Some(&conn::PairedFailure::CannotBeReached) =>
        {
            format!("{who} didn\u{2019}t answer in time.")
        }
        _ => match error.route_open_refusal() {
            Some(body) => route_refusal::words(who, body),
            // A module's own answer, and a paired computer's link, say
            // nothing about this computer's service restarting.
            None if matches!(error, CallError::Module(_)) || conn::through_paired(error) => {
                cannot_reach(who)
            }
            None => update_restart::instead_of(cannot_reach(who)),
        },
    }
}

/// Why a read or a watch of a chat's list failed, as the rules that follow the
/// chat ([`alfonso_chat::list::follow`]) tell failures apart. Beside it, the
/// sentence for the person where only this side can make it: those rules'
/// words ([`alfonso_chat::list::words`]) cover what Chat Views answered, not
/// why it couldn't be asked.
pub fn chat_list_failure(
    error: &subc_client_rs::CallError,
) -> (alfonso_chat::list::follow::Failure, Option<String>) {
    use alfonso_chat::list::follow::Failure;
    use subc_client_rs::CallError;

    const CHAT_VIEWS: &str = "occipital";
    match error {
        CallError::Module(refusal) => {
            // Whether a restart is part of an update is this app's to know.
            let restarting = matches!(refusal.code.as_str(), "module_reloading" | "module_warming");
            (
                Failure::Refused {
                    code: refusal.code.clone(),
                    message: refusal.message.clone(),
                    detail: refusal.detail.clone(),
                },
                restarting.then(|| not_running(crate::module_names::label(CHAT_VIEWS))),
            )
        }
        // The other computer's catalog doesn't name the operation, so nothing
        // was sent: its Chat Views is too old, exactly as when it refuses an
        // operation it doesn't know.
        error if conn::ReadNotShared::from_call(error).is_some() => (
            Failure::Refused {
                code: "unknown_operation".into(),
                message: error.to_string(),
                detail: None,
            },
            None,
        ),
        error => {
            let words = Some(out_of_reach(CHAT_VIEWS, error));
            if error.is_route_dead() {
                (Failure::RouteDead, words)
            } else {
                (Failure::Other(error.to_string()), words)
            }
        }
    }
}

pub const APP_NOT_LET_IN: &str = "didn’t let this app in.";

pub mod update_restart;

fn cannot_reach(who: &str) -> String {
    format!("{who} can’t be reached right now.")
}

/// What is said of a module, called `who` in front of the person, that isn't
/// running while CortexKit's service is.
pub fn stopped(who: &str) -> String {
    format!("{who} isn’t running right now.")
}

fn not_running(who: &str) -> String {
    update_restart::instead_of(stopped(who))
}

pub use alfonso_chat::refusal::not_offered;

/// Words for an answered read. Only promise another attempt if the caller
/// will make one without a press.
pub fn read_refusal(
    module_id: &str,
    what: &str,
    code: &str,
    message: &str,
    retries: bool,
    gone: Option<&str>,
) -> String {
    log_link_detail(
        &format!("{module_id}: read {what}"),
        format!("refused: code={code:?} message={message:?}"),
    );
    let who = crate::module_names::label(module_id);
    alfonso_chat::refusal::read_refusal(
        module_id,
        who,
        alfonso_chat::refusal::ReadSubject::Named(what),
        code,
        retries,
        gone,
        sentences::Language::English,
    )
    .unwrap_or_else(|| not_running(who))
}

fn log_link_detail(who: &str, detail: String) {
    if alfonso_chat::log::is_news(who, &detail) {
        crate::log_line!("{who}: {detail}");
    }
}

/// A lost route needs a new subscription, not a warning before we try to open it.
pub fn watch_route_dead(who: &str, error: &subc_client_rs::CallError) -> bool {
    if error.is_route_dead() {
        log_link_detail(who, error.to_string());
        true
    } else {
        false
    }
}

/// Sends a call, and normally sends it again while Prefrontal says that its
/// store is busy or the Fonso is frozen for a move.
///
/// Prefrontal answers `store_busy` when its store was briefly saturated and it
/// can prove the request wrote nothing, so the same request is safe to send
/// again after the `retry_after_ms` it names. Every attempt shares the call's
/// own deadline, counted from the first send, so a store that stays busy still
/// fails within the time the caller allowed. A freeze also promises that no
/// change was made. A refused write is never sent to another computer.
pub async fn call(
    consumer: &SubcConsumer,
    target: RouteTarget,
    identity: BindIdentity,
    body: Vec<u8>,
    options: CallOptions,
) -> Result<Vec<u8>, subc_client_rs::CallError> {
    call_with_reply(consumer, target, identity, body, options)
        .await
        .map(CallReply::into_body)
}

/// A unary call that keeps the response's binary flag.
async fn call_with_reply(
    consumer: &SubcConsumer,
    target: RouteTarget,
    identity: BindIdentity,
    body: Vec<u8>,
    options: CallOptions,
) -> Result<CallReply, subc_client_rs::CallError> {
    call_using(
        target,
        &body,
        options,
        |target, options| {
            let sent =
                consumer.call_with_reply(target.clone(), identity.clone(), body.clone(), options);
            copy_refused::seen_reply(consumer, target, sent)
        },
        opening_dropped,
    )
    .await
}

/// Whether this call only waited for a route that another call was opening,
/// and that one was given up, as a read is when the person looks at something
/// else. Nothing of this call was sent, and nothing is wrong with the module.
fn opening_dropped(error: &subc_client_rs::CallError) -> bool {
    error.not_sent_cause() == Some(subc_client_rs::NotSentCause::RouteOpenAbandoned)
        && error.never_forwarded() == Some(true)
}

/// How often one call opens the route again after [`opening_dropped`].
const REOPENINGS: usize = 3;

async fn call_using<T, S>(
    target: RouteTarget,
    body: &[u8],
    options: CallOptions,
    mut send: impl FnMut(RouteTarget, CallOptions) -> S,
    dropped: impl Fn(&subc_client_rs::CallError) -> bool,
) -> Result<T, subc_client_rs::CallError>
where
    S: Future<Output = Result<T, subc_client_rs::CallError>>,
{
    let started = tokio::time::Instant::now();
    let mut reopened = 0;
    loop {
        let left = options.timeout.saturating_sub(started.elapsed());
        let attempt = CallOptions {
            timeout: left,
            ..options.clone()
        };
        let sent = send(target.clone(), attempt);
        tokio::pin!(sent);
        // A request still unanswered after [`SLOW`] is named in the log once,
        // so a stall shows which call it began with.
        let result = match tokio::time::timeout(SLOW, &mut sent).await {
            Ok(result) => result,
            Err(_) => {
                log_line!(
                    "{}: {} still waiting after {} s",
                    target_name(&target),
                    method_of(body),
                    SLOW.as_secs()
                );
                sent.await
            }
        };
        if reopened < REOPENINGS
            && started.elapsed() < options.timeout
            && result.as_ref().is_err_and(&dropped)
        {
            reopened += 1;
            continue;
        }
        match result
            .as_ref()
            .err()
            .and_then(|error| busy_wait_for_error(target_module(&target), error))
        {
            Some(wait)
                if wait < options.timeout.saturating_sub(started.elapsed())
                    && retries_busy(body) =>
            {
                tokio::time::sleep(wait).await;
                if started.elapsed() >= options.timeout {
                    return result;
                }
            }
            _ => return result,
        }
    }
}

fn retries_busy(body: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Method<'a> {
        method: &'a str,
    }
    // A receipt check gets one lookup per press (or lost answer). Read just
    // the method: the parameters may include the original private prompt.
    !serde_json::from_slice::<Method<'_>>(body)
        .is_ok_and(|request| request.method == Op::CorePersonaRequestStatus.name())
}

/// Prefrontal's module id.
pub const PREFRONTAL: &str = "prefrontal";
/// Its id before it was renamed, which older records still name.
const PREFRONTAL_OLD: &str = "prefrontal-core";

/// Whether `sender`, a module id as a notice or message names its sender,
/// is prefrontal.
pub fn is_prefrontal(sender: &str) -> bool {
    sender == PREFRONTAL || sender == PREFRONTAL_OLD
}

/// The capability routing declares. The app finds routing by it rather than
/// by module id, so renaming the module (it was `prefrontal-routing` before
/// it became `striatum`) changes nothing here.
pub const ROUTING_CAPABILITY: &str = "routing/v1";

/// The one running module that provides routing in `catalog`, with the
/// same checks as [`provider_of`].
fn routing_provider(
    catalog: &subc_client_rs::CatalogList,
) -> Result<String, subc_client_rs::CallError> {
    provider_of(catalog, ROUTING_CAPABILITY)
}

/// The one running module in `catalog` that provides `capability`. Older
/// daemons omit lifecycle state and only list running modules. Only a module
/// the daemon launched itself counts (`nonce_verified`): another process of
/// the same user can register under any free id and claim any capability,
/// and must never receive the app's calls. None, or more than one, is refused
/// rather than guessed.
fn provider_of(
    catalog: &subc_client_rs::CatalogList,
    capability: &str,
) -> Result<String, subc_client_rs::CallError> {
    let claimants: Vec<String> = catalog
        .modules
        .iter()
        .filter(|module| module.is_running())
        .filter(|module| {
            module.nonce_verified
                && module.capabilities.as_ref().is_some_and(|capabilities| {
                    capabilities.provides.iter().any(|c| c == capability)
                })
        })
        .map(|module| module.module_id.clone())
        .collect();
    match claimants.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(subc_client_rs::CallError::CapabilityUnprovided {
            capability: capability.into(),
        }),
        _ => Err(subc_client_rs::CallError::CapabilityAmbiguous {
            capability: capability.into(),
            claimants,
        }),
    }
}

/// Sends `op` to the module that provides routing ([`routing_provider`]),
/// looked up afresh for each call. While no module provides it, or the one
/// that does is still starting or can't be reached, as across a restart, the
/// lookup and call are tried again after a growing pause, until the call's
/// deadline. Every other answer, a module's own refusal included, is final.
pub async fn call_routing(
    consumer: &SubcConsumer,
    op: Op,
    params: &impl Serialize,
    options: CallOptions,
) -> Result<Vec<u8>, subc_client_rs::CallError> {
    call_routing_with_module(consumer, op, params, options)
        .await
        .map(|(_, body)| body)
}

/// [`call_routing`], also naming the module that answered. The provider is
/// looked up afresh on every attempt, so it can differ from the one the
/// caller saw when it decided to ask; a caller that must only accept a reply
/// from that module compares the two.
pub async fn call_routing_with_module(
    consumer: &SubcConsumer,
    op: Op,
    params: &impl Serialize,
    options: CallOptions,
) -> Result<(String, Vec<u8>), subc_client_rs::CallError> {
    let started = tokio::time::Instant::now();
    let mut pause = Duration::from_millis(250);
    loop {
        let result = match consumer
            .catalog_list()
            .await
            .and_then(|c| routing_provider(&c))
        {
            Ok(module) => {
                let (_, identity, body) = request(op, params);
                let target = RouteTarget::ManagementSurface {
                    module_id: module.clone(),
                };
                let left = options.timeout.saturating_sub(started.elapsed());
                call(consumer, target, identity, body, one_open(&options, left))
                    .await
                    .map(|reply| (module, reply))
            }
            Err(error) => Err(error),
        };
        if !waits_for_routing(&result) || started.elapsed() + pause >= options.timeout {
            return result;
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(2));
    }
}

/// Whether a routing call is worth trying again shortly: no module provides
/// routing yet, or the daemon refused to open a route to the one that does
/// because it isn't there, can't be reached or is still starting.
fn waits_for_routing<T>(result: &Result<T, subc_client_rs::CallError>) -> bool {
    match result {
        Err(subc_client_rs::CallError::CapabilityUnprovided { .. }) => true,
        Err(error) => matches!(
            error
                .route_open_refusal()
                .map(|refusal| refusal.code.as_str()),
            Some("unknown_module" | "target_unavailable" | "module_warming")
        ),
        Ok(_) => false,
    }
}

/// `options` with `left` to answer in and exactly one route open. The client
/// retries a refused open with its backoff until the route deadline, and
/// attempts no open at all with a zero deadline, so one attempt is a short
/// deadline with a first retry pause longer than it. A refused open then
/// waits out that deadline (at most 5 s) before the call moves on.
fn one_open(options: &CallOptions, left: Duration) -> CallOptions {
    let route_retry_deadline = left.min(Duration::from_secs(5));
    let once = route_retry_deadline + Duration::from_secs(1);
    CallOptions {
        timeout: left,
        route_retry_deadline,
        route_retry: subc_client_rs::RetryBackoff {
            base: once,
            cap: once,
            max_attempts: 1,
        },
        ..options.clone()
    }
}

/// How long a request waits before the log names it as still waiting.
const SLOW: Duration = Duration::from_secs(10);

/// The module a request is routed to.
fn target_module(target: &RouteTarget) -> &str {
    match target {
        RouteTarget::ToolProvider { module_id }
        | RouteTarget::ManagementSurface { module_id }
        | RouteTarget::InternalService { module_id, .. } => module_id,
    }
}

/// Who a request goes to, for the log.
fn target_name(target: &RouteTarget) -> String {
    format!("{target:?}")
}

/// The method or tool a request body names, for the log.
fn method_of(body: &[u8]) -> String {
    let body: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    body.get("method")
        .or_else(|| body.get("name"))
        .or_else(|| body.get("op"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("a request")
        .to_string()
}

/// How long to wait after a Prefrontal refusal that proves a call wrote
/// nothing: a busy store, a catalog that hasn't been read since start, or a
/// Fonso frozen for a move.
///
/// Sending the same request again is safe only because the refusal promises
/// that the request wrote nothing. Prefrontal makes that promise
/// (`fixtures/desktop-operator-v1`); no other module is known to answer with
/// this code. Should one start to without the promise, its refusal comes back
/// to the caller as it came, so a write the person authorized once never goes
/// over the wire twice by itself. A module is added here when its samples pin
/// the same promise.
pub fn busy_wait(
    module: &str,
    result: &Result<Vec<u8>, subc_client_rs::CallError>,
) -> Option<Duration> {
    busy_wait_for_error(module, result.as_ref().err()?)
}

fn busy_wait_for_error(module: &str, error: &subc_client_rs::CallError) -> Option<Duration> {
    if !is_prefrontal(module) {
        return None;
    }
    let subc_client_rs::CallError::Module(refusal) = error else {
        return None;
    };
    let named = refusal
        .detail
        .as_ref()
        .and_then(|detail| detail.get("retry_after_ms"))
        .and_then(serde_json::Value::as_u64)
        .map(Duration::from_millis);
    match refusal.code.as_str() {
        "store_busy" => named,
        "catalog_read_pending" => Some(named.unwrap_or(Duration::from_secs(1))),
        _ => change_move::retry_wait(error),
    }
}

/// Options for one call: a deadline long enough for a large page.
pub fn call_options() -> CallOptions {
    CallOptions {
        timeout: Duration::from_secs(20),
        ..Default::default()
    }
}

/// Also used by the last request to reopen the app, after its windows close.
const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(300);

/// For a read that has the module gather much, such as a whole list or an
/// Alfonso's board or work, which a busy module can take longer to answer.
/// Giving up sooner would not stop the module's work, and the read sent again
/// after it would add to it.
pub fn full_read_options() -> CallOptions {
    CallOptions {
        timeout: Duration::from_secs(60),
        ..Default::default()
    }
}

/// How a watch ended once its events stopped coming: `Ok` when the module
/// ended it cleanly, or the error that ended it, such as the module's
/// refusal, a route closing or the connection dropping. Subscribing succeeds
/// before the module has looked at the request, so a module that refuses a
/// watch does so here, never from `subscribe`; a watch loop that skips this
/// takes every refusal for a clean end.
pub async fn ended(
    watch: &mut subc_client_rs::Subscription,
) -> Result<(), subc_client_rs::CallError> {
    // The rich end preserves a router rejection separately from a module refusal.
    // Use the client's existing translation for every other terminal outcome.
    if let subc_client_rs::SubscriptionEnd::RouteDead(body) = watch.ended().await {
        Err(subc_client_rs::CallError::RouteDead(Box::new(body)))
    } else {
        watch.closed().await
    }
}

/// How long a watch that ended cleanly waits before it opens again, so one
/// that ends at once cannot spin.
pub const REOPEN_AFTER: Duration = Duration::from_secs(1);

/// Full list updates share one queue so a watch and an explicit read cannot
/// overtake one another on their way to the window.
pub enum SnapshotEvent<T, E = String> {
    Read(SnapshotResult<T, E>),
    Notice(T, Vec<String>),
    Versioned(Op, T, Vec<String>, String),
    Hint(Op, String),
    HintRead(Op, String, SnapshotResult<T, E>),
    WatchDown(Op, Option<String>),
    WatchStopped(Op),
    /// The module answered that it doesn't offer this watch at all, so the
    /// caller must stop trying it on this link rather than reopen it.
    WatchNotOffered(Op),
    Down(Option<String>),
    Stopped,
}

type SnapshotResult<T, E = String> = Result<(T, Vec<String>), E>;

impl<T, E> SnapshotEvent<T, E> {
    pub fn source(&self) -> Option<Op> {
        match self {
            Self::Versioned(op, ..)
            | Self::Hint(op, ..)
            | Self::HintRead(op, ..)
            | Self::WatchDown(op, ..)
            | Self::WatchStopped(op)
            | Self::WatchNotOffered(op) => Some(*op),
            _ => None,
        }
    }
}

/// Twice the slowest visible-pane redraw interval (approvals), so scheduler
/// jitter at that interval cannot close a watch whose pane is still showing.
const LIST_UNWANTED_AFTER: Duration = Duration::from_secs(device_approvals::REREAD.as_secs() * 2);

/// One app-wide list watch, kept alive by visible panes. The queue outlives
/// individual subscriptions so explicit reads use the same arrival order.
pub struct SnapshotWatch<T, E = String> {
    updates: Option<tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T, E>>>,
    wanted: std::sync::Arc<std::sync::atomic::AtomicI64>,
    running: bool,
    live: bool,
    applied_digest: Option<String>,
    hint_reading: bool,
}

impl<T, E> Default for SnapshotWatch<T, E> {
    fn default() -> Self {
        Self {
            updates: None,
            wanted: Default::default(),
            running: false,
            live: false,
            applied_digest: None,
            hint_reading: false,
        }
    }
}

impl<T, E> SnapshotWatch<T, E> {
    /// Notes demand without changing observed UI state on every draw.
    pub fn want(&self) {
        renew_snapshot(&self.wanted);
    }

    /// Checked without updating the observed state on every draw.
    pub fn needs_receiver(&self) -> bool {
        self.updates.is_none()
    }

    /// Creates the single receiver, once for the lifetime of the list.
    pub fn receiver(
        &mut self,
    ) -> Option<tokio::sync::mpsc::UnboundedReceiver<SnapshotEvent<T, E>>> {
        if self.updates.is_some() {
            return None;
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.updates = Some(tx);
        Some(rx)
    }

    pub fn sender(&self) -> tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T, E>> {
        self.updates
            .as_ref()
            .expect("list receiver installed")
            .clone()
    }

    /// Related lists can share the queue used by their combined explicit read.
    pub fn share_sender(
        &mut self,
        sender: tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T, E>>,
    ) {
        assert!(self.updates.is_none());
        self.updates = Some(sender);
    }

    pub fn needs_start(&self) -> bool {
        !self.running
    }

    /// Claims the only subscription driver, including its reconnect pauses.
    pub fn start(&mut self) -> Option<std::sync::Arc<std::sync::atomic::AtomicI64>> {
        if self.running {
            return None;
        }
        self.running = true;
        Some(self.wanted.clone())
    }

    pub fn live(&self) -> bool {
        self.live
    }

    /// Coalesces hints until the read they requested has reached the queue.
    pub fn read_hint(&mut self, digest: &str) -> bool {
        if self.has_digest(digest) || self.hint_reading {
            return false;
        }
        self.hint_reading = true;
        true
    }

    pub fn has_digest(&self, digest: &str) -> bool {
        self.applied_digest.as_deref() == Some(digest)
    }

    /// Lifecycle updates never replace the last good list.
    pub fn status(&mut self, event: &SnapshotEvent<T, E>) {
        match event {
            SnapshotEvent::Notice(..) => self.live = true,
            SnapshotEvent::Versioned(_, _, _, digest) => {
                self.live = true;
                self.applied_digest = Some(digest.clone());
            }
            SnapshotEvent::Hint(..) => self.live = true,
            SnapshotEvent::HintRead(_, digest, result) => {
                self.hint_reading = false;
                if result.is_ok() {
                    self.applied_digest = Some(digest.clone());
                } else {
                    // A failed hint read must leave timed reads available.
                    self.live = false;
                }
            }
            SnapshotEvent::Down(_) | SnapshotEvent::WatchDown(..) => self.live = false,
            SnapshotEvent::Stopped
            | SnapshotEvent::WatchStopped(_)
            | SnapshotEvent::WatchNotOffered(_) => {
                self.live = false;
                self.running = false;
            }
            SnapshotEvent::Read(_) => {}
        }
    }
}

/// Renews the watch's demand without access to the list store. Holders that
/// do not redraw an idle pane can renew the token returned by `start`.
pub fn renew_snapshot(wanted: &std::sync::atomic::AtomicI64) {
    wanted.store(snapshot_now_ms(), std::sync::atomic::Ordering::Relaxed);
}

fn snapshot_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

pub(super) fn snapshot_wanted(wanted: &std::sync::atomic::AtomicI64) -> bool {
    snapshot_wanted_at(
        wanted.load(std::sync::atomic::Ordering::Relaxed),
        snapshot_now_ms(),
    )
}

fn snapshot_wanted_at(last_wanted: i64, now: i64) -> bool {
    now - last_wanted <= LIST_UNWANTED_AFTER.as_millis() as i64
}

/// Takes the terminal result even when subscribing itself succeeded. The
/// future argument lets tests supply the refusal delivered at stream end.
pub(super) async fn snapshot_end(
    end: impl std::future::Future<Output = Result<(), subc_client_rs::CallError>>,
    who: &str,
    describe: impl FnOnce(&subc_client_rs::CallError) -> String,
) -> Result<(), WatchFailure> {
    end.await
        .map_err(|error| WatchFailure::of(who, &error, describe))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum WatchFailure {
    RouteDead,
    Failed(String),
}

impl WatchFailure {
    pub(super) fn of(
        who: &str,
        error: &subc_client_rs::CallError,
        describe: impl FnOnce(&subc_client_rs::CallError) -> String,
    ) -> Self {
        if watch_route_dead(who, error) {
            Self::RouteDead
        } else {
            Self::Failed(describe(error))
        }
    }
}

/// Clean ends reopen gently; refusals and lost routes back off increasingly.
#[derive(Default)]
pub(super) struct SnapshotRetry {
    pub(super) failures: u32,
}

impl SnapshotRetry {
    pub(super) fn after(&mut self, result: &Result<(), WatchFailure>) -> Duration {
        if result.is_err() {
            self.failures = self.failures.saturating_add(1);
            retry_wait(self.failures)
        } else {
            self.failures = 0;
            REOPEN_AFTER
        }
    }
}

/// Follows full snapshots with the same subscription and idle-close pattern
/// as the devices inventory. Both list watches use their read's decoder.
async fn watch_snapshots<T>(
    consumer: std::sync::Arc<SubcConsumer>,
    op: Op,
    wanted: std::sync::Arc<std::sync::atomic::AtomicI64>,
    tx: tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T>>,
    decode: fn(&[u8]) -> SnapshotResult<T>,
    describe: fn(&subc_client_rs::CallError) -> String,
) {
    watch_snapshot_params(
        consumer,
        op,
        serde_json::json!({}),
        wanted,
        tx,
        decode,
        describe,
    )
    .await;
}

#[derive(serde::Deserialize)]
#[serde(tag = "frame", rename_all = "lowercase")]
enum ReadFrame {
    Snapshot {
        digest: String,
        body: serde_json::Value,
    },
    Hint {
        digest: String,
    },
}

/// One notice of Prefrontal's app read watches (`work.graph_watch` and the
/// list watches), with a snapshot's body read by the matching read's
/// decoder. Prefrontal sends the frame bare, as its other watch notices are,
/// so a notice wrapped in `{"result": …}` is refused rather than guessed at.
pub fn read_snapshot<T>(
    op: Op,
    bytes: &[u8],
    decode: fn(&[u8]) -> SnapshotResult<T>,
) -> Result<SnapshotEvent<T>, String> {
    read_snapshot_with(bytes, op, decode)
}

fn read_snapshot_with<T, E>(
    bytes: &[u8],
    op: Op,
    decode: fn(&[u8]) -> SnapshotResult<T>,
) -> Result<SnapshotEvent<T, E>, String> {
    let frame = serde_json::from_slice::<ReadFrame>(bytes)
        .map_err(|error| format!("an unreadable update: {error}"))?;
    match frame {
        ReadFrame::Snapshot { digest, body } => {
            // Read decoders accept the management success envelope, whereas
            // a snapshot embeds the bare answer inside its frame.
            let (value, unreadable) = decode(
                &serde_json::to_vec(&serde_json::json!({ "result": body }))
                    .map_err(|e| e.to_string())?,
            )?;
            Ok(SnapshotEvent::Versioned(op, value, unreadable, digest))
        }
        ReadFrame::Hint { digest } => Ok(SnapshotEvent::Hint(op, digest)),
    }
}

/// Uses the same retry, queue and idle-close driver for bare and framed lists.
pub async fn watch_snapshot_params<T>(
    consumer: std::sync::Arc<SubcConsumer>,
    op: Op,
    params: serde_json::Value,
    wanted: std::sync::Arc<std::sync::atomic::AtomicI64>,
    tx: tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T>>,
    decode: fn(&[u8]) -> SnapshotResult<T>,
    describe: fn(&subc_client_rs::CallError) -> String,
) {
    let mut retry = SnapshotRetry::default();
    let framed = matches!(
        op,
        Op::CoreWorkGraphWatch
            | Op::CoreArtifactListForUserWatch
            | Op::CoreReviewListForUserWatch
            | Op::CorePersonaListWatch
    );
    while snapshot_wanted(&wanted) && !tx.is_closed() {
        let options = subc_client_rs::SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let (target, identity, body) = request(op, &params);
        let opened = consumer.subscribe(target.clone(), identity, body, options);
        let result = match copy_refused::seen(&consumer, target, opened).await {
            Err(error) => Err(WatchFailure::of(op.module(), &error, describe)),
            Ok(mut watch) => loop {
                if !snapshot_wanted(&wanted) || tx.is_closed() {
                    break Ok(());
                }
                match tokio::time::timeout(Duration::from_secs(5), watch.events().recv()).await {
                    Err(_) => continue,
                    Ok(None) => break snapshot_end(ended(&mut watch), op.module(), describe).await,
                    Ok(Some(bytes)) => match if framed {
                        read_snapshot(op, &bytes, decode)
                    } else {
                        decode(&bytes)
                            .map(|(list, unreadable)| SnapshotEvent::Notice(list, unreadable))
                    } {
                        Ok(event) => {
                            retry.failures = 0;
                            if tx.send(event).is_err() {
                                return;
                            }
                        }
                        Err(reason) => break Err(WatchFailure::Failed(reason)),
                    },
                }
            },
        };
        let wait = retry.after(&result);
        if !send_snapshot_end(op, framed, result, &tx) {
            return;
        }
        // Check visibility even during a long refusal backoff, so a hidden
        // list releases its driver without waiting for the next attempt.
        let until = tokio::time::Instant::now() + wait;
        while snapshot_wanted(&wanted) && !tx.is_closed() {
            let left = until.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break;
            }
            tokio::time::sleep(left.min(Duration::from_secs(5))).await;
        }
    }
    let _ = tx.send(if framed {
        SnapshotEvent::WatchStopped(op)
    } else {
        SnapshotEvent::Stopped
    });
}

fn send_snapshot_end<T, E>(
    op: Op,
    framed: bool,
    result: Result<(), WatchFailure>,
    tx: &tokio::sync::mpsc::UnboundedSender<SnapshotEvent<T, E>>,
) -> bool {
    let reason = match result {
        Ok(()) => None,
        Err(WatchFailure::RouteDead) => return !tx.is_closed(),
        Err(WatchFailure::Failed(reason)) => Some(reason),
    };
    tx.send(if framed {
        SnapshotEvent::WatchDown(op, reason)
    } else {
        SnapshotEvent::Down(reason)
    })
    .is_ok()
}

/// Milliseconds since the epoch, and an id naming one attempt at an action
/// that changes something, so Prefrontal applies it once; the app never retries
/// one. Prefrontal refuses an id it has seen with another request, so a count
/// keeps two attempts in one millisecond apart.
pub fn attempt() -> (i64, String) {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    (
        now as i64,
        format!("desktop-{}-{now}-{n}", std::process::id()),
    )
}

/// How long the app waits before trying to reach Subconscious again after
/// `failures` tries in a row found no link: 1, 2 and 3 seconds, then every 5.
/// After a computer starts, the app can open before Subconscious does, and
/// it must connect soon after Subconscious starts without anyone reopening
/// it. A try only reads a file and opens a local socket, so trying often
/// costs nothing.
pub fn connect_again_after(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        _ => 5,
    })
}

/// The state of the link to the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    /// The daemon answered and listed its modules; `ready` of them accept
    /// routes now.
    Connected {
        modules: usize,
        ready: usize,
    },
    /// No link, and why, in words for the person.
    Unavailable(String),
    /// Subconscious answered but doesn't recognise this copy of Alfonso, so
    /// the connection wasn't kept and nothing can be reached through it. The
    /// state says which page stands in place of the whole window. The service
    /// runs, so nothing may offer to start it.
    Recovery(recognition::Recovery),
}

impl Link {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    /// Why nothing can be reached through Subconscious, in words for the
    /// person. `None` once connected, and before the first try has answered.
    pub fn no_link_reason(&self) -> Option<&str> {
        match self {
            Self::Unavailable(reason) => Some(reason),
            Self::Recovery(_) => Some(reconnect::NO_LINK),
            Self::Connecting | Self::Connected { .. } => None,
        }
    }
}

/// Connects to this computer's daemon, as the release build must: the
/// connection reads no environment variable. It looks for the daemon's
/// connection file only in this user's places for it, uses the first that
/// exists and belongs to this user, and connects only to the local socket that
/// file names. On Windows that place is under the profile folder the registry
/// records for the user (`AppData\Local\cortexkit\run`), which daemon 0.39.3
/// and later write; against an older daemon the app finds no daemon.
pub async fn connect_daemon() -> Result<SubcConsumer, subc_client_rs::ConsumerError> {
    SubcConsumer::connect_operator_app(ConsumerOptions::default()).await
}

/// Whether connecting failed because nothing was found to connect to:
/// discovery found no connection file, or something it needed, such as the
/// file or the socket a stale file names, does not exist (a `NotFound`
/// anywhere among the error's causes).
pub fn no_daemon(error: &subc_client_rs::ConsumerError) -> bool {
    if matches!(error, subc_client_rs::ConsumerError::Discovery { .. }) {
        return true;
    }
    let mut next: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(cause) = next {
        if cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
        {
            return true;
        }
        next = cause.source();
    }
    false
}

#[cfg(test)]
mod app_read_watch_tests {
    use super::*;
    use serde_json::{Value, json};

    const OPS: [Op; 3] = [
        Op::CoreWorkGraphWatch,
        Op::CoreArtifactListForUserWatch,
        Op::CoreReviewListForUserWatch,
    ];

    fn sample(op: Op, hint: bool) -> Value {
        let bytes = match (op, hint) {
            (Op::CoreWorkGraphWatch, false) => {
                fixture!("app-read-watch-v1/work.graph_watch-snapshot.json")
            }
            (Op::CoreWorkGraphWatch, true) => {
                fixture!("app-read-watch-v1/work.graph_watch-hint.json")
            }
            (Op::CoreArtifactListForUserWatch, false) => {
                fixture!("app-read-watch-v1/artifact.list_for_user_watch-snapshot.json")
            }
            (Op::CoreArtifactListForUserWatch, true) => {
                fixture!("app-read-watch-v1/artifact.list_for_user_watch-hint.json")
            }
            (Op::CoreReviewListForUserWatch, false) => {
                fixture!("app-read-watch-v1/review.list_for_user_watch-snapshot.json")
            }
            (Op::CoreReviewListForUserWatch, true) => {
                fixture!("app-read-watch-v1/review.list_for_user_watch-hint.json")
            }
            _ => unreachable!(),
        };
        serde_json::from_str(bytes).unwrap()
    }

    fn scope() -> artifacts::Scope {
        artifacts::Scope {
            workspace: Some("watch-workspace".into()),
            project: Some("watch-project".into()),
            agent: Some("agent_aaaaaaaa".into()),
        }
    }

    enum Harness {
        Graph(Box<graph::Runs>, SnapshotWatch<graph::Graph>),
        Lists(Box<artifacts::Artifacts>, Op),
    }

    impl Harness {
        fn new(op: Op) -> Self {
            if op == Op::CoreWorkGraphWatch {
                Self::Graph(
                    Box::new(graph::Runs::showing("ct_watch")),
                    SnapshotWatch::default(),
                )
            } else {
                Self::Lists(Box::default(), op)
            }
        }

        fn push(&mut self, frame: &Value) -> bool {
            let bytes = serde_json::to_vec(frame).unwrap();
            match self {
                Self::Graph(runs, watch) => {
                    let event =
                        read_snapshot(Op::CoreWorkGraphWatch, &bytes, graph::decode_graph).unwrap();
                    watch.status(&event);
                    let read = match &event {
                        SnapshotEvent::Hint(_, digest) => watch.read_hint(digest),
                        _ => false,
                    };
                    runs.apply_event("ct_watch", event);
                    read
                }
                Self::Lists(state, op) => {
                    let decoder = if *op == Op::CoreArtifactListForUserWatch {
                        artifacts::decode_artifact_list
                    } else {
                        artifacts::decode_review_list
                    };
                    let event = read_snapshot(*op, &bytes, decoder).unwrap();
                    matches!(
                        state.apply_event(&scope().key(), event, &[]),
                        (Some(artifacts::ListAction::Hint(_, _)), false)
                    )
                }
            }
        }

        fn land_hint(&mut self, digest: &str, read: &Value) {
            let bytes = serde_json::to_vec(&json!({"result": read})).unwrap();
            match self {
                Self::Graph(runs, watch) => {
                    let event = SnapshotEvent::HintRead(
                        Op::CoreWorkGraphWatch,
                        digest.into(),
                        graph::decode_graph(&bytes),
                    );
                    watch.status(&event);
                    runs.apply_event("ct_watch", event);
                }
                Self::Lists(state, op) => {
                    let result = if *op == Op::CoreArtifactListForUserWatch {
                        artifacts::decode_artifact_list(&bytes)
                    } else {
                        artifacts::decode_review_list(&bytes)
                    };
                    state.apply_event(
                        &scope().key(),
                        SnapshotEvent::HintRead(*op, digest.into(), result),
                        &[],
                    );
                }
            }
        }

        fn assert_answer(&self, read: &Value) {
            match self {
                Self::Graph(runs, _) => {
                    let held = runs
                        .read
                        .as_ref()
                        .expect("snapshot applied")
                        .as_ref()
                        .unwrap();
                    assert_eq!(held.version, read["version"]);
                    assert_eq!(held.nodes[0].ended, read["nodes"][0]["endedAtMs"].as_i64());
                }
                Self::Lists(state, op) => {
                    let held = &state.by_agent[&scope().key()];
                    let item = if *op == Op::CoreArtifactListForUserWatch {
                        &read["items"][0]
                    } else {
                        &read["reviews"][0]
                    };
                    assert_eq!(held.rows.len(), 1, "snapshot applied");
                    assert_eq!(held.rows[0].title, item["title"]);
                }
            }
        }
    }

    #[test]
    fn app_read_watch_snapshot_body_applied() {
        for op in OPS {
            let fixture = sample(op, false);
            let mut harness = Harness::new(op);
            for (notice, read) in [("snapshot", "read"), ("changed", "changedRead")] {
                assert!(!harness.push(&fixture[notice]));
                harness.assert_answer(&fixture[read]);
            }
            // Prefrontal sends the frame bare; a wrapped one is not its form.
            let wrapped = serde_json::to_vec(&json!({"result": fixture["snapshot"]})).unwrap();
            assert!(
                read_snapshot(op, &wrapped, |_| Ok(((), Vec::new()))).is_err(),
                "{op:?}: a wrapped notice must be refused"
            );
        }
    }

    #[test]
    fn app_read_watch_hint_triggers_read() {
        for op in OPS {
            let fixture = sample(op, true);
            let mut harness = Harness::new(op);
            assert!(
                harness.push(&fixture["hint"]),
                "first hint must ask for a read: {op:?}"
            );
            assert!(
                !harness.push(&fixture["changedHint"]),
                "hints coalesce during the read"
            );
            harness.land_hint(
                fixture["hint"]["digest"].as_str().unwrap(),
                &sample(op, false)["read"],
            );
            assert!(
                harness.push(&fixture["changedHint"]),
                "a later hint starts another read"
            );
        }
    }

    #[test]
    fn app_read_watch_same_digest_hint_skipped() {
        for op in OPS {
            let snapshot = sample(op, false);
            let mut harness = Harness::new(op);
            harness.push(&snapshot["snapshot"]);
            let mut hint = sample(op, true)["hint"].clone();
            hint["digest"] = snapshot["snapshot"]["digest"].clone();
            assert!(
                !harness.push(&hint),
                "the applied digest needs no read: {op:?}"
            );
            harness.assert_answer(&snapshot["read"]);
        }
    }

    #[test]
    fn app_read_watch_requests_mirror_read_params_and_sample_scope() {
        for op in OPS {
            for hint in [false, true] {
                let fixture = sample(op, hint);
                let mut expected = fixture["request"].clone();
                let (params, read_op) = match op {
                    Op::CoreWorkGraphWatch => (graph::watch_params("ct_watch"), Op::CoreWorkGraph),
                    Op::CoreArtifactListForUserWatch => {
                        (scope().params(None), Op::CoreArtifactListForUser)
                    }
                    _ => (scope().params(None), Op::CoreReviewListForUser),
                };
                // Tagged examples use the server's default page size. The
                // desktop explicitly requests the same 50-row page as its read.
                if op != Op::CoreWorkGraphWatch {
                    expected["params"]["limit"] = json!(50);
                }
                let (target, _, body) = request(op, &params);
                assert!(
                    matches!(target, RouteTarget::ManagementSurface { module_id } if is_prefrontal(&module_id))
                );
                assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
                let (_, _, read_body) = request(read_op, &params);
                assert_eq!(
                    serde_json::from_slice::<Value>(&read_body).unwrap()["params"],
                    expected["params"]
                );
                assert!(params.get("cursor").is_none());
            }
        }
        assert_eq!(scope().params(Some("older"))["cursor"], "older");
    }

    #[test]
    fn app_read_watch_fixture_bytes_match_tagged_checksums() {
        use sha2::{Digest as _, Sha256};
        let manifest = fixture!("app-read-watch-v1/SHA256SUMS");
        assert_eq!(
            format!("{:x}", Sha256::digest(manifest.as_bytes())),
            "c2a5536030310acbb20021967639828a68aa81931953b80fa73ed0c01842321f"
        );
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(fixture!("app-read-watch-v1/README.md").as_bytes())
            ),
            "043206a86131911cb01c07ccaf86e4d76911226e3f6a8bd3ce83ec6591fccc4f"
        );
        for line in manifest.lines() {
            let (expected, name) = line.split_once("  ").unwrap();
            let bytes = std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../fixtures/app-read-watch-v1")
                    .join(name),
            )
            .unwrap();
            assert_eq!(format!("{:x}", Sha256::digest(bytes)), expected, "{name}");
        }
        assert_eq!(manifest.lines().count(), 9);
    }

    #[test]
    fn app_read_watch_frames_require_members_and_graph_keeps_last_good_value() {
        let op = Op::CoreWorkGraphWatch;
        for frame in [
            json!({"frame":"snapshot","digest":"x"}),
            json!({"frame":"hint"}),
            json!({"frame":"other","digest":"x"}),
        ] {
            assert!(
                read_snapshot(
                    op,
                    &serde_json::to_vec(&frame).unwrap(),
                    graph::decode_graph
                )
                .is_err()
            );
        }
        let fixture = sample(op, false);
        let mut runs = graph::Runs::showing("ct_watch");
        assert_eq!(runs.start_read().as_deref(), Some("ct_watch"));
        runs.apply_event(
            "ct_watch",
            read_snapshot(
                op,
                &serde_json::to_vec(&fixture["snapshot"]).unwrap(),
                graph::decode_graph,
            )
            .unwrap(),
        );
        for event in [
            SnapshotEvent::WatchDown(op, Some("refused".into())),
            SnapshotEvent::WatchStopped(op),
            SnapshotEvent::HintRead(op, "x".into(), Err("read failed".into())),
        ] {
            runs.apply_event("ct_watch", event);
            assert_eq!(
                runs.read.as_ref().unwrap().as_ref().unwrap().version,
                fixture["read"]["version"]
            );
        }
    }
}

#[cfg(test)]
mod quick_session_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// An app that opened before Subconscious keeps trying soon and often,
    /// never backing off to the minutes a failed read waits.
    #[test]
    fn the_app_tries_again_for_subconscious_within_seconds() {
        let waits: Vec<u64> = (1..=8).map(|n| connect_again_after(n).as_secs()).collect();
        assert_eq!(waits, [1, 2, 3, 5, 5, 5, 5, 5]);
        assert_eq!(connect_again_after(u32::MAX), Duration::from_secs(5));
    }

    /// Whether a chat's follower asks again, and what the person reads, rests
    /// on which kind of failure it is told.
    #[test]
    fn a_failure_to_read_a_chats_list_keeps_what_tells_failures_apart() {
        use super::conn::{PairedError, PairedFailure};
        use alfonso_chat::list::follow::Failure;

        let refused = |code: &str| {
            subc_client_rs::CallError::Module(
                serde_json::from_value(serde_json::json!({
                    "code": code, "message": "why", "detail": {"cause": "key_unavailable"}
                }))
                .unwrap(),
            )
        };
        let (failure, words) = chat_list_failure(&refused("provider_unavailable"));
        assert_eq!(
            failure,
            Failure::Refused {
                code: "provider_unavailable".into(),
                message: "why".into(),
                detail: Some(serde_json::json!({"cause": "key_unavailable"})),
            }
        );
        assert_eq!(words, None, "the chat's own rules have the sentence");
        let (_, words) = chat_list_failure(&refused("module_reloading"));
        assert_eq!(
            words.as_deref(),
            Some("Chat Views isn’t running right now.")
        );

        let (failure, words) = chat_list_failure(&route_dead_for_test());
        assert_eq!(failure, Failure::RouteDead);
        assert!(words.is_some());

        // A computer whose catalog lacks the operation is asked nothing, but
        // it means the same as a Chat Views that refuses to know it.
        let older = PairedError::NotSent(PairedFailure::ReadNotShared).into();
        let (failure, words) = chat_list_failure(&older);
        assert!(
            matches!(&failure, Failure::Refused { code, .. } if not_offered(code)),
            "{failure:?}"
        );
        assert_eq!(words, None);

        let late = PairedError::Failed(PairedFailure::TimedOut).into();
        let (failure, words) = chat_list_failure(&late);
        assert!(matches!(failure, Failure::Other(_)));
        assert_eq!(words.as_deref(), Some("Chat Views didn’t answer in time."));
    }

    #[tokio::test]
    async fn local_management_refusal_end_uses_growing_retry_not_clean_reopen() {
        let refusal = || {
            subc_client_rs::CallError::Module(
                serde_json::from_value(serde_json::json!({
                    "code": "fed_not_authorized", "message": "direct callers only"
                }))
                .unwrap(),
            )
        };
        let mut retry = SnapshotRetry::default();
        for failures in 1..=3 {
            let result = snapshot_end(std::future::ready(Err(refusal())), "Cingulate", |error| {
                error.to_string()
            })
            .await;
            let wait = retry.after(&result);
            assert!(
                matches!(result, Err(WatchFailure::Failed(reason)) if reason.contains("fed_not_authorized"))
            );
            assert_eq!(wait, retry_wait(failures));
            assert!(wait > REOPEN_AFTER);
            assert_eq!(retry.failures, failures);
        }
    }

    #[tokio::test]
    async fn local_management_clean_end_waits_before_reopening() {
        let mut retry = SnapshotRetry { failures: 4 };
        let result = snapshot_end(std::future::ready(Ok(())), "Cingulate", |error| {
            error.to_string()
        })
        .await;
        let wait = retry.after(&result);
        assert_eq!(result, Ok(()));
        assert_eq!(wait, REOPEN_AFTER);
        assert_eq!(retry.failures, 0);
    }

    #[test]
    fn local_management_watch_is_shared_and_released_after_visibility_grace() {
        let mut watch = SnapshotWatch::<()>::default();
        watch.want();
        let wanted = watch.start().unwrap();
        assert!(snapshot_wanted(&wanted));
        assert!(
            watch.start().is_none(),
            "another pane cannot open a second watch"
        );
        assert_eq!(LIST_UNWANTED_AFTER, Duration::from_secs(60));
        assert!(
            snapshot_wanted_at(1000, 1000 + 30_001),
            "a delayed approvals redraw still keeps the watch"
        );
        assert!(
            !snapshot_wanted_at(1000, 1000 + 60_001),
            "a hidden pane releases the watch"
        );
        watch.status(&SnapshotEvent::Notice((), Vec::new()));
        assert!(watch.live());
        watch.status(&SnapshotEvent::Down(Some("refused".into())));
        assert!(!watch.live());
        assert!(
            watch.start().is_none(),
            "backoff still belongs to the existing driver"
        );
        watch.status(&SnapshotEvent::Stopped);
        assert!(watch.start().is_some());
    }

    #[test]
    fn local_management_watch_fixture_bytes_match_the_published_checksums() {
        use sha2::{Digest as _, Sha256};
        for (bytes, expected) in [
            (
                fixture!("local-management-watches-v2/cases.json"),
                "0969ed67d920bb5536ade4be61c0d02f674b24a137476b48c95fd0e746e6d274",
            ),
            (
                fixture!("local-management-watches-v2/README.md"),
                "226a0ba5abb83992019434c927d1c565aefbf377c27ecf8943588124965cc46d",
            ),
            (
                fixture!("local-management-watches-v2/SHA256SUMS"),
                "145b7eb637991dec6119ddb602e2af7095858e70d65835725b85cb27f6d4564b",
            ),
            (
                fixture!("local-management-watches-v3/cases.json"),
                "b5bd9d42ac504572fe37ebf7483ecb00d147ac9e76f20673a3083692a4fc7907",
            ),
            (
                fixture!("local-management-watches-v3/README.md"),
                "444fe0ae76ce81d3a27dba548ec29c17195194b38f1b1e34443fd657992a20b7",
            ),
            (
                fixture!("local-management-watches-v3/SHA256SUMS"),
                "cbae9eea1809c1c8220478c79630d26599064f17f6e8c0b873347da530d776c0",
            ),
        ] {
            assert_eq!(format!("{:x}", Sha256::digest(bytes.as_bytes())), expected);
        }
    }

    fn catalog(modules: serde_json::Value) -> subc_client_rs::CatalogList {
        serde_json::from_value(serde_json::json!({ "generation": 1, "modules": modules })).unwrap()
    }

    fn module(id: &str, verified: bool, provides: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "module_id": id,
            "ready": true,
            "roles": [],
            "control_ops": [],
            "nonce_verified": verified,
            "capabilities": { "provides": provides, "requires": [], "must_never_reach": [] },
        })
    }

    #[test]
    fn catalog_state_keeps_a_restarting_modules_label_but_not_its_routing_role() {
        use super::health::ModuleNames;
        use subc_client_rs::CatalogList;

        let open: subc_control::CatalogWatchResponse = serde_json::from_str(fixture!(
            "catalog-state-v1/catalog-watch.open.stream-data.json"
        ))
        .unwrap();
        let advance: subc_control::CatalogWatchResponse = serde_json::from_str(fixture!(
            "catalog-state-v1/catalog-watch.advance.stream-data.json"
        ))
        .unwrap();
        assert!(advance.generation > open.generation);
        let samples = [
            fixture!("catalog-state-v1/catalog-list.running.reply.json"),
            fixture!("catalog-state-v1/catalog-list.accepting.reply.json"),
            fixture!("catalog-state-v1/catalog-list.warming.reply.json"),
            fixture!("catalog-state-v1/catalog-list.replaced.reply.json"),
        ];
        let lists = samples.map(|sample| serde_json::from_str::<CatalogList>(sample).unwrap());
        assert_eq!(lists[0].generation, open.generation);
        assert_eq!(lists[1].generation, advance.generation);
        assert!(
            lists
                .windows(2)
                .all(|pair| pair[0].generation < pair[1].generation)
        );
        for (list, running) in lists.into_iter().zip([true, false, false, true]) {
            let [entry] = list.modules.as_slice() else {
                panic!("expected one module")
            };
            assert_eq!(entry.is_running(), running);
            assert_eq!(
                ModuleNames::from_catalog(&list).display_name("sample-reader"),
                Some("Sample Reader")
            );
            // The recording is a sample tool, not a Routing provider. Give
            // it the role and verification even during restart so this also
            // checks that the current state matters, not just the label.
            let mut routing = list;
            let entry = &mut routing.modules[0];
            entry.nonce_verified = true;
            entry.capabilities.as_mut().unwrap().provides = vec![ROUTING_CAPABILITY.into()];
            let names = ModuleNames::from_catalog(&routing);
            assert!(names.declares_routing("sample-reader"));
            assert_eq!(names.routing(), running.then_some("sample-reader"));
        }
    }

    fn module_with_state(id: &str, state: &str, capability: &str) -> serde_json::Value {
        // The restart recording doesn't include a stopped claimant.
        let mut entry = module(id, true, &[capability]);
        entry["state"] = serde_json::json!(state);
        entry["ready"] = serde_json::json!(false);
        entry
    }

    #[test]
    fn settings_can_recognise_routing_only_by_its_live_catalog_role() {
        use super::health::ModuleNames;

        let names = |modules| ModuleNames::from_catalog(&catalog(modules));
        let mut unrelated = module("other", true, &[]);
        unrelated["display_name"] = serde_json::json!("AI Model Routing");
        let stopped = module_with_state("old", "stopped", ROUTING_CAPABILITY);
        let unverified = module("unverified", false, &[ROUTING_CAPABILITY]);
        let current = module("chosen", true, &[ROUTING_CAPABILITY]);
        let replacement = module("replacement", true, &[ROUTING_CAPABILITY]);
        let missing = names(serde_json::json!([unrelated, stopped, unverified]));
        assert_eq!(missing.routing(), None);
        assert!(missing.declares_routing("old"));
        assert!(!missing.declares_routing("other"));
        let one = names(serde_json::json!([unrelated, stopped, unverified, current]));
        assert_eq!(one.routing(), Some("chosen"));
        assert_eq!(one.display_name("chosen"), None);
        assert_eq!(one.name("other"), "AI Model Routing");
        assert_ne!(one, missing, "the provider changed, but the labels didn't");
        let two = names(serde_json::json!([current, replacement]));
        assert_eq!(two.routing(), None);
        assert!(two.declares_routing("chosen"));
        assert!(two.declares_routing("replacement"));
        let mut detached = names(serde_json::json!([current]));
        let same_provider = names(serde_json::json!([current]));
        assert_eq!(detached, same_provider);
        assert!(detached.forget_providers());
        assert_ne!(detached, same_provider, "only the live provider changed");
        assert_eq!(detached.routing(), None);
        assert!(detached.declares_routing("chosen"));
        assert!(!detached.forget_providers());
        assert_eq!(
            names(serde_json::json!([replacement])).routing(),
            Some("replacement")
        );
    }

    #[test]
    fn catalog_picks_the_running_module_over_a_stopped_claimant() {
        let catalog = catalog(serde_json::json!([
            module_with_state("replaced", "stopped", ROUTING_CAPABILITY),
            module_with_state("striatum", "running", ROUTING_CAPABILITY),
        ]));
        let provider = routing_provider(&catalog);
        assert!(
            provider.as_deref().is_ok_and(|id| id == "striatum"),
            "only the running one should count, even before it accepts new routes: {provider:?}"
        );
    }

    #[test]
    fn catalog_capability_claimed_only_by_a_stopped_module_is_unavailable() {
        let catalog = catalog(serde_json::json!([module_with_state(
            "striatum",
            "stopped",
            ROUTING_CAPABILITY
        )]));
        assert!(matches!(
            routing_provider(&catalog),
            Err(subc_client_rs::CallError::CapabilityUnprovided { capability })
                if capability == ROUTING_CAPABILITY
        ));
    }

    /// Routing is found by its capability, under whatever id it runs, and
    /// only a module the daemon launched itself counts.
    #[test]
    fn routing_is_the_one_launched_module_that_provides_it() {
        let live = catalog(serde_json::json!([
            module("prefrontal-core", true, &["tool-provider/v1"]),
            module("striatum", true, &["routing/v1", "flow-scopes/v1"]),
        ]));
        assert_eq!(routing_provider(&live).unwrap(), "striatum");
        let impostor = catalog(serde_json::json!([
            module("prefrontal-routing", false, &["routing/v1"]),
            module("striatum", true, &["routing/v1"]),
        ]));
        assert_eq!(routing_provider(&impostor).unwrap(), "striatum");
        let none = catalog(serde_json::json!([module(
            "striatum",
            false,
            &["routing/v1"]
        )]));
        assert!(matches!(
            routing_provider(&none),
            Err(subc_client_rs::CallError::CapabilityUnprovided { .. })
        ));
        let two = catalog(serde_json::json!([
            module("a", true, &["routing/v1"]),
            module("b", true, &["routing/v1"]),
        ]));
        assert!(matches!(
            routing_provider(&two),
            Err(subc_client_rs::CallError::CapabilityAmbiguous { .. })
        ));
        assert!(waits_for_routing(
            &routing_provider(&none).map(|_| Vec::<u8>::new())
        ));
        assert!(!waits_for_routing(
            &routing_provider(&two).map(|_| Vec::<u8>::new())
        ));
        let one = one_open(&call_options(), Duration::from_secs(20));
        assert_eq!(one.timeout, Duration::from_secs(20));
        assert!(one.route_retry_deadline > Duration::ZERO);
        assert!(one.route_retry.base > one.route_retry_deadline);
    }

    #[test]
    fn maybe_sent_respects_delivery_evidence_for_every_call_error_variant() {
        use subc_client_rs::{CallError, RouteHandle};
        use subc_protocol::{ErrorBody, FrameBuildError};

        let before_queue = CallError::from(FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        });
        // The client keeps private the constructors for NotSent errors with
        // forwarding evidence. Frame validation provides a public error known
        // not to have been forwarded; the directly constructed NotSent below
        // exercises the missing-evidence case.
        for (error, never_forwarded, expected) in [
            (before_queue, Some(true), false),
            (
                CallError::NotSent("reply channel closed".into()),
                None,
                true,
            ),
            // The app handed the client nothing.
            (no_link(), None, false),
            (no_paired_link(), None, false),
            (withheld("what was reviewed changed"), None, false),
            // The paired computer doesn't share the operation.
            (conn::PairedError::OperationNotShared.into(), None, false),
            (CallError::OutcomeUnknown("lost reply".into()), None, true),
            (route_dead_for_test(), None, true),
            (
                CallError::SubscriptionBackpressure("full reply queue".into()),
                None,
                true,
            ),
            (
                CallError::Module(ErrorBody::new("refused", "not allowed")),
                None,
                false,
            ),
            (
                CallError::DaemonTooOld {
                    daemon_ver: "0.38.0".into(),
                },
                None,
                false,
            ),
            (
                CallError::StaleRouteHandle(RouteHandle::detached(1, 1)),
                None,
                false,
            ),
            (
                CallError::CapabilityUnprovided {
                    capability: "example.read".into(),
                },
                None,
                false,
            ),
            (
                CallError::CapabilityAmbiguous {
                    capability: "example.read".into(),
                    claimants: vec!["one".into(), "two".into()],
                },
                None,
                false,
            ),
            (
                CallError::InvalidCapabilityIdentifier {
                    capability: "invalid capability".into(),
                },
                None,
                false,
            ),
        ] {
            assert_eq!(error.never_forwarded(), never_forwarded, "{error:?}");
            assert_eq!(maybe_sent(&error), expected, "{error:?}");
        }
    }

    /// A write stopped for a missing link may wait for the link. One the app
    /// held back, or that a computer doesn't share, never goes again by itself.
    #[test]
    fn only_a_write_stopped_for_a_missing_link_is_helped_by_waiting() {
        for error in [no_link(), no_paired_link()] {
            assert!(waiting_helps(&error), "{error:?}");
        }
        for error in [
            withheld("what was reviewed changed"),
            conn::PairedError::OperationNotShared.into(),
        ] {
            assert!(!waiting_helps(&error), "{error:?}");
        }
    }

    /// The log names a slow request by the method or tool its body names.
    #[test]
    fn a_slow_request_is_named_by_its_method_or_tool() {
        let (_, _, body) = request(Op::OccipitalStop, &serde_json::json!({}));
        assert_eq!(method_of(&body), "session.stop");
        assert_eq!(method_of(br#"{"name":"tool.x","arguments":{}}"#), "tool.x");
        assert_eq!(method_of(b"not json"), "a request");
    }

    /// Where no daemon runs, as on the Windows build servers, connecting must
    /// end in "no daemon", which the app words plainly, not in a raw error
    /// about the connection file's path. A machine with a daemon connects,
    /// which says nothing either way.
    #[cfg(windows)]
    #[test]
    fn no_daemon_on_windows_reads_as_no_daemon() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        if let Err(error) = runtime.block_on(connect_daemon()) {
            assert!(no_daemon(&error), "{error:?}");
        }
    }

    #[test]
    fn a_module_out_of_reach_reads_in_plain_words_without_the_clients_detail() {
        use subc_client_rs::CallError;
        let lost = CallError::OutcomeUnknown("read timed out after 20 s".into());
        assert_eq!(
            out_of_reach("prefrontal", &lost),
            "Agent Coordination didn\u{2019}t answer in time."
        );
        let stopped = CallError::NotSent("connection reset by peer (os error 54)".into());
        let words = out_of_reach("magic-context", &stopped);
        assert_eq!(
            words,
            "Context and Memory Manager can’t be reached right now."
        );
        assert!(!words.contains("os error"), "{words}");
    }

    #[test]
    fn a_module_with_damaged_data_is_not_called_out_of_reach() {
        for recorded in [
            fixture!("plexus-0.1.23-pretag/damaged-store-v1/database.json"),
            fixture!("plexus-0.1.23-pretag/damaged-store-v1/list-of-removed-permissions.json"),
        ] {
            let recorded: serde_json::Value = serde_json::from_str(recorded).unwrap();
            let error = refused(&recorded["refused_call"]).unwrap_err();
            assert_eq!(
                out_of_reach("plexus", &error),
                "The data of Service Connections is damaged."
            );
        }
    }

    #[test]
    fn a_read_that_keeps_failing_waits_longer_each_time_up_to_ten_minutes() {
        let waits: Vec<u64> = (1..=8).map(|n| retry_wait(n).as_secs()).collect();
        assert_eq!(waits, [30, 60, 120, 240, 480, 600, 600, 600]);
        assert_eq!(retry_wait(u32::MAX), RETRY_MAX);
    }

    /// A refusal as the client delivers it, from Prefrontal's reply `body`.
    fn refused(body: &serde_json::Value) -> Result<Vec<u8>, subc_client_rs::CallError> {
        Err(subc_client_rs::CallError::Module(
            serde_json::from_value(body.clone()).unwrap(),
        ))
    }

    #[test]
    fn only_a_store_busy_refusal_is_sent_again_after_the_wait_it_names() {
        let recorded: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/desktop-operator-v1/refused-store-busy.json"
        ))
        .unwrap();
        let busy = &recorded["reply"];
        assert_eq!(
            busy_wait(PREFRONTAL, &refused(busy)),
            Some(Duration::from_millis(2000))
        );
        let mut store_error = busy.clone();
        store_error["code"] = "store_error".into();
        assert_eq!(
            busy_wait(PREFRONTAL, &refused(&store_error)),
            None,
            "store_error is final"
        );
        // A store that says nothing of when it is free again is final too;
        // a list still being read after a start is there in a moment.
        for (code, wait) in [
            ("store_busy", None),
            ("catalog_read_pending", Some(Duration::from_secs(1))),
        ] {
            let bare = serde_json::json!({"code": code, "message": "Not yet"});
            assert_eq!(busy_wait(PREFRONTAL, &refused(&bare)), wait, "{code}");
            assert_eq!(busy_wait("cingulate", &refused(&bare)), None, "{code}");
        }
        assert_eq!(busy_wait(PREFRONTAL, &Ok(b"{}".to_vec())), None);
    }

    #[tokio::test]
    async fn persona_request_status_returns_busy_without_retrying_an_ordinary_read_still_retries() {
        use subc_client_rs::CallError;

        for (op, attempts) in [(Op::CorePersonaRequestStatus, 1), (Op::CorePersonaList, 2)] {
            let (target, _, body) = request(op, &serde_json::json!({}));
            let busy = serde_json::json!({"code": "store_busy", "message": "Busy",
                "detail": {"retry_after_ms": 0}});
            let done = br#"{"result":{"state":"done"}}"#;
            let mut replies = [refused(&busy), Ok(done.to_vec())].into_iter();
            let result = call_using(
                target,
                &body,
                call_options(),
                |_, _| std::future::ready(replies.next().expect("at most two calls")),
                opening_dropped,
            )
            .await;
            assert_eq!(2 - replies.len(), attempts, "{}", op.name());
            if op == Op::CorePersonaRequestStatus {
                assert!(
                    matches!(result, Err(CallError::Module(error)) if error.code == "store_busy")
                );
            } else {
                assert_eq!(result.unwrap(), done);
            }
        }
    }

    /// A call whose route was being opened by another call, which was given
    /// up, asks again by itself, but not for ever. A failure the client can't
    /// prove unsent is never repeated.
    #[tokio::test]
    async fn a_call_whose_opening_was_dropped_asks_again_a_few_times() {
        use subc_client_rs::CallError;

        let lost = || Err(CallError::NotSent("the opening was dropped".into()));
        for (failures, dropped, attempts, answered) in [
            (1, true, 2, true),
            (REOPENINGS, true, REOPENINGS + 1, true),
            (REOPENINGS + 1, true, REOPENINGS + 1, false),
            (1, false, 1, false),
        ] {
            let (target, _, body) = request(Op::CorePersonaList, &serde_json::json!({}));
            let mut asked = 0;
            let result = call_using(
                target,
                &body,
                call_options(),
                |_, _| {
                    asked += 1;
                    std::future::ready(if asked <= failures {
                        lost()
                    } else {
                        Ok(b"{}".to_vec())
                    })
                },
                |_| dropped,
            )
            .await;
            assert_eq!(asked, attempts, "{failures} failures, dropped: {dropped}");
            assert_eq!(result.is_ok(), answered);
        }
        // An error of our own making carries no proof that nothing was sent.
        assert!(!opening_dropped(&lost().unwrap_err()));
        assert!(!opening_dropped(&CallError::OutcomeUnknown("lost".into())));
    }

    /// Only prefrontal promises that a `store_busy` request wrote nothing.
    /// The same refusal from a module that holds permissions, approvals or
    /// chats is final, so a revoke, an answer or a message is sent once.
    #[test]
    fn a_store_busy_from_another_module_is_never_sent_again() {
        let recorded: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/desktop-operator-v1/refused-store-busy.json"
        ))
        .unwrap();
        let busy = refused(&recorded["reply"]);
        for module in ["cingulate", "callosum", "occipital", "cerebellum", "insula"] {
            assert_eq!(
                busy_wait(module, &busy),
                None,
                "{module}'s store_busy was sent again"
            );
        }
        for target in [
            RouteTarget::ToolProvider {
                module_id: "plexus".into(),
            },
            RouteTarget::ManagementSurface {
                module_id: "cingulate".into(),
            },
            RouteTarget::InternalService {
                module_id: "magic-context".into(),
                service_id: "mc-app-read".into(),
            },
        ] {
            assert_eq!(busy_wait(target_module(&target), &busy), None);
        }
        let prefrontal = RouteTarget::ManagementSurface {
            module_id: PREFRONTAL.into(),
        };
        assert!(busy_wait(target_module(&prefrontal), &busy).is_some());
    }
}
