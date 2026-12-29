//! The Projects & Workspaces list, its detail, and keyboard navigation.

mod actions;
mod bring;
mod bring_scenes;
mod browse;
mod cards;
mod changes;
mod come_back;
mod computers;

/// Allowance reports use machine ids, not the pairing fingerprints used
/// for vault versions. Use the same disambiguated names as Projects.
pub(crate) fn allowance_names(s: &crate::state::App) -> impl Fn(&str) -> Option<String> + '_ {
    let known = computers::Known::new(s);
    let here = s.data.project_computers.this_computer();
    move |machine| {
        if Some(machine) == here {
            Some(known.here().to_owned())
        } else {
            known.peer(machine).map(str::to_owned)
        }
    }
}
mod draw;
mod entry;
mod folders;
mod forms;
mod heads;
mod heads_scenes;
mod kind;
mod locate;
mod no_folder;
mod no_folder_scenes;
mod packs;
mod paired;
mod paired_approval;
mod paired_folders;
mod places_scenes;
mod poll;
mod rebind;
pub(crate) mod removal;
mod scenes;
#[cfg(test)]
tests_in! { projects: mod tests; }

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
};

use alfonso_core::{
    gate::Operation,
    pane_keys::{self, Hints},
    panes::project_transfer as transfer,
    panes::projects::{
        self as rules, GroupRows, Offer, Pick, ProjectRow,
        cards::{self as card_rules, Line, Step},
    },
    wire::project_files::List,
    wire::projects::{Listing, Pack, PackChangePreview, Pending},
};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use crate::{holder::pane_key, state::App, views::Component};

pub(crate) use actions::picked_path;
pub(crate) use bring_scenes::BRING_SCENES;
pub(crate) use browse::{Opened as BrowseOpened, draw as draw_browser, key as browser_key};
pub(crate) use changes::move_refused;
pub(crate) use computers::computer_labels;
pub(crate) use entry::{
    add_on_another_computer, add_project, add_project_to, add_workspace, other_computers,
    workspace_name,
};
pub(crate) use folders::{
    FOLDER_SCENES, FolderCancel, folders_due, github_connected, send_folder_cancel,
};
pub(crate) use heads::{heads_in_sight, members as head_members, workspace_heads_of};
pub(crate) use heads_scenes::{HEADS_SCENES, SampleHead, place_heads};
pub(crate) use no_folder::place_refusal as no_folder_refusal;
pub(crate) use no_folder_scenes::NO_FOLDER_SCENES;
pub(crate) use places_scenes::PLACEMENT_SCENES;
pub(crate) use poll::poll;
pub(crate) use scenes::{
    GITHUB_CONNECTION_SCENES, KIND_SCENES, PACK_SCENES, fill_list, removal_stop, scene,
};

use super::Drawn;
use crate::state::{InWindow, Which, WindowId};

const SEARCH: &str = "projects-search-field";
const LIST: &str = "projects-list";
const DETAIL: &str = "projects-detail";
const PACK_BUTTON: &str = "projects-button-pack";
/// "Bring files…" on a project's page, where the keyboard goes back when
/// its review closes.
const BRING_BUTTON: &str = "projects-button-bring";

/// What the Projects place shares in every window: the search, the form
/// and the writes under way, and what the person last asked of them. The
/// row picked, whether its detail is open and the folds are each window's
/// own ([`Views`]).
#[derive(Default)]
pub(crate) struct State {
    query: TextEdit,
    form: Option<Form>,
    serial: u64,
    /// The rename field open in place of a project's name, in the pane and
    /// window it was opened from: only there does it show and take what is
    /// typed, as the form does.
    renaming: Option<Renaming>,
    /// A workspace's folder as last sent, by the workspace's id; `None`
    /// inside for no folder. Its row shows it from when the change goes out
    /// until the list read after it comes back.
    folder_sent: Option<(String, Option<String>)>,
    sending: Option<Target>,
    feedback: HashMap<Target, Feedback>,
    domain_menu: Option<(String, Option<String>)>,
    /// The list of domains arrived while a domain menu waited for it: the
    /// poll of the window showing that menu builds it again.
    domain_menu_due: bool,
    /// The question asked under a project's pack row before its pack
    /// changes, in the pane and window it was asked from: only there does
    /// it show and take presses, as the form does.
    pack_question: Option<PackQuestion>,
    /// The review shown under a project's Kind row before its kind
    /// changes, in the pane and window the kind was picked in: only there
    /// does it show and take presses.
    kind_review: Option<kind::Review>,
    rebind_review: Option<rebind::Review>,
    locate: locate::State,
    /// The memory pack picker open under a project's pack row, in the pane
    /// and window it was opened from: only there does it show and take
    /// presses, as the question does.
    pack_picker: Option<PackPicker>,
    /// A memory pack picked for a project in the Catalog place, waiting for
    /// the project's kind so its pack picker can open with the pack picked.
    handover: Option<Handover>,
    /// The change last pressed, kept until it is made so "Try again" can
    /// finish it the same way.
    pack_sent: Option<PackSent>,
    /// The pack each project had before the app moved it to its domain's
    /// default, so its row can offer that pack back. It is forgotten when
    /// the place closes: no read lists packs to pick from yet.
    had_packs: HashMap<String, Pack>,
    visit: u64,
    visible: bool,
    scene_focus: Option<&'static str>,
    /// The line saying what a paired computer made from a form, above the
    /// cards and detail of the pane the form was open in.
    made: Option<paired::Made>,
    /// The review of a paired computer's workspace folder, open under that
    /// computer's row in the pane and window it was opened from.
    folder_review: Option<paired_folders::Review>,
    /// The change on its way to a paired computer, while one is.
    paired_out: Option<paired::Out>,
    /// Numbers every change sent to a paired computer and every folder
    /// browser opened on one, so an answer is matched to its own.
    attempts: u64,
    /// Numbers each change a form or a paired folder review shows, so a
    /// press drawn for one change never acts on another.
    reviews: u64,
    /// Every new project folder a computer makes for this app session, and
    /// the watches that follow them: kept apart from any form, so closing a
    /// form, a window or the page never stops one.
    folders: folders::Jobs,
    /// The windows whose removal review has asked to be polled again when
    /// its next status read falls due. Never drawn.
    removal_timers: HashSet<WindowId>,
    /// Which windows show the list of projects, to notice when the person
    /// comes to it. Never drawn.
    looks: come_back::Looks,
    /// What the lines of the open form's Computer choice say, as the poll last
    /// saw it. What a paired computer shares is asked of its link as the link
    /// stands, and a change there tells no pane; this one does.
    offered: Vec<(String, bool)>,
}

