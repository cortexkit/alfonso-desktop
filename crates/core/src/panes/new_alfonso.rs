//! New Alfonso, from the command list: the person picks or makes a
//! workspace, picks a project or makes one (from a folder, or with no
//! folder by the name typed), and fills the hire form, all in the command
//! list's one box. This module holds the steps'
//! rows and words, how Esc and Backspace go back a step, and what one press
//! on Hire authorises when the hire needs a new workspace or project made
//! first. The app draws the steps (`src/panes/new_alfonso.rs`) and runs
//! their calls.
//!
//! Entorhinal makes a workspace only together with its first project, so
//! a new workspace's next step is always that project. Nothing is
//! made before the press on Hire; that one press then makes the workspace
//! or project and, once it is made, the hire.
//!
//! Prefrontal hires only into a workspace. So for a listed project that
//! belongs to none, the steps ask which one it should go into, and the press
//! on Hire moves it there before the hire.

use crate::commands::{Lead, Row, Section, filter};
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::agent_details::PersonaChoices;
use crate::wire::fleet::Fleet;
use crate::wire::projects::{
    ApprovalState, Failure, Listing, NewProject, NewWorkspace, Pending, Workspace, Write,
};

use super::{details_dialog::Reading, hire::Form, projects as places};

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
pub const PICK_WORKSPACE: &str = "Pick a workspace, or type a new one’s name";
pub const PICK_PROJECT: &str = "Pick a project, or type a new one’s name";
pub const NEW_WORKSPACE: &str = "New workspace\u{2026}";
pub const ANOTHER_COMPUTER: &str = "On another computer…";
pub const TYPE_ITS_NAME: &str = "Type its name";
/// What a new workspace's row says comes next: its first project, which
/// the project step makes from a folder or with none.
pub const FIRST_PROJECT: &str = "Next, make its first project";
pub const FROM_FOLDER: &str = "New project from a folder\u{2026}";
pub const OPENS_PICKER: &str = "Opens the folder picker";
/// The project step's row for a project with no folder, made by the name
/// typed.
pub const NO_FOLDER: &str = "New project without a folder\u{2026}";
/// What the row that makes a project with no folder says it is.
pub const NO_FOLDER_DETAIL: &str = "No folder: for work that isn\u{2019}t code or files";
pub const PROJECTS: &str = "Projects";
pub const WORKSPACE: &str = "Workspace";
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

/// The workspace the new Alfonso goes into.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Space {
    /// A workspace the registry lists.
    Listed {
        id: String,
        name: String,
    },
    Unassigned,
    /// A workspace the press on Hire makes, with its first project.
    New {
        name: String,
    },
}

impl Space {
    pub fn name(&self) -> &str {
        match self {
            Self::Listed { name, .. } | Self::New { name } => name,
            Self::Unassigned => "No workspace",
        }
    }

    /// Its crumb: its name, marked when the press on Hire makes it, so the
    /// person sees everything that press does.
    pub fn crumb(&self) -> String {
        match self {
            Self::Listed { name, .. } => name.clone(),
            Self::New { name } => marked_new(name),
            Self::Unassigned => self.name().into(),
        }
    }
}

/// Where in the workspace the new Alfonso goes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Spot {
    /// A project the registry lists.
    Project { id: String, name: String },
    /// A project the registry lists in no workspace, which the press on Hire
    /// moves into the workspace picked for it.
    Unplaced { id: String, name: String },
    /// A project the press on Hire makes: from the folder the picker gave,
    /// named after the folder, or with no folder (`None`), by the name
    /// typed.
    NewProject {
        name: String,
        folder: Option<String>,
    },
    /// The workspace's own head, over every project in it.
    WorkspaceHead,
}

impl Spot {
    /// The project's crumb, marked when the press on Hire makes it; none
    /// for a workspace head, which is over the workspace's projects.
    pub fn crumb(&self) -> Option<String> {
        match self {
            Self::Project { name, .. } | Self::Unplaced { name, .. } => Some(name.clone()),
            Self::NewProject { name, .. } => Some(marked_new(name)),
            Self::WorkspaceHead => None,
        }
    }
}

