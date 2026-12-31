//! Where a project hire's first chat starts: the hire form's Starts in row,
//! which takes the place of Works in on a hire into a project, and the same
//! row on a head's proposal card.
//!
//! The chat starts in one of the project's folders on this computer, as the
//! registry lists them; the choice doesn't change which folders the project
//! lets the Alfonso use. The form holds the folder by its path, exactly as
//! the registry spells it, never by its place in the list. A list that
//! changes order keeps the choice, and one that loses the chosen folder keeps
//! the old path in sight and stops Hire until the person chooses another:
//! nothing ever picks another folder in its place. The path goes in the hire
//! as `start_folder`, the first folder's too, so the chat starts where the
//! person saw it would even if the order changes before Prefrontal reads it.
//!
//! A project made with no folder starts in a private folder Prefrontal
//! makes, and its hire names none; a workspace head keeps its Works in row
//! and names none either. A list that hasn't been read is never taken for a
//! project with no folders.
//!
//! Paths are compared as the text they are, whatever the system: the app
//! never resolves, folds the case of, or sorts a path, which may belong to
//! a computer with other rules than its own.

use std::collections::BTreeMap;

use super::{Form, Place};
use crate::wire::hire::Placement;
use crate::wire::projects::{Approval, ApprovalState, Listing, PairedListing, Project};

pub const STARTS_IN: &str = "Starts in";
/// The value of a project made with no folder.
pub const PRIVATE: &str = "A private folder";
pub const NO_FOLDERS: &str = "This project has no folders.";
pub const ONLY_FOLDER: &str = "The project\u{2019}s only folder.";
/// Under a chosen folder the registry no longer lists.
pub const GONE: &str = "This folder is no longer in the project. Choose another.";
pub const READING: &str = "Reading folders\u{2026}";
pub const UNREAD: &str = "The project\u{2019}s folders can\u{2019}t be read right now.";
/// The chat starts on this computer, so it needs a folder here. A Fonso that
/// has one can move to another computer afterwards.
pub const NONE_HERE: &str = "This project has no folder on this computer. Add one in Projects & Workspaces, then hire here. You can move the Fonso to another computer later.";
/// Why Hire waits while the folders are open to choose from. The open list
/// itself asks for a choice, so the form's note leaves these words out.
pub const CHOOSING: &str = "Choose the folder the chat starts in.";
/// Beside the first folder in the list: the one an ordinary hire starts in.
pub const DEFAULT: &str = "Default";

pub const CHECKING: &str = "Checking folders…";
pub const CHECK_EXPIRED: &str = "The check expired. Try again.";
const PAIRED_COMPUTER: &str = "the paired computer";
const PAIRED_BLOCKED: &str = "Check where the Fonso starts.";

/// A named target and its usable folders from one enumeration of the issuing
/// computer. An unavailable target never supplies a name from another row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedPlacement {
    target: Placement,
    frozen: Option<String>,
    name: Option<String>,
    roots: PairedRoots,
    missing: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PairedRoots {
    Unavailable,
    Private,
    Project(Vec<String>),
    Workspace(Option<String>),
}

fn approved(approval: Option<&Approval>) -> bool {
    approval.is_some_and(|approval| approval.state == ApprovalState::Approved)
}

fn project_roots(project: &Project, frozen: Option<&str>) -> Option<PairedRoots> {
    if project.without_folder() {
        return (frozen.is_none()
            && project.roots.as_ref().is_none_or(Vec::is_empty)
            && project.root_records.as_ref().is_none_or(Vec::is_empty))
        .then_some(PairedRoots::Private);
    }
    let mut records = BTreeMap::new();
    for record in project.root_records.as_ref()? {
        if record.root.trim().is_empty()
            || records
                .insert(record.root.as_str(), approved(record.approval.as_ref()))
                .is_some()
        {
            return None;
        }
    }
    let mut folders = Vec::new();
    for path in project.roots.as_ref()? {
        // Removing the matching record also rejects a root listed twice.
        if records.remove(path.as_str())? {
            folders.push(path.clone());
        }
    }
    records.is_empty().then_some(PairedRoots::Project(folders))
}

/// How many folders of a project a paired computer's list names, and
/// whether one of them is approved there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ThereFolders {
    pub(super) count: usize,
    pub(super) approved: bool,
    pub(super) missing: Option<&'static str>,
}

/// `project`'s folders in `listing`, read as strictly as the form reads
/// them once that computer is chosen: a project listed twice, or whose row
/// contradicts itself, has none to use.
pub(super) fn listed_folders(listing: &Listing, project: &str) -> ThereFolders {
    let mut rows = listing
        .projects
        .iter()
        .flatten()
        .filter(|row| row.id() == Some(project));
    let row = match (rows.next(), rows.next()) {
        (Some(row), None) if !row.name.trim().is_empty() => Some(row),
        _ => None,
    };
    match row.and_then(|row| project_roots(row, None)) {
        Some(PairedRoots::Project(approved)) => ThereFolders {
            count: row.and_then(|row| row.roots.as_ref()).map_or(0, Vec::len),
            approved: !approved.is_empty(),
            missing: row.and_then(super::super::projects::missing_folder_summary),
        },
        _ => ThereFolders {
            count: 0,
            approved: false,
            missing: None,
        },
    }
}

impl PairedPlacement {
    /// Validates only the exact proposed target. Only an explicit approval
    /// enables a folder, whether or not its approval has a sequence number.
    pub fn from_listing(listing: &PairedListing, target: &Placement, frozen: Option<&str>) -> Self {
        let mut place = Self {
            target: target.clone(),
            frozen: frozen.map(str::to_owned),
            name: None,
            roots: PairedRoots::Unavailable,
            missing: Vec::new(),
        };
        match target {
            Placement::Head { project } | Placement::Hire { project } => {
                if let Some(row) = listing
                    .project(project)
                    .filter(|row| !row.name.trim().is_empty())
                {
                    place.name = Some(row.name.clone());
                    if let Some(roots) = project_roots(&row, frozen) {
                        place.missing = super::super::projects::folders(&row)
                            .into_iter()
                            .filter(super::super::projects::Folder::missing)
                            .map(|folder| folder.path.to_owned())
                            .collect();
                        place.roots = roots;
                    }
                }
            }
            Placement::Cto {
                workspace,
                reports_to: None,
            } => {
                if let Some(row) = listing
                    .workspace(workspace)
                    .filter(|row| !row.name.trim().is_empty())
                {
                    place.name = Some(row.name);
                    let root = row.root.flatten().filter(|root| !root.trim().is_empty());
                    if !root
                        .as_deref()
                        .zip(frozen)
                        .is_some_and(|(root, frozen)| root != frozen)
                    {
                        place.roots = PairedRoots::Workspace(
                            root.filter(|_| approved(row.approval.as_ref())),
                        );
                    }
                }
            }
            Placement::Cto { .. } => {}
        }
        place
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// A proposal card keeps its frozen text even when the changed form
    /// cannot use that path. It never picks a default project root.
    pub fn proposed_folder(&self) -> Option<&str> {
        self.frozen.as_deref().or(match &self.roots {
            PairedRoots::Private => Some(PRIVATE),
            PairedRoots::Workspace(root) => root.as_deref(),
            _ => None,
        })
    }

    fn folders(&self) -> &[String] {
        match &self.roots {
            PairedRoots::Project(folders) => folders,
            _ => &[],
        }
    }
}

/// What happened to the paired form's current folder read. The caller
/// delivers only answers for the still-current connection and opening.
#[derive(Debug)]
pub enum PairedFolderRead {
    Reading,
    Checking,
    Expired,
    Unread,
    Read(PairedPlacement),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedStatus {
    Reading,
    Checking { was_ready: bool },
    Expired { was_ready: bool },
    Unread,
    Ready,
    Unbound,
}

#[derive(Debug)]
pub(super) struct PairedStart {
    computer: Option<String>,
    frozen: Option<String>,
    target: Placement,
    placement: Option<PairedPlacement>,
    status: PairedStatus,
    revision: u64,
}

impl PairedStart {
    pub(super) fn new(computer: Option<&str>, target: Placement, frozen: Option<&str>) -> Self {
        Self {
            computer: computer
                .filter(|name| !name.trim().is_empty())
                .map(str::to_owned),
            frozen: frozen.map(str::to_owned),
            target,
            placement: None,
            status: PairedStatus::Reading,
            revision: 0,
        }
    }