impl State {
    /// Whether the form for a new project or workspace, or the field for a
    /// project's name, is open in some window.
    pub(crate) fn fills_in(&self) -> bool {
        self.form.is_some() || self.renaming.is_some()
    }

    #[cfg(test)]
    pub(crate) fn close_form(&mut self) {
        self.form = None;
    }

    /// The same for window `window` alone.
    pub(crate) fn fills_in_window(&self, window: WindowId) -> bool {
        self.form.as_ref().is_some_and(|form| form.window == window)
            || self
                .renaming
                .as_ref()
                .is_some_and(|renaming| renaming.window == window)
    }
}

/// The row picked in the Projects list in one window, whether its detail
/// is open, the workspaces folded, and whether the pane was last drawn
/// narrow and with how many cards to a row. Kept in the window's
/// `PaneViews`.
#[derive(Default)]
pub(crate) struct Views {
    cursor: Option<Pick>,
    opened: bool,
    closed: HashSet<Pick>,
    narrow_drawn: Cell<Option<bool>>,
    columns_drawn: Cell<usize>,
    /// The Bring files review open on the project page this window shows:
    /// each window holds at most one, and only it shows and takes presses.
    bring: Option<Bring>,
    /// The project whose page this window shows now, and when the showing
    /// began. Never drawn.
    showing: Option<Showing>,
}

/// A Bring files review of one source and destination folder of a project,
/// open in one pane of one window, with what the writes it pressed came to.
pub(super) struct Bring {
    pane: u64,
    review: transfer::Review,
    /// The part of the review the window shows besides its main part: the
    /// list of folders, the question before a backup, or a list's names.
    step: bring::Step,
    /// How the latest attempt this review pressed ended: only this review
    /// shows it.
    ended: Option<transfer::Settlement>,
    /// A copy into the review's destination folder was held by a write this
    /// review didn't press, or ended so that this preview can't be sent
    /// again: a copy needs a fresh preview first.
    spent: bool,
    /// A backup of the review's project on its source was held by a write
    /// this review didn't press: once it is released, the roster is read
    /// again before another backup can be pressed.
    run_held: bool,
    /// The destination's link and session the review last saw: a new one
    /// reads the destination's list of backup computers again. None while
    /// the destination has no link.
    destination_session: Option<crate::source::project_files::Session>,
}

