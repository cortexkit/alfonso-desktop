//! A removal belongs to its operation id, not its dialog. A connection can
//! read the last decision again, but it never inherits the previous one's yes.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::account_login::Secret;
use crate::wire::device_removal::{
    self as wire, Call, Failure, Kind, Method, Phase, Reason, Refusal, Reply, Review, Start,
};

pub mod checklist;
pub mod words;

const DIALOG_READ: Duration = Duration::from_secs(2);
const ROW_READ: Duration = Duration::from_secs(15);

/// Everything that survives a restart. In particular, no saved press or
/// review can be used after relaunching the app.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Saved {
    pub id: String,
    pub target_fingerprint: String,
    pub kind: Kind,
    pub name: String,
    // The vault may not have answered or may not have known what was on it.
    pub check_id: Option<String>,
    pub ended: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    Starting,
    Restoring,
    StartUnanswered,
    StartRefused {
        failure: StartFailure,
        retry_at_ms: Option<i64>,
    },
    State {
        phase: Phase,
        update_required: bool,
    },
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartFailure {
    NotAuthorized,
    BadRequest,
    Refused(Reason, bool),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Request {
    Start,
    Read,
    Confirm,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    pub epoch: u64,
    number: u64,
    request: Request,
}

#[derive(Debug)]
pub struct Send {
    pub ticket: Ticket,
    pub call: Call,
}

/// This is the value captured by the button at draw. Its operation id alone
/// is not enough: another read can give a new review while the button is down.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Confirm {
    pub id: String,
    pub epoch: u64,
    pub review: Review,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cancel {
    pub id: String,
    pub epoch: u64,
}

#[derive(Default)]
pub struct Applied {
    pub browser: Option<Secret>,
    pub reread_devices: bool,
}

pub struct Flow {
    pub saved: Saved,
    pub step: Step,
    pub review_changed: bool,
    pub browser_failed: bool,
    pub after_review: bool,
    pub before_review: bool,
    start: Option<Start>,
    approved_browser: bool,
    pub retry_at_ms: Option<i64>,
    current: Option<u64>,
    reported_on: Option<u64>,
    last_review: Option<String>,
    flight: Option<Ticket>,
    serial: u64,
    last_read: Option<Instant>,
    waiting_for_write_readback: bool,
}

impl Flow {
    pub fn starting(saved: Saved, method: Method) -> Option<Self> {
        let input = Start {
            id: saved.id.clone(),
            target_fingerprint: saved.target_fingerprint.clone(),
            kind: saved.kind,
            method,
        };
        let mut flow = Self::restore(saved)?;
        flow.step = Step::Starting;
        flow.start = Some(input);
        Some(flow)
    }

    pub fn restore(saved: Saved) -> Option<Self> {
        if !wire::canonical_id(&saved.id) || !wire::canonical_id(&saved.target_fingerprint) {
            return None;
        }
        Some(Self {
            saved,
            step: Step::Restoring,
            review_changed: false,
            browser_failed: false,
            after_review: false,
            before_review: false,
            start: None,
            approved_browser: false,
            retry_at_ms: None,
            current: None,
            reported_on: None,
            last_review: None,
            flight: None,
            serial: 0,
            last_read: None,
            waiting_for_write_readback: false,
        })
    }

    pub fn connection(&mut self, epoch: Option<u64>) {
        if self.current != epoch {
            if self
                .flight
                .is_some_and(|ticket| ticket.request == Request::Start)
                && matches!(self.step, Step::Starting)
            {
                self.step = Step::StartUnanswered;
            }
            self.current = epoch;
            self.reported_on = None;
            self.flight = None;
            self.last_read = None;
        }
    }

    /// The caller has persisted `saved` and authorised either the first start
    /// or an exact retry. No read can call this method.
    pub fn start(&mut self, epoch: u64, offered: bool) -> Option<Send> {
        if !offered
            || self.current != Some(epoch)
            || self.flight.is_some()
            || !matches!(self.step, Step::Starting | Step::StartUnanswered)
        {
            return None;
        }
        let call = Call::Start(self.start.clone()?);
        self.step = Step::Starting;
        Some(self.send(epoch, Request::Start, call))
    }

    pub fn start_method(&self) -> Option<Method> {
        self.start.as_ref().map(|start| start.method)
    }

    /// Closing a dialog is not cancellation; it changes only the next read's time.
    /// A look-only window is never considered visible for these reads.
    pub fn next_read(&self, visible: bool, dialog: bool, now: Instant) -> Option<Instant> {
        // A lost start can still have a page to open. Only an explicit retry
        // of the same input can take that page; a read would discard it.
        if !visible
            || self.current.is_none()
            || self.flight.is_some()
            || !self.unfinished()
            || matches!(self.step, Step::StartUnanswered)
        {
            return None;
        }
        let interval = if dialog { DIALOG_READ } else { ROW_READ };
        Some(self.last_read.map_or(now, |last| last + interval))
    }

    pub fn read(&mut self, visible: bool, dialog: bool, now: Instant) -> Option<Send> {
        if self.next_read(visible, dialog, now)? > now {
            return None;
        }
        self.last_read = Some(now);
        Some(self.send(
            self.current?,
            Request::Read,
            Call::State {
                id: self.saved.id.clone(),
            },
        ))
    }

    pub fn confirm_drawn(&self, offered: bool, now_ms: i64) -> Option<Confirm> {
        let Step::State {
            phase:
                Phase::Review {
                    review: Some(review),
                    expires_at_ms,
                },
            ..
        } = &self.step
        else {
            return None;
        };
        let epoch = self.reported_on?;
        if !offered
            || self.current != Some(epoch)
            || self.writing()
            || self.waiting_for_write_readback
            || now_ms >= *expires_at_ms
            || words::linked_names(&review.reviewed, &self.saved.target_fingerprint).is_none()
        {
            return None;
        }
        Some(Confirm {
            id: self.saved.id.clone(),
            epoch,
            review: review.clone(),
        })
    }

    pub fn confirm(&mut self, drawn: &Confirm, offered: bool, now_ms: i64) -> Option<Send> {
        if self.confirm_drawn(offered, now_ms).as_ref() != Some(drawn) {
            return None;
        }
        Some(self.send(
            drawn.epoch,
            Request::Confirm,
            Call::Confirm {
                id: drawn.id.clone(),
                review: drawn.review.value.clone(),
            },
        ))
    }

    pub fn cancel_drawn(&self) -> Option<Cancel> {
        let epoch = match &self.step {
            Step::Starting
                if self
                    .flight
                    .is_some_and(|ticket| ticket.request == Request::Start) =>
            {
                self.current?
            }
            Step::State {
                phase: Phase::Starting | Phase::Browser { .. } | Phase::Review { .. },
                ..
            } => self.reported_on?,
            _ => return None,
        };
        if self.current != Some(epoch)
            || self.waiting_for_write_readback
            || self
                .flight
                .is_some_and(|ticket| matches!(ticket.request, Request::Cancel | Request::Confirm))
        {
            return None;
        }
        Some(Cancel {
            id: self.saved.id.clone(),
            epoch,
        })
    }

    pub fn cancel(&mut self, drawn: &Cancel) -> Option<Send> {
        if self.cancel_drawn().as_ref() != Some(drawn) {
            return None;
        }
        Some(self.send(
            drawn.epoch,
            Request::Cancel,
            Call::Cancel {
                id: drawn.id.clone(),
            },
        ))
    }

    pub fn unfinished(&self) -> bool {
        matches!(
            &self.step,
            Step::Starting
                | Step::Restoring
                | Step::StartUnanswered
                | Step::State {
                    phase: Phase::Starting
                        | Phase::Browser { .. }
                        | Phase::Review { .. }
                        | Phase::Confirming { .. }
                        | Phase::Removing(_),
                    ..
                }
        )
    }

    fn writing(&self) -> bool {
        self.flight
            .is_some_and(|ticket| ticket.request != Request::Read)
    }

    fn send(&mut self, epoch: u64, request: Request, call: Call) -> Send {
        self.serial += 1;
        let ticket = Ticket {
            epoch,
            number: self.serial,
            request,
        };
        self.flight = Some(ticket);
        Send { ticket, call }
    }

    /// Only a completion of the current request on the current connection
    /// can change the dialog or open the browser.
    pub fn apply(
        &mut self,
        ticket: Ticket,
        outcome: Result<Reply, Failure>,
        now: Instant,
        now_ms: i64,
    ) -> Applied {
        if self.current != Some(ticket.epoch) || self.flight != Some(ticket) {
            return Applied::default();
        }
        self.flight = None;
        if ticket.request != Request::Read {
            self.last_read = Some(now);
        }
        match outcome {
            Ok(reply)
                if reply.state.id == self.saved.id
                    && reply.state.target_fingerprint == self.saved.target_fingerprint
                    && reply.state.kind == self.saved.kind =>
            {
                self.accept(ticket, reply, now_ms)
            }
            Ok(_) => self.fail(ticket, Failure::Unreadable, now_ms),
            Err(error) => self.fail(ticket, error, now_ms),
        }
    }

    fn accept(&mut self, ticket: Ticket, reply: Reply, now_ms: i64) -> Applied {
        let phase = reply.state.phase;
        self.reported_on = Some(ticket.epoch);
        self.waiting_for_write_readback = false;
        match &phase {
            Phase::Starting
            | Phase::Browser {
                browser: wire::Browser::Waiting { .. },
                ..
            } => self.before_review = true,
            Phase::Browser {
                browser: wire::Browser::Checking,
                ..
            } => self.before_review = false,
            Phase::Review { review, .. } => {
                self.after_review = true;
                if let Some(review) = review {
                    if self
                        .last_review
                        .as_ref()
                        .is_some_and(|held| *held != review.value)
                    {
                        self.review_changed = true;
                    }
                    self.last_review = Some(review.value.clone());
                }
            }
            Phase::Confirming { .. } | Phase::Removing(_) => self.after_review = true,
            _ => {}
        }
        self.retry_at_ms = match &phase {
            Phase::Refused { retry_after_ms, .. } => when(now_ms, *retry_after_ms),
            _ => None,
        };
        let browser = if ticket.request == Request::Start
            && !self.approved_browser
            && matches!(
                &phase,
                Phase::Browser {
                    browser: wire::Browser::Waiting { .. },
                    ..
                }
            ) {
            self.approved_browser = true;
            self.browser_failed = reply.approval_url.is_none();
            reply.approval_url
        } else {
            None
        };
        self.step = Step::State {
            phase,
            update_required: reply.state.update_required,
        };
        let reread_devices = !self.unfinished() && !self.saved.ended;
        self.saved.ended = !self.unfinished();
        Applied {
            browser,
            reread_devices,
        }
    }

    fn fail(&mut self, ticket: Ticket, error: Failure, now_ms: i64) -> Applied {
        match (ticket.request, error) {
            (
                Request::Start,
                Failure::Refused(Refusal {
                    reason: Reason::RemovalInProgress,
                    id: Some(id),
                    ..
                }),
            ) => {
                self.saved.id = id;
                self.start = None;
                self.step = Step::Restoring;
                self.last_read = None;
            }
            (
                Request::Start,
                Failure::Refused(Refusal {
                    reason,
                    update_required,
                    retry_after_ms,
                    ..
                }),
            ) => {
                self.step = Step::StartRefused {
                    failure: StartFailure::Refused(reason, update_required),
                    retry_at_ms: when(now_ms, retry_after_ms),
                };
            }
            (Request::Start, Failure::NotAuthorized) => {
                self.step = Step::StartRefused {
                    failure: StartFailure::NotAuthorized,
                    retry_at_ms: None,
                };
            }
            (Request::Start, Failure::BadRequest) => {
                self.step = Step::StartRefused {
                    failure: StartFailure::BadRequest,
                    retry_at_ms: None,
                };
            }
            (Request::Start, Failure::Unanswered | Failure::Unreadable) => {
                self.step = Step::StartUnanswered;
                self.last_read = None;
            }
            (
                _,
                Failure::Refused(Refusal {
                    reason: Reason::NotFound,
                    ..
                }),
            ) => {
                // The original start may still be reaching Connected Devices.
                // A new press can only retry that same id while its input is held.
                self.step = if self.start.is_some()
                    && self.reported_on.is_none()
                    && matches!(self.step, Step::Starting | Step::StartUnanswered)
                {
                    Step::StartUnanswered
                } else {
                    Step::NotFound
                };
                self.waiting_for_write_readback = false;
            }
            (
                Request::Confirm,
                Failure::Refused(Refusal {
                    reason: Reason::ReviewChanged,
                    ..
                }),
            ) => {
                self.review_changed = true;
                if let Step::State {
                    phase: Phase::Review { review, .. },
                    ..
                } = &mut self.step
                {
                    *review = None;
                }
                self.last_read = None;
            }
            (Request::Cancel | Request::Confirm, _) => {
                self.last_read = None;
                self.waiting_for_write_readback = true;
            }
            // A failed read is not a newer report. Keep both the words and
            // the interval so a refusal cannot make a tight loop.
            (Request::Read, _) => {}
        }
        Applied {
            reread_devices: matches!(self.step, Step::NotFound),
            browser: None,
        }
    }

    pub fn keep(&self) -> bool {
        !matches!(
            self.step,
            Step::NotFound
                | Step::StartRefused { .. }
                | Step::State {
                    phase: Phase::Cancelled,
                    ..
                }
        )
    }
}

fn when(now_ms: i64, delay_ms: Option<u64>) -> Option<i64> {
    delay_ms.map(|delay| now_ms.saturating_add(i64::try_from(delay).unwrap_or(i64::MAX)))
}

#[cfg(test)]
mod tests;
