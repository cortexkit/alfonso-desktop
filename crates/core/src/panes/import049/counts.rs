//! The numbers beside each project's memories and notes, from Magic Context's
//! list of what its old store still has to bring (`import.projects`), and
//! what the chats' page says of the projects that list leaves out.
//!
//! The list knows more than the scan of the chats: a repository's worktrees
//! and subfolders are one project there, which stands once, under the folder
//! an import is made for, and a project can be in it that no chat names.
//! Until the list is read, and where this computer's Magic Context has none,
//! each project the scan shows has its row without a number.

use std::collections::HashMap;

use subc_client_rs::CatalogList;

use crate::panes::projects::removal::served::serves;
use crate::paths::same;
use crate::wire::Op;
use crate::wire::mc_import::projects::{Counts, MOST_FOLDERS, Project, Projects};
use crate::wire::mc_import::{Chat, StoreState};

use super::chats::{Group, GroupKey, empty_group};
use super::memories::{Memories, kept_out};
use super::{Known, count};

/// Whether the app reads the list here: only where the Magic Context in
/// `catalog` names the operation.
pub fn served(catalog: &CatalogList) -> bool {
    serves(catalog, Op::McImportProjects)
}

/// Under the list when a program didn't answer that knows of chats.
pub const MAY_BE_MISSING: &str = "Some projects may be missing from this list.";
/// Under the list when the old store has more projects than Magic Context
/// lists.
pub const CUT: &str = "Only the 500 projects you used last are listed.";

/// "812 memories" and "14 notes", each where it isn't zero.
fn parts(counts: Counts) -> Vec<String> {
    [
        (counts.memories, "memory", "memories"),
        (counts.notes, "note", "notes"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, one, many)| count(n as usize, one, many))
    .collect()
}

/// Under a row's title: "412 memories, 38 notes". Empty for none at all.
pub fn row_words(counts: Counts) -> String {
    parts(counts).join(", ")
}

/// A folder can bring just one note, just one memory, or both.
pub(super) fn going_into(counts: Counts, name: &str) -> String {
    let verb = match (counts.memories, counts.notes) {
        (1, 0) | (0, 1) => "goes",
        _ => "go",
    };
    format!(
        "Its {} {verb} into {name}, too.",
        parts(counts).join(" and ")
    )
}

/// On Review. The numbers are what the agents still used, and an import
/// brings what was put away as well.
pub fn review_words(counts: Counts) -> String {
    format!(
        "{} in use, and older ones that were put away.",
        parts(counts).join(" and ")
    )
}

/// Under the other folders of a project whose row stands under `folder`.
pub fn elsewhere_words(folder: &str) -> String {
    format!("Its memories come with {folder}.")
}

fn nothing(counts: Counts) -> bool {
    counts == Counts::default()
}

fn answered(read: &Projects) -> bool {
    read.listings.answered()
}

/// Whether a project that isn't in `read` has nothing to bring. It may only
/// be unlisted while a program didn't answer, or where the list was cut.
fn whole(read: &Projects) -> bool {
    answered(read)
        && !read.truncated
        && read
            .projects
            .iter()
            .all(|project| project.folders.all.len() < MOST_FOLDERS)
}

/// The quiet lines under the list, of what isn't in it. A store that isn't
/// there or can't be read is said on the sheet's first page. `listed` is
/// whether the projects without a folder have rows of their own
/// ([`super::places`]).
pub fn notes(read: &Projects, listed: bool) -> Vec<String> {
    if read.store.state != StoreState::Plugin {
        return Vec::new();
    }
    let rows = read.projects_without_folder.iter().flatten();
    let without = rows
        .filter(|_| listed)
        .fold(read.without_folder, |left, project| Counts {
            memories: left.memories.saturating_sub(project.counts.memories),
            notes: left.notes.saturating_sub(project.counts.notes),
        });
    let mut notes = Vec::new();
    if read.truncated {
        notes.push(CUT.to_owned());
    }
    if !answered(read) {
        // What has no folder may then only have one the silent program knows.
        notes.push(MAY_BE_MISSING.to_owned());
    } else if !nothing(without) {
        let Counts { memories, notes: n } = without;
        let whose = if memories.saturating_add(n) == 1 {
            "belongs to a project whose folder wasn’t found"
        } else {
            "belong to projects whose folder wasn’t found"
        };
        let what = if memories > 0 && n > 0 {
            count(
                memories.saturating_add(n) as usize,
                "",
                "memories and notes",
            )
        } else {
            row_words(without)
        };
        notes.push(format!("{what} {whose}."));
    }
    notes
}

