//! The workspaces and projects the rail's filter offers, as a tree: each
//! workspace with its projects under it, then the No workspace bucket with
//! the projects that have no workspace. Under each, after the projects, a
//! No project bucket stands for the Alfonsos placed there with no project.
//!
//! The tree is made from the fleet and the Projects registry's last list,
//! which also names the workspaces and projects no Alfonso works in yet.
//! While the registry is unread, or answered only in part, the fleet alone
//! places each project; once it has answered in full, its placement of a
//! project wins over a fleet row that may be out of date.

pub use alfonso_wire::checkbox::Mark;
use std::collections::{HashMap, HashSet};

use crate::model::Model;
use crate::wire::projects::Listing;

use super::{Choice, NO_PROJECT, NO_WORKSPACE, least_name, placement};

#[cfg(test)]
mod tests;

/// The filter's tree, in the order drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub branches: Vec<Branch>,
    /// The branch each project of the tree stands under, by project id.
    parents: HashMap<String, Choice>,
}

/// A workspace, or the No workspace bucket, and what stands under it:
/// projects in name order, then its No project bucket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// [`Choice::Workspace`] or [`Choice::NoWorkspace`].
    pub choice: Choice,
    pub name: String,
    pub leaves: Vec<Leaf>,
}

/// A project, or the No project bucket of the branch above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    /// [`Choice::Project`] or [`Choice::NoProject`].
    pub choice: Choice,
    pub name: String,
}

/// What the tree learns of one project before it is placed.
#[derive(Default)]
struct Project<'a> {
    /// The registry's name and workspace for it, when its list names it.
    listed: Option<(&'a str, Option<&'a str>)>,
    /// The least name the fleet's rows give it.
    named: Option<(String, &'a str)>,
    /// The workspace its fleet rows place it in, `Some(None)` for none. Rows
    /// that disagree, as in the middle of a move, settle on the least
    /// workspace id, with none last, never on the order of the rows.
    placed: Option<Option<&'a str>>,
}

impl Tree {
    /// The tree for the fleet of `model` and the registry's last list,
    /// `registry`, when there is one. A list missing its workspaces or its
    /// projects is not used. Each of `keep`'s No workspace and No project
    /// buckets is shown even when no Alfonso stands in it, so a choice of
    /// one can still be turned off.
    pub fn new(model: &Model, registry: Option<&Listing>, keep: &[Choice]) -> Self {
        let registry = registry.filter(|list| list.workspaces.is_some() && list.projects.is_some());
        // Every workspace's name: the registry's, or the least of the
        // fleet's. Insertion order is never read: they are sorted below.
        let mut workspaces: HashMap<&str, Option<(String, &str)>> = HashMap::new();
        let mut listed_workspaces: HashMap<&str, &str> = HashMap::new();
        let mut projects: HashMap<&str, Project> = HashMap::new();
        // The workspaces, and None for no workspace, where an Alfonso with
        // no project stands, or whose No project bucket is kept.
        let mut buckets: HashSet<Option<&str>> = HashSet::new();
        let mut homeless = keep
            .iter()
            .any(|choice| matches!(choice, Choice::NoWorkspace | Choice::NoProject(None)));
        if let Some(list) = registry {
            for workspace in list.workspaces.iter().flatten() {
                if let Some(id) = workspace
                    .workspace_id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                {
                    listed_workspaces
                        .entry(id)
                        .or_insert(workspace.name.as_str());
                    workspaces.entry(id).or_default();
                }
            }
            for project in list.projects.iter().flatten() {
                if let Some(id) = project.id() {
                    let within = project.workspace_id.as_deref().filter(|id| !id.is_empty());
                    let known = projects.entry(id).or_default();
                    known.listed.get_or_insert((project.name.as_str(), within));
                }
            }
        }
        for agent in &model.agents {
            let (workspace, project) = placement(agent);
            if let (Some(id), Some(named)) = (workspace, &agent.workspace) {
                least_name(workspaces.entry(id).or_default(), &named.name);
            }
            homeless |= workspace.is_none();
            let Some(project) = project else {
                buckets.insert(workspace);
                continue;
            };
            let known = projects.entry(project).or_default();
            least_name(&mut known.named, &agent.project);
            let later =
                |held: &Option<&str>| (held.is_none(), *held) > (workspace.is_none(), workspace);
            if known.placed.as_ref().is_none_or(later) {
                known.placed = Some(workspace);
            }
        }
        for choice in keep {
            if let Choice::NoProject(within) = choice {
                buckets.insert(within.as_deref());
            }
        }

        let mut parents = HashMap::new();
        // Leaves under each workspace id, and under none.
        let mut under: HashMap<Option<&str>, Vec<(String, &str, &str)>> = HashMap::new();
        for (id, project) in &projects {
            let (name, within) = match (project.listed, &project.named) {
                (Some((name, within)), _) => (name, within),
                (None, Some((_, name))) => (*name, project.placed.flatten()),
                (None, None) => continue,
            };
            // A project the registry places in a workspace it doesn't list,
            // and no Alfonso names, has no branch to stand under.
            if within.is_some_and(|id| !workspaces.contains_key(id)) {
                continue;
            }
            homeless |= within.is_none();
            let parent = within.map_or(Choice::NoWorkspace, |id| Choice::Workspace(id.to_owned()));
            parents.insert(id.to_string(), parent);
            under
                .entry(within)
                .or_default()
                .push((name.to_lowercase(), name, id));
        }
        let mut named: Vec<(String, &str, &str)> = workspaces
            .iter()
            .filter_map(|(id, fleet)| {
                let name = listed_workspaces
                    .get(*id)
                    .copied()
                    .or(fleet.as_ref().map(|(_, name)| *name))?;
                Some((name.to_lowercase(), name, *id))
            })
            .collect();
        named.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
        let mut branches: Vec<Branch> = named
            .into_iter()
            .map(|(_, name, id)| Branch {
                choice: Choice::Workspace(id.to_owned()),
                name: name.to_owned(),
                leaves: leaves(Some(id), &mut under, &buckets),
            })
            .collect();
        if homeless {
            branches.push(Branch {
                choice: Choice::NoWorkspace,
                name: NO_WORKSPACE.to_owned(),
                leaves: leaves(None, &mut under, &buckets),
            });
        }
        Self { branches, parents }
    }