    fn ready(&self) -> bool {
        matches!(
            self.status,
            PairedStatus::Ready | PairedStatus::Expired { was_ready: true }
        )
    }

    fn folders(&self) -> &[String] {
        if !self.ready() {
            return &[];
        }
        self.placement
            .as_ref()
            .map_or(&[], PairedPlacement::folders)
    }

    fn eligible(&self, target: &Placement, picked: Option<&str>) -> bool {
        if !self.ready() || self.computer.is_none() || self.target != *target {
            return false;
        }
        match self.placement.as_ref().map(|place| &place.roots) {
            Some(PairedRoots::Private) => picked.is_none(),
            Some(PairedRoots::Workspace(Some(_))) => true,
            Some(PairedRoots::Project(folders)) => {
                picked.is_some_and(|path| folders.iter().any(|folder| folder == path))
            }
            _ => false,
        }
    }
}

/// Eligibility and the exact choice presented for a paired hire press.
/// Comparing it after a final enumeration also rejects a folder changed
/// and then restored while the press was held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedFolderReview {
    placement: PairedPlacement,
    picked: Option<String>,
    revision: u64,
}

/// Starts in for a paired project, or Works in for a paired workspace.
#[derive(Debug, PartialEq, Eq)]
pub struct PairedFolderRow<'a> {
    pub value: Option<&'a str>,
    pub note: String,
    pub warning: bool,
    /// Refresh before opening the picker. A failed refresh can offer this
    /// even when the picker cannot open yet.
    pub changeable: bool,
}

/// What the row says under the folder of a project with `count` folders,
/// more than one.
pub fn choose(count: usize) -> String {
    const NAMES: [&str; 9] = [
        "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let count = count
        .checked_sub(2)
        .and_then(|at| NAMES.get(at))
        .map_or_else(|| count.to_string(), |name| (*name).to_owned());
    format!("Choose which of the project\u{2019}s {count} folders the chat starts in.")
}

/// A project's folders on this computer, as far as the form knows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folders {
    /// The registry hasn't answered yet.
    Reading,
    /// The registry couldn't be read, or doesn't list the project's folders.
    Unread,
    /// The project was made with no folder; its Alfonso works in a private
    /// folder Prefrontal makes for it.
    Private,
    /// Its folders' paths, as the registry spells them, in the project's own
    /// order; none when no folder of the project is on this computer.
    Listed(Vec<String>),
    /// Roots the computer listed but could not verify are not choices.
    WithMissing {
        listed: Vec<String>,
        missing: Vec<String>,
    },
}

impl Folders {
    /// The folders `project` has, as its registry row lists them.
    pub fn of(project: &Project) -> Self {
        if project.without_folder() {
            return Self::Private;
        }
        if project.roots.is_none() && project.root_records.is_none() {
            return Self::Unread;
        }
        let (missing, listed): (Vec<_>, Vec<_>) = super::super::projects::folders(project)
            .into_iter()
            .partition(super::super::projects::Folder::missing);
        let paths = |folders: Vec<super::super::projects::Folder<'_>>| {
            folders
                .into_iter()
                .map(|folder| folder.path.to_owned())
                .collect()
        };
        let listed = paths(listed);
        if missing.is_empty() {
            Self::Listed(listed)
        } else {
            Self::WithMissing {
                listed,
                missing: paths(missing),
            }
        }
    }

    /// A project whose only folder is `path`, as one the press on Hire makes
    /// from a picked folder: registered under that very path.
    pub fn one(path: &str) -> Self {
        Self::Listed(vec![path.to_owned()])
    }

    pub(super) fn listed(&self) -> &[String] {
        match self {
            Self::Listed(folders)
            | Self::WithMissing {
                listed: folders, ..
            } => folders,
            _ => &[],
        }
    }
}

/// The form's choice of folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Start {
    /// The folder chosen, by its path; none until the project lists one.
    /// Once chosen it changes only by the person's choice.
    picked: Option<String>,
    /// The folders open to choose from in the row, and the one the arrows
    /// are on, by its place in the list.
    choosing: Option<usize>,
}

impl Start {
    pub(super) fn picked_folder(&self) -> Option<String> {
        self.picked.clone()
    }

    /// The choice a form opens with: the folder a proposal froze, or else
    /// the project's first folder once `folders` lists one.
    pub(super) fn new(frozen: Option<&str>, folders: &Folders) -> Self {
        let mut start = Self {
            picked: frozen.map(str::to_owned),
            choosing: None,
        };
        start.settle(folders);
        start
    }

    pub(super) fn close(&mut self) {
        self.choosing = None;
    }

    /// Picks the project's first folder while nothing is chosen.
    fn settle(&mut self, folders: &Folders) {
        if self.picked.is_none() {
            self.picked = folders.listed().first().cloned();
        }
    }
}

/// What the Starts in row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartsIn<'a> {
    Private,
    Reading,
    Unread,
    /// No folder of the project is on this computer, and none was chosen.
    NoneHere,
    /// `path` is chosen, one of `count` folders.
    Chosen {
        path: &'a str,
        count: usize,
    },
    /// The chosen `path` is no longer listed; `count` folders are, which
    /// may be none.
    Gone {
        path: &'a str,
        count: usize,
    },
    Missing {
        path: Option<&'a str>,
        count: usize,
    },
}

impl StartsIn<'_> {
    /// The folder's words: its path, the private folder, or a dash where
    /// none is known. None while the folders are being read, which the
    /// note alone says.
    pub fn value(&self) -> Option<String> {
        match *self {
            Self::Private => Some(PRIVATE.into()),
            Self::Reading => None,
            Self::Chosen { path, .. } | Self::Gone { path, .. } => Some(path.into()),
            Self::Missing { path, .. } => Some(path.unwrap_or("—").into()),
            Self::Unread | Self::NoneHere => Some("\u{2014}".into()),
        }
    }

    /// The line under it, and whether it says why Hire can't go.
    pub fn note(&self) -> (String, bool) {
        match *self {
            Self::Private => (NO_FOLDERS.into(), false),
            Self::Reading => (READING.into(), false),
            Self::Unread => (UNREAD.into(), true),
            Self::NoneHere => (NONE_HERE.into(), true),
            Self::Chosen { count, .. } if count > 1 => (choose(count), false),
            Self::Chosen { .. } => (ONLY_FOLDER.into(), false),
            Self::Gone { .. } => (GONE.into(), true),
            Self::Missing { .. } => (super::super::projects::FOLDER_MISSING.into(), true),
        }
    }

    /// Whether Change… is offered: among several folders, or to choose
    /// again when the chosen one is gone, even if only one folder remains.
    pub fn changeable(&self) -> bool {
        match *self {
            Self::Chosen { count, .. } => count > 1,
            Self::Gone { count, .. } | Self::Missing { count, .. } => count > 0,
            _ => false,
        }
    }

    /// Why Hire can't go yet, or none.
    fn blocks(&self) -> Option<&'static str> {
        match self {
            Self::Private | Self::Chosen { .. } => None,
            Self::Reading => Some(READING),
            Self::Unread => Some(UNREAD),
            Self::NoneHere => Some(NONE_HERE),
            Self::Gone { .. } => Some(GONE),
            Self::Missing { .. } => Some(super::super::projects::FOLDER_MISSING),
        }
    }
}

/// Whether `reason`, from [`Form::blocked`], is one the Starts in row says
/// itself, so the form's note leaves it out.
pub fn row_says(reason: &str) -> bool {
    [
        READING,
        UNREAD,
        NONE_HERE,
        GONE,
        CHOOSING,
        PAIRED_BLOCKED,
        super::super::projects::FOLDER_MISSING,
    ]
    .contains(&reason)
}

/// One folder of the list Change… opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice<'a> {
    pub path: &'a str,
    /// The folder chosen now.
    pub picked: bool,
    /// The first in the project's order, which an ordinary hire starts in.
    pub default: bool,
}

impl Place {
    /// Whether the hire goes into a project, where it starts in one of the
    /// project's folders, rather than over a workspace.
    pub fn in_project(&self) -> bool {
        !matches!(self.placement, Placement::Cto { .. })
    }
}

