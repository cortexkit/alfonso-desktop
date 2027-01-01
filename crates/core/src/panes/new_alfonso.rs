//! New Alfonso, from the command list: the person picks or makes a
//! workspace, picks a project or makes one (from a folder, or with no
//! folder by the name typed), and fills the hire form, all in the command
//! list's one box. The shared picker gives each list its rows and words.
//! This module keeps the steps, how Esc and Backspace go back a step, and
//! what one press on Hire authorises when it needs a workspace or project
//! made first. The app draws the steps and runs their calls.
//!
//! Entorhinal makes a workspace only together with its first project, so
//! a new workspace's next step is always that project. Nothing is
//! made before the press on Hire; that one press then makes the workspace
//! or project and, once it is made, the hire.
//!
//! Prefrontal hires only into a workspace. So for a listed project that
//! belongs to none, the steps ask which one it should go into, and the press
//! on Hire moves it there before the hire.

use sentences::{Language, text};

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::agent_details::PersonaChoices;
use crate::wire::projects::{
    ApprovalState, Failure, Listing, NewProject, NewWorkspace, Pending, Workspace, Write,
};

use super::{details_dialog::Reading, hire::Form, projects as places};

pub mod picker;

#[cfg(test)]
mod tests;

/// A persona list belongs to the whole wizard, not the project picked for Hire.
#[derive(Default)]
pub struct Personas {
    read: Reading<PersonaChoices>,
    retried: bool,
}

impl Personas {
    pub fn resume_read(&mut self) {
        if self.read == Reading::InFlight {
            self.read = Reading::Queued;
        }
    }

    pub fn due(&self, in_hire: bool) -> bool {
        self.read == Reading::Queued || (in_hire && self.read == Reading::Failed && !self.retried)
    }

    pub fn start(&mut self) {
        self.retried = self.read == Reading::Failed;
        self.read = Reading::InFlight;
    }

    pub fn finish<E>(&mut self, result: Result<PersonaChoices, E>) {
        self.read.finish(result);
    }

    pub fn fill(&self, form: &mut Form) {
        if self.read == form.personas {
            form.personas_unchanged();
            return;
        }
        match &self.read {
            Reading::Queued => (),
            Reading::InFlight => form.personas = Reading::InFlight,
            Reading::Read(read) => form.finish_personas(Ok(read.clone())),
            Reading::Failed => form.personas = Reading::Failed,
        }
    }
}

/// The row of the command list that starts the steps.
pub const START: &str = "New Fonso\u{2026}";
pub const START_DETAIL: &str = "Pick a workspace and a project, then hire";
/// The command list's section that holds the rows that make something new.
pub const CREATE: &str = "Create";
/// The first crumb of every step, and what a screen reader calls the list.
pub const CRUMB: &str = "New Fonso";
pub const NEW_WORKSPACE: &str = "New workspace\u{2026}";
pub const ANOTHER_COMPUTER: &str = "On another computer…";
/// What a new workspace's row says comes next: its first project, which
/// the project step makes from a folder or with none.
pub const FIRST_PROJECT: &str = "Next, make its first project";
pub const FROM_FOLDER: &str = "New project from a folder\u{2026}";
/// The project step's row for a project with no folder, made by the name
/// typed.
pub const NO_FOLDER: &str = "New project without a folder\u{2026}";
/// The title of the system's folder picker the project step opens.
pub const PICKER_TITLE: &str = "Choose a project folder";
/// What Return does on a step, in the foot.
pub const PICK_HINT: &str = "Pick";
/// What Esc does once nothing is typed, in the foot.
pub const BACK: &str = "Back";
pub const READING: &str = "Reading the workspaces\u{2026}";
pub const UNREAD: &str = "The workspaces can’t be read right now.";

/// The kind of the one operation a press on Hire authorises when it makes
/// a workspace or project before the hire ([`operation`]).
pub const KIND: &str = "alfonso.new";

/// The name of project `id` when a hire into it needs a workspace picked
/// first: the registry lists it in none. None for any other project, and
/// while the registry didn't list the workspaces there are to pick from.
pub fn unplaced<'a>(list: &'a Listing, id: &str) -> Option<&'a str> {
    list.workspaces.as_ref()?;
    let project = list.project(id)?;
    project
        .workspace_id
        .as_deref()
        .is_none_or(str::is_empty)
        .then_some(project.name.as_str())
}

pub use new_fonso::{Space, Spot};

fn space_name(space: &Space) -> &str {
    match space {
        Space::Listed { name, .. } | Space::New { name } => name,
        Space::Unassigned => "No workspace",
    }
}

