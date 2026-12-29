use std::ops::RangeInclusive;

use subc_client_rs::CallError;
use subc_control::config::ConfigFleetSubject;

use crate::{
    approval_registration::Rules,
    wire::{
        Request,
        setting_status::{
            PublishCause, PublishDisposition, RecordKey, StatusEvidence, decode_publish_reply,
        },
    },
};

use super::{
    super::CheckedRegistration, Cause, DispatchTicket, Identity, Outcome, Prepared, PublishHandoff,
    RegistrationObservation, RequestId, Resend, RetryProgress, Review, ReviewState, StatusPhase,
    StatusTicket, retry::RetryRead,
};

struct EpochDispatches {
    epoch: u64,
    // Each connection has its own epoch. Within it, every sequence in this
    // range was handed off, so a late success needs no stored ticket or body.
    sequences: RangeInclusive<u64>,
    awaiting: bool,
}

pub(super) struct Dispatched {
    pub(super) prepared: Box<Prepared>,
    approved: Option<Request>,
    epoch_dispatches: Option<EpochDispatches>,
    pub(super) observe_epoch: Option<u64>,
    observe_read: Option<StatusTicket>,
    pub(super) retry_read: Option<RetryRead>,
    pub(super) pair_epoch: Option<u64>,
    unknown: bool,
}

impl Dispatched {
    pub(super) fn new(prepared: Box<Prepared>, ticket: &DispatchTicket, request: Request) -> Self {
        let id = ticket.id();
        Self {
            prepared,
            approved: Some(request),
            epoch_dispatches: Some(EpochDispatches {
                epoch: id.epoch,
                sequences: id.sequence..=id.sequence,
                awaiting: true,
            }),
            observe_epoch: Some(id.epoch),
            observe_read: None,
            retry_read: None,
            pair_epoch: Some(id.epoch),
            unknown: false,
        }
    }

    pub(super) fn record_id(&self) -> &str {
        self.prepared.plan.record_key().id()
    }

