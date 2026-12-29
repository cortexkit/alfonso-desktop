//! Adding a project or a workspace on a paired computer from a Projects
//! form, and changing a workspace's folder there: what the form's Computer
//! choice says of each computer, the head of the folder browser a form
//! opens on a paired computer, and the words of every outcome. Nothing
//! here reads or sends; the app feeds in what it holds.
//!
//! The words name the project, the workspace and the computer by the plain
//! names the person reviewed. A request that succeeded never claims a
//! folder's approval, and a change with confirmed steps never says that
//! nothing was changed.

use crate::panes::details_dialog::remote_actions::Offer;
use crate::wire::Op;
use crate::wire::projects::{ApprovalState, Failure, PairedRefusal, Pending};

pub mod approval;

/// Where a paired computer's link stands, as the Computer choice reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// No link and none coming: the computer isn't offered.
    None,
    /// Its link is on its way.
    NotYet,
    Ready,
}

/// What the Computer choice says of a paired computer it lists. The first
/// state that holds, in the order below, is the one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Its link isn't ready yet.
    Away,
    /// It hasn't said yet which changes it shares.
    Checking,
    /// It doesn't share its list of projects.
    NotShared,
    /// It doesn't share adding a project.
    NoProjects,
    /// In the New workspace form only: it doesn't share making a workspace.
    NoWorkspaces,
    /// It can be picked.
    Ready,
}

impl Entry {
    /// What the choice says of a computer whose link stands at `link` and
    /// that shares each operation as `offer` says, in the New workspace form
    /// when `workspace`. `None` for a computer with no link, which isn't
    /// listed.
    pub fn of(link: Link, offer: impl Fn(Op) -> Offer, workspace: bool) -> Option<Self> {
        let mut needed = vec![
            (Op::ProjectsEnumerate, Self::NotShared),
            (Op::ProjectRegister, Self::NoProjects),
        ];
        if workspace {
            needed.push((Op::ProjectAssignWorkspace, Self::NoWorkspaces));
        }
        Some(match link {
            Link::None => return None,
            Link::NotYet => Self::Away,
            Link::Ready => {
                let offers: Vec<(Offer, Self)> = needed
                    .into_iter()
                    .map(|(op, missing)| (offer(op), missing))
                    .collect();
                if offers.iter().any(|(offer, _)| *offer == Offer::Unknown) {
                    Self::Checking
                } else {
                    offers
                        .into_iter()
                        .find(|(offer, _)| *offer == Offer::Absent)
                        .map_or(Self::Ready, |(_, missing)| missing)
                }
            }
        })
    }

    /// The choice's words for the computer labelled `label`, which say why
    /// it can't be picked, so a screen reader speaks the reason too.
    pub fn words(self, label: &str) -> String {
        match self {
            Self::Away => format!("{label} (away)"),
            Self::Checking => format!("{label} \u{b7} Checking\u{2026}"),
            Self::NotShared => format!("{label} \u{b7} Folders not shared"),
            Self::NoProjects => format!("{label} \u{b7} Can\u{2019}t add projects"),
            Self::NoWorkspaces => format!("{label} \u{b7} Can\u{2019}t add workspaces"),
            Self::Ready => label.to_owned(),
        }
    }
}

/// The words of a picked computer the choice can no longer offer: its
/// pairing or link is gone, or it can no longer be told apart. It stays
/// picked, by the label it was picked under.
pub fn unavailable(label: &str) -> String {
    format!("{label} \u{b7} Unavailable")
}

/// The Computer choice's label beside it.
pub const COMPUTER: &str = "Computer";

/// What a form says while the picked computer's list of projects is read.
pub const READING_FOLDERS: &str = "Reading folders\u{2026}";
/// Why Choose… is disabled when the picked computer doesn't share its
/// folders: a project without a folder can still be added.
pub const NO_BROWSING: &str = "Folder browsing isn\u{2019}t shared.";
/// Why a new workspace's Choose… is disabled when the picked computer
/// doesn't share setting a workspace's folder: the workspace can still be
/// made without one.
pub const NO_WORKSPACE_FOLDER: &str = "Can\u{2019}t set a workspace folder.";
/// Where a paired computer's project gets its kind: there, once it is made.
pub const KIND_LATER: &str = "Choose a kind after adding the project.";

/// The workspace a new project goes in isn't on the picked computer.
pub fn workspace_missing(computer: &str) -> String {
    format!("This workspace isn\u{2019}t on {computer}.")
}

pub fn add_missing_workspace(computer: &str) -> String {
    format!("Add a workspace on {computer}…")
}