/// Where the steps stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Pick or make a workspace.
    #[default]
    Workspace,
    /// Pick a project of the workspace, make one from a folder, or hire
    /// the workspace's head.
    Project(Space),
    /// Pick or make the workspace that this listed project, which belongs to
    /// none, goes into.
    WorkspaceFor { id: String, name: String },
    /// The hire form, filled for the place picked.
    Hire(Space, Spot),
}

/// Whether `workspace` can take a head now: its folder set and approved on
/// this computer, the rule "Hire a workspace head…" follows.
pub fn takes_head(workspace: &Workspace) -> bool {
    let set = workspace.root.as_ref().is_some_and(Option::is_some);
    let approved = workspace
        .approval
        .as_ref()
        .is_some_and(|approval| approval.state == ApprovalState::Approved);
    super::hire::cto_blocked(set, approved).is_none()
}

/// What Esc does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    /// Empty the typed search.
    Clear,
    /// Go back one step.
    Back,
    /// Close the box.
    Close,
}

/// Where going back lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// The command list the steps started from, with what was typed there.
    ToList(String),
    /// An earlier step, now current, with what was typed there.
    ToStep(String),
}

/// The steps of one New Alfonso, and what was typed at each list step, so
/// coming back to a step finds it as it was left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    step: Step,
    /// What was typed in the command list, at the workspace step, at the
    /// project step and at the question of which workspace a project goes
    /// into, kept while a later step shows.
    typed: [String; 4],
    /// How many times the step changed: each step's content takes a new
    /// name from it, so its entrance plays afresh.
    changes: u64,
    /// Whether the last change went back a step.
    went_back: bool,
}

impl Flow {
    /// The workspace step, entered from the command list with `typed` in
    /// its search.
    pub fn new(typed: &str) -> Self {
        Self {
            step: Step::Workspace,
            typed: [typed.into(), String::new(), String::new(), String::new()],
            changes: 1,
            went_back: false,
        }
    }

    /// The question of which workspace project `id`, called `name`, goes
    /// into, with the steps before it answered. Going back shows them, each
    /// with nothing typed.
    pub fn asking_workspace(id: &str, name: &str) -> Self {
        Self {
            step: Step::WorkspaceFor {
                id: id.into(),
                name: name.into(),
            },
            changes: 1,
            ..Self::default()
        }
    }

