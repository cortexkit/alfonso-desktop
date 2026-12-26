//! A pane whose chat is one list ([`Screens`]): it takes the changes of the
//! part of the chat it stands in, keeps the place the person reads at, and says
//! what it has in sight.
//!
//! [`Screens`]: alfonso_chat::list::screens::Screens

use std::collections::VecDeque;
use std::sync::Arc;

use alfonso_chat::list::follow::Sees;
use alfonso_chat::list::screens::{Drawn, Draws, Part};
use alfonso_chat::list::shared::{Held, View};
use alfonso_chat::list::shown::Edge;

use super::super::ring::Controls;
use super::super::rows::Parts;
use super::place::{Coming, Place};
use super::shown_rows::next_look;
use super::{PaneChat, Synced, Titles};
use crate::shown::Shown;

/// How many folds of a pane are remembered. The oldest goes first.
const FOLDS: usize = 500;

/// Where a pane's list goes, by no press.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Moves {
    /// To the row with this name, which shows what the row at the top showed and is
    /// put where that one stood.
    Row(String),
    /// What was read isn't in the chat any more.
    End,
}

/// What a pane keeps of a chat that it draws from the list.
pub(crate) struct Listed {
    /// What it asks [`Screens`](alfonso_chat::list::screens::Screens) for. It
    /// stays with the pane while it shows something else, so that it comes back
    /// to the same part of the chat.
    pub(crate) draws: Draws,
    /// The keys of the first and the last row in sight, as they were last drawn.
    pub(super) sight: Option<(Arc<str>, Arc<str>)>,
    /// It stands where its rows end, and goes along when more come.
    pub(crate) at_end: bool,
    /// The row at its top, while it doesn't stand at the end.
    pub(crate) place: Option<Place>,
    pub(crate) coming: Coming,
    /// Where the list has to be taken, because the rows are others now.
    pub(crate) moves: Option<Moves>,
    /// The chat goes on under the last row.
    goes_on: bool,
    /// The log that the entries of its rows were counted in. A chat gets another
    /// one when its Fonso moves to another computer.
    log: Option<String>,
    /// What the person opened and shut, the newest last.
    folded: VecDeque<Arc<str>>,
}

impl Listed {
    pub(super) fn new(draws: Draws) -> Self {
        Self {
            draws,
            sight: None,
            at_end: true,
            place: None,
            coming: Coming::No,
            moves: None,
            goes_on: false,
            log: None,
            folded: VecDeque::new(),
        }
    }

    /// It stands in this part from now on, for a reason of its own, and what it
    /// kept of its last place says nothing any more.
    pub(crate) fn turns_to(&mut self, part: Part) {
        self.at_end |= part == Part::End;
        (self.place, self.moves, self.coming) = (None, None, Coming::No);
        self.draws.part = part;
    }

    /// Notes the log that `held` is counted in. Says whether the rows came from
    /// another one until now.
    fn has_another_log(&mut self, held: &Held) -> bool {
        let log = held.resume(View::Simple).map(|(log, _)| log);
        let Some(log) = log.filter(|log| self.log.as_deref() != Some(log)) else {
            return false;
        };
        self.log.replace(log.to_owned()).is_some()
    }

    /// Another level says itself how each stretch stands, so only the parts
    /// that `keep` names are remembered on.
    pub(super) fn forget_folded(&mut self, keep: impl Fn(&str) -> bool) {
        self.folded.retain(|id| keep(id));
    }
}

/// What a pane draws beside its chat's rows.
pub(crate) struct Lines<'a> {
    pub elapsed: &'a str,
    pub doing: &'a str,
    pub controls: &'a Arc<Controls>,
    pub titles: &'a Arc<Titles>,
}

impl PaneChat {
    /// What it keeps of its chat, where that is one list.
    pub(crate) fn listed(&self) -> Option<&Listed> {
        self.listed.as_ref()
    }

    pub(crate) fn listed_mut(&mut self) -> Option<&mut Listed> {
        self.listed.as_mut()
    }

    /// Whether more of the chat follows under the last row, so that standing
    /// there is no end.
    pub(crate) fn goes_on_below(&self) -> bool {
        self.listed.as_ref().is_some_and(|listed| listed.goes_on)
    }

    /// Whether its rows are the ones of `drawn` as it is now.
    pub(crate) fn is_of(&self, drawn: &Drawn) -> bool {
        self.taken == drawn.number()
    }

