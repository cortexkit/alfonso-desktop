//! What is held of one session's stored steps: the newest ones the first read
//! gave, and the older ones read since, a page at a time.

use std::sync::Arc;

use super::{Refusal, Reply, Row, Session};
use crate::wire::steps::Bar;

/// What stands at the oldest end of the steps held.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edge {
    /// Older steps are stored and can be asked for.
    More,
    /// They have been asked for.
    Reading,
    /// They couldn't be read.
    Failed,
    /// The oldest step held is the first one recorded.
    First,
    /// Older steps are stored, but this Spending Tracker can't be asked for
    /// them.
    Unsupported,
}

#[derive(Debug, PartialEq)]
pub struct Loaded {
    /// As the first read gave them. Shared like `older`, so what was made
    /// from them can tell that they are still the same ones.
    newest: Arc<Vec<Bar>>,
    /// Whether steps were stored before `newest` when it was read.
    more_before_newest: bool,
    /// Those before them that reported usage, in time order. A pane keeps the
    /// list it last drew from, so it is shared, not copied.
    older: Arc<Vec<Bar>>,
    /// The oldest step held, before whose cursor the next page is asked for.
    oldest: Option<Place>,
    edge: Edge,
}

/// Where a step stands in its chat: by its time, and among steps of one time
/// by its cursor. A cursor alone says only when Spending Tracker stored the
/// step, and steps it found later can be older ones.
type Place = (u64, i64);

fn oldest_step(reply: &Reply) -> Option<Place> {
    reply.steps.iter().map(place_of).min()
}

fn place_of(row: &Row) -> Place {
    (row.occurred_at_ms, row.cursor)
}

fn place(bar: &Bar) -> Option<Place> {
    Some((bar.at_ms, i64::try_from(bar.order).ok()?))
}

fn by_time(mut bars: Vec<Bar>) -> Arc<Vec<Bar>> {
    bars.sort_by_key(|bar| (bar.at_ms, bar.order));
    bars.shrink_to_fit();
    Arc::new(bars)
}

impl Loaded {
    pub fn new(asked: &Session, reply: Reply) -> Result<Self, String> {
        let oldest = oldest_step(&reply);
        let more = reply.earlier_steps;
        let newest = Arc::new(reply.bars(asked)?);
        Ok(Self {
            newest,
            more_before_newest: more,
            older: Arc::default(),
            oldest,
            edge: match (more, oldest) {
                (false, _) => Edge::First,
                (true, Some(_)) => Edge::More,
                // No row could be read, so there is none to ask before.
                (true, None) => Edge::Unsupported,
            },
        })
    }

    pub fn newest(&self) -> &Arc<Vec<Bar>> {
        &self.newest
    }

    /// The steps before [`Self::newest`], in time order.
    pub fn older(&self) -> &Arc<Vec<Bar>> {
        &self.older
    }

    pub fn edge(&self) -> Edge {
        self.edge
    }

    /// Notes that older steps are being asked for, and returns the cursor to
    /// ask before.
    pub fn begin_older(&mut self) -> Option<i64> {
        let (_, before) = self.oldest.filter(|_| self.edge == Edge::More)?;
        self.edge = Edge::Reading;
        Some(before)
    }

    /// After a failed read, lets the older steps be asked for again.
    pub fn retry_older(&mut self) -> bool {
        let failed = self.edge == Edge::Failed;
        if failed {
            self.edge = Edge::More;
        }
        failed
    }

    /// The read of older steps still out won't be answered.
    pub fn drop_older_read(&mut self) -> bool {
        let reading = self.edge == Edge::Reading;
        if reading {
            self.edge = Edge::More;
        }
        reading
    }

    /// Takes the answer to a read of older steps.
    pub fn add_older(&mut self, asked: &Session, answer: Result<Reply, Refusal>) {
        self.edge = match answer {
            Ok(reply) => self.join(asked, reply).unwrap_or_else(|reason| {
                crate::log_line!("cache history: older steps: {reason}");
                Edge::Failed
            }),
            Err(Refusal::Malformed(_)) => Edge::Unsupported,
            Err(refusal) => {
                crate::log_line!("cache history: older steps: {}", refusal.into_words());
                Edge::Failed
            }
        };
    }

    fn join(&mut self, asked: &Session, mut reply: Reply) -> Result<Edge, String> {
        // Only steps before the ones held: an answer that gives the same ones
        // again must neither show them twice nor be asked for without end.
        reply
            .steps
            .retain(|row| self.oldest.is_none_or(|oldest| place_of(row) < oldest));
        let oldest = oldest_step(&reply);
        let more = reply.earlier_steps;
        let bars = reply.bars(asked)?;
        if more && oldest.is_none() {
            return Err("the answer goes no further back".into());
        }
        self.oldest = oldest.or(self.oldest);
        if !bars.is_empty() {
            let bars = bars.into_iter().filter(|bar| bar.reported_usage());
            self.older = by_time(bars.chain(self.older.iter().cloned()).collect());
        }
        Ok(if more { Edge::More } else { Edge::First })
    }

    /// Lets go of the older steps. Returns whether there was anything to.
    pub(super) fn release_older(&mut self) -> bool {
        let reading = self.drop_older_read();
        if self.older.is_empty() {
            return reading;
        }
        self.older = Arc::default();
        self.oldest = self.newest.iter().filter_map(place).min();
        if self.more_before_newest && self.edge != Edge::Unsupported {
            self.edge = Edge::More;
        }
        true
    }

    /// Over another connection there may be another Spending Tracker, which
    /// is asked for what the one before couldn't give.
    pub fn connection_changed(&mut self, restored: bool) -> bool {
        let again = match self.edge {
            Edge::Reading => true,
            Edge::Failed | Edge::Unsupported => restored && self.oldest.is_some(),
            Edge::More | Edge::First => false,
        };
        if again {
            self.edge = Edge::More;
        }
        again
    }

    /// Joins these steps, just read anew, to those `held` before: the ones
    /// before the oldest of these stay, so that a person who went back to
    /// them stays there. When more steps came meanwhile than one read gives,
    /// nothing says what lies between, and only the new ones are kept.
    pub fn keep_from(&mut self, held: &Self) {
        let Some(first) = self.oldest.filter(|_| self.more_before_newest) else {
            return;
        };
        if held.edge == Edge::Unsupported {
            self.edge = Edge::Unsupported;
        }
        let before = |bar: &Bar| place(bar).is_some_and(|held| held < first);
        if held.newest.iter().all(before) {
            return;
        }
        let kept = held
            .older
            .iter()
            .chain(held.newest.iter())
            .filter(|bar| before(bar) && bar.reported_usage());
        self.older = by_time(kept.cloned().collect());
        if !self.older.is_empty() {
            self.oldest = held.oldest;
            self.edge = held.edge;
            self.drop_older_read();
        }
    }
}
