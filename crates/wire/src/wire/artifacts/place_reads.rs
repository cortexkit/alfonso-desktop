//! Which of the Artifacts place's lists one computer reads now, and what
//! keeps them current.
//!
//! The place's lists in sight in every window are one demand on each
//! computer ([`Artifacts::place_demand`]), so a list that two windows show
//! is read once. At most [`MAX_READS`] of them are read at once from one
//! computer, first pages and next pages alike. The others wait in the
//! demand itself, never as tasks started ahead, and begin as earlier reads
//! answer. Each read has a number ([`Start::ticket`]) and keeps its turn
//! until its answer lands. A list that leaves sight lets its read go: the
//! answer, which may still come or already wait in the list's arrival queue,
//! is dropped when it lands ([`PlaceAnswers`]), even when the list has come
//! back into sight and been asked again since.
//!
//! [`place_watch`] says what keeps the lists current. While one list is in
//! sight it is that list's own pair of watches, whose snapshots are its first
//! page, as it always was. While several are, it is one pair of watches of
//! the unrestricted list, whose notices only make the lists in sight due
//! again ([`Changes`]), so one computer never holds more than one pair for
//! the place. That unrestricted first page may miss a change further down
//! a narrower list, so a list without its own live watch is also read again
//! every [`super::REREAD`] while it shows, as [`Artifacts::read_request`]
//! says.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use super::{Artifacts, Fetch, Op, Page, list_index};
use crate::wire::SnapshotEvent;

#[cfg(test)]
mod tests;

/// How many of the place's lists one computer reads at once.
pub const MAX_READS: usize = 4;

/// One computer's demand for the place's lists.
#[derive(Default)]
pub(super) struct PlaceReads {
    /// The keys of the lists some window shows.
    keys: BTreeSet<String>,
    /// The reads under way, by the key of the list each reads.
    flights: BTreeMap<String, Flight>,
    /// The lists whose next page the person asked for, not yet read.
    more: BTreeSet<String>,
    /// The number the last read began took.
    last: u64,
}

/// One read under way.
struct Flight {
    ticket: u64,
    /// It reads the list from its first page, not the page after.
    fresh: bool,
}

impl PlaceReads {
    /// Lets every read go. The numbers go on, so no answer of an old read is
    /// taken for a new one's.
    pub(super) fn relink(&mut self) {
        *self = Self {
            last: self.last,
            ..Self::default()
        };
    }

    /// The number of the next read this computer begins, a place read or
    /// one a hint asks for.
    pub(super) fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }
}

/// One read to start now: of the list `key`, as `fetch` asks. Its answer is
/// taken only while `ticket` is still the list's read when it lands
/// ([`PlaceAnswers`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub key: String,
    pub ticket: u64,
    pub fetch: Fetch,
}

/// Sends the answers of the place's reads of one list into the list's
/// arrival queue, each with its read's number, behind the watch notices
/// that came before it. The answer is taken only if its read is still the
/// list's when the queue reaches it, and only then does the read give up
/// its turn: a list that leaves sight and comes back meanwhile begins a
/// new read, which the old answer neither ends nor stands in for. The reads
/// a watch's hints ask for send their answers the same way.
#[derive(Clone)]
pub struct PlaceAnswers {
    queue: tokio::sync::mpsc::UnboundedSender<SnapshotEvent<Page>>,
    /// The numbers of the answers in the queue, in the order they were
    /// sent. Each is sent with its answer while this is held, so the two
    /// stay in one order.
    tickets: Arc<Mutex<VecDeque<u64>>>,
}

impl PlaceAnswers {
    /// Sends what read `ticket` answered. False when the queue is gone, as
    /// it is once the window closes.
    pub fn send(&self, ticket: u64, result: Result<Page, String>) -> bool {
        let result = result.map(|page| (page, Vec::new()));
        self.send_numbered(ticket, SnapshotEvent::Read(result))
    }