    /// What it has in sight, for whoever reads the chat.
    pub(crate) fn has_in_sight(&self, drawn: Option<&Drawn>) -> Sees {
        let Some(listed) = &self.listed else {
            return Sees {
                view: alfonso_chat::list::shared::View::Full,
                at_end: true,
                between: None,
            };
        };
        let drawn = drawn.filter(|drawn| self.is_of(drawn) && self.taken != 0);
        if let Some(drawn) = drawn {
            let sight = listed.sight.as_ref();
            let sight = sight.filter(|(first, last)| {
                self.list.place(first).is_some() && self.list.place(last).is_some()
            });
            let sight = sight.map(|(first, last)| (&**first, &**last));
            return drawn.sees(&self.view, sight, listed.at_end);
        }
        // Until it has the rows of the place it goes to, it names that place.
        Sees {
            view: listed.draws.view,
            at_end: listed.draws.part == Part::End,
            between: match &listed.draws.part {
                Part::End => None,
                Part::Around(entry) => Some((entry.clone(), entry.clone())),
            },
        }
    }

    /// Notes which rows are in sight by their keys, which stay theirs when rows
    /// come in above them.
    pub(super) fn note_sight(&mut self) {
        let end = self.seen.end.min(self.list.len());
        let last = end.checked_sub(1).filter(|last| *last >= self.seen.start);
        let key = |at| self.list.get(at).map(|held| held.row.key.clone());
        let sight = last.and_then(|last| key(self.seen.start).zip(key(last)));
        if let Some(listed) = &mut self.listed {
            listed.sight = sight;
        }
    }

    /// Takes what changed in the part of the chat it stands in, and the lines
    /// beside its rows. `held` is the list that `drawn` was made from.
    pub(crate) fn take_drawn(&mut self, drawn: &Drawn, held: &Held, lines: &Lines<'_>) -> Synced {
        let parts = drawn.shown().making().parts();
        let mut pane = false;
        if self.controls != *lines.controls {
            self.set_controls(lines.controls.clone());
            pane = true;
        }
        if *self.titles != **lines.titles {
            self.titles = lines.titles.clone();
            self.look = next_look();
            pane = true;
        }
        let (touched, all) = drawn.since(self.taken);
        let news = self.taken != drawn.number();
        let listed = self.listed.as_mut().filter(|_| news);
        let is_another = listed.is_some_and(|listed| listed.has_another_log(held));
        if news {
            let changes = self.view.update(parts, &touched);
            if !changes.is_empty() {
                // Another level or another part of the chat isn't something that
                // came: its rows stand at once, and don't glide in. The same goes
                // for the rows of another log, where the messages that stood there
                // can have other names.
                if is_another {
                    self.turned += 1;
                } else if all && !self.list.rows().is_empty() {
                    self.arrivals += 1;
                }
                pane = true;
            }
            self.apply(changes);
            if !all && self.taken != 0 {
                // The calls whose records changed in between aren't known.
                self.look = next_look();
                pane = true;
            }
            self.taken = drawn.number();
        }
        // A Fonso that something else has woken has said nothing to the person
        // yet. At a level that hides its work, the line that it works is all
        // there is to see.
        let any = drawn.works() || drawn.shown().making().things().next().is_some();
        pane |= self.any != any || self.live != drawn.works() || !self.settled;
        self.any = any;
        if self.live && !drawn.works() {
            self.stream.clear();
        }
        self.live = drawn.works();
        if pane {
            self.make_rows(parts);
        }
        let goes_on = drawn.shown().below() == Edge::More;
        if let Some(listed) = &mut self.listed {
            pane |= listed.goes_on != goes_on;
            listed.goes_on = goes_on;
        }
        // A message that is stored gives an entry its second name without a change
        // of any row.
        if news || pane {
            self.follow_place(drawn, held, is_another);
        }
        let mut any = pane;
        for (own, words) in [
            (&mut self.elapsed, lines.elapsed),
            (&mut self.doing, lines.doing),
        ] {
            if Shown::peek(own) != words {
                words.clone_into(own);
                any = true;
            }
        }
        #[cfg(test)]
        self.check_drawn(parts);
        Synced { pane, any }
    }

    /// Remembers that the person opened or shut the part `id`, and gives the
    /// oldest such part up once there are too many.
    pub(super) fn remember_folded(&mut self, id: &str) {
        let Some(listed) = &mut self.listed else {
            return;
        };
        listed.folded.retain(|held| **held != *id);
        listed.folded.push_back(id.into());
        if listed.folded.len() > FOLDS
            && let Some(oldest) = listed.folded.pop_front()
        {
            self.keep_chosen(|id| *id != *oldest);
            self.unfolded.remove(&*oldest);
            self.said_toggles.remove(&*oldest);
        }
    }

    /// The first row that shows the entry or the part `key` names, by the name
    /// the list on screen knows it by.
    pub(crate) fn row_of_part(&self, key: &str, parts: &Parts) -> Option<&str> {
        let row = self.view.row_of(parts, key)?;
        let at = self.list.block_start(self.list.place(&row.key)?);
        Some(&self.list.get(at)?.name)
    }
}