    pub(super) fn state(&self) -> ReviewState<'_> {
        if !self.unknown {
            return ReviewState::InFlight;
        }
        let resend = if self.approved.is_some() {
            Resend::Held
        } else {
            Resend::Revoked
        };
        ReviewState::Unknown { resend }
    }

    pub(super) fn retry_progress(&self) -> Option<RetryProgress> {
        if self
            .retry_read
            .as_ref()
            .is_some_and(RetryRead::has_authorization)
        {
            return Some(RetryProgress::Checking);
        }
        // Once the first attempt is unanswered, only a retry can be awaiting
        // a dispatch reply. An observation read does not count as a send.
        (self.unknown
            && self
                .epoch_dispatches
                .as_ref()
                .is_some_and(|sent| sent.awaiting))
        .then_some(RetryProgress::Saving)
    }

    pub(super) fn revoke(&mut self) {
        self.approved = None;
        self.cancel_retry_press();
    }

    pub(super) fn observe_registration<'a>(
        &mut self,
        rules: &'a Rules,
        machine_id: Option<&str>,
    ) -> Option<CheckedRegistration<'a>> {
        let target = rules.local_evidence().target;
        let epoch = target.map(|target| target.epoch);
        let frozen = &self.prepared.frozen.registration;
        // Status can prove a write without an approval key or registration.
        // It still has to come from the computer that received the write.
        self.observe_epoch = target
            .filter(|target| {
                machine_id == Some(frozen.machine_id.as_str())
                    && target.computer == frozen.target_fingerprint
            })
            .map(|target| target.epoch);
        if self
            .observe_read
            .as_ref()
            .is_some_and(|ticket| Some(ticket.id().epoch) != epoch)
        {
            self.observe_read = None;
        }
        if self
            .retry_read
            .as_ref()
            .is_some_and(|read| Some(read.epoch()) != epoch)
        {
            self.retry_read = None;
        }
        if self.pair_epoch != epoch {
            self.pair_epoch = None;
        }
        if self
            .epoch_dispatches
            .as_ref()
            .is_some_and(|dispatches| Some(dispatches.epoch) != epoch)
            && let Some(dispatches) = self.epoch_dispatches.take()
        {
            self.unknown |= dispatches.awaiting;
        }
        match frozen.observe(rules, machine_id.unwrap_or_default()) {
            RegistrationObservation::Replaced => {
                self.revoke();
                None
            }
            RegistrationObservation::Unavailable => {
                self.cancel_retry_press();
                None
            }
            RegistrationObservation::Eligible(checked) => {
                if let Some(read) = &mut self.retry_read {
                    read.observe_version(checked.version());
                }
                Some(checked)
            }
        }
    }

    pub(super) fn can_retry(&self) -> bool {
        self.unknown
            && self.approved.is_some()
            && !self
                .epoch_dispatches
                .as_ref()
                .is_some_and(|dispatches| dispatches.awaiting)
    }

    pub(super) fn retry_handoff<Owner: Copy>(
        &mut self,
        identity: &Identity<Owner>,
        epoch: u64,
    ) -> PublishHandoff {
        let sequence = self.epoch_dispatches.as_ref().map_or(1, |dispatches| {
            debug_assert_eq!(dispatches.epoch, epoch);
            dispatches
                .sequences
                .end()
                .checked_add(1)
                .expect("dispatch sequences exhausted")
        });
        let ticket = DispatchTicket::new(
            RequestId {
                review: identity.id,
                epoch,
                sequence,
            },
            identity.revision,
            &self.prepared.frozen.registration.machine_id,
        );
        let dispatches = self.epoch_dispatches.get_or_insert(EpochDispatches {
            epoch,
            sequences: sequence..=sequence,
            awaiting: false,
        });
        dispatches.sequences = *dispatches.sequences.start()..=sequence;
        dispatches.awaiting = true;
        let request = self
            .approved
            .as_ref()
            .expect("approved request at retry handoff");
        PublishHandoff::new(ticket, request.clone())
    }

    fn correlated(&mut self, ticket: &DispatchTicket) -> Option<&mut EpochDispatches> {
        let id = ticket.id();
        let dispatches = self.epoch_dispatches.as_mut()?;
        (id.epoch == dispatches.epoch
            && dispatches.sequences.contains(&id.sequence)
            && ticket.machine_id() == self.prepared.frozen.registration.machine_id)
            .then_some(dispatches)
    }

    fn unanswered(&mut self, ticket: &DispatchTicket) -> bool {
        if let Some(dispatches) = self.correlated(ticket)
            && dispatches.awaiting
            && ticket.id().sequence == *dispatches.sequences.end()
        {
            dispatches.awaiting = false;
            self.unknown = true;
            return true;
        }
        false
    }

    fn start_observe<Owner: Copy>(
        &mut self,
        identity: &mut Identity<Owner>,
    ) -> Option<StatusTicket> {
        let epoch = self.observe_epoch?;
        if self.observe_read.is_some() {
            return None;
        }
        let ticket = identity.status(epoch, StatusPhase::Observe);
        self.observe_read = Some(ticket.clone());
        Some(ticket)
    }

    pub(super) fn check_status(&mut self, rows: Option<&[ConfigFleetSubject]>) -> StatusCheck {
        let prepared = &self.prepared;
        let key = prepared.plan.record_key();
        let edit = &prepared.frozen.edit;
        let Some(status) = rows.and_then(|rows| {
            StatusEvidence::from_status(rows, &edit.module_id, &edit.path, Some(key.id())).ok()
        }) else {
            return StatusCheck::Unreadable;
        };
        let subject = status.subject();
        if subject
            .and_then(|subject| subject.record(key.id()))
            .is_some_and(|record| record.key() == key)
        {
            return StatusCheck::Published(key.clone());
        }
        if subject != prepared.predecessor.as_ref() {
            self.revoke();
            StatusCheck::Incompatible
        } else {
            StatusCheck::Predecessor
        }
    }
}

pub(super) enum StatusCheck {
    Unreadable,
    Published(RecordKey),
    Incompatible,
    Predecessor,
}

