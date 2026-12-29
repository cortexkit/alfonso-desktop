//! One change to one tool, or one approval of several tools ([`Batch`]), as
//! the person pressed for it: the request that makes it, the input gate
//! operation the press authorises, how long the call waits, and the words
//! its result reads as.

use std::fmt::Write as _;
use std::time::Duration;

use subc_client_rs::{CallError, CallOptions};

use super::Choice;
use super::target::{Source, Target};
use crate::gate::Operation;
use crate::wire::connections::tools::{self as wire, Change, Refusal, Refused};
use crate::wire::{Op, Request};

/// A change the person may press for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Approve… in a held tool's review.
    Approve,
    TurnOff,
    /// Turn on…: an off tool comes back on, or back to waiting for approval.
    TurnOn,
    /// Save in the label editor, with the label chosen.
    Label(Choice),
}

/// How long a change's call waits for Service Connections' answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deadline {
    /// Service Connections asks this computer's own confirmation first and
    /// waits up to 290 seconds for it, so the call waits a little longer:
    /// given up sooner, a change the person is still confirming would be
    /// said to have failed.
    Confirmation,
    /// Every other call's wait.
    Ordinary,
}

/// The wait of a [`Deadline::Confirmation`] call.
pub const CONFIRMATION_WAIT: Duration = Duration::from_secs(300);

impl Deadline {
    pub fn options(self) -> CallOptions {
        match self {
            Self::Confirmation => CallOptions {
                timeout: CONFIRMATION_WAIT,
                ..crate::wire::call_options()
            },
            Self::Ordinary => crate::wire::call_options(),
        }
    }
}

/// One change to the tool `tool` of `target`, at the revision of the row
/// the person pressed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    pub target: Target,
    pub tool: String,
    /// The displayed revision: the one on the row pressed.
    pub revision: String,
    pub action: Action,
}

/// Appends `text` with its length before it, so no two lists of texts
/// written one after another read the same.
fn framed(into: &mut String, text: &str) {
    let _ = write!(into, "{}:{text}", text.len());
}

/// [`framed`] for a text that may be missing, which reads as `-`: a framed
/// text starts with a digit, so missing and empty stay apart.
fn framed_or_missing(into: &mut String, text: Option<&str>) {
    match text {
        Some(text) => framed(into, text),
        None => into.push('-'),
    }
}

/// Every value that says which target an operation is for, one after
/// another.
fn bound(target: &Target) -> String {
    let mut bound = String::new();
    framed(&mut bound, &target.package);
    match &target.source {
        Source::Catalog(version) => {
            framed(&mut bound, "catalog");
            framed(&mut bound, version);
        }
        Source::Added(name) => {
            framed(&mut bound, "added");
            framed(&mut bound, name);
        }
    }
    framed(&mut bound, &target.connection_id);
    framed_or_missing(&mut bound, target.url.as_deref());
    framed_or_missing(&mut bound, target.credential.as_deref());
    framed_or_missing(&mut bound, target.account.as_deref());
    framed_or_missing(&mut bound, target.identity.name.as_deref());
    framed_or_missing(&mut bound, target.identity.account.as_deref());
    bound
}

/// The choice an operation that approves names.
const APPROVE: &str = "approve";

impl Write {
    /// The request that makes the change. Only approving, switching on and
    /// labelling read only name the revision; switching off and the other
    /// labels leave it out.
    pub fn request(&self) -> Request {
        let id = self.target.connection_id.as_str();
        let revision = self.revision.as_str();
        let change = match self.action {
            Action::Approve => return wire::approve(id, [(self.tool.as_str(), revision)]),
            Action::TurnOff => Change::TurnOff,
            Action::TurnOn => Change::TurnOn { revision },
            Action::Label(Choice::Read) => Change::MarkRead { revision },
            Action::Label(Choice::Write) => Change::MarkWrite,
            Action::Label(Choice::Destructive) => Change::MarkDestructive,
        };
        wire::set(id, &self.tool, change)
    }

    /// How long the call waits: approving, switching on and labelling read
    /// only make Service Connections ask this computer's confirmation. So does
    /// labelling write, from the version after its 0.1.0 on, for a tool that
    /// counts as destructive now, because that lifts a restriction.
    pub fn deadline(&self) -> Deadline {
        match self.action {
            Action::Approve | Action::TurnOn | Action::Label(Choice::Read | Choice::Write) => {
                Deadline::Confirmation
            }
            Action::TurnOff | Action::Label(Choice::Destructive) => Deadline::Ordinary,
        }
    }