impl Form {
    /// Learns the name of the issuing computer, never a replacement name.
    pub fn identify_paired_computer(&mut self, name: &str) -> bool {
        let Some(paired) = &mut self.paired else {
            return false;
        };
        if name.trim().is_empty() || paired.status == PairedStatus::Unbound {
            return false;
        }
        match paired.computer.as_deref() {
            Some(known) if known == name => false,
            Some(_) => self.lose_paired_binding(),
            None => {
                paired.computer = Some(name.to_owned());
                true
            }
        }
    }

    /// The computer the form is on goes by `name` now. It is the same
    /// computer, so what was read from it still holds.
    pub fn rename_paired_computer(&mut self, name: &str) {
        if let Some(paired) = &mut self.paired {
            paired.computer = Some(name.to_owned());
        }
    }

    /// A disconnected or replaced binding cannot be restored for this form.
    pub fn lose_paired_binding(&mut self) -> bool {
        let Some(paired) = &mut self.paired else {
            return false;
        };
        if paired.status == PairedStatus::Unbound {
            return false;
        }
        paired.status = PairedStatus::Unbound;
        self.start.choosing = None;
        true
    }

    /// Updates the folder row without replacing a frozen or chosen path.
    /// Returns false for a duplicate update or one for a different target.
    pub fn set_paired_folders(&mut self, read: PairedFolderRead) -> bool {
        let Some(paired) = &mut self.paired else {
            return false;
        };
        if paired.status == PairedStatus::Unbound {
            return false;
        }
        let next = match read {
            PairedFolderRead::Reading => PairedStatus::Reading,
            PairedFolderRead::Checking
                if matches!(paired.status, PairedStatus::Checking { .. }) =>
            {
                return false;
            }
            PairedFolderRead::Checking => PairedStatus::Checking {
                was_ready: paired.ready(),
            },
            PairedFolderRead::Expired => {
                let PairedStatus::Checking { was_ready } = paired.status else {
                    return false;
                };
                PairedStatus::Expired { was_ready }
            }
            PairedFolderRead::Unread => PairedStatus::Unread,
            PairedFolderRead::Read(place) => {
                if place.target != paired.target || place.frozen != paired.frozen {
                    return false;
                }
                if paired.placement.as_ref() != Some(&place) {
                    paired.revision += 1;
                    if self.start.picked.is_none() {
                        self.start.picked = place.folders().first().cloned();
                    }
                    // A proposal's form takes the filing computer's word for
                    // the place. A new hire keeps the name the person opened
                    // it on, whichever computer they choose.
                    if self.proposal.is_some() {
                        self.place.name = place.name.clone().unwrap_or_default();
                    }
                    self.place.folder = match &place.roots {
                        PairedRoots::Workspace(root) => root.clone(),
                        _ => None,
                    };
                    paired.placement = Some(place);
                } else if paired.status == PairedStatus::Ready {
                    return false;
                }
                self.start.choosing = None;
                paired.status = PairedStatus::Ready;
                return true;
            }
        };
        if paired.status == next {
            return false;
        }
        if !matches!(next, PairedStatus::Checking { .. }) {
            paired.revision += 1;
        }
        paired.status = next;
        self.start.choosing = None;
        true
    }

    /// The folder facts that must still hold after the final check. Neither
    /// an in-flight read nor a lost binding supplies evidence for a hire.
    pub fn paired_folder_review(&self) -> Option<PairedFolderReview> {
        let paired = self.paired.as_ref()?;
        if self.start.choosing.is_some()
            || !paired.eligible(&self.place.placement, self.start.picked.as_deref())
        {
            return None;
        }
        Some(PairedFolderReview {
            placement: paired.placement.clone()?,
            picked: self.start.picked.clone(),
            revision: paired.revision,
        })
    }

    pub fn paired_folder_row(&self) -> Option<PairedFolderRow<'_>> {
        let paired = self.paired.as_ref()?;
        let computer = paired.computer.as_deref().unwrap_or(PAIRED_COMPUTER);
        let roots = paired.placement.as_ref().map(|place| &place.roots);
        let project = self.place.in_project();
        let picked = self.start.picked.as_deref();
        let value = if project {
            picked
        } else {
            paired.frozen.as_deref().or(self.place.folder.as_deref())
        };
        let row = |note: String, warning, changeable| PairedFolderRow {
            value,
            note,
            warning,
            changeable,
        };
        let unavailable = || {
            let target = if project { "project" } else { "workspace" };
            row(
                format!("This {target} isn’t available on {computer}."),
                true,
                false,
            )
        };
        let settled = || match roots {
            Some(PairedRoots::Private) if picked.is_none() => PairedFolderRow {
                value: Some(PRIVATE),
                note: NO_FOLDERS.into(),
                warning: false,
                changeable: false,
            },
            Some(PairedRoots::Project(folders)) => match picked {
                path if paired.placement.as_ref().is_some_and(|place| {
                    path.map_or(!place.missing.is_empty(), |path| {
                        place.missing.iter().any(|missing| missing == path)
                    })
                }) =>
                {
                    row(
                        super::super::projects::FOLDER_MISSING.into(),
                        true,
                        !folders.is_empty(),
                    )
                }
                None => row(format!("No approved folder on {computer}."), true, false),
                Some(path) if !folders.iter().any(|folder| folder == path) => row(
                    format!("This folder isn’t available on {computer}."),
                    true,
                    !folders.is_empty(),
                ),
                Some(_) if folders.len() == 1 => row(
                    format!("The only approved folder on {computer}."),
                    false,
                    false,
                ),
                Some(_) => row(choose(folders.len()), false, true),
            },
            Some(PairedRoots::Workspace(Some(_))) => row(super::WORKS_IN_NOTE.into(), false, false),
            Some(PairedRoots::Workspace(None)) => row(
                format!("No approved workspace folder on {computer}."),
                true,
                false,
            ),
            _ => unavailable(),
        };
        Some(match paired.status {
            PairedStatus::Reading => row(READING.into(), false, false),
            PairedStatus::Checking { .. } => row(CHECKING.into(), false, false),
            PairedStatus::Expired { was_ready } => PairedFolderRow {
                note: CHECK_EXPIRED.into(),
                warning: true,
                ..if was_ready {
                    settled()
                } else {
                    row(String::new(), false, false)
                }
            },
            PairedStatus::Unread => row(
                format!("Couldn’t read the folders on {computer}."),
                true,
                matches!(roots, Some(PairedRoots::Project(_))),
            ),
            PairedStatus::Ready => settled(),
            PairedStatus::Unbound => unavailable(),
        })
    }

    /// The folder a hire that got no answer started in, checked against the
    /// list just read: none while `folder` can still be used there, else why
    /// not, in the row's words.
    pub fn paired_folder_gone(&self, folder: Option<&str>) -> Option<String> {
        let paired = self.paired.as_ref()?;
        if paired.eligible(&self.place.placement, folder) {
            return None;
        }
        Some(self.paired_folder_row()?.note)
    }

    fn choice_paths(&self) -> &[String] {
        match &self.paired {
            Some(paired) => paired.folders(),
            None => self.place.folders.listed(),
        }
    }

    /// What the Starts in row shows; none for a workspace head, whose form
    /// has the Works in row instead.
    pub fn starts_in(&self) -> Option<StartsIn<'_>> {
        if !self.place.in_project() {
            return None;
        }
        Some(match &self.place.folders {
            Folders::Private => StartsIn::Private,
            Folders::Reading => StartsIn::Reading,
            Folders::Unread => StartsIn::Unread,
            Folders::WithMissing { listed, missing }
                if self
                    .start
                    .picked
                    .as_ref()
                    .is_none_or(|path| missing.contains(path)) =>
            {
                StartsIn::Missing {
                    path: self
                        .start
                        .picked
                        .as_deref()
                        .or_else(|| (missing.len() == 1).then(|| missing[0].as_str())),
                    count: listed.len(),
                }
            }
            Folders::Listed(listed) | Folders::WithMissing { listed, .. } => {
                let count = listed.len();
                match self.start.picked.as_deref() {
                    None => StartsIn::NoneHere,
                    Some(path) if listed.iter().any(|folder| folder == path) => {
                        StartsIn::Chosen { path, count }
                    }
                    Some(path) => StartsIn::Gone { path, count },
                }
            }
        })
    }

    /// The `start_folder` the hire sends: the chosen folder of a project,
    /// while the registry lists it. None for a project with no folder and
    /// for a workspace head.
    pub(super) fn start_folder(&self) -> Option<String> {
        if let Some(paired) = &self.paired {
            let path = self.start.picked.as_ref()?;
            return paired.folders().contains(path).then(|| path.clone());
        }
        match self.starts_in()? {
            StartsIn::Chosen { path, .. } => Some(path.to_owned()),
            _ => None,
        }
    }

    /// Why the folder keeps Hire from going: while the list is open to
    /// choose from, or the row has no folder to start in.
    pub(super) fn folder_blocked(&self) -> Option<&'static str> {
        if self.start.choosing.is_some() {
            return Some(CHOOSING);
        }
        if let Some(paired) = &self.paired {
            return (!paired.eligible(&self.place.placement, self.start.picked.as_deref()))
                .then_some(PAIRED_BLOCKED);
        }
        self.starts_in()?.blocks()
    }

    /// Takes `folders`, the project's folders as the registry now lists
    /// them. The folder chosen stays chosen, whether it moved in the list
    /// or left it. A list open to choose from closes on that choice, since
    /// its rows go by their places in the old list: a press or a key meant
    /// for one of them must not choose whatever folder now stands there.
    /// False when nothing changed.
    pub fn set_folders(&mut self, folders: Folders) -> bool {
        if self.paired.is_some() || self.place.folders == folders {
            return false;
        }
        self.place.folders = folders;
        if self.place.in_project() {
            self.start.settle(&self.place.folders);
        }
        self.start.choosing = None;
        true
    }

    /// The folders the list offers, in the project's order.
    pub fn folder_choices(&self) -> Vec<Choice<'_>> {
        let picked = self.start.picked.as_deref();
        self.choice_paths()
            .iter()
            .enumerate()
            .map(|(at, path)| Choice {
                path,
                picked: Some(path.as_str()) == picked,
                default: at == 0,
            })
            .collect()
    }

    /// The list is open to choose from, with the arrows on this folder.
    pub fn choosing_folder(&self) -> Option<usize> {
        self.start.choosing
    }

    /// Change…: opens the list with the arrows on the folder chosen, or on
    /// the first when the chosen one is gone. Changes nothing else. None
    /// where the row offers no Change….
    pub fn open_folders(&mut self) -> Option<usize> {
        let changeable = if let Some(paired) = &self.paired {
            paired.ready() && self.paired_folder_row()?.changeable
        } else {
            self.starts_in()?.changeable()
        };
        if !changeable {
            return None;
        }
        let at = self
            .folder_choices()
            .iter()
            .position(|choice| choice.picked)
            .unwrap_or(0);
        self.start.choosing = Some(at);
        Some(at)
    }

    /// ↑ and ↓ through the open list, stopping at either end; none while
    /// it is closed.
    pub fn step_folder(&mut self, by: isize) -> Option<usize> {
        let at = self.start.choosing?;
        let last = self.choice_paths().len().checked_sub(1)?;
        let next = at.saturating_add_signed(by).min(last);
        self.start.choosing = Some(next);
        Some(next)
    }

    /// Return or a press on the folder `at`: it becomes the folder the
    /// chat starts in, and the list closes. A new folder clears the last
    /// refusal, which spoke of the form as it was. False when the list
    /// wasn't open, as after the folders changed under it, or holds no
    /// such folder.
    pub fn choose_folder(&mut self, at: usize) -> bool {
        if self.start.choosing.is_none() {
            return false;
        }
        let Some(path) = self.choice_paths().get(at) else {
            return false;
        };
        if self.start.picked.as_ref() != Some(path) {
            self.start.picked = Some(path.clone());
            if let Some(paired) = &mut self.paired {
                paired.revision += 1;
            }
            self.refused = None;
        }
        self.start.choosing = None;
        true
    }

    /// Esc: the list closes and the folder chosen stays. False when it
    /// wasn't open.
    pub fn close_folders(&mut self) -> bool {
        self.start.choosing.take().is_some()
    }
}

