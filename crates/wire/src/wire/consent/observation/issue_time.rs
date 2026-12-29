//! A new grant starts at the press, on the clock of the computer that asked
//! for permission. The list of pending requests can span several reads. Each
//! permission card needs its own reading, not the offset used to sort the list.

use super::{Approvals, LiveRoute, LiveRoutes, Rules};

/// A point on a clock that includes time asleep. `Instant` alone can stop
/// during sleep, shortening a permission by the whole time the lid was shut.
#[derive(Clone, Copy)]
pub(crate) struct Tick(u64);

impl Tick {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn now() -> Option<Self> {
        // Darwin's monotonic clock includes sleep. Linux makes that distinction
        // with CLOCK_BOOTTIME, not CLOCK_MONOTONIC.
        #[cfg(target_os = "macos")]
        let clock = libc::CLOCK_MONOTONIC;
        #[cfg(target_os = "linux")]
        let clock = libc::CLOCK_BOOTTIME;
        let mut time = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: The pointer is to writable storage for one timespec.
        if unsafe { libc::clock_gettime(clock, &mut time) } != 0 {
            return None;
        }
        let seconds = u64::try_from(time.tv_sec).ok()?;
        let millis = u64::try_from(time.tv_nsec).ok()? / 1_000_000;
        seconds.checked_mul(1_000)?.checked_add(millis).map(Self)
    }

    #[cfg(windows)]
    pub(crate) fn now() -> Option<Self> {
        // SAFETY: GetTickCount64 takes no arguments or pointers. Unlike
        // unbiased interrupt time, it counts time in sleep and hibernation.
        Some(Self(unsafe {
            windows::Win32::System::SystemInformation::GetTickCount64()
        }))
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    pub(crate) fn now() -> Option<Self> {
        None
    }

    #[cfg(test)]
    pub(super) fn at(ms: u64) -> Self {
        Self(ms)
    }
}

#[derive(Clone, Copy)]
pub(super) struct IssueTime {
    served_at_ms: i64,
    sent: Tick,
}

impl IssueTime {
    pub(super) fn new(served_at_ms: Option<i64>, sent: Option<Tick>) -> Option<Self> {
        Some(Self {
            served_at_ms: served_at_ms?,
            sent: sent?,
        })
    }

    pub(super) fn at(self, pressed: Tick) -> Option<i64> {
        let elapsed = pressed.0.checked_sub(self.sent.0)?;
        self.served_at_ms
            .checked_add(i64::try_from(elapsed).ok()?)
            .filter(|&ms| ms <= crate::fleet_secret_card::MOST_SAFE)
    }
}

impl Approvals {
    /// Only a still-observed grant on this very route can supply the time of
    /// a new permission. Never substitute the answering computer's wall clock.
    pub fn grant_issued_at(
        &self,
        route: &LiveRoute,
        id: &str,
        opening: u64,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<i64> {
        let (_, current) = self.observed_grant(route, id, live, rules)?;
        if current != opening {
            return None;
        }
        let entry = self.grant_observations.entry(self.computer_of(id), id)?;
        entry.time?.at(Tick::now()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_advances_from_the_request_and_never_uses_an_absent_or_reversed_clock() {
        let first = Tick::now().expect("a clock that includes sleep");
        assert!(Tick::now().unwrap().0 >= first.0);
        let read = IssueTime::new(Some(800), Some(Tick(20))).unwrap();
        assert_eq!(read.at(Tick(20)), Some(800));
        assert_eq!(read.at(Tick(3_600_025)), Some(3_600_805));
        assert_eq!(read.at(Tick(19)), None);
        assert!(IssueTime::new(None, Some(first)).is_none());
        assert!(IssueTime::new(Some(800), None).is_none());
        let last =
            IssueTime::new(Some(crate::fleet_secret_card::MOST_SAFE), Some(Tick(1))).unwrap();
        assert_eq!(last.at(Tick(2)), None);
    }
}
