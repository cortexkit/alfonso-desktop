//! Notices that this computer slept, so that the connections to the account and
//! to the paired computers are checked right after it wakes.

use std::sync::Weak;
use std::time::{Duration, SystemTime};

use alfonso_fed::FedRuntime;
use tokio::time::Instant;

/// How long each look takes when nothing happens.
const LOOK: Duration = Duration::from_secs(5);
/// How much longer than that it has to take to count as sleep. A busy computer
/// can be a second or two late.
const LATE: Duration = Duration::from_secs(10);

/// Checks the connections of `account` each time this computer has slept, for
/// as long as the app holds the account.
pub(super) async fn watch(account: Weak<FedRuntime>) {
    while account.strong_count() > 0 {
        let (wall, steady) = (SystemTime::now(), Instant::now());
        tokio::time::sleep(LOOK).await;
        if slept(wall.elapsed().unwrap_or_default(), steady.elapsed())
            && let Some(account) = account.upgrade()
        {
            account.check_connections();
        }
    }
}

/// Whether a look that took this long by each clock had the computer's sleep
/// in it. The steady clock stands still during sleep on some systems and not
/// on others, and the wall clock can be set back, so either is enough. A clock
/// set forward costs one check for nothing.
fn slept(wall: Duration, steady: Duration) -> bool {
    wall.max(steady) >= LOOK + LATE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_shows_on_either_clock_and_a_late_look_is_no_sleep() {
        let [usual, late, hour] = [5, 8, 3_600].map(Duration::from_secs);
        assert!(!slept(usual, usual));
        assert!(!slept(late, late));
        assert!(!slept(Duration::ZERO, usual), "the clock was set back");
        assert!(slept(hour, usual), "the steady clock stood still");
        assert!(slept(hour, hour));
        assert!(slept(Duration::ZERO, hour));
    }
}