#[cfg(test)]
mod paired_tests {
    use super::*;
    use crate::panes::hire::{self, Head, Making, ProposalHireOutcome, RefusalRead, State};
    use crate::wire::agent_details::PersonaSource;
    use crate::wire::{Op, agent_details, head_model, hire as wire, projects};
    use serde_json::{Value, json};

    const ASK: &str = "ask-paired-desktop-change-first";
    const KEY: &str = "paired-desktop-change-first";
    const MODEL: &str = "claude-opus-4-7";
    const PURPOSE: &str = "Triage new GitHub issues for this project.";
    const NAME: &str = "paired-triage";
    const FROZEN: &str = "/work/hire-app/project";

    fn case(name: &str) -> Value {
        let samples = include_str!("../../../../../fixtures/hire-app-v1/samples.json");
        serde_json::from_str::<Value>(samples).unwrap()[name].clone()
    }

    fn proposal() -> Value {
        let mut served =
            case("ask-change-first-resolved-paired-desktop")["reply"]["result"]["hireDecision"]
                .clone();
        served["tag"] = json!(NAME);
        served
    }

    fn editing(served: &Value, computer: Option<&str>) -> Option<Form> {
        let wire::Decision::Hire(proposed) = wire::decision(served).unwrap() else {
            unreachable!()
        };
        Form::changing_paired(
            ASK,
            &proposed,
            served,
            vec![],
            Head {
                id: "agent_00000002".into(),
                name: "Mae".into(),
            },
            computer,
        )
    }

    fn models(ids: &[&str]) -> Result<head_model::Choices, String> {
        let models = ids
            .iter()
            .map(|id| json!({"provider":"anthropic","model":id,"service_tiers":["standard"]}))
            .collect::<Vec<_>>();
        let reply = json!({"result":{"catalog_version":"1","runner_module":"thalamus-harness","models":models}});
        head_model::choices(&serde_json::to_vec(&reply).unwrap())
    }

    fn read_models(form: &mut Form, ids: &[&str]) {
        let harness = form.models_due().expect("one models read is queued");
        form.start_models(harness);
        assert_eq!(form.models_due(), None, "no duplicate read while in flight");
        assert!(form.finish_models(harness, models(ids)));
        assert_eq!(form.models_due(), None, "no idle reads after the reply");
    }

    fn ready(served: &Value, computer: Option<&str>) -> Form {
        let mut form = editing(served, computer).unwrap();
        let reply = case("persona-choices-paired-desktop")["reply"].clone();
        form.finish_personas(agent_details::persona_choices_reply(Ok(
            serde_json::to_vec(&reply).unwrap(),
        )));
        read_models(&mut form, &[MODEL]);
        form
    }

    fn resolved(
        form: &Form,
        served: &Value,
        projects: Value,
        workspaces: Value,
    ) -> PairedPlacement {
        let bytes = serde_json::to_vec(
            &json!({"result": {"projects": projects, "workspaces": workspaces}}),
        )
        .unwrap();
        let listing = projects::paired_listing(&bytes).unwrap();
        PairedPlacement::from_listing(
            &listing,
            &form.place.placement,
            served["start_folder"].as_str(),
        )
    }

    fn project(roots: Value, records: Value) -> Value {
        json!({"projectId":"project-reef","name":"Paired Reef","roots":roots,"rootRecords":records})
    }

    fn valid_project() -> Value {
        project(
            json!([FROZEN]),
            json!([{"root":FROZEN,"approval":{"state":"approved"}}]),
        )
    }

    fn reply(form: &mut Form, served: &Value, project: Value) {
        let place = resolved(form, served, json!([project]), json!([]));
        assert!(form.set_paired_folders(PairedFolderRead::Read(place)));
    }

    fn request(form: &Form) -> agent_details::Request {
        form.request(PURPOSE, NAME, || KEY.into()).unwrap().1
    }

    fn no_key(form: &Form) {
        assert!(
            form.request(PURPOSE, NAME, || panic!(
                "an ineligible placement allocated a key"
            ))
            .is_none()
        );
    }

