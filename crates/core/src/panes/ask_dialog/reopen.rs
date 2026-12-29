use crate::model::ago;
use crate::wire::ask_reopen::{History, Outcome, Previous, Refused};

pub const OPEN_AGAIN: &str = "Open again";
pub const OPEN_TIP: &str = "Opens the question again · o";
pub const REVISED: &str = "This question has changed. Look at it again.";
pub const GONE: &str = "This question is gone.";
pub const UNCONFIRMED: &str = "Alfonso couldn’t confirm it. Try again.";

pub fn blocked(reason: Option<&str>) -> &'static str {
    match reason {
        Some("hire") => {
            "A Fonso was hired with this answer, so the question can’t be opened again."
        }
        Some("campaign") => {
            "Work has started with this answer, so the question can’t be opened again."
        }
        Some("permission" | "consent") => {
            "This was a permission. You can change it under Permissions."
        }
        Some("review") => {
            "This question belongs to a review of a document, so it can’t be opened again."
        }
        Some("asker_gone") => "The Fonso who asked is gone, so the question can’t be opened again.",
        _ => "This question can’t be opened again.",
    }
}

pub fn revision(history: &History) -> Option<u64> {
    (history.reopenable == Some(true) && history.blocked.is_none())
        .then_some(history.revision)
        .flatten()
        .filter(|n| *n > 0)
}

pub fn refusal(why: &Refused) -> Option<&str> {
    match why {
        Refused::Revised => Some(REVISED),
        Refused::NotClosed => None,
        Refused::Blocked(reason) => Some(blocked(reason.as_deref())),
        Refused::Missing => Some(GONE),
        Refused::NotUser => Some("Only a question to the person can be opened again."),
        Refused::Unconfirmed => Some(UNCONFIRMED),
        Refused::Other(words) => Some(words),
    }
}

pub fn previous(previous: &Previous, now: i64) -> String {
    let mut line = if previous.by_asker {
        "SUBC opened this again. ".into()
    } else {
        String::new()
    };
    match (previous.outcome, previous.answer.as_deref()) {
        (Outcome::Answered, Some(answer)) if previous.answers.is_none() => {
            line.push_str(&format!("You answered this before: “{answer}”"));
        }
        (Outcome::Answered, _) => line.push_str("You answered this before"),
        (Outcome::Dismissed, _) => line.push_str("This was dismissed before"),
        (Outcome::Default, Some(answer)) => {
            line.push_str(&format!("Nobody answered in time, so “{answer}” was taken"));
        }
        (Outcome::Default, None) => line.push_str("Nobody answered in time"),
    }
    if let Some(note) = &previous.note {
        line.push_str(&format!(" · “{note}”"));
    }
    if let Some(at) = previous.at {
        line.push_str(&format!(" · {}", ago(now, at)));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_question_offers_actions_only_at_a_reopenable_revision() {
        assert_eq!(revision(&History::default()), None);
        let mut row = History {
            revision: Some(3),
            reopenable: Some(true),
            ..History::default()
        };
        assert_eq!(revision(&row), Some(3));
        for (code, line) in [
            (
                "hire",
                "A Fonso was hired with this answer, so the question can’t be opened again.",
            ),
            (
                "campaign",
                "Work has started with this answer, so the question can’t be opened again.",
            ),
            (
                "permission",
                "This was a permission. You can change it under Permissions.",
            ),
            (
                "consent",
                "This was a permission. You can change it under Permissions.",
            ),
            (
                "review",
                "This question belongs to a review of a document, so it can’t be opened again.",
            ),
            (
                "asker_gone",
                "The Fonso who asked is gone, so the question can’t be opened again.",
            ),
            ("unknown", "This question can’t be opened again."),
        ] {
            row.blocked = Some(code.into());
            assert_eq!(revision(&row), None);
            assert_eq!(blocked(Some(code)), line);
            assert_eq!(refusal(&Refused::Blocked(Some(code.into()))), Some(line));
        }
    }

    #[test]
    fn previous_outcome_uses_the_old_time_and_quotes_the_answer_and_note() {
        let mut old = Previous {
            outcome: Outcome::Answered,
            answer: Some("Settings".into()),
            answers: None,
            at: Some(60_000),
            note: Some("I tapped the wrong option.".into()),
            by_asker: false,
            reopened_at: Some(120_000),
        };
        assert_eq!(
            previous(&old, 180_000),
            "You answered this before: “Settings” · “I tapped the wrong option.” · 2m"
        );
        old.answers = Some(serde_json::json!({"label":{"source":"person","value":"Settings"}}));
        old.note = None;
        old.at = None;
        assert_eq!(previous(&old, 0), "You answered this before");
        old.outcome = Outcome::Dismissed;
        old.by_asker = true;
        assert_eq!(
            previous(&old, 0),
            "SUBC opened this again. This was dismissed before"
        );
        old.outcome = Outcome::Default;
        old.answer = Some("Keep the existing name".into());
        old.by_asker = false;
        assert_eq!(
            previous(&old, 0),
            "Nobody answered in time, so “Keep the existing name” was taken"
        );
    }
}
