//! The local card that asks once after this computer moves accounts.

use crate::gate::Operation;
use crate::wire::shared_permissions_use::{Answer, Failure, KIND, Report};

pub const PAUSED: &str = "Saved keys and permissions are paused here";
pub const DETAIL: &str = "This computer is in another account than before. Its Fonsos can’t use your saved keys, or the permissions for all your computers, until you allow it. Nothing was deleted.";
pub const ALLOW: &str = "Allow them here";
pub const ALLOWED: &str = "Your Fonsos can use them again";
pub const DONE: &str = super::start_anew::DONE;

pub fn pair_again(devices: &[String]) -> String {
    let names = devices
        .iter()
        .map(|name| match name.as_str() {
            "Unnamed device" => "a device without a name",
            name => name,
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "These devices belong to the old account. Pair them again once they’re in this one: {names}."
    )
}

fn feedback(failure: Failure) -> Option<&'static str> {
    use crate::wire::start_anew::Failure as Sibling;
    match failure {
        Failure::Declined => Some("Nothing changed."),
        Failure::Unavailable => super::start_anew::feedback(&Sibling::ApprovalUnavailable),
        Failure::Refused => super::start_anew::feedback(&Sibling::Refused),
        Failure::Lost => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Process {
    epoch: u64,
    exited: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review {
    process: Process,
    revision: u64,
}

impl Review {
    pub fn epoch(self) -> u64 {
        self.process.epoch
    }

    pub fn operation(self) -> Operation {
        Operation {
            kind: KIND,
            target: format!("this-computer:{}:{}", self.epoch(), self.revision),
            choice: "allow".into(),
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Held {
    offered: bool,
    process: Option<Process>,
    available: Option<Review>,
    revision: u64,
    step: Step,
}

#[derive(Default, Debug, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Sending(Review),
    Refused(Failure),
    Reading(u64),
    Allowed {
        devices: Vec<String>,
        waiting: Option<Review>,
    },
}

pub enum Card<'a> {
    Paused(Option<&'static str>),
    Allowed(&'a [String]),
}

impl Held {
    /// A new probe of the same process does not invalidate a button. Losing
    /// the cause or the service does, even if they both come back unchanged.
    pub fn observe(&mut self, local_catalog_epoch: Option<u64>, health: Option<Report>) -> bool {
        let offered = local_catalog_epoch.is_some();
        let offer_changed = self.offered != offered;
        self.offered = offered;
        let process = local_catalog_epoch
            .zip(health)
            .map(|(epoch, report)| Process {
                epoch,
                exited: report.exited,
            });
        let process_changed = self.process != process;
        self.process = process;
        let current = self
            .process
            .filter(|_| health.is_some_and(|report| report.work_not_confirmed));
        let changed = self.available.map(|review| review.process) != current;
        if changed {
            self.revision += 1;
            self.available = current.map(|process| Review {
                process,
                revision: self.revision,
            });
        }

        match &mut self.step {
            Step::Reading(since) => {
                if self.process.is_some()
                    && health
                        .and_then(|report| report.probed)
                        .is_some_and(|probe| probe > *since)
                {
                    self.step = Step::Idle;
                    return true;
                }
            }
            Step::Sending(_) if process_changed => {
                self.step = Step::Idle;
                return true;
            }
            Step::Refused(_) if changed => self.step = Step::Idle,
            Step::Allowed { devices, waiting }
                if waiting.is_some_and(|old| {
                    process
                        .is_some_and(|current| current != old.process || self.available.is_none())
                }) =>
            {
                // Once health stops reporting the old problem, don't hide a
                // later one. Keep the names from the reply until Done.
                *waiting = None;
                if devices.is_empty() {
                    self.step = Step::Idle;
                }
            }
            _ => {}
        }
        changed
            || (offer_changed
                && matches!(&self.step, Step::Allowed { devices, .. } if !devices.is_empty()))
    }

    pub fn review(&self) -> Option<Review> {
        match self.step {
            Step::Idle | Step::Refused(_) => self.available,
            _ => None,
        }
    }

    pub fn sending(&self) -> bool {
        matches!(self.step, Step::Sending(_))
    }

    pub fn card(&self) -> Option<Card<'_>> {
        let line = match &self.step {
            Step::Allowed { devices, .. } => {
                return (self.offered && !devices.is_empty()).then_some(Card::Allowed(devices));
            }
            Step::Refused(failure) => feedback(*failure),
            _ => None,
        };
        self.available.is_some().then_some(Card::Paused(line))
    }

    pub fn begin(&mut self, review: Review) -> bool {
        if self.review() != Some(review) {
            return false;
        }
        self.step = Step::Sending(review);
        true
    }

    pub fn answered(&mut self, review: Review, answer: Result<Answer, Failure>, received: u64) {
        if self.step != Step::Sending(review) {
            return;
        }
        self.step = match answer {
            Ok(answer) => {
                let devices = match answer {
                    Answer::Allowed(devices) => devices,
                    Answer::NothingToConfirm => Vec::new(),
                };
                let waiting = self.available.filter(|current| *current == review);
                if devices.is_empty() && waiting.is_none() {
                    Step::Idle
                } else {
                    Step::Allowed { devices, waiting }
                }
            }
            Err(Failure::Lost) => Step::Reading(received),
            Err(failure) if self.available == Some(review) => Step::Refused(failure),
            Err(_) => Step::Idle,
        };
    }

    pub fn done(&mut self) {
        if let Step::Allowed { devices, waiting } = &mut self.step {
            devices.clear();
            if waiting.is_none() {
                self.step = Step::Idle;
            }
        }
    }
}

#[cfg(test)]
mod tests;
