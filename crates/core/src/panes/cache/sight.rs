//! Where in time the page stands: which rows the table shows and which steps
//! the chart does. Scrolling the table takes the chart along.

use std::ops::Range;

use super::{Ledger, Row, Rows};
use crate::wire::steps::history::Edge;

/// Older steps are asked for once this few rows stand below those in sight.
const ROWS_BEFORE_EDGE: usize = 20;
/// The same for the steps left of the chart.
const STEPS_BEFORE_EDGE: usize = 100;

#[derive(Default)]
pub struct Sight {
    /// The newest step the chart shows, by its number; none while it shows
    /// the newest there is and moves on with each that comes.
    end: Option<u64>,
    /// The rows of the table in sight; none where no table is drawn.
    rows: Option<Range<usize>>,
    /// The steps the chart was last drawn with.
    pub chart: Range<usize>,
    /// How many bars the chart has room for.
    pub room: usize,
    /// The person tried to go further back than what is held.
    tried: bool,
    /// The table is about to scroll to what the chart already shows.
    keep_chart: bool,
    /// What is left of a sideways scroll too short for a whole bar.
    sideways: f32,
}

/// What stands on the line at the table's oldest end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeLine {
    Reading,
    Failed,
    First,
}

impl EdgeLine {
    pub fn words(self) -> &'static str {
        match self {
            Self::Reading => "Reading earlier requests…",
            Self::Failed => "Earlier requests can’t be read right now.",
            Self::First => "This chat’s first recorded request",
        }
    }
}

impl Sight {
    /// The person moved back from the newest steps.
    pub fn moved_back(&self) -> bool {
        self.end.is_some() || self.top() > 0
    }

    /// The chart shows other steps than the newest.
    pub fn chart_moved_back(&self) -> bool {
        self.end.is_some()
    }

    fn top(&self) -> usize {
        self.rows.as_ref().map_or(0, |rows| rows.start)
    }

    /// The steps the chart shows when `shown` of them fit.
    pub fn chart_of(&mut self, ledger: &Ledger, shown: usize) -> Range<usize> {
        let len = ledger.len();
        // A step that is held no more has nothing to stand on: the page is
        // at its newest end again.
        let at = self.end.and_then(|number| ledger.at(number));
        let end = at.map_or(len, |at| (at + 1).max(shown).min(len));
        // At the oldest steps held the chart stays full and ends at a newer
        // one than asked for. It keeps to that one, so that older steps read
        // then push nothing aside.
        self.end = (end < len).then(|| ledger.number(end - 1));
        self.chart = end.saturating_sub(shown)..end;
        self.chart.clone()
    }

    pub fn no_table(&mut self) {
        self.rows = None;
    }

    fn end_at(&mut self, ledger: &Ledger, at: usize) {
        self.end = (at + 1 < ledger.len()).then(|| ledger.number(at));
    }

    /// Notes the table's rows in sight. The chart then ends at the newest
    /// step of the topmost, unless it ends at another step of that same row.
    /// Returns whether the page is to be drawn again.
    pub fn saw(&mut self, ledger: &Ledger, table: &Rows, rows: Range<usize>) -> bool {
        if self.rows.as_ref() == Some(&rows) || table.is_empty() {
            return false;
        }
        let before = (self.end, self.moved_back());
        let top = rows.start.min(table.len() - 1);
        self.rows = Some(rows);
        if !std::mem::take(&mut self.keep_chart) {
            let (newest, whole) = match table.get(top) {
                Row::Step(at) => (at, at..at + 1),
                Row::Turn { turn, opened } => {
                    let steps = ledger.turn(turn);
                    let newest = steps.end - 1;
                    (newest, if opened { newest..steps.end } else { steps })
                }
            };
            let end = match self.end {
                Some(number) => ledger.at(number),
                None => Some(ledger.len() - 1),
            };
            if !end.is_some_and(|at| whole.contains(&at)) {
                self.end_at(ledger, newest);
            }
        }
        before != (self.end, self.moved_back())
    }

    /// The person is scrolling the table by hand, `older` towards its end:
    /// what an earlier press or key asked of the chart is over.
    pub fn by_hand(&mut self, older: bool) {
        self.keep_chart = false;
        self.tried |= older;
    }

