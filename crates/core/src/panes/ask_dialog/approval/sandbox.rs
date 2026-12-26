//! Words for a command approval while the computer checks the answer.

use crate::wire::consent::sandbox_escape::Choice;

pub const CONFIRM: &str = "Verify it\u{2019}s you…";
pub const DID_NOT_CONFIRM: &str = "Verifying it’s you didn’t complete, so the command didn’t run.";

/// What the command card says while it waits for the person to verify it's
/// them, the same on every system.
pub fn computer_check() -> &'static str {
    CHECK_WORDS
}

const CHECK_WORDS: &str = concat!(
    "This computer asks you to ",
    crate::panes::computer_check::verify_its_you!(mid),
    "."
);

/// Whether allowing the command asks the person to verify it's them. A card
/// from a paired computer says so itself: an Approvals service that follows
/// the person's setting writes the flag on each such card, `false` too, and
/// an older one leaves it out and asks every time. For local commands, rely
/// on the card's flag only when the running Approvals service says it follows
/// that flag.
pub fn needs_check(paired: bool, follows_card: bool, require_presence: Option<bool>) -> bool {
    if paired {
        require_presence != Some(false)
    } else {
        !follows_card || require_presence == Some(true)
    }
}

/// Set up is not an approval, and declining never asks for confirmation.
pub fn check_badge(choice: Choice, ready: bool, required: bool) -> Option<&'static str> {
    (choice.grants() && ready && required).then(crate::panes::computer_check::badge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_escape_asks_to_verify_its_you_on_every_system() {
        assert_eq!(
            computer_check(),
            "This computer asks you to verify it\u{2019}s you."
        );
    }

    #[test]
    fn a_command_marks_the_check_on_each_answer_that_runs_it_and_never_on_dont_run() {
        let badge = Some(crate::panes::computer_check::badge());
        assert_eq!(check_badge(Choice::RunOnce, true, true), badge);
        assert_eq!(check_badge(Choice::Always, true, true), badge);
        assert_eq!(check_badge(Choice::Decline, true, true), None);
        for choice in [Choice::RunOnce, Choice::Always, Choice::Decline] {
            assert_eq!(check_badge(choice, true, false), None);
        }
        assert_eq!(
            check_badge(Choice::RunOnce, false, true),
            None,
            "setup is not approval of the command"
        );
    }

    #[test]
    fn a_card_omits_the_check_only_where_its_service_follows_the_setting() {
        for requirement in [None, Some(false), Some(true)] {
            // Another computer's card says it itself, whatever this one runs.
            for follows in [true, false] {
                assert_eq!(
                    needs_check(true, follows, requirement),
                    requirement != Some(false)
                );
            }
            assert!(needs_check(false, false, requirement));
            assert_eq!(
                needs_check(false, true, requirement),
                requirement == Some(true)
            );
        }
    }
}
