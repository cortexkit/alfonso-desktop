//! What a request of this computer's own says when its Allow also sets
//! approvals up here: the line before the press, one line for each step
//! while it runs, and the reasons it can end with. The line always stands in
//! the same place, so nothing on the request moves from step to step.

use super::{APPROVE, CardFace, Line, SETTING_UP, local_note};
use crate::{approval_registration::LocalNote, panes::computer_check};

/// Before the press, while this computer's approvals aren't set up.
pub const TWICE: &str = "The first time, this computer asks twice: once to let Alfonso approve \
                         here, once for this request.";
/// The person said no to one of the two questions.
pub const NOT_CONFIRMED: &str =
    "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was sent.";
/// The Credential Vault here doesn't know the new key yet, so an answer
/// signed with it would lie there unused.
pub const UNFINISHED: &str = "This computer couldn\u{2019}t finish setting up, so nothing was \
                              sent. Try again in a moment.";
pub(super) const MOMENT: &str = "One moment\u{2026}";

/// Where a first Allow stands while it runs. Its request takes no press
/// meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The key is being made, or Connected Devices asks whether Alfonso may
    /// approve here: the first of the two questions. Not `numbered` when this
    /// computer already asked one before them, so a number would be untrue.
    Key { numbered: bool },
    /// The key is registered and the request is being read again.
    Moment,
    /// The system asks for the request itself, numbered as [`Self::Key`] is.
    Request { numbered: bool },
    /// The signed answer is on its way, in the request's own words for that.
    Sending(&'static str),
}

impl Step {
    pub fn line(self) -> String {
        let verify = computer_check::VERIFY;
        match self {
            Self::Key { numbered: true } => {
                format!("{verify}: 1 of 2, let Alfonso approve here.")
            }
            Self::Key { numbered: false } => format!("{verify}: let Alfonso approve here."),
            Self::Moment => MOMENT.into(),
            Self::Request { numbered: true } => format!("{verify}: 2 of 2, this request."),
            Self::Request { numbered: false } => format!("{verify}: this request."),
            Self::Sending(words) => words.into(),
        }
    }

    /// The words of the answer that was pressed, `answer` before the press.
    pub fn button(self, answer: &str) -> &str {
        match self {
            Self::Key { .. } => SETTING_UP,
            _ => answer,
        }
    }
}

/// Why the set-up of a first Allow didn't go through: Connected Devices' own
/// reason, as every other set-up shows it.
pub fn failed(note: &LocalNote) -> &str {
    local_note(note)
}

/// The face of a settings card at `step`, or before the press for none: its
/// own Approve, exactly as once this computer is set up.
pub(super) fn face(step: Option<Step>) -> CardFace {
    let Some(step) = step else {
        return CardFace {
            button: Some(APPROVE.into()),
            check_badge: true,
            // Quiet, so the reason an earlier press sent nothing stands in
            // its place.
            notice: Some((TWICE.to_owned(), Line::Guidance)),
        };
    };
    CardFace {
        button: Some(step.button(APPROVE).to_owned()),
        check_badge: !matches!(step, Step::Key { .. }),
        notice: Some((step.line(), Line::Summary)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_says_which_question_is_open() {
        let line = |step: Step| step.line();
        assert_eq!(
            line(Step::Key { numbered: true }),
            "Verify it\u{2019}s you: 1 of 2, let Alfonso approve here."
        );
        assert_eq!(line(Step::Moment), "One moment\u{2026}");
        assert_eq!(
            line(Step::Request { numbered: true }),
            "Verify it\u{2019}s you: 2 of 2, this request."
        );
        assert_eq!(line(Step::Sending("Sending\u{2026}")), "Sending\u{2026}");
    }

    /// Someone whose press this computer had to check first was already
    /// asked once, so no number is shown.
    #[test]
    fn a_press_checked_before_carries_no_numbers() {
        assert_eq!(
            Step::Key { numbered: false }.line(),
            "Verify it\u{2019}s you: let Alfonso approve here."
        );
        assert_eq!(
            Step::Request { numbered: false }.line(),
            "Verify it\u{2019}s you: this request."
        );
    }

    #[test]
    fn only_the_first_question_changes_the_pressed_answer() {
        assert_eq!(
            Step::Key { numbered: true }.button("Allow"),
            "Setting up\u{2026}"
        );
        for step in [
            Step::Moment,
            Step::Request { numbered: true },
            Step::Sending("Sending\u{2026}"),
        ] {
            assert_eq!(step.button("Allow"), "Allow");
        }
    }
}