    /// Sends what the read the hint of watch `op` asked for, `ask`,
    /// answered.
    pub fn send_hint(
        &self,
        op: Op,
        ask: HintAsk,
        result: Result<(Page, Vec<String>), String>,
    ) -> bool {
        self.send_numbered(ask.ticket, SnapshotEvent::HintRead(op, ask.digest, result))
    }

    fn send_numbered(&self, ticket: u64, event: SnapshotEvent<Page>) -> bool {
        let mut tickets = self.tickets.lock().expect("place answers");
        let sent = self.queue.send(event).is_ok();
        if sent {
            tickets.push_back(ticket);
        }
        sent
    }
}

/// A read a watch's hint asks for: of the hint's digest, numbered as the
/// place's reads are, so that its answer is told apart from an earlier read
/// of the same digest, as one made before the list last left sight.
pub struct HintAsk {
    digest: String,
    ticket: u64,
}

impl HintAsk {
    /// The digest of the hint this read answers.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The number of this read, passed back to [`WatchHints::landed`].
    pub fn ticket(&self) -> u64 {
        self.ticket
    }
}

/// The read one watch has asked for with a hint, and the newest hint since:
/// no more than one of each, however many hints come.
#[derive(Default)]
pub struct WatchHints {
    /// The read under way: its number and the digest of its hint.
    reading: Option<(u64, String)>,
    /// The digest of the newest hint that came while that read was under
    /// way, when it differs from the one being read. Once the read lands,
    /// the list is read once more unless it then holds this digest.
    newer: Option<String>,
}

impl WatchHints {
    /// A hint of `digest` came, `held` when the list holds that digest. A
    /// read of it is asked for, numbered by `number`, unless the list holds
    /// it or a read is under way; then the hint is kept as the newest.
    pub fn hint(
        &mut self,
        digest: &str,
        held: bool,
        number: impl FnOnce() -> u64,
    ) -> Option<HintAsk> {
        if let Some((_, reading)) = &self.reading {
            self.newer = (reading != digest).then(|| digest.to_owned());
            return None;
        }
        if held {
            return None;
        }
        let ticket = number();
        self.reading = Some((ticket, digest.to_owned()));
        Some(HintAsk {
            digest: digest.to_owned(),
            ticket,
        })
    }

    /// A hint read's answer for `digest` landed, sent with `ticket` when
    /// [`PlaceAnswers`] sent it. Taken only when it answers the read under
    /// way: then the newest hint since, if any, is returned, and None when
    /// the answer is dropped.
    pub fn landed(&mut self, ticket: Option<u64>, digest: &str) -> Option<Option<String>> {
        let (number, reading) = self.reading.as_ref()?;
        let current = match ticket {
            Some(ticket) => *number == ticket,
            None => reading == digest,
        };
        if !current {
            return None;
        }
        self.reading = None;
        Some(self.newer.take())
    }

    /// A full snapshot of the watch's list landed: it is newer than every
    /// hint before it, so the read under way is let go and nothing is left
    /// to catch up on.
    pub fn superseded(&mut self) {
        self.reading = None;
        self.newer = None;
    }
}

impl Artifacts {
    /// Makes `keys` the place's lists in sight on this computer. Each read
    /// of a list no longer in sight is let go: its answer will be dropped,
    /// a request for the list's next page is forgotten, and the list is due
    /// at once should it come back. So are the reads its watches' hints
    /// asked for. Returns the numbers of the reads let go, so that what runs
    /// them can be stopped.
    pub fn place_demand(&mut self, keys: &HashSet<String>) -> Vec<u64> {
        let place = &mut self.place;
        if place.keys.len() == keys.len() && keys.iter().all(|key| place.keys.contains(key)) {
            return Vec::new();
        }
        let left: Vec<String> = place
            .keys
            .iter()
            .filter(|key| !keys.contains(*key))
            .cloned()
            .collect();
        for key in left {
            if let Some(listing) = self.by_agent.get_mut(&key) {
                listing.hints = Default::default();
            }
        }
        let place = &mut self.place;
        place.keys = keys.iter().cloned().collect();
        place.more.retain(|key| keys.contains(key));
        let mut gone = Vec::new();
        place.flights.retain(|key, flight| {
            let kept = keys.contains(key);
            if !kept {
                gone.push((key.clone(), flight.ticket, flight.fresh));
            }
            kept
        });
        for (key, _, fresh) in &gone {
            if let Some(listing) = self.by_agent.get_mut(key) {
                listing.reading = false;
                // A first page let go was never read: the list is due again.
                if *fresh {
                    listing.asked = None;
                }
            }
        }
        gone.into_iter().map(|(_, ticket, _)| ticket).collect()
    }

