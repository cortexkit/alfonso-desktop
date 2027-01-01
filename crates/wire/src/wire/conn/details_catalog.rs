//! The operations another computer shares with Details, and the project and
//! workspace changes a Projects form sends there. Its catalog does not say
//! whether this computer is set up to approve a change.

use super::{
    CallError, CallOptions, CancelWrite, Conn, PairedError, PairedFailure, PairedFuture,
    PairedStream, PairedWatch, SubscribeOptions, Watch, Write, paired_module,
};
use crate::{
    details_calls::{Action, Offer},
    wire::{
        Op,
        backup::checked_options,
        bindings::{Binding, Computer},
        operation_options, request,
    },
};
use std::{error::Error, fmt, future::Future, sync::Arc, time::Duration};

#[cfg(test)]
use crate::wire::backup::CHECKED_WAIT;

mod logins;
mod permissions;
pub use logins::PairedLogins;
pub use permissions::PairedPermissions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Query,
    Mutate,
    Watch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogOp {
    pub module: &'static str,
    pub method: &'static str,
    pub kind: CatalogKind,
}

macro_rules! details_offers {
    ($($kind:ident: $($op:ident),+);+ $(;)?) => {
        pub const DETAILS_OFFERS: &[Op] = &[$($(Op::$op),+),+];

        pub fn operation(op: Op) -> Option<CatalogOp> {
            let kind = match op {
                $($(Op::$op)|+ => CatalogKind::$kind,)+
                _ => return None,
            };
            // Folder approvals, and plugin and ability access, belong to the
            // connection that supplied the list. A generic paired call could
            // reconnect.
            let module = if FOLDER_APPROVALS.contains(&op)
                || PLUGIN_ACCESS.contains(&op)
                || ABILITY_ACCESS.contains(&op)
            {
                op.module()
            } else {
                paired_module(op).ok()?
            };
            Some(CatalogOp { module, method: op.name(), kind })
        }
    };
}

// The personas an Alfonso may take, and the changes of its purpose and its
// persona, are offered by the computer that holds it; Details shows the
// Purpose and Persona rows' Change… for a paired holder only while they are.
// So are the read, the watch and the change of what it is configured with,
// which the Questions row needs together. A hire form offers a paired
// computer only while it offers the hire, and a quick session's form only
// while it offers all six of a quick session's operations.
details_offers! {
    Query: AgentArchiveTargets, AgentMoves, AgentMoveStatus, AgentArchiveStatus, CoreAgentOpenWork,
        CoreAgentDetails, ProjectsEnumerate, ProjectResolve, CoreFolderBrowse, BackupComputers,
        ProjectFilesSources, ProjectFilesPreview, ProjectFolderJob, CoreAgentPersonaChoices,
        CorePersonaList, CorePersonaRead, CorePersonaRequestStatus,
        PluginAccessList, AbilityAccessList, AbilityAccessChoices, CoreAgentConfiguration,
        CoreSessionList, CoreSessionPersonas, CoreChatHosts, CoreWorkerControlState;
    Mutate: AgentMove, AgentMoveAbort, AgentArchive, AgentArchiveCancel, ProjectRemoveRoot,
        ProjectAddRoot, ProjectRegister, ProjectAssignWorkspace, ProjectSetWorkspaceRoot,
        ProjectApproveRootConfirmed, ProjectApproveWorkspaceRootConfirmed,
        ProjectRelocateRoot,
        BackupProjectRun, ProjectFilesBring, ProjectFolderAdd, ProjectFolderCancel,
        CoreAgentSetPurpose, CoreAgentSetPersona, PluginAccessGrant, PluginAccessRevoke,
        CorePersonaSave, CorePersonaSaveForAgent,
        AbilityAccessGrant, AbilityAccessRevoke, CoreAgentConfigure, CoreAgentHire,
        CoreSessionOpen, CoreSessionSetPersonas, CoreSessionDelete, CoreSessionRename,
        CoreWorkerControl;
    Watch: AgentArchiveWatch, ProjectFolderJobsWatch, CoreAgentConfigurationWatch,
        CoreSessionWatch;
}

const PLUGIN_ACCESS: [Op; 3] = [
    Op::PluginAccessList,
    Op::PluginAccessGrant,
    Op::PluginAccessRevoke,
];

