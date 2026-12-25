//! Which lists the Artifacts place reads for one window, and what it keeps
//! of each.
//!
//! A window's rail choices ([`Choice`]) and the place's own refinement
//! ([`PlaceFilter`]) make one [`Plan`]: the scopes Agent Coordination is
//! asked for, each a [`Scope`] as the service takes it (single workspace,
//! project and agent ids, which it intersects), and what the place keeps
//! of each scope's rows ([`Keep`]). Several choices are a union of scopes,
//! never one unrestricted list filtered after the fact. The one exception
//! is the Alfonsos with neither a workspace nor a project, whom no scope
//! names: their rows come from the unrestricted list, kept only where the
//! fleet knows the owner as placed nowhere and the row has no project.
//!
//! The list a window shows is named by a view key ([`view_key`]). A plan of
//! one scope that keeps every row is named by that scope's own key, as it
//! always was. Any other is named by a union key made from the choices and
//! the refinement themselves. A union key is never sent as a scope nor
//! taken for an agent id, and [`plan_of_key`] makes the same plan from it
//! again, as reopening a reader from history does.

use std::cell::OnceCell;
use std::collections::HashSet;

use serde_json::{Value, json};

use super::PlaceFilter;
use crate::model::Model;
use crate::panes::rail::{Choice, Tree};
use crate::wire::artifacts::{Row, Scope};
use crate::wire::projects::Listing as Registry;

#[cfg(test)]
mod tests;

/// How a union's key starts. No scope's key starts this way: a scope's key
/// escapes every '@' in its ids.
const UNION: &str = "@@";

/// What the place keeps of the rows one scope's read returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Keep {
    /// Every row.
    Every,
    /// The rows with no project: a workspace's No project bucket.
    ProjectLess,
    /// The rows with no project whose owner the fleet knows and places in
    /// no workspace and no project. An owner the fleet doesn't know is
    /// never taken for one placed nowhere.
    Unplaced,
}

/// One scope a plan reads, and what it keeps of the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub scope: Scope,
    pub keep: Keep,
}

impl Member {
    fn every(scope: Scope) -> Self {
        Self {
            scope,
            keep: Keep::Every,
        }
    }

    /// The unrestricted list, for the Alfonsos placed nowhere.
    fn residual() -> Self {
        Self {
            scope: Scope::default(),
            keep: Keep::Unplaced,
        }
    }

    /// The key of the list this member reads, as the lists are held.
    pub fn key(&self) -> String {
        self.scope.key()
    }

    /// Whether the place keeps `row` of this member's list.
    pub fn admits(&self, row: &Row, facts: &Facts) -> bool {
        let project = super::project_of(row);
        match self.keep {
            Keep::Every => true,
            Keep::ProjectLess => project.is_none(),
            Keep::Unplaced => {
                project.is_none()
                    && row
                        .owner
                        .as_ref()
                        .is_some_and(|owner| facts.unplaced(&owner.agent))
            }
        }
    }

    /// This member within `filter`, or none when nothing it keeps can be
    /// within it.
    fn narrowed(mut self, filter: &PlaceFilter) -> Option<Self> {
        if matches!(filter, PlaceFilter::Project(_)) && self.keep != Keep::Every {
            return None;
        }
        narrow(&mut self.scope, filter).then_some(self)
    }
}

/// `scope` narrowed to `filter`, in place. False when the two name
/// different projects or Alfonsos, which no row is both of.
fn narrow(scope: &mut Scope, filter: &PlaceFilter) -> bool {
    let (field, id) = match filter {
        PlaceFilter::Everything => return true,
        PlaceFilter::Project(id) => (&mut scope.project, id),
        PlaceFilter::Alfonso(id) => (&mut scope.agent, id),
    };
    match field {
        Some(held) => held == id,
        None => {
            *field = Some(id.clone());
            true
        }
    }
}

/// What is known of which projects stand in no workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Known, or not needed.
    Known,
    /// The Projects registry has not answered yet.
    Pending,
    /// The registry's read failed, or it answered without both its
    /// workspaces and its projects.
    Failed,
}

/// The lists one view of the place reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Each scope read once, in the order of their keys.
    pub members: Vec<Member>,
    /// Whether the plan names every project with no workspace yet. Until it
    /// does, its list may lack rows, so it never shows as known to be
    /// empty.
    pub placement: Placement,
}