/// One showing of a project's page in a window, from when the window shows
/// it until it shows something else.
pub(super) struct Showing {
    project: String,
    /// The poll the showing began in: a saved-pairs read asked before it
    /// doesn't serve it.
    since: u64,
    /// What the app's computers, links and saved pairs were when this
    /// showing last asked for reads: until one of them moves, it asks for
    /// none.
    checked: Option<crate::source::project_files::Stamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Target {
    Locate,
    Approval(String),
    Rebind(String),
    Domain(String),
    WorkspaceFolder(String),
    Pack(String),
    Form(u64),
    /// A project's new name, by the project's id.
    Name(String),
    /// A project's move to another workspace, by the project's id.
    Move(String),
    /// Only the answer to this review can release the pending removal.
    Removal(u64),
    /// A form's change on a paired computer, by that computer's machine id
    /// and the form's number.
    PairedForm(String, u64),
    /// A workspace's folder on a paired computer, by that computer's
    /// machine id and the workspace's id.
    PairedWorkspaceFolder(String, String),
    PairedApproval(Box<paired_approval::Folder>),
}

/// A project's name being changed in a field on its page.
struct Renaming {
    window: WindowId,
    pane: u64,
    project: String,
    name: TextEdit,
}

struct PackQuestion {
    window: WindowId,
    pane: u64,
    number: u64,
    project: String,
    offer: Offer,
    /// The project's own pack when the question opened.
    had: Option<Pack>,
    /// The project's kind when the question opened, as the app had read it.
    domain: Option<Option<String>>,
    /// The pack picked in the picker, or offered back, at the version the
    /// fleet selected then: the change goes only while that version still
    /// qualifies. None for the row's own change to the kind's default.
    picked: Option<Pack>,
    asked: bool,
    /// The preview read: `None` while it is out, `Some(None)` when it gave
    /// no answer.
    answer: Option<Option<PackChangePreview>>,
}

/// The list of memory packs for a project's kind, opened from its pack row.
struct PackPicker {
    window: WindowId,
    pane: u64,
    project: String,
    /// The project's kind, whose packs it lists; none for a project with no
    /// kind, which only a pack handed over from the Catalog place opens
    /// the picker for.
    domain: Option<String>,
    /// The pack picked in it, at the version listed when it was picked;
    /// none until the person picks one.
    picked: Option<Pack>,
    /// The line at its top when the Catalog place handed over a pack that
    /// doesn't serve the project's kind, so nothing is picked.
    other_kind: Option<String>,
    /// The person picked "Use the default" rather than a pack by name: the
    /// project would stop pinning a pack and follow its kind's default.
    default_picked: bool,
}

/// A memory pack the Catalog place handed over for a project: the window
/// it was picked in, where the project opens, and the pack by name.
struct Handover {
    window: WindowId,
    project: String,
    pack: String,
}

struct PackSent {
    project: String,
    /// For a change to the default, the pack the project leaves, which its
    /// row then offers back; `None` when the change goes back to a pack.
    had: Option<Pack>,
    visit: u64,
}

struct Feedback {
    words: String,
    retry: Option<Pending>,
    detail_agent: Option<String>,
    /// For a local refusal of `cannot_ask`, the app's own sentence before
    /// any service advice. Draws the offer element from it so a changed
    /// service state is seen without re-sending anything.
    cannot_ask_first: Option<String>,
}

/// Once the service says this computer can ask after setting that check up,
/// the old cannot-ask refusals go and the refused controls stand as before.
pub(crate) fn drop_cannot_ask_feedback(s: &mut App) -> bool {
    let before = s.panes.projects.feedback.len();
    s.panes
        .projects
        .feedback
        .retain(|_, feedback| feedback.cannot_ask_first.is_none());
    s.panes.projects.feedback.len() != before
}

/// Builds the page scene's local cannot-ask refusal on a folder approval.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn cannot_ask_refusal_scene(s: &mut App) {
    scenes::scene(s, "refused");
    let first = alfonso_core::wire::projects::presence_words(
        alfonso_core::wire::projects::PRESENCE_UNAVAILABLE,
    )
    .unwrap_or("");
    let target = Target::Approval("~/Work/side/field-journal".into());
    if let Some(feedback) = s.panes.projects.feedback.get_mut(&target) {
        feedback.words =
            alfonso_core::wire::projects::cannot_ask_words(first, s.data.operator_prompt())
                .into_owned();
        feedback.cannot_ask_first = Some(first.to_owned());
    }
}

/// The form that adds a project or a workspace. One is open at a time, in
/// the pane and window it was opened from: only there does it show and take
/// what is typed and pressed, so another window showing the same list never
/// sends it.
struct Form {
    window: WindowId,
    pane: u64,
    number: u64,
    kind: FormKind,
    read: u64,
    workspace_name: TextEdit,
    workspace_folder: Option<String>,
    project_name: TextEdit,
    project_folder: Option<String>,
    /// The person ticked "This project has no folder": the project is made
    /// with none, and can never get one.
    no_folder: bool,
    partly_added: bool,
    new_workspace: Option<String>,
    /// Whether the project's folder holds a Git repository, checked when
    /// the folder is picked.
    git: Option<bool>,
    /// The kind the person picked in the form; `None` while it follows the
    /// folder, and `Some(None)` for no kind.
    project_kind: Option<Option<String>>,
    /// The computer the form adds to. Every form opens on this one.
    place: paired::Place,
    /// The name a paired computer's folder browser last put in the
    /// project's name: the name follows the next folder chosen only while
    /// it still reads so.
    suggested: Option<String>,
    /// The change pressed on a paired computer, once a step of it was
    /// confirmed or its add went unanswered: kept whole for Try again, or
    /// ended for good.
    plan: Option<paired::Plan>,
    /// The number of the change the form shows now: it moves on whenever
    /// what Add or Try again would send could differ, even back to what it
    /// was, and keys the form's buttons, so a press held across a change
    /// lands on nothing.
    review: u64,
    /// What the form showed when `review` was last numbered, as a hash.
    reviewed: u64,
    /// The offers of the paired computer its folders were chosen over: a
    /// folder chosen there is dropped once those offers no longer stand,
    /// even if the same link offers them again.
    chosen_on: Option<alfonso_core::wire::conn::DetailsCatalog>,
    /// A new project in a workspace that is already there: what its Start
    /// with chose, and for a folder the computer makes, what it holds.
    new: folders::New,
}

#[derive(Clone)]
enum FormKind {
    Project { workspace: String, name: String },
    Workspace,
}

