//! The scope picker over a module's page: where its settings are read and
//! changed. Everywhere comes first, then each workspace with its projects
//! under it, then projects the registry gives no listed workspace. Every
//! choice keeps the level it stands for, so a pick never depends on its
//! place in a list that a newer registry read may reorder. Names are made
//! unambiguous here: two choices under the same parent never read alike,
//! and a project is always said with its workspace.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::projects::Listing;
use crate::wire::settings::Level;

use super::{levels, words};

/// What a choice in the scope picker stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Everywhere,
    Workspace,
    Project,
    /// Not a scope: why there are no workspaces or projects to pick yet.
    Notice,
}

/// One choice in the scope picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: Kind,
    /// The choice's own name, unlike every other name under the same
    /// workspace (or among workspaces).
    pub label: String,
    /// The name of the workspace a project is shown under, as its own
    /// choice reads; none for a workspace, Everywhere, or a project whose
    /// workspace isn't listed.
    pub parent: Option<String>,
    /// The level picking it shows; none for a choice that can't be picked.
    pub level: Option<Level>,
    /// Why it can't be picked, said under its name.
    pub why: Option<String>,
}

impl Choice {
    /// The name that tells this choice from every other: a project with
    /// its workspace, as the button over the page shows it.
    pub fn full_name(&self) -> String {
        match &self.parent {
            Some(parent) => format!("{parent} / {}", self.label),
            None => self.label.clone(),
        }
    }
}

/// The scope picker's choices from the project registry as last read
/// (`registry`), and whether the last read failed. Repeated names are
/// numbered in the registry's order; then workspaces, and the projects
/// under each, come in readable-name order.
pub fn choices(registry: Option<&Listing>, failed: bool) -> Vec<Choice> {
    let mut choices = vec![Choice {
        kind: Kind::Everywhere,
        label: words::EVERYWHERE.into(),
        parent: None,
        level: Some(Level::User),
        why: None,
    }];
    if let Some(listing) = registry {
        let projects = listing.projects.as_deref().unwrap_or_default();
        let workspaces = listing.workspaces.as_deref().unwrap_or_default();
        let names = distinct(workspaces.iter().map(|workspace| workspace.name.as_str()));
        let mut placed = BTreeSet::new();
        for (workspace, name) in by_name(workspaces.iter().zip(names).collect()) {
            let id = workspace
                .workspace_id
                .as_deref()
                .filter(|id| !id.is_empty());
            let level = id
                .filter(|id| levels::workspace_anchor(id, None, projects).is_some())
                .map(|id| Level::Workspace(id.into()));
            choices.push(Choice {
                kind: Kind::Workspace,
                why: level
                    .is_none()
                    .then(|| words::workspace_without_project(&name)),
                label: name.clone(),
                parent: None,
                level,
            });
            let Some(id) = id else {
                continue;
            };
            let members: Vec<_> = projects
                .iter()
                .filter(|project| project.workspace_id.as_deref() == Some(id))
                .filter_map(|project| Some((project.id()?, project.name.as_str())))
                .collect();
            let labels = distinct(members.iter().map(|(_, name)| *name));
            let members = members.into_iter().map(|(project, _)| project);
            for (project, label) in by_name(members.zip(labels).collect()) {
                placed.insert(project);
                choices.push(Choice {
                    kind: Kind::Project,
                    label,
                    parent: Some(name.clone()),
                    level: Some(Level::Project(project.into())),
                    why: None,
                });
            }
        }
        // A project whose workspace the registry doesn't list, or that
        // names none, still has its own settings.
        let loose: Vec<_> = projects
            .iter()
            .filter_map(|project| Some((project.id()?, project.name.as_str())))
            .filter(|(id, _)| !placed.contains(id))
            .collect();
        let labels = distinct(loose.iter().map(|(_, name)| *name));
        let loose = loose.into_iter().map(|(id, _)| id);
        choices.extend(
            by_name(loose.zip(labels).collect())
                .into_iter()
                .map(|(id, label)| Choice {
                    kind: Kind::Project,
                    label,
                    parent: None,
                    level: Some(Level::Project(id.into())),
                    why: None,
                }),
        );
    }
    if failed || choices.len() == 1 {
        let why = match (failed, registry.is_some()) {
            (true, _) => words::LEVELS_FAILED,
            (false, true) => words::LEVELS_EMPTY,
            (false, false) => words::LEVELS_LOADING,
        };
        choices.push(Choice {
            kind: Kind::Notice,
            label: words::SCOPES.into(),
            parent: None,
            level: None,
            why: Some(why.into()),
        });
    }
    choices
}

/// `named` in readable-name order; equal names keep the order given.
fn by_name<T>(mut named: Vec<(T, String)>) -> Vec<(T, String)> {
    named.sort_by_cached_key(|(_, name)| name.to_lowercase());
    named
}

