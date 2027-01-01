//! Reply deadlines for calls that can wait for the computer's identity check.

use serde_json::Value;

use super::{CONFIRMATION_TIMEOUT, CallOptions, Op};

enum Verification {
    Never,
    MayAsk,
    DependsOnRequest,
}

impl Op {
    fn verification(self) -> Verification {
        match self {
            Op::AgentRename
            | Op::AgentSetAvatar
            | Op::AgentDispose
            | Op::AgentArchive
            | Op::AgentRestore
            | Op::AgentMove
            | Op::AgentMoveAbort
            | Op::ArchiveDelete
            | Op::BackupPause
            | Op::BackupResume
            | Op::BackupRestoreStart
            | Op::BackupRestoreCancel
            | Op::BackupExportStart
            | Op::BackupExportCancel
            | Op::BackupDeleteRestorePoints
            | Op::BackupQuotaSet
            | Op::BackupRecoveryMove
            | Op::BackupRevoke
            | Op::BackupEnable
            | Op::BackupJoin
            | Op::BackupProjectRun
            | Op::ProjectFilesBring
            | Op::ProjectRegister
            | Op::ProjectRegisterMany
            | Op::ProjectApproveRoot
            | Op::ProjectRelocateRoot
            | Op::ProjectApproveRootConfirmed
            | Op::ProjectApproveWorkspaceRootConfirmed
            | Op::ProjectAddRoot
            | Op::ProjectRemoveRoot
            | Op::ProjectAssignWorkspace
            | Op::ProjectSetWorkspaceRoot
            | Op::ProjectRemove
            | Op::WorkspaceRemove
            | Op::ProjectFolderAdd
            | Op::ProjectSetDomain
            | Op::ProjectSetPack
            | Op::ProjectClearPack
            | Op::CatalogAutoUpdatesSet
            | Op::CatalogRemoveFromAll
            | Op::CatalogReviewApply
            | Op::CatalogPublishRelease
            | Op::CoreAgentHire
            | Op::CoreAgentSetSupervisor
            | Op::CoreAgentSwitchHarness
            | Op::CoreImportStart
            | Op::ConsentHistoryDelete
            | Op::VaultSecretApprove
            | Op::VaultSecretDelete
            | Op::VaultAccessApprove
            | Op::HarnessInstall
            | Op::HarnessRemove
            | Op::VaultManageLogout
            | Op::VaultManageRemove
            | Op::VaultManageReactivate
            | Op::VaultManageSetPlan
            | Op::VaultManageClearCondition
            | Op::VaultApproverSign
            | Op::VaultApproverTransferAllow
            | Op::VaultSecretApproveBatch
            | Op::VaultRecoveryPrepare
            | Op::VaultRecoveryConfirm
            | Op::VaultRecoveryLockConfirm
            | Op::VaultRecoveryDiscard
            | Op::VaultRecoveryPasskeySeal
            | Op::VaultRecoveryPasswordFileCreate
            | Op::VaultRecoveryImport
            | Op::VaultRecoveryTransferStart
            | Op::PermissionsRevoke
            | Op::PluginAccessGrant
            | Op::PluginAccessRevoke
            | Op::AbilityAccessChoices
            | Op::AbilityAccessGrant
            | Op::ConnectionsToolsApprove
            | Op::ConnectionsAddMcp
            | Op::ConnectionsRemoveMcp
            | Op::ConnectionsAcceptMcpChange
            | Op::ConnectionPolicySet
            | Op::ConnectionRuleAdd
            | Op::ConnectionRuleRevoke
            | Op::CallosumLocalApprovalKeyRegister
            | Op::CallosumIntroduce
            | Op::CallosumStartAnew
            | Op::CallosumSharedPermissionsUse
            | Op::CallosumPhoneCodeConfirm
            | Op::CallosumComputerAddConfirm
            | Op::CallosumVaultHoldClear
            | Op::CallosumDeviceAccessSave
            | Op::CallosumDeviceAccessReset
            | Op::OccipitalCommandsRun => Verification::MayAsk,
            Op::MailCommit
            // Its client method sets the longer wait for an Allow by itself.
            | Op::ApproverDecide
            | Op::ConsentAnswer
            | Op::VaultOperator
            | Op::ConnectionsToolsSet
            | Op::CallosumSharingSet
            | Op::CallosumDeviceApprovalAnswer
            | Op::CallosumApprovalKeyConfirm
            | Op::CallosumPairConfirm
            | Op::CallosumRemotePairingConfirm
            | Op::CallosumRemotePairingPermissionSet => Verification::DependsOnRequest,
            Op::SupervisorDrainNow
            | Op::ApproverList
            | Op::MailAssignmentsRead
            | Op::MailAssignmentsWatch
            | Op::MailPrepare
            | Op::MailResult
            | Op::GmailSourceAddresses
            | Op::GmailSourceState
            | Op::GmailSourceStateWatch
            | Op::GmailGapSeen
            | Op::AppleMailSourceAddresses
            | Op::AppleMailSourceState
            | Op::AppleMailSourceStateWatch
            | Op::AppleMailGapSeen
            | Op::UsageStepsSubscribe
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
            | Op::SpendLimitsSubscribe
            | Op::AgentFleetIdentity
            | Op::AgentFleetIdentityWatch
            | Op::AgentArchiveStatus
            | Op::AgentArchiveWatch
            | Op::AgentArchiveCancel
            | Op::AgentArchiveTargets
            | Op::AgentArchives
            | Op::AgentRestoreStatus
            | Op::AgentRestoreWatch
            | Op::AgentRestoreCancel
            | Op::AgentMoves
            | Op::AgentMoveStatus
            | Op::ArchiveList
            | Op::ArchiveRead
            | Op::ArchiveTicket
            | Op::ArchiveImportBegin
            | Op::ArchiveImportAppend
            | Op::ArchiveImportStatus
            | Op::ArchiveImportCommit
            | Op::BackupOverview
            | Op::BackupOverviewWatch
            | Op::BackupUsage
            | Op::BackupList
            | Op::BackupBrowse
            | Op::BackupComputers
            | Op::BackupHistory
            | Op::BackupRestoreStatus
            | Op::BackupExportStatus
            | Op::BackupJobWatch
            | Op::BackupEnableCancel
            | Op::ProjectFilesSources
            | Op::ProjectFilesPreview
            | Op::ProjectsEnumerate
            | Op::ProjectComputers
            | Op::ProjectComputersWatch
            | Op::ProjectResolve
            | Op::ProjectContext
            | Op::UserGet
            | Op::ProjectGetPack
            | Op::ProjectCatalogDefaults
            | Op::ProjectRemoved
            | Op::ProjectRebindRoot
            | Op::ProjectRemovePreview
            | Op::WorkspaceRemovePreview
            | Op::ProjectFolderJob
            | Op::ProjectFolderJobsWatch
            | Op::ProjectFolderCancel
            | Op::ProjectPackChangePreview
            | Op::ProjectKinds
            | Op::CatalogInstalled
            | Op::CatalogInstalledWatch
            | Op::CatalogCheckUpdates
            | Op::CatalogUsedBy
            | Op::CatalogRemovePreview
            | Op::CatalogReviewPrepare
            | Op::CatalogReviewGet
            | Op::CatalogReviewPickedGrants
            | Op::CatalogReviewSource
            | Op::CatalogReviewCompare
            | Op::CatalogReviewStatus
            | Op::CatalogPreviewRelease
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
            | Op::HubMembers
            | Op::CoreFleetStatusWatch
            | Op::CoreDndSet
            | Op::CoreDndClear
            | Op::CorePersonaFlowsList
            | Op::CorePersonaFlowsOverride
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
            | Op::CoreAgentOpenWork
            | Op::CoreWorkScoreReport
            | Op::CoreWorkRow
            | Op::CoreWorkerControlState
            | Op::CoreWorkerControl
            | Op::CoreRunnerHeadSetModel
            | Op::CoreRunnerHeadModelChangeCosts
            | Op::CoreRunnerHeadPendingChanges
            | Op::CoreRunnerHeadFlush
            | Op::CoreAgentSwitchHarnessCancel
            | Op::CoreAgentSwitchStatus
            | Op::CoreAgentSwitchStatusWatch
            | Op::CoreAgentSwitchTargets
            | Op::CoreImportRetry
            | Op::CoreImportStatus
            | Op::CoreImportList
            | Op::CoreImportWatch
            | Op::McImportScan
            | Op::McImportProjects
            | Op::RoutingHeadChoices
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
            | Op::ConsentList
            | Op::ConsentGet
            | Op::ConsentPickedGrants
            | Op::ConsentPreviewOpen
            | Op::ConsentWatch
            | Op::ConsentHistory
            | Op::VaultSecretApproveSigned
            | Op::VaultPhoneKeysRegister
            | Op::VaultSecretHome
            | Op::VaultSecretList
            | Op::VaultSecretCopiesCheck
            | Op::VaultSecretCopies
            | Op::ConnectorsList
            | Op::ConnectorsWatch
            | Op::McpAdapterList
            | Op::McpAdapterWatch
            | Op::HarnessStatus
            | Op::HarnessChooseFolder
            | Op::SpeechModels
            | Op::SpeechModelDownload
            | Op::SpeechModelStatus
            | Op::SpeechModelStop
            | Op::SpeechModelRemove
            | Op::VaultAccessRequest
            | Op::VaultSyncResolve
            | Op::VaultDesktopKeyRegister
            | Op::VaultDesktopKeyRemove
            | Op::VaultApproverKeyStatus
            | Op::VaultApproverKeyCreate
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
            | Op::VaultRecoveryStatus
            | Op::VaultRecoveryPasskeyPrepare
            | Op::VaultRecoveryTransferStatus
            | Op::VaultRecoveryTransferCancel
            | Op::GithubInstallations
            | Op::GithubInstallationRepositories
            | Op::PermissionsList
            | Op::PermissionsWentBackSeen
            | Op::FleetSettingPublish
            | Op::PermissionsPrepare
            | Op::FleetRecordPublish
            | Op::PluginAccessList
            | Op::PluginAccessPrepare
            | Op::AbilityAccessList
            | Op::AbilityAccessRevoke
            | Op::BrowserDetect
            | Op::PermissionStatus
            | Op::PermissionRequest
            | Op::RemoteBuildsEligibility
            | Op::ConnectionsOverview
            | Op::GithubBot
            | Op::GithubCoverage
            | Op::ConnectionsSignInScopes
            | Op::ConnectionsWatch
            | Op::ConnectionsAskForAccessSet
            | Op::ConnectionsTools
            | Op::SearchSetMonthlyLimit
            | Op::ConnectionPoliciesList
            | Op::ConnectionAuditList
            | Op::ConnectionRulePrepare
            | Op::PresenceReport
            | Op::FusiformCatalogGet
            | Op::FusiformPlanPrices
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
            | Op::CoreRoomLeave
            | Op::CoreRoomAdjourn
            | Op::CoreRoomMarkRead
            | Op::CorePresenceDeliveryGet
            | Op::CorePresenceDeliveryWatch
            | Op::CallosumCandidates
            | Op::CallosumCandidatesWatch
            | Op::CallosumUnpair
            | Op::CallosumRename
            | Op::CallosumDeviceApprovalsRead
            | Op::CallosumDeviceApprovalsWatch
            | Op::CallosumConsentKeyStatus
            | Op::CallosumConsentKeyRemove
            | Op::CallosumTapKeyStatus
            | Op::CallosumTapKeyRegister
            | Op::CallosumPresenceWatch
            | Op::CallosumPresenceAnswer
            | Op::CallosumLocalApprovalKeyStatus
            | Op::CallosumLocalApprovalKeyRemove
            | Op::CallosumLocalTapKeyStatus
            | Op::CallosumLocalTapKeyRegister
            | Op::BasalFlowOverview
            | Op::BasalFlowOverviewWatch
            | Op::BasalFlowDetails
            | Op::BasalFlowUninstall
            | Op::BasalFlowDisable
            | Op::BasalFlowEnable
            | Op::BasalFlowTemplates
            | Op::BasalFlowRestoreStatus
            | Op::BasalFlowRestoreResume
            | Op::CallosumPairOpen
            | Op::CallosumPairWatch
            | Op::CallosumPairCancel
            | Op::CallosumPhoneCodeOpen
            | Op::CallosumPhoneCodeWatch
            | Op::CallosumPhoneCodeCancel
            | Op::CallosumComputerAddOpen
            | Op::CallosumCompanionAuthorize
            | Op::CallosumComputerAddDecline
            | Op::CallosumComputerAddRead
            | Op::CallosumComputerAddWatch
            | Op::CallosumComputerAddTakeBack
            | Op::CallosumDeviceRemovalOtherStart
            | Op::CallosumDeviceRemovalOtherState
            | Op::CallosumDeviceRemovalOtherConfirm
            | Op::CallosumDeviceRemovalOtherCancel
            | Op::CallosumRemotePairingCandidatesRead
            | Op::CallosumRemotePairingOpen
            | Op::CallosumRemotePairingWatch
            | Op::CallosumRemotePairingCancel
            | Op::CallosumRemotePairingBatchOpen
            | Op::CallosumRemotePairingBatchWatch
            | Op::CallosumRemotePairingBatchCancel
            | Op::CallosumRemotePairingOfferWatch
            | Op::CallosumRemotePairingOfferAccept
            | Op::CallosumRemotePairingOfferReport
            | Op::CallosumDevicesWatch
            | Op::CallosumDevicesRead
            | Op::CallosumIdentityRead
            | Op::CallosumAccountRead
            | Op::CallosumComputersRead
            | Op::CallosumFleetComputersRead
            | Op::CallosumFleetRecordStatus
            | Op::CallosumFleetRecordStatusWatch
            | Op::CallosumDeviceAccessRead
            | Op::CallosumDeviceAccessWatch
            | Op::CallosumDeviceAccessPreview
            | Op::InsulaUsageGet
            | Op::InsulaUsageWatch
            | Op::InsulaUseSavedReset
            | Op::OccipitalTranscriptPage
            | Op::OccipitalSessionDetails
            | Op::OccipitalRemovalPreview
            | Op::OccipitalRemovalStatus
            | Op::OccipitalModelNames
            | Op::OccipitalCommandsList
            | Op::OccipitalCommandsPreview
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
            | Op::ShellsWatch
            | Op::ShellsOutput
            | Op::ShellsStop
            | Op::McSessionData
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
            | Op::McFactsPage
            | Op::McProjectsList
            | Op::McDreamerStatus
            | Op::McDreamerRuns
            | Op::McDreamerRun
            | Op::McSessionsPage
            | Op::McNotesPage
            | Op::McProjectRemovalReview
            | Op::McProjectRemovalStatus
            | Op::ColliculusEngines
            | Op::ColliculusPrepare
            | Op::ColliculusContextForAgent
            | Op::ColliculusUploadBegin
            | Op::ColliculusUploadAppend
            | Op::ColliculusUploadCommit
            | Op::ColliculusSubmit
            | Op::ColliculusStatus
            | Op::ColliculusResult
            | Op::RoutingSelect
            | Op::RoutingDescribe
            | Op::RoutingWhatIf
            | Op::RoutingAccountChoices
            | Op::RoutingLadderChoices
            | Op::RoutingSettingsPage
            | Op::RoutingSettingsSimulate => Verification::Never,
        }
    }
}

