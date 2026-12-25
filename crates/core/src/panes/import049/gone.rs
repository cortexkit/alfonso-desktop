//! A project whose folder isn't on this computer any more, such as a renamed
//! or deleted one. No project can be registered for it, so its page and its
//! card on the review say so and offer two ways on: another folder for its
//! chats, or an import without it. The other projects go on either way.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::wire::mc_import::Scan;

use super::chats::{Group, GroupKey, Picks};
use super::folder_words;
use super::setup::{Project, Setup, Workspace};

pub const CHOOSE: &str = "Choose another folder…";
pub const LEAVE_OUT: &str = "Leave this project out";
/// In the foot of the project's own page.
pub const FOOT: &str = "This project’s folder isn’t there any more.";
/// On the review of a project whose chats got another folder: Magic Context
/// finds what the agents remembered by the old one.
pub const REMEMBERED: &str =
    "Its chats come along. What its agents remembered stays in Magic Context.";

/// The folders chosen in place of ones that are gone, by the old one.
pub type Moved = BTreeMap<String, String>;

/// What the project of `group` says of its folder. Without a chat there is
/// nothing to put into another folder.
pub fn words(group: &Group, alone: bool) -> String {
    let folder = &group.folder;
    if alone {
        format!(
            "The folder {folder} isn’t there any more, so its memories and notes can’t come. \
             Leave this project out."
        )
    } else {
        format!(
            "The folder {folder} isn’t there any more. Choose another one, or leave this project \
             out."
        )
    }
}

/// The review's foot, for the project `name`.
pub fn foot(name: &str) -> String {
    format!("The folder of {name} isn’t there any more.")
}

fn trimmed(folder: &str) -> &str {
    folder.trim_end_matches(['/', '\\'])
}

/// `scan` with the chats of the folders in `moved` in the ones chosen for
/// them.
pub fn placed<'a>(scan: Cow<'a, Scan>, moved: &Moved) -> Cow<'a, Scan> {
    if !scan
        .chats
        .iter()
        .any(|chat| moved.contains_key(trimmed(&chat.folder)))
    {
        return scan;
    }
    let mut scan = scan.into_owned();
    for chat in &mut scan.chats {
        if let Some(folder) = moved.get(trimmed(&chat.folder)) {
            chat.folder.clone_from(folder);
        }
    }
    Cow::Owned(scan)
}

/// Notes on each group which of its chats came from a folder that is gone.
pub fn mark(groups: &mut [Group], moved: &Moved, home: Option<&str>) {
    if moved.is_empty() {
        return;
    }
    for group in groups {
        group.from = moved
            .iter()
            .filter(|(_, new)| group.chats.iter().any(|chat| trimmed(&chat.folder) == *new))
            .map(|(old, _)| folder_words(old, home))
            .collect();
        group.all_from_elsewhere = !group.chats.is_empty()
            && group
                .chats
                .iter()
                .all(|chat| moved.values().any(|new| trimmed(&chat.folder) == new));
    }
}

/// "Its chats come from ~/old/garden.", for a group with chats of such a
/// folder.
pub fn from_words(group: &Group) -> Option<String> {
    (!group.from.is_empty()).then(|| format!("Its chats come from {}.", group.from.join(" and ")))
}

impl Setup {
    /// Puts the Fonsos of `old` into `new`, after its chats got another
    /// folder. `new` may have a page already; then they join that one.
    /// `groups` are the new ones.
    pub fn moved(&mut self, old: &GroupKey, new: &GroupKey, groups: &[Group]) {
        let Some(at) = self.projects.iter().position(|one| one.key == *old) else {
            return;
        };
        if self.projects.iter().any(|one| one.key == *new) {
            let left = self.projects.remove(at);
            let joined = self
                .projects
                .iter_mut()
                .find(|one| one.key == *new)
                .expect("the page they join");
            joined.alfonsos.extend(left.alfonsos);
            if joined.head().is_none() {
                joined.head = joined.alfonsos.first().map(|one| one.chat.clone());
            }
            self.hand_on_names();
        } else {
            self.renamed(old, new);
            let workspace = groups
                .iter()
                .find(|group| group.key == *new)
                .and_then(|group| group.project?.workspace.clone());
            if let Some(id) = workspace {
                self.projects[at].workspace = Workspace::Existing(id);
                self.hand_on_names();
            }
        }
    }

    /// Takes the project `key` out of the import.
    pub fn without(&mut self, key: &GroupKey) {
        self.projects.retain(|one| one.key != *key);
        self.hand_on_names();
    }
}

impl Picks {
    /// Unpicks everything of `project`.
    pub fn leave_out(&mut self, project: &Project) {
        for one in &project.alfonsos {
            self.unpick(&one.chat);
        }
        self.leave_memories(&project.key);
    }
}
