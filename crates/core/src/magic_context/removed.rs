//! The projects the person removed whose memories and notes are still on this
//! computer: which they are, in which order, and what is said of them.
//!
//! Magic Context lists every project it keeps something of and doesn't know
//! which ones were removed. So a project counts as removed only when the list
//! of existing projects, read whole, doesn't have it. A person's own project
//! is never in that list. Magic Context marks those, and while it couldn't look
//! for all of them, nothing counts as removed.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    count_words,
    place::{Tab, owner_words},
    simulator::amount,
};
use crate::{
    clock::Zone,
    panes::backup,
    times::{days_from, local},
    wire::{
        memories::{CategoryCount, Failure, RefusalKind, Stats, StoredProject, StoredProjects},
        projects::{Listing, removed::RemovedProject},
    },
};

pub mod leftovers;

/// What a removed project is called where nobody knows its name, and what the
/// quiet words beside a known name begin with.
pub const REMOVED: &str = "Removed project";
/// Under a memory's fields, in place of when Fonsos read a change.
pub const NOBODY_READS: &str = "No Fonso reads these any more.";
/// Under a memory's buttons, in place of what Archive does for Fonsos.
pub const ACTIONS_NOTE: &str = "Archive can be undone. Delete is permanent.";
pub const DELETE_ALL_ASKS: &str = "Delete all…";
pub const HOLD_TO_DELETE_ALL: &str = "Hold to delete all";
/// Follows, in the review before a project is removed, the sentence that its
/// memories and notes stay.
pub const FOUND_UNDER: &str = "You find them under Memories, in “Removed projects”.";

/// The line that folds the removed projects.
pub fn fold_words(count: usize) -> String {
    count_words(count as u64, "removed project", "removed projects")
}

/// How many characters of a project's name the question before "Delete all"
/// shows; a longer name is cut there. The dialog gives the question two lines
/// and cuts what goes past them, which would be its end, "left on this
/// computer?".
const ASKED_NAME_MAX: usize = 48;

/// One removed project and how much of it is still here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub id: String,
    pub name: Option<String>,
    pub removed_at: Option<i64>,
    live: u64,
    archived: u64,
    pub notes: u64,
    changed_at: i64,
}

impl Removed {
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(REMOVED)
    }

    /// The beginning of its id, which tells one project without a name from
    /// another. None where the name does.
    pub fn short_id(&self) -> Option<&str> {
        let end = self.id.char_indices().nth(8).map_or(self.id.len(), |c| c.0);
        self.name.is_none().then(|| &self.id[..end])
    }

    /// Its name for a screen reader, which reads no quiet words beside it.
    pub fn spoken(&self) -> String {
        match self.short_id() {
            Some(id) => format!("{REMOVED} {id}"),
            None => self.title().to_owned(),
        }
    }

    pub fn has_memories(&self) -> bool {
        (self.live, self.archived) != (0, 0)
    }

    /// The tab its page opens on: a project that left notes alone has nothing
    /// on the other one.
    pub fn opening_tab(&self) -> Tab {
        if self.has_memories() || self.notes == 0 {
            Tab::Memories
        } else {
            Tab::Notes
        }
    }

    /// What stands at the end of its row: how many live and permanent
    /// memories it has, as on every project's row, or its notes when it left
    /// nothing else.
    pub fn row_words(&self) -> String {
        if self.has_memories() {
            amount(Some(self.live))
        } else {
            self.notes_words()
        }
    }

    fn notes_words(&self) -> String {
        counted(self.notes, "note", "notes")
    }

    /// The quiet words beside its name on its page. `stats` are its counts as
    /// the page itself reads them, which follow a change sooner than the list
    /// this came from.
    pub fn head_words(&self, stats: Option<&Stats>, now: i64, zone: Zone) -> String {
        let whose = self.short_id().unwrap_or(REMOVED);
        let memories = match stats {
            Some(_) => owner_words(Some(whose), stats),
            None => format!(
                "{whose} · {} live · {} archived",
                amount(Some(self.live)),
                amount(Some(self.archived))
            ),
        };
        [
            Some(memories),
            Some(self.notes_words()),
            self.removed_words(now, zone),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    fn removed_words(&self, now: i64, zone: Zone) -> Option<String> {
        let at = self.removed_at?;
        let (day, today) = (local(at, zone)?, local(now, zone)?);
        Some(if days_from(today.date_naive(), day.date_naive()) == 0 {
            "removed today".into()
        } else {
            format!("removed on {}", backup::date(at, now, zone))
        })
    }

    /// The question before everything of it is deleted.
    pub fn delete_question(&self) -> String {
        match &self.name {
            Some(name) => {
                let name = match name.char_indices().nth(ASKED_NAME_MAX) {
                    Some((end, _)) => {
                        let cut = name[..end].trim_end_matches(|c: char| !c.is_alphanumeric());
                        format!("{cut}…")
                    }
                    None => name.clone(),
                };
                format!("Delete everything {name} left on this computer?")
            }
            None => "Delete everything this removed project left on this computer?".into(),
        }
    }

    /// Whether it answers a search for `query`, by what its row says or by
    /// its whole id.
    pub fn answers(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        self.title().to_lowercase().contains(&query) || self.id.to_lowercase().contains(&query)
    }
}

/// A count with thousands separators and its noun.
fn counted(count: u64, one: &str, many: &str) -> String {
    let noun = if count == 1 { one } else { many };
    format!("{} {noun}", amount(Some(count)))
}

/// What the list of existing projects can say now.
#[derive(Clone, Copy)]
pub enum Existing<'a> {
    /// It wasn't read over the connection the app has now, or its last read
    /// failed. Against such a list every project could look removed.
    Unknown,
    Read {
        listing: &'a Listing,
        /// Whether it was asked for after Magic Context had named its
        /// projects. In an older one a project made since is missing, too.
        since: bool,
    },
}

