use std::time::{Duration, Instant};

/// A lost commit reply can be checked without repeating the commit. The time
/// budget keeps running even when there’s no page in sight to check it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ResultCheck {
    pub until: Instant,
    next: Instant,
    pause: Option<Duration>,
}

impl ResultCheck {
    pub fn automatic(now: Instant) -> Self {
        Self {
            until: now + Duration::from_secs(120),
            next: now,
            pause: Some(Duration::from_secs(1)),
        }
    }

    pub fn once(now: Instant, timeout: Duration) -> Self {
        Self {
            until: now + timeout,
            next: now,
            pause: None,
        }
    }

    pub fn is_manual(self) -> bool {
        self.pause.is_none()
    }

    pub fn wake(self, in_flight: bool, just_shown: bool, now: Instant) -> Instant {
        if in_flight {
            self.until
        } else if just_shown {
            now.min(self.until)
        } else {
            self.next.min(self.until)
        }
    }

    pub fn unanswered(self, now: Instant) -> Option<Self> {
        let pause = self.pause?;
        (now < self.until).then(|| Self {
            until: self.until,
            next: now + pause,
            pause: Some((pause * 2).min(Duration::from_secs(16))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_result_checks_back_off_without_extending_the_two_minute_budget() {
        let start = Instant::now();
        let mut now = start;
        let mut check = ResultCheck::automatic(now);
        assert_eq!(check.wake(false, false, now), now);
        for delay in [1, 2, 4, 8, 16, 16] {
            check = check.unanswered(now).unwrap();
            assert_eq!(check.wake(false, true, now), now);
            assert_eq!(
                check.wake(true, true, now),
                start + Duration::from_secs(120)
            );
            let next = now + Duration::from_secs(delay);
            assert_eq!(check.wake(false, false, now), next);
            now = next;
        }
        assert!(check.unanswered(start + Duration::from_secs(120)).is_none());
        assert!(
            ResultCheck::once(now, Duration::from_secs(20))
                .unanswered(now)
                .is_none()
        );
    }
}
