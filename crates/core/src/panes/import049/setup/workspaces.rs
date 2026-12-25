//! The workspaces the import makes. One that a project's page names can be
//! picked on the pages after it, and stays one workspace: its name is held
//! once, by the project whose page named it, and renaming it there renames it
//! for every project that picked it.

use super::super::chats::{Group, GroupKey};
use super::{Setup, Workspace, workspace_of};

/// Two names typed for new workspaces name the same one when they differ only
/// in case or in the spaces around them.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Setup {
    /// The words typed for the new workspace `key`, as its field holds them.
    pub fn typed(&self, key: &GroupKey) -> &str {
        self.made.get(key).map_or("", String::as_str)
    }

    /// The name of the new workspace `key`, as the first page that picks one
    /// of that name spells it.
    pub fn new_name(&self, key: &GroupKey) -> &str {
        let typed = self.typed(key);
        self.projects
            .iter()
            .filter_map(|project| match &project.workspace {
                Workspace::New(one) => Some(self.typed(one)),
                _ => None,
            })
            .find(|one| same_name(one, typed))
            .unwrap_or(typed)
            .trim()
    }

    /// Names the new workspace `key`, for every project that picked it.
    /// Returns whether its words changed.
    pub fn name_workspace(&mut self, key: &GroupKey, name: String) -> bool {
        self.made.insert(key.clone(), name.clone()) != Some(name)
    }

    /// The new workspace that page `at` has a field to name: the one it
    /// picked, unless an earlier page has that field.
    pub fn named_here(&self, at: usize) -> Option<&GroupKey> {
        let Workspace::New(key) = &self.projects.get(at)?.workspace else {
            return None;
        };
        self.projects[..at]
            .iter()
            .all(|one| one.workspace != Workspace::New(key.clone()))
            .then_some(key)
    }

    /// The new workspaces that the pages before `at` picked and named, each
    /// with its name.
    pub fn named_before(&self, at: usize) -> Vec<(GroupKey, String)> {
        let mut named: Vec<(GroupKey, String)> = Vec::new();
        for project in self.projects.iter().take(at) {
            let Workspace::New(key) = &project.workspace else {
                continue;
            };
            let name = self.new_name(key);
            if !name.is_empty() && !named.iter().any(|(_, one)| same_name(one, name)) {
                named.push((key.clone(), name.to_owned()));
            }
        }
        named
    }

    /// Picks `workspace` on page `at`. Returns whether it is another one.
    pub fn pick_workspace(&mut self, at: usize, workspace: Workspace) -> bool {
        let Some(project) = self.projects.get_mut(at) else {
            return false;
        };
        if project.workspace == workspace {
            return false;
        }
        project.workspace = workspace;
        self.hand_on_names();
        true
    }

    /// New workspace… on page `at`: one of its own, with the words typed for
    /// it before. A page that already names one keeps it.
    pub fn make_workspace(&mut self, at: usize) -> bool {
        if self.named_here(at).is_some() {
            return false;
        }
        let Some(key) = self.projects.get(at).map(|project| project.key.clone()) else {
            return false;
        };
        self.pick_workspace(at, Workspace::New(key))
    }

    /// A new workspace whose own page left it, while others still have it,
    /// goes to the first of those. Otherwise that page could name another new
    /// one, and rename theirs with it.
    pub(crate) fn hand_on_names(&mut self) {
        let left: Vec<GroupKey> = self
            .made
            .keys()
            .filter(|key| {
                !self.projects.iter().any(|project| {
                    project.key == **key && project.workspace == Workspace::New((*key).clone())
                })
            })
            .cloned()
            .collect();
        for key in left {
            let held = Workspace::New(key.clone());
            let Some(next) = self
                .projects
                .iter()
                .find(|project| project.workspace == held)
                .map(|project| project.key.clone())
            else {
                continue;
            };
            let name = self.made.remove(&key).unwrap_or_default();
            self.made.insert(next.clone(), name);
            for project in &mut self.projects {
                if project.workspace == held {
                    project.workspace = Workspace::New(next.clone());
                }
            }
        }
    }

    /// Arrives on page `at` from the one before it: while no workspace is
    /// picked here, it starts with the one that page has.
    pub fn start_with_the_last(&mut self, at: usize, groups: &[Group]) {
        let workspace = |at: usize| {
            let project = self.projects.get(at)?;
            let group = groups.iter().find(|group| group.key == project.key)?;
            Some(workspace_of(project, group))
        };
        if workspace(at) == Some(Workspace::Unpicked)
            && let Some(last) = at.checked_sub(1).and_then(workspace)
        {
            self.pick_workspace(at, last);
        }
    }

    /// Follows a folder that became project `new`.
    pub fn renamed(&mut self, old: &GroupKey, new: &GroupKey) {
        if let Some(name) = self.made.remove(old) {
            self.made.insert(new.clone(), name);
        }
        for project in &mut self.projects {
            if project.key == *old {
                project.key = new.clone();
            }
            if project.workspace == Workspace::New(old.clone()) {
                project.workspace = Workspace::New(new.clone());
            }
        }
    }

    /// The names of the workspaces the import makes for `groups`, each once,
    /// and whether every project goes into one of them.
    pub(crate) fn new_workspaces(&self, groups: &[Group]) -> (Vec<String>, bool) {
        let mut names: Vec<String> = Vec::new();
        let mut every = true;
        for project in &self.projects {
            let workspace = groups
                .iter()
                .find(|group| group.key == project.key)
                .map(|group| workspace_of(project, group));
            let Some(Workspace::New(key)) = workspace else {
                every = false;
                continue;
            };
            let name = self.new_name(&key);
            if !names.iter().any(|one| one == name) {
                names.push(name.to_owned());
            }
        }
        (names, every)
    }
}