/// What a look at the two lists asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// What is shown changed.
    pub changed: bool,
    /// A project went from the list of existing ones: what it left and its
    /// name are to be read again.
    pub read_again: bool,
    /// Magic Context names a project that the list of existing ones lacks and
    /// may only be too old to have. A newer list decides.
    pub list_again: bool,
}

/// What the app holds of the removed projects.
#[derive(Default)]
pub struct Found {
    /// Magic Context's projects; none before it answered, and none from a
    /// version that can't say.
    stored: Option<Vec<StoredProject>>,
    /// Whether some of them may be people's own projects without the mark.
    unchecked: bool,
    /// The removed projects as Agents and Projects names them; none before it
    /// answered or failed to, so that no row shows without its name first.
    named: Option<Vec<RemovedProject>>,
    /// Whether Magic Context refused the list, as a version without it does.
    refused: bool,
    /// The existing projects as last seen, each with its name.
    existing: BTreeMap<String, String>,
    /// The names of the projects that went from that list since the app
    /// opened. They bridge the time until the next answer names them.
    left: BTreeMap<String, String>,
    /// The projects a list of existing ones was found to lack.
    gone: BTreeSet<String>,
    rows: Vec<Removed>,
    current: bool,
}

impl Found {
    /// The removed projects to list, the one changed last first. Empty while
    /// it isn't known which projects exist.
    pub fn listed(&self) -> &[Removed] {
        if self.current { &self.rows } else { &[] }
    }

    /// The removed project `id`, for its open page: that goes on saying whose
    /// memories it shows while the list of existing projects is read again.
    pub fn get(&self, id: &str) -> Option<&Removed> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// An open page may keep its name while the project list is unavailable,
    /// but must stop offering to delete until the absence is confirmed again.
    pub fn confirmed(&self, id: &str) -> bool {
        self.listed().iter().any(|row| row.id == id)
    }

    /// Whether Magic Context is known not to list its projects, so nothing
    /// here can ever show.
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// Whether Magic Context lists its projects; none until it was asked.
    pub fn lists(&self) -> Option<bool> {
        (self.refused || self.stored.is_some()).then_some(!self.refused)
    }

    /// Whether the project `id` is gone and nothing of it is left here, so
    /// its page has nothing to show.
    pub fn left_nothing(&self, id: &str) -> bool {
        let rows = self.stored.as_ref();
        self.gone.contains(id)
            && rows.is_some_and(|rows| !rows.iter().any(|row| row.project == id && kept(row)))
    }