    /// The operation the press authorises: this change, to this tool of this
    /// target, at the revision shown. Every text is written with its length,
    /// so two different targets or tools never give the same operation.
    pub fn operation(&self) -> Operation {
        let mut bound = bound(&self.target);
        framed(&mut bound, &self.tool);
        framed(&mut bound, &self.revision);
        let (kind, choice) = match self.action {
            Action::Approve => (Op::ConnectionsToolsApprove, APPROVE),
            Action::TurnOff => (Op::ConnectionsToolsSet, "off"),
            Action::TurnOn => (Op::ConnectionsToolsSet, "on"),
            Action::Label(Choice::Read) => (Op::ConnectionsToolsSet, "label:read"),
            Action::Label(Choice::Write) => (Op::ConnectionsToolsSet, "label:write"),
            Action::Label(Choice::Destructive) => (Op::ConnectionsToolsSet, "label:destructive"),
        };
        Operation {
            kind: kind.name(),
            target: bound,
            choice: choice.into(),
        }
    }

    /// What the call came to: made only when Service Connections answers
    /// that it made exactly this change to exactly this tool.
    pub fn reply(&self, reply: Result<Vec<u8>, CallError>) -> Result<(), Refusal> {
        match self.action {
            Action::Approve => {
                wire::approve_reply([self.tool.as_str()], reply).map_err(|refused| refused.refusal)
            }
            _ => wire::set_reply(&self.tool, reply),
        }
    }
}

/// One approval of the held tools `tools` of `target`, each its name and the
/// revision shown, in the service's order. Service Connections approves all
/// of them or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub target: Target,
    pub tools: Vec<(String, String)>,
}

impl Batch {
    fn named(&self) -> impl Iterator<Item = (&str, &str)> {
        self.tools
            .iter()
            .map(|(name, revision)| (name.as_str(), revision.as_str()))
    }

    /// The one request that approves every tool.
    pub fn request(&self) -> Request {
        wire::approve(&self.target.connection_id, self.named())
    }

    /// As long as approving one tool waits: this computer asks the person
    /// once for all of them.
    pub fn deadline(&self) -> Deadline {
        Deadline::Confirmation
    }

    /// The one operation the press authorises: approving exactly these
    /// tools of this target at the revisions shown. It is written as an
    /// approval of one tool is, with a name and a revision for each tool.
    pub fn operation(&self) -> Operation {
        let mut bound = bound(&self.target);
        for (name, revision) in self.named() {
            framed(&mut bound, name);
            framed(&mut bound, revision);
        }
        Operation {
            kind: Op::ConnectionsToolsApprove.name(),
            target: bound,
            choice: APPROVE.into(),
        }
    }

    /// What the call came to: approved only when Service Connections answers
    /// that it approved exactly these tools.
    pub fn reply(&self, reply: Result<Vec<u8>, CallError>) -> Result<(), Refused> {
        wire::approve_reply(self.named().map(|(name, _)| name), reply)
    }
}

/// Why `action` wasn't made, or may not have been, in words for the person.
/// Nothing Service Connections wrote is repeated.
pub fn outcome_words(action: Action, refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Declined => "The change was declined.",
        Refusal::ConfirmationUnavailable => {
            "This computer couldn\u{2019}t ask you to verify it\u{2019}s you."
        }
        Refusal::RevisionChanged if action == Action::Approve => {
            "The tool changed during approval. Review the current version before approving it."
        }
        Refusal::RevisionChanged => {
            "The tool changed. Review the current version before trying again."
        }
        Refusal::UnknownTool | Refusal::NotHeld | Refusal::NotFromServer => {
            "This tool is no longer available as shown."
        }
        Refusal::ReturnsCredentials => super::RETURNS_CREDENTIALS,
        Refusal::InvalidRequest | Refusal::Other => {
            concat!(crate::module_name!(PLEXUS), " refused the change.")
        }
        Refusal::Unconfirmed => "The change couldn\u{2019}t be confirmed.",
    }
}

#[cfg(test)]
mod tests;
