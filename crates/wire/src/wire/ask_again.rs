//! When a read that failed is asked again: one rule for every read that
//! something goes on wanting after a refusal. Without it, a poll that finds
//! the read still wanted asks again at once, and a service that refuses fast
//! gets requests as quickly as the app can send them.
//!
//! The pause after a failure grows as [`super::retry_wait`] says. An answer
//! ends it, and so does a new link to the service, or a press on Try again:
//! after either, the read goes at once and its next pause is the first again.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

use super::{RETRY_AFTER, RETRY_MAX};

/// A clock that only moves forward, read by the caller: the same one at every
/// call, so not a window's own where several windows ask.
pub trait Moment: Copy + PartialOrd {
    fn after(self, wait: Duration) -> Self;
}

impl Moment for Instant {
    fn after(self, wait: Duration) -> Self {
        self + wait
    }
}

/// Seconds, as a clock of the app's own counts them.
impl Moment for f64 {
    fn after(self, wait: Duration) -> Self {
        self + wait.as_secs_f64()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum When<T> {
    AtOnce,
    At(T),
    /// It was asked again and hasn't answered.
    OnItsWay,
}

#[derive(Debug)]
struct Owed<T> {
    /// How many times in a row it failed; none since a new link or a press.
    failures: u32,
    when: When<T>,
}

/// The reads whose last try failed, by what was asked for.
#[derive(Debug)]
pub struct AskAgain<K, T> {
    owed: HashMap<K, Owed<T>>,
    first: Duration,
    /// The longest pause.
    most: Duration,
}

impl<K, T> Default for AskAgain<K, T> {
    fn default() -> Self {
        Self::pausing_at_most(RETRY_MAX)
    }
}

impl<K, T> AskAgain<K, T> {
    /// The same rule with a shorter longest pause, for a read that costs the
    /// service little and leaves a gap where the person looks.
    pub fn pausing_at_most(most: Duration) -> Self {
        Self::pausing(RETRY_AFTER, most.min(RETRY_MAX))
    }

    /// Doubles the starting pause until it reaches the given limit.
    pub fn pausing(first: Duration, most: Duration) -> Self {
        Self {
            owed: HashMap::new(),
            first,
            most,
        }
    }
}

impl<K: Eq + Hash, T: Moment> AskAgain<K, T> {
    /// The read of `key` failed at `now`.
    pub fn failed(&mut self, key: K, now: T) {
        let owed = self.owed.entry(key).or_insert(Owed {
            failures: 0,
            when: When::AtOnce,
        });
        owed.failures = owed.failures.saturating_add(1);
        let doublings = owed.failures.saturating_sub(1);
        let wait = 1u32
            .checked_shl(doublings)
            .and_then(|factor| self.first.checked_mul(factor))
            .unwrap_or(self.most)
            .min(self.most);
        owed.when = When::At(now.after(wait));
    }

    /// The read of `key` answered, or is wanted no more.
    pub fn answered<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.owed.remove(key);
    }

    /// Whether `key` may be read at `now`: it never failed, or its pause is
    /// over and no read of it is on its way.
    pub fn may_ask<Q>(&self, key: &Q, now: T) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.owed.get(key).is_none_or(|owed| owed.may_go(now))
    }

    /// Whether the read of `key` failed and goes again at `now`. Unlike
    /// [`Self::may_ask`], not for one that never failed.
    pub fn is_due<Q>(&self, key: &Q, now: T) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.owed.get(key).is_some_and(|owed| owed.may_go(now))
    }

    /// Notes that `key`, whose last read failed, is being read again. Any other
    /// read on its way is for the caller to know: nothing is kept of it here,
    /// so none can be left waiting for an answer that never comes.
    pub fn begin<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if let Some(owed) = self.owed.get_mut(key) {
            owed.when = When::OnItsWay;
        }
    }

    /// Whether the last try of `key` failed, for a line that says so. Not
    /// while the read a new link or a press asked for is on its way.
    pub fn has_failed<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.owed.get(key).is_some_and(|owed| owed.failures > 0)
    }

    /// The person pressed Try again on `key`.
    pub fn at_once<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if let Some(owed) = self.owed.get_mut(key) {
            owed.start_over();
        }
    }

    /// The link the failed reads went over is another one now.
    pub fn all_at_once(&mut self) {
        self.owed.values_mut().for_each(Owed::start_over);
    }

    /// When `key`'s pause ends, for the caller's wake; none when it isn't
    /// pausing.
    pub fn pause_ends<Q>(&self, key: &Q) -> Option<T>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.owed.get(key)?.pause_ends()
    }

    /// When the first pause of all ends.
    pub fn next(&self) -> Option<T> {
        self.owed
            .values()
            .filter_map(Owed::pause_ends)
            .reduce(|a, b| if b < a { b } else { a })
    }

    /// Forgets every read `wanted` no longer names.
    pub fn retain(&mut self, wanted: impl Fn(&K) -> bool) {
        self.owed.retain(|key, _| wanted(key));
    }

    /// Forgets all: whatever is wanted next is asked afresh.
    pub fn clear(&mut self) {
        self.owed.clear();
    }
}