/// What a configuration page's Abilities tab reads and changes on the
/// paired computer that holds the Fonso: the list, what one ability may
/// reach, and the two changes.
const ABILITY_ACCESS: [Op; 4] = [
    Op::AbilityAccessList,
    Op::AbilityAccessChoices,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
];

/// One change of a Fonso's access on the paired computer that listed it,
/// with every operation that computer must still share, on the session the
/// list came from, for the change to leave: the list it was made over, and
/// for an ability's grant the choices its picks came from as well.
struct AccessChange {
    change: Op,
    required: &'static [Op],
}

/// The plugin switches of the Plugins tab.
const PLUGIN_CHANGES: [AccessChange; 2] = [
    AccessChange {
        change: Op::PluginAccessGrant,
        required: &[Op::PluginAccessList, Op::PluginAccessGrant],
    },
    AccessChange {
        change: Op::PluginAccessRevoke,
        required: &[Op::PluginAccessList, Op::PluginAccessRevoke],
    },
];

/// The ability changes of the Abilities tab. A revoke only narrows what
/// the Fonso may reach, so it needs no choices.
const ABILITY_CHANGES: [AccessChange; 2] = [
    AccessChange {
        change: Op::AbilityAccessGrant,
        required: &[
            Op::AbilityAccessList,
            Op::AbilityAccessChoices,
            Op::AbilityAccessGrant,
        ],
    },
    AccessChange {
        change: Op::AbilityAccessRevoke,
        required: &[Op::AbilityAccessList, Op::AbilityAccessRevoke],
    },
];

/// What Details needs from the paired computer that holds an Alfonso before
/// it changes the Alfonso's configuration there: the read whose revision
/// the change names, the watch that keeps that read current, and the
/// change itself.
pub const CONFIGURATION: [Op; 3] = [
    Op::CoreAgentConfiguration,
    Op::CoreAgentConfigurationWatch,
    Op::CoreAgentConfigure,
];

/// The one configuration change Details sends to a paired holder.
const CONFIGURATION_CHANGES: [AccessChange; 1] = [AccessChange {
    change: Op::CoreAgentConfigure,
    required: &CONFIGURATION,
}];

/// The changes a Projects form may send to the paired computer it names:
/// adding a project, putting it in a workspace, and setting that
/// workspace's folder.
pub const PLACEMENT: [Op; 3] = [
    Op::ProjectRegister,
    Op::ProjectAssignWorkspace,
    Op::ProjectSetWorkspaceRoot,
];

/// Approval is a separate press for one existing folder, never a step in
/// creating or placing a project or workspace.
pub const FOLDER_APPROVALS: [Op; 3] = [
    Op::ProjectApproveRootConfirmed,
    Op::ProjectApproveWorkspaceRootConfirmed,
    Op::ProjectRelocateRoot,
];

/// The two writes that bring a project's files between computers: the
/// backup of the project on the source and the copy on the destination.
/// Neither is a Details action nor a placement change, so they have their
/// own send, which carries nothing else.
const PROJECT_FILES_WRITES: [Op; 2] = [Op::BackupProjectRun, Op::ProjectFilesBring];

/// A job a Projects form may start on the paired computer it names, which
/// makes a new folder in a workspace's folder and adds it as a project,
/// and the calls that follow that job: its status, the notices that its
/// status changed, and its cancel. A job starts only while that computer
/// offers all four, so whatever it starts can be followed and stopped.
/// The GitHub reads that choose a repository for it are never among them:
/// they ask this computer's own vault.
pub const FOLDER_JOBS: [Op; 4] = [
    Op::ProjectFolderAdd,
    Op::ProjectFolderJob,
    Op::ProjectFolderJobsWatch,
    Op::ProjectFolderCancel,
];

/// Reading a job's status, or opening its notices, needs only those two
/// offered: a computer that stops offering a change still reports on the
/// jobs it runs.
pub const FOLDER_JOB_READS: [Op; 2] = [Op::ProjectFolderJob, Op::ProjectFolderJobsWatch];

impl CatalogOp {
    pub fn details_offers() -> impl Iterator<Item = Self> {
        DETAILS_OFFERS
            .iter()
            .filter_map(|&op| operation(op))
            .chain(permissions::offers())
            .chain(logins::offers())
    }

    /// Prefrontal's checked Dismiss as a paired computer's catalog lists
    /// it: a computer that predates it can't check the revision shown.
    pub fn checked_dismiss() -> Self {
        Self::question_write(Op::CoreAskDismissChecked)
    }

