//! Which computer is asked for its speeds when, and what each answered.
//!
//! Every computer is asked on its own: one call at a time, again after the
//! time its asker wants between two answers, later once a call failed, and
//! never again over one connection once it said that it doesn't know the
//! read. An answer to a call made over a connection since replaced is
//! dropped.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::panes::ask_dialog::approval::ANOTHER_COMPUTER;
use crate::wire::usage_speed::{Failure, Reply};

/// How long after one question the next is asked while the pane is in sight.
pub const EVERY: Duration = Duration::from_secs(5);
/// How long a computer whose read failed is left alone.
pub const RETRY: Duration = Duration::from_secs(30);

/// A computer, in the order they are named: this one first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Here,
    /// A paired computer, by its fingerprint.
    Paired(String),
}

/// A computer's connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Being made for the first time: it may still answer.
    Opening,
    Down,
    /// The number of the connection, which no later one has.
    Up(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub place: Place,
    pub name: Option<String>,
    pub link: Link,
}

impl Computer {
    /// The computer's name inside a sentence.
    pub fn name_inside(&self) -> String {
        self.name.clone().unwrap_or_else(|| match self.place {
            Place::Here => "this computer".into(),
            Place::Paired(_) => ANOTHER_COMPUTER.into(),
        })
    }

    /// The computer's name where nothing stands before it.
    pub fn name_first(&self) -> String {
        let name = self.name_inside();
        if self.name.is_some() {
            return name;
        }
        let mut letters = name.chars();
        letters
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(letters)
            .collect()
    }
}

/// Where a computer stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Asked for the first time over this connection, or about to be.
    Waiting,
    /// There is no connection to it.
    Away,
    Failed(Failure),
    Read(Reply),
}

struct Held {
    computer: Computer,
    answer: Answer,
    /// The call that is out.
    out: Option<u64>,
    /// When the wait for the next call began: as the last one left, or as
    /// it failed.
    since: Option<Instant>,
    /// The failure last written to the log.
    logged: Option<String>,
    /// The last reply and when it came. It outlives a failed read and a lost
    /// connection, for the speeds beside the chats' models.
    last: Option<(Reply, Instant)>,
}

impl Held {
    fn due(&self, every: Duration) -> Option<Instant> {
        let since = self.since?;
        Some(match self.answer {
            Answer::Failed(_) => since + every.max(RETRY),
            _ => since + every,
        })
    }

    fn askable(&self) -> bool {
        matches!(self.computer.link, Link::Up(_))
            && self.out.is_none()
            && !matches!(&self.answer, Answer::Failed(failure) if failure.not_offered)
    }
}

/// A call to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub place: Place,
    /// Handed back with the answer.
    pub ticket: u64,
}

#[derive(Default)]
pub struct Reads {
    held: BTreeMap<Place, Held>,
    tickets: u64,
}

impl Reads {
    /// Takes the computers there are now and how each is connected. Says
    /// whether anything the pane shows may have changed.
    pub fn follow(&mut self, computers: Vec<Computer>) -> bool {
        let before = self.held.len();
        self.held
            .retain(|place, _| computers.iter().any(|computer| computer.place == *place));
        let mut changed = self.held.len() != before;
        for computer in computers {
            let fresh = |computer: Computer, logged, last| Held {
                answer: match computer.link {
                    Link::Down => Answer::Away,
                    Link::Opening | Link::Up(_) => Answer::Waiting,
                },
                computer,
                out: None,
                since: None,
                logged,
                last,
            };
            match self.held.get_mut(&computer.place) {
                Some(held) if held.computer == computer => continue,
                Some(held) if held.computer.link == computer.link => held.computer = computer,
                // Nothing said over the connection before counts now.
                Some(held) => {
                    *held = fresh(computer, held.logged.take(), held.last.take());
                }
                None => {
                    self.held
                        .insert(computer.place.clone(), fresh(computer, None, None));
                }
            }
            changed = true;
        }
        changed
    }

    /// The calls to make at `now`. `every` is how long after one question a
    /// computer is asked the next, and none for one nobody needs.
    pub fn begin(&mut self, now: Instant, every: impl Fn(&Place) -> Option<Duration>) -> Vec<Ask> {
        let mut asks = Vec::new();
        for (place, held) in &mut self.held {
            let Some(every) = every(place) else { continue };
            if !held.askable() || held.due(every).is_some_and(|due| due > now) {
                continue;
            }
            self.tickets += 1;
            held.out = Some(self.tickets);
            held.since = Some(now);
            asks.push(Ask {
                place: place.clone(),
                ticket: self.tickets,
            });
        }
        asks
    }

    /// How long until the next call is due, if one is.
    pub fn wait(
        &self,
        now: Instant,
        every: impl Fn(&Place) -> Option<Duration>,
    ) -> Option<Duration> {
        self.held
            .iter()
            .filter(|(_, held)| held.askable())
            .filter_map(|(place, held)| held.due(every(place)?))
            .map(|due| due.saturating_duration_since(now))
            .min()
    }

    /// Whether the call `ticket` to `place` is still waited for.
    pub fn is_out(&self, place: &Place, ticket: u64) -> bool {
        self.held
            .get(place)
            .is_some_and(|held| held.out == Some(ticket))
    }

    /// Takes the answer to `ask`. Says whether it was still waited for.
    pub fn finish(&mut self, ask: &Ask, answer: Result<Reply, Failure>, now: Instant) -> bool {
        if !self.is_out(&ask.place, ask.ticket) {
            return false;
        }
        let held = self.held.get_mut(&ask.place).expect("a call is out");
        held.out = None;
        held.answer = match answer {
            Ok(reply) => {
                held.logged = None;
                held.last = Some((reply.clone(), now));
                Answer::Read(reply)
            }
            Err(failure) => {
                held.since = Some(now);
                if held.logged.as_ref() != Some(&failure.cause) {
                    crate::log_line!(
                        "speeds of {}: {}",
                        held.computer.name_inside(),
                        failure.cause
                    );
                    held.logged = Some(failure.cause.clone());
                    #[cfg(test)]
                    LOGGED.set(LOGGED.get() + 1);
                }
                Answer::Failed(failure)
            }
        };
        true
    }

    /// The last reply of each computer that came less than `kept` before
    /// `now`, whatever became of the reads after it.
    pub fn last(&self, now: Instant, kept: Duration) -> impl Iterator<Item = (&Place, &Reply)> {
        self.held.iter().filter_map(move |(place, held)| {
            let (reply, at) = held.last.as_ref()?;
            (now < *at + kept).then_some((place, reply))
        })
    }

    /// How long until the next of those replies is too old.
    pub fn last_ends(&self, now: Instant, kept: Duration) -> Option<Duration> {
        self.held
            .values()
            .filter_map(|held| (held.last.as_ref()?.1 + kept).checked_duration_since(now))
            .filter(|left| !left.is_zero())
            .min()
    }

    pub(super) fn computers(&self) -> impl Iterator<Item = (&Computer, &Answer)> {
        self.held
            .values()
            .map(|held| (&held.computer, &held.answer))
    }

    /// Whether some computer may still give its first answer.
    pub(super) fn waiting(&self) -> bool {
        self.held.is_empty()
            || self
                .held
                .values()
                .any(|held| matches!(held.answer, Answer::Waiting))
    }

    /// Why this computer gave nothing, in words for the person.
    pub(super) fn failed_here(&self) -> Option<String> {
        match &self.held.get(&Place::Here)?.answer {
            Answer::Failed(failure) => failure.words.clone(),
            _ => None,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many failures this test's thread wrote to the log.
    pub(super) static LOGGED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