impl<Owner: Copy + Eq> Review<Owner> {
    /// The transport timed out or lost its reply. A matching late publication
    /// on the same connection can still settle the review. Issue the returned
    /// unfiltered status read, if any, on the epoch named by its ticket.
    /// Deliver connection changes through `observe_registration` first.
    pub fn publish_unanswered(&mut self, ticket: &DispatchTicket) -> Option<StatusTicket> {
        if ticket.id().review == self.id()
            && ticket.revision() == self.identity.revision
            && let Outcome::Dispatched(dispatched) = &mut self.outcome
            && dispatched.unanswered(ticket)
        {
            return dispatched.start_observe(&mut self.identity);
        }
        None
    }

    /// Deliver the original response bytes (including the outer `result`
    /// member), or the call failure, with the ticket returned at handoff. An
    /// unknown outcome can issue an unfiltered status read just like a timeout.
    pub fn publish_finished(
        &mut self,
        ticket: &DispatchTicket,
        reply: Result<&[u8], CallError>,
    ) -> Option<StatusTicket> {
        if ticket.id().review != self.id() || ticket.revision() != self.identity.revision {
            return None;
        }
        let Outcome::Dispatched(dispatched) = &mut self.outcome else {
            return None;
        };
        let dispatches = dispatched.correlated(ticket)?;
        let awaiting = dispatches.awaiting && ticket.id().sequence == *dispatches.sequences.end();
        let key = dispatched.prepared.plan.record_key();
        let disposition = decode_publish_reply(key.id(), reply.as_ref().copied()).disposition();
        match disposition {
            PublishDisposition::Published => {
                let key = key.clone();
                self.record_publication(key);
            }
            PublishDisposition::Unknown if awaiting => return self.publish_unanswered(ticket),
            PublishDisposition::NotApprovable { cause } if awaiting => {
                if dispatched.unknown {
                    // This dispatch did not write. The earlier one may have,
                    // even if the latest answer rules out another attempt.
                    if !matches!(
                        cause,
                        PublishCause::HubUnavailable | PublishCause::NotSent(_)
                    ) {
                        dispatched.revoke();
                    }
                    dispatched.epoch_dispatches.as_mut().unwrap().awaiting = false;
                } else {
                    self.reject(match cause {
                        PublishCause::Stale => Cause::Stale,
                        PublishCause::RecordConflict => Cause::RecordConflict,
                        PublishCause::InvalidRequest => Cause::InvalidRequest,
                        PublishCause::OperatorRequired => Cause::OperatorRequired,
                        PublishCause::HubUnavailable => Cause::HubUnavailable,
                        PublishCause::NotSent(_) => Cause::NotSent(Box::new(reply.unwrap_err())),
                    });
                }
            }
            PublishDisposition::Unknown | PublishDisposition::NotApprovable { .. } => {}
        }
        None
    }

    /// Read unfiltered fleet status for a handed-off write without making
    /// another approval or requiring the original registration to be usable.
    pub fn observe(&mut self, rules: &Rules, machine_id: Option<&str>) -> Option<StatusTicket> {
        let Outcome::Dispatched(dispatched) = &mut self.outcome else {
            return None;
        };
        dispatched.observe_registration(rules, machine_id);
        dispatched.start_observe(&mut self.identity)
    }

    /// Return the filter actually sent and the decoded rows. A failed read or
    /// timeout (`None` for rows) retires the ticket without proving anything
    /// about the write.
    pub fn observe_finished(
        &mut self,
        ticket: &StatusTicket,
        actual_filter: Option<&str>,
        rows: Option<&[ConfigFleetSubject]>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) {
        let Outcome::Dispatched(dispatched) = &mut self.outcome else {
            return;
        };
        if dispatched.observe_read.as_ref() != Some(ticket) {
            return;
        }
        dispatched.observe_registration(rules, machine_id);
        dispatched.observe_read = None;
        if dispatched.observe_epoch == Some(ticket.id().epoch)
            && actual_filter.is_none()
            && let StatusCheck::Published(key) = dispatched.check_status(rows)
        {
            self.record_publication(key);
        }
    }

    pub(super) fn record_publication(&mut self, record_key: RecordKey) {
        self.refresh = None;
        self.outcome = Outcome::Published {
            record_key,
            revision: self.identity.revision,
        };
    }
}