    /// Asks for the next page of each list in `keys` that is in sight. It is
    /// read once a read can begin and none of that list is under way, and
    /// forgotten when the list turns out to end or leaves sight. Asking
    /// while the list's next page is being read asks for nothing more.
    pub fn place_more<'k>(&mut self, keys: impl IntoIterator<Item = &'k String>) {
        for key in keys {
            let paging = self
                .place
                .flights
                .get(key)
                .is_some_and(|flight| !flight.fresh);
            if self.place.keys.contains(key) && !paging && !self.place.more.contains(key) {
                self.place.more.insert(key.clone());
            }
        }
    }

    /// Whether this computer still owes the next page of this list, even
    /// if it has no turn to start that read yet.
    pub fn place_more_pending(&self, key: &str) -> bool {
        self.place.more.contains(key)
            || self
                .place
                .flights
                .get(key)
                .is_some_and(|flight| !flight.fresh)
    }

    /// The reads to begin now, each recorded as begun: while fewer than
    /// [`MAX_READS`] are under way, the next pages asked for, then the lists
    /// in sight not read yet, then those due again ([`Self::read_request`]),
    /// each in the order of their keys. A list already being read waits for
    /// that read to answer.
    pub fn place_starts(&mut self) -> Vec<Start> {
        let mut starts = Vec::new();
        let asked: Vec<String> = self.place.more.iter().cloned().collect();
        for key in asked {
            if self.place.flights.len() >= MAX_READS {
                return starts;
            }
            if self.place.flights.contains_key(&key)
                || self
                    .by_agent
                    .get(&key)
                    .is_some_and(|listing| listing.reading)
            {
                continue;
            }
            self.place.more.remove(&key);
            if let Some(fetch) = self.more_request(&key) {
                starts.push(self.place_begin(key, fetch));
            }
        }
        let room = MAX_READS.saturating_sub(self.place.flights.len());
        let mut due: Vec<(bool, &String, Fetch)> = self
            .place
            .keys
            .iter()
            .filter(|key| !self.place.flights.contains_key(*key))
            .filter_map(|key| {
                let read = self.by_agent.get(key).is_some_and(|listing| listing.read);
                Some((read, key, self.read_request(key)?))
            })
            .collect();
        // A list never read shows only that it is being read, so it goes
        // before one read again.
        due.sort_by_key(|(read, key, _)| (*read, *key));
        let due: Vec<(String, Fetch)> = due
            .into_iter()
            .take(room)
            .map(|(_, key, fetch)| (key.clone(), fetch))
            .collect();
        for (key, fetch) in due {
            starts.push(self.place_begin(key, fetch));
        }
        starts
    }

    /// Begins a read of the list `key` in sight as `fetch` asks, outside the
    /// turns [`Self::place_starts`] gives, as a watch of that list asks for
    /// its loaded pages again. None while a read of it, or [`MAX_READS`]
    /// reads, are under way.
    pub fn place_start(&mut self, key: &str, fetch: Fetch) -> Option<Start> {
        let place = &self.place;
        if !place.keys.contains(key)
            || place.flights.contains_key(key)
            || place.flights.len() >= MAX_READS
        {
            return None;
        }
        Some(self.place_begin(key.to_owned(), fetch))
    }

    fn place_begin(&mut self, key: String, fetch: Fetch) -> Start {
        let ticket = self.place.number();
        self.begin(&key, &fetch);
        self.place.flights.insert(
            key.clone(),
            Flight {
                ticket,
                fresh: matches!(fetch, Fetch::Fresh(_)),
            },
        );
        Start { key, ticket, fetch }
    }

    /// Ends the turn of read `ticket` of the list `key` and says whether its
    /// answer is still wanted. It is not once the list has left sight since
    /// the read began, even if the list came back and was asked again.
    pub fn place_finish(&mut self, key: &str, ticket: u64) -> bool {
        let current = self
            .place
            .flights
            .get(key)
            .is_some_and(|flight| flight.ticket == ticket);
        if current {
            self.place.flights.remove(key);
        }
        current
    }

    /// How many of the place's reads are under way on this computer.
    pub fn place_reads(&self) -> usize {
        self.place.flights.len()
    }

    /// What sends the answers of reads of the place's list `key` into its
    /// arrival queue, once the queue is made.
    pub fn place_answers(&self, key: &str) -> Option<PlaceAnswers> {
        let listing = self.by_agent.get(key)?;
        let watch = &listing.watches[0];
        (!watch.needs_receiver()).then(|| PlaceAnswers {
            queue: watch.sender(),
            tickets: listing.answers.clone(),
        })
    }

    /// The arrival queue of the list `key` has reached a read's answer, or a
    /// hint read's: the number it was sent with, when [`PlaceAnswers`] sent
    /// it. One sent another way carries none.
    pub(super) fn landed_ticket(&mut self, key: &str) -> Option<u64> {
        self.by_agent
            .get(key)
            .and_then(|listing| listing.answers.lock().expect("place answers").pop_front())
    }

    /// Whether a read of the list `key` is under way, so that a test that
    /// answers a read itself can end its turn.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reading(&self, key: &str) -> bool {
        self.by_agent
            .get(key)
            .is_some_and(|listing| listing.reading)
    }

    /// Makes each of the lists `keys` due for a fresh read at once, as when
    /// a watch that stands for them says something may have changed. A read
    /// of one already under way lands first; the list is then read again,
    /// once however many notices came meanwhile.
    pub fn read_again_of<'k>(&mut self, keys: impl IntoIterator<Item = &'k String>) {
        for key in keys {
            if let Some(listing) = self.by_agent.get_mut(key) {
                listing.asked = None;
            }
        }
    }
}