#[derive(Clone)]
enum Action {
    AddWorkspace,
    /// "Import from Magic Context 0.49…": opens the import sheet.
    Import049,
    AddProject {
        workspace: String,
        name: String,
    },
    /// A workspace's folder "Change…": opens its menu, by workspace id.
    FolderMenu(String),
    /// A project's More button: opens its menu, by project id.
    More(String),
    WorkspaceMore(String),
    /// The rename field's Cancel.
    CancelRename,
    /// The rename field's Rename.
    SubmitRename,
    Approve(String),
    Rebind(rebind::Folder),
    RebindCancel,
    RebindConfirm(u64),
    Locate(locate::Press),
    CheckFolder(String),
    ApproveThere(Box<paired_approval::Folder>),
    DomainMenu {
        project: String,
        present: Option<String>,
    },
    PackOffer {
        project: String,
        offer: Offer,
    },
    PackCancel,
    /// The question's change, as drawn for the question of that number.
    PackConfirm(u64),
    /// The kind review's Cancel.
    KindCancel,
    /// "Change kind", as drawn for the kind review of that number: a press
    /// counts only while that review is the one shown.
    KindConfirm(u64),
    /// "Change…" on the pack row: opens the pack picker.
    PackPicker {
        project: String,
        domain: String,
    },
    /// A pack in the picker, at the version it was listed with.
    PackChoose(Pack),
    /// "Use ‹pack›…": asks about the change to the pack picked, as drawn for
    /// that pack at that version.
    PackUse(Pack),
    /// "Use the default" in the picker, picked apart from any pack by name.
    PackChooseDefault,
    /// "Use the default…" under the picker: asks about following the
    /// kind's default, whichever pack and version that resolves to.
    PackUseDefault,
    PackPickerCancel,
    /// The new project's Kind field: opens its menu.
    FormKind,
    /// The new project's "This project has no folder" tick.
    FormNoFolder,
    Agent(String),
    MoveHeadDetails(String),
    /// "Hire an Alfonso…" on a project's page, by project id.
    Hire(String),
    HireAddedProject(u64),
    /// "Hire a workspace head…" on a workspace's page, by workspace id.
    HireCto(String),
    WorkspaceProject {
        row: usize,
        pick: Pick,
    },
    CancelForm,
    AddMissingWorkspace(u64),
    ChooseFormFolder {
        workspace: bool,
    },
    ReadFormAgain,
    /// Add, as drawn for the form's reviewed change of that number: a
    /// press counts only while the form still shows that change.
    SubmitForm(u64),
    Retry(Target),
    /// Try again under a paired change, as drawn for the form's reviewed
    /// change of that number.
    RetryPaired {
        target: Target,
        review: u64,
    },
    Back,
    /// The form's Computer choice: opens its menu.
    ComputerMenu,
    /// Change… on a paired computer's folder row of a workspace: opens its
    /// menu, by the computer's machine id and the workspace's id.
    PeerFolderMenu {
        machine: String,
        workspace: String,
    },
    /// The paired workspace folder review's Cancel.
    FolderReviewCancel,
    /// The review's last button, which sends the change, as drawn for the
    /// review of that number.
    FolderReviewUse(u64),
    /// "Bring files…" on a project's page: opens a review of that source
    /// and destination folder in the window.
    BringOpen(Box<transfer::Choice>),
    /// A press in a review that changes only which part of it shows.
    BringView(bring::Press),
    /// Reads the destination's list of backup computers again for the
    /// review with that id, after the last read failed or didn't find the
    /// source.
    BringRosterAgain(u64),
    /// "Back up now…", as drawn for the review with that id and the backup
    /// the operation names.
    BringBackup(u64, Operation),
    /// A preview of the files a copy would change: of the latest backup
    /// when `latest`, otherwise of the one the review's own backup made.
    BringPreview {
        review: u64,
        latest: bool,
    },
    /// Show more under one of the preview's lists.
    BringMore {
        review: u64,
        list: List,
    },
    /// Bring files, or Refresh for a pair brought through before, as drawn
    /// for the review with that id and the copy the operation names.
    BringSend(u64, Operation),
    /// Try again on a write whose answer was lost, as drawn for its attempt
    /// and what that attempt's press authorizes.
    BringTryAgain(transfer::Attempt, Operation),
    /// The way out of a write whose answer was lost, as drawn for its
    /// attempt: the write is let go.
    BringExit(transfer::Attempt),
    /// Back from a preview: the review starts again on the same folders,
    /// with no preview and no backup point of its own.
    BringBack(u64),
    /// Cancel or Done: the review closes.
    BringClose(u64),
    /// Reads a computer's saved pairs again after its read failed, by its
    /// machine id.
    BringSourcesAgain(String),
    /// A new project's Start with choice: opens its menu.
    StartMenu,
    /// The GitHub App choice: opens the menu of accounts.
    AccountMenu,
    /// The Repository choice: opens the menu of repositories.
    RepositoryMenu,
    /// Check again on the GitHub choice, as drawn for the form's review of
    /// that number: repeats only the read that failed or waited.
    VaultCheckAgain(u64),
    GithubConnection(alfonso_core::sign_ins::connect_github::Action),
    /// "Put it in the chat" beside what the person can ask of a Fonso for the
    /// project's GitHub repository: the words go into the message box of this
    /// one, the project's head.
    WatchInChat(String),
    /// Choose… for the workspace's folder when a new folder has none to go
    /// in.
    ChooseWorkspaceRoot,
    /// Try again on an Add whose answer never came, as drawn for the
    /// form's review of that number: the very same request.
    FolderTryAgain(u64),
    /// Check again under a job's progress, as drawn for the form's review
    /// of that number: reads its status, or the project list, once more.
    JobCheckAgain(u64),
    FolderFailureProject(u64),
    /// View project on a job done, as drawn for that review.
    ViewProject(u64),
    /// Back to form on a job cancelled, as drawn for that review.
    BackToForm(u64),
}

