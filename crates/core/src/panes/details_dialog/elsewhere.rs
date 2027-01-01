//! What an Alfonso's details show and do when it lives on a paired computer.
//! What belongs to that computer is read from it over the pairing; its name
//! and avatar come from the hub, as for any Alfonso. Each row's change is
//! either sent from here or left to that computer, as [`taker`] says.

use std::borrow::Cow;

use crate::wire::{Op, Reach};

/// The holding computer, when its place gives it no name.
pub const ANOTHER_COMPUTER: &str = "another computer";

/// The computer that holds the details' Alfonso, when that isn't this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away<'a> {
    /// What that computer is called, when anything names it.
    holder: Option<Cow<'a, str>>,
    /// That computer's link hasn't answered yet, so nothing can be read
    /// from it or sent to it.
    pub waiting: bool,
}

impl<'a> Away<'a> {
    pub fn new(holder: Option<&'a str>, waiting: bool) -> Self {
        Self {
            holder: holder
                .filter(|name| !name.trim().is_empty())
                .map(Cow::Borrowed),
            waiting,
        }
    }

    /// The same with a name of its own.
    pub fn named(holder: Option<String>, waiting: bool) -> Self {
        Self {
            holder: holder.map(Cow::Owned),
            waiting,
        }
    }

    /// The holding computer's name, or "another computer".
    pub fn computer(&self) -> &str {
        self.holder.as_deref().unwrap_or(ANOTHER_COMPUTER)
    }

    /// Whether a change for it waits until that computer answers again.
    pub fn waiting(&self) -> bool {
        self.waiting
    }
}

/// What stands in the place of the setup while nobody knows whether approvals
/// are set up.
pub fn note(name: &str, away: &Away<'_>) -> String {
    let computer = away.computer();
    format!(
        "{name} lives on {computer}. What you see is read from there. A change only {computer} \
         can make says so on its row."
    )
}

pub const SET_UP: &str = "Set up approvals…";

/// A lost or pending connection is not evidence that approvals need setup.
/// Once ready, the subtitle names the holder and each action explains its check.
pub fn approval_note(
    name: &str,
    away: &Away<'_>,
    approval: super::remote_actions::Approval,
) -> Option<String> {
    use super::remote_actions::Approval;
    let computer = away.computer();
    match approval {
        Approval::Missing => Some(format!(
            "Set up approvals for {computer} to move or archive {name} or change its folders."
        )),
        Approval::Ready => None,
        Approval::Unknown => Some(note(name, away)),
    }
}

/// A change the details offer, by the row it is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Rename,
    Avatar,
    Purpose,
    Persona,
    Harness,
    /// Whom it reports to, which the Place row's Change… changes.
    ReportsTo,
    /// A move to another computer.
    Computer,
    Folders,
    Archive,
    Retire,
}

/// Where a change to an Alfonso on another computer is accepted from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taker {
    /// The hub every computer shares: the change works from here as for an
    /// Alfonso on this computer.
    Hub,
    /// The holding computer, over the pairing: the change works from here
    /// once that computer's link has answered.
    Pairing,
    /// The holding computer alone, from the app on that computer.
    Holder,
}

/// Who accepts each change to an Alfonso held on another computer, as the
/// modules that own them answered. This is the one place that says so:
/// when the holding computer comes to accept one of the holder's changes
/// from a paired app, its line moves to `Pairing`, and the row shows its
/// button again. A read the row needs must then go to the holder too
/// (`crate::wire::Op::reach`).
pub fn taker(change: Change) -> Taker {
    match change {
        // Entorhinal keeps every computer's names and avatars on the hub.
        Change::Rename | Change::Avatar => Taker::Hub,
        // Prefrontal serves these to a paired app; the check that confirms
        // a new head runs on the computer that holds the Alfonso.
        Change::Harness | Change::ReportsTo => Taker::Pairing,
        // For a paired holder these follow its offers instead
        // (`remote_actions::Action::ChangePurpose` and `ChangePersona`):
        // this line is what the row says once that computer is known not
        // to offer the change to this app.
        Change::Purpose | Change::Persona => Taker::Holder,
        // Only the computer that holds an Alfonso moves, archives or
        // retires it, and a project's folders are each computer's own.
        Change::Computer | Change::Folders | Change::Archive | Change::Retire => Taker::Holder,
    }
}

/// What a row shows where its button stands for an Alfonso on this
/// computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// Only changes sent over the pairing wait for the other computer.
    /// Changes to the shared name and avatar stay available.
    Button { enabled: bool },
    /// Words that say where the change is made, in the button's place.
    There(String),
    /// Nothing: the row's value already says where it is.
    Nothing,
}

impl Control {
    /// Whether the row draws its button, and whether it can act: `None`
    /// when it draws none.
    pub fn button(&self) -> Option<bool> {
        match self {
            Self::Button { enabled } => Some(*enabled),
            Self::There(_) | Self::Nothing => None,
        }
    }
}

