//! A project's memories and notes without a chat: the first row under each
//! folder of the chats' page, which brings what the project's agents
//! remembered, and its indexed commits, when none of its chats is picked.
//! Prefrontal then makes no Alfonso. A project imported so can be imported
//! again later with its chats, and nothing is copied twice.
//!
//! The rows are there only when Prefrontal says that it takes such a project
//! ([`KNOWLEDGE_ONLY`]); without that the whole sheet is as it was before
//! them. Magic Context's scan names no project's memories, so without the
//! numbers of [`super::counts`] a row stands in every project the scan lists
//! chats for, while the old store could be read.

use subc_client_rs::CatalogList;

use crate::wire::import_run::KNOWLEDGE_ONLY;
use crate::wire::mc_import::projects::{Counts, Projects};
use crate::wire::mc_import::{Chat, Scan, StoreState};

use super::chats::{Group, GroupKey, Picks};
use super::found::{Off, off};
use super::{Known, count, counts, declares, places, programs::program_of};

/// Whether the sheet takes a project without a chat: only where the
/// Prefrontal in `catalog` declares that it does.
pub fn offered(catalog: &CatalogList) -> bool {
    declares(catalog, crate::wire::is_prefrontal, KNOWLEDGE_ONLY)
}

pub const TITLE: &str = "Its memories and notes";
/// Under the title while its numbers aren't known.
pub const UNCOUNTED: &str = "What its agents remembered there, and its indexed commits.";
/// Under the title while a chat of the project is picked.
pub const WITH_CHATS: &str = "Come with its chats";
/// The same where only another folder's memories go into the project.
pub const WITH_OTHERS: &str = "Come along, too";
/// On Review's card of such a project.
pub const ONLY: &str = "Memories and notes only";

/// What a group's row of its own holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memories {
    /// How many there are, once that is read; never both zero.
    pub counts: Option<Counts>,
    /// Whether the row is ticked until the person says otherwise: only where
    /// the project's chats can't come because their program is missing.
    pub first: bool,
    /// Whether the person has to say first which project they go into.
    pub waits: bool,
}

/// How a group's row stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// A chat of the project is picked, and brings them along: ticked, and
    /// nothing to change.
    WithChats,
    On,
    Off,
    /// Nothing to tick before the person said where they go.
    Waits,
}

/// Gives the groups their rows. `scan` is the one the groups were made from,
/// which marks the chats of the programs `out` as ones that can't come.
/// `read` says how much each project has, once Magic Context answered that.
pub fn offer<'a>(
    groups: &mut Vec<Group<'a>>,
    scan: &Scan,
    out: &[&str],
    read: Option<&Projects>,
    known: &'a Known,
) {
    if scan.store.state != StoreState::Plugin {
        return;
    }
    if let Some(read) = read.filter(|read| read.store.state == StoreState::Plugin) {
        return counts::place(groups, read, known, out);
    }
    for group in groups {
        group.memories = Some(Memories {
            counts: None,
            first: kept_out(&group.chats, out),
            waits: false,
        });
    }
}

/// Whether the missing programs `out` are why none of a project's `chats` can
/// come. Where a chat came before, its project's memories came with it.
pub(super) fn kept_out(chats: &[&Chat], out: &[&str]) -> bool {
    let mut kept = false;
    for chat in chats {
        match off(chat) {
            None | Some(Off::Imported(_) | Off::Retired) => return false,
            // A chat its own harness can't hand over has a reason or a code.
            Some(Off::Unsupported(None)) if chat.reason.is_none() => {
                kept |= program_of(&chat.harness).is_some_and(|program| out.contains(&program));
            }
            Some(Off::Unsupported(_)) => {}
        }
    }
    kept
}

impl Group<'_> {
    /// How its row stands, or none without one.
    pub fn tick(&self, picks: &Picks) -> Option<Tick> {
        let memories = self.memories?;
        Some(if memories.waits {
            Tick::Waits
        } else if !self.picked(picks).is_empty() || !self.olds.is_empty() {
            Tick::WithChats
        } else if picks.said(&self.key).unwrap_or(memories.first) {
            Tick::On
        } else {
            Tick::Off
        })
    }

    /// Whether the project comes with its memories and notes alone, or with
    /// those of old projects that go into it.
    pub fn alone(&self, picks: &Picks) -> bool {
        self.picked(picks).is_empty()
            && (self.tick(picks) == Some(Tick::On) || !self.olds.is_empty())
    }
}

/// A group's row as the chats' page draws it. It has nothing in the chats'
/// three columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: GroupKey,
    pub sub: String,
    pub tick: Tick,
    /// What a screen reader hears of it, which has to name the project: every
    /// project's row has the same title.
    pub spoken: String,
}

pub fn row(group: &Group, picks: &Picks) -> Option<Row> {
    let tick = group.tick(picks)?;
    let into = group.going.as_ref().and_then(|going| going.into.as_ref());
    let counts = group.memories?.counts;
    let going = into.zip(counts).map(|((_, name), counts)| {
        let many = counts::row_words(counts).replace(", ", " and ");
        format!("Its {many} go into {name}, too.")
    });
    let sub = match tick {
        Tick::Waits if group.chats.is_empty() => places::MEMORIES_FIRST.into(),
        Tick::Waits => places::FIRST.into(),
        Tick::WithChats | Tick::On if going.is_some() => going.unwrap_or_default(),
        Tick::WithChats if group.picked(picks).is_empty() => WITH_OTHERS.into(),
        Tick::WithChats => WITH_CHATS.into(),
        Tick::On | Tick::Off => counts.map_or_else(|| UNCOUNTED.into(), counts::row_words),
    };
    let picked = if matches!(tick, Tick::Off | Tick::Waits) {
        "not picked"
    } else {
        "picked"
    };
    Some(Row {
        key: group.key.clone(),
        spoken: format!("{TITLE}, {}, {picked}. {sub}", group.name()),
        sub,
        tick,
    })
}

/// "the memories of 2 projects", or "1 more" after others were counted.
pub fn of_projects(projects: usize) -> String {
    format!("the memories of {}", count(projects, "project", "projects"))
}