    /// The hire form for `spot` in `space` at once, with the steps before it
    /// answered. Going back shows them, each with nothing typed.
    pub fn at_hire(space: Space, spot: Spot) -> Self {
        Self {
            step: Step::Hire(space, spot),
            changes: 1,
            ..Self::default()
        }
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn went_back(&self) -> bool {
        self.went_back
    }

    /// The crumbs before the search or the form's title.
    pub fn crumbs(&self) -> Vec<String> {
        let mut crumbs = vec![CRUMB.to_owned()];
        match &self.step {
            Step::Workspace => {}
            Step::Project(space) => crumbs.push(text(&space.crumb(Language::English))),
            Step::WorkspaceFor { name, .. } => crumbs.push(name.clone()),
            Step::Hire(space, spot) => {
                crumbs.push(text(&space.crumb(Language::English)));
                crumbs.extend(spot.crumb(Language::English).as_ref().map(text));
            }
        }
        crumbs
    }

    /// Goes on from the workspace step to `space`'s projects, keeping
    /// `typed` for coming back.
    pub fn enter_project(&mut self, space: Space, typed: &str) {
        if self.step == Step::Workspace {
            self.typed[1] = typed.into();
            self.typed[2].clear();
            self.go(Step::Project(space), false);
        }
    }

    /// Goes on from the projects in no workspace to the question of which one
    /// project `id`, called `name`, goes into, keeping `typed` for coming
    /// back.
    pub fn enter_workspace_for(&mut self, id: String, name: String, typed: &str) {
        if self.step == Step::Project(Space::Unassigned) {
            self.typed[2] = typed.into();
            self.typed[3].clear();
            self.go(Step::WorkspaceFor { id, name }, false);
        }
    }

    /// Goes on from that question to the hire form, with `space` picked for
    /// the project, keeping `typed` for coming back.
    pub fn enter_hire_into(&mut self, space: Space, typed: &str) {
        if let Step::WorkspaceFor { id, name } = &self.step
            && space != Space::Unassigned
        {
            let spot = Spot::Unplaced {
                id: id.clone(),
                name: name.clone(),
            };
            self.typed[3] = typed.into();
            self.go(Step::Hire(space, spot), false);
        }
    }

    /// Goes on from the project step to the hire form for `spot`, keeping
    /// `typed` for coming back.
    pub fn enter_hire(&mut self, spot: Spot, typed: &str) {
        if let Step::Project(space) = &self.step {
            let space = space.clone();
            self.typed[2] = typed.into();
            self.go(Step::Hire(space, spot), false);
        }
    }

    /// The press on Hire made the new workspace and project, or moved the
    /// project into its workspace: they are listed ones from now on, by the
    /// ids they were made under.
    pub fn made(&mut self, workspace: Option<&str>, project: &str) {
        if let Step::Hire(space, spot) = &mut self.step {
            if let (Space::New { name }, Some(id)) = (&*space, workspace) {
                *space = Space::Listed {
                    id: id.into(),
                    name: name.clone(),
                };
            }
            if let Spot::NewProject { name, .. } | Spot::Unplaced { name, .. } = &*spot {
                *spot = Spot::Project {
                    id: project.into(),
                    name: name.clone(),
                };
            }
        }
    }

    /// Goes back one step: from the hire form to the project step, or to the
    /// question of which workspace the project goes into, from there to the
    /// projects in none, from the project step to the workspace step, and
    /// from there to the command list.
    pub fn back(&mut self) -> Back {
        let back = match &self.step {
            Step::Workspace => return Back::ToList(self.typed[0].clone()),
            Step::Project(_) => Step::Workspace,
            Step::WorkspaceFor { .. } => Step::Project(Space::Unassigned),
            Step::Hire(_, Spot::Unplaced { id, name }) => Step::WorkspaceFor {
                id: id.clone(),
                name: name.clone(),
            },
            Step::Hire(space, _) => Step::Project(space.clone()),
        };
        self.go(back, true);
        Back::ToStep(match self.step {
            Step::Workspace => self.typed[1].clone(),
            Step::WorkspaceFor { .. } => self.typed[3].clone(),
            _ => self.typed[2].clone(),
        })
    }

    fn go(&mut self, step: Step, back: bool) {
        self.step = step;
        self.changes += 1;
        self.went_back = back;
    }

    /// What Esc does with `typed` in the search: it empties a search first,
    /// then goes back a step. In the hire form it goes back to the step
    /// before, where the form's words wait for the person's return.
    pub fn escape(&self, typed: &str) -> Escape {
        match self.step {
            Step::Hire(..) => Escape::Back,
            _ if !typed.is_empty() => Escape::Clear,
            _ => Escape::Back,
        }
    }

    /// Whether Backspace with `typed` in the search goes back a step: only
    /// in an empty search, where it has nothing left to delete.
    pub fn backspace_goes_back(&self, typed: &str) -> bool {
        typed.is_empty() && !matches!(self.step, Step::Hire(..))
    }
}

/// What Esc does in the command list itself, before the steps start.
pub fn escape_in_list(typed: &str) -> Escape {
    if typed.is_empty() {
        Escape::Close
    } else {
        Escape::Clear
    }
}

/// The ids a new workspace and project are made under, chosen when the
/// hire form opens so the hire it sends can name its project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewIds {
    pub project: String,
    pub workspace: Option<String>,
}

/// The ids for what `space` and `spot` make, free in `list`, with `own` as
/// their random part ([`places::id_part`]); none when they make nothing, or while the registry hasn't listed what holds ids. A
/// project that is only moved keeps the id it has.
pub fn new_ids(list: &Listing, space: &Space, spot: &Spot, own: &str) -> Option<NewIds> {
    let project = match spot {
        Spot::NewProject { name, .. } => places::new_project_id(list, name, own)?,
        Spot::Unplaced { id, .. } => id.clone(),
        Spot::Project { .. } | Spot::WorkspaceHead => return None,
    };
    let workspace = match space {
        Space::Listed { .. } => None,
        Space::New { name } => Some(places::new_workspace_id(list, name, own)?),
        Space::Unassigned => return None,
    };
    Some(NewIds { project, workspace })
}

/// The request keys of the writes that make the place, one for each: the
/// project's registration, and its move into a workspace.
pub struct Keys<'a> {
    pub project: &'a str,
    pub workspace: &'a str,
}