    pub fn question_writes() -> [Self; 3] {
        [
            Op::CoreAskDismissChecked,
            Op::CoreAskReopen,
            Op::CoreAskKeepForLater,
        ]
        .map(Self::question_write)
    }

    fn question_write(op: Op) -> Self {
        Self {
            module: paired_module(op).expect("a question goes to the computer that lists it"),
            method: op.name(),
            kind: CatalogKind::Mutate,
        }
    }

    /// Reading and deleting the history of answers, as the catalog of a
    /// paired computer whose Approvals keeps one lists them. A link's
    /// catalog names operations and not what a module declares, so these two
    /// stand for `answer-history/v1` there.
    pub fn answer_history() -> [Self; 2] {
        [
            (Op::ConsentHistory, CatalogKind::Query),
            (Op::ConsentHistoryDelete, CatalogKind::Mutate),
        ]
        .map(|(op, kind)| Self {
            module: paired_module(op).expect("a history is read on the computer that keeps it"),
            method: op.name(),
            kind,
        })
    }

    /// Reading and making the registration of this desktop's second key, as a
    /// computer lists them whose Connected Devices takes one.
    pub fn second_key() -> [Self; 2] {
        [
            (Op::CallosumTapKeyStatus, CatalogKind::Query),
            (Op::CallosumTapKeyRegister, CatalogKind::Mutate),
        ]
        .map(|(op, kind)| Self {
            module: paired_module(op).expect("a key is registered on the computer it counts on"),
            method: op.name(),
            kind,
        })
    }

    /// Restore review operations as advertised on a paired computer's link.
    pub fn automation_restore() -> [Self; 2] {
        [
            (Op::BasalFlowRestoreStatus, CatalogKind::Query),
            (Op::BasalFlowRestoreResume, CatalogKind::Mutate),
        ]
        .map(|(op, kind)| Self {
            module: op.module(),
            method: op.name(),
            kind,
        })
    }
}

pub trait PairedCatalogWatch: Send {
    /// `None` clears offers but leaves the observation open for a fresh view.
    fn next(&mut self) -> PairedFuture<'_, Option<Arc<dyn PairedCatalogView>>>;
}

/// A filtered view that can recheck requests on the session that supplied it.
/// Dispatch methods must not wait for or reuse a replacement session.
pub trait PairedCatalogView: Send + Sync {
    fn generation(&self) -> u64;
    fn offers(&self, op: CatalogOp) -> bool;
    fn provides(&self, _module: &str, _capability: &str) -> bool {
        false
    }
    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError>;
    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>>;
    fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>>;
    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>>;
}

/// The request could not run because its operation or a prerequisite was not shared.
#[derive(Debug)]
pub struct DetailsUnavailable;

impl fmt::Display for DetailsUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("paired computer does not share a required Details operation")
    }
}

impl Error for DetailsUnavailable {}

pub struct DetailsCatalogWatch {
    binding: Binding,
    watch: Option<Box<dyn PairedCatalogWatch>>,
    initial: bool,
}

impl DetailsCatalogWatch {
    /// Await offers or an unknown state on this computer binding. Dropping
    /// the watch stops observation, including when Details no longer needs it.
    pub async fn next(&mut self) -> DetailsCatalog {
        let view = match &mut self.watch {
            Some(watch) => watch.next().await,
            None if std::mem::take(&mut self.initial) => None,
            None => std::future::pending().await,
        };
        DetailsCatalog {
            binding: self.binding.clone(),
            view,
        }
    }
}

#[derive(Clone)]
pub struct DetailsCatalog {
    binding: Binding,
    view: Option<Arc<dyn PairedCatalogView>>,
}