    /// The person moved the chart sideways by `points`, more for older, over
    /// bars `each` points apart. Returns the row the table is to show at its
    /// top, if that is another one, and whether anything moved.
    pub fn sideways(
        &mut self,
        ledger: &Ledger,
        table: &Rows,
        points: f32,
        each: f32,
    ) -> (Option<usize>, bool) {
        self.tried |= points > 0.;
        let points = self.sideways + points;
        let bars = (points / each.max(1.)).trunc();
        self.sideways = points - bars * each.max(1.);
        let shown = self.chart.len();
        let end = self
            .chart
            .end
            .saturating_add_signed(-(bars as isize))
            .clamp(shown, ledger.len().max(shown));
        if end == self.chart.end || shown == 0 {
            // At either end there is nothing left to gather for.
            if bars != 0. {
                self.sideways = 0.;
            }
            return (None, false);
        }
        self.end_at(ledger, end - 1);
        self.chart = end - shown..end;
        let row = table.of_step(ledger, end - 1);
        let scroll = self.rows.is_some() && row != self.top();
        self.keep_chart = scroll;
        (scroll.then_some(row), true)
    }

    /// Brings the step at `at` into the chart, moving it no further than
    /// that takes, before the table shows the step's row.
    pub fn show(&mut self, ledger: &Ledger, table: &Rows, at: usize) {
        let shown = self.chart.len();
        if at < self.chart.start {
            self.end_at(ledger, (at + shown).min(ledger.len()) - 1);
        } else if at >= self.chart.end {
            self.end_at(ledger, at);
        }
        let row = table.of_step(ledger, at);
        self.keep_chart = self.rows.as_ref().is_some_and(|rows| !rows.contains(&row));
        self.tried |= at == 0;
    }

    /// The steps in sight: those of the chart, and those of the table's rows.
    pub fn steps_in_sight(&self, ledger: &Ledger, table: &Rows) -> Vec<Range<usize>> {
        let rows = self.rows.clone().unwrap_or_default();
        (rows.start..rows.end.min(table.len()))
            .map(|row| match table.get(row) {
                Row::Turn { turn, .. } => ledger.turn(turn),
                Row::Step(at) => at..at + 1,
            })
            .chain(std::iter::once(
                self.chart.start..self.chart.end.min(ledger.len()),
            ))
            .collect()
    }

    /// The table is about to be scrolled; the chart stays as it is.
    pub fn hold_chart(&mut self) {
        self.keep_chart = self.rows.is_some();
    }

    /// The keyboard is on the oldest turn and was asked to go on.
    pub fn try_older(&mut self) {
        self.tried = true;
    }

    /// The table scrolls to its newest row, and takes the chart along. One
    /// that is there already has only the chart to move.
    pub fn to_newest(&mut self) {
        if self.top() == 0 {
            self.end = None;
        }
        self.tried = false;
        self.keep_chart = false;
        self.sideways = 0.;
    }

    /// Whether older steps are to be read: some are stored, and either the
    /// chart has room for more than are held, or the person has moved and
    /// what is in sight comes near the oldest held. The feed brings only a
    /// chat's last fifty steps, which would leave a wide chart half empty.
    pub fn wants_older(&self, ledger: &Ledger, table: &Rows) -> bool {
        let near_rows = self
            .rows
            .as_ref()
            .is_some_and(|rows| rows.end + ROWS_BEFORE_EDGE >= table.len());
        let near = near_rows || self.chart.start < STEPS_BEFORE_EDGE;
        ledger.edge == Some(Edge::More)
            && (ledger.len() < self.room || (self.tried || self.moved_back()) && near)
    }

    pub fn edge_line(&self, ledger: &Ledger, table: &Rows) -> Option<EdgeLine> {
        match ledger.edge? {
            Edge::Reading => Some(EdgeLine::Reading),
            Edge::More if self.wants_older(ledger, table) => Some(EdgeLine::Reading),
            Edge::Failed => Some(EdgeLine::Failed),
            Edge::First => Some(EdgeLine::First),
            Edge::More | Edge::Unsupported => None,
        }
    }
}

#[cfg(test)]
mod tests;
