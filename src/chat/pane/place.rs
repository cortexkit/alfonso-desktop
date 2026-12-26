//! Where a pane stands in its chat while it isn't at the chat's end, and how it
//! stays there when the row at its top is another one.
//!
//! Rune's list keeps its place by the names of its rows, and forgets it with the
//! last draw. So the pane keeps the row at its top itself, and with it what that
//! row shows: the entry's name, and the stored message and its part. An entry can
//! have another name once its chat is another log, as when its Fonso has moved to
//! another computer. The stored message is the same there.

use alfonso_chat::list::follow::Target;
use alfonso_chat::list::screens::{Drawn, Part};
use alfonso_chat::list::shared::{Entry, Held, View};

use super::super::rows::Parts;
use super::PaneChat;
use super::listed::Moves;
use crate::source::chat_list::FindId;

/// The row at the top of a pane that isn't at its chat's end.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    /// What the pane's list calls the row.
    pub(crate) row: String,
    /// How far the row's top stands below the pane's.
    pub(crate) at: f32,
    /// None for a row that belongs to no entry.
    pub(crate) shows: Option<Shows>,
}

/// How far a pane is that comes back into sight and didn't stand at its chat's
/// end when it left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Coming {
    /// It is there.
    #[default]
    No,
    /// Its place is still to be looked for in what is held of the chat.
    Looks,
    /// The list no longer has its place, so Chat Views is asked for it. Until that
    /// has answered, the pane keeps the rows it left with. One whose rows were let
    /// go waits only as long as somebody is there to answer.
    Asks(FindId),
}

/// What a row shows, by every name that leads to it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shows {
    entry: String,
    message: Option<String>,
    part: Option<String>,
    /// The row is the line of a stretch of work, and the entry is the first in
    /// that stretch.
    line: bool,
}

impl Shows {
    fn of(entry: &Entry, line: bool) -> Self {
        Self {
            entry: entry.id.clone(),
            message: entry.message.clone(),
            part: entry.part.clone(),
            line,
        }
    }

    /// Whether both show the same thing, by either of its names.
    fn is(&self, other: &Self) -> bool {
        self.entry == other.entry
            || self.message.is_some()
                && (&self.message, &self.part) == (&other.message, &other.part)
    }

    /// What to ask the chat for where [`Self::find`] finds nothing.
    pub(crate) fn target(&self) -> Target {
        match &self.message {
            Some(message) => Target::Message(message.clone()),
            None => Target::Entry(self.entry.clone()),
        }
    }

    /// The entry of `held` that shows the same: under its own name, or as the same
    /// part of the same stored message. A message that is stored in other parts
    /// is found by its first one.
    pub(crate) fn find<'a>(&self, held: &'a Held) -> Option<&'a Entry> {
        if let Some(entry) = held.entry(&self.entry) {
            return Some(entry);
        }
        let message = self.message.as_deref()?;
        [View::Full, View::Simple].into_iter().find_map(|view| {
            let entries = held.runs(view).into_iter().flat_map(|run| run.entries);
            let own = entries.filter(|entry| entry.message.as_deref() == Some(message));
            let own: Vec<&Entry> = own.collect();
            let same = own.iter().find(|entry| entry.part == self.part);
            same.or(own.first()).copied()
        })
    }
}

impl PaneChat {
    /// Whether it has rows to show. It has none before it first drew its chat, and
    /// once they were let go because nobody had looked for a while.
    pub(crate) fn has_rows(&self) -> bool {
        !self.list.is_empty()
    }

    /// What the row that the list calls `name` shows. The rows are made from
    /// `parts`, and `parts` from `held`.
    pub(crate) fn shows_in(&self, name: &str, parts: &Parts, held: &Held) -> Option<Shows> {
        let key = &self.list.get(self.list.named(name)?)?.row.key;
        let part = key.strip_prefix("run:").unwrap_or(key);
        let entry = held.entry(parts.get(part)?.entry.as_deref()?)?;
        Some(Shows::of(entry, *part != **key))
    }

    /// Keeps the pane at its place once its rows were made again. Where the row at
    /// the top went, or its name belongs to something else now, the row that shows
    /// the same takes its place. `is_another` says that the rows are those of
    /// another log now. If what the pane stood at isn't in that one, the pane goes
    /// to the chat's end, as it does when it opens.
    pub(super) fn follow_place(&mut self, drawn: &Drawn, held: &Held, is_another: bool) {
        let listed = self.listed.as_ref().filter(|listed| !listed.at_end);
        let placed = listed.and_then(|listed| Some((listed, listed.place.as_ref()?)));
        let Some((listed, place)) = placed else {
            return;
        };
        let is_gone = || {
            let shows = place.shows.as_ref();
            shows.is_some_and(|shows| shows.find(held).is_none())
        };
        if is_another && listed.draws.part == Part::End && is_gone() {
            if let Some(listed) = &mut self.listed {
                listed.turns_to(Part::End);
                listed.moves = Some(Moves::End);
            }
            return;
        }
        let parts = drawn.shown().making().parts();
        let now = self.shows_in(&place.row, parts, held);
        let Some(was) = &place.shows else {
            let shows = now;
            if let Some(place) = self.listed.as_mut().and_then(|own| own.place.as_mut()) {
                place.shows = shows;
            }
            return;
        };
        let moves = match &now {
            Some(now) => !was.is(now),
            // Its message was taken back. Rune holds on to the next row then.
            None => !held.is_withdrawn(&was.entry),
        };
        let row = moves
            .then(|| self.row_that_shows(was, drawn, held))
            .flatten();
        let row = row.filter(|(name, _)| *name != place.row);
        let Some((name, key)) = row else {
            if let (Some(now), Some(listed)) = (now, &mut self.listed)
                && let Some(place) = &mut listed.place
                && !moves
            {
                place.shows = Some(now);
            }
            return;
        };
        let shows = self.shows_in(&name, parts, held);
        if let Some(listed) = &mut self.listed
            && let Some(place) = &mut listed.place
        {
            place.row.clone_from(&name);
            place.shows = shows.or(place.shows.take());
            listed.moves = Some(Moves::Row(name));
            // Until the list says which rows are in sight, this one surely is.
            listed.sight = Some((key.clone(), key));
        }
    }

    /// The name and the key of the row that shows the same as `was`.
    fn row_that_shows(
        &self,
        was: &Shows,
        drawn: &Drawn,
        held: &Held,
    ) -> Option<(String, std::sync::Arc<str>)> {
        let parts = drawn.shown().making().parts();
        let entry = was.find(held)?;
        let part = drawn.shown().part_of(&Target::Entry(entry.id.clone()));
        let row = part.and_then(|part| self.view.row_of(parts, part));
        // A stretch that is open has its line above the rows of its work.
        let line = row.and_then(|row| row.stretch.as_deref());
        let row = line.filter(|_| was.line).or(row.map(|row| &*row.key));
        let held = match row {
            Some(key) => self.list.row(key)?,
            // The level hides this part of the message, and may show another.
            None => {
                let name = self.row_for(entry.message.as_deref()?, parts)?;
                self.list.get(self.list.named(name)?)?
            }
        };
        Some((held.name.to_string(), held.row.key.clone()))
    }
}