/// What keeps the place's lists in sight on one computer current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceWatch {
    /// The one list in sight, by its key: that list's own pair of watches,
    /// whose snapshots are its first page.
    List(String),
    /// Several lists in sight: one pair of watches of the unrestricted
    /// list, whose changes make each of them due again ([`Changes`]). Its
    /// snapshots are never taken for any of their rows, nor do they make
    /// any of them count as watched.
    Changes,
}

/// What keeps the place lists `keys` in sight on one computer current;
/// nothing while none is.
pub fn place_watch(keys: &HashSet<String>) -> Option<PlaceWatch> {
    let mut each = keys.iter();
    let first = each.next()?;
    Some(match each.next() {
        None => PlaceWatch::List(first.clone()),
        Some(_) => PlaceWatch::Changes,
    })
}

/// What the unrestricted list's pair of watches last showed, while it
/// stands for several lists in sight ([`PlaceWatch::Changes`]).
#[derive(Default)]
pub struct Changes {
    /// The digest each of the two watches last showed: artifacts, reviews.
    digests: [Option<String>; 2],
}

impl Changes {
    /// Whether `event`, from one of the pair, says that the lists in sight
    /// may have changed: a snapshot or a hint whose digest differs from the
    /// last that watch showed. The first each shows says nothing, as the
    /// lists were read when they came into sight; one shown after the watch
    /// was down and opened again says whether anything changed meanwhile.
    pub fn changed(&mut self, event: &SnapshotEvent<Page>) -> bool {
        let (op, digest) = match event {
            SnapshotEvent::Versioned(op, _, _, digest) | SnapshotEvent::Hint(op, digest) => {
                (*op, digest)
            }
            _ => return false,
        };
        let held = &mut self.digests[list_index(op)];
        let changed = held.as_ref().is_some_and(|held| held != digest);
        if held.as_ref() != Some(digest) {
            *held = Some(digest.clone());
        }
        changed
    }
}