impl<T: Moment> Owed<T> {
    fn may_go(&self, now: T) -> bool {
        match self.when {
            When::AtOnce => true,
            When::At(at) => at <= now,
            When::OnItsWay => false,
        }
    }

    fn pause_ends(&self) -> Option<T> {
        match self.when {
            When::At(at) => Some(at),
            When::AtOnce | When::OnItsWay => None,
        }
    }

    fn start_over(&mut self) {
        self.failures = 0;
        if let When::At(_) = self.when {
            self.when = When::AtOnce;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often `key` goes when a poll asks for it every tenth of a second
    /// for `seconds`, and every answer is a refusal that comes at once.
    fn asked(reads: &mut AskAgain<&'static str, f64>, from: f64, seconds: u32) -> usize {
        (0..seconds * 10)
            .map(|tenth| from + f64::from(tenth) / 10.)
            .filter(|&now| {
                let goes = reads.may_ask("list", now);
                if goes {
                    let again = reads.has_failed("list");
                    reads.begin("list");
                    assert!(
                        !again || !reads.may_ask("list", now),
                        "a second one beside it"
                    );
                    reads.failed("list", now);
                }
                goes
            })
            .count()
    }

    #[test]
    fn a_refused_read_waits_longer_each_time() {
        let mut reads = AskAgain::default();
        // At 0, 30, 90, 210, 450, 930 and 1530 seconds, then every ten minutes.
        assert_eq!(asked(&mut reads, 0., 1_600), 7);
        assert_eq!(reads.pause_ends("list"), Some(2_130.));
        assert!(reads.has_failed("list"));
    }

    #[test]
    fn a_shorter_longest_pause_ends_the_growing_sooner() {
        let mut reads = AskAgain::pausing_at_most(Duration::from_secs(300));
        // At 0, 30, 90, 210 and 450 seconds, then every five minutes.
        assert_eq!(asked(&mut reads, 0., 1_000), 6);
        assert_eq!(reads.pause_ends("list"), Some(1_050.));
    }

    #[test]
    fn an_answer_a_press_and_a_new_link_each_start_over() {
        let mut reads: AskAgain<_, f64> = AskAgain::default();
        let fail = |reads: &mut AskAgain<_, f64>| {
            for now in [0., 100.] {
                reads.failed("list", now);
                reads.failed("other", now);
            }
        };
        fail(&mut reads);
        assert_eq!(reads.next(), Some(160.));

        reads.at_once("list");
        assert!(reads.may_ask("list", 100.));
        assert!(!reads.has_failed("list"), "the line stays after the press");
        assert!(!reads.may_ask("other", 100.), "a press is for one read");
        assert!(reads.is_due("list", 100.) && !reads.is_due("other", 100.));
        reads.begin("list");
        assert!(!reads.is_due("list", 100.), "it went twice");
        reads.failed("list", 100.);
        assert_eq!(reads.pause_ends("list"), Some(130.));

        reads.all_at_once();
        assert!(reads.is_due("list", 100.) && reads.is_due("other", 100.));

        reads.answered("list");
        assert!(reads.may_ask("list", 100.) && !reads.has_failed("list"));
        assert!(
            !reads.is_due("list", 1e9),
            "an answered read is owed nothing"
        );
    }

    #[test]
    fn a_read_on_its_way_is_left_alone_by_a_press_and_a_new_link() {
        let mut reads: AskAgain<_, f64> = AskAgain::default();
        reads.failed("list", 0.);
        reads.begin("list");
        reads.at_once("list");
        reads.all_at_once();
        assert!(!reads.may_ask("list", 1e9));
        assert_eq!(reads.next(), None);
    }
}