/// Gives each project of `read` its row under the group of its folder, with a
/// new group after the others where no chat has one, and names that folder
/// under the project's other groups. `out` are the programs that keep their
/// chats out.
pub(super) fn place<'a>(
    groups: &mut Vec<Group<'a>>,
    read: &Projects,
    known: &'a Known,
    out: &[&str],
) {
    let projects: Vec<&Project> = read
        .projects
        .iter()
        .filter(|project| !nothing(project.counts))
        .collect();
    // Both lists of folders are spelled by Magic Context, and alike.
    let mut of_folder: HashMap<&str, usize> = HashMap::new();
    for (at, project) in projects.iter().enumerate() {
        for folder in &project.folders.all {
            of_folder.entry(folder).or_insert(at);
        }
    }
    let project_of = |chat: &Chat| of_folder.get(chat.folder.as_str()).copied();

    let homes: Vec<usize> = projects
        .iter()
        .map(|project| home(groups, &project.folder, known))
        .collect();
    let mut rows: Vec<Option<Counts>> = vec![None; groups.len()];
    for (project, home) in projects.iter().zip(&homes) {
        let row = rows[*home].get_or_insert_default();
        row.memories = row.memories.saturating_add(project.counts.memories);
        row.notes = row.notes.saturating_add(project.counts.notes);
    }
    // A project's row starts ticked for the sake of all its chats, also those
    // under its other folders.
    let mut chats: Vec<Vec<&Chat>> = groups.iter().map(|group| group.chats.clone()).collect();
    for (at, group) in groups.iter().enumerate() {
        for &chat in &group.chats {
            if let Some(home) = project_of(chat).map(|project| homes[project])
                && home != at
            {
                chats[home].push(chat);
            }
        }
    }
    let whole = whole(read);
    for at in 0..groups.len() {
        let first = kept_out(&chats[at], out);
        let elsewhere = groups[at]
            .chats
            .iter()
            .find_map(|chat| project_of(chat))
            .map(|project| homes[project]);
        let folder = elsewhere.map(|home| {
            let home = &groups[home];
            (home.key.clone(), home.folder.clone())
        });
        let group = &mut groups[at];
        match (rows[at], folder) {
            (Some(counts), _) => {
                group.memories = Some(Memories {
                    counts: Some(counts),
                    first,
                    waits: false,
                });
            }
            (None, Some(folder)) => group.elsewhere = Some(folder),
            (None, None) if !whole => {
                group.memories = Some(Memories {
                    counts: None,
                    first,
                    waits: false,
                });
            }
            (None, None) => {}
        }
    }
}

/// The group that `folder` belongs to: its project's, or the one of that
/// folder itself. A new one is added where there is none.
fn home<'a>(groups: &mut Vec<Group<'a>>, folder: &str, known: &'a Known) -> usize {
    let new = empty_group(folder, known);
    let found = groups
        .iter()
        .position(|group| match (&group.key, &new.key) {
            (GroupKey::Project(id), GroupKey::Project(new)) => id == new,
            (GroupKey::Folder(path), GroupKey::Folder(new)) => same(path, new),
            _ => false,
        });
    found.unwrap_or_else(|| {
        groups.push(new);
        groups.len() - 1
    })
}