impl Action {
    fn id(&self) -> String {
        let id = match self {
            Self::AddWorkspace => "workspace-add",
            Self::Import049 => "import049",
            Self::AddProject { .. } => "project-add",
            Self::FolderMenu(_) => "folder",
            Self::More(_) => "more",
            Self::WorkspaceMore(_) => "workspace-more",
            Self::CancelRename => "rename-cancel",
            Self::SubmitRename => "rename",
            Self::Approve(path) => return format!("projects-button-approve:{path}"),
            Self::Rebind(folder) => return format!("projects-use-folder:{}", folder.path),
            Self::Locate(press) => return press.key(),
            Self::MoveHeadDetails(id) => return format!("projects-move-head-details:{id}"),
            Self::CheckFolder(path) => return format!("projects-button-check:{path}"),
            Self::ApproveThere(folder) => return folder.key(),
            Self::DomainMenu { .. } => "domain",
            Self::PackOffer { .. } | Self::PackPicker { .. } => return PACK_BUTTON.into(),
            Self::PackCancel => "pack-cancel",
            Self::KindCancel => "kind-cancel",
            Self::KindConfirm(_) => "kind-change",
            Self::PackConfirm(_) => "pack-change",
            Self::PackChoose(pack) => return format!("projects-pack-choice:{}", pack.name),
            Self::PackUse(_) => "pack-use",
            Self::PackChooseDefault => return "projects-pack-choice-default".into(),
            Self::PackUseDefault => "pack-use-default",
            Self::PackPickerCancel => "pack-picker-cancel",
            Self::FormKind => "form-kind",
            Self::FormNoFolder => "no-folder",
            Self::Agent(id) => return format!("projects-agent-{id}"),
            Self::Hire(_) => "hire",
            Self::HireAddedProject(_) => "hire-added-project",
            Self::HireCto(_) => "hire-cto",
            Self::WorkspaceProject { row, .. } => return format!("projects-row:{row}"),
            Self::CancelForm => "cancel",
            Self::AddMissingWorkspace(_) => "add-missing-workspace",
            Self::ChooseFormFolder { workspace: false } => "choose",
            Self::ChooseFormFolder { workspace: true } => "choose-workspace",
            Self::ReadFormAgain => "read-again",
            Self::SubmitForm(_) => "add",
            Self::Retry(target) | Self::RetryPaired { target, .. } => {
                return format!("projects-retry-{target:?}");
            }
            Self::Back => "back",
            Self::ComputerMenu => "computer",
            Self::PeerFolderMenu { machine, .. } => {
                return format!("projects-button-folder-on:{machine}");
            }
            Self::FolderReviewCancel => "folder-review-cancel",
            Self::FolderReviewUse(_) => "folder-review-use",
            Self::BringOpen(_) => return BRING_BUTTON.into(),
            Self::BringView(press) => return press.id(),
            Self::BringRosterAgain(_) => "bring-roster-again",
            Self::BringBackup(..) => "bring-backup",
            Self::BringPreview { latest: false, .. } => "bring-preview",
            Self::BringPreview { latest: true, .. } => "bring-preview-latest",
            Self::BringMore { list, .. } => {
                return format!("projects-button-bring-more:{}", list.key());
            }
            Self::BringSend(..) => "bring-send",
            Self::BringTryAgain(..) => "bring-try-again",
            Self::BringExit(_) => "bring-exit",
            Self::BringBack(_) => "bring-back",
            Self::BringClose(_) => "bring-close",
            Self::BringSourcesAgain(machine) => {
                return format!("projects-button-bring-sources-again:{machine}");
            }
            Self::StartMenu => "start-with",
            Self::AccountMenu => "github-account",
            Self::RepositoryMenu => "github-repository",
            Self::VaultCheckAgain(_) => "github-check-again",
            Self::GithubConnection(action) => action.id(),
            Self::WatchInChat(_) => "github-watch-in-chat",
            Self::ChooseWorkspaceRoot => "choose-workspace-root",
            Self::FolderTryAgain(_) => "folder-try-again",
            Self::JobCheckAgain(_) => "job-check-again",
            Self::RebindCancel => "projects-rebind-cancel",
            Self::RebindConfirm(_) => "projects-rebind-confirm",
            Self::FolderFailureProject(_) => "folder-failure-project",
            Self::ViewProject(_) => "view-project",
            Self::BackToForm(_) => "back-to-form",
        };
        format!("projects-button-{id}")
    }
}

enum Selection<'a> {
    Workspace(GroupRows<'a>),
    /// The projects in no workspace.
    Unplaced(GroupRows<'a>),
    Project {
        row: ProjectRow<'a>,
        workspace: Option<&'a str>,
    },
}

fn selection(s: &App, which: impl Which) -> Option<Selection<'_>> {
    let list = s.data.projects.registry.as_ref()?;
    let pick = s.windows.get(which).panes.projects.cursor.as_ref()?;
    for group in rules::groups(list, "") {
        if group.group.key() == *pick {
            return Some(if group.group.workspace.is_some() {
                Selection::Workspace(group)
            } else {
                Selection::Unplaced(group)
            });
        }
        if let Some(&row) = group.projects.iter().find(|row| row.key() == *pick) {
            return Some(Selection::Project {
                row,
                workspace: group.group.workspace.map(|w| w.name.as_str()),
            });
        }
    }
    None
}

impl State {
    /// The form open in pane `pane` of the window `window`, if it is there.
    fn form_in(&self, window: WindowId, pane: u64) -> Option<&Form> {
        self.form
            .as_ref()
            .filter(|form| form.window == window && form.pane == pane)
    }

    /// The pack question asked from `pane` in the window `window`, if that
    /// is where the one open was asked.
    fn pack_question_in(&self, window: WindowId, pane: u64) -> Option<&PackQuestion> {
        self.pack_question
            .as_ref()
            .filter(|question| question.window == window && question.pane == pane)
    }

    /// The pack picker opened from `pane` in the window `window`, if that is
    /// where the one open was opened.
    fn pack_picker_in(&self, window: WindowId, pane: u64) -> Option<&PackPicker> {
        self.pack_picker
            .as_ref()
            .filter(|picker| picker.window == window && picker.pane == pane)
    }

    /// The rename field opened from `pane` in the window `window`, if that
    /// is where the one open was opened.
    fn renaming_in(&self, window: WindowId, pane: u64) -> Option<&Renaming> {
        self.renaming
            .as_ref()
            .filter(|renaming| renaming.window == window && renaming.pane == pane)
    }
}