fn marked_new(name: &str) -> String {
    format!("{name} (new)")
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

/// What a step's row does when it is picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Go on with this workspace: a listed one, or one to make by the name
    /// typed.
    Space(Space),
    /// "New workspace…": nothing to make until a name is typed.
    NameIt,
    /// Open the system's folder picker for a new project's folder.
    FromFolder,
    /// "New project without a folder…": nothing to make until a name is
    /// typed.
    NameProject,
    /// Go on with a project with no folder, to make by the name typed.
    WithoutFolder { name: String },
    /// Hire into this listed project.
    Project { id: String, name: String },
    /// Hire the workspace's head.
    WorkspaceHead,
    /// Open Projects & Workspaces to make the project on a paired computer.
    AnotherComputer,
}

/// A workspace as the first step lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: Option<String>,
    pub name: String,
    /// How many projects it has; none when the registry didn't list them.
    pub projects: Option<usize>,
    /// How many Alfonsos work in its projects; none before the fleet is read.
    pub alfonsos: Option<usize>,
}

/// A project as the second step lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedProject {
    pub id: String,
    pub name: String,
    /// Its head's name, `Some(None)` when it has none yet, and none before
    /// the fleet is read, which alone knows.
    pub head: Option<Option<String>>,
}

/// What a list step offers, as the registry and the fleet say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choices {
    /// The registry hasn't answered yet.
    Reading,
    /// The registry couldn't be read.
    Unread,
    Workspaces(Vec<Listed>),
    Projects {
        projects: Vec<ListedProject>,
        /// Whether the workspace can take a head now: its folder is set and
        /// approved on this computer, as the Projects place requires.
        head_of: bool,
    },
}

fn name_order(name: &str) -> (String, &str) {
    (name.to_lowercase(), name)
}

