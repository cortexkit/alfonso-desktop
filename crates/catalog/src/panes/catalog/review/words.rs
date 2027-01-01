//! What the review dialog says around a review: while it is checked, after
//! the press that approves it, and when it can't be approved any more.
//!
//! The noun and the verb fit the package the person checks and the change
//! they chose: "Checking this skill and its packages…", "Nothing has been
//! updated." A service's own detail is never shown.

use super::Operation;
use crate::module_names;
use crate::wire::cloud_catalog::browse::Kind;
use crate::wire::projects::review::{Code, Incomplete, IncompleteCode, Subject};

/// The kind of package a dialog names, as a noun in a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noun {
    Skill,
    Flow,
    Persona,
    Plugin,
    MemoryPack,
    Ability,
    /// A kind the app has no word for.
    Package,
}

impl Noun {
    /// The noun for a package of the catalog's `kind`, before any review
    /// names one.
    pub fn of_catalog(kind: Kind) -> Self {
        match kind {
            Kind::Skill => Self::Skill,
            Kind::Flow => Self::Flow,
            Kind::Persona => Self::Persona,
            Kind::Plugin => Self::Plugin,
            Kind::MemoryProfile => Self::MemoryPack,
            Kind::Ability => Self::Ability,
            Kind::Other => Self::Package,
        }
    }

    /// The noun for a package of `kind` as a review names kinds
    /// (`skill`, `memory-profile`).
    pub fn of_review(kind: &str) -> Self {
        match kind {
            "skill" => Self::Skill,
            "flow" => Self::Flow,
            "persona" => Self::Persona,
            "plugin" => Self::Plugin,
            "memory-profile" => Self::MemoryPack,
            "ability" => Self::Ability,
            _ => Self::Package,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Flow => "automation",
            Self::Persona => "persona",
            Self::Plugin => "plugin",
            Self::MemoryPack => "memory pack",
            Self::Ability => "ability",
            Self::Package => "package",
        }
    }
}

/// The button that closes the dialog before anything is sent.
pub const CANCEL: &str = "Cancel";
/// The button that closes the dialog once the choice was sent: closing
/// never cancels it and never sends anything.
pub const CLOSE: &str = "Close";
/// The button that closes the dialog once the choice was saved.
pub const DONE: &str = "Done";
/// Asks the same thing again after it got no answer, or after a service it
/// needs couldn't take part: a new review, never the approval again.
pub const TRY_AGAIN: &str = "Try again";
/// Prepares a new review after the one shown can't be approved any more.
pub const REVIEW_AGAIN: &str = "Review again";
/// Reads how the approval that got no answer ended, by its own key.
pub const CHECK_STATUS: &str = "Check status";

/// What a computer whose Fonsos and Projects can't prepare reviews says.
pub const UNSUPPORTED: &str = "Update CortexKit on this computer to review packages.";
/// What the dialog says when the review holds something this Alfonso can't
/// show, so the person could approve what they never saw.
pub const APP_TOO_OLD: &str = "Update Alfonso to review this.";
/// What the dialog says when a module the packages need couldn't take part.
pub const SERVICE_UNAVAILABLE: &str = "A required service isn\u{2019}t available.";
/// What the dialog says when the request for a review got no answer.
pub const NO_ANSWER: &str = "Couldn\u{2019}t check the publisher.";
/// What a review says when the version installed now isn't known to be the
/// one the change was checked against.
pub const UNVERIFIED: &str = "Check the installed version before continuing.";
/// What a changed review says under what changed.
pub const REVISED: &str = "Check the revised list before continuing.";
/// What the dialog says while an approval is out, or while the service
/// says an approval of this review is still being saved. Not proof that it
/// was saved.
pub const SAVING: &str = "Saving your choice for your computers\u{2026}";
/// The quiet line under [`SAVING`].
pub const SAVING_ASIDE: &str = "You can close this window.";
/// What the dialog says when the approval's answer didn't come back, or
/// didn't say how it ended.
pub const LOST: &str = "We haven\u{2019}t heard back yet.";
/// The quiet line under [`LOST`].
pub const LOST_ASIDE: &str = "Check the status before trying again.";
/// What the dialog says when the service says the approval was refused.
pub const NOT_SAVED: &str = "Your choice wasn\u{2019}t saved.";
/// What the dialog says while another installation on the computer hasn't
/// become active yet.
pub const INSTALL_PENDING: &str =
    "Another installation hasn\u{2019}t finished yet. Try again once it has.";