impl Plan {
    /// The plan of one scope, keeping every row.
    fn one(scope: Scope) -> Self {
        Self {
            members: vec![Member::every(scope)],
            placement: Placement::Known,
        }
    }

    /// The key of each list the plan reads.
    pub fn keys(&self) -> impl Iterator<Item = String> + '_ {
        self.members.iter().map(Member::key)
    }
}

/// What the plan knows of where projects and Alfonsos stand: the fleet,
/// and the Projects registry's last list.
pub struct Facts<'a> {
    model: &'a Model,
    registry: Option<&'a Registry>,
    registry_failed: bool,
    /// The rail filter's tree of workspaces and projects, made only when a
    /// plan asks where a project stands.
    tree: OnceCell<Tree>,
}

impl<'a> Facts<'a> {
    /// The facts of `model`'s fleet and the registry's last list, with
    /// whether its latest read failed.
    pub fn new(model: &'a Model, registry: Option<&'a Registry>, registry_failed: bool) -> Self {
        Self {
            model,
            registry,
            registry_failed,
            tree: OnceCell::new(),
        }
    }

    fn tree(&self) -> &Tree {
        self.tree
            .get_or_init(|| Tree::new(self.model, self.registry, &[]))
    }

    /// The workspace, or the No workspace bucket, project `id` stands in:
    /// the registry's placement once it has answered in full, the fleet's
    /// before. None while neither places it.
    fn parent(&self, project: &str) -> Option<Choice> {
        self.tree().parent(&Choice::Project(project.to_owned()))
    }

    /// The projects known to stand in no workspace, by id.
    fn unassigned(&self) -> Vec<String> {
        self.tree()
            .branch(&Choice::NoWorkspace)
            .into_iter()
            .flat_map(|branch| &branch.leaves)
            .filter_map(|leaf| match &leaf.choice {
                Choice::Project(id) => Some(id.clone()),
                _ => None,
            })
            .collect()
    }

    fn placement(&self) -> Placement {
        if self.registry_failed {
            return Placement::Failed;
        }
        match self.registry {
            Some(list) if list.workspaces.is_some() && list.projects.is_some() => Placement::Known,
            Some(_) => Placement::Failed,
            None => Placement::Pending,
        }
    }

    /// Whether the fleet knows the Alfonso `agent` and places it in no
    /// workspace and no project.
    pub fn unplaced(&self, agent: &str) -> bool {
        self.model
            .agent(agent)
            .is_some_and(|agent| Choice::NoProject(None).holds(agent))
    }
}

/// The plan of the place's list for rail `choices` (none for every
/// workspace) narrowed by the place's `filter`.
///
/// A whole workspace and a project are each read by their own scope. A
/// workspace's No project bucket reads the workspace and keeps the rows
/// with no project. The No workspace bucket reads each project known to
/// have no workspace by its id, and the Alfonsos placed nowhere from the
/// unrestricted list ([`Keep::Unplaced`]), as No workspace / No project
/// does alone. A scope that another scope read covers wholly, as a project
/// in a whole workspace also chosen, under where the fleet and the registry
/// place it now, is not read again.
pub fn plan(choices: &[Choice], filter: &PlaceFilter, facts: &Facts) -> Plan {
    let scope = |workspace: Option<&String>, project: Option<&String>| Scope {
        workspace: workspace.cloned(),
        project: project.cloned(),
        agent: None,
    };
    let mut placement = Placement::Known;
    let mut members = Vec::new();
    if choices.is_empty() {
        members.push(Member::every(Scope::default()));
    }
    for choice in choices {
        match choice {
            Choice::Workspace(id) => members.push(Member::every(scope(Some(id), None))),
            Choice::Project(id) => members.push(Member::every(scope(None, Some(id)))),
            Choice::NoProject(Some(id)) => members.push(Member {
                scope: scope(Some(id), None),
                keep: Keep::ProjectLess,
            }),
            Choice::NoProject(None) => members.push(Member::residual()),
            Choice::NoWorkspace => {
                placement = facts.placement();
                for id in facts.unassigned() {
                    members.push(Member::every(scope(None, Some(&id))));
                }
                members.push(Member::residual());
            }
        }
    }
    let mut members: Vec<(String, Member)> = members
        .into_iter()
        .filter_map(|member| member.narrowed(filter))
        .map(|member| (member.key(), member))
        .collect();
    members.sort_by(|(a, x), (b, y)| (a, x.keep).cmp(&(b, y.keep)));
    members.dedup_by(|(_, a), (_, b)| a == b);
    // The keys of the members that keep every row: only those cover another.
    let every: HashSet<&str> = members
        .iter()
        .filter(|(_, member)| member.keep == Keep::Every)
        .map(|(key, _)| key.as_str())
        .collect();
    // Where the fleet and the registry place a project is asked only when a
    // chosen workspace could take it in.
    let workspaces = members
        .iter()
        .any(|(_, member)| member.keep == Keep::Every && member.scope.workspace.is_some());
    let kept = members
        .iter()
        .filter(|(key, member)| !covered(key, member, &every, workspaces, facts))
        .map(|(_, member)| member.clone())
        .collect();
    Plan {
        members: kept,
        placement,
    }
}

