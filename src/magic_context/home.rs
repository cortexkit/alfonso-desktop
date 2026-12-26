//! Where a Fonso's memories are.
//!
//! A Fonso's memories and its nightly upkeep are kept by the Magic Context
//! of the computer that holds the Fonso. Everything that shows them asks
//! here which computer that is; no other place decides it.

use std::borrow::Cow;

use alfonso_core::{
    magic_context::panes::{Kind, OTHER_COMPUTER, elsewhere_words, not_connected},
    model::Agent,
    panes::notes::Home,
};

use super::notes;
use crate::{source::reach::WritePlace, state::App};

/// Where a Fonso's memories and upkeep are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MemoryHome {
    /// From this computer's Magic Context.
    Here,
    /// From the paired computer that holds the Fonso, over the link `place`
    /// names in its home. The app only reads there: every change is made on
    /// that computer.
    There(Home),
    /// On a paired computer that can't be asked now: `connected` while only
    /// the Fonso's chat there isn't known yet. What was read of it before is
    /// held under `place` and still shown.
    Away {
        connected: bool,
        place: Option<String>,
    },
}

impl MemoryHome {
    /// The paired computer, and the link the reads go to while it has one,
    /// or none for this computer.
    pub(crate) fn place(&self) -> Option<&str> {
        match self {
            Self::There(home) => home.place.as_deref(),
            Self::Away { place, .. } => place.as_deref(),
            Self::Here => None,
        }
    }
}

pub(crate) fn of(s: &App, agent: &Agent) -> MemoryHome {
    let connected = match s.data.write_place(&agent.id) {
        WritePlace::Here => return MemoryHome::Here,
        WritePlace::Waiting(_) => false,
        WritePlace::Paired { .. } => true,
    };
    let home = connected.then(|| notes::home(s, agent)).flatten();
    home.map_or_else(
        || MemoryHome::Away {
            connected,
            place: notes::place(&s.data, &agent.id),
        },
        MemoryHome::There,
    )
}

/// What to call the paired computer that holds the Fonso.
pub(crate) fn computer<'a>(s: &'a App, agent: &Agent) -> Cow<'a, str> {
    let place = s.data.write_place(&agent.id);
    s.data
        .serving_name(&agent.id, place.computer())
        .unwrap_or(Cow::Borrowed(OTHER_COMPUTER))
}

/// The project as the person knows it: its name in the project list, else
/// its id.
pub(crate) fn project_name<'a>(s: &'a App, id: &'a str) -> &'a str {
    s.data
        .projects
        .registry
        .as_ref()
        .and_then(|listing| listing.project(id))
        .map(|project| project.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(id)
}

/// What a pane, or the Simulator, says in place of what it can't read of a
/// Fonso on another computer; none for one it reads, and for one on this
/// computer.
pub(crate) fn unread_words(s: &App, agent: &Agent, kind: Kind) -> Option<String> {
    let name = computer(s, agent);
    let why = match of(s, agent) {
        MemoryHome::Here
        | MemoryHome::Away {
            connected: true, ..
        } => return None,
        MemoryHome::Away {
            connected: false, ..
        } => not_connected(&name),
        MemoryHome::There(home) => {
            let there = s.data.magic_context.at(home.place.as_deref())?;
            there.why_failed.clone().filter(|_| there.read_failed)?
        }
    };
    Some(elsewhere_words(kind, &agent.name, &name, &why))
}
