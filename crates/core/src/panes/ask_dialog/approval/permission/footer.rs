//! The words of a permission review's footer around first-use approval
//! setup: what stands first among the answers, the typed confirmation shown
//! above them, the note beneath them, and the warning that stays at the
//! footer's end. The grant driver decides what may be offered and when; this
//! only words what it projected, so every state can be checked without a
//! window.

use crate::approval_registration::{LocalState, Permission};
use crate::panes::approval_key::{self as key, Observer};
use crate::panes::computer_check;
pub use crate::permission_words::LATER;
use crate::wire::consent::ON_YOUR_PHONE;

/// The answer that sets up approvals from Off.
pub const SET_UP: &str = key::SET_UP_APPROVALS;
/// The answer that renews permission approvals with the key the filing
/// computer already holds for this desktop.
pub const SET_UP_AGAIN: &str = "Set up again";
pub const SETTING_UP: &str = key::SETTING_UP;
pub const CHECK_AGAIN: &str = key::CHECK_AGAIN;
pub const CONFIRM: &str = key::CONFIRM;
pub const CANCEL: &str = key::CANCEL;
/// This computer's check can't show the whole request, or the whole typed
/// confirmation of setup, so nothing here can confirm it.
pub const CANNOT_FIT: &str = "This computer can\u{2019}t show the whole request when you verify it\u{2019}s you. Use another device to approve it.";

/// Where setup registers this desktop to approve the request: this
/// computer, or the paired computer that filed it, by the name it is shown
/// with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filed<'a> {
    Here,
    On(&'a str),
}

/// A registration status the review explains, read from this computer's own
/// registration or from the paired filing computer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Here(LocalState),
    Paired(Permission),
    /// The paired computer that asks has another key registered than the one
    /// this computer has, or, where `gone`, this computer has none.
    PairedKey {
        gone: bool,
    },
}

/// What the grant driver projected for setup on the review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State<'a> {
    /// The request can't be shown whole in this computer's check.
    CannotFit,
    /// Approvals are off on the filing computer: setup can start.
    SetUp,
    /// The filing computer no longer accepts permission approvals from the
    /// same key: Set up again can renew them.
    SetUpAgain,
    /// The registration is being read.
    Checking,
    /// Setup is under way.
    SettingUp,
    /// Set up again is under way.
    SettingUpAgain,
    /// This computer's approval key can't be used, and nothing here repairs
    /// it.
    KeyUnavailable,
    /// This computer has no key that can sign the answer, so only Decline is
    /// offered here.
    Phone,
    /// A status the review only explains.
    Explained(Status),
    /// A status a read-only Check again may resolve.
    Recheck(Status),
    /// Setup waits for its typed confirmation, which this review started.
    /// `whole` says whether the footer can show all of its words with the
    /// answers, or None before that has been measured.
    Typed { words: &'a str, whole: Option<bool> },
    /// Setup another view started waits for its typed confirmation there.
    Observer(Observer),
}

/// What stands first among the answers, numbered 1 unless it is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// Starts setup under these words. Its press runs this computer's check.
    SetUp(&'static str),
    /// Setup is under way: an inert line, spoken as the answer `of` that
    /// started it, then [`SETTING_UP`].
    Progress { of: &'static str },
    /// Reads where setup stands, and nothing else, so it runs no check.
    CheckAgain,
    /// Sends the typed confirmation shown above the answers. Its words name
    /// what is confirmed, so it carries no mark of this computer's check.
    Confirm,
}

/// A line beneath the answers: neutral, or a warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub words: String,
    pub warning: bool,
}

impl Note {
    fn neutral(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            warning: false,
        }
    }

    fn warning(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            warning: true,
        }
    }
}

/// The setup part of the footer. Decline, when offered, always follows as
/// answer 2.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub first: Option<First>,
    /// The typed confirmation's whole words, shown right above the answers
    /// only while Confirm is offered.
    pub challenge: Option<String>,
    /// Cancel follows the first answer, with no number key.
    pub cancel: bool,
    pub note: Option<Note>,
}

impl Setup {
    fn note(note: Note) -> Self {
        Self {
            note: Some(note),
            ..Self::default()
        }
    }
}