/// What the dialog says when the service says the approval's key belongs
/// to another request.
pub const CONFLICT: &str = "We couldn\u{2019}t match this reply to your request.";

pub const THIS_COMPUTER: &str = "this computer";
pub const APPROVAL_CHECKING_VERSION: &str = "Checking this version…";
pub const APPROVAL_CHANGED: &str = "This review is out of date.";
pub const APPROVAL_NOT_SENT: &str = "Approval wasn’t sent.";
pub const APPROVAL_UNSUPPORTED: &str =
    "Update CortexKit on this computer to review local approvals.";
/// The quiet line under [`approval_unconfirmed`] while the computer the
/// approval went to can be asked: Check status only reads.
pub const APPROVAL_STATUS_ASIDE: &str = "Check the status without sending the approval again.";

/// `computer` at the start of a sentence: "This computer" for this one
/// when the directory gave it no name.
pub fn sentence_start(computer: &str) -> &str {
    if computer == THIS_COMPUTER {
        "This computer"
    } else {
        computer
    }
}

/// The heading of an approval's review ("Review for Workshop"), and of the
/// approval once it went out ("Approval for Workshop"). Each review covers
/// the one computer it names.
pub fn approval_heading(computer: &str, after_press: bool) -> String {
    if after_press {
        format!("Approval for {computer}")
    } else {
        format!("Review for {computer}")
    }
}

/// The button that approves the review for the one computer it names.
pub fn approve_on(computer: &str) -> String {
    format!("Approve for {computer}")
}

/// What an approval whose answer was lost says: the computer hasn't said
/// whether it was saved.
pub fn approval_unconfirmed(computer: &str) -> String {
    format!(
        "{} hasn\u{2019}t confirmed the result.",
        sentence_start(computer)
    )
}

/// The quiet line under [`APPROVAL_CHANGED`] when the computer the review
/// was for, or its connection, changed before the press: no version is
/// claimed to have changed.
pub const APPROVAL_TARGET_CHANGED_ASIDE: &str =
    "The computer or its connection changed. Nothing was approved.";

/// The quiet line under [`APPROVAL_CHANGED`]: the computer's list moved on
/// before the press, so nothing was sent.
pub fn approval_changed_aside(computer: &str) -> String {
    format!(
        "{} now lists a different version. Nothing was approved.",
        sentence_start(computer)
    )
}

pub fn approval_sent(computer: &str) -> String {
    if cfg!(target_os = "linux") {
        crate::panes::computer_check::WAITING.into()
    } else {
        format!("Waiting for you to verify it\u{2019}s you on {computer}…")
    }
}

pub fn approval_applying(computer: &str) -> String {
    format!("Saving approval on {computer}…")
}

pub fn approval_checking(computer: &str) -> String {
    format!("Checking approval on {computer}…")
}

pub fn approval_status_aside(computer: &str, verified: bool) -> String {
    if verified {
        format!("Check the status on {computer}.")
    } else {
        format!("Reconnect to {computer} to check the status.")
    }
}

pub fn approved_here(
    computer: &str,
    marked: &[crate::wire::projects::review::PackageRef],
) -> String {
    match marked {
        [release] => format!(
            "Approved {} {} for {computer}.",
            release.package, release.version
        ),
        releases => {
            use std::fmt::Write;
            let mut words = format!("Approved these versions for {computer}:");
            for release in releases {
                let _ = write!(words, "\n{} {}", release.package, release.version);
            }
            words
        }
    }
}

pub fn approval_not_needed(computer: &str) -> String {
    format!("This version no longer needs approval on {computer}.")
}

pub fn approval_local_only(computer: &str) -> String {
    format!("Open Alfonso Desktop on {computer} to approve this version.")
}