/// `names` with each repeat told apart by a number after it, in the order
/// given: the first "Billing" stays "Billing", the next is "Billing (2)",
/// skipping any number a name already given uses. Names compare without
/// case or the spaces around them, as a person reads them.
fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names: Vec<&str> = names.map(str::trim).collect();
    let mut taken: BTreeSet<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let mut seen = BTreeSet::new();
    names
        .into_iter()
        .map(|name| {
            if seen.insert(name.to_lowercase()) {
                return name.to_owned();
            }
            let mut n = 2;
            loop {
                let candidate = format!("{name} ({n})");
                if taken.insert(candidate.to_lowercase()) {
                    seen.insert(candidate.to_lowercase());
                    return candidate;
                }
                n += 1;
            }
        })
        .collect()
}

/// How the button over a module's page names `level`: Everywhere, a
/// workspace, or a project with its workspace, as the picker's choices
/// name them. Before the registry names it, a project opened from a chat
/// takes the name it was opened with.
pub fn button_label(
    choices: &[Choice],
    level: &Level,
    opened_from: Option<(&str, &str)>,
) -> String {
    if let Some(choice) = choices
        .iter()
        .find(|choice| choice.level.as_ref() == Some(level))
    {
        return choice.full_name();
    }
    match level {
        Level::User => words::EVERYWHERE.into(),
        Level::Workspace(_) => words::WORKSPACE_KIND.into(),
        Level::Project(id) => opened_from
            .filter(|(opened, _)| opened == id)
            .map_or_else(|| words::PROJECT_KIND.into(), |(_, name)| name.to_owned()),
    }
}

/// What a screen reader says for `level` on the button: its kind, then its
/// name with its workspace.
pub fn spoken(choices: &[Choice], level: &Level, opened_from: Option<(&str, &str)>) -> String {
    let name = button_label(choices, level, opened_from);
    match level {
        Level::User => name,
        Level::Workspace(_) if name == words::WORKSPACE_KIND => name,
        Level::Project(_) if name == words::PROJECT_KIND => name,
        Level::Workspace(_) => format!("{}: {name}", words::WORKSPACE_KIND),
        Level::Project(_) => format!("{}: {name}", words::PROJECT_KIND),
    }
}

/// The scope label of `project`'s personal settings: the project with its
/// workspace as its choice in the picker names it ("Studio / Atlas Web",
/// numbered as the picker numbers a repeated name), or the project's name
/// alone when the registry places it in no workspace. Only from a
/// listing that was read without failing, and only when the label can't
/// be mistaken: the project is listed once, with a name; a workspace it
/// names is listed once, with a name; and no other choice in the picker
/// reads the same. None otherwise, and the project's personal settings
/// then offer no control to change them. The label only names the
/// project; its id alone says which project it is.
pub fn personal_label(registry: Option<&Listing>, failed: bool, project: &str) -> Option<String> {
    personal_labels(registry.filter(|_| !failed)?).remove(project)
}

pub(super) fn personal_labels(listing: &Listing) -> BTreeMap<String, String> {
    fn unique<K: Ord, V>(rows: impl Iterator<Item = (K, V)>) -> BTreeMap<K, Option<V>> {
        let mut by_key = BTreeMap::new();
        for (key, value) in rows {
            by_key
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(value));
        }
        by_key
    }
    let projects = unique(
        listing
            .projects
            .iter()
            .flatten()
            .filter_map(|row| Some((row.id()?, row))),
    );
    let workspaces = unique(
        listing
            .workspaces
            .iter()
            .flatten()
            .filter_map(|row| Some((row.workspace_id.as_deref()?, row))),
    );
    let named: Vec<_> = choices(Some(listing), false)
        .into_iter()
        .filter(|choice| choice.kind != Kind::Notice)
        .map(|choice| (choice.full_name(), choice))
        .collect();
    let names = unique(
        named
            .iter()
            .map(|(name, _)| (name.trim().to_lowercase(), ())),
    );
    named
        .into_iter()
        .filter_map(|(name, choice)| {
            let Level::Project(id) = choice.level? else {
                return None;
            };
            let row = projects
                .get(id.as_str())?
                .filter(|row| !row.name.trim().is_empty())?;
            let workspace = row.workspace_id.as_deref().filter(|id| !id.is_empty());
            if let Some(workspace) = workspace {
                workspaces
                    .get(workspace)?
                    .filter(|row| !row.name.trim().is_empty())?;
            }
            // A project the picker could not put under its workspace has no
            // workspace name to give it.
            if choice.parent.is_some() != workspace.is_some() {
                return None;
            }
            names.get(&name.trim().to_lowercase())?.map(|()| (id, name))
        })
        .collect()
}

#[cfg(test)]
#[path = "scope/tests.rs"]
mod tests;