    /// The workspace or bucket that `choice` stands under in the tree: a
    /// project's branch, when the tree places it, and the branch a No
    /// project bucket belongs to. A workspace stands under nothing.
    pub fn parent(&self, choice: &Choice) -> Option<Choice> {
        match choice {
            Choice::Project(id) => self.parents.get(id).cloned(),
            Choice::NoProject(Some(id)) => Some(Choice::Workspace(id.clone())),
            Choice::NoProject(None) => Some(Choice::NoWorkspace),
            Choice::Workspace(_) | Choice::NoWorkspace => None,
        }
    }

    /// The branch of `choice`, when the tree has one.
    pub fn branch(&self, choice: &Choice) -> Option<&Branch> {
        self.branches.iter().find(|branch| branch.choice == *choice)
    }

    /// The name the tree shows for `choice`, when it shows one.
    pub fn name(&self, choice: &Choice) -> Option<&str> {
        match choice {
            Choice::Workspace(_) => self.branch(choice).map(|branch| branch.name.as_str()),
            Choice::NoWorkspace => Some(NO_WORKSPACE),
            Choice::NoProject(_) => Some(NO_PROJECT),
            Choice::Project(_) => self
                .branches
                .iter()
                .flat_map(|branch| &branch.leaves)
                .find(|leaf| leaf.choice == *choice)
                .map(|leaf| leaf.name.as_str()),
        }
    }

    /// How the box of `choice` is marked for `choices`. With nothing chosen,
    /// every workspace is shown, so every box is on. A workspace is on when
    /// chosen whole and partly on when anything under it is chosen; a
    /// project or bucket is on when chosen or when its workspace is.
    pub fn mark(&self, choice: &Choice, choices: &[Choice]) -> Mark {
        if choices.is_empty() || choices.contains(choice) {
            return Mark::On;
        }
        if choice.is_whole() {
            let some = choices
                .iter()
                .any(|chosen| self.parent(chosen).as_ref() == Some(choice));
            return if some { Mark::Part } else { Mark::Off };
        }
        if self
            .parent(choice)
            .is_some_and(|parent| choices.contains(&parent))
        {
            Mark::On
        } else {
            Mark::Off
        }
    }

    /// How the "All workspaces" box is marked: on only with nothing chosen.
    pub fn all_mark(choices: &[Choice]) -> Mark {
        if choices.is_empty() {
            Mark::On
        } else {
            Mark::Off
        }
    }

    /// What a search for `query` leaves in sight, as places in the tree:
    /// each branch shown, with the places of its leaves shown. A branch whose
    /// name matches shows all its leaves; otherwise a branch shows with the
    /// leaves that match. The search only hides: a press on a branch still
    /// takes in everything under it, hidden or not.
    pub fn found(&self, query: &str) -> Vec<(usize, Vec<usize>)> {
        let query = query.trim().to_lowercase();
        let has = |name: &str| name.to_lowercase().contains(&query);
        self.branches
            .iter()
            .enumerate()
            .filter_map(|(at, branch)| {
                let all = query.is_empty() || has(&branch.name);
                let leaves: Vec<usize> = (0..branch.leaves.len())
                    .filter(|leaf| all || has(&branch.leaves[*leaf].name))
                    .collect();
                (all || !leaves.is_empty()).then_some((at, leaves))
            })
            .collect()
    }
}

/// The leaves of the branch for `within`, a workspace id or none: its
/// projects from `under` in name order, then by id, then its No project
/// bucket when `buckets` holds it.
fn leaves<'a>(
    within: Option<&'a str>,
    under: &mut HashMap<Option<&'a str>, Vec<(String, &'a str, &'a str)>>,
    buckets: &HashSet<Option<&'a str>>,
) -> Vec<Leaf> {
    let mut projects = under.remove(&within).unwrap_or_default();
    projects.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
    let mut leaves: Vec<Leaf> = projects
        .into_iter()
        .map(|(_, name, id)| Leaf {
            choice: Choice::Project(id.to_owned()),
            name: name.to_owned(),
        })
        .collect();
    if buckets.contains(&within) {
        leaves.push(Leaf {
            choice: Choice::NoProject(within.map(str::to_owned)),
            name: NO_PROJECT.to_owned(),
        });
    }
    leaves
}