/// What the row of `change` shows in its button's place; `away` is the
/// computer that holds the Alfonso, none for this one.
pub fn control(change: Change, away: Option<&Away<'_>>) -> Control {
    let Some(away) = away else {
        return Control::Button { enabled: true };
    };
    let computer = away.computer();
    match taker(change) {
        Taker::Hub => Control::Button { enabled: true },
        Taker::Pairing => Control::Button {
            enabled: !away.waiting,
        },
        Taker::Holder => match change {
            // The Computer row's value is that computer's name.
            Change::Computer => Control::Nothing,
            Change::Folders => Control::There(format!("Change these on {computer}")),
            Change::Archive => Control::There(format!("Archive it on {computer}")),
            Change::Retire => Control::There(format!("Retire it on {computer}")),
            _ => Control::There(format!("Change this on {computer}")),
        },
    }
}

/// The Folders row's words: a project's folders are each computer's own,
/// so this computer's are never shown for an Alfonso held on another.
pub fn folders(away: &Away<'_>) -> String {
    format!("Its folders are on {}.", away.computer())
}

/// What the Flows tab of the page showing what an Alfonso is made of says
/// in place of its flows while the pairing doesn't offer the holding
/// computer's list of them: what a read it doesn't share says.
pub fn flows(away: &Away<'_>) -> String {
    crate::wire::not_shared(away.holder.as_deref())
}

/// Under the Place row's tree, before a press on Change…: the check that
/// confirms a new head is passed on the holding computer.
pub fn confirm_there(away: &Away<'_>) -> String {
    format!(
        "For a change of whom it reports to, you verify it\u{2019}s you on {}, not on this computer.",
        away.computer()
    )
}

/// What the Place row says while a change waits for that check.
pub fn confirming(away: &Away<'_>) -> String {
    format!("Verify it\u{2019}s you on {} to continue.", away.computer())
}

/// Where one of the details' calls about an Alfonso on another computer
/// goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Over the pairing, to the computer that holds it.
    Holder,
    /// To this computer: the hub's names and avatars, the project's memory
    /// pack, or a move this computer started.
    Here,
    /// Nowhere: the answer would be this computer's own, not the Alfonso's.
    Nowhere,
}