    const PACKAGE: &str = "@example/persona-triage";

    fn catalog_choice(package: &str) -> Value {
        json!({
            "id":package, "title":"Triage", "description":"", "selectable":true,
            "source":{"kind":"catalog", "package":package, "version":"1.0.0"}
        })
    }

    fn listed_proposal(choices: Value) -> (Form, Value) {
        let mut served = proposal();
        served["persona"] = json!(PACKAGE);
        served["configuration"] =
            json!([{"kind":"capability", "id":"code.read/v1", "checked":false}]);
        let mut form = editing(&served, Some("Workshop")).unwrap();
        let response = json!({"result":{"choices":choices}});
        form.finish_personas(agent_details::persona_choices_reply(Ok(response
            .to_string()
            .into_bytes())));
        read_models(&mut form, &[MODEL]);
        reply(&mut form, &served, valid_project());
        (form, served)
    }

    #[test]
    fn paired_change_first_recognises_an_installed_persona_named_by_id() {
        let mut other = catalog_choice("@example/another");
        other["default"] = json!(true);
        let (mut form, served) = listed_proposal(json!([other, catalog_choice(PACKAGE)]));
        assert_eq!(form.persona_at(), Some(hire::PersonaAt::Choice(1)));
        let kept = request(&form);
        assert_eq!(kept.params()["persona"], served["persona"]);
        assert_eq!(kept.params()["configuration"], served["configuration"]);
        assert_eq!(kept.params()["proposal"], ASK);
        assert!(form.pick_persona(hire::PersonaAt::Choice(0)));
        let changed = request(&form);
        assert_eq!(
            changed.params()["persona"],
            json!({"package":"@example/another"})
        );
        assert!(changed.params().get("configuration").is_none());
    }

    #[test]
    fn paired_change_first_keeps_proposed_changes_after_manually_picking_the_same_persona() {
        let (mut form, served) = listed_proposal(json!([catalog_choice(PACKAGE)]));
        form.pick_persona(hire::PersonaAt::Choice(0));
        assert_eq!(form.persona_at(), Some(hire::PersonaAt::Choice(0)));
        assert_eq!(
            request(&form).params()["configuration"],
            served["configuration"]
        );
    }

    #[test]
    fn paired_change_first_never_substitutes_a_different_or_ambiguous_package() {
        let same = catalog_choice(PACKAGE);
        let mut mismatch = same.clone();
        mismatch["source"]["package"] = json!("@example/not-triage");
        let mut unavailable = same.clone();
        unavailable["selectable"] = json!(false);
        for choices in [
            json!([same, same]),
            json!([mismatch]),
            json!([unavailable]),
            json!([catalog_choice("@example/another")]),
        ] {
            let (form, _) = listed_proposal(choices);
            assert_eq!(form.persona_at(), None);
            no_key(&form);
        }
    }

    #[test]
    fn paired_placement_requires_the_exact_unique_named_target() {
        let served = proposal();
        for rows in [
            json!([]),
            json!([{"projectId":"Project-reef","name":"Paired Reef","rootless":true}]),
            json!([{"projectId":" project-reef ","name":"Paired Reef","rootless":true}]),
            json!([{"projectId":7,"name":"Paired Reef","rootless":true}]),
            json!([{"projectId":"project-reef","name":" \t","rootless":true}]),
            json!([{"projectId":"project-reef","rootless":true}]),
            json!([valid_project(), {"projectId":"project-reef","name":false}]),
        ] {
            let mut form = ready(&served, None);
            let place = resolved(&form, &served, rows.clone(), json!([]));
            assert_eq!(place.name(), None, "{rows}");
            assert!(form.set_paired_folders(PairedFolderRead::Read(place)));
            let row = form.paired_folder_row().unwrap();
            assert_eq!(row.value, Some(FROZEN));
            assert_eq!(
                row.note,
                "This project isn’t available on the paired computer."
            );
            assert!(row.warning && !row.changeable);
            no_key(&form);
        }

        let mut blank = served.clone();
        blank["placement"]["project_id"] = json!(" ");
        let mut form = ready(&blank, Some("Workshop"));
        reply(
            &mut form,
            &blank,
            json!({"projectId":" ","name":"Paired Reef","roots":[FROZEN],"rootRecords":[{"root":FROZEN,"approval":{"state":"approved"}}]}),
        );
        no_key(&form);

        let mut form = ready(&served, Some("Workshop"));
        let rows = json!([{"projectId":"local-decoy","name":8},valid_project()]);
        let place = resolved(&form, &served, rows, json!([]));
        assert_eq!(place.name(), Some("Paired Reef"));
        assert_eq!(place.proposed_folder(), Some(FROZEN));
        assert!(form.set_paired_folders(PairedFolderRead::Read(place)));
        assert!(!form.set_folders(Folders::one("/local-decoy")));
        assert_eq!(form.place.head.as_ref().unwrap().name, "Mae");
        assert_eq!(
            request(&form).params(),
            &case("hire-change-first-paired-desktop")["request"]["params"]
        );
    }

    #[test]
    fn paired_private_requires_omitted_or_empty_lists_never_null() {
        let mut served = proposal();
        served.as_object_mut().unwrap().remove("start_folder");
        for left in [None, Some(json!([])), Some(Value::Null)] {
            for right in [None, Some(json!([])), Some(Value::Null)] {
                let mut row =
                    json!({"projectId":"project-reef","name":"Paired Reef","rootless":true});
                for (key, value) in [("roots", &left), ("rootRecords", &right)] {
                    if let Some(value) = value {
                        row[key] = value.clone();
                    }
                }
                let mut form = ready(&served, Some("Workshop"));
                reply(&mut form, &served, row.clone());
                let shown = form.paired_folder_row().unwrap();
                if left == Some(Value::Null) || right == Some(Value::Null) {
                    assert_eq!(
                        shown.note, "This project isn’t available on Workshop.",
                        "{row}"
                    );
                    no_key(&form);
                } else {
                    assert_eq!(
                        (shown.value, shown.note.as_str()),
                        (Some(PRIVATE), NO_FOLDERS),
                        "{row}"
                    );
                    assert!(request(&form).params().get("start_folder").is_none());
                }
            }
        }

        let mut form = ready(&served, Some("Workshop"));
        let mut conflict = valid_project();
        conflict["rootless"] = json!(true);
        reply(&mut form, &served, conflict);
        assert_eq!(
            form.paired_folder_row().unwrap().note,
            "This project isn’t available on Workshop."
        );
        no_key(&form);

        let served = proposal();
        let mut form = ready(&served, Some("Workshop"));
        reply(
            &mut form,
            &served,
            json!({"projectId":"project-reef","name":"Paired Reef","rootless":true}),
        );
        let row = form.paired_folder_row().unwrap();
        assert_eq!(row.value, Some(FROZEN));
        assert_eq!(row.note, "This project isn’t available on Workshop.");
        assert!(!row.changeable);
        no_key(&form);
    }

    #[test]
    fn paired_roots_are_exact_bijective_and_in_registered_order() {
        let mut served = proposal();
        served.as_object_mut().unwrap().remove("start_folder");
        let mut form = ready(&served, Some("Workshop"));
        for row in [
            project(json!(["/a"]), json!([])),
            project(json!([]), json!([{"root":"/a"}])),
            project(json!(["/a", "/a"]), json!([{"root":"/a"}])),
            project(json!(["/a"]), json!([{"root":"/a"},{"root":"/a"}])),
            project(json!(["/a"]), json!([{"root":"/A"}])),
            project(
                json!([" "]),
                json!([{"root":" ","approval":{"state":"approved"}}]),
            ),
            project(json!(["/a"]), json!([{"root":""}])),
            project(json!(["/a"]), json!([{"root":false}])),
            project(json!([false]), json!([])),
            json!({"projectId":"project-reef","name":"Paired Reef","roots":[]}),
            json!({"projectId":"project-reef","name":"Paired Reef","rootRecords":[]}),
            json!({"projectId":"project-reef","name":"Paired Reef"}),
        ] {
            let place = resolved(&form, &served, json!([row.clone()]), json!([]));
            assert_eq!(place.roots, PairedRoots::Unavailable, "{row}");
        }
        reply(&mut form, &served, project(json!([]), json!([])));
        assert_eq!(
            form.paired_folder_row().unwrap().note,
            "No approved folder on Workshop."
        );
        no_key(&form);

        reply(
            &mut form,
            &served,
            project(
                json!(["/c", "/b", "/a", "/unset", "/revoked"]),
                json!([
                    {"root":"/a","approval":{"state":"approved","journalSeq":null}},
                    {"root":"/b","approval":{"state":"unapproved","journalSeq":3}},
                    {"root":"/c","approval":{"state":"approved"}},
                    {"root":"/unset"},
                    {"root":"/revoked","approval":{"state":"revoked","journalSeq":42}}
                ]),
            ),
        );
        let paths = form
            .folder_choices()
            .iter()
            .map(|choice| choice.path)
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/c", "/a"]);
        assert_eq!(form.paired_folder_row().unwrap().note, choose(2));
        assert_eq!(request(&form).params()["start_folder"], "/c");
    }