    /// Takes Magic Context's answer. A read that failed on the way keeps what
    /// was read before; a refusal means a version that has no such list.
    pub fn take_stored(&mut self, answer: Result<StoredProjects, Failure>) {
        match answer {
            Ok(list) => {
                self.refused = false;
                self.unchecked = list.unmanaged_unchecked;
                self.stored = Some(list.projects);
            }
            Err(Failure::Refused { kind, .. })
                if !matches!(
                    kind,
                    RefusalKind::StoreUnavailable | RefusalKind::ReplyTooLarge
                ) =>
            {
                self.refused = true;
                self.stored = None;
            }
            Err(_) => {}
        }
    }

    /// Takes the names. None when they couldn't be read, or from a version
    /// that keeps none: the projects are then listed without.
    pub fn take_names(&mut self, answer: Option<Vec<RemovedProject>>) {
        if answer.is_some() || self.named.is_none() {
            self.named = Some(answer.unwrap_or_default());
        }
    }

    /// Works out anew which projects were removed.
    pub fn settle(&mut self, existing: Existing<'_>) -> Settled {
        let known = match existing {
            Existing::Unknown => None,
            // A list that leaves its projects out names none; that isn't a
            // list with none in it.
            Existing::Read { listing, since } => {
                listing.projects.as_ref().map(|rows| (rows, since))
            }
        };
        let Some((projects, since)) = known else {
            let was = std::mem::replace(&mut self.current, false);
            return Settled {
                changed: was && !self.rows.is_empty(),
                ..Settled::default()
            };
        };
        let mut settled = Settled::default();
        let now = projects
            .iter()
            .filter_map(|project| Some((project.id()?.to_owned(), project.name.clone())))
            .collect();
        for (id, name) in std::mem::replace(&mut self.existing, now) {
            if !self.existing.contains_key(&id) {
                self.gone.insert(id.clone());
                self.left.insert(id, name);
                settled.read_again = true;
            }
        }
        self.gone.retain(|id| !self.existing.contains_key(id));
        self.left.retain(|id, _| !self.existing.contains_key(id));
        let unchecked = self.unchecked;
        let known = self.stored.iter().flatten();
        for row in known.filter(|row| kept(row) && !row.unmanaged && !unchecked) {
            if self.existing.contains_key(&row.project) || self.gone.contains(&row.project) {
                continue;
            }
            if since {
                self.gone.insert(row.project.clone());
            } else {
                settled.list_again = true;
            }
        }
        let named = self.named.as_deref().unwrap_or_default();
        let mut rows: Vec<_> = self
            .stored
            .iter()
            .flatten()
            .filter(|row| kept(row) && !row.unmanaged && self.gone.contains(&row.project))
            .map(|row| removed(row, named, &self.left))
            .collect();
        rows.sort_by_cached_key(|row| {
            (
                std::cmp::Reverse(row.changed_at),
                row.name.is_none(),
                row.title().to_lowercase(),
                row.id.clone(),
            )
        });
        let current = self.named.is_some() && self.stored.is_some() && !self.unchecked;
        settled.changed = self.current != current || self.rows != rows;
        self.current = current;
        self.rows = rows;
        settled
    }
}

/// Whether Magic Context keeps anything of the project at all.
fn kept(row: &StoredProject) -> bool {
    let CategoryCount {
        active,
        permanent,
        archived,
    } = row.memories;
    [active, permanent, archived, row.notes] != [0; 4]
}

fn removed(
    row: &StoredProject,
    named: &[RemovedProject],
    left: &BTreeMap<String, String>,
) -> Removed {
    // A project removed more than once is listed with its last removal first.
    let entry = named.iter().find(|entry| entry.project_id == row.project);
    let name = entry
        .and_then(|entry| entry.name.as_ref())
        .or_else(|| left.get(&row.project))
        .filter(|name| !name.trim().is_empty());
    Removed {
        id: row.project.clone(),
        name: name.cloned(),
        removed_at: entry.and_then(|entry| entry.removed_at_ms),
        live: row.memories.active.saturating_add(row.memories.permanent),
        archived: row.memories.archived,
        notes: row.notes,
        changed_at: row.changed_at,
    }
}

#[cfg(test)]
mod tests;