/// The folder browser's title, which names the computer it browses.
pub fn browse_title(computer: &str) -> String {
    format!("Choose a folder on {computer}")
}

/// The browser's button that takes the open folder.
pub const CHOOSE_THIS: &str = "Choose this folder";

/// What a folder is chosen for, as the line under the browser's title says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose<'a> {
    /// A new project's folder, in the workspace named, when there is one.
    NewProject(Option<&'a str>),
    /// The folder of a new workspace, by the name typed so far.
    NewWorkspace(Option<&'a str>),
    /// The folder of a new workspace's first project.
    FirstProject(Option<&'a str>),
    /// Another folder for an existing workspace.
    Workspace(&'a str),
}

impl Purpose<'_> {
    pub fn words(self) -> String {
        fn named(name: Option<&str>) -> Option<&str> {
            name.map(str::trim).filter(|name| !name.is_empty())
        }
        match self {
            Self::NewProject(workspace) => match named(workspace) {
                Some(workspace) => format!("New project in {workspace}"),
                None => "New project".into(),
            },
            Self::NewWorkspace(workspace) => match named(workspace) {
                Some(workspace) => format!("Folder for {workspace}"),
                None => "Folder for the new workspace".into(),
            },
            Self::FirstProject(workspace) => match named(workspace) {
                Some(workspace) => format!("First project in {workspace}"),
                None => "First project in the new workspace".into(),
            },
            Self::Workspace(workspace) => format!("Workspace folder for {workspace}"),
        }
    }
}

/// The last button of a paired workspace folder's review, setting the
/// folder chosen or clearing it.
pub const USE_THIS: &str = "Use this folder\u{2026}";
pub const USE_NONE: &str = "Use no folder\u{2026}";
/// What clearing a workspace's folder leaves, under its review.
pub const CLEAR_NOTE: &str = "The workspace keeps its projects. Nothing on disk is deleted.";

/// The paired workspace folder a review was made on is no longer what the
/// computer lists: nothing was sent, and the change needs a new review.
pub fn folder_changed(computer: &str) -> String {
    format!("The folder on {computer} changed. Review it again.")
}

/// A change made on a paired computer, by the plain names the person
/// reviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// A new project, in an existing workspace.
    Project { project: &'a str },
    /// A new workspace with its first project, and the folder of its own
    /// when one was chosen.
    Workspace {
        workspace: &'a str,
        project: &'a str,
    },
    /// An existing workspace's folder, set to another folder or cleared.
    Folder { workspace: &'a str, set: bool },
}

impl Change<'_> {
    /// The words for the whole change done on `computer`. When a reply
    /// confirmed a folder still waits for approval there, they say so.
    pub fn done(self, computer: &str, awaits_approval: bool) -> String {
        let done = match self {
            Self::Project { project } => format!("Added {project} on {computer}."),
            Self::Workspace { workspace, project } => {
                format!("Added workspace {workspace} with {project} on {computer}.")
            }
            Self::Folder {
                workspace,
                set: true,
            } => {
                format!("Changed the folder for {workspace} on {computer}.")
            }
            Self::Folder {
                workspace,
                set: false,
            } => format!("Cleared the folder for {workspace} on {computer}."),
        };
        if awaits_approval {
            format!("{done} {}", awaits(computer))
        } else {
            done
        }
    }

    /// What the steps confirmed before a problem already did on `computer`,
    /// said once before it: `confirmed` is the operation of each confirmed
    /// step. Nothing before the project was added, and nothing for an
    /// existing workspace's folder.
    pub fn prefix(self, confirmed: &[Op], computer: &str) -> Option<String> {
        let (workspace, project) = match self {
            Self::Project { project } => (None, project),
            Self::Workspace { workspace, project } => (Some(workspace), project),
            Self::Folder { .. } => return None,
        };
        if let Some(workspace) = workspace
            && confirmed.contains(&Op::ProjectAssignWorkspace)
        {
            return Some(format!(
                "Added workspace {workspace} with {project} on {computer}."
            ));
        }
        confirmed
            .contains(&Op::ProjectRegister)
            .then(|| format!("Added {project} on {computer}."))
    }

    /// The words for the step `step` that `computer` refused, with the
    /// reason when one is known.
    pub fn refused(self, step: Op, computer: &str, refusal: &PairedRefusal) -> String {
        let refused = match (self, step) {
            (Self::Project { project } | Self::Workspace { project, .. }, Op::ProjectRegister) => {
                format!("Couldn\u{2019}t add {project} on {computer}.")
            }
            (Self::Workspace { workspace, .. }, Op::ProjectAssignWorkspace) => {
                format!("Couldn\u{2019}t create workspace {workspace} on {computer}.")
            }
            (Self::Workspace { workspace, .. } | Self::Folder { workspace, .. }, _) => {
                format!("Couldn\u{2019}t change the folder for {workspace} on {computer}.")
            }
            (Self::Project { project }, _) => {
                format!("Couldn\u{2019}t add {project} on {computer}.")
            }
        };
        match reason(step, computer, refusal) {
            Some(reason) => format!("{refused} {reason}"),
            None => refused,
        }
    }

    /// The words for the step `step`, sent to `computer`, whose answer
    /// never came or couldn't be read: it may have been made.
    pub fn uncertain(self, step: Op, computer: &str) -> String {
        match (self, step) {
            (Self::Project { project } | Self::Workspace { project, .. }, Op::ProjectRegister) => {
                format!("{computer} didn\u{2019}t confirm whether {project} was added.")
            }
            (Self::Workspace { workspace, .. }, Op::ProjectAssignWorkspace) => {
                format!(
                    "{computer} didn\u{2019}t confirm whether workspace {workspace} was created."
                )
            }
            (Self::Workspace { workspace, .. } | Self::Folder { workspace, .. }, _) => {
                format!(
                    "{computer} didn\u{2019}t confirm whether the folder for {workspace} changed."
                )
            }
            (Self::Project { project }, _) => {
                format!("{computer} didn\u{2019}t confirm whether {project} was added.")
            }
        }
    }
}

/// A step that never left, because the computer's link or an operation
/// the change needs was gone. The computer refused nothing.
pub fn unsent(computer: &str) -> String {
    format!("Couldn\u{2019}t send the change to {computer}.")
}

/// After a project's add went unanswered, its list shows the project with
/// another name or in another workspace than reviewed.
pub fn different_details(computer: &str) -> String {
    format!("This project has different details on {computer}. Cancel and check the project.")
}

/// The pairing was replaced, or an operation the rest of the change needs
/// was withdrawn: what is left of it is dropped.
pub fn cannot_continue(computer: &str) -> String {
    format!("This change can\u{2019}t continue on {computer}. Cancel and check what was added.")
}

/// A folder a change set still waits for approval there.
pub fn awaits(computer: &str) -> String {
    format!("The folder still needs approval on {computer}.")
}

/// Whether a reply that confirmed one of `pending`'s steps said a folder
/// it set still waits for approval: the project's folder in the add's
/// reply, or the workspace's in the folder step's. A reply that says
/// nothing of approval says nothing here either.
pub fn awaits_approval(pending: &Pending) -> bool {
    project_awaits_approval(pending)
        || pending
            .workspace_root()
            .and_then(|reply| reply.approval.as_ref())
            .is_some_and(|approval| approval.state == ApprovalState::Unapproved)
}

/// A project hire needs approval of the project's folder, not the workspace's.
pub fn project_awaits_approval(pending: &Pending) -> bool {
    pending.registered().is_some_and(|registered| {
        registered
            .folder_approvals
            .iter()
            .flatten()
            .any(|folder| folder.state == ApprovalState::Unapproved)
    })
}

/// `computer` had no way to ask the person, as when no approval key is set up
/// there (`missing_key`).
pub fn cannot_confirm(computer: &str, missing_key: bool) -> String {
    if missing_key {
        format!("Set up approvals for {computer} in Computers.")
    } else {
        format!("{computer} couldn\u{2019}t verify it\u{2019}s you.")
    }
}

/// Why `computer` refused a step, where the refusal says something the
/// person can act on. An unknown code adds nothing.
fn reason(step: Op, computer: &str, refusal: &PairedRefusal) -> Option<String> {
    let Failure::Refusal(code) = &refusal.failure else {
        return None;
    };
    Some(match code.as_str() {
        "operator_declined" => "Verifying it\u{2019}s you didn\u{2019}t complete.".into(),
        "operator_presence_unavailable" => cannot_confirm(computer, refusal.missing_key),
        "write_not_permitted" => "This change isn\u{2019}t allowed from here.".into(),
        // The words this computer's own refusals of the same step use,
        // where they say only what this step was about.
        "root_conflict" | "repository_owned" if step == Op::ProjectRegister => {
            refusal.failure.words().into()
        }
        "workspace_conflict" if step == Op::ProjectAssignWorkspace => {
            refusal.failure.words().into()
        }
        "root_not_found" | "not_absolute" | "not_a_directory"
            if matches!(step, Op::ProjectRegister | Op::ProjectSetWorkspaceRoot) =>
        {
            refusal.failure.words().into()
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