/// The listed workspaces, in name order, with their counts. A workspace
/// with no id can take nothing and is left out.
pub fn workspaces(list: &Listing, fleet: &Fleet) -> Vec<Listed> {
    let mut listed: Vec<Listed> = list
        .workspaces
        .iter()
        .flatten()
        .filter_map(|workspace| {
            let id = workspace
                .workspace_id
                .as_deref()
                .filter(|id| !id.is_empty())?;
            Some(workspace_counts(list, fleet, Some(id), &workspace.name))
        })
        .collect();
    listed.sort_by(|a, b| {
        name_order(&a.name)
            .cmp(&name_order(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    let unassigned = workspace_counts(list, fleet, None, Space::Unassigned.name());
    if unassigned.projects.is_some_and(|count| count > 0) {
        listed.push(unassigned);
    }
    listed
}

fn workspace_counts(list: &Listing, fleet: &Fleet, id: Option<&str>, name: &str) -> Listed {
    let projects = list.projects.as_ref().map(|projects| {
        projects
            .iter()
            .filter(|project| project.workspace_id.as_deref().filter(|id| !id.is_empty()) == id)
    });
    let alfonsos = projects.clone().filter(|_| fleet.read).map(|projects| {
        projects
            .filter_map(|project| places::tree(fleet, project))
            .map(|tree| tree.head.iter().count() + tree.hired.len())
            .sum()
    });
    Listed {
        id: id.map(str::to_owned),
        name: name.into(),
        projects: projects.map(Iterator::count),
        alfonsos,
    }
}

/// What the project step offers in `space`: its listed projects in name
/// order, and whether it can take a head. A workspace still to be made
/// has neither.
pub fn projects(list: &Listing, fleet: &Fleet, space: &Space) -> Choices {
    let id = match space {
        Space::Listed { id, .. } => Some(id.as_str()),
        Space::Unassigned => None,
        Space::New { .. } => {
            return Choices::Projects {
                projects: Vec::new(),
                head_of: false,
            };
        }
    };
    let mut projects: Vec<ListedProject> = list
        .projects
        .iter()
        .flatten()
        .filter(|project| project.workspace_id.as_deref().filter(|id| !id.is_empty()) == id)
        .filter_map(|project| {
            let head = places::tree(fleet, project)
                .map(|tree| tree.head.map(|head| head.display_name.clone()));
            Some(ListedProject {
                id: project.id()?.to_owned(),
                name: project.name.clone(),
                head,
            })
        })
        .collect();
    projects.sort_by(|a, b| {
        name_order(&a.name)
            .cmp(&name_order(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    let head_of = fleet.read
        && id.is_some_and(|id| {
            list.workspaces
                .iter()
                .flatten()
                .find(|workspace| workspace.workspace_id.as_deref() == Some(id))
                .is_some_and(takes_head)
        });
    Choices::Projects { projects, head_of }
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

/// "21 projects · 27 Alfonsos", leaving out a count that isn't known.
pub fn counts(projects: Option<usize>, alfonsos: Option<usize>) -> String {
    let number =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    [
        projects.map(|n| number(n, "project", "projects")),
        alfonsos.map(|n| number(n, "Fonso", "Fonsos")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{b7} ")
}

/// What the new Alfonso becomes in a project: its head, or one more under
/// the head it has. None while the fleet isn't read.
pub fn becomes(head: Option<Option<&str>>) -> Option<String> {
    Some(match head? {
        None => "No head yet: the new Fonso becomes its head".into(),
        Some(head) => format!("Has a head: the new Fonso joins under {head}"),
    })
}

pub fn leads(workspace: &str) -> String {
    format!("Leads every project in {workspace}, reports to you")
}

/// The question over the workspaces a project that belongs to none can go
/// into.
pub fn which_workspace(project: &str) -> String {
    format!("Which workspace should {project} go into?")
}

/// What a new workspace's row says when a project that is already there goes
/// into it.
pub fn made_with(project: &str) -> String {
    format!("Its first project is {project}")
}

pub fn create_workspace(name: &str) -> String {
    format!("Create workspace \u{201c}{name}\u{201d}")
}

pub fn create_project(name: &str) -> String {
    format!("Create project \u{201c}{name}\u{201d}")
}

/// The rows of the list step `step` shows, for what is typed: those whose
/// words match, in their sections. While a step that lists the workspaces has
/// a name typed that no workspace has, its last row makes one by that name.
/// The question for a project that belongs to none lists the same workspaces
/// but "No workspace", where the project is already.
pub fn rows(
    step: &Step,
    choices: &Choices,
    typed: &str,
    computers: &[String],
) -> Vec<Section<Row<Pick>>> {
    let name = typed.trim();
    let sections = match (step, choices) {
        (Step::Workspace | Step::WorkspaceFor { .. }, Choices::Workspaces(listed)) => {
            let mut rows: Vec<Row<Pick>> = listed
                .iter()
                .filter(|space| *step == Step::Workspace || space.id.is_some())
                .map(|space| {
                    Row::new(
                        space.name.clone(),
                        Lead::Workspace,
                        Pick::Space(match &space.id {
                            Some(id) => Space::Listed {
                                id: id.clone(),
                                name: space.name.clone(),
                            },
                            None => Space::Unassigned,
                        }),
                    )
                    .detail(counts(space.projects, space.alfonsos))
                })
                .collect();
            if name.is_empty() {
                rows.push(Row::new(NEW_WORKSPACE, Lead::Blank, Pick::NameIt).detail(TYPE_ITS_NAME));
            }
            vec![Section::untitled(rows)]
        }
        (Step::Project(space), Choices::Projects { projects, head_of }) => {
            let mut rows: Vec<Row<Pick>> = projects
                .iter()
                .map(|project| {
                    let row = Row::new(
                        project.name.clone(),
                        Lead::Blank,
                        Pick::Project {
                            id: project.id.clone(),
                            name: project.name.clone(),
                        },
                    );
                    match becomes(project.head.as_ref().map(Option::as_deref)) {
                        Some(words) => row.detail(words),
                        None => row,
                    }
                })
                .collect();
            if !matches!(space, Space::Unassigned) {
                rows.push(
                    Row::new(FROM_FOLDER, Lead::Blank, Pick::FromFolder).detail(OPENS_PICKER),
                );
                if name.is_empty() {
                    rows.push(
                        Row::new(NO_FOLDER, Lead::Blank, Pick::NameProject).detail(TYPE_ITS_NAME),
                    );
                }
            }
            let mut sections = vec![Section::new(PROJECTS, rows)];
            if *head_of {
                sections.push(Section::new(
                    WORKSPACE,
                    vec![
                        Row::new(
                            super::hire::head_of(space.name()),
                            Lead::Workspace,
                            Pick::WorkspaceHead,
                        )
                        .detail(leads(space.name())),
                    ],
                ));
            }
            sections
        }
        _ => Vec::new(),
    };
    let mut matching: Vec<Section<Row<Pick>>> = filter(&sections, typed, |row| {
        (row.label.as_str(), row.detail.as_deref())
    })
    .into_iter()
    .map(|section| section.with_entries(|row: &Row<Pick>| row.clone()))
    .collect();
    let next = match step {
        Step::Workspace => Some(FIRST_PROJECT.to_owned()),
        Step::WorkspaceFor { name, .. } => Some(made_with(name)),
        _ => None,
    };
    if let (Some(next), Choices::Workspaces(listed)) = (next, choices)
        && !name.is_empty()
        && !listed
            .iter()
            .any(|space| space.name.trim().eq_ignore_ascii_case(name))
    {
        let create = Row::new(
            create_workspace(name),
            Lead::Blank,
            Pick::Space(Space::New { name: name.into() }),
        )
        .detail(next);
        match matching.first_mut() {
            Some(section) => section.entries.push(create),
            None => matching.push(Section::untitled(vec![create])),
        }
    }
    // While the project step has a name typed that no project of the
    // workspace has, its last row makes a project with no folder by it.
    if let (Step::Project(space), Choices::Projects { projects, .. }) = (step, choices)
        && !matches!(space, Space::Unassigned)
        && !name.is_empty()
        && !projects
            .iter()
            .any(|project| project.name.trim().eq_ignore_ascii_case(name))
    {
        let create = Row::new(
            create_project(name),
            Lead::Blank,
            Pick::WithoutFolder { name: name.into() },
        )
        .detail(NO_FOLDER_DETAIL);
        // In a section of its own after the projects, so the list's ranking
        // of matches, which puts a whole word first, never puts it above a
        // project whose name holds what is typed.
        match matching
            .iter()
            .position(|section| section.title == Some(PROJECTS))
        {
            Some(at) => matching.insert(at + 1, Section::untitled(vec![create])),
            None => matching.insert(0, Section::new(PROJECTS, vec![create])),
        }
    }
    if matches!(step, Step::Workspace | Step::Project(_)) && !computers.is_empty() {
        let detail = match computers {
            [only] => format!("Make the project on {only} first"),
            _ => "Make the project on one of your other computers first".into(),
        };
        let aliases = format!("{detail} server {}", computers.join(" "));
        let row = Row::new(ANOTHER_COMPUTER, Lead::Blank, Pick::AnotherComputer).detail(detail);
        let section = [Section::untitled(vec![(row, aliases)])];
        // Append after ranking, so a computer's name never outranks a project.
        matching.extend(
            filter(&section, typed, |(row, aliases)| {
                (&row.label, Some(aliases))
            })
            .into_iter()
            .map(|section| section.with_entries(|(row, _): &(Row<Pick>, String)| row.clone())),
        );
    }
    matching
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
            Step::Project(space) => crumbs.push(space.crumb()),
            Step::WorkspaceFor { name, .. } => crumbs.push(name.clone()),
            Step::Hire(space, spot) => {
                crumbs.push(space.crumb());
                crumbs.extend(spot.crumb());
            }
        }
        crumbs
    }

    /// What the search asks for at a list step.
    pub fn placeholder(&self) -> &'static str {
        match self.step {
            Step::Workspace | Step::WorkspaceFor { .. } => PICK_WORKSPACE,
            _ => PICK_PROJECT,
        }
    }

    /// The question a list step stands under, where its rows alone don't say
    /// what they are picked for.
    pub fn question(&self) -> Option<String> {
        match &self.step {
            Step::WorkspaceFor { name, .. } => Some(which_workspace(name)),
            _ => None,
        }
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
            return vec![format!("Move {name} to {}", space.name())];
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
        Spot::WorkspaceHead => space.name(),
    };
    let workspace = space.name();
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
