//! The histories in the app's memory: for each list a window shows, what
//! every computer has given of it, how far down they can be shown together,
//! and which page to read next.
//!
//! Each computer gives its answers newest first, a page at a time. The last
//! answer of a computer's last page is as far as is known of it. Below that
//! point the computer may hold more, so nothing older of any other computer
//! is shown either until it has said: otherwise older answers would appear
//! above ones already read. Reading on then asks the computer that holds the
//! list back.
//!
//! A computer that hasn't given its first page yet, or that failed, holds
//! nobody back. The page says so instead.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::{Entry, Failure, Page, Query};
use crate::wire::retry_wait;

/// A computer: none for this one, else a paired one's fingerprint.
pub type At = Option<String>;

/// The most answers kept from one computer for one list. Reading on stops
/// there, and the list says that it ends early.
pub const MOST: usize = 1000;

/// How many lists are kept that no window shows, so that going back to one
/// shows it at once.
const UNSEEN: usize = 4;

/// What is known of a computer before it is asked for its answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Whether it keeps a history isn't known yet.
    #[default]
    Unknown,
    /// It does, and it can be asked over the link of this number.
    Offered(u64),
    /// It doesn't.
    Absent,
    /// It can't be reached.
    Unreachable,
}

/// One read to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub query: Query,
    pub at: At,
    pub ticket: u64,
    /// Where the page begins; none for the newest one.
    pub before: Option<String>,
}

/// The read on its way to a computer, for one list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Out {
    ticket: u64,
    before: Option<String>,
}

/// What one computer has given of one list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Newest first, without a gap.
    entries: Vec<Entry>,
    names: BTreeMap<String, String>,
    next: Option<String>,
    /// A first page has come.
    answered: bool,
    failed: Option<Failure>,
    standing: Standing,
}

impl Held {
    pub fn answered(&self) -> bool {
        self.answered
    }

    /// Why the last read failed, if it did.
    pub fn failed(&self) -> Option<&Failure> {
        self.failed.as_ref()
    }

    pub fn standing(&self) -> Standing {
        self.standing
    }

    pub fn needs_update(&self) -> bool {
        self.standing == Standing::Absent || self.failed == Some(Failure::NeedsUpdate)
    }

    pub fn holds_any(&self) -> bool {
        !self.entries.is_empty()
    }

    fn reachable(&self) -> bool {
        self.failed.is_none() && matches!(self.standing, Standing::Offered(_) | Standing::Unknown)
    }

    /// Whether older answers follow that would have to be read first.
    fn holds_back(&self) -> bool {
        self.answered && self.next.is_some() && self.reachable()
    }

    fn full(&self) -> bool {
        self.entries.len() >= MOST
    }

    /// The time down to which everything is known, while more follows. A
    /// page none of whose answers could be read says nothing of its time.
    fn frontier(&self) -> Option<i64> {
        self.holds_back()
            .then(|| self.entries.last().map_or(i64::MAX, |e| e.answered_at_ms))
    }

    /// Takes the newest page. What was held below it stays when the page
    /// reaches down to it; otherwise there is a gap, and the list starts
    /// again from this page. A page that says nothing follows is the whole
    /// list.
    fn newest(&mut self, page: Page) {
        let overlap = page
            .next_before
            .as_ref()
            .and_then(|_| {
                let last = page.entries.last()?;
                self.entries.iter().position(|held| same(held, last))
            })
            .map(|at| self.entries.split_off(at + 1));
        self.entries = page.entries;
        match overlap {
            // An empty rest means this page ends where the held list did, so
            // both say the same about what follows.
            Some(rest) if !rest.is_empty() => {
                let gone: BTreeSet<_> = self.entries.iter().map(key).collect();
                let rest: Vec<_> = rest
                    .into_iter()
                    .filter(|entry| !gone.contains(&key(entry)))
                    .collect();
                self.entries.extend(rest);
                self.names.extend(page.names);
            }
            _ => {
                self.names = page.names;
                self.next = page.next_before;
            }
        }
        self.settle();
    }

    fn older(&mut self, page: Page) {
        // A page that leads back to itself would be asked for without end.
        let next = page
            .next_before
            .filter(|next| Some(next) != self.next.as_ref());
        self.entries.extend(page.entries);
        for (id, name) in page.names {
            // The newest page's names were looked up last.
            self.names.entry(id).or_insert(name);
        }
        self.next = next;
        self.settle();
    }

    /// Two answers with one id and time would be one row twice.
    fn settle(&mut self) {
        let mut seen = BTreeSet::new();
        self.entries.retain(|entry| seen.insert(key(entry)));
        if self.entries.len() > MOST {
            self.entries.truncate(MOST);
            // More follows now, though it is never read: a full list asks
            // for nothing older, so where it follows doesn't matter.
            self.next.get_or_insert_default();
        }
        self.answered = true;
        self.failed = None;
    }
}

fn key(entry: &Entry) -> (i64, String) {
    (entry.answered_at_ms, entry.id.clone())
}