/// Give a request time for the service's 290-second identity check without
/// shortening a longer existing deadline or changing how its route opens.
/// A lost reply does not withdraw the question: the person could still confirm.
/// When the method serves both checked and unchecked requests, the caller
/// supplies whether this request can ask, based on the action it sends.
pub fn operation_options(
    op: Op,
    mut options: CallOptions,
    request_may_ask: Option<bool>,
) -> CallOptions {
    let may_ask = match op.verification() {
        Verification::Never => false,
        Verification::MayAsk => true,
        Verification::DependsOnRequest => {
            request_may_ask.expect("this operation needs its request's verification policy")
        }
    };
    if may_ask {
        options.timeout = options.timeout.max(CONFIRMATION_TIMEOUT);
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{call_options, connectors, full_read_options};
    use std::time::Duration;

    #[test]
    fn operations_that_can_ask_leave_the_person_time_to_answer() {
        let checked = [
            Op::AgentRename,
            Op::AgentSetAvatar,
            Op::AgentDispose,
            Op::AgentArchive,
            Op::AgentRestore,
            Op::AgentMove,
            Op::AgentMoveAbort,
            Op::ArchiveDelete,
            Op::BackupPause,
            Op::BackupResume,
            Op::BackupRestoreStart,
            Op::BackupRestoreCancel,
            Op::BackupExportStart,
            Op::BackupExportCancel,
            Op::BackupDeleteRestorePoints,
            Op::BackupQuotaSet,
            Op::BackupRecoveryMove,
            Op::BackupRevoke,
            Op::BackupEnable,
            Op::BackupJoin,
            Op::BackupProjectRun,
            Op::ProjectFilesBring,
            Op::ProjectRegister,
            Op::ProjectRegisterMany,
            Op::ProjectApproveRoot,
            Op::ProjectRelocateRoot,
            Op::ProjectApproveRootConfirmed,
            Op::ProjectApproveWorkspaceRootConfirmed,
            Op::ProjectAddRoot,
            Op::ProjectRemoveRoot,
            Op::ProjectAssignWorkspace,
            Op::ProjectSetWorkspaceRoot,
            Op::ProjectRemove,
            Op::WorkspaceRemove,
            Op::ProjectFolderAdd,
            Op::ProjectSetDomain,
            Op::ProjectSetPack,
            Op::ProjectClearPack,
            Op::CatalogAutoUpdatesSet,
            Op::CatalogRemoveFromAll,
            Op::CatalogReviewApply,
            Op::CatalogPublishRelease,
            Op::CoreAgentHire,
            Op::CoreAgentSetSupervisor,
            Op::CoreAgentSwitchHarness,
            Op::CoreImportStart,
            Op::ConsentHistoryDelete,
            Op::VaultSecretApprove,
            Op::VaultSecretDelete,
            Op::VaultAccessApprove,
            Op::HarnessInstall,
            Op::HarnessRemove,
            Op::VaultManageLogout,
            Op::VaultManageRemove,
            Op::VaultManageReactivate,
            Op::VaultManageSetPlan,
            Op::VaultManageClearCondition,
            Op::VaultApproverSign,
            Op::VaultApproverTransferAllow,
            Op::VaultSecretApproveBatch,
            Op::VaultRecoveryPrepare,
            Op::VaultRecoveryConfirm,
            Op::VaultRecoveryLockConfirm,
            Op::VaultRecoveryDiscard,
            Op::VaultRecoveryPasskeySeal,
            Op::VaultRecoveryPasswordFileCreate,
            Op::VaultRecoveryImport,
            Op::VaultRecoveryTransferStart,
            Op::PermissionsRevoke,
            Op::PluginAccessGrant,
            Op::PluginAccessRevoke,
            Op::AbilityAccessChoices,
            Op::AbilityAccessGrant,
            Op::ConnectionsToolsApprove,
            Op::ConnectionsAddMcp,
            Op::ConnectionsRemoveMcp,
            Op::ConnectionsAcceptMcpChange,
            Op::ConnectionPolicySet,
            Op::ConnectionRuleAdd,
            Op::ConnectionRuleRevoke,
            Op::CallosumLocalApprovalKeyRegister,
            Op::CallosumIntroduce,
            Op::CallosumStartAnew,
            Op::CallosumSharedPermissionsUse,
            Op::CallosumPhoneCodeConfirm,
            Op::CallosumVaultHoldClear,
            Op::CallosumDeviceAccessSave,
            Op::CallosumDeviceAccessReset,
            Op::OccipitalCommandsRun,
        ];
        for op in checked {
            for base in [call_options(), full_read_options()] {
                let options = operation_options(op, base.clone(), None);
                assert!(options.timeout >= Duration::from_secs(290), "{op:?}");
                assert_eq!(
                    options.route_retry_deadline, base.route_retry_deadline,
                    "{op:?}"
                );
            }
        }
    }

    #[test]
    fn mixed_operations_only_extend_requests_that_can_ask() {
        let mixed = [
            Op::MailCommit,
            Op::ConsentAnswer,
            Op::VaultOperator,
            Op::ConnectionsToolsSet,
            Op::CallosumSharingSet,
            Op::CallosumDeviceApprovalAnswer,
            Op::CallosumApprovalKeyConfirm,
            Op::CallosumPairConfirm,
            Op::CallosumRemotePairingConfirm,
            Op::CallosumRemotePairingPermissionSet,
        ];
        for op in mixed {
            let normal = call_options();
            let checked = operation_options(op, normal.clone(), Some(true));
            let unchecked = operation_options(op, normal.clone(), Some(false));
            assert!(checked.timeout >= Duration::from_secs(290), "{op:?}");
            assert_eq!(unchecked.timeout, normal.timeout, "{op:?}");
        }
    }

    #[test]
    fn never_checked_calls_and_longer_budgets_are_unchanged() {
        for op in [
            Op::CatalogReviewPrepare,
            Op::ConsentList,
            Op::BackupRestoreStatus,
            Op::PermissionRequest,
            Op::VaultSecretApproveSigned,
            Op::VaultApproverTapSign,
            Op::ProjectRebindRoot,
        ] {
            let base = full_read_options();
            assert_eq!(
                operation_options(op, base.clone(), None).timeout,
                base.timeout,
                "{op:?}"
            );
        }
        let base = super::super::backup::checked_options();
        assert_eq!(
            operation_options(Op::BackupRestoreStart, base.clone(), None).timeout,
            base.timeout
        );
    }

    #[test]
    fn local_sign_in_writes_distinguish_edits_from_dismissals() {
        use connectors::Action;
        for (action, asks) in [
            (Action::Logout { id: "example" }, true),
            (
                Action::SetPlan {
                    credential_id: "example",
                    plan_tier: Some("pro"),
                    items: None,
                },
                true,
            ),
            (
                Action::DropLostLogin {
                    credential_id: "example",
                },
                false,
            ),
            (
                Action::StopLoginMove {
                    credential_id: "example",
                },
                false,
            ),
        ] {
            let (_, _, body) = connectors::action_request(action);
            let timeout = connectors::operator_action_options(&body).timeout;
            if asks {
                assert!(timeout >= Duration::from_secs(290), "{action:?}");
            } else {
                assert_eq!(timeout, call_options().timeout, "{action:?}");
            }
        }
    }
}
/// Whether the daemon asks after a press on a recognized Alfonso route.
/// This describes the announcement, not permission to send a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationPrompt {
    Asked,
    NotAsked,
    Unknown,
}

