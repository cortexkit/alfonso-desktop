//! The end of a run that used up its account's allowance.

use super::{Ending, LastRun, RunError, Tone, Zone};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// When the account's limit resets, rather than when routing checks again.
#[derive(Clone, Copy, Debug)]
pub struct AccountLimitReset(i64);

impl LastRun {
    /// The reset this ending line can count down to, if the runner gave a time.
    pub fn account_limit_reset(&self) -> Option<AccountLimitReset> {
        self.error
            .as_ref()
            .filter(|error| self.state == "error" && error.is_account_limit())?
            .limit_reset()
    }
}

impl RunError {
    pub(super) fn is_account_limit(&self) -> bool {
        self.provider_code.as_deref() == Some("account_limit_exhausted")
    }

    fn limit_reset(&self) -> Option<AccountLimitReset> {
        self.resets_at_ms.map(AccountLimitReset)
    }

    pub(super) fn account_limit_ending(&self, now: i64, zone: Zone) -> Ending {
        let mut words = match self.limit_window.as_deref() {
            Some("five_hour") => "No answer: the Fonso’s account is at its 5-hour limit.",
            Some("seven_day") => "No answer: the Fonso’s account is at its weekly limit.",
            Some("monthly") => "No answer: the Fonso’s account is at its monthly limit.",
            Some("credit") => "No answer: the Fonso’s account has used up its credits.",
            _ => "No answer: the Fonso’s account is at its usage limit.",
        }
        .to_owned();
        if let Some(sentence) = self
            .limit_reset()
            .and_then(|reset| reset.sentence(now, zone))
        {
            words.push(' ');
            words.push_str(&sentence);
        }
        Ending {
            words,
            tone: Tone::Waiting,
            said: None,
        }
    }
}

impl AccountLimitReset {
    fn sentence(self, now: i64, zone: Zone) -> Option<String> {
        let at = zone.at(self.0)?;
        let left = self.0.saturating_sub(now);
        let clock = || crate::clock::clock(self.0, zone);
        let day = || at.format("%a");
        Some(match left {
            ..=0 if zone.at(now)?.date_naive() == at.date_naive() => {
                format!("It reset at {}.", clock())
            }
            ..=0 => format!("It reset on {} at {}.", day(), clock()),
            1..MINUTE => "It resets in under a minute.".into(),
            MINUTE..HOUR => format!("It resets in {} min.", left / MINUTE),
            HOUR..DAY => {
                let hours = left / HOUR;
                let minutes = left % HOUR / MINUTE;
                if minutes == 0 {
                    format!("It resets in {hours} h, at {}.", clock())
                } else {
                    format!("It resets in {hours} h {minutes} min, at {}.", clock())
                }
            }
            _ => {
                let days = left / DAY;
                let unit = if days == 1 { "day" } else { "days" };
                format!("It resets in {days} {unit}, on {} at {}.", day(), clock())
            }
        })
    }

