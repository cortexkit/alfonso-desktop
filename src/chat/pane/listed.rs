//! A pane whose chat is one list ([`Screens`]): it takes the changes of the
//! part of the chat it stands in, keeps the place the person reads at, and says
//! what it has in sight.
//!
//! [`Screens`]: alfonso_chat::list::screens::Screens

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_chat::list::follow::Sees;
use alfonso_chat::list::screens::{Drawn, Draws, Part};
use alfonso_chat::list::shared::{Held, View};
use alfonso_chat::list::shown::Edge;

use super::super::ring::Controls;
use super::super::rows::Parts;
use super::place::Coming;
use super::shown_rows::next_look;
use super::{Level, PaneChat, Ran, Synced, Titles};
use crate::shown::Shown;

/// How many folds of a pane are remembered. The oldest goes first.
const FOLDS: usize = 500;

/// What a pane keeps of a chat that it draws from the list.
pub(crate) struct Listed {
    /// What it asks [`Screens`](alfonso_chat::list::screens::Screens) for. It
    /// stays with the pane while it shows something else, so that it comes back
    /// to the same part of the chat.
    pub(crate) draws: Draws,
    /// The keys of the first and the last row in sight, as they were last drawn.
    pub(super) sight: Option<(Arc<str>, Arc<str>)>,
    pub(crate) coming: Coming,
    /// The chat goes on under the last row.
    goes_on: bool,
    /// There is still an older part to read above the rows.
    pub(crate) earlier: bool,
    pub(crate) fading: bool,
    pub(crate) bottom: bool,
    pub(crate) earlier_at: Option<Instant>,
    pub(crate) earlier_line: bool,
    pub(crate) room_above: Cell<bool>,
    pub(crate) known: bool,
    pub(crate) target_level: Option<Level>,
    pub(crate) opening: Opening,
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
            coming: Coming::No,
            goes_on: false,
            earlier: false,
            fading: false,
            bottom: false,
            earlier_at: None,
            earlier_line: false,
            room_above: Cell::new(false),
            known: false,
            target_level: None,
            opening: Opening::new(),
            log: None,
            folded: VecDeque::new(),
        }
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

pub(crate) const EARLIER_DELAY: Duration = Duration::from_millis(300);

/// Measures the visible transition, not just how long the service took to answer.
pub(crate) struct Opening {
    since: Instant,
    first: Cell<Option<Duration>>,
    full: Cell<Option<Duration>>,
    logged: bool,
}

impl Opening {
    pub(crate) fn new() -> Self {
        Self {
            since: Instant::now(),
            first: Cell::new(None),
            full: Cell::new(None),
            logged: false,
        }
    }

    pub(crate) fn saw(&self, rows: bool, complete: bool) -> bool {
        if self.logged || self.full.get().is_some() {
            return false;
        }
        if rows && self.first.get().is_none() {
            self.first.set(Some(self.since.elapsed()));
        }
        if complete {
            self.full.set(Some(self.since.elapsed()));
        }
        complete
    }

    pub(crate) fn log(&mut self, chat: &alfonso_core::wire::transcript::Key, view: View) {
        let Some(full) = self.full.get().filter(|_| !self.logged) else {
            return;
        };
        self.logged = true;
        let first = self
            .first
            .get()
            .map_or_else(|| "none".into(), |t| t.as_millis().to_string());
        alfonso_core::log_line!(
            "chat list: {}: pane {view:?} first_ms={first} full_ms={}",
            alfonso_core::wire::quick_chat::listed_session(chat),
            full.as_millis()
        );
    }
}

/// What a pane draws beside its chat's rows.
pub(crate) struct Lines<'a> {
    /// Since when the turn runs.
    pub since: Option<i64>,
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

    /// It stands in this part of its chat from now on, for a reason of its own, and
    /// what it kept of its last place says nothing any more.
    pub(crate) fn turns_to(&mut self, part: Part) {
        if let Some(listed) = &mut self.listed {
            self.stands.at_end |= part == Part::End;
            (self.stands.place, self.stands.moves) = (None, None);
            (listed.coming, listed.draws.part) = (Coming::No, part);
            listed.bottom = listed.earlier && listed.draws.part == Part::End;
        }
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
        let drawn = drawn.filter(|drawn| self.is_of(drawn) && self.taken != 0 && !listed.fading);
        if let Some(drawn) = drawn {
            let sight = listed.sight.as_ref();
            let sight = sight.filter(|(first, last)| {
                self.list.place(first).is_some() && self.list.place(last).is_some()
            });
            let sight = sight.map(|(first, last)| (&**first, &**last));
            return drawn.sees(&self.view, sight, self.stands.at_end);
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
        let mut pane = self.close_unseen_standing();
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
        // A Fonso that something else has woken has said nothing to the person
        // yet. At a level that hides its work, the line that it works is all
        // there is to see.
        let works = drawn.works() && !self.unseen;
        if news {
            // Said first, so that a turn's first step stands below the line of
            // the steps before it and doesn't join them.
            self.view.works_from_now(works);
            let changes = self.view.update(parts, &touched);
            if !changes.is_empty() {
                // Another level or another part of the chat isn't something that
                // came: its rows stand at once, and don't glide in. The same goes
                // for the rows of another log, where the messages that stood there
                // can have other names.
                if is_another {
                    self.turned += 1;
                    self.standing.clear();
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
        let any = works || drawn.shown().making().things().next().is_some();
        pane |= self.any != any || self.live != works || !self.settled;
        self.any = any;
        if self.live && !works {
            self.stream.clear();
        }
        self.live = works;
        if pane {
            self.make_rows(parts);
        }
        let goes_on = drawn.shown().below() == Edge::More;
        if let Some(listed) = &mut self.listed {
            pane |= listed.goes_on != goes_on;
            listed.goes_on = goes_on;
            let earlier = drawn.shown().above() == Edge::More;
            let known = drawn.shown().above() != Edge::Unknown;
            pane |= listed.earlier != earlier || listed.known != known;
            listed.earlier = earlier;
            listed.known = known;
        }
        // A message that is stored gives an entry its second name without a change
        // of any row.
        if news || pane {
            self.follow_place(drawn, held, is_another);
        }
        let mut any = pane | self.runs_for(&lines.since.map_or(Ran::Unknown, Ran::Since));
        if *Shown::peek(&self.doing) != lines.doing {
            lines.doing.clone_into(&mut self.doing);
            any = true;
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