fn same(a: &Entry, b: &Entry) -> bool {
    a.answered_at_ms == b.answered_at_ms && a.id == b.id
}

/// The reads one computer still owes a list. No page shows any of it.
#[derive(Debug, Default)]
struct Reading {
    out: Option<Out>,
    /// The newest page is wanted again.
    owed: bool,
    failures: u32,
    /// After a failure: not before then.
    after: Option<Instant>,
}

/// One list: every computer's part of it, this computer's first.
#[derive(Debug, Default)]
pub struct List {
    computers: BTreeMap<At, Held>,
    reading: BTreeMap<At, Reading>,
}

impl List {
    pub fn computers(&self) -> impl Iterator<Item = (&At, &Held)> {
        self.computers.iter()
    }

    /// The computer that keeps the list from showing more, with the time it
    /// has said everything down to.
    fn limit(&self) -> Option<(i64, &At)> {
        self.computers
            .iter()
            .filter_map(|(at, held)| Some((held.frontier()?, at)))
            // Of two at the same time the one listed first holds back more:
            // its own answers of that time stand above the other's.
            .max_by(|(a, at), (b, other)| a.cmp(b).then_with(|| other.cmp(at)))
    }

    /// The answers that can be shown, newest first. Answers of one time stay
    /// in the order of their computers, and one computer's in its own order.
    pub fn shown(&self) -> Vec<(&At, &Entry)> {
        let limit = self.limit();
        let mut rows: Vec<_> = self
            .computers
            .iter()
            .flat_map(|(at, held)| held.entries.iter().map(move |entry| (at, entry)))
            .filter(|(at, entry)| {
                limit.is_none_or(|(time, first)| {
                    entry.answered_at_ms > time || (entry.answered_at_ms == time && *at <= first)
                })
            })
            .collect();
        rows.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.answered_at_ms));
        rows
    }

    /// How many answers are shown, which a pane notes beside "the end is
    /// near": once more are shown, that was said of an earlier list.
    pub fn count(&self) -> usize {
        self.shown().len()
    }

    /// Older answers are on their way.
    pub fn reading_older(&self) -> bool {
        self.reading
            .values()
            .any(|reading| reading.out.as_ref().is_some_and(|out| out.before.is_some()))
    }

    /// The list ends before its last answer, because a computer has given as
    /// many as are kept.
    pub fn cut(&self) -> bool {
        self.limit()
            .is_some_and(|(_, at)| self.computers[at].full())
    }

    /// The names of the Fonsos in it, by id. Where two computers differ, a
    /// row still takes its own computer's ([`Held::name`]).
    pub fn names(&self) -> impl Iterator<Item = (&str, &str)> {
        self.computers
            .values()
            .flat_map(|held| &held.names)
            .map(|(id, name)| (id.as_str(), name.as_str()))
    }

    /// The name the computer `at` gives the Fonso `id`, or any other does.
    pub fn name(&self, at: &At, id: &str) -> Option<&str> {
        let own = self.computers.get(at).and_then(|held| held.names.get(id));
        own.or_else(|| self.computers.values().find_map(|held| held.names.get(id)))
            .map(String::as_str)
    }

    fn owe(&mut self, at: &At) {
        self.reading.entry(at.clone()).or_default().owed = true;
    }
}

/// Every list held, and the order the ones out of sight left it in.
#[derive(Debug, Default)]
pub struct Histories {
    lists: BTreeMap<Query, List>,
    in_sight: BTreeSet<Query>,
    left: Vec<Query>,
    tickets: u64,
}

impl Histories {
    pub fn list(&self, query: &Query) -> Option<&List> {
        self.lists.get(query)
    }

    /// The names of every Fonso in any list held, by id: what a list of one
    /// Fonso can be left for.
    pub fn names(&self) -> BTreeMap<&str, &str> {
        self.lists.values().flat_map(List::names).collect()
    }

    /// Says which lists the windows show and what is known of each computer.
    /// A list that comes into sight is read again; one that leaves is asked
    /// for nothing more. Returns whether anything a page shows changed.
    pub fn demand(&mut self, queries: BTreeSet<Query>, computers: &BTreeMap<At, Standing>) -> bool {
        let mut changed = false;
        for query in self.in_sight.difference(&queries) {
            if let Some(list) = self.lists.get_mut(query) {
                // What is on its way is dropped when it lands.
                list.reading.clear();
            }
            self.left.push(query.clone());
        }
        self.left.retain(|query| !queries.contains(query));
        while self.left.len() > UNSEEN {
            let query = self.left.remove(0);
            self.lists.remove(&query);
        }
        for query in &queries {
            let fresh = !self.in_sight.contains(query);
            let list = self.lists.entry(query.clone()).or_insert_with(|| {
                changed = true;
                List::default()
            });
            let before = list.computers.len();
            list.computers.retain(|at, _| computers.contains_key(at));
            list.reading.retain(|at, _| computers.contains_key(at));
            changed |= list.computers.len() != before;
            for (at, &standing) in computers {
                let held = list.computers.entry(at.clone()).or_insert_with(|| {
                    changed = true;
                    Held::default()
                });
                let was = std::mem::replace(&mut held.standing, standing);
                if was != standing {
                    // A link that only got another number looks the same.
                    let looks = std::mem::discriminant(&was) != std::mem::discriminant(&standing);
                    changed |= held.failed.take().is_some() || looks;
                    if standing == Standing::Absent {
                        // Left out of the list, and never asked.
                        *held = Held {
                            standing,
                            ..Held::default()
                        };
                    }
                    list.reading.remove(at);
                }
                if fresh || was != standing {
                    list.owe(at);
                }
            }
        }
        self.in_sight = queries;
        changed
    }

