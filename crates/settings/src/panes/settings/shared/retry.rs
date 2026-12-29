use std::time::Instant;

use subc_control::config::ConfigFleetSubject;

use crate::{
    approval_registration::Rules,
    gate::{Gate, Operation},
};

use super::{
    Dispatched, Frozen, Outcome, PairReply, PairTicket, PublishHandoff, PublishPress, Review,
    StatusPhase, StatusTicket, press::publication_operation, replies::StatusCheck,
};

/// A pending step of an explicit Try again, separate from the outcome of
/// the earlier attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryProgress {
    Checking,
    Saving,
}

/// Answer to the retry's status read. The caller passes the owning window's
/// gate and the filter it actually sent. Missing rows mean failure or timeout,
/// not an empty status. `now` is the time of the prospective handoff.
pub struct RetryReply<'a, Owner> {
    pub owner: Owner,
    pub ticket: &'a StatusTicket,
    pub actual_filter: Option<&'a str>,
    pub rows: Option<&'a [ConfigFleetSubject]>,
    pub now: Instant,
}

pub(super) struct RetryRead {
    ticket: StatusTicket,
    authorization: Option<RetryAuthorization>,
}

struct RetryAuthorization {
    operation: Operation,
    version: u64,
}

impl RetryRead {
    pub(super) fn has_authorization(&self) -> bool {
        self.authorization.is_some()
    }

    pub(super) fn epoch(&self) -> u64 {
        self.ticket.id().epoch
    }

    pub(super) fn observe_version(&mut self, version: u64) {
        if self
            .authorization
            .as_ref()
            .is_some_and(|press| press.version != version)
        {
            self.authorization = None;
        }
    }
}

impl Dispatched {
    pub(super) fn cancel_retry_press(&mut self) {
        if let Some(read) = &mut self.retry_read {
            read.authorization = None;
        }
    }

    pub(super) fn pair_refresh_started(&mut self) {
        self.pair_epoch = None;
        self.cancel_retry_press();
    }

    pub(super) fn pair_refresh_finished(
        &mut self,
        ticket: &PairTicket,
        reply: Option<PairReply<'_>>,
    ) {
        if self.observe_epoch != Some(ticket.id().epoch) {
            return;
        }
        let Some(reply) = Frozen::current_pair(ticket, reply) else {
            return;
        };
        let frozen = &self.prepared.frozen;
        if frozen
            .reference
            .matches(reply.schema, &frozen.edit, reply.pair)
        {
            self.pair_epoch = Some(ticket.id().epoch);
        } else {
            self.revoke();
        }
    }
}

impl<Owner: Copy + Eq> Review<Owner> {
    /// Inspect retry progress without changing the publication outcome.
    /// After cancellation the pending read can still prove publication, but
    /// it cannot hand off another request or report `RetryProgress::Checking`.
    pub fn retry_progress(&self) -> Option<RetryProgress> {
        let Outcome::Dispatched(dispatched) = &self.outcome else {
            return None;
        };
        dispatched.retry_progress()
    }

    /// Whether a new press from the owner can reach the retry input gate.
    /// A cancelled press does not end its read: that answer can still prove
    /// publication, and must settle before another retry press can be accepted.
    pub fn retry_ready(&self, rules: &Rules, machine_id: Option<&str>) -> bool {
        let Outcome::Dispatched(dispatched) = &self.outcome else {
            return false;
        };
        if self.refresh.is_some() || !dispatched.can_retry() || dispatched.retry_read.is_some() {
            return false;
        }
        let registration = &dispatched.prepared.frozen.registration;
        matches!(
            registration.observe(rules, machine_id.unwrap_or_default()),
            super::RegistrationObservation::Eligible(checked)
                if dispatched.pair_epoch == Some(checked.epoch())
        )
    }

    /// Cancel before any other authorization on the owning window's gate.
    /// The pending read can still prove publication or show a changed
    /// predecessor, but can no longer spend the gate or hand off a request.
    pub fn cancel_retry_press(&mut self) {
        if let Outcome::Dispatched(dispatched) = &mut self.outcome {
            dispatched.cancel_retry_press();
        }
    }

    /// Authorize one retry, then ask for fresh, unfiltered fleet status. A
    /// read already outstanding must finish or time out before another press.
    pub fn retry(
        &mut self,
        input: PublishPress<Owner>,
        gate: &mut Gate,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<StatusTicket> {
        if input.owner != self.identity.owner || input.review != self.identity.id {
            return None;
        }
        let checked = self.update_registration(rules, machine_id)?;
        let Outcome::Dispatched(dispatched) = &mut self.outcome else {
            return None;
        };
        if self.refresh.is_some() || !dispatched.can_retry() || dispatched.retry_read.is_some() {
            return None;
        }
        let epoch = checked.epoch();
        if dispatched.pair_epoch != Some(epoch) {
            return None;
        }
        let id = self.identity.press_id(epoch);
        let operation =
            publication_operation(id, self.identity.revision, &dispatched.prepared, "retry");
        if gate
            .authorize(operation.clone(), input.press, input.now)
            .is_err()
        {
            self.identity.unpressed(id);
            return None;
        }
        let ticket = self.identity.status(epoch, StatusPhase::PostLoss);
        dispatched.retry_read = Some(RetryRead {
            ticket: ticket.clone(),
            authorization: Some(RetryAuthorization {
                operation,
                version: checked.version(),
            }),
        });
        Some(ticket)
    }

    /// Check exact publication proof before considering another send. Only
    /// the live, uncancelled press can spend the gate at the transport handoff.
    pub fn retry_finished(
        &mut self,
        reply: RetryReply<'_, Owner>,
        gate: &mut Gate,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<PublishHandoff> {
        if reply.owner != self.identity.owner {
            return None;
        }
        let Outcome::Dispatched(dispatched) = &mut self.outcome else {
            return None;
        };
        if dispatched.retry_read.as_ref().map(|read| &read.ticket) != Some(reply.ticket) {
            return None;
        }
        let checked = dispatched.observe_registration(rules, machine_id);
        let read = dispatched.retry_read.take()?;
        let epoch = read.epoch();
        if dispatched.observe_epoch != Some(epoch) || reply.actual_filter.is_some() {
            return None;
        }
        match dispatched.check_status(reply.rows) {
            StatusCheck::Published(key) => {
                self.record_publication(key);
                return None;
            }
            StatusCheck::Predecessor => {}
            StatusCheck::Incompatible | StatusCheck::Unreadable => return None,
        }
        let press = read.authorization?;
        let checked = checked?;
        if checked.epoch() != epoch
            || checked.version() != press.version
            || self.refresh.is_some()
            || dispatched.pair_epoch != Some(epoch)
            || !dispatched.can_retry()
        {
            return None;
        }
        gate.consume(&press.operation, reply.now).ok()?;
        let handoff = dispatched.retry_handoff(&self.identity, epoch);
        Some(self.accompanied(handoff))
    }
}
