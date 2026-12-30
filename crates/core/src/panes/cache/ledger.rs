//! Every step the page can show, in time order, and the turns they make.
//!
//! The newest steps come with the model and are held as the page draws them.
//! The older ones, read as a person goes back, can be tens of thousands: they
//! stay as they were read, and only those in sight are made into what is
//! drawn.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::{Step, bar_view};
use crate::model::ViewRef;
use crate::wire::steps::{Bar, history::Edge};

/// What is worked out once for each list of older steps.
#[derive(Default)]
struct OlderFacts {
    /// Where each turn starts, oldest first.
    starts: Vec<u32>,
    /// Each step's own number beside its place, by number.
    places: Vec<(u64, u32)>,
}

/// Where each turn of `runs` starts. Consecutive steps of one run are a turn.
/// Steps without a run never merge: nothing says where the person's turns
/// began.
fn starts<'a>(runs: impl Iterator<Item = Option<&'a str>>) -> Vec<u32> {
    let mut before: Option<Option<&str>> = None;
    let mut starts = Vec::new();
    for (at, run) in runs.enumerate() {
        if run.is_none() || before != Some(run) {
            starts.push(at as u32);
        }
        before = Some(run);
    }
    starts
}

impl OlderFacts {
    fn of(bars: &[Bar]) -> Self {
        let mut places: Vec<_> = bars.iter().map(|bar| bar.id()).zip(0..).collect();
        places.sort_unstable();
        let mut starts = starts(bars.iter().map(Bar::cache_turn_key));
        starts.shrink_to_fit();
        Self { starts, places }
    }
}

/// How the steps are numbered for a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Places {
    /// By the design sample's own turn numbers.
    Own,
    /// Counted from the chat's first recorded step, which is held.
    Counted,
    /// Not at all: how many steps came before the ones held isn't known.
    Unknown,
}

pub struct Ledger {
    older: Arc<Vec<Bar>>,
    facts: Rc<OlderFacts>,
    /// How many of `older` come before `recent`. The rest are among it.
    split: usize,
    recent: Vec<Step>,
    starts: Vec<u32>,
    places: Places,
    /// What stands before the oldest step; none where no stored steps are
    /// read, as in the design sample.
    pub edge: Option<Edge>,
}

impl Ledger {
    /// The steps of the design sample.
    pub fn sample(steps: Vec<Step>) -> Self {
        Self::new(None, Arc::default(), steps, None, Places::Own)
    }

    /// `recent` in time order, after those of `older` that are before them.
    /// `edge` says what stands before them all, once stored steps were read.
    /// What `last` worked out of the same older steps is used again.
    pub fn live(
        last: Option<&Self>,
        older: Arc<Vec<Bar>>,
        recent: Vec<Step>,
        edge: Option<Edge>,
    ) -> Self {
        let places = match edge {
            Some(Edge::First) => Places::Counted,
            _ => Places::Unknown,
        };
        Self::new(last, older, recent, edge, places)
    }

    fn new(
        last: Option<&Self>,
        older: Arc<Vec<Bar>>,
        recent: Vec<Step>,
        edge: Option<Edge>,
        places: Places,
    ) -> Self {
        let facts = match last {
            Some(last) if Arc::ptr_eq(&last.older, &older) => last.facts.clone(),
            _ => Rc::new(OlderFacts::of(&older)),
        };
        let split = recent.first().map_or(older.len(), |first| {
            older.partition_point(|bar| (bar.at_ms as i64) < first.at_ms)
        });
        let mut all = facts.starts.clone();
        all.truncate(all.partition_point(|start| (*start as usize) < split));
        let joined = split
            .checked_sub(1)
            .and_then(|at| older[at].cache_turn_key())
            .is_some_and(|run| {
                recent
                    .first()
                    .is_some_and(|step| step.run_id.as_deref() == Some(run))
            });
        all.extend(
            starts(recent.iter().map(|step| step.run_id.as_deref()))
                .into_iter()
                .skip(usize::from(joined))
                .map(|start| start + split as u32),
        );
        Self {
            older,
            facts,
            split,
            recent,
            starts: all,
            places,
            edge,
        }
    }