    /// The next countdown boundary, or the reset itself in the last minute.
    pub fn next_wake(self, now: i64, zone: Zone) -> Option<i64> {
        zone.at(self.0)?;
        let left = self.0.saturating_sub(now);
        match left {
            ..=0 => None,
            1..MINUTE => Some(self.0),
            // Whole minutes round down, so the shown span drops just after
            // the remaining time crosses a whole minute.
            _ => Some(now.saturating_add(left % MINUTE + 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const RESET: i64 = 1_800_000_840_000; // Fri 15 Jan 2027 at 08:14 UTC

    #[test]
    fn account_limit_ending_names_the_published_window() {
        for (sample, now, expected) in [
            (
                fixture!("phone-reader-limit-window-v1/01-last-run-five-hour.json"),
                1_800_000_000_000,
                "No answer: the Fonso’s account is at its 5-hour limit. It resets in 14 min.",
            ),
            (
                fixture!("phone-reader-limit-window-v1/02-last-run-seven-day.json"),
                1_800_000_000_000,
                "No answer: the Fonso’s account is at its weekly limit. It resets in 14 min.",
            ),
            (
                fixture!("phone-reader-limit-window-v1/03-last-run-window-unknown.json"),
                1_800_000_000_000,
                "No answer: the Fonso’s account is at its usage limit. It resets in 14 min.",
            ),
            (
                fixture!("phone-reader-limit-window-v1/04-last-run-seven-day-thalamus.json"),
                4_102_178_400_000,
                "No answer: the Fonso’s account is at its weekly limit. It resets in 3 days, on Fri at 00:00.",
            ),
            (
                fixture!(
                    "phone-reader-limit-window-v3/05-last-run-chatgpt-usage-limit-thalamus.json"
                ),
                1_797_333_844_000,
                "No answer: the Fonso’s account is at its weekly limit. It resets in 3 days, on Sat at 04:05.",
            ),
        ] {
            let mut facts: Value = serde_json::from_str(sample).unwrap();
            let run: LastRun = serde_json::from_value(facts["lastRun"].take()).unwrap();
            let ending = run.ending(now, Zone::Utc).unwrap();
            assert_eq!(ending.words, expected);
            assert_eq!(ending.tone, Tone::Waiting);
            assert_eq!(ending.said, run.awaits.and_then(|awaits| awaits.message));
        }
    }

    #[test]
    fn account_limit_ending_does_not_call_a_routing_recheck_a_reset() {
        let sample = fixture!("phone-reader-limit-window-v3/04-last-run-seven-day-thalamus.json");
        let mut facts: Value = serde_json::from_str(sample).unwrap();
        let run: LastRun = serde_json::from_value(facts["lastRun"].take()).unwrap();
        let now = 1_767_225_600_000;
        assert_eq!(run.awaits.as_ref().unwrap().next_ms, Some(now + 120_000));
        assert!(run.account_limit_reset().is_none());
        let ending = run.ending(now, Zone::Utc).unwrap();
        assert_eq!(
            ending.words,
            "No answer: the Fonso’s account is at its weekly limit."
        );
        assert_eq!(ending.tone, Tone::Waiting);
    }

    #[test]
    fn account_limit_ending_without_a_reset_names_open_windows() {
        for (window, expected) in [
            (
                "monthly",
                "No answer: the Fonso’s account is at its monthly limit.",
            ),
            (
                "credit",
                "No answer: the Fonso’s account has used up its credits.",
            ),
            (
                "some_future_window",
                "No answer: the Fonso’s account is at its usage limit.",
            ),
        ] {
            let run: LastRun = serde_json::from_value(json!({
                "runId": "r1", "state": "error",
                "error": {"class": "transient", "providerCode": "account_limit_exhausted", "limitWindow": window}
            }))
            .unwrap();
            assert_eq!(run.ending(RESET, Zone::Utc).unwrap().words, expected);
            assert!(run.account_limit_reset().is_none());
        }
    }

    #[test]
    fn account_limit_ending_words_each_reset_span() {
        let reset = AccountLimitReset(RESET);
        for (left, expected) in [
            (MINUTE - 1, "It resets in under a minute."),
            (MINUTE, "It resets in 1 min."),
            (25 * MINUTE + 999, "It resets in 25 min."),
            (HOUR, "It resets in 1 h, at 08:14."),
            (2 * HOUR + 14 * MINUTE, "It resets in 2 h 14 min, at 08:14."),
            (DAY, "It resets in 1 day, on Fri at 08:14."),
            (3 * DAY + HOUR, "It resets in 3 days, on Fri at 08:14."),
            (0, "It reset at 08:14."),
            (-DAY, "It reset on Fri at 08:14."),
        ] {
            assert_eq!(reset.sentence(RESET - left, Zone::Utc).unwrap(), expected);
        }
    }

    #[test]
    fn account_limit_ending_wakes_at_the_minute_change_and_reset() {
        let reset = AccountLimitReset(RESET);
        for (left, expected) in [
            (2 * MINUTE + 17_000, Some(RESET - 2 * MINUTE + 1)),
            (MINUTE, Some(RESET - MINUTE + 1)),
            (MINUTE - 1, Some(RESET)),
            (0, None),
            (-1, None),
        ] {
            assert_eq!(reset.next_wake(RESET - left, Zone::Utc), expected);
        }
    }
}
