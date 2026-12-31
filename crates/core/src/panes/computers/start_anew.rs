//! The Computers page's local identity warning and what one press comes to.

use crate::gate::Operation;
use crate::wire::start_anew::{Failure, IdentityError, KIND, Report, Started};

pub const OPEN: &str = "Start as a new computer…";
pub const QUESTION: &str = "Start as a new computer?";
pub const CONSEQUENCE: &str = "This computer gets a new identity. Every pairing on it ends, and your other devices have to be paired with it again. Nothing is deleted: the old data is kept in a folder.";
pub const CONFIRM: &str = "Start as a new computer";
pub const RESTORE: &str = "If you still have the vault’s data from before, put that back instead.";
pub const STARTED: &str = "This computer starts as a new one";
pub const NEXT: &str = "What to do next:";
/// A computer that can't replace the old pairing may still ask for it to be
/// removed before pairing again.
pub const STEPS: [&str; 2] = [
    "Sign in to your account again.",
    "Pair your phones and other computers again. If a computer says that this one is already paired, unpair the old entry there first.",
];
pub const RESTART: &str = "Restart Connected Devices to finish:";
pub const COMMAND: &str = "ck module restart callosum";
pub const DONE: &str = "Done";

pub fn issue_words(issue: IdentityError) -> (&'static str, &'static str) {
    match issue {
        IdentityError::Missing => (
            "This computer’s identity is gone",
            "Your phones and other computers know this computer by a secret key in the Credential Vault, and that key isn’t there any more. So no device can connect.",
        ),
        IdentityError::AnotherComputer => (
            "This computer has another computer’s identity",
            "Your phones and other computers know this computer by a secret key in the Credential Vault, and the vault holds the key of another computer. So no device can connect.",
        ),
    }
}

pub fn feedback(failure: &Failure) -> Option<&'static str> {
    match failure {
        Failure::Declined => Some("Nothing changed. Verify it’s you to start as a new computer."),
        Failure::ApprovalUnavailable => {
            Some("This computer can’t ask you to verify it’s you right now. Nothing changed.")
        }
        Failure::NotNeeded => None,
        Failure::Busy => Some("That’s already under way."),
        Failure::VaultUpgradeRequired => Some("Update the Credential Vault first."),
        Failure::VaultUnavailable => {
            Some("The Credential Vault isn’t available right now. Try again.")
        }
        Failure::VaultFull => {
            Some("The Credential Vault has no room to put the old identity aside.")
        }
        Failure::SaveFailed => Some(
            "Connected Devices couldn’t save what it needs to start as a new computer. Try again.",
        ),
        Failure::Refused => Some("That didn’t work. Try again."),
        Failure::Lost => Some("Alfonso doesn’t know whether that worked. It’s looking."),
    }
}

/// Changing the issue, replacing the process or losing the catalog invalidates
/// a question that was already open, even if the same words come back later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review {
    pub issue: IdentityError,
    pub epoch: u64,
    exited: Option<u64>,
    probed: Option<u64>,
    revision: u64,
}

impl Review {
    pub fn operation(self) -> Operation {
        Operation {
            kind: KIND,
            target: format!("this-computer:{}:{}", self.epoch, self.revision),
            choice: match self.issue {
                IdentityError::Missing => "identity_missing",
                IdentityError::AnotherComputer => "identity_of_another_computer",
            }
            .into(),
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Held {
    available: Option<Review>,
    revision: u64,
    step: Step,
}

#[derive(Default, Debug, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Sending(Review),
    Refused(Review, Failure),
    Reading {
        since: u64,
        failure: Failure,
    },
    Started {
        reply: Option<Started>,
        /// Keep the old process's report from bringing the button straight back.
        waiting: Option<Review>,
    },
}

pub enum Card<'a> {
    Issue {
        issue: IdentityError,
        line: Option<&'a str>,
    },
    Started(&'a Started),
}

impl Held {
    /// Called for each arrival, including the identical cached replies that
    /// keep the button from returning while the old process is still alive.
    pub fn observe(&mut self, local_catalog_epoch: Option<u64>, health: Option<Report>) -> bool {
        let current = local_catalog_epoch
            .zip(health)
            .and_then(|(epoch, report)| Some((epoch, report.issue?, report.exited)));
        let mut changed = self.available.map(|r| (r.epoch, r.issue, r.exited)) != current;
        if changed {
            self.revision += 1;
            self.available = current.map(|(epoch, issue, exited)| Review {
                epoch,
                issue,
                exited,
                probed: health.and_then(|report| report.probed),
                revision: self.revision,
            });
        }

        match &mut self.step {
            Step::Refused(review, _) if self.available != Some(*review) => {
                self.step = Step::Idle;
                changed = true;
            }
            Step::Reading { since, .. }
                if health
                    .and_then(|report| report.probed)
                    .is_some_and(|probe| probe > *since) =>
            {
                self.step = Step::Idle;
                changed = true;
            }
            Step::Started { reply, waiting } => {
                // A later probe alone isn't a restart: it may still be from
                // the process that sent the reply. A probe of the new process
                // can also arrive before the list of modules does.
                if waiting.is_some_and(|old| {
                    health.is_some_and(|report| {
                        (report.starting_anew && report.issue.is_none())
                            || report.exited > old.exited && report.exited > old.probed
                    })
                }) {
                    *waiting = None;
                    changed = true;
                    if let Some(reply) = reply {
                        reply.restart_needed = false;
                    }
                }
                if waiting.is_none() && (self.available.is_some() || reply.is_none()) {
                    self.step = Step::Idle;
                    changed = true;
                }
            }
            _ => {}
        }
        changed
    }

    pub fn review(&self) -> Option<Review> {
        match self.step {
            Step::Idle | Step::Refused(..) => self.available,
            _ => None,
        }
    }

    pub fn sending(&self) -> Option<Review> {
        match self.step {
            Step::Sending(review) => Some(review),
            _ => None,
        }
    }

    pub fn card(&self) -> Option<Card<'_>> {
        let line = match &self.step {
            Step::Started { reply, .. } => return reply.as_ref().map(Card::Started),
            Step::Reading {
                failure: Failure::NotNeeded,
                ..
            } => return None,
            Step::Refused(_, failure) | Step::Reading { failure, .. } => feedback(failure),
            _ => None,
        };
        Some(Card::Issue {
            issue: self.available?.issue,
            line,
        })
    }

    pub fn begin(&mut self, review: Review) -> bool {
        if self.review() != Some(review) {
            return false;
        }
        self.step = Step::Sending(review);
        true
    }

    pub fn answered(&mut self, review: Review, answer: Result<Started, Failure>, received: u64) {
        if self.step != Step::Sending(review) {
            return;
        }
        self.step = match answer {
            Ok(reply) => Step::Started {
                reply: Some(reply),
                waiting: Some(review),
            },
            Err(failure @ (Failure::Lost | Failure::NotNeeded)) => Step::Reading {
                since: received,
                failure,
            },
            Err(failure) if self.available == Some(review) => Step::Refused(review, failure),
            Err(_) => Step::Idle,
        };
    }

    pub fn done(&mut self) {
        if let Step::Started { reply, waiting } = &mut self.step {
            if reply.take().is_some_and(|reply| reply.restart_needed) {
                *waiting = None;
            }
            if waiting.is_none() {
                self.step = Step::Idle;
            }
        }
    }
}

#[cfg(test)]
mod tests;