    pub fn len(&self) -> usize {
        self.split + self.recent.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn recent(&self) -> &[Step] {
        &self.recent
    }

    /// The number that names the step at `at`, whatever is read before it.
    pub fn number(&self, at: usize) -> u64 {
        match at.checked_sub(self.split) {
            Some(at) => self.recent[at].number,
            None => self.older[at].id(),
        }
    }

    /// Where the step `number` names is.
    pub fn at(&self, number: u64) -> Option<usize> {
        let places = &self.facts.places;
        let older = places
            .binary_search_by_key(&number, |(number, _)| *number)
            .ok()
            .map(|found| places[found].1 as usize)
            .filter(|at| *at < self.split);
        older.or_else(|| {
            let at = self.recent.iter().position(|step| step.number == number)?;
            Some(self.split + at)
        })
    }

    pub fn time(&self, at: usize) -> i64 {
        match at.checked_sub(self.split) {
            Some(at) => self.recent[at].at_ms,
            None => self.older[at].at_ms as i64,
        }
    }

    pub fn step(&self, at: usize) -> Step {
        let mut step = match at.checked_sub(self.split) {
            Some(at) => self.recent[at].clone(),
            None => Step::of_bar(&self.older[at]),
        };
        step.place = match self.places {
            Places::Own => Some(step.number),
            Places::Counted => Some(at as u64 + 1),
            Places::Unknown => None,
        };
        step
    }

    pub fn steps(&self, range: Range<usize>) -> Vec<Step> {
        range.map(|at| self.step(at)).collect()
    }

    /// Whether the table says something under the step at `at`: that it lost
    /// its prefix, or that the context was reduced before it.
    fn noted(&self, at: usize) -> bool {
        let facts = |at: usize| match at.checked_sub(self.split) {
            Some(at) => {
                let step = &self.recent[at];
                (step.bust, step.prompt, step.prompt_estimated)
            }
            None => {
                let bar = &self.older[at];
                (bar.bust(), bar.prompt, bar.prompt_estimated())
            }
        };
        let (bust, prompt, estimated) = facts(at);
        bust || at.checked_sub(1).map(facts).is_some_and(|before| {
            !estimated && !before.2 && super::reduced_by(before.1, prompt).is_some()
        })
    }

    /// Whether the table's row `row` has a line under its figures. Rows are
    /// as high as this says before they are drawn, so that the table scrolls
    /// to where it should.
    pub fn row_noted(&self, row: Row) -> bool {
        match row {
            Row::Turn { turn, .. } => self.turn(turn).any(|at| self.noted(at)),
            Row::Step(at) => self.noted(at),
        }
    }

    /// The view whose rebuilding lost an older step's prefix. A recent step
    /// has the reason in its words already.
    pub fn older_view(&self, at: usize) -> Option<ViewRef> {
        (at < self.split)
            .then(|| bar_view(&self.older[at]))
            .flatten()
    }

    pub fn older_views(&self, range: Range<usize>) -> impl Iterator<Item = ViewRef> + '_ {
        (range.start..range.end.min(self.split)).filter_map(|at| self.older_view(at))
    }

    pub fn turns(&self) -> usize {
        self.starts.len()
    }

    /// The steps of turn `turn`, counted from the newest.
    pub fn turn(&self, turn: usize) -> Range<usize> {
        let from_oldest = self.starts.len() - 1 - turn;
        let end = self
            .starts
            .get(from_oldest + 1)
            .map_or(self.len(), |start| *start as usize);
        self.starts[from_oldest] as usize..end
    }

    /// The turn the step at `at` is in, counted from the newest.
    pub fn turn_of(&self, at: usize) -> usize {
        self.starts.len() - self.starts.partition_point(|start| *start as usize <= at)
    }

    /// The step whose number names turn `turn` while steps come at either
    /// end: its first, unless more of the turn may still be read.
    pub fn turn_number(&self, turn: usize) -> u64 {
        let steps = self.turn(turn);
        let cut = steps.start == 0
            && turn > 0
            && !matches!(self.edge, None | Some(Edge::First | Edge::Unsupported));
        self.number(if cut { steps.end - 1 } else { steps.start })
    }
}

/// What one row of the table shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A turn, counted from the newest, and whether its steps stand below.
    Turn { turn: usize, opened: bool },
    /// The step at this place.
    Step(usize),
}

/// The table's rows, newest first: each turn, and under an open one its
/// steps. Only the open turns are listed, however many turns there are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rows {
    turns: usize,
    /// Each open turn, from the newest, with its first step's place, its
    /// count of steps and its row.
    open: Vec<Open>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Open {
    turn: usize,
    first: usize,
    steps: usize,
    row: usize,
}

