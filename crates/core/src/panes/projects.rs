//! What the project and workspace place shows from the registry and fleet.

use std::collections::{BTreeMap, HashSet};

use cortexkit_agent_identity::{FleetAgentIdentity, FleetAgentRole, Presence};

use crate::wire::{fleet::Fleet, projects::*};

pub mod cards;
mod changes;
mod choices;
pub mod folders;
pub mod kind_review;
pub mod locate;
pub mod no_folder;
mod pack;
pub mod paired;
pub mod placement;
pub mod project_folder;
pub mod removal;
pub use changes::*;
pub use choices::*;
pub use pack::*;

pub const TITLE: &str = "Projects & Workspaces";
/// What every place that needs the list of projects says without it.
pub const LIST_UNREAD: &str = "The list of projects can’t be read right now.";
/// What the side beside the list says while nothing is picked.
pub const PICK_ONE: &str = "Pick a project or a workspace to see it in full.";

pub struct PackWords {
    pub title: String,
    /// A line under the title, when there is more to say than its name.
    pub detail: Option<String>,
    pub note: Option<&'static str>,
}

/// Magic Context's built-in memory pack for software projects.
pub const SOFTWARE_PACK: &str = "@cortexkit/memory-swe";

/// The words for the pack a project records, as the details of an Alfonso
/// in that project show it. `None` when the read names no pack, as for a
/// project that records none.
pub fn pack_words(read: &PackRead) -> Option<PackWords> {
    let pack = read.pack.as_ref()?;
    let title = match pack.name.as_str() {
        SOFTWARE_PACK => "Software engineering".into(),
        _ => pack.name.clone(),
    };
    let note = match (read.status.as_ref(), read.blocked()) {
        (_, Some(true)) => Some("This version is blocked."),
        (Some(_), None) => None,
        _ if read.local == Some(false) => Some("Its files aren’t on this computer."),
        _ => None,
    };
    Some(PackWords {
        title,
        detail: Some(format!("{} {}", pack.name, pack.version)),
        note,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub domains: BTreeMap<String, Option<String>>,
    pub packs: BTreeMap<String, PackRead>,
    /// For a project with no pack of its own, the pack it falls back to:
    /// `None` when the read gave no answer.
    pub defaults: BTreeMap<String, Option<Fallback>>,
    pub folder_reasons: BTreeMap<(String, String), String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    Workspace(String),
    Project(String),
    WorkspaceWithoutId(usize),
    ProjectWithoutId(usize),
    Unplaced,
}

#[derive(Clone, Copy)]
pub struct Group<'a> {
    pub workspace: Option<&'a Workspace>,
    pub index: usize,
}

impl<'a> Group<'a> {
    pub fn key(self) -> Pick {
        match self.workspace {
            None => Pick::Unplaced,
            Some(workspace) => workspace
                .workspace_id
                .as_ref()
                .filter(|id| !id.is_empty())
                .map_or(Pick::WorkspaceWithoutId(self.index), |id| {
                    Pick::Workspace(id.clone())
                }),
        }
    }

    pub fn name(self) -> &'a str {
        self.workspace
            .map_or("No workspace", |workspace| &workspace.name)
    }
}

#[derive(Clone, Copy)]
pub struct ProjectRow<'a> {
    pub project: &'a Project,
    pub index: usize,
}

impl ProjectRow<'_> {
    pub fn key(self) -> Pick {
        self.project
            .id()
            .map_or(Pick::ProjectWithoutId(self.index), |id| {
                Pick::Project(id.into())
            })
    }

    pub fn unapproved(self) -> usize {
        folders(self.project)
            .into_iter()
            .filter(Folder::can_approve)
            .count()
    }
}

pub struct GroupRows<'a> {
    pub group: Group<'a>,
    pub projects: Vec<ProjectRow<'a>>,
    pub count: Option<usize>,
}

fn name_order(name: &str) -> (String, &str) {
    (name.to_lowercase(), name)
}

/// The workspaces and their projects whose name or folder holds `query`.
/// The place's own search also matches what the fleet says about a project
/// ([`cards::search`]).
pub fn groups<'a>(list: &'a Listing, query: &str) -> Vec<GroupRows<'a>> {
    let query = query.to_lowercase();
    groups_by(list, !query.is_empty(), |project| {
        query.is_empty()
            || project.name.to_lowercase().contains(&query)
            || folders(project)
                .iter()
                .any(|folder| folder.path.to_lowercase().contains(&query))
    })
}