impl OperationPrompt {
    pub fn announces(self) -> bool {
        self != Self::NotAsked
    }
}

/// Use the asking module's catalog row and the exact operation name it puts
/// in its question. `None` means the input hasn't been read or declared;
/// a null setting means the read succeeded but the key was absent.
/// Use this for operations the service lists in `confirm_operations`; an
/// operation the service leaves out of that list always asks.
pub fn operation_prompt(
    operation: &str,
    confirm_operations: Option<&[String]>,
    routine_actions: Option<&Value>,
) -> OperationPrompt {
    match (confirm_operations, routine_actions) {
        (Some(operations), Some(setting)) => {
            if setting.as_str() != Some("prompt") && operations.iter().any(|op| op == operation) {
                OperationPrompt::NotAsked
            } else {
                OperationPrompt::Asked
            }
        }
        _ => OperationPrompt::Unknown,
    }
}

#[test]
fn operation_prompt_uses_the_declaration_and_effective_setting() {
    use OperationPrompt::{Asked, NotAsked, Unknown};
    use serde_json::json;

    let listed = ["change".to_owned()];
    let app_only = json!("app_only");
    for (operations, setting, expected) in [
        (Some(&listed[..]), Some(&app_only), NotAsked),
        (Some(&listed[..]), Some(&json!("no_prompt")), NotAsked),
        (Some(&listed[..]), Some(&Value::Null), NotAsked),
        (Some(&listed[..]), Some(&json!("prompt")), Asked),
        (Some(&[][..]), Some(&app_only), Asked),
        (None, Some(&app_only), Unknown),
        (Some(&listed[..]), None, Unknown),
    ] {
        assert_eq!(operation_prompt("change", operations, setting), expected);
    }
    assert_eq!(
        operation_prompt("other", Some(&listed), Some(&app_only)),
        Asked
    );
}