/// Whether the window `window` shows a pack picker, a question about a
/// pack picked in one, or waits to open a picker for a pack handed over
/// from the Catalog place: each rests on the catalog's record of what is
/// installed, which then needs reading.
pub(crate) fn pack_picker_open(s: &App, window: WindowId) -> bool {
    let state = &s.panes.projects;
    state
        .handover
        .as_ref()
        .is_some_and(|handover| handover.window == window)
        || state.pack_picker.as_ref().is_some_and(|picker| {
            picker.window == window && visible(s, window) == Some(picker.pane)
        })
        || state.pack_question.as_ref().is_some_and(|question| {
            question.picked.is_some()
                && question.window == window
                && visible(s, window) == Some(question.pane)
        })
}

fn row_key(pick: &Pick) -> String {
    match pick {
        Pick::Workspace(id) => format!("projects-workspace:{id}"),
        Pick::Project(id) => format!("projects-project:{id}"),
        Pick::WorkspaceWithoutId(index) => format!("projects-workspace-without-id:{index}"),
        Pick::ProjectWithoutId(index) => format!("projects-project-without-id:{index}"),
        Pick::Unplaced => "projects-workspace:none".into(),
    }
}

fn show_pick(s: &mut App, pick: Pick, open: bool, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    // A deliberate pick in the window is the next thing the person does
    // there: what a paired computer made from a form is said no longer.
    if s.panes
        .projects
        .made
        .as_ref()
        .is_some_and(|made| made.window == window)
    {
        s.panes.projects.made = None;
    }
    if s.windows.get(window).panes.projects.cursor.as_ref() != Some(&pick) {
        s.windows.get_mut(window).panes.projects.cursor = Some(pick);
        // A folder picker opened for the page left behind sets nothing.
        s.windows.get_mut(window).gate.drop_pick();
        let state = &mut *s.panes.projects;
        state.locate.leave(window);
        // A paired workspace folder's review goes with its page, unless
        // its change is out.
        if state.folder_review.as_ref().is_some_and(|review| {
            review.window == window && review.pane == pane && state.paired_out.is_none()
        }) {
            state.folder_review = None;
        }
        // The rename field goes with the page, unless its name is on its way.
        if state.renaming.as_ref().is_some_and(|renaming| {
            renaming.window == window
                && renaming.pane == pane
                && state.sending != Some(Target::Name(renaming.project.clone()))
        }) {
            state.renaming = None;
        }
        if state
            .pack_question
            .as_ref()
            .is_some_and(|question| question.window == window && question.pane == pane)
        {
            state.pack_question = None;
        }
        if state
            .rebind_review
            .as_ref()
            .is_some_and(|review| review.window == window && review.pane == pane)
        {
            state.rebind_review = None;
        }
        if !matches!(
            state.sending,
            Some(Target::Form(_) | Target::PairedForm(..))
        ) && state.form_in(window, pane).is_some()
        {
            state.form = None;
        }
        // A Bring files review goes with its project's page; a write it
        // pressed stays held, and its record is shown wherever a review of
        // the same target opens.
        if s.windows
            .get(window)
            .panes
            .projects
            .bring
            .as_ref()
            .is_some_and(|bring| bring.pane == pane)
        {
            s.windows.get_mut(window).panes.projects.bring = None;
        }
    }
    if open && !s.windows.get(window).panes.projects.opened {
        s.windows.get_mut(window).panes.projects.opened = true;
    }
    crate::ui::focus(tx, pane_key(pane));
    s.wake_for_poll();
}

fn narrow(s: &App, which: impl Which, pane: u64) -> bool {
    let drawn = &s.windows.get(which).panes.projects.narrow_drawn;
    if let Some([width, _]) = super::room(pane)
        && Some(card_rules::narrow(width)) != drawn.get()
    {
        drawn.set(Some(card_rules::narrow(width)));
    }
    drawn.get().unwrap_or(true)
}

/// How many cards stand in a row of pane `pane`, as the pane was last drawn:
/// the arrow keys move through the rows the person sees, and outside a draw
/// the pane's width may not be known.
fn columns(s: &App, which: impl Which, pane: u64) -> usize {
    let narrow = narrow(s, which, pane);
    let drawn = &s.windows.get(which).panes.projects.columns_drawn;
    if let Some([width, _]) = super::room(pane) {
        let columns = card_rules::columns(card_rules::cards_width(width, narrow));
        if columns != drawn.get() {
            drawn.set(columns);
        }
    }
    drawn.get().max(1)
}

/// The workspaces and projects the place's search finds in `list`: by a
/// project's name, folder, repository or the names of its Alfonsos.
fn found<'a>(s: &App, list: &'a Listing, query: &str) -> Vec<GroupRows<'a>> {
    card_rules::search(list, query, &s.data.fleet, |agent| {
        s.agent(agent)
            .and_then(|agent| agent.reference_project.as_ref())
    })
}

/// The key of the virtual row that draws `line`. A row of cards is keyed
/// by its first card and the number of cards to a row, so a row that holds
/// other cards after the pane changes width is a new row.
fn line_key(groups: &[GroupRows<'_>], line: Line, columns: usize) -> String {
    match line {
        Line::Heading { group } => format!("slot-{}", row_key(&groups[group].group.key())),
        Line::Cards { group, from, .. } => format!(
            "slot-{columns}-{}",
            row_key(&groups[group].projects[from].key())
        ),
    }
}

/// The keys the status bar names for the place: the arrows step through
/// the cards, and on a workspace's heading left and right fold it.
pub(crate) fn hints(s: &InWindow) -> Hints {
    match s.window().panes.projects.cursor.as_ref() {
        Some(pick) if card_rules::heading(pick) => pane_keys::PROJECTS_WORKSPACE,
        _ => pane_keys::PROJECTS,
    }
}

pub(crate) fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    Some(draw::pane(s, pane))
}