/// The workspaces in name order, each with its projects that `keep`
/// keeps. While a search is `searching`, a workspace left with no project
/// is left out too.
fn groups_by<'a>(
    list: &'a Listing,
    searching: bool,
    keep: impl Fn(&Project) -> bool,
) -> Vec<GroupRows<'a>> {
    let mut placed: BTreeMap<Option<&str>, Vec<ProjectRow<'a>>> = BTreeMap::new();
    for (index, project) in list.projects.iter().flatten().enumerate() {
        if keep(project) {
            placed
                .entry(project.workspace_id.as_deref())
                .or_default()
                .push(ProjectRow { project, index });
        }
    }
    for projects in placed.values_mut() {
        projects.sort_by(|a, b| {
            name_order(&a.project.name)
                .cmp(&name_order(&b.project.name))
                .then_with(|| a.project.id().cmp(&b.project.id()))
        });
    }
    let mut workspaces: Vec<_> = list.workspaces.iter().flatten().enumerate().collect();
    workspaces.sort_by(|(_, a), (_, b)| {
        name_order(&a.name)
            .cmp(&name_order(&b.name))
            .then_with(|| a.workspace_id.cmp(&b.workspace_id))
    });
    let mut groups = Vec::new();
    for (index, workspace) in workspaces {
        let id = workspace
            .workspace_id
            .as_deref()
            .filter(|id| !id.is_empty());
        let projects = id
            .and_then(|id| placed.remove(&Some(id)))
            .unwrap_or_default();
        if !searching || !projects.is_empty() {
            groups.push(GroupRows {
                group: Group {
                    workspace: Some(workspace),
                    index,
                },
                count: id.and(list.projects.as_ref()).map(|_| projects.len()),
                projects,
            });
        }
    }
    if let Some(projects) = placed.remove(&None) {
        groups.push(GroupRows {
            group: Group {
                workspace: None,
                index: 0,
            },
            count: Some(projects.len()),
            projects,
        });
    }
    groups
}

pub struct Folder<'a> {
    pub path: &'a str,
    pub record: Option<&'a RootRecord>,
}

impl Folder<'_> {
    pub fn state(&self) -> Option<ApprovalState> {
        Some(self.record?.approval.as_ref()?.state)
    }

    pub fn missing(&self) -> bool {
        self.record.is_some_and(RootRecord::missing)
    }

    pub fn can_approve(&self) -> bool {
        !self.missing()
            && self.identity_notice().is_none()
            && self.state() == Some(ApprovalState::Unapproved)
    }

    pub fn identity_notice(&self) -> Option<&'static str> {
        use crate::wire::projects::RootIdentity;
        match self.record?.identity? {
            // `git init` alone changes what the service knows a folder by.
            RootIdentity::Replaced => {
                Some("This folder was replaced or turned into a Git repository.")
            }
            RootIdentity::Unbound => Some("This folder hasn’t been linked to the project."),
            _ => None,
        }
    }
}

pub const FOLDER_MISSING: &str = "Alfonso can’t find or open this folder.";
pub const ONE_FOLDER_MISSING: &str = "One of its folders can’t be found or opened.";
pub const FIND_FOLDER: &str = "Check that it’s still there and that its disk is connected.";

pub fn missing_folder_summary(project: &Project) -> Option<&'static str> {
    let folders = folders(project);
    folders
        .iter()
        .any(Folder::missing)
        .then_some(if folders.len() == 1 {
            FOLDER_MISSING
        } else {
            ONE_FOLDER_MISSING
        })
}

pub fn folders(project: &Project) -> Vec<Folder<'_>> {
    let records = project.root_records.as_deref().unwrap_or_default();
    if let Some(roots) = project.roots.as_ref() {
        roots
            .iter()
            .map(|root| Folder {
                path: root,
                record: records.iter().find(|r| r.root == *root),
            })
            .collect()
    } else {
        records
            .iter()
            .map(|record| Folder {
                path: &record.root,
                record: Some(record),
            })
            .collect()
    }
}

pub struct Tree<'a> {
    pub head: Option<&'a FleetAgentIdentity>,
    pub hired: Vec<&'a FleetAgentIdentity>,
}

pub fn tree<'a>(fleet: &'a Fleet, project: &Project) -> Option<Tree<'a>> {
    let id = project.id()?;
    if !fleet.read {
        return None;
    }
    let mut agents: Vec<_> = fleet
        .agents
        .values()
        .filter(|agent| {
            matches!(&agent.project, Presence::Present(p) if p.id == id)
                && matches!(agent.role, FleetAgentRole::Head | FleetAgentRole::Hiree)
        })
        .collect();
    agents.sort_by(|a, b| {
        name_order(&a.display_name)
            .cmp(&name_order(&b.display_name))
            .then_with(|| a.agent_id.cmp(&b.agent_id))
    });
    let head = agents
        .iter()
        .copied()
        .find(|agent| agent.role == FleetAgentRole::Head);
    agents.retain(|agent| agent.role == FleetAgentRole::Hiree);
    Some(Tree {
        head,
        hired: agents,
    })
}

