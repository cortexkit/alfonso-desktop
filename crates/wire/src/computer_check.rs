//! What the screens call this computer's own check of the person before an
//! approval: Touch ID on macOS, Windows Hello on Windows, and the password
//! elsewhere. Every screen names that step "Verify it’s you", whatever the
//! system shows for it, so the words are built here from one phrase.

/// The step's name as literal text, so a constant can be built from it with
/// `concat!`: `verify_its_you!()` starts a title, button or sentence,
/// `verify_its_you!(mid)` stands inside a sentence, and
/// `verify_its_you!(did_not_complete)` starts a sentence saying the step was
/// cancelled or failed, and `verify_its_you!(did_not_complete_mid)` says so
/// inside a sentence. The arms spell the same phrase; the tests below hold
/// them to each other.
#[macro_export]
macro_rules! verify_its_you {
    () => {
        "Verify it\u{2019}s you"
    };
    (mid) => {
        "verify it\u{2019}s you"
    };
    (did_not_complete) => {
        "Verifying it\u{2019}s you didn\u{2019}t complete"
    };
    (did_not_complete_mid) => {
        "verifying it\u{2019}s you didn\u{2019}t complete"
    };
}
pub use verify_its_you;

/// The step's name at the start of a title, button or sentence.
pub const VERIFY: &str = verify_its_you!();

/// The step's name inside a sentence: "Restore asks you to verify it’s you
/// first."
pub const VERIFY_MID: &str = verify_its_you!(mid);

/// A choice that already carries waiting words keeps them short. The Linux
/// direction belongs outside the button.
pub const SHORT_WAITING: &str = concat!("Waiting for you to ", verify_its_you!(mid), "\u{2026}");
macro_rules! look_behind {
    () => {
        "If you don’t see its window, look behind this one."
    };
}
pub const LOOK_BEHIND: &str = look_behind!();
const LINUX_WAITING: &str = concat!(
    "Waiting for you to ",
    verify_its_you!(mid),
    "… ",
    look_behind!()
);

/// What to show while the check is open on this computer.
pub const WAITING: &str = waiting_on(std::env::consts::OS);

/// Linux desktops can raise the app over the password window, which belongs
/// to another program. Give the direction as soon as the check opens.
pub const fn waiting_on(os: &str) -> &'static str {
    waiting_with_on(os, SHORT_WAITING)
}

/// Keep a screen's existing wording elsewhere, but give Linux the same hint.
pub const fn waiting_with(other: &'static str) -> &'static str {
    waiting_with_on(std::env::consts::OS, other)
}

const fn waiting_with_on(os: &str, other: &'static str) -> &'static str {
    match os.as_bytes() {
        b"linux" => LINUX_WAITING,
        _ => other,
    }
}

/// "Verify it’s you to approve": the button that approves after the step.
pub const TO_APPROVE: &str = concat!(verify_its_you!(), " to approve");

/// The start of a sentence saying the step was cancelled or failed, before
/// what didn't happen because of it: "Verifying it’s you didn’t complete, so
/// no file was made."
pub const DID_NOT_COMPLETE: &str = verify_its_you!(did_not_complete);

/// What a screen reader says when an action is pressed while the step is
/// already open for another: "Verify it’s you is already open. Nothing was
/// sent."
pub const ALREADY_OPEN: &str = concat!(verify_its_you!(), " is already open. Nothing was sent.");

/// A button's words for an action that asks for the step first: "Save"
/// becomes "Verify it’s you to save". Only the verb's first letter is
/// lowered, so a name after it keeps its capital.
pub fn verify_to(verb: &str) -> String {
    let mut chars = verb.chars();
    let lowered: String = chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default();
    format!("{VERIFY} to {lowered}")
}

/// The short mark an approval's choice carries at its end when pressing it
/// asks for the step, so the person knows before pressing. It reads the same
/// on every system.
pub fn badge() -> &'static str {
    VERIFY
}

/// Whether the mark shows a fingerprint beside its words, as it does on
/// macOS, where the step is Touch ID; elsewhere the words stand alone. The
/// app can't tell whether a Mac has a fingerprint reader, so every Mac shows
/// it, as the Approve of Device approvals does.
pub fn badge_has_fingerprint() -> bool {
    fingerprint_on(std::env::consts::OS)
}

fn fingerprint_on(os: &str) -> bool {
    os == "macos"
}

/// How a screen reader says the mark `badge` after its choice's own words:
/// "Allow once, then verify it’s you".
pub fn badge_spoken(badge: &str) -> String {
    let mut chars = badge.chars();
    let lowered: String = chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default();
    format!("then {lowered}")
}

#[cfg(test)]
mod tests {
    use super::{
        ALREADY_OPEN, DID_NOT_COMPLETE, TO_APPROVE, VERIFY, VERIFY_MID, WAITING, badge,
        badge_spoken, fingerprint_on, verify_to, waiting_on, waiting_with_on,
    };

    #[test]
    fn the_step_is_called_verify_its_you_with_a_curly_apostrophe() {
        assert_eq!(VERIFY, "Verify it\u{2019}s you");
        assert_eq!(VERIFY_MID, "verify it\u{2019}s you");
        assert_eq!(
            DID_NOT_COMPLETE,
            "Verifying it\u{2019}s you didn\u{2019}t complete"
        );
        assert_eq!(TO_APPROVE, verify_to("Approve"));
        assert_eq!(
            ALREADY_OPEN,
            "Verify it\u{2019}s you is already open. Nothing was sent."
        );
    }

    #[test]
    fn only_linux_adds_directions_to_the_local_waiting_line() {
        let linux = "Waiting for you to verify it’s you… If you don’t see its window, look behind this one.";
        assert_eq!(waiting_on("linux"), linux);
        assert_eq!(waiting_with_on("linux", "Existing notice."), linux);
        for os in ["macos", "windows"] {
            assert_eq!(waiting_on(os), "Waiting for you to verify it’s you…");
            assert_eq!(waiting_with_on(os, "Existing notice."), "Existing notice.");
        }
        assert_eq!(WAITING, waiting_on(std::env::consts::OS));
    }

    #[test]
    fn a_button_names_the_step_then_its_action() {
        assert_eq!(verify_to("Save"), "Verify it\u{2019}s you to save");
    }

    #[test]
    fn a_choice_is_marked_and_spoken_the_same_on_every_system() {
        assert_eq!(badge(), VERIFY);
        assert_eq!(
            format!("Allow once, {}", badge_spoken(badge())),
            "Allow once, then verify it\u{2019}s you"
        );
        assert!(fingerprint_on("macos"));
        assert!(!fingerprint_on("windows"));
        assert!(!fingerprint_on("linux"));
    }
}
