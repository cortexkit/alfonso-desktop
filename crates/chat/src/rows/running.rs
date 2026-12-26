//! How long a call has run so far, in the words that stand where the time it
//! took stands once it has ended ([`lasted`](super::fold::lasted)), but in
//! whole seconds.
//!
//! An app writes them again only when they change ([`changes_in`]), and draws
//! nothing but them again.

use std::time::Duration;

/// A call that is over sooner than this shows no number, so that short ones
/// don't flash one.
const FROM_MS: i64 = 3_000;
const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

/// How long a call that began at `began` has run at `now`, both in Unix
/// milliseconds: "12 s", "3 m 20 s", "1 h 05 m". None in its first three
/// seconds, and when nobody knows when it began (0).
///
/// Unlike the time of an ended call it isn't rounded, so it never says more
/// than has passed.
pub fn so_far(began: i64, now: i64) -> Option<String> {
    let ms = now.checked_sub(began).filter(|_| began > 0)?;
    if ms < FROM_MS {
        return None;
    }
    let of = |unit: i64, whole: i64| ms % whole / unit;
    Some(if ms < MINUTE {
        format!("{} s", ms / SECOND)
    } else if ms < HOUR {
        format!("{} m {:02} s", ms / MINUTE, of(SECOND, MINUTE))
    } else {
        format!("{} h {:02} m", ms / HOUR, of(MINUTE, HOUR))
    })
}

/// How long until [`so_far`] says something else. None when it never does, and
/// for a call that begins later than now: its computer's clock is another one,
/// and an app looks again soon enough.
pub fn changes_in(began: i64, now: i64) -> Option<Duration> {
    let ms = now.checked_sub(began).filter(|_| began > 0)?;
    if ms < 0 {
        return None;
    }
    let left = if ms < FROM_MS {
        FROM_MS - ms
    } else if ms < HOUR {
        SECOND - ms % SECOND
    } else {
        MINUTE - ms % MINUTE
    };
    u64::try_from(left).ok().map(Duration::from_millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEGAN: i64 = 1_797_249_600_000;

    fn after(ms: i64) -> Option<String> {
        so_far(BEGAN, BEGAN + ms)
    }

    #[test]
    fn a_running_call_counts_from_its_third_second_on() {
        for (ms, words) in [
            (-5_000, None),
            (0, None),
            (2_000, None),
            (2_999, None),
            (3_000, Some("3 s")),
            (12_900, Some("12 s")),
            (59_999, Some("59 s")),
            (60_000, Some("1 m 00 s")),
            (200_000, Some("3 m 20 s")),
            (3_599_999, Some("59 m 59 s")),
            (3_900_000, Some("1 h 05 m")),
            (90_000_000, Some("25 h 00 m")),
        ] {
            assert_eq!(after(ms).as_deref(), words, "after {ms} ms");
        }
        assert_eq!(so_far(0, BEGAN), None, "nobody knows when it began");
        assert_eq!(changes_in(0, BEGAN), None);
        assert_eq!(changes_in(BEGAN, BEGAN - 1), None, "another clock");
    }

    /// Waiting that long brings other words, and any shorter wait doesn't.
    #[test]
    fn it_says_when_its_words_change() {
        for ms in [
            0, 2_999, 3_000, 12_345, 59_999, 61_001, 3_599_500, 3_600_000, 3_723_456,
        ] {
            let wait = changes_in(BEGAN, BEGAN + ms).unwrap().as_millis() as i64;
            assert_ne!(after(ms), after(ms + wait), "{wait} ms after {ms}");
            assert_eq!(after(ms), after(ms + wait - 1), "{wait} ms after {ms}");
        }
    }
}