impl DetailsCatalog {
    /// What a watch on `binding` that saw `view` gives, for tests outside
    /// this crate.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seen(binding: Binding, view: Option<Arc<dyn PairedCatalogView>>) -> Self {
        Self { binding, view }
    }

    pub fn binding_number(&self) -> u64 {
        self.binding.number
    }

    pub fn generation(&self) -> Option<u64> {
        self.view.as_ref().map(|view| view.generation())
    }

    pub fn offer(&self, current: &Binding, op: Op) -> Offer {
        match (self.view(current), operation(op)) {
            (Ok(view), Some(op)) if view.offers(op) => Offer::Shared,
            (Ok(_), Some(_)) => Offer::Absent,
            _ => Offer::Unknown,
        }
    }

    /// A capability must come from the module that offers the operation,
    /// on the same connection as the offer itself.
    pub fn provides_for(&self, current: &Binding, op: Op, capability: &str) -> bool {
        match (self.view(current), operation(op)) {
            (Ok(view), Some(op)) => view.offers(op) && view.provides(op.module, capability),
            _ => false,
        }
    }

    /// Reads a module's advertised capability on the current paired binding.
    /// This does not authorize or send a request.
    pub fn provides(&self, current: &Binding, module: &str, capability: &str) -> bool {
        self.view(current)
            .is_ok_and(|view| view.provides(module, capability))
    }

    /// Whether this paired computer offers every operation of
    /// [`FOLDER_JOBS`] with its kind, as a Projects form must see before it
    /// offers to make a folder there: `Shared` only when all four are,
    /// `Unknown` while any is unknown, as it is on another binding.
    pub fn folder_jobs(&self, current: &Binding) -> Offer {
        self.all(current, FOLDER_JOBS)
    }

    /// Whether this paired computer offers an Alfonso's configuration read,
    /// its watch and its change, each with its kind ([`CONFIGURATION`]), as
    /// Details must see before it offers to change the configuration there:
    /// `Shared` only when all three are.
    pub fn configuration(&self, current: &Binding) -> Offer {
        self.all(current, CONFIGURATION)
    }

    fn all<const N: usize>(&self, current: &Binding, ops: [Op; N]) -> Offer {
        let offers = ops.map(|op| self.offer(current, op));
        if offers.contains(&Offer::Unknown) {
            Offer::Unknown
        } else if offers.contains(&Offer::Absent) {
            Offer::Absent
        } else {
            Offer::Shared
        }
    }

    fn view(&self, binding: &Binding) -> Result<&dyn PairedCatalogView, PairedError> {
        match (&self.binding.computer, &binding.computer) {
            (
                Computer::Paired { fingerprint, link },
                Computer::Paired {
                    fingerprint: current,
                    link: active,
                },
            ) if self.binding.number == binding.number
                && fingerprint == current
                && Arc::ptr_eq(link, active) =>
            {
                self.view.as_deref().ok_or_else(detached)
            }
            _ => Err(detached()),
        }
    }

    /// Recheck prerequisites before a local send that depends on the paired
    /// holder's offers (for example Retire). This does not authorize the send.
    pub fn recheck(&self, binding: &Binding, action: Action) -> Result<(), CallError> {
        Ok(self.view(binding)?.recheck(&requirements(action)?)?)
    }

    /// Sends one step of a project or workspace change a Projects form
    /// confirmed for this paired computer, on the binding it was confirmed
    /// on. It leaves only while the computer offers `op`, every operation
    /// in `later` (the steps still to come after it) and its project
    /// listing, which shows the person what the change made.
    pub async fn place(
        &self,
        binding: &Binding,
        op: Op,
        later: &[Op],
        body: Vec<u8>,
        deadline: Duration,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, PairedError> {
        if !PLACEMENT.contains(&op) || !later.iter().all(|op| PLACEMENT.contains(op)) {
            return Err(PairedError::OperationNotShared);
        }
        let view = self.view(binding)?;
        let offer = operation_for(op, CatalogKind::Mutate)?;
        let required = [Op::ProjectsEnumerate, op]
            .iter()
            .chain(later)
            .map(|&op| operation(op).ok_or(PairedError::OperationNotShared))
            .collect::<Result<Vec<_>, _>>()?;
        view.change(offer, &required, body, deadline, cancel).await
    }

    /// The connection that listed the folder must still offer both listing
    /// and approval when it sends the request.
    pub(crate) async fn approve_folder(
        &self,
        binding: &Binding,
        op: Op,
        body: Vec<u8>,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, PairedError> {
        if !FOLDER_APPROVALS.contains(&op) {
            return Err(PairedError::OperationNotShared);
        }
        let view = self.view(binding)?;
        let offer = operation_for(op, CatalogKind::Mutate)?;
        let listing = operation_for(Op::ProjectsEnumerate, CatalogKind::Query)?;
        let deadline = operation_options(op, checked_options(), None).timeout;
        if op == Op::ProjectRelocateRoot {
            let browse = operation_for(Op::CoreFolderBrowse, CatalogKind::Query)?;
            return view
                .change(offer, &[listing, browse, offer], body, deadline, cancel)
                .await;
        }
        view.change(offer, &[listing, offer], body, deadline, cancel)
            .await
    }

    /// Sends `op`, the backup of a project on its source or the copy of its
    /// files on the destination, to the paired computer `binding` reaches,
    /// on the binding these offers were observed on. It leaves only while
    /// that computer offers `op` itself as a change and still lists its
    /// projects, as a placement change needs too, rechecked again at the
    /// link's last moment, and only once
    /// `may_send`, asked right before the request is handed to the link,
    /// says the app still wants it sent: only the app knows whether the
    /// review it was pressed in still stands. Until that hand-over `cancel`
    /// holds it back, and every [`CallError::NotSent`] it returns means it
    /// never left. After the hand-over it may have left whatever happens,
    /// unless the link says it didn't. The request is handed over once and
    /// never again here, even when engram answers `busy`, and its answer is
    /// awaited as long as engram's own wait for the receiving computer's
    /// confirmation allows ([`crate::wire::backup::CHECKED_WAIT`]).
    pub async fn send_project_files<Checked>(
        &self,
        binding: &Binding,
        (op, body): (Op, Vec<u8>),
        may_send: impl FnOnce() -> Checked,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError>
    where
        Checked: Future<Output = bool>,
    {
        if !PROJECT_FILES_WRITES.contains(&op) {
            return Err(PairedError::OperationNotShared.into());
        }
        let view = self.view(binding)?;
        let offer = operation_for(op, CatalogKind::Mutate)?;
        let listing = operation_for(Op::ProjectsEnumerate, CatalogKind::Query)?;
        if !view.offers(offer) || !view.offers(listing) {
            return Err(PairedError::OperationNotShared.into());
        }
        if cancel.cancelled() || !may_send().await || cancel.cancelled() {
            return Err(detached().into());
        }
        let deadline = operation_options(op, checked_options(), None).timeout;
        Ok(view
            .change(offer, &[listing, offer], body, deadline, cancel)
            .await?)
    }

    /// Sends a folder job's start (`ProjectFolderAdd`) or its cancel
    /// (`ProjectFolderCancel`) that a Projects form confirmed for this
    /// paired computer, on the binding it was confirmed on. It leaves only
    /// while the computer offers every operation of [`FOLDER_JOBS`] with
    /// its kind; any other operation is refused unsent.
    pub(crate) async fn folder_change(
        &self,
        binding: &Binding,
        op: Op,
        body: Vec<u8>,
        deadline: Duration,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, PairedError> {
        if !matches!(op, Op::ProjectFolderAdd | Op::ProjectFolderCancel) {
            return Err(PairedError::OperationNotShared);
        }
        let view = self.view(binding)?;
        let offer = operation_for(op, CatalogKind::Mutate)?;
        let required = catalog_ops(&FOLDER_JOBS)?;
        view.change(offer, &required, body, deadline, cancel).await
    }

    /// Reads one folder job's status from this paired computer, while it
    /// offers both the status and the notices ([`FOLDER_JOB_READS`]).
    pub(crate) async fn folder_job(
        &self,
        binding: &Binding,
        body: Vec<u8>,
        deadline: Duration,
    ) -> Result<Vec<u8>, PairedError> {
        let view = self.view(binding)?;
        let offer = operation_for(Op::ProjectFolderJob, CatalogKind::Query)?;
        view.recheck(&catalog_ops(&FOLDER_JOB_READS)?)?;
        view.call(offer, body, deadline).await
    }

    /// Opens this paired computer's folder-job notices, `params` being the
    /// request's parameters, under the same condition as [`Self::folder_job`].
    pub(crate) async fn folder_jobs_watch(
        &self,
        binding: &Binding,
        params: Vec<u8>,
        deadline: Duration,
    ) -> Result<Watch, PairedError> {
        let view = self.view(binding)?;
        let offer = operation_for(Op::ProjectFolderJobsWatch, CatalogKind::Watch)?;
        view.recheck(&catalog_ops(&FOLDER_JOB_READS)?)?;
        let stream = view.watch(offer, params, deadline).await?;
        Ok(Watch::Paired(PairedWatch::new(stream)))
    }
}

impl Binding {
    /// Observe offers on a computer binding, not on the agent binding that
    /// may change independently when an agent moves.
    pub fn details_catalog(&self) -> DetailsCatalogWatch {
        let watch = match &self.computer {
            Computer::Paired { link, .. } => link.details_catalog(),
            Computer::Here => None,
        };
        DetailsCatalogWatch {
            binding: self.clone(),
            watch,
            initial: true,
        }
    }
}

impl Conn {
    fn details_view<'a>(
        &self,
        binding: &Binding,
        catalog: &'a DetailsCatalog,
    ) -> Result<&'a dyn PairedCatalogView, PairedError> {
        match (self, &binding.computer) {
            (
                Self::Paired {
                    fingerprint, link, ..
                },
                Computer::Paired {
                    fingerprint: current,
                    link: active,
                },
            ) if fingerprint == current && Arc::ptr_eq(link, active) => catalog.view(binding),
            _ => Err(detached()),
        }
    }

    pub async fn call_details(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        op: Op,
        params: &impl serde::Serialize,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        // These reads have their own typed paths; their catalog offers do
        // not let a caller provide parameters through Details.
        if op == Op::AbilityAccessChoices || permissions::contains(op) {
            return Err(PairedError::OperationNotShared.into());
        }
        let view = self.details_view(binding, catalog)?;
        let offer = operation_for(op, CatalogKind::Query)?;
        let (_, _, body) = request(op, params);
        Ok(view.call(offer, body, options.timeout).await?)
    }

    /// Reads what one ability may reach (`ability_access.choices`) from the
    /// paired computer `binding` reaches, on the session these offers were
    /// observed on, while it still shares both the choices and the list of
    /// abilities they belong to. The read waits as long as the request
    /// allows: the computer may gather much before it answers.
    pub async fn read_ability_choices(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        request: &crate::wire::agent_details::Request,
    ) -> Result<Vec<u8>, CallError> {
        if request.op() != Op::AbilityAccessChoices {
            return Err(PairedError::OperationNotShared.into());
        }
        let view = self.details_view(binding, catalog)?;
        let choices = operation_for(Op::AbilityAccessChoices, CatalogKind::Query)?;
        let list = operation_for(Op::AbilityAccessList, CatalogKind::Query)?;
        if !view.offers(list) || !view.offers(choices) {
            return Err(PairedError::OperationNotShared.into());
        }
        Ok(view
            .call(choices, request.body(), request.options().timeout)
            .await?)
    }

    pub async fn watch_details(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        op: Op,
        params: &impl serde::Serialize,
        options: SubscribeOptions,
    ) -> Result<Watch, CallError> {
        if permissions::contains(op) {
            return Err(PairedError::OperationNotShared.into());
        }
        let view = self.details_view(binding, catalog)?;
        let offer = operation_for(op, CatalogKind::Watch)?;
        let params = serde_json::to_value(params).expect("watch params encode");
        let params = if params.is_null() {
            b"{}".to_vec()
        } else {
            serde_json::to_vec(&params).expect("watch params encode")
        };
        let stream = view
            .watch(offer, params, options.route_open_timeout)
            .await?;
        Ok(Watch::Paired(PairedWatch::new(stream)))
    }
}

impl Write {
    /// The switch and its listing must still be offered on the same session.
    /// The typed request supplies both the method and the body so a reviewed
    /// grant cannot be paired with the body of a different operation.
    pub async fn send_plugin_switch(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        request: &crate::wire::agent_details::Request,
    ) -> Result<Vec<u8>, CallError> {
        self.send_access_change(binding, catalog, request, &PLUGIN_CHANGES)
            .await
    }

    /// An ability's grant or revoke, as [`Self::send_plugin_switch`] sends a
    /// plugin's switch: only while the list, and for a grant the choices
    /// its picks came from, are still offered on the same session. Neither
    /// sends a plugin's switch, nor a plugin's switch an ability's change.
    pub async fn send_ability_change(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        request: &crate::wire::agent_details::Request,
    ) -> Result<Vec<u8>, CallError> {
        self.send_access_change(binding, catalog, request, &ABILITY_CHANGES)
            .await
    }

    /// An Alfonso's configuration change (`agent.configure`), only while the
    /// session these offers were observed on still shares its read, its
    /// watch and the change ([`CONFIGURATION`]), rechecked as it leaves. It
    /// sends nothing else, and goes nowhere a generic paired call would.
    pub async fn send_configuration_change(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        request: &crate::wire::agent_details::Request,
    ) -> Result<Vec<u8>, CallError> {
        self.send_access_change(binding, catalog, request, &CONFIGURATION_CHANGES)
            .await
    }

    /// Sends `request` when it is one of `changes`, while the session these
    /// offers were observed on shares every operation that change requires,
    /// rechecked as it leaves. It is handed over once and never again here.
    async fn send_access_change(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        request: &crate::wire::agent_details::Request,
        changes: &[AccessChange],
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        let op = request.op();
        let Some(allowed) = changes.iter().find(|allowed| allowed.change == op) else {
            return Err(PairedError::OperationNotShared.into());
        };
        let view = self.conn.details_view(binding, catalog)?;
        let change = operation_for(op, CatalogKind::Mutate)?;
        let required = catalog_ops(allowed.required)?;
        if !required.iter().all(|&op| view.offers(op)) {
            return Err(PairedError::OperationNotShared.into());
        }
        let body = request.body();
        let timeout = request.options().timeout;
        if self.retry_paired_move && op == Op::CoreAgentConfigure {
            return super::super::change_move::retry(timeout, Some(&self.cancel), |left| {
                let attempt = view.change(change, &required, body.clone(), left, &self.cancel);
                async move { Ok(attempt.await?) }
            })
            .await;
        }
        Ok(view
            .change(change, &required, body, timeout, &self.cancel)
            .await?)
    }

    /// The peer must still offer the read that supplied the choices and
    /// the change, over the same session, when the request leaves.
    pub async fn control_worker(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        params: &crate::wire::worker_control::ControlParams<'_>,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        let view = self.conn.details_view(binding, catalog)?;
        let change = operation_for(Op::CoreWorkerControl, CatalogKind::Mutate)?;
        let read = operation_for(Op::CoreWorkerControlState, CatalogKind::Query)?;
        let required = [read, change];
        view.recheck(&required)?;
        let (_, _, body) = request(Op::CoreWorkerControl, params);
        Ok(view
            .change(change, &required, body, options.timeout, &self.cancel)
            .await?)
    }

    /// Send the operation confirmed by a paired Details action. Use the current
    /// computer binding and the original review's snapshot: a required offer
    /// that was observed withdrawn needs a fresh review when it returns.
    /// The caller cancels the write when the review's other inputs change.
    pub async fn send_details(
        &self,
        binding: &Binding,
        catalog: &DetailsCatalog,
        action: Action,
        (op, body): (Op, Vec<u8>),
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        if details_write(action) != Some(op) {
            return Err(PairedError::OperationNotShared.into());
        }
        let view = self.conn.details_view(binding, catalog)?;
        let offer = operation_for(op, CatalogKind::Mutate)?;
        let required = requirements(action)?;
        Ok(view
            .change(offer, &required, body, options.timeout, &self.cancel)
            .await?)
    }
}

// Some action prerequisites are writes needed later to stop or cancel work.
// They must be shared, but they are not the operation the person confirmed.
fn details_write(action: Action) -> Option<Op> {
    match action {
        Action::ConfirmMove => Some(Op::AgentMove),
        Action::Stop => Some(Op::AgentMoveAbort),
        Action::ConfirmArchive => Some(Op::AgentArchive),
        Action::Cancel => Some(Op::AgentArchiveCancel),
        Action::Remove => Some(Op::ProjectRemoveRoot),
        Action::AddFolder => Some(Op::ProjectAddRoot),
        Action::OpenMove
        | Action::OpenArchive
        | Action::ArchiveInstead
        | Action::OpenRetire
        | Action::RetireHold
        | Action::CheckAgain(_)
        // These go over the holder's link like Reports to's change, never
        // as a confirmed Details write.
        | Action::ChangePurpose
        | Action::ChangePersona => None,
    }
}

fn operation_for(op: Op, kind: CatalogKind) -> Result<CatalogOp, PairedError> {
    operation(op)
        .filter(|op| op.kind == kind)
        .ok_or(PairedError::OperationNotShared)
}

fn catalog_ops(ops: &[Op]) -> Result<Vec<CatalogOp>, PairedError> {
    ops.iter()
        .map(|&op| operation(op).ok_or(PairedError::OperationNotShared))
        .collect()
}

pub fn requirements(action: Action) -> Result<Vec<CatalogOp>, PairedError> {
    action
        .requirements()
        .ok_or(PairedError::OperationNotShared)?
        .offers
        .iter()
        .map(|&op| operation(op).ok_or(PairedError::OperationNotShared))
        .collect()
}

fn detached() -> PairedError {
    PairedError::NotSent(PairedFailure::CannotBeReached)
}

#[cfg(test)]
mod tests;
