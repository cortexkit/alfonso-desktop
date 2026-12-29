//! A place can ask for its opening read before anyone visits it. Its own
//! source still sends and applies the read; only the real visit wants watches.

use std::time::{Duration, Instant};

use alfonso_core::wire::retry_wait;

use crate::{shown::Shown, state::App};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Artifacts,
    Automations,
    Catalog,
    Backup,
    Projects,
    Memories,
    Permissions,
    Vault,
}

const PLACES: [Place; 8] = [
    Place::Artifacts,
    Place::Automations,
    Place::Catalog,
    Place::Backup,
    Place::Projects,
    Place::Memories,
    Place::Permissions,
    Place::Vault,
];
const START_AFTER: Duration = Duration::from_secs(2);
const RETRIES: u32 = 6;

#[derive(Default)]
struct Read {
    done: bool,
    failures: u32,
    after: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct FirstReads {
    reads: [Read; PLACES.len()],
    active: Option<(Place, bool)>,
    connection: Option<(u64, Instant)>,
    artifact_row: Option<String>,
    artifact_review: Option<String>,
}

impl FirstReads {
    fn advance(&mut self, epoch: Option<u64>, now: Instant) {
        if self.connection.map(|(epoch, _)| epoch) != epoch {
            self.connection = epoch.map(|epoch| (epoch, now + START_AFTER));
            // An unanswered request on the lost connection tells us nothing.
            self.active = None;
            self.artifact_review = None;
        }
        if self.active.is_none() && self.connection.is_some_and(|(_, at)| at <= now) {
            self.active = PLACES
                .into_iter()
                .find(|&place| self.due(place).is_some_and(|at| at <= now))
                .map(|place| (place, false));
        }
    }

    fn due(&self, place: Place) -> Option<Instant> {
        let (_, start) = self.connection?;
        let read = &self.reads[place as usize];
        (!read.done && read.failures <= RETRIES).then(|| read.after.unwrap_or(start).max(start))
    }

    pub(crate) fn delay(&self, now: Instant) -> Option<Duration> {
        if self.active.is_some() {
            return None;
        }
        PLACES
            .into_iter()
            .filter_map(|place| self.due(place))
            .min()
            .map(|at| at.saturating_duration_since(now))
    }

    pub(crate) fn wants(&self, place: Place) -> bool {
        self.active.is_some_and(|(active, _)| active == place)
    }

    pub(crate) fn needs_call(&self, place: Place) -> bool {
        self.active == Some((place, false))
    }

    pub(crate) fn asked(&mut self, place: Place) {
        if self.wants(place) {
            self.active = Some((place, true));
        }
    }

    pub(crate) fn may_open_artifact_review(&self) -> bool {
        self.connection.is_some()
            && (self.wants(Place::Artifacts)
                || (self.active.is_none() && self.reads[Place::Artifacts as usize].done))
    }

    pub(crate) fn artifact_row(&mut self, row: Option<&str>) {
        if self.artifact_row.as_deref() != row {
            self.artifact_row = row.map(str::to_owned);
            self.artifact_review = None;
        }
    }

    pub(crate) fn artifact_review(&mut self, id: &str) -> bool {
        if self.artifact_review.as_deref() == Some(id) {
            return false;
        }
        self.artifact_review = Some(id.to_owned());
        self.asked(Place::Artifacts);
        true
    }

    pub(crate) fn artifact_review_answered(&mut self, id: &str, good: bool) {
        if self.wants(Place::Artifacts) && self.artifact_review.as_deref() == Some(id) {
            if !good {
                self.artifact_review = None;
            }
            self.answered(Place::Artifacts, good);
        }
    }

    pub(crate) fn answered(&mut self, place: Place, good: bool) {
        self.answer_at(place, good, Instant::now());
    }

    fn answer_at(&mut self, place: Place, good: bool, now: Instant) {
        let read = &mut self.reads[place as usize];
        if good {
            read.done = true;
        } else if self.active == Some((place, true)) {
            read.failures += 1;
            read.after = Some(now + retry_wait(read.failures));
        } else {
            return;
        }
        if self.wants(place) {
            self.active = None;
        }
    }
}

pub(crate) fn poll(s: &mut App, now: Instant) {
    // The stand-in services of this crate's own tests list every call they
    // expect, and a slow computer reaches the first of these reads in any of
    // them. The tests of whole windows in `crates/program` cover them.
    let epoch = if !cfg!(test)
        && !s.run().looks_only()
        && !s.run().draws_pictures()
        && !s.run().is_setup()
        && s.data.recognised
        && s.data.link.is_connected()
    {
        Shown::peek(&s.live)
            .as_ref()
            .and_then(|live| live.consumer.get())
            .map(|consumer| consumer.current_epoch())
            .filter(|&epoch| {
                s.data
                    .sign_ins_transport_epoch
                    .is_none_or(|held| held == epoch)
            })
    } else {
        None
    };
    s.data.first_reads.advance(epoch, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_reads_wait_for_the_link_then_take_turns() {
        let mut reads = FirstReads::default();
        let start = Instant::now();
        reads.advance(None, start);
        assert_eq!(None, reads.delay(start));
        reads.advance(Some(1), start);
        assert_eq!(Some(START_AFTER), reads.delay(start));
        reads.advance(Some(1), start + START_AFTER);
        assert!(reads.needs_call(Place::Artifacts));
        reads.asked(Place::Artifacts);
        reads.advance(Some(1), start + START_AFTER * 2);
        assert!(reads.wants(Place::Artifacts));
        assert!(!reads.needs_call(Place::Automations));
        reads.answered(Place::Artifacts, true);
        reads.advance(Some(1), start + START_AFTER * 2);
        assert!(reads.needs_call(Place::Automations));
    }

    #[test]
    fn first_reads_retry_six_times_at_growing_intervals() {
        let mut reads = FirstReads::default();
        for place in PLACES.into_iter().skip(1) {
            reads.answered(place, true);
        }
        let start = Instant::now();
        reads.advance(Some(1), start);
        let mut now = start + START_AFTER;
        for count in 1..=RETRIES + 1 {
            reads.advance(Some(1), now);
            assert!(reads.needs_call(Place::Artifacts));
            reads.asked(Place::Artifacts);
            reads.answer_at(Place::Artifacts, false, now);
            if count <= RETRIES {
                assert_eq!(reads.delay(now), Some(retry_wait(count)));
                now += retry_wait(count);
            }
        }
        assert_eq!(reads.delay(now), None);
    }

    #[test]
    fn first_reads_artifacts_ask_for_only_one_opening_review_per_first_row() {
        use super::super::reader_reads::opening_review;

        let mut s = App::new();
        let key = crate::window_scenes::live_reader_readings(&mut s);
        let start = Instant::now();
        s.data.first_reads.advance(Some(1), start);
        s.data.first_reads.advance(Some(1), start + START_AFTER);
        let mut rows = s.data.artifacts.by_agent[&key].rows.clone();
        for id in ["rv_documents_newer", "rv_documents_diff"] {
            let row = rows.iter().position(|row| row.id == id).unwrap();
            s.data.artifacts.by_agent.get_mut(&key).unwrap().rows = vec![rows.remove(row)];
            let detail = s.data.reviews.by_id.remove(id).unwrap().detail.unwrap();
            assert_eq!(opening_review(&mut s.data).as_deref(), Some(id));
            assert_eq!(opening_review(&mut s.data), None);
            s.data.apply_review(id.to_owned(), Ok((detail, Vec::new())));
            assert_eq!(opening_review(&mut s.data), None);
        }
    }
}
