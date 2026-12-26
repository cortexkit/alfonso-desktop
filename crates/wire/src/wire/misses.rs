//! What a read that fails once, or a link that is gone for a moment, says
//! nothing about: often the next try answers. What stood in sight stays for a
//! while, and only then gives way to why there is nothing newer. The app
//! passes in the time, so that a test can pass its own.

use std::time::{Duration, Instant};

/// How long one failed read is waited out before its reason shows.
pub const ONE_MISS: Duration = Duration::from_secs(30);

/// How much is left of `whole`, counted from `since`, which is `now` the
/// first time it is asked. None once it is over.
pub fn left(since: &mut Option<Instant>, now: Instant, whole: Duration) -> Option<Duration> {
    let gone = now.saturating_duration_since(*since.get_or_insert(now));
    whole.checked_sub(gone).filter(|left| !left.is_zero())
}

/// How the reads of a list that is read again and again have gone lately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Misses {
    /// None answered yet, so there is nothing to keep in sight.
    #[default]
    Unanswered,
    Answered,
    /// The last one failed, the one before it answered. Holds when that was
    /// first looked at.
    Once(Option<Instant>),
    /// Two failed in a row, or one did and none has answered for
    /// [`ONE_MISS`].
    Lasting,
}

impl Misses {
    pub fn answered(&mut self) {
        *self = Self::Answered;
    }

    /// Takes a failed read. Returns whether that made it a lasting failure.
    pub fn failed(&mut self) -> bool {
        let was = *self;
        *self = match was {
            Self::Unanswered => Self::Unanswered,
            Self::Answered => Self::Once(None),
            Self::Once(_) | Self::Lasting => Self::Lasting,
        };
        matches!(was, Self::Once(_))
    }

    /// Whether the failure is still waited out: what the last good read said
    /// stays in sight, and the reason isn't shown.
    pub fn waited_out(self) -> bool {
        matches!(self, Self::Once(_))
    }

    /// Looks at the clock. Returns how long the failure is still waited out.
    pub fn look(&mut self, now: Instant) -> Option<Duration> {
        let Self::Once(since) = self else {
            return None;
        };
        let left = left(since, now, ONE_MISS);
        if left.is_none() {
            *self = Self::Lasting;
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failure_after_an_answer_is_waited_out_for_half_a_minute() {
        let start = Instant::now();
        let mut misses = Misses::default();
        assert!(!misses.failed());
        assert!(!misses.waited_out(), "nothing was ever read");
        misses.answered();
        assert!(!misses.failed());
        assert!(misses.waited_out());
        assert_eq!(misses.look(start), Some(ONE_MISS));
        let later = start + Duration::from_secs(29);
        assert_eq!(misses.look(later), Some(Duration::from_secs(1)));
        assert!(misses.waited_out());
        assert_eq!(misses.look(start + ONE_MISS), None);
        assert_eq!(misses, Misses::Lasting);
    }

    #[test]
    fn a_second_failure_in_a_row_lasts_and_an_answer_ends_it() {
        let mut misses = Misses::Answered;
        misses.failed();
        assert!(misses.failed());
        assert!(!misses.waited_out());
        assert!(!misses.failed(), "it lasted already");
        misses.answered();
        misses.failed();
        assert!(misses.waited_out());
    }
}