/// The writes that make the place the hire goes into, in the order they
/// go: the project from its folder, then the new workspace it makes; for a
/// project in no workspace only its move into the one picked, which makes a
/// new workspace. None when the hire goes into a place that is already made.
pub fn place_writes(space: &Space, spot: &Spot, ids: &NewIds, keys: Keys<'_>) -> Option<Pending> {
    let (name, folder) = match spot {
        Spot::NewProject { name, folder } => (name, folder),
        Spot::Unplaced { id, .. } => {
            return match (space, ids.workspace.as_deref()) {
                (Space::Listed { id: workspace, .. }, _) => {
                    Write::assign(id, workspace, Some(keys.workspace)).map(Pending::one)
                }
                (Space::New { name }, Some(workspace)) => Some(Pending::new_workspace_for(
                    id,
                    NewWorkspace {
                        id: workspace,
                        name,
                        key: keys.workspace,
                        folder: None,
                    },
                )),
                (Space::New { .. }, None) | (Space::Unassigned, _) => None,
            };
        }
        Spot::Project { .. } | Spot::WorkspaceHead => return None,
    };
    let project = NewProject {
        id: &ids.project,
        name,
        folder: folder.as_deref(),
        key: keys.project,
    };
    Some(match (space, ids.workspace.as_deref()) {
        (Space::Listed { id, .. }, _) => Pending::add_project(project, id, None),
        (Space::New { name }, Some(workspace)) => Pending::add_workspace(
            project,
            NewWorkspace {
                id: workspace,
                name,
                key: keys.workspace,
                folder: None,
            },
        ),
        (Space::New { .. }, None) | (Space::Unassigned, _) => return None,
    })
}

/// What one press on Hire authorises: the hire alone, or, when `place`
/// still has writes to make, those writes and then the hire, as one
/// operation that names every request in the order it goes.
pub fn operation(place: Option<&Pending>, hire: Operation) -> Operation {
    match place.and_then(Pending::operation) {
        None => hire,
        Some(place) => Operation {
            kind: KIND,
            target: hire.target.clone(),
            choice: [place.kind, &place.choice, hire.kind, &hire.choice].join("\n"),
        },
    }
}

/// The steps the hire's page lists before the hire's own, done once the
/// place is made: making the project, and the new workspace with it, or
/// moving a project that belongs to no workspace.
pub fn place_steps(space: &Space, spot: &Spot) -> Vec<String> {
    let name = match (spot, space) {
        (Spot::NewProject { name, .. }, _) => name,
        (Spot::Unplaced { .. }, Space::New { name }) => {
            return vec![format!("Make workspace {name}")];
        }
        (Spot::Unplaced { name, .. }, _) => {
            return vec![format!("Move {name} to {}", space_name(space))];
        }
        (Spot::Project { .. } | Spot::WorkspaceHead, _) => return Vec::new(),
    };
    let mut steps = vec![format!("Add project {name}")];
    if let Space::New { name } = space {
        steps.push(format!("Make workspace {name}"));
    }
    steps
}

/// Why the hire didn't go, when a write that makes its place failed: which
/// write, what was made before it, in the Projects place's words, and
/// that no Alfonso was hired.
pub fn place_refused(pending: &Pending, failure: &Failure, space: &Space, spot: &Spot) -> String {
    place_refused_in(pending, failure, failure.words(), space, spot)
}

/// [`place_refused`] with `words` for the refusal, where the app words it
/// with names it holds, as for a project with no folder
/// ([`places::no_folder::refusal`]) or a move that a Fonso's name keeps from
/// happening ([`places::move_refused`]).
pub fn place_refused_in(
    pending: &Pending,
    failure: &Failure,
    words: &str,
    space: &Space,
    spot: &Spot,
) -> String {
    let project = match spot {
        Spot::NewProject { name, .. }
        | Spot::Project { name, .. }
        | Spot::Unplaced { name, .. } => name.as_str(),
        Spot::WorkspaceHead => space_name(space),
    };
    let workspace = space_name(space);
    let unanswered = *failure == Failure::Unanswered;
    let what = match (pending.next_op(), unanswered) {
        _ if matches!(spot, Spot::Unplaced { .. }) => match (space, unanswered) {
            (Space::New { .. }, false) => format!("Workspace {workspace} wasn’t created."),
            (Space::New { .. }, true) => {
                format!("No answer came about making workspace {workspace}.")
            }
            (_, false) => format!("{project} wasn’t moved to {workspace}."),
            (_, true) => format!("No answer came about moving {project} to {workspace}."),
        },
        (Some(Op::ProjectAssignWorkspace), false) => {
            format!("{project} was added, but workspace {workspace} wasn’t created.")
        }
        (Some(Op::ProjectAssignWorkspace), true) => {
            format!("{project} was added, but no answer came about making workspace {workspace}.")
        }
        (_, true) => format!("No answer came about adding {project}."),
        (_, false) => format!("{project} wasn’t added."),
    };
    if words.is_empty() {
        format!("{what} No Fonso was hired.")
    } else {
        format!("{what} {words} No Fonso was hired.")
    }
}
