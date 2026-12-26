//! One sign-in for the app and the computer it runs on.
//!
//! The account service lets a sign-in in the app also add the first computer
//! an account ever has. So while this computer is in no account, the press
//! that starts the sign-in is for both. The computer goes first, by a run of
//! `ck` that gets the finished sign-in; the app's own request to join waits
//! for it, but never for long: whatever becomes of the computer, the app
//! joins.

use std::time::{Duration, Instant};

use crate::account_login::Standing;
use crate::gate::Operation;

use super::super::desktop::{Action, Joining, Way};
use super::super::remote::{Line, Tone};
use super::{Run, Step};

/// How long the app's own request to join waits for a program that says
/// nothing. The sign-in can be used for five minutes, so enough of them are
/// left for the app.
pub const WAIT: Duration = Duration::from_secs(60);

/// What the ways to sign in say while a sign-in is for this computer, too.
/// Which account it is for, and so whether that one had a computer before,
/// is known only afterwards.
pub const JOINS_TOO: &str =
    "This computer joins your account, too, if it\u{2019}s the first one in it.";

/// Whether a sign-in picked now also adds this computer: only where it is
/// known to be in no account, and nothing adds it already.
pub fn joins_too(joining: &Joining, here: Option<&Standing>, run: Option<&Run>) -> bool {
    matches!(joining, Joining::Choosing | Joining::HasAccount { .. })
        && here.is_some_and(Standing::can_join)
        && !run.is_some_and(Run::running)
}

/// [`JOINS_TOO`] as it stands under the ways to sign in.
pub fn sentence() -> Line {
    Line {
        words: JOINS_TOO.into(),
        tone: Tone::Soft,
    }
}

/// The one operation the press of a way authorises: the sign-in, and, where
/// [`JOINS_TOO`] stood beside it, adding this computer with it.
pub fn sign_in(way: Way, computer_too: bool) -> Option<Operation> {
    let mut operation = Action::Way(way).operation("")?;
    if computer_too {
        operation.choice = "account.sign_in_and_add_computer".into();
    }
    Some(operation)
}

/// The app's own request to join, waiting for its turn after this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    until: Instant,
    given: bool,
}

/// What follows from how the run stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Follows {
    /// The app asks to join now. It is said once.
    pub join: bool,
    /// The run is ended and forgotten, and the page shows what it shows
    /// without one.
    pub end_run: bool,
}

impl Turn {
    /// The turn of an app whose computer's run begins at `now`.
    pub fn after(now: Instant) -> Self {
        Self {
            until: now + WAIT,
            given: false,
        }
    }

    /// Looks at the run again, after each thing it said and once the wait is
    /// over.
    pub fn look(&mut self, run: &Run, now: Instant) -> Follows {
        let silent = run.step == Step::Asking;
        let join = !self.given && (!silent || now >= self.until);
        self.given |= join;
        Follows {
            join,
            end_run: match run.step {
                // The page the program names turns an emailed code away, so
                // the person isn't sent there.
                Step::Browser { .. } => run.way == Some(Way::Email),
                // A `ck` too old for this still knows the way with a second
                // sign-in, which the page offers without a run.
                Step::Outdated => true,
                _ => false,
            },
        }
    }
}

#[cfg(test)]
mod tests;
