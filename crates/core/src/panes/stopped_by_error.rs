//! The mark for a chat's last failed turn, until the person sees its chat.

use crate::{model::ago, wire::residence::LastTurnFailed};

pub const WORDS: &str = "Stopped by an error";

/// A chat only acknowledges a failure the app already knows. Remember the
/// failure's time, not the opening's time, so a late report is still news.
pub fn newly_seen(failed_at: Option<i64>, seen: Option<i64>, chat_in_sight: bool) -> Option<i64> {
    failed_at.filter(|at| chat_in_sight && seen.is_none_or(|seen| seen < *at))
}

/// The part of a provider's failure that belongs outside the chat.
#[derive(Clone, Copy)]
pub struct Mark {
    at_ms: i64,
    in_a_row: u64,
}

/// A new turn in progress takes precedence over an earlier failure.
pub fn mark(failure: Option<&LastTurnFailed>, working: bool, seen: Option<i64>) -> Option<Mark> {
    let failure = failure?;
    (!working && seen.is_none_or(|seen| seen < failure.at_ms)).then_some(Mark {
        at_ms: failure.at_ms,
        in_a_row: failure.in_a_row,
    })
}

impl Mark {
    pub fn words(self, now: i64, with_age: bool) -> String {
        if with_age {
            format!("{WORDS} · {}", ago(now.saturating_sub(self.at_ms), 0))
        } else {
            WORDS.to_owned()
        }
    }

    pub fn help(self) -> String {
        if self.in_a_row > 1 {
            format!(
                "The last {} turns ended in an error. Open the chat to see it.",
                self.in_a_row
            )
        } else {
            "The last turn ended in an error. Open the chat to see it.".to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(at_ms: i64, in_a_row: u64) -> LastTurnFailed {
        LastTurnFailed {
            at_ms,
            in_a_row,
            code: "provider_code".into(),
            message: "provider message".into(),
        }
    }

    #[test]
    fn failure_marks_only_an_unseen_turn_when_the_chat_is_not_working() {
        let failed = failure(50, 1);
        assert!(mark(None, false, None).is_none());
        assert!(mark(Some(&failed), true, None).is_none());
        assert!(mark(Some(&failed), false, None).is_some());
        assert!(mark(Some(&failed), false, Some(49)).is_some());
        assert!(mark(Some(&failed), false, Some(50)).is_none());
        assert!(mark(Some(&failed), false, Some(51)).is_none());
    }

    #[test]
    fn failure_seen_means_a_known_failure_in_a_chat_in_sight() {
        let seen = newly_seen(None, None, true);
        assert_eq!(seen, None, "no failure was known while the chat was open");
        assert_eq!(newly_seen(Some(50), seen, false), None);
        let seen = newly_seen(Some(50), seen, true);
        assert_eq!(
            seen,
            Some(50),
            "a failure arriving in front is seen immediately"
        );
        assert!(mark(Some(&failure(50, 1)), false, seen).is_none());
        assert_eq!(
            newly_seen(Some(49), seen, true),
            None,
            "a replay cannot move seen backward"
        );
        assert!(mark(Some(&failure(51, 2)), false, seen).is_some());
        assert_eq!(newly_seen(Some(51), seen, true), Some(51));
    }

    #[test]
    fn failure_words_use_failure_time_and_do_not_repeat_provider_text() {
        let failed = failure(1000, 3);
        let mark = mark(Some(&failed), false, None).unwrap();
        assert_eq!(mark.words(18_001_000, true), "Stopped by an error · 5h");
        assert_eq!(mark.words(18_001_000, false), "Stopped by an error");
        assert_eq!(
            mark.help(),
            "The last 3 turns ended in an error. Open the chat to see it."
        );
        let failed = failure(1000, 1);
        assert_eq!(
            super::mark(Some(&failed), false, None).unwrap().help(),
            "The last turn ended in an error. Open the chat to see it."
        );
    }
}
