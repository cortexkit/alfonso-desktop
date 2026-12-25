//! The safety question's page: the levels as Settings' own Safety level page
//! shows them, with what the chosen one means under them. All of it comes
//! from setup's stream; the words here are the page's own around it.

use crate::panes::settings::safety::{CLOSEST, YOUR_LEVEL};
use crate::setup::{Choice, Now, Question, QuestionKind};

pub const RECOMMENDED: &str = "Recommended";
pub const EVERY_SETTING: &str = "Show every setting";

/// Whether `question` is a safety question that says more of its levels than
/// their names and sentences. One from an older `ck` doesn't, and shows as
/// any other question does.
pub fn explained(question: &Question) -> bool {
    question.kind == QuestionKind::SafetyLevel
        && question.choices.iter().any(|level| {
            level.recommended
                || level.now.is_some()
                || !level.points.is_empty()
                || !level.every_setting.is_empty()
        })
}

/// The quiet words at the right of a level's name.
pub fn marks(level: &Choice) -> Option<String> {
    let now = level.now.map(|now| match now {
        Now::Current => YOUR_LEVEL,
        Now::Closest => CLOSEST,
    });
    let words: Vec<&str> = level
        .recommended
        .then_some(RECOMMENDED)
        .into_iter()
        .chain(now)
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// The caption over what the chosen level means: "WITH BALANCED".
pub fn with_caption(level: &str) -> String {
    format!("WITH {}", level.to_uppercase())
}

/// The same caption for a screen reader, which may spell capitals out.
pub fn with_spoken(level: &str) -> String {
    format!("With {level}")
}
