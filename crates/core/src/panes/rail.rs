//! The rail's list of Alfonsos, without a window. Each window's rail lists
//! the Alfonsos of the workspaces and projects the person chose, in the
//! order they chose: a [`RailList`]. [`rows`] lays that list out as the rail
//! draws it and as its keys step through it, [`tree`] is the choice of
//! workspaces and projects the person picks from, and [`draft`] is how a
//! press in that tree changes a choice and how a choice is named.
//!
//! A choice matches Alfonsos only by where the fleet places them: the zero
//! or one workspace and the zero or one project on each fleet row. Nothing
//! is inferred from a folder, a computer, a supervisor or a name.

use crate::model::Agent;

pub mod draft;
pub mod rows;
pub mod tree;

pub use rows::{DEEPEST, Heading, HiddenSummary, Nest, Rail, Row, hidden_words, lay_out, order};
pub use tree::{Branch, Leaf, Mark, Tree};

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod tests;

/// What the rail and the filter call the Alfonsos with no workspace.
pub const NO_WORKSPACE: &str = "No workspace";
/// What the filter calls the Alfonsos of a workspace with no project.
pub const NO_PROJECT: &str = "No project";

/// How the rail orders the Alfonsos within each workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    /// Heads by their own badges, highest first, then by name. Each head's
    /// reports follow it in the same order among themselves.
    #[default]
    Asks,
    /// By name alone, in a flat list.
    Name,
    /// By project, then by name within each project, with each Alfonso's
    /// reports drawn under it.
    Project,
}

/// One choice of the rail's filter. Each is a stable identity, never a
/// label or a place in a list, so a rename or a move never changes what a
/// choice stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    /// A whole workspace: its heads and every project in it, the ones there
    /// now and any added or moved in later.
    Workspace(String),
    /// One project, wherever the fleet places it. A project with no
    /// workspace is chosen this way too.
    Project(String),
    /// The Alfonsos with no project in the workspace named, or with neither
    /// a project nor a workspace for `None`.
    NoProject(Option<String>),
    /// Every Alfonso with no workspace, with or without a project.
    NoWorkspace,
}

impl Choice {
    /// Whether the fleet places `agent` under this choice. An id that no
    /// row carries matches no one.
    pub fn holds(&self, agent: &Agent) -> bool {
        let (workspace, project) = placement(agent);
        match self {
            Choice::Workspace(id) => workspace == Some(id.as_str()),
            Choice::Project(id) => project == Some(id.as_str()),
            Choice::NoProject(within) => project.is_none() && workspace == within.as_deref(),
            Choice::NoWorkspace => workspace.is_none(),
        }
    }

    /// Whether it is a workspace or the No workspace bucket, which stand
    /// above the projects in the filter and take in everything under them.
    pub fn is_whole(&self) -> bool {
        matches!(self, Choice::Workspace(_) | Choice::NoWorkspace)
    }
}

/// A window's choice of what its rail lists: the order, and the workspaces
/// and projects shown. No choices means every workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RailList {
    pub sort: Sort,
    /// Exactly what the person chose, kept as chosen: a refresh of the fleet
    /// or the registry never adds to them or folds them together. Where
    /// choices overlap, such as a project moved into a workspace also chosen,
    /// each Alfonso is still listed once.
    pub choices: Vec<Choice>,
}

impl RailList {
    /// Whether every workspace is shown.
    pub fn is_all(&self) -> bool {
        self.choices.is_empty()
    }

    /// Whether the rail lists `agent`: every Alfonso when nothing is
    /// chosen, otherwise one that any choice holds.
    pub fn admits(&self, agent: &Agent) -> bool {
        self.choices.is_empty() || self.choices.iter().any(|choice| choice.holds(agent))
    }
}

/// Where the fleet places `agent`: its workspace's id and its project's id,
/// each only when the fleet row names one. A blank id names nothing.
fn placement(agent: &Agent) -> (Option<&str>, Option<&str>) {
    let workspace = agent
        .workspace
        .as_ref()
        .map(|w| w.id.as_str())
        .filter(|id| !id.is_empty());
    let project = agent.project_id.as_deref().filter(|id| !id.is_empty());
    (workspace, project)
}

/// Of the names that rows of one workspace or project give it, the one to
/// show and its lowercase form: the least, so a fleet read that is half way
/// through a rename shows the same name whatever order its rows come in.
fn least_name<'a>(held: &mut Option<(String, &'a str)>, name: &'a str) {
    let lower = name.to_lowercase();
    let better = held
        .as_ref()
        .is_none_or(|(least, shown)| (lower.as_str(), name) < (least.as_str(), *shown));
    if better {
        *held = Some((lower, name));
    }
}