    /// Something was answered or removed on the computer `at`, so its newest
    /// page may have changed in every list in sight.
    pub fn refresh(&mut self, at: &At) {
        for query in &self.in_sight {
            if let Some(list) = self.lists.get_mut(query)
                && list.computers.contains_key(at)
            {
                list.owe(at);
                if let Some(reading) = list.reading.get_mut(at) {
                    reading.after = None;
                }
            }
        }
    }

    /// The person asked to try the list again: every computer that failed.
    /// Returns whether any had.
    pub fn retry(&mut self, query: &Query) -> bool {
        let Some(list) = self.lists.get_mut(query) else {
            return false;
        };
        let failed: Vec<At> = list
            .computers
            .iter_mut()
            .filter_map(|(at, held)| held.failed.take().map(|_| at.clone()))
            .collect();
        for at in &failed {
            list.reading.insert(
                at.clone(),
                Reading {
                    owed: true,
                    ..Reading::default()
                },
            );
        }
        !failed.is_empty()
    }

    /// The reads due at `now`: one at a time for each computer of each list
    /// in sight, its newest page first. `older` names the lists whose end is
    /// near, and each gets the next page of the computer that holds it back.
    pub fn starts(&mut self, older: &BTreeSet<Query>, now: Instant) -> Vec<Start> {
        let mut starts = Vec::new();
        for query in &self.in_sight {
            let Some(list) = self.lists.get_mut(query) else {
                continue;
            };
            let mut due = Vec::new();
            for (at, reading) in &list.reading {
                if reading.owed
                    && reading.out.is_none()
                    && reading.after.is_none_or(|after| after <= now)
                    && matches!(list.computers[at].standing, Standing::Offered(_))
                {
                    due.push((at.clone(), None));
                }
            }
            let limit = list.limit().map(|(_, at)| at.clone());
            if let Some(at) = limit
                && !due.iter().any(|(due, _)| *due == at)
                // A list with nothing to show has no end to come near.
                && (older.contains(query) || list.count() == 0)
                && matches!(list.computers[&at].standing, Standing::Offered(_))
                && !list.computers[&at].full()
                && list.reading.get(&at).is_none_or(|r| r.out.is_none())
            {
                due.push((at.clone(), list.computers[&at].next.clone()));
            }
            for (at, before) in due {
                self.tickets += 1;
                let reading = list.reading.entry(at.clone()).or_default();
                if before.is_none() {
                    reading.owed = false;
                }
                reading.out = Some(Out {
                    ticket: self.tickets,
                    before: before.clone(),
                });
                starts.push(Start {
                    query: query.clone(),
                    at,
                    ticket: self.tickets,
                    before,
                });
            }
        }
        starts
    }

    /// How long until a read that failed may go again.
    pub fn next_retry(&self, now: Instant) -> Option<Duration> {
        let waiting = self.in_sight.iter().filter_map(|q| self.lists.get(q));
        waiting
            .flat_map(|list| list.reading.values())
            .filter(|reading| reading.owed && reading.out.is_none())
            .filter_map(|reading| reading.after?.checked_duration_since(now))
            .filter(|wait| !wait.is_zero())
            .min()
    }

    /// Takes what the read `start` came to. One no longer waited for is
    /// dropped: its list left sight, or its computer's link was replaced.
    /// Returns whether anything a page shows changed.
    pub fn landed(&mut self, start: &Start, read: Result<Page, Failure>, now: Instant) -> bool {
        let Some(list) = self.lists.get_mut(&start.query) else {
            return false;
        };
        let (Some(held), Some(reading)) = (
            list.computers.get_mut(&start.at),
            list.reading.get_mut(&start.at),
        ) else {
            return false;
        };
        if reading
            .out
            .take_if(|out| out.ticket == start.ticket)
            .is_none()
        {
            return false;
        }
        let before = held.clone();
        match read {
            Ok(page) => {
                reading.failures = 0;
                reading.after = None;
                if start.before.is_some() {
                    held.older(page);
                } else {
                    held.newest(page);
                }
            }
            Err(failure) => {
                reading.failures += 1;
                reading.after = Some(now + retry_wait(reading.failures));
                reading.owed = true;
                held.failed = Some(failure);
            }
        }
        // The line under the list goes with a read of older answers.
        start.before.is_some() || *held != before
    }
}

#[cfg(test)]
mod tests;