    #[test]
    fn paired_frozen_value_and_words_survive_reads_and_revocation() {
        let mut served = proposal();
        let frozen = " F:\\Paired\\Exact ";
        served["start_folder"] = json!(frozen);
        let mut form = ready(&served, None);
        let row = form.paired_folder_row().unwrap();
        assert_eq!(
            (row.value, row.note.as_str()),
            (Some(frozen), "Reading folders…")
        );
        no_key(&form);
        assert!(form.set_paired_folders(PairedFolderRead::Unread));
        let row = form.paired_folder_row().unwrap();
        assert_eq!(
            row.note,
            "Couldn’t read the folders on the paired computer."
        );
        assert!(!row.changeable, "no evidence of a folder-based project yet");
        let place = project(
            json!([frozen, "/other"]),
            json!([
                {"root":frozen,"approval":{"state":"approved"}},
                {"root":"/other","approval":{"state":"approved"}}
            ]),
        );
        reply(&mut form, &served, place.clone());
        no_key(&form); // A paired form must identify the computer before hiring.
        assert!(form.identify_paired_computer("Workshop"));
        assert_eq!(request(&form).params()["start_folder"], frozen);

        let reviewed = form.paired_folder_review().unwrap();
        assert!(form.set_paired_folders(PairedFolderRead::Checking));
        assert!(!form.set_paired_folders(PairedFolderRead::Checking));
        let row = form.paired_folder_row().unwrap();
        assert_eq!(
            (row.value, row.note.as_str()),
            (Some(frozen), "Checking folders…")
        );
        assert!(!row.changeable);
        assert!(form.paired_folder_review().is_none());
        no_key(&form);

        reply(&mut form, &served, place.clone());
        assert_eq!(
            form.paired_folder_review(),
            Some(reviewed.clone()),
            "an identical final read confirms the prior selection"
        );
        assert_eq!(form.open_folders(), Some(0));
        assert!(form.choose_folder(1));
        assert_eq!(form.open_folders(), Some(1));
        assert!(form.choose_folder(0));
        assert_ne!(
            form.paired_folder_review(),
            Some(reviewed),
            "a selection changed then restored does not revive a press"
        );

        assert!(form.set_paired_folders(PairedFolderRead::Checking));
        assert!(form.set_paired_folders(PairedFolderRead::Expired));
        assert_eq!(
            form.paired_folder_row().unwrap().note,
            "The check expired. Try again."
        );
        assert_eq!(request(&form).params()["start_folder"], frozen);
        assert!(form.set_paired_folders(PairedFolderRead::Reading));
        assert!(form.set_paired_folders(PairedFolderRead::Unread));
        assert_eq!(
            form.paired_folder_row().unwrap().note,
            "Couldn’t read the folders on Workshop."
        );
        assert!(form.paired_folder_row().unwrap().changeable);
        assert!(
            form.open_folders().is_none(),
            "Change must refresh before opening the picker"
        );
        no_key(&form);

        reply(
            &mut form,
            &served,
            project(
                json!([frozen, "/other"]),
                json!([
                    {"root":frozen,"approval":{"state":"unapproved"}},
                    {"root":"/other","approval":{"state":"approved"}}
                ]),
            ),
        );
        let row = form.paired_folder_row().unwrap();
        assert_eq!(row.value, Some(frozen));
        assert_eq!(row.note, "This folder isn’t available on Workshop.");
        assert!(row.warning && row.changeable);
        no_key(&form);
        assert_eq!(form.open_folders(), Some(0));
        assert!(form.choose_folder(0));
        assert_eq!(
            form.paired_folder_row().unwrap().note,
            "The only approved folder on Workshop."
        );
        assert_eq!(request(&form).params()["start_folder"], "/other");

        assert!(form.lose_paired_binding());
        assert!(!form.identify_paired_computer("Workshop"));
        let late = resolved(&form, &served, json!([place]), json!([]));
        assert!(!form.set_paired_folders(PairedFolderRead::Read(late)));
        assert_eq!(form.paired_folder_row().unwrap().value, Some("/other"));
        assert!(form.paired_folder_review().is_none());
        no_key(&form);
    }

