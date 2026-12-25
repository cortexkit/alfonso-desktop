//! Renaming this computer from its row in Computers: the name Callosum
//! holds, the field a new one is typed in, the words under it, and the keys.
//! The name is checked as Callosum checks it, and checked, shown and sent
//! exactly as typed: never trimmed or normalized.

use std::borrow::Cow;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::computer_name::{Ended, Refusal, Rename};
use crate::wire::computers::Computers;

#[cfg(test)]
mod tests;

/// The label before this computer's name in its row.
pub const NAME: &str = "Name";
/// The control beside the name that opens the field.
pub const ACTION: &str = "Rename\u{2026}";
/// What a screen reader says for that control, and the status bar for its key.
pub const ACTION_LABEL: &str = "Rename this computer";
/// The key that opens the field while this computer's row has the cursor.
pub const KEY: &str = "r";
/// What a screen reader says for the field.
pub const FIELD_LABEL: &str = "New name for this computer";
/// The button that sends the typed name.
pub const RENAME: &str = "Rename";
/// That button while the name is on its way.
pub const RENAMING: &str = "Renaming\u{2026}";
/// The button that closes the field without renaming.
pub const CANCEL: &str = "Cancel";
/// Under the field while the person types.
pub const HINT: &str = "Your phones and other computers show this name.";
/// Under the name after Callosum renamed this computer.
pub const DONE: &str = "Your phones and other computers show the new name the next time they look.";
/// The most bytes of UTF-8 Callosum takes in a name.
pub const MAX_BYTES: usize = 64;

/// Why a typed name can't be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Empty,
    /// Over [`MAX_BYTES`] bytes of UTF-8, however few characters.
    TooLong,
    Pipe,
    /// A Unicode control character (general category Cc), such as a tab or
    /// U+0085. Rust text can't hold a surrogate (category Cs), the other
    /// kind Callosum refuses, so none can be typed or sent.
    Control,
}

impl Problem {
    /// The line under the field. An empty field needs none: Rename is off
    /// and the hint stays.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Empty => None,
            Self::TooLong => Some("That name is too long."),
            Self::Pipe => Some("A name can\u{2019}t contain |."),
            Self::Control => Some("A name can\u{2019}t contain a control character."),
        }
    }
}

/// Checks `name` as Callosum does: 1 to 64 bytes of UTF-8, with no control
/// character and no `|`.
pub fn check(name: &str) -> Result<(), Problem> {
    if name.is_empty() {
        Err(Problem::Empty)
    } else if name.len() > MAX_BYTES {
        Err(Problem::TooLong)
    } else if name.contains('|') {
        Err(Problem::Pipe)
    } else if name.chars().any(char::is_control) {
        Err(Problem::Control)
    } else {
        Ok(())
    }
}

/// The account service's own refusal of a name.
const NOT_TAKEN: &str = "The account service didn\u{2019}t take this name.";

/// Why renaming to `name` didn't happen, in words for the person.
pub fn refusal_words<'a>(refusal: &'a Refusal, name: &str) -> Cow<'a, str> {
    Cow::Borrowed(match refusal {
        Refusal::NotSignedIn => {
            "This computer isn\u{2019}t signed in to your account, so it can\u{2019}t be renamed."
        }
        Refusal::Unavailable => {
            "The account service didn\u{2019}t answer, so the name didn\u{2019}t change. Try again in a moment."
        }
        Refusal::CloudRefused => NOT_TAKEN,
        Refusal::CloudUnsupported => "Your account service can\u{2019}t rename computers yet.",
        // Callosum checks a name as `check` does, so its refusal has the
        // same reason; an empty name, which has no line of its own, and a
        // name the app found sound fall back to the account service's words.
        Refusal::InvalidName => check(name)
            .err()
            .and_then(Problem::words)
            .unwrap_or(NOT_TAKEN),
        Refusal::Other => "The name didn\u{2019}t change.",
        Refusal::Unanswered(words) => words.as_str(),
    })
}

/// The name Callosum holds for this computer, which its row shows beside
/// [`NAME`]; none until Callosum reports one, and then neither the name's
/// row nor [`ACTION`] shows.
pub fn current(held: &Computers) -> Option<&str> {
    held.inventory.as_ref()?.name.as_deref()
}

/// The line under the field.
#[derive(Debug, PartialEq, Eq)]
pub struct Line<'a> {
    pub words: Cow<'a, str>,
    /// The line says why the name can't be used, in the danger colour.
    pub refused: bool,
}

/// What the field's row shows while the person edits the name.
#[derive(Debug, PartialEq, Eq)]
pub struct Editing<'a> {
    /// [`RENAME`], or [`RENAMING`] while the name is on its way.
    pub button: &'static str,
    /// Whether Rename sends the typed name now: it passes the check and
    /// differs from the name Callosum holds.
    pub ready: bool,
    /// The name is on its way: the field takes no typing and Cancel is off.
    pub saving: bool,
    pub line: Line<'a>,
}

/// The field's row while `typed` is in the field and Callosum holds
/// `current`. A refusal shows while the field still holds the name it
/// refused; once the person changes it, the hint or the check's line does.
pub fn editing<'a>(current: &str, typed: &str, rename: &'a Rename) -> Editing<'a> {
    let hint = Line {
        words: Cow::Borrowed(HINT),
        refused: false,
    };
    if rename.sending().is_some() {
        return Editing {
            button: RENAMING,
            ready: false,
            saving: true,
            line: hint,
        };
    }
    let (ready, line) = match check(typed) {
        Err(problem) => (
            false,
            problem.words().map_or(hint, |words| Line {
                words: Cow::Borrowed(words),
                refused: true,
            }),
        ),
        Ok(()) => (
            typed != current,
            match rename.ended() {
                Some(Ended::Refused { name, refusal }) if name == typed => Line {
                    words: refusal_words(refusal, name),
                    refused: true,
                },
                _ => hint,
            },
        ),
    };
    Editing {
        button: RENAME,
        ready,
        saving: false,
        line,
    }
}

/// The line under the name at rest: [`DONE`] after Callosum renamed this
/// computer, until the person opens the field again or closes the row.
pub fn done(rename: &Rename) -> Option<&'static str> {
    matches!(rename.ended(), Some(Ended::Renamed)).then_some(DONE)
}

/// Whether [`KEY`] opens the field: this computer's row is open and has the
/// cursor, Callosum has named the computer, and no rename is on its way.
pub fn key_opens(key: &str, open: bool, picked: bool, held: &Computers) -> bool {
    key == KEY && open && picked && current(held).is_some() && held.rename.sending().is_none()
}

/// What renaming this computer, `fingerprint`, to `name` is to the input
/// gate: the press authorizes this name, for this computer, once.
pub fn operation(fingerprint: &str, name: &str) -> Operation {
    Operation {
        kind: Op::CallosumRename.name(),
        target: fingerprint.to_owned(),
        choice: name.to_owned(),
    }
}