/// Whether another member keeps every row `member` keeps, so `member` is not
/// read: one that keeps every row of the same scope or a wider one, by its
/// fields or by where the fleet and the registry place a project now. Of
/// two that keep the same rows, a project's within a workspace it stands
/// in and the project's alone, the one whose key sorts first is read.
///
/// Each scope that could cover `member` is looked up by its key in
/// `every`, the keys of the members that keep every row, rather than
/// compared with every member. A project's workspace is looked up only when
/// some member reads a workspace (`workspaces`).
fn covered(
    key: &str,
    member: &Member,
    every: &HashSet<&str>,
    workspaces: bool,
    facts: &Facts,
) -> bool {
    let scope = &member.scope;
    let placed = |project: &str, workspace: &str| {
        facts.parent(project) == Some(Choice::Workspace(workspace.to_owned()))
    };
    let mut within = vec![None];
    match (&scope.workspace, &scope.project) {
        (Some(workspace), _) => within.push(Some(workspace.clone())),
        (None, Some(project)) if workspaces => {
            if let Some(Choice::Workspace(workspace)) = facts.parent(project) {
                within.push(Some(workspace));
            }
        }
        (None, _) => {}
    }
    let or_none = |field: &Option<String>| {
        let mut values = vec![None];
        values.extend(field.clone().map(Some));
        values
    };
    for workspace in &within {
        for project in or_none(&scope.project) {
            for agent in or_none(&scope.agent) {
                let other = Scope {
                    workspace: workspace.clone(),
                    project: project.clone(),
                    agent,
                };
                if other == *scope && member.keep == Keep::Every {
                    continue;
                }
                let other_key = other.key();
                if !every.contains(other_key.as_str()) {
                    continue;
                }
                // The two differ only in the workspace, which the project's
                // placement makes the same rows.
                let same_rows = member.keep == Keep::Every
                    && other.project == scope.project
                    && other.agent == scope.agent
                    && match (&other.workspace, &scope.workspace, &scope.project) {
                        (Some(_), None, _) => true,
                        (None, Some(workspace), Some(project)) => placed(project, workspace),
                        _ => false,
                    };
                if !same_rows || other_key.as_str() < key {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether the place's `filter` still lies within rail `choices`, so the
/// plan can read some of it without reading more than the choices take in.
/// An Alfonso lies within them while the fleet places it there, and is kept
/// while the fleet doesn't know it. A project lies within a project choice
/// only when it is that project, and never within a No project bucket. A
/// workspace takes in a project placed there, and one no one places, which
/// is read within the workspace and so never widens it. The No workspace
/// bucket reads only the projects known to stand there: one no one places
/// is kept while the Projects registry is still to answer, and while its
/// read has failed, so the list says it failed, and let go once a complete
/// registry leaves it out.
pub fn compatible(choices: &[Choice], filter: &PlaceFilter, facts: &Facts) -> bool {
    if choices.is_empty() {
        return true;
    }
    match filter {
        PlaceFilter::Everything => true,
        PlaceFilter::Alfonso(id) => facts
            .model
            .agent(id)
            .is_none_or(|agent| choices.iter().any(|choice| choice.holds(agent))),
        PlaceFilter::Project(id) => {
            let parent = facts.parent(id);
            choices.iter().any(|choice| match choice {
                Choice::Project(chosen) => chosen == id,
                Choice::NoProject(_) => false,
                Choice::Workspace(_) => parent.as_ref().is_none_or(|parent| parent == choice),
                Choice::NoWorkspace => match &parent {
                    Some(parent) => parent == choice,
                    None => facts.placement() != Placement::Known,
                },
            })
        }
    }
}

/// Whether `key` names a list of the Artifacts place, one scope's or a
/// union's, and not one Alfonso's, whose key is its agent id.
pub fn is_place(key: &str) -> bool {
    key.starts_with('@')
}

/// The key of the place's list for rail `choices` and the place's
/// `filter`: one scope's own key when the plan reads that scope alone and
/// keeps every row, else a union key. Either way it comes from the choices
/// and the filter alone, never from where the fleet places anyone, so the
/// same choices always name the same list.
pub fn view_key(choices: &[Choice], filter: &PlaceFilter) -> String {
    let choices = canonical(choices);
    if let Some(scope) = single(&choices, filter) {
        return scope.key();
    }
    let choices: Vec<Value> = choices.iter().map(choice_value).collect();
    let filter = match filter {
        PlaceFilter::Everything => Value::Null,
        PlaceFilter::Project(id) => json!(["project", id]),
        PlaceFilter::Alfonso(id) => json!(["alfonso", id]),
    };
    format!("{UNION}{}", json!([choices, filter]))
}

/// The plan the place's list `key` names, from the facts now; none for one
/// Alfonso's list, or a key that names no list.
pub fn plan_of_key(key: &str, facts: &Facts) -> Option<Plan> {
    if let Some(scope) = Scope::of_key(key) {
        return Some(Plan::one(scope));
    }
    let (choices, filter) = union_of_key(key)?;
    Some(plan(&choices, &filter, facts))
}

/// The choices in one order, each once, so the same choices made in any
/// order name one list.
fn canonical(choices: &[Choice]) -> Vec<Choice> {
    let rank = |choice: &Choice| match choice {
        Choice::Workspace(id) => (0, Some(id.clone())),
        Choice::Project(id) => (1, Some(id.clone())),
        Choice::NoProject(within) => (2, within.clone()),
        Choice::NoWorkspace => (3, None),
    };
    let mut choices = choices.to_vec();
    choices.sort_by_key(rank);
    choices.dedup();
    choices
}

/// The one scope that `choices` within `filter` read, keeping every row:
/// every workspace, one workspace or one project, narrowed by the filter.
fn single(choices: &[Choice], filter: &PlaceFilter) -> Option<Scope> {
    let mut scope = match choices {
        [] => Scope::default(),
        [Choice::Workspace(id)] => Scope {
            workspace: Some(id.clone()),
            ..Scope::default()
        },
        [Choice::Project(id)] => Scope {
            project: Some(id.clone()),
            ..Scope::default()
        },
        _ => return None,
    };
    narrow(&mut scope, filter).then_some(scope)
}

fn choice_value(choice: &Choice) -> Value {
    match choice {
        Choice::Workspace(id) => json!(["workspace", id]),
        Choice::Project(id) => json!(["project", id]),
        Choice::NoProject(within) => json!(["no_project", within]),
        Choice::NoWorkspace => json!(["no_workspace"]),
    }
}

/// The choices and the filter a union key was made from.
fn union_of_key(key: &str) -> Option<(Vec<Choice>, PlaceFilter)> {
    let value: Value = serde_json::from_str(key.strip_prefix(UNION)?).ok()?;
    let [choices, filter] = value.as_array()?.as_slice() else {
        return None;
    };
    let id = |value: &Value| value.as_str().map(str::to_owned);
    let choices = choices
        .as_array()?
        .iter()
        .map(|choice| match choice.as_array()?.as_slice() {
            [kind, value] if kind == "workspace" => Some(Choice::Workspace(id(value)?)),
            [kind, value] if kind == "project" => Some(Choice::Project(id(value)?)),
            [kind, Value::Null] if kind == "no_project" => Some(Choice::NoProject(None)),
            [kind, value] if kind == "no_project" => Some(Choice::NoProject(Some(id(value)?))),
            [kind] if kind == "no_workspace" => Some(Choice::NoWorkspace),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let filter = match filter {
        Value::Null => PlaceFilter::Everything,
        Value::Array(parts) => match parts.as_slice() {
            [kind, value] if kind == "project" => PlaceFilter::Project(id(value)?),
            [kind, value] if kind == "alfonso" => PlaceFilter::Alfonso(id(value)?),
            _ => return None,
        },
        _ => return None,
    };
    Some((choices, filter))
}
