//! What the Flows place says of an attempt to install a version: a first
//! install that waits or was refused, and an update beside the version that
//! runs. How an attempt stands is read in [`crate::wire::flows`]; the words
//! for it are here, for the list, the details and the page that shows what
//! a Fonso is made of.

use crate::wire::flows::{Decline, FirstAttempt, KeyNeeded, KeyTarget, ResumeWait, Update};

use super::*;

/// Said of what Basal's facts can't settle, and of a flow that needs a look.
pub const NEEDS_ATTENTION: &str = "Needs attention";
const WAITING_FOR_APPROVAL: &str = "Waiting for approval";
const WAITING_FOR_KEYS: &str = "Waiting for key access";

/// The heading of a projected first install with neither a name nor a
/// purpose.
pub const UNNAMED: &str = "Automation";

/// The label of a key an attempt waits for, in the details.
pub const KEY_NEEDED: &str = "Key needed";

/// How a first install stands, as the details say it beside "State".
pub fn first_attempt_words(attempt: FirstAttempt) -> &'static str {
    match attempt {
        FirstAttempt::WaitingForApproval => WAITING_FOR_APPROVAL,
        FirstAttempt::WaitingForKeys => WAITING_FOR_KEYS,
        FirstAttempt::Declined(Decline::KeysEnded) => {
            "Not installed. Access to a required key ended or was refused."
        }
        FirstAttempt::Declined(Decline::KeysDeadlineElapsed) => {
            "Not installed. The time to get key access ran out."
        }
        FirstAttempt::NoVersion | FirstAttempt::Unclear => NEEDS_ATTENTION,
    }
}

/// What became of Resume after a restore, as the details say it beside
/// "Resume".
pub(super) fn resume_words(wait: ResumeWait) -> &'static str {
    match wait {
        ResumeWait::ForApproval => "Waits for your approval",
        ResumeWait::ForKey => "Waits for access to a saved key",
        ResumeWait::Declined => "Not approved. Resume asks again.",
        ResumeWait::Expired => "Not answered in time. Resume asks again.",
        ResumeWait::KeyNotGranted => "No access to its saved key. Resume asks again.",
    }
}

/// How an automation that waits for its Resume stands, in place of Paused.
/// One that waits for nothing any more is only paused.
pub(super) fn resume_state(wait: ResumeWait) -> Option<&'static str> {
    match wait {
        ResumeWait::ForApproval => Some(WAITING_FOR_APPROVAL),
        ResumeWait::ForKey => Some(WAITING_FOR_KEYS),
        ResumeWait::Declined | ResumeWait::Expired | ResumeWait::KeyNotGranted => None,
    }
}

/// How a first install stands, as its row in a list says it.
pub fn first_attempt_line(attempt: FirstAttempt) -> &'static str {
    match attempt {
        FirstAttempt::Declined(_) => "Not installed",
        other => first_attempt_words(other),
    }
}

/// How `flow`'s first install stands, when that comes before anything else
/// its row says, such as that its persona has it off: its attempt waits for
/// keys, was refused, or can't be made out. A request the person can still
/// answer, and a copy that merely lost its version, leave the rest its say.
pub fn unsettled(flow: &Flow) -> Option<FirstAttempt> {
    flow.first_attempt().filter(|attempt| {
        matches!(
            attempt,
            FirstAttempt::WaitingForKeys | FirstAttempt::Declined(_) | FirstAttempt::Unclear
        )
    })
}

/// Whether an attempt to install a version of `flow` waits for a key the
/// person has to add.
pub(super) fn waits_for_the_person(flow: &Flow) -> bool {
    flow.first_attempt() == Some(FirstAttempt::WaitingForKeys)
        || matches!(
            flow.update(),
            Some(Update::WaitingForKeys(_) | Update::NeedsVaultKey(_))
        )
}

pub(super) fn first_attempt_tone(attempt: FirstAttempt) -> Tone {
    match attempt {
        FirstAttempt::WaitingForApproval => Tone::Approval,
        FirstAttempt::WaitingForKeys => Tone::Muted,
        FirstAttempt::Declined(_) | FirstAttempt::NoVersion | FirstAttempt::Unclear => {
            Tone::Warning
        }
    }
}

/// What is said of an update beside the version that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateWords {
    /// Beside "Update" in the details.
    pub fact: String,
    /// Under the flow's row in a list.
    pub line: String,
}

/// What `flow`'s update says, if Basal says anything of one.
pub fn update_words(flow: &Flow) -> Option<UpdateWords> {
    let same = |words: String| UpdateWords {
        fact: words.clone(),
        line: words,
    };
    let refused = |fact: &str| UpdateWords {
        fact: fact.into(),
        line: "Update not installed".into(),
    };
    Some(match flow.update()? {
        Update::WaitingForApproval(version) => {
            same(format!("Version {version} is waiting for approval."))
        }
        Update::WaitingForKeys(version) => UpdateWords {
            fact: format!("Version {version} is waiting for key access."),
            line: "Update waiting for key access".into(),
        },
        Update::NeedsVaultKey(version) => {
            same(format!("Version {version} needs a key from the vault."))
        }
        Update::Declined(Decline::KeysEnded) => {
            refused("Update not installed. Access to a required key ended or was refused.")
        }
        Update::Declined(Decline::KeysDeadlineElapsed) => {
            refused("Update not installed. The time to get key access ran out.")
        }
        Update::Unclear => same(NEEDS_ATTENTION.into()),
    })
}

/// What a projected first install is called: a row that stands for the
/// attempt alone, for which Basal may have no name yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading<'a> {
    pub words: &'a str,
    /// The words are the flow's purpose, which is then not said again
    /// under them.
    pub is_purpose: bool,
}

/// The heading of a projected first install, and none for any other flow,
/// which keeps its own. A title that is missing, blank or the flow's own id
/// is no name: the purpose stands in for it, or else [`UNNAMED`].
pub fn projected_heading(flow: &Flow) -> Option<Heading<'_>> {
    if !flow.projected() {
        return None;
    }
    let title = flow.title.trim();
    if !title.is_empty() && title != flow.id.trim() {
        return Some(Heading {
            words: &flow.title,
            is_purpose: false,
        });
    }
    let purpose = flow.purpose.trim();
    Some(if purpose.is_empty() {
        Heading {
            words: UNNAMED,
            is_purpose: false,
        }
    } else {
        Heading {
            words: purpose,
            is_purpose: true,
        }
    })
}

/// The purpose the overview gives `flow`, unless its heading already says it.
pub fn purpose_below(flow: &Flow) -> Option<&str> {
    let used =
        named(flow).is_none() && projected_heading(flow).is_some_and(|heading| heading.is_purpose);
    purpose(flow).filter(|_| !used)
}

/// The words beside [`KEY_NEEDED`]: the provider's name, and the
/// connection's own name where that says more. `described` is the name the
/// vault gives the provider, once it was asked.
pub fn key_words(key: &KeyTarget, described: Option<&str>) -> String {
    let provider = described
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(
            || crate::analytics::provider_name(&key.provider),
            str::to_owned,
        );
    let own = key.name.as_deref().map(str::trim).unwrap_or_default();
    if own.is_empty() || own == key.provider || own == provider {
        provider
    } else {
        format!("{provider} · {own}")
    }
}

/// The details' line for a key an attempt waits for, which also says which
/// key it is.
pub fn key_fact(asked: KeyNeeded, described: Option<&str>) -> Fact {
    Fact {
        key: Some(asked.clone()),
        ..Fact::new(KEY_NEEDED, key_words(&asked.key, described))
    }
}