pub fn approval_refused(code: &Code, computer: &str) -> String {
    match code {
        Code::CallerForbidden { .. } => "You can’t approve this version here.".into(),
        Code::OperatorDeclined => format!("Verifying it’s you didn’t complete on {computer}."),
        Code::OperatorPresenceUnavailable
        | Code::OperatorPresenceBlocked
        | Code::OperatorTimedOut => {
            let subject = if computer == THIS_COMPUTER {
                "This computer"
            } else {
                computer
            };
            format!("{subject} couldn’t ask you to verify it’s you.")
        }
        Code::RequestKeyConflict => CONFLICT.into(),
        Code::ReviewExpired
        | Code::ReviewIncomplete
        | Code::ReviewTooLarge
        | Code::ConsumerContractViolation
        | Code::SourceUnknown
        | Code::SourceMismatch
        | Code::NotInReview
        | Code::ConsumerUnavailable
        | Code::AppTooOld => refused_because(code).unwrap_or_default().into(),
        _ => "This version couldn’t be approved.".into(),
    }
}

/// The dialog's heading while the review is checked.
pub fn opening_heading(operation: Operation) -> &'static str {
    match operation {
        Operation::Add => "Review installation",
        Operation::Update => "Review update",
        Operation::ApproveHere => "Review for this computer",
    }
}

/// The dialog's heading over a checked review: "Install this persona?".
pub fn review_heading(operation: Operation, noun: Noun) -> String {
    let verb = match operation {
        Operation::Add => "Install",
        Operation::Update => "Update",
        Operation::ApproveHere => return approval_heading(THIS_COMPUTER, false),
    };
    format!("{verb} this {}?", noun.word())
}

/// The dialog's heading once the approval was sent.
pub fn attempt_heading(operation: Operation) -> &'static str {
    match operation {
        Operation::Add => "Installation",
        Operation::Update => "Update",
        Operation::ApproveHere => "Approval for this computer",
    }
}

/// The line while the review is checked: "Checking this persona and its
/// packages…".
pub fn checking(noun: Noun) -> String {
    format!("Checking this {} and its packages\u{2026}", noun.word())
}

/// The quiet line while the review is checked.
pub fn nothing_yet(operation: Operation) -> &'static str {
    match operation {
        Operation::Add => "Nothing has been installed.",
        Operation::Update => "Nothing has been updated.",
        Operation::ApproveHere => APPROVAL_NOT_SENT,
    }
}

/// The quiet line when the request got no answer: nothing changed, and the
/// connection is the likely reason.
pub fn nothing_sent(operation: Operation) -> &'static str {
    match operation {
        Operation::Add => "Nothing was installed. Check your connection.",
        Operation::Update => "Nothing was updated. Check your connection.",
        Operation::ApproveHere => APPROVAL_NOT_SENT,
    }
}

/// The foot's hint for the key that approves the review: "Install" or
/// "Update". The button itself names the version.
pub fn confirm_hint(operation: Operation) -> &'static str {
    match operation {
        Operation::Add => "Install",
        Operation::Update => "Update",
        Operation::ApproveHere => "Approve",
    }
}

/// The button that approves the review: "Install", or "Update to 2.0.0".
pub fn confirm(operation: Operation, version: &str) -> String {
    match operation {
        Operation::Add => "Install".into(),
        Operation::Update => format!("Update to {version}"),
        Operation::ApproveHere => approve_on(THIS_COMPUTER),
    }
}

/// What a review prepared for a hiring proposal says, one an Alfonso (one
/// of the person's agents) made to hire another: "Review this persona on
/// the hiring proposal."
pub fn proposal(noun: Noun) -> String {
    format!("Review this {} on the hiring proposal.", noun.word())
}

/// The line once the choice was saved: "Version 1.0.0 is selected for your
/// computers." Saving is not proof that any computer has it ready yet;
/// each computer's own list says that.
pub fn selected(version: &str) -> String {
    format!("Version {version} is selected for your computers.")
}

pub(super) const INVALID_SERVICE_REVIEW: &str = "A service returned an invalid package review.";