pub fn route(op: Op) -> Route {
    match op {
        // The hub keeps every computer's names and avatars, and a project's
        // memory pack is the same on each.
        Op::AgentRename | Op::AgentSetAvatar | Op::ProjectGetPack => Route::Here,
        // A move this computer started stays its own after the other
        // computer has taken the Alfonso, and the details follow it to its
        // end. Starting a move, or listing where one could go, is the
        // holding computer's alone.
        Op::AgentMoves | Op::AgentMoveStatus | Op::AgentMoveAbort => Route::Here,
        // A hire proposal belongs to the computer that filed it, even
        // after the proposing Alfonso moves. Details cannot pick that route.
        Op::CoreAgentHire | Op::CoreChatHosts => Route::Nowhere,
        // A quick session belongs to its own computer, independent of the
        // Fonso selected in Details.
        Op::CoreSessionOpen
        | Op::CoreSessionList
        | Op::CoreSessionWatch
        | Op::CoreSessionDelete
        | Op::CoreSessionRename
        | Op::CoreSessionSetModel
        | Op::CoreSessionModelChangeCosts
        | Op::CoreSessionPersonas
        | Op::CoreSessionSetPersonas => Route::Nowhere,
        // An Alfonso's purpose and persona, and the personas it may take,
        // are read and changed on the computer that holds it, which offers
        // them to a paired app. The hire form reads its own list of
        // personas from the computer it names, never through here.
        Op::CoreAgentSetPurpose
        | Op::CoreAgentSetPersona
        | Op::CoreAgentPersonaChoices
        | Op::CorePersonaSaveForAgent => Route::Holder,
        // Persona authoring names its computer explicitly. The instructions
        // editor uses the link it opened on for these supporting calls, not
        // whichever computer Details happens to be showing later.
        Op::CorePersonaList
        | Op::CorePersonaListWatch
        | Op::CorePersonaRead
        | Op::CorePersonaRequestStatus
        | Op::CorePersonaSave
        | Op::CorePersonaDelete
        | Op::CorePersonaPreview
        | Op::CorePersonaPublishPrepare => Route::Nowhere,
        // A Projects form chooses a computer explicitly. These changes
        // never follow the Alfonso selected in Details.
        Op::ProjectRegister
        | Op::ProjectRemovePreview
        | Op::ProjectRemove
        | Op::CoreProjectRemovalReview
        | Op::CoreProjectRemovalStatus
        | Op::OccipitalRemovalPreview
        | Op::OccipitalRemovalStatus
        | Op::McProjectRemovalReview
        | Op::McProjectRemovalStatus
        | Op::WorkspaceRemovePreview
        | Op::WorkspaceRemove
        | Op::ProjectAssignWorkspace
        | Op::ProjectSetWorkspaceRoot
        | Op::ProjectApproveRootConfirmed
        | Op::ProjectRelocateRoot
        | Op::ProjectApproveWorkspaceRootConfirmed
        | Op::ProjectFolderAdd
        | Op::ProjectFolderJob
        | Op::ProjectFolderJobsWatch
        | Op::ProjectFolderCancel => Route::Nowhere,
        // Bringing a project's files reads, previews, backs up and copies on
        // the computers a project's own page names, never on the computer
        // that holds the Alfonso the details show.
        Op::BackupComputers
        | Op::BackupProjectRun
        | Op::ProjectFilesSources
        | Op::ProjectFilesPreview
        | Op::ProjectFilesBring => Route::Nowhere,
        // Backup & Restore asks each paired computer how its own backup
        // stands and turns it on there; Details has no part in it.
        Op::BackupOverview
        | Op::BackupOverviewWatch
        | Op::BackupEnable
        | Op::BackupJoin
        | Op::BackupEnableCancel => Route::Nowhere,
        // Computers names the paired computer whose chat programs it reads.
        Op::HarnessStatus => Route::Nowhere,
        // The Permissions page asks every computer for its own answers, and
        // the question before a deletion names the computer.
        Op::ConsentHistory | Op::ConsentHistoryDelete => Route::Nowhere,
        // Sign-ins & keys reads and changes a login on the computer that keeps
        // it; Details has no part in it.
        Op::ConnectorsList
        | Op::VaultManageLogout
        | Op::VaultManageRemove
        | Op::VaultManageReactivate
        | Op::VaultManageSetPlan
        | Op::VaultManageClearCondition => Route::Nowhere,
        // The Flows page names the computer whose automations it reads and
        // changes; Details sends none of these by the Fonso it shows.
        Op::BasalFlowOverview
        | Op::BasalFlowOverviewWatch
        | Op::BasalFlowDetails
        | Op::BasalFlowUninstall
        | Op::BasalFlowDisable
        | Op::BasalFlowEnable
        | Op::BasalFlowTemplates
        | Op::BasalFlowRestoreStatus
        | Op::BasalFlowRestoreResume => Route::Nowhere,
        // A Catalog review names the computer it approves on; Details
        // never sends one to the computer that holds the Alfonso.
        Op::CatalogReviewPrepare
        | Op::CatalogReviewGet
        | Op::CatalogReviewPickedGrants
        | Op::CatalogReviewSource
        | Op::CatalogReviewCompare
        | Op::CatalogReviewApply
        | Op::CatalogReviewStatus => Route::Nowhere,
        // The automatic updates switch is changed from this computer only,
        // never on behalf of the computer that holds the Alfonso.
        Op::CatalogAutoUpdatesSet => Route::Nowhere,
        // A release folder is previewed and published on the computer that
        // prepared it, never on the computer holding the Alfonso, and so is
        // the list of publishers it may be published under read.
        Op::CatalogPreviewRelease | Op::CatalogPublishRelease | Op::CatalogPublishableScopes => {
            Route::Nowhere
        }
        // Transport permission does not make these available in the live
        // dialog. Its callers do not yet distinguish holder from origin.
        Op::AgentMove
        | Op::AgentArchiveTargets
        | Op::AgentArchive
        | Op::AgentArchiveStatus
        | Op::AgentArchiveWatch
        | Op::AgentArchiveCancel
        | Op::CoreAgentOpenWork
        | Op::ProjectsEnumerate
        | Op::ProjectResolve
        | Op::ProjectRemoveRoot
        // The folder picker reads the holder's folders over the holder's
        // own link with its offers, and its one Add goes as a confirmed
        // change: neither is a call any other row may make.
        | Op::CoreFolderBrowse
        | Op::ProjectAddRoot => Route::Nowhere,
        // The plan-change view follows, reads and applies a paired
        // Alfonso's waiting plan over the holder's link itself; the details
        // dialog sends none of the three.
        Op::CoreFleetStatusWatch | Op::CoreRunnerHeadPendingChanges | Op::CoreRunnerHeadFlush => {
            Route::Nowhere
        }
        _ if op.reach() == Reach::Holder => Route::Holder,
        _ => Route::Nowhere,
    }
}

/// Whether the answer to one of the details' reads belongs to the computer
/// the Alfonso was read through when it was asked: one that lands after it
/// is read through another is dropped, and the read is made again there.
/// A move this computer started is its own on both sides of the handover,
/// and the project's memory pack, the flow templates and this computer's
/// archives aren't the Alfonso's.
pub fn bound_read(op: Op) -> bool {
    !matches!(
        op,
        Op::AgentMoves
            | Op::AgentMoveStatus
            | Op::ProjectGetPack
            | Op::BasalFlowTemplates
            | Op::ArchiveList
    )
}

#[cfg(test)]
mod tests;