/// The footer for setup in `state`, on the computer `filed` names, in a
/// review whose granting answer is `grant` (Allow, or Keep).
pub fn setup(state: State<'_>, filed: Filed<'_>, grant: &str) -> Setup {
    let other = match filed {
        Filed::Here => None,
        Filed::On(name) => Some(name),
    };
    match state {
        State::CannotFit => Setup::note(Note::warning(CANNOT_FIT)),
        State::SetUp => Setup {
            first: Some(First::SetUp(SET_UP)),
            ..Setup::note(Note::neutral(first_use(filed, grant)))
        },
        State::SetUpAgain => Setup {
            first: Some(First::SetUp(SET_UP_AGAIN)),
            ..Setup::note(Note::warning(key::permissions_lost(
                other.unwrap_or_default(),
            )))
        },
        State::Checking => Setup::note(Note::neutral(key::READING)),
        State::SettingUp => Setup {
            first: Some(First::Progress { of: SET_UP }),
            ..Setup::note(Note::neutral(finish_setup()))
        },
        State::SettingUpAgain => Setup {
            first: Some(First::Progress { of: SET_UP_AGAIN }),
            ..Setup::note(Note::neutral(finish_setup()))
        },
        State::KeyUnavailable => Setup::note(Note::warning(key::KEY_UNAVAILABLE)),
        State::Phone => Setup::note(Note::neutral(ON_YOUR_PHONE)),
        State::Explained(status) => Setup::note(status_note(status, other)),
        State::Recheck(status) => Setup {
            first: Some(First::CheckAgain),
            ..Setup::note(status_note(status, other))
        },
        // A blank confirmation gives the person nothing to review, so it is
        // never offered either.
        State::Typed {
            words,
            whole: Some(true),
        } if !words.trim().is_empty() => Setup {
            first: Some(First::Confirm),
            challenge: Some(words.to_owned()),
            cancel: true,
            note: None,
        },
        // Until the footer has been measured, only Cancel stands.
        State::Typed { whole: None, .. } => Setup {
            cancel: true,
            ..Setup::default()
        },
        State::Typed { .. } => Setup {
            cancel: true,
            ..Setup::note(Note::warning(CANNOT_FIT))
        },
        State::Observer(observer) => Setup::note(Note::neutral(observer.words())),
    }
}

/// The note of a first-use setup: setup comes first, and the person still
/// answers the request afterwards with `grant`.
pub fn first_use(filed: Filed<'_>, grant: &str) -> String {
    match filed {
        Filed::Here => format!(
            "Set up approvals on this computer first. You\u{2019}ll still need to choose {grant}."
        ),
        Filed::On(other) => format!(
            "Set up approvals for {other} first. You\u{2019}ll still need to choose {grant}."
        ),
    }
}

/// The note while setup waits for this computer's check.
pub fn finish_setup() -> String {
    format!("{}.", computer_check::verify_to("finish setup"))
}

/// The paired filing computer `other` may or may not have applied setup:
/// its reply was lost.
pub fn reply_lost(other: &str) -> String {
    format!("{other} didn\u{2019}t confirm setup. Check before trying again.")
}

/// A status in the words the Computers page's approvals row uses for it,
/// except a paired setup whose reply was lost, and a computer that can keep
/// no key at all, which also says where to answer. A read under way is neutral;
/// everything else here is a warning.
fn status_note(status: Status, other: Option<&str>) -> Note {
    let other = other.unwrap_or_default();
    match status {
        Status::Here(LocalState::Reading) | Status::Paired(Permission::Reading) => {
            Note::neutral(key::READING)
        }
        // Neither a key store nor the vault: the request still has an answer.
        Status::Here(LocalState::NotServed) => {
            Note::warning(format!("{} {ON_YOUR_PHONE}", key::CHECK_UNAVAILABLE))
        }
        Status::Here(LocalState::DifferentKey) | Status::PairedKey { gone: false } => {
            Note::warning(key::again_in_computers(key::DIFFERENT_KEY))
        }
        Status::Here(LocalState::KeyGone) | Status::PairedKey { gone: true } => {
            Note::warning(key::again_in_computers(key::KEY_GONE))
        }
        Status::Here(state) => Note::warning(match state {
            LocalState::KeyUnavailable => key::KEY_UNAVAILABLE,
            LocalState::CheckUnavailable => key::CANT_CONFIRM_NOW,
            LocalState::Unconfirmed => key::HERE_UNCONFIRMED,
            _ => key::CHECK_FAILED,
        }),
        Status::Paired(permission) => Note::warning(match permission {
            Permission::Unverified => key::permissions_unverified(other),
            Permission::SetupUnconfirmed => reply_lost(other),
            Permission::TurnOffUnconfirmed => key::change_unconfirmed(other),
            Permission::KeyUnavailable => key::KEY_UNAVAILABLE.into(),
            Permission::Lost => key::permissions_lost(other),
            _ => key::CHECK_FAILED.into(),
        }),
    }
}

#[cfg(test)]
mod tests;