/// A project domain the app already read; callers must not start a read for it.
pub(crate) fn held_domain_words(s: &App, project: &str) -> Option<String> {
    s.data
        .projects
        .facts
        .domains
        .get(project)?
        .as_deref()
        .map(|domain| rules::kind_title(domain, kinds(s)))
}

/// Reads the kinds of project for the Catalog place, whose memory packs
/// say the kinds they are for by the kinds' titles.
pub(crate) fn read_kinds(s: &mut App) {
    if crate::source::projects::connected(s) {
        let visit = s.panes.projects.visit;
        crate::source::projects::read(s, crate::source::projects::Read::Kinds(visit));
    }
}

/// Reads the list of projects for another place in sight that needs it,
/// when the Projects place would read it: once, and again after a failure
/// or over a new connection.
pub(crate) fn read_list(s: &mut App) {
    if crate::source::projects::connected(s) {
        poll::read_list(s);
    }
}

/// The projects a memory pack can be used for, from the list of projects
/// as last read: each one with an id, by its id and name, in the order of
/// their names, and of their ids for one name. None before the list has been
/// read.
pub(crate) fn projects(s: &App) -> Option<Vec<(String, String)>> {
    let list = s.data.projects.registry.as_ref()?;
    let mut projects: Vec<(String, String)> = list
        .projects
        .iter()
        .flatten()
        .filter_map(|project| Some((project.id()?.to_owned(), project.name.clone())))
        .collect();
    projects.sort_by_cached_key(|(id, name)| (name.to_lowercase(), id.clone()));
    Some(projects)
}

pub(crate) use packs::{hand_over, show_project};

/// The kinds of project as Entorhinal last gave them, whose titles name
/// them; none while it hasn't, or doesn't offer them yet.
pub(crate) fn kinds(s: &App) -> Option<&[alfonso_core::wire::projects::kinds::Kind]> {
    match &s.data.projects.kinds {
        Some(alfonso_core::wire::projects::kinds::Answer::Read(kinds)) => Some(kinds),
        _ => None,
    }
}

pub(crate) fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Tab && !ev.mods.cmd && !ev.mods.alt && !ev.mods.ctrl && !ev.mods.logo {
        return draw::focus_next(s, pane, ev.mods.shift, tx);
    }
    if ev.mods != Mods::default() && crate::ui::typed::sign(ev) != Some("/") {
        return false;
    }
    let key = match &ev.key {
        Key::Up => "up",
        Key::Down => "down",
        Key::Left => "left",
        Key::Right => "right",
        Key::Enter => "enter",
        Key::Escape => "escape",
        Key::Text(letter) => letter,
        _ => return false,
    };
    let window = s.windows.id_of(tx.window_key());
    match rules::key(key) {
        Some(rules::Key::Search) if s.panes.projects.form_in(window, pane).is_none() => {
            if narrow(s, window, pane) && s.windows.get(window).panes.projects.opened {
                s.windows.get_mut(window).panes.projects.opened = false;
            }
            crate::ui::focus_when_shown(tx, SEARCH);
        }
        Some(rules::Key::Back) => {
            if locate::back(s, window, pane, tx) {
                return true;
            }
            // A part of a Bring files review other than its main part closes
            // first; then Escape closes the review, and the keyboard goes
            // back to the button that opened it.
            if tx.focused() != Some(SEARCH) && bring::back(s, pane, tx) {
                return true;
            }
            let reviewed = bring::open_choice(s, window, pane);
            let handled = actions::back(s, pane, tx);
            if let Some(choice) = reviewed
                && bring::open_choice(s, window, pane).is_none()
            {
                bring::hand_back(s, window, pane, &choice, tx);
            }
            return handled;
        }
        Some(rules::Key::Arrow(arrow)) if s.panes.projects.form_in(window, pane).is_none() => {
            let Some(list) = s.data.projects.registry.as_ref() else {
                return false;
            };
            let query = &s.panes.projects.query.text;
            let searching = !query.is_empty();
            let groups = found(s, list, query);
            let columns = columns(s, window, pane);
            let own = &s.windows.get(window).panes.projects;
            let lines = card_rules::lines(&groups, &own.closed, searching, columns);
            let step = card_rules::step(
                &groups,
                &lines,
                &own.closed,
                searching,
                own.cursor.as_ref(),
                arrow,
            );
            // The row to bring into sight is the one holding the new pick:
            // a row not built yet has no card in it to scroll to.
            let target = match &step {
                Step::To(pick) => lines
                    .iter()
                    .find(|&&line| card_rules::picks(&groups, line).contains(pick))
                    .map(|&line| line_key(&groups, line, columns)),
                _ => None,
            };
            match step {
                Step::To(pick) => {
                    show_pick(s, pick, false, pane, tx);
                    if let Some(target) = target {
                        tx.scroll_into_view_in(LIST, target);
                    }
                }
                Step::Fold(open) => {
                    let own = &s.windows.get(window).panes.projects;
                    if let Some(pick) = own.cursor.clone()
                        && own.closed.contains(&pick) == open
                    {
                        let own = &mut s.windows.get_mut(window).panes.projects;
                        if open {
                            own.closed.remove(&pick);
                        } else {
                            own.closed.insert(pick);
                        }
                    }
                }
                Step::Stay => {}
            }
        }
        Some(rules::Key::Act) => {
            if !tx.key_repeat() {
                if narrow(s, window, pane) && !s.windows.get(window).panes.projects.opened {
                    if let Some(pick) = s.windows.get(window).panes.projects.cursor.clone() {
                        show_pick(s, pick, true, pane, tx);
                    }
                } else if let Some(action) = draw::action(s, window, pane, tx.focused()) {
                    // Only a control the pane draws, and can be pressed now,
                    // is pressed: the same list Tab steps through.
                    bring::act(s, action, pane, tx);
                } else {
                    return false;
                }
            }
        }
        _ => return false,
    }
    true
}