/// Why the service refused an approval, in the words the dialog has for
/// that reason, when it has any. Under [`NOT_SAVED`].
pub fn refused_because(code: &Code) -> Option<&'static str> {
    Some(match code {
        Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch => "The review changed.",
        Code::ReviewExpired => super::EXPIRED,
        Code::ReviewIncomplete => super::NOT_CHECKED,
        Code::ReviewTooLarge => super::TOO_LARGE,
        Code::ConsumerContractViolation => INVALID_SERVICE_REVIEW,
        Code::SourceUnknown | Code::SourceMismatch | Code::NotInReview => super::MISMATCH,
        Code::ConsumerUnavailable => SERVICE_UNAVAILABLE,
        Code::ReviewBoundToProposal => super::PROPOSAL,
        Code::UnknownMethod => UNSUPPORTED,
        Code::AppTooOld => APP_TOO_OLD,
        // One installation at a time can wait to become active.
        Code::Unrecognized(code) if code == "install_review_pending" => INSTALL_PENDING,
        Code::ReviewApplying
        | Code::RequestKeyConflict
        | Code::ApprovalNotNeeded
        | Code::CallerForbidden { .. }
        | Code::OperatorDeclined
        | Code::OperatorPresenceUnavailable
        | Code::OperatorPresenceBlocked
        | Code::OperatorTimedOut
        | Code::InvalidParams
        | Code::Unrecognized(_) => return None,
    })
}

/// The most packages named under [`super::NOT_CHECKED`]; the rest are
/// counted on one more line.
pub const UNCHECKED_SHOWN: usize = 5;

/// The lines under [`super::NOT_CHECKED`]: one for each package version
/// the service says couldn't be checked, in the service's order, up to
/// [`UNCHECKED_SHOWN`], then "and 2 more". A package is named by its own
/// title when it is the release `subject` is of and its publisher gave it
/// one, else by its exact name; a module by the name the app shows for it.
/// Empty when the service named none.
pub fn unchecked(entries: &[Incomplete], subject: Option<&Subject>) -> Vec<String> {
    let mut lines: Vec<String> = entries
        .iter()
        .take(UNCHECKED_SHOWN)
        .map(|entry| unchecked_line(entry, subject))
        .collect();
    if entries.len() > UNCHECKED_SHOWN {
        lines.push(format!("and {} more", entries.len() - UNCHECKED_SHOWN));
    }
    lines
}

fn unchecked_line(entry: &Incomplete, subject: Option<&Subject>) -> String {
    let name = subject
        .filter(|subject| subject.name == entry.package && subject.version == entry.version)
        .and_then(|subject| subject.title.as_deref())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(&entry.package);
    let package = format!("{name} {}", entry.version);
    let module = entry.module_id.as_deref().map(module_names::label);
    match (&entry.code, module) {
        (IncompleteCode::CapabilityMissing, Some(module)) => format!(
            "{module} on this computer is too old to check {package}. Update {module}, then review again."
        ),
        (IncompleteCode::ModuleOff, Some(module)) => format!(
            "{module} is turned off on this computer, so {package} couldn\u{2019}t be checked."
        ),
        (IncompleteCode::ConsumerUnavailable, Some(module)) => {
            format!("{module} didn\u{2019}t answer about {package}. Review again in a moment.")
        }
        // These say why without naming a module, so they need none.
        (IncompleteCode::NoConsumer, _) => {
            format!("No module on this computer can run {package}.")
        }
        (IncompleteCode::DependentSkipped, _) => format!(
            "{package} wasn\u{2019}t checked because a package it needs couldn\u{2019}t be."
        ),
        (IncompleteCode::RoleNotProvided, _) => {
            format!("No module on this computer provides what {package} needs.")
        }
        // The service's code is in the log, written as the review was read.
        (IncompleteCode::Unrecognized(_), _) => format!("{package} couldn\u{2019}t be checked."),
        // A reason that belongs to a module, with no module named: the
        // failure was the computer's own, such as its list of modules
        // being unreadable.
        (
            IncompleteCode::CapabilityMissing
            | IncompleteCode::ModuleOff
            | IncompleteCode::ConsumerUnavailable,
            None,
        ) => format!("{package} couldn\u{2019}t be checked on this computer."),
    }
}
