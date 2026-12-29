//! What each change and read of a Fonso's Details needs of the computer it
//! goes to: which operations, and which computer's catalog has to share
//! them. Availability never authorizes a send; a confirmed change still has
//! to pass the input gate.

use crate::wire::Op;

pub mod destinations;

use destinations::Purpose;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenMove,
    ConfirmMove,
    /// Of a move that a paired computer leaves. Trying a stuck stop again isn't
    /// here: that computer takes it only from its own app.
    Stop,
    OpenArchive,
    ConfirmArchive,
    Cancel,
    ArchiveInstead,
    OpenRetire,
    RetireHold,
    Remove,
    AddFolder,
    CheckAgain(Check),
    /// The Purpose row's Change… and its editor's Save, for an Alfonso a
    /// paired computer holds: the editor opens and the change goes to that
    /// computer, through the input gate like Reports to's change, with no
    /// confirmation asked there.
    ChangePurpose,
    /// The Persona row's Change… and the persona browser's changes: the
    /// holder's list of personas is read there, and the change goes there.
    ChangePersona,
}

impl Action {
    /// The caller checks this same set on the selected link before dispatch.
    pub fn requirements(self) -> Option<Requirements> {
        use Catalog::*;
        use Op::*;
        let (catalog, offers, approval): (_, &'static [Op], _) = match self {
            Self::OpenMove | Self::ConfirmMove => (
                Holder,
                &[
                    AgentArchiveTargets,
                    AgentMove,
                    AgentMoves,
                    AgentMoveStatus,
                    AgentMoveAbort,
                ],
                true,
            ),
            Self::Stop => (Origin, &[AgentMoveAbort], true),
            Self::OpenArchive | Self::ConfirmArchive | Self::ArchiveInstead => (
                Holder,
                &[
                    AgentArchiveTargets,
                    AgentArchive,
                    AgentArchiveStatus,
                    AgentArchiveWatch,
                    AgentArchiveCancel,
                    CoreAgentOpenWork,
                ],
                true,
            ),
            Self::Cancel => (Origin, &[AgentArchiveCancel], true),
            Self::OpenRetire | Self::RetireHold => (Holder, &[CoreAgentOpenWork], false),
            Self::Remove => (
                Holder,
                &[
                    ProjectsEnumerate,
                    ProjectResolve,
                    ProjectRemoveRoot,
                    CoreAgentDetails,
                ],
                true,
            ),
            // Opening the picker and its one confirmed Add both need the
            // holder's list of projects (to know the project's folders),
            // its folders-only listing and the add itself, on the same
            // link, with approvals ready to confirm the add here.
            Self::AddFolder => (
                Holder,
                &[ProjectsEnumerate, CoreFolderBrowse, ProjectAddRoot],
                true,
            ),
            Self::CheckAgain(check) => {
                let (offers, purpose) = check.read();
                let catalog = match destinations::target(offers[0], purpose) {
                    destinations::Target::Holder => Holder,
                    destinations::Target::Origin => Origin,
                    destinations::Target::Here | destinations::Target::Nowhere => return None,
                };
                (catalog, offers, false)
            }
            Self::ChangePurpose => (Holder, &[CoreAgentSetPurpose], false),
            // The browser lists the holder's personas before it can change
            // one, so it needs both.
            Self::ChangePersona => (
                Holder,
                &[CoreAgentPersonaChoices, CoreAgentSetPersona],
                false,
            ),
        };
        Some(Requirements {
            catalog,
            offers,
            approval,
        })
    }

    /// Whether this action's press sends a change that the paired computer
    /// may confirm with the person here first, so the press waits for that
    /// computer's presence request. Opening a confirmation sends nothing,
    /// and a retirement goes through this computer's own registry.
    pub fn asks_presence(self) -> bool {
        matches!(
            self,
            Self::ConfirmMove
                | Self::Stop
                | Self::ConfirmArchive
                | Self::ArchiveInstead
                | Self::Cancel
                | Self::Remove
                | Self::AddFolder
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Targets,
    WorkPreview,
    Folders,
    WorkingFolder,
    Resolve,
    Cleanup,
    FolderRefresh,
    /// The folder picker's read of the paired holder's folders.
    Browse,
}

impl Check {
    pub fn call(self) -> (Op, Purpose) {
        let (&[op], purpose) = self.read();
        (op, purpose)
    }

    fn read(self) -> (&'static [Op; 1], Purpose) {
        use Op::*;
        use Purpose::*;
        match self {
            Self::Targets => (&[AgentArchiveTargets], Current),
            Self::WorkPreview => (&[CoreAgentOpenWork], BeforeWrite),
            Self::Folders => (&[ProjectsEnumerate], BeforeWrite),
            Self::WorkingFolder => (&[CoreAgentDetails], Current),
            Self::Resolve => (&[ProjectResolve], Current),
            Self::Cleanup => (&[CoreAgentOpenWork], AfterWrite),
            Self::FolderRefresh => (&[ProjectsEnumerate], AfterWrite),
            Self::Browse => (&[CoreFolderBrowse], Current),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Catalog {
    Holder,
    Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Requirements {
    pub catalog: Catalog,
    pub offers: &'static [Op],
    pub approval: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Shared,
    Absent,
    Unknown,
}

/// Stable pair identity, not a connection generation or a display name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pair {
    pub member: String,
    pub fingerprint: String,
    pub pairing_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ConflictKey {
    /// Move, archive, retire, abort and cancel share the agent's origin key.
    Agent { origin: Pair, agent: String },
    /// Root text is the holder's exact listed entry, not a viewer-local path.
    Root {
        holder: Pair,
        project: String,
        root: String,
    },
}

impl Action {
    /// The key another attempt must not hold for this action to go ahead,
    /// on the pair whose catalog the action needs (the holder, or the
    /// operation's starting computer for Stop, Try again and Cancel). Remove
    /// and Add folder need the project and the exact folder, as the holder
    /// spells it, and share one key for it: a removal and an addition of
    /// the same folder never cross. Check again has none.
    pub fn conflict_key(
        self,
        pair: &Pair,
        agent: &str,
        root: Option<(&str, &str)>,
    ) -> Option<ConflictKey> {
        match self {
            // Neither the checks nor a purpose or persona change is tracked
            // with the changes in flight: those changes go straight to the
            // holder from the press, as Reports to's does.
            Self::CheckAgain(_) | Self::ChangePurpose | Self::ChangePersona => None,
            Self::Remove | Self::AddFolder => root.map(|(project, root)| ConflictKey::Root {
                holder: pair.clone(),
                project: project.to_owned(),
                root: root.to_owned(),
            }),
            _ => Some(ConflictKey::Agent {
                origin: pair.clone(),
                agent: agent.to_owned(),
            }),
        }
    }
}