    #[test]
    fn paired_workspace_shows_approved_root_without_sending_an_override() {
        let mut served = proposal();
        served["placement"] = json!({"role":"workspace_head","workspace_id":"wk-studio"});
        served["start_folder"] = json!("/fixture/studio");
        let mut form = ready(&served, Some("Workshop"));
        let rows: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/projects-place-v1/list.json"
        ))
        .unwrap();
        let listing =
            projects::paired_listing(&serde_json::to_vec(&rows[0]["reply"]).unwrap()).unwrap();
        let place =
            PairedPlacement::from_listing(&listing, &form.place.placement, Some("/fixture/studio"));
        assert_eq!(place.name(), Some("Studio"));
        assert_eq!(place.proposed_folder(), Some("/fixture/studio"));
        assert!(form.set_paired_folders(PairedFolderRead::Read(place)));
        let row = form.paired_folder_row().unwrap();
        assert_eq!(row.value, Some("/fixture/studio"));
        assert_eq!(row.note, hire::WORKS_IN_NOTE);
        assert!(!row.warning && !row.changeable && form.open_folders().is_none());
        assert!(!form.picks_reports_to());
        assert!(!form.pick_reports_to(Some(Head {
            id: "local".into(),
            name: "Local".into()
        })));
        let params = request(&form);
        assert_eq!(params.params()["placement"], served["placement"]);
        assert!(params.params().get("start_folder").is_none());

        for (frozen, rows, expected) in [
            (
                Some("/different"),
                json!([{"workspaceId":"wk-studio","name":"Studio","root":"/fixture/studio","approval":{"state":"approved"}}]),
                "This workspace isn’t available on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio","root":null}]),
                "No approved workspace folder on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio"}]),
                "No approved workspace folder on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio","root":" ","approval":{"state":"approved"}}]),
                "No approved workspace folder on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio","root":"/fixture/studio","approval":{"state":"unapproved","journalSeq":4}}]),
                "No approved workspace folder on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio","root":true}]),
                "This workspace isn’t available on Workshop.",
            ),
            (
                None,
                json!([{"workspaceId":"wk-studio","name":"Studio"},{"workspaceId":"wk-studio","name":"Other"}]),
                "This workspace isn’t available on Workshop.",
            ),
        ] {
            let mut served = served.clone();
            served.as_object_mut().unwrap().remove("start_folder");
            if let Some(frozen) = frozen {
                served["start_folder"] = json!(frozen);
            }
            let mut form = ready(&served, Some("Workshop"));
            let place = resolved(&form, &served, json!([]), rows);
            assert!(form.set_paired_folders(PairedFolderRead::Read(place)));
            let row = form.paired_folder_row().unwrap();
            assert_eq!(row.value, frozen);
            assert_eq!(row.note, expected);
            assert!(row.warning && !row.changeable);
            no_key(&form);
        }
    }

    #[test]
    fn paired_harness_change_reads_only_the_new_harness() {
        let mut unsupported = proposal();
        unsupported["harness"] = json!("pi");
        assert!(editing(&unsupported, Some("Workshop")).is_none());

        let served = proposal();
        let mut form = ready(&served, Some("Workshop"));
        reply(&mut form, &served, valid_project());
        let a = hire::HARNESSES[0];
        let b = hire::HARNESSES[1];
        assert_eq!(form.harness(), a);
        assert!(form.pick_harness(1));
        assert_eq!(form.models_due(), Some(b));
        assert!(!form.pick_harness(1));
        no_key(&form);
        read_models(&mut form, &["b-model"]);
        let sent = request(&form);
        assert_eq!(sent.params()["harness"], b);
        assert_eq!(sent.params()["model"]["model"], "b-model");
        assert!(form.pick_harness(0));
        assert_eq!(
            form.models_due(),
            Some(a),
            "switching back needs current offers, not the cached list"
        );
    }

    fn attempted() -> (Form, agent_details::Request, Making) {
        let served = proposal();
        let mut form = ready(&served, Some("Workshop"));
        reply(&mut form, &served, valid_project());
        let sent = request(&form);
        let making = Making::new(NAME.into(), sent.clone(), None);
        (form, sent, making)
    }

    fn received(case_name: &str) -> Result<wire::Hired, agent_details::Failure> {
        wire::hire_reply(Ok(serde_json::to_vec(&case(case_name)["reply"]).unwrap()))
    }

    #[test]
    fn paired_first_model_refusal_queues_one_read_and_requires_a_repick() {
        let (mut form, sent, mut making) = attempted();
        assert!(making.finish(&sent, received("hire-model-not-offered")));
        assert_eq!(making.refusal_code(), Some("model_not_offered"));
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Refused {
                code: "model_not_offered",
                refresh: Some(RefusalRead::Models)
            })
        );
        assert!(making.retry().is_none());
        let before = form.paired_folder_review();
        assert!(form.refresh_refused_model(&making));
        assert!(!form.refresh_refused_model(&making));
        assert_eq!(form.models_due(), Some(hire::HARNESSES[0]));
        assert_eq!(
            form.paired_folder_review(),
            before,
            "model refusal does not refresh folders"
        );
        no_key(&form);
        read_models(&mut form, &[MODEL]);
        no_key(&form);
        assert!(form.pick_model(0));
        assert_eq!(request(&form).params()["model"]["model"], MODEL);
    }

    #[test]
    fn paired_model_refusal_of_an_identical_retry_cannot_clear_uncertainty() {
        let (mut form, sent, mut making) = attempted();
        assert!(making.finish(&sent, Err(agent_details::Failure::Unanswered)));
        assert_eq!(making.state, State::Lost);
        let (operation, retry) = making.retry().unwrap();
        assert_eq!(operation, sent.operation());
        assert_eq!(retry.body(), sent.body());
        assert_eq!(retry.params()["request_key"], KEY);
        assert_eq!(retry.op(), Op::CoreAgentHire);
        making.resend();
        assert!(making.finish(&retry, received("hire-model-not-offered")));
        assert_eq!(making.refusal_code(), Some("model_not_offered"));
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Unconfirmed)
        );
        assert_eq!(making.refused(), None);
        assert_eq!(making.summary().as_deref(), Some(hire::HIRE_UNCONFIRMED));
        assert_eq!(making.retry().unwrap().1.body(), sent.body());
        assert!(!form.refresh_refused_model(&making));
        assert_eq!(form.models_due(), None);
        assert_eq!(form.model().unwrap().model, MODEL);
    }

    /// A hire that never left isn't lost: the form comes back with the words
    /// for it, and nothing waits to be tried again. One sent again after an
    /// answer was lost still may have hired, so it stays unconfirmed.
    #[test]
    fn an_unsent_hire_comes_back_to_the_form_unless_an_earlier_one_may_have_arrived() {
        use agent_details::Failure::{Unanswered, Unsent};
        let (_, sent, mut making) = attempted();
        assert!(making.finish(&sent, Err(Unsent)));
        assert_eq!(
            making.refused().as_deref(),
            Some(crate::panes::details_dialog::NOT_SENT)
        );
        assert_eq!(making.retry(), None);
        assert_eq!(making.proposal_outcome(), Some(ProposalHireOutcome::Unsent));
        assert_eq!(
            ProposalHireOutcome::received(&Err(Unsent), false),
            ProposalHireOutcome::Unsent
        );

        let (_, sent, mut making) = attempted();
        assert!(making.finish(&sent, Err(Unanswered)));
        making.resend();
        assert!(making.finish(&sent, Err(Unsent)));
        assert_eq!(making.state, State::Lost);
        assert_eq!(making.refused(), None);
        assert_eq!(making.retry().unwrap().1, sent);
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Unconfirmed)
        );
        assert_eq!(
            ProposalHireOutcome::received(&Err(Unsent), true),
            ProposalHireOutcome::Unconfirmed
        );
    }

    #[test]
    fn paired_failed_model_step_has_no_refusal_read_and_keeps_the_key() {
        let (mut form, sent, mut making) = attempted();
        assert!(making.finish(&sent, received("recheck-model-not-offered")));
        assert_eq!(making.refusal_code(), None);
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Unconfirmed)
        );
        assert_eq!(making.summary().as_deref(), Some(hire::HIRE_UNCONFIRMED));
        assert!(!form.refresh_refused_model(&making));
        assert_eq!(form.models_due(), None);
        let (_, retry) = making.retry().unwrap();
        assert_eq!(retry.body(), sent.body());
        making.resend();
        assert!(making.finish(
            &retry,
            Err(agent_details::Failure::Refused("proposal_not_open".into()))
        ));
        assert_eq!(making.refusal_code(), Some("proposal_not_open"));
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Unconfirmed)
        );
        assert!(making.retry().is_none());
    }

    #[test]
    fn paired_folder_refusal_read_list_and_abandoned_terminal_state_are_exact() {
        let (_, sent, new) = attempted();
        for code in [
            "folder_missing",
            "folder_not_approved",
            "folder_not_on_this_computer",
            "workspace_root_not_approved",
            "workspace_root_not_on_this_computer",
            "workspace_root_unset",
            "proposal_not_open",
            "ask_revised",
            "other",
        ] {
            let mut making = new.clone();
            assert!(making.finish(&sent, Err(agent_details::Failure::Refused(code.into()))));
            assert_eq!(making.refusal_code(), Some(code));
            let refresh = (!matches!(code, "proposal_not_open" | "ask_revised" | "other"))
                .then_some(RefusalRead::Folders);
            assert_eq!(
                making.proposal_outcome(),
                Some(ProposalHireOutcome::Refused { code, refresh })
            );
        }
        for agent in [None, Some("made-first".into())] {
            let mut making = new.clone();
            assert!(making.finish(&sent, Ok(wire::Hired::Abandoned { code: None, agent })));
            assert_eq!(
                making.proposal_outcome(),
                Some(ProposalHireOutcome::Abandoned)
            );
            assert_eq!(making.refusal_code(), None);
            assert_eq!(
                making.summary().as_deref(),
                Some("This hire was stopped, so it won’t carry on.")
            );
            assert!(making.retry().is_none());
            making.resend();
            assert_eq!(
                making.proposal_outcome(),
                Some(ProposalHireOutcome::Abandoned)
            );
        }
    }

    /// A new hire's form with the personas `choices` (id, version, default)
    /// read where it is now, and `ids` its models.
    fn answered(form: &mut Form, choices: &[(&str, &str, bool)], ids: &[&str]) {
        let rows: Vec<_> = choices
            .iter()
            .map(|(id, version, default)| {
                let mut row = catalog_choice(id);
                row["source"]["version"] = json!(version);
                row["default"] = json!(default);
                row
            })
            .collect();
        let reply = json!({"result": {"choices": rows}});
        form.personas.start();
        form.finish_personas(agent_details::persona_choices_reply(Ok(
            serde_json::to_vec(&reply).unwrap(),
        )));
        read_models(form, ids);
    }

    fn picked(form: &Form) -> (&str, &str) {
        let choice = form.persona().expect("a persona is picked");
        let PersonaSource::Catalog { version, .. } = &choice.persona.source else {
            panic!("a catalog persona");
        };
        (&choice.persona.id, version)
    }

    fn new_hire() -> Form {
        let mut form = Form::new(
            Place::project("project-reef", "Reef", None, Folders::one("/here/reef")),
            0,
            None,
        );
        answered(
            &mut form,
            &[("@x/first", "1.0.0", true), ("@x/second", "1.0.0", false)],
            &[MODEL, "claude-sonnet-4-5"],
        );
        assert!(form.pick_persona(hire::PersonaAt::Choice(1)));
        form
    }

    #[test]
    fn another_computer_keeps_the_persona_only_in_the_same_version() {
        let second = ("@x/second", "1.0.0");
        for (there, expected) in [
            (
                vec![("@x/first", "1.0.0", true), ("@x/second", "1.0.0", false)],
                second,
            ),
            (
                vec![("@x/first", "1.0.0", true), ("@x/second", "1.1.0", false)],
                ("@x/first", "1.0.0"),
            ),
            (vec![("@x/third", "2.0.0", true)], ("@x/third", "2.0.0")),
        ] {
            let mut form = new_hire();
            form.go_there(Some("ubuntu"), 0, None);
            assert!(
                form.persona().is_none(),
                "nothing of the old computer stays"
            );
            assert_eq!(form.models_due(), Some(form.harness()));
            answered(&mut form, &there, &[MODEL]);
            assert_eq!(picked(&form), expected);
        }
        // The way there and back keeps what was picked first.
        let mut form = new_hire();
        form.go_there(Some("ubuntu"), 0, None);
        form.come_here(Folders::one("/here/reef"), 0, None);
        answered(
            &mut form,
            &[("@x/first", "1.0.0", true), ("@x/second", "1.0.0", false)],
            &[MODEL],
        );
        assert_eq!(picked(&form), second);
        assert_eq!(form.start_folder().as_deref(), Some("/here/reef"));
    }

    #[test]
    fn a_new_hire_there_starts_on_the_first_model_when_the_wanted_one_is_missing() {
        let mut form = new_hire();
        let wanted = |model: &str| Some(head_model::Selection::plain("anthropic", model));
        for (model, expected) in [("claude-sonnet-4-5", "claude-sonnet-4-5"), ("gone", MODEL)] {
            form.go_there(Some("ubuntu"), 0, wanted(model));
            answered(
                &mut form,
                &[("@x/first", "1.0.0", true)],
                &[MODEL, "claude-sonnet-4-5"],
            );
            assert_eq!(form.model().unwrap().model, expected);
        }
    }

    #[test]
    fn a_reopened_paired_hire_keeps_the_chosen_path_but_not_its_old_approval() {
        let mut form = new_hire();
        form.go_there(Some("ubuntu"), 0, None);
        answered(&mut form, &[("@x/first", "1.0.0", true)], &[MODEL]);
        let mut project = json!({"projectId":"project-reef","name":"Reef",
            "roots":["/srv/reef","/srv/site"],"rootRecords":[
                {"root":"/srv/reef","approval":{"state":"approved"}},
                {"root":"/srv/site","approval":{"state":"approved"}}]});
        reply(&mut form, &json!({}), project.clone());
        assert!(form.open_folders().is_some() && form.choose_folder(1));
        let draft = form.choices_for_restart();
        let mut reopened = new_hire();
        reopened.go_there(Some("ubuntu"), 0, None);
        assert!(reopened.resume_choices(draft));
        answered(&mut reopened, &[("@x/first", "1.0.0", true)], &[MODEL]);
        no_key(&reopened);
        reply(&mut reopened, &json!({}), project.clone());
        assert_eq!(request(&reopened).params()["start_folder"], "/srv/site");
        project["rootRecords"][1]["approval"]["state"] = json!("unapproved");
        reply(&mut reopened, &json!({}), project);
        no_key(&reopened);
        assert_eq!(
            reopened.paired_folder_row().unwrap().value,
            Some("/srv/site")
        );
    }

    #[test]
    fn a_new_hire_there_starts_in_that_computers_first_approved_folder() {
        let mut form = new_hire();
        form.go_there(Some("ubuntu"), 0, None);
        answered(&mut form, &[("@x/first", "1.0.0", true)], &[MODEL]);
        no_key(&form);
        let row = json!({"projectId":"project-reef","name":"Renamed there",
            "roots":["/srv/new","/srv/reef","/srv/site"],"rootRecords":[
                {"root":"/srv/new","approval":{"state":"unapproved"}},
                {"root":"/srv/reef","approval":{"state":"approved"}},
                {"root":"/srv/site","approval":{"state":"approved"}}]});
        reply(&mut form, &json!({}), row.clone());
        assert_eq!(
            form.place.name, "Reef",
            "the form keeps the name it opened on"
        );
        assert_eq!(request(&form).params()["start_folder"], "/srv/reef");

        assert!(form.open_folders().is_some() && form.choose_folder(1));
        form.read_there_again(Some("ubuntu"));
        answered(&mut form, &[("@x/first", "1.0.0", true)], &[MODEL]);
        no_key(&form);
        reply(&mut form, &json!({}), row);
        assert_eq!(request(&form).params()["start_folder"], "/srv/site");
        assert_eq!(form.paired_folder_gone(Some("/srv/site")), None);
        assert!(form.paired_folder_gone(Some("/srv/new")).is_some());
    }

    #[test]
    fn a_new_hires_refusals_name_its_computer() {
        let mut form = new_hire();
        form.go_there(Some("ubuntu"), 0, None);
        answered(&mut form, &[("@x/first", "1.0.0", true)], &[MODEL]);
        reply(&mut form, &json!({}), valid_project());
        let sent = request(&form);
        let samples: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/hire-app-v1/samples.json"
        ))
        .unwrap();
        for (name, sample) in samples.as_object().unwrap() {
            let code = match sample["reply"]["result"]["code"].as_str() {
                Some(code) => code,
                None => continue,
            };
            let mut making = Making::new(NAME.into(), sent.clone(), None).on(Some("ubuntu"));
            let refused = Ok(wire::Hired::Refused {
                code: code.into(),
                detail: None,
            });
            assert!(making.finish(&sent, refused));
            let words = making.refused().unwrap();
            assert!(!words.contains("this computer"), "{name}: {words}");
        }
        let mut making = Making::new(NAME.into(), sent.clone(), None).on(Some("ubuntu"));
        assert_eq!(
            making.summary().unwrap(),
            format!("{NAME} starts on ubuntu.")
        );
        assert!(making.finish(&sent, Err(agent_details::Failure::Unanswered)));
        making.resend();
        assert!(making.finish(&sent, Err(agent_details::Failure::Refused("odd".into()))));
        assert_eq!(making.refused(), None, "the first send may have arrived");
        assert!(making.refused_again().is_some());
        assert!(making.can_retry());
        assert_eq!(making.retry().unwrap().1, sent);
    }

    /// The recorded hire a person makes from a paired computer, and its
    /// answer: the form's request is that request, and its answer is read
    /// as a started hire.
    #[test]
    fn a_new_hire_there_is_the_recorded_one() {
        let samples: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/hire-app-v1/samples.json"
        ))
        .unwrap();
        let recorded = &samples["hire-paired-desktop"];
        let params = &recorded["request"]["params"];
        let text = |member: &str| params[member].as_str().unwrap();
        let head = Head {
            id: "agent_00000002".into(),
            name: "Mae".into(),
        };
        let mut form = Form::new(
            Place::project("project-reef", "Reef", Some(head), Folders::Listed(vec![])),
            0,
            None,
        );
        form.go_there(Some("ubuntu"), 0, None);
        form.finish_personas(agent_details::persona_choices_reply(Ok(
            serde_json::to_vec(&samples["persona-choices-paired-desktop"]["reply"]).unwrap(),
        )));
        read_models(&mut form, &[MODEL]);
        reply(&mut form, &json!({}), valid_project());

        let (operation, sent, name) = form
            .request(text("purpose"), text("name"), || text("request_key").into())
            .unwrap();
        assert_eq!(json!(sent.op().name()), recorded["request"]["method"]);
        assert_eq!(sent.params(), params);
        assert_eq!(operation, sent.operation());

        let mut making = Making::new(name, sent.clone(), None).on(Some("ubuntu"));
        let answer = wire::hire_reply(Ok(serde_json::to_vec(&recorded["reply"]).unwrap()));
        assert!(making.finish(&sent, answer));
        assert_eq!(
            making.started(),
            recorded["reply"]["result"]["agent_id"].as_str()
        );
    }
}