pub fn workspace_head<'a>(
    fleet: &'a Fleet,
    workspace: &Workspace,
) -> Option<&'a FleetAgentIdentity> {
    let id = workspace.workspace_id.as_deref()?;
    fleet
        .agents
        .values()
        .filter(|agent| {
            agent.role == FleetAgentRole::WorkspaceHead
                && matches!(&agent.workspace, Presence::Present(w) if w.id == id)
        })
        .min_by_key(|agent| &agent.agent_id)
}

pub fn visible_rows(
    groups: &[GroupRows<'_>],
    closed: &HashSet<Pick>,
    searching: bool,
) -> Vec<Pick> {
    groups
        .iter()
        .flat_map(|group| {
            let key = group.group.key();
            let open = searching || !closed.contains(&key);
            std::iter::once(key).chain(group.projects.iter().filter(move |_| open).map(|p| p.key()))
        })
        .collect()
}

pub fn step<'a>(rows: &'a [Pick], current: Option<&Pick>, down: bool) -> Option<&'a Pick> {
    let at = current.and_then(|current| rows.iter().position(|row| row == current));
    match (at, down) {
        (Some(at), true) => rows.get((at + 1).min(rows.len() - 1)),
        (Some(at), false) => rows.get(at.saturating_sub(1)),
        (None, true) => rows.first(),
        (None, false) => rows.last(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// An arrow key, which moves the pick through the cards and headings
    /// or opens and closes the picked workspace ([`cards::step`]).
    Arrow(cards::Arrow),
    Act,
    Search,
    Back,
}

pub fn key(key: &str) -> Option<Key> {
    use cards::Arrow;
    Some(match key {
        "up" => Key::Arrow(Arrow::Up),
        "down" => Key::Arrow(Arrow::Down),
        "left" => Key::Arrow(Arrow::Left),
        "right" => Key::Arrow(Arrow::Right),
        "enter" => Key::Act,
        "/" => Key::Search,
        "escape" => Key::Back,
        _ => return None,
    })
}

/// An id that nothing had before: `name` as far as an id can hold it, and
/// `own`, which is random. What modules keep of a removed project, such as its
/// memories, stays under the project's id. An id made of the name alone would
/// hand that to the next project of the same name, and nothing in `held`, which
/// lists what there is now, would show it.
fn fresh_id<'a>(
    prefix: &str,
    name: &str,
    own: &str,
    held: impl Iterator<Item = &'a str>,
) -> String {
    let mut slug = String::new();
    let mut separates = false;
    for ch in name.chars() {
        if !ch.is_ascii_alphanumeric() {
            separates = !slug.is_empty();
            continue;
        }
        if separates && slug.len() < 48 {
            slug.push('-');
        }
        if slug.len() == 48 {
            break;
        }
        slug.push(ch.to_ascii_lowercase());
        separates = false;
    }
    let slug = slug.trim_end_matches('-');
    // Entorhinal keeps "implicit" and a number for ids of its own.
    let number = slug
        .split('-')
        .next()
        .and_then(|word| word.strip_prefix("implicit"));
    let kept = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let slug = if number.is_some_and(kept) { "" } else { slug };
    let base = if slug.is_empty() {
        format!("{prefix}-{own}")
    } else {
        format!("{prefix}-{slug}-{own}")
    };
    let held: HashSet<_> = held.collect();
    if !held.contains(base.as_str()) {
        return base;
    }
    (2..)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|id| !held.contains(id.as_str()))
        .expect("a finite list cannot use every id")
}

/// The random part of new ids, from a request key that nothing else has.
pub fn id_part(key: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    format!("{:08x}", hasher.finish() as u32)
}

pub fn new_project_id(list: &Listing, name: &str, own: &str) -> Option<String> {
    let projects = list.projects.as_ref()?;
    Some(fresh_id(
        "pj",
        name,
        own,
        projects.iter().filter_map(Project::id),
    ))
}

pub fn new_workspace_id(list: &Listing, name: &str, own: &str) -> Option<String> {
    let workspaces = list.workspaces.as_ref()?;
    Some(fresh_id(
        "wk",
        name,
        own,
        workspaces
            .iter()
            .filter_map(|workspace| workspace.workspace_id.as_deref()),
    ))
}

#[cfg(test)]
mod tests;