impl Rows {
    /// `opened` names a step of each open turn.
    pub fn new(ledger: &Ledger, opened: &HashSet<u64>) -> Self {
        let mut turns: Vec<_> = opened
            .iter()
            .filter_map(|number| Some(ledger.turn_of(ledger.at(*number)?)))
            .collect();
        turns.sort_unstable();
        turns.dedup();
        let mut above = 0;
        let open = turns
            .into_iter()
            .map(|turn| {
                let steps = ledger.turn(turn);
                let row = turn + above;
                above += steps.len();
                Open {
                    turn,
                    first: steps.start,
                    steps: steps.len(),
                    row,
                }
            })
            .collect();
        Self {
            turns: ledger.turns(),
            open,
        }
    }

    pub fn len(&self) -> usize {
        self.turns + self.open.iter().map(|open| open.steps).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.turns == 0
    }

    pub fn is_open(&self, turn: usize) -> bool {
        self.open
            .binary_search_by_key(&turn, |open| open.turn)
            .is_ok()
    }

    pub fn get(&self, row: usize) -> Row {
        let after = self.open.partition_point(|open| open.row <= row);
        let Some(open) = after.checked_sub(1).map(|at| self.open[at]) else {
            return Row::Turn {
                turn: row,
                opened: false,
            };
        };
        match row - open.row {
            0 => Row::Turn {
                turn: open.turn,
                opened: true,
            },
            // An open turn's newest step comes first.
            below if below <= open.steps => Row::Step(open.first + open.steps - below),
            below => Row::Turn {
                turn: open.turn + below - open.steps,
                opened: false,
            },
        }
    }

    /// The row of turn `turn`.
    pub fn of_turn(&self, turn: usize) -> usize {
        let above = self.open.iter().take_while(|open| open.turn < turn);
        turn + above.map(|open| open.steps).sum::<usize>()
    }

    /// The row that shows the step at `at`: its own in an open turn, or else
    /// its turn's.
    pub fn of_step(&self, ledger: &Ledger, at: usize) -> usize {
        let turn = ledger.turn_of(at);
        let row = self.of_turn(turn);
        if self.is_open(turn) {
            row + ledger.turn(turn).end - at
        } else {
            row
        }
    }
}

/// The turns a person opened, and where the keyboard is among them.
#[derive(Default)]
pub struct Folds {
    /// A step of each open turn.
    pub opened: HashSet<u64>,
    /// A step of the turn the keyboard is on.
    pub cursor: Option<u64>,
    /// The picked step last followed.
    pub seen: Option<u64>,
}

impl Folds {
    pub fn cursor_turn(&self, ledger: &Ledger) -> Option<usize> {
        Some(ledger.turn_of(ledger.at(self.cursor?)?))
    }

    /// Opens the turn of a fresh pick, once: drawing again must not open a
    /// turn the person closed while the pick stayed. Returns its place.
    pub fn follow_pick(&mut self, ledger: &Ledger, picked: Option<u64>) -> Option<usize> {
        if self.seen == picked {
            return None;
        }
        self.seen = picked;
        self.open_step(ledger, picked?)
    }

    pub fn open_step(&mut self, ledger: &Ledger, number: u64) -> Option<usize> {
        let at = ledger.at(number)?;
        self.opened.insert(number);
        self.cursor = Some(number);
        Some(at)
    }

    /// Opens or closes the turn the keyboard is on, or else the newest.
    pub fn toggle(&mut self, ledger: &Ledger) {
        if !ledger.is_empty() {
            self.toggle_turn(ledger, self.cursor_turn(ledger).unwrap_or(0));
        }
    }

    pub fn toggle_turn(&mut self, ledger: &Ledger, turn: usize) {
        let steps = ledger.turn(turn);
        let number = ledger.number(steps.end - 1);
        self.cursor = Some(number);
        let opened = self.opened.len();
        self.opened
            .retain(|step| ledger.at(*step).is_none_or(|at| !steps.contains(&at)));
        if self.opened.len() == opened {
            self.opened.insert(number);
        }
    }

    /// Moves the keyboard `by` turns towards the older ones, and returns the
    /// turn it is on.
    pub fn step(&mut self, ledger: &Ledger, by: isize) -> Option<usize> {
        let last = ledger.turns().checked_sub(1)?;
        let turn = self
            .cursor_turn(ledger)
            .map_or(0, |turn| turn.saturating_add_signed(by).min(last));
        self.cursor = Some(ledger.number(ledger.turn(turn).end - 1));
        Some(turn)
    }
}

#[cfg(test)]
mod tests;