/// The project whose own page window `which` shows in this place, if it
/// shows one: what a quick session started there is about.
pub(crate) fn page_shown(s: &App, which: impl Which) -> Option<String> {
    actions::detail_project(s, s.windows.id_of(which)).map(|(_, project)| project)
}

fn visible(s: &App, which: impl Which) -> Option<u64> {
    s.shown_panes(which)
        .into_iter()
        .find(|(_, part)| *part == Component::Projects)
        .map(|(pane, _)| pane)
}

/// What of Projects a window shows that has something to say about the
/// GitHub connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShowsGithub {
    /// A new project's form.
    Form,
    /// A project's page.
    Project,
}

pub(crate) fn shows_github(s: &App, window: WindowId) -> Option<ShowsGithub> {
    let pane = visible(s, window)?;
    if s.panes.projects.form_in(window, pane).is_some() {
        return Some(ShowsGithub::Form);
    }
    actions::detail_project(s, window).map(|_| ShowsGithub::Project)
}

/// The GitHub repository, as `owner/name`, of the project whose page a
/// window shows.
pub(crate) fn shown_repository(s: &App, window: WindowId) -> Option<String> {
    let (_, id) = actions::detail_project(s, window)?;
    repository_of(s, s.data.projects.registry.as_ref()?.project(&id)?)
}

fn repository_of(s: &App, project: &alfonso_core::wire::projects::Project) -> Option<String> {
    rules::cards::about(&s.data.fleet, project, |id| {
        s.agent(id)
            .and_then(|agent| agent.reference_project.as_ref())
    })
    .repository
}

/// The name of a project of the list held that has the GitHub repository
/// `full_name` already.
fn project_with<'a>(s: &'a App, full_name: &str) -> Option<&'a str> {
    let projects = s.data.projects.registry.as_ref()?.projects.as_ref()?;
    projects
        .iter()
        .find(|project| {
            repository_of(s, project)
                .is_some_and(|held| rules::cards::same_repository(&held, full_name))
        })
        .map(|project| project.name.as_str())
}

impl State {
    fn prompted_write_pending(&self) -> bool {
        // Even a change that usually answers at once can open the system's
        // confirmation prompt. Wait for its answer before offering another.
        self.sending.is_some()
    }
}

/// A control for bringing files as it was drawn, for a test to press now
/// or later.
#[cfg(test)]
pub(crate) struct TransferControl {
    action: Action,
    pane: u64,
}

/// For a test: the keys of the controls for bringing files that the
/// window `which` offers now, in the order Tab reaches them.
#[cfg(test)]
pub(crate) fn transfer_keys(s: &App, which: WindowId) -> Vec<String> {
    visible(s, which)
        .map(|pane| actions::transfer_controls(s, which, pane))
        .unwrap_or_default()
        .into_iter()
        .map(|(key, _)| key)
        .collect()
}

/// For a test: the control keyed `key` in the window `which`, as drawn now.
#[cfg(test)]
pub(crate) fn transfer_control(s: &App, which: WindowId, key: &str) -> Option<TransferControl> {
    let pane = visible(s, which)?;
    actions::transfer_action(s, which, pane, Some(key))
        .map(|action| TransferControl { action, pane })
}

/// For a test: presses `control` in the window `tx` runs in, as Return on
/// it does.
#[cfg(test)]
pub(crate) fn press_transfer(s: &mut App, control: TransferControl, tx: &mut Tx) {
    actions::activate(s, control.action, control.pane, tx);
}

/// For a test: opens project `project`'s page in the window `tx` runs in,
/// as an arrow key and Return do.
#[cfg(test)]
pub(crate) fn show_project_page(s: &mut App, project: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let pane = visible(s, window).expect("the Projects pane");
    show_pick(s, Pick::Project(project.into()), true, pane, tx);
}

/// For a test: has the window `which`, which Rune doesn't draw, show
/// project `project`'s page, as its own arrow key and Return would.
#[cfg(test)]
pub(crate) fn pick_project_in(s: &mut App, which: WindowId, project: &str) {
    let own = &mut s.windows.get_mut(which).panes.projects;
    own.cursor = Some(Pick::Project(project.into()));
    own.opened = true;
}

/// For a test: the Bring files review open in the window `which`, and how
/// the latest attempt it pressed ended.
#[cfg(test)]
pub(crate) fn bring_review(
    s: &App,
    which: WindowId,
) -> Option<(&transfer::Review, Option<&transfer::Settlement>)> {
    let bring = s.windows.get(which).panes.projects.bring.as_ref()?;
    Some((&bring.review, bring.ended.as_ref()))
}

/// Gives every refusal note on the page words that name a command and no
/// local cannot-ask fact, as a refusal from another computer stands. For tests.
#[cfg(test)]
pub(crate) fn mark_feedback_all_foreign_for_test(s: &mut App, words: &str) {
    for feedback in s.panes.projects.feedback.values_mut() {
        feedback.words = words.to_owned();
        feedback.cannot_ask_first = None;
    }
}
