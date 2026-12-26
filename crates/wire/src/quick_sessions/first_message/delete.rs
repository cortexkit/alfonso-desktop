use std::collections::{BTreeMap, BTreeSet};

use super::super::{Generation, OwnerKey, RetirementCause, RowKey, Sessions};
use crate::wire::quick_sessions::{self as wire, Failure, Refusal, RefusalCode, Request};
use subc_client_rs::CallError;

/// A reviewed deletion for the exact owner, row and current link. It cannot
/// be used after that link is lost or replaced, or after it was already used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletePress {
    row: RowKey,
    review: u64,
    attempt: Option<u64>,
}

/// The attribution of a delete call to its original owner, row and attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteTicket {
    row: RowKey,
    generation: Generation,
    attempt: u64,
    issued: u64,
}

impl DeleteTicket {
    /// The exact row address, including the routing owner.
    pub fn row(&self) -> &RowKey {
        &self.row
    }

    /// The link on which this call was issued.
    pub fn generation(&self) -> Generation {
        self.generation
    }
}

/// Why no delete write can be emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteBlock {
    /// The review was already used, replaced or withdrawn.
    StalePress,
    /// The owner's link cannot carry a write now.
    LinkUnavailable,
    /// The exact owner and ID do not name a known, unretired row.
    RowUnavailable,
    /// A delete attempt already owns this row.
    Pending,
    /// No current delete result allows a retry for this row.
    NotRetryable,
    /// The supplied key already belongs to an attempt on this owner.
    KeyUsed,
}

/// The state of an active delete attempt. Retirement ends the attempt without
/// emitting a second output beyond the rail's retirement event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteState {
    /// A write was emitted and its result is pending.
    Sending,
    /// The call did not reach the service. An explicit retry is allowed.
    NotSent,
    /// The call may have reached the service. An explicit retry is allowed.
    Ambiguous,
    /// The service has it and finishes it by itself. Nothing is to be sent
    /// again, and the row's retirement ends it.
    Continues,
}

impl DeleteState {
    /// Whether a press may send the same request again.
    fn is_retryable(self) -> bool {
        matches!(self, Self::NotSent | Self::Ambiguous)
    }
}

/// The result of an accepted delete reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteOutcome {
    /// The service refused the request and its key is spent.
    Refused(Refusal),
    /// The row is unchanged. An explicit retry is allowed.
    Retryable(DeleteState),
    /// The service finishes the delete by itself ([`DeleteState::Continues`]).
    Continues,
    /// A positive receipt retired the row; drain the rail's `Retired` event.
    Received,
}

#[derive(Debug)]
struct Attempt {
    number: u64,
    key: String,
    state: DeleteState,
    issued: Option<u64>,
}

#[derive(Debug, Default)]
pub(super) struct Deletes {
    attempts: BTreeMap<RowKey, Attempt>,
    reviews: BTreeMap<RowKey, u64>,
    bound: BTreeMap<OwnerKey, BTreeSet<String>>,
}

impl Deletes {
    pub(super) fn withdraw(&mut self, owner: &OwnerKey) {
        self.reviews.retain(|row, _| &row.owner != owner);
        for (row, attempt) in &mut self.attempts {
            if &row.owner == owner && attempt.issued.take().is_some() {
                attempt.state = DeleteState::Ambiguous;
            }
        }
    }

    pub(super) fn retire(&mut self, key: &RowKey) {
        self.attempts.remove(key);
        self.reviews.remove(key);
    }
}

impl Sessions {
    /// Whether a delete of this exact row is Sending or waiting for a retry.
    pub fn delete_state(&self, row: &RowKey) -> Option<DeleteState> {
        self.writes
            .deletes
            .attempts
            .get(row)
            .map(|attempt| attempt.state)
    }

    /// Open a confirmation for an initial delete without spending a key.
    pub fn review_delete(&mut self, row: &RowKey) -> Result<DeletePress, DeleteBlock> {
        self.delete_link(row)?;
        if self.delete_state(row).is_some() {
            return Err(DeleteBlock::Pending);
        }
        Ok(self.remember_delete_review(row, None))
    }

    /// Use the reviewed row once and bind the supplied key to this attempt.
    pub fn press_delete(
        &mut self,
        press: &DeletePress,
        request_key: &str,
    ) -> Result<(DeleteTicket, Request), DeleteBlock> {
        let generation = self.use_delete_review(press, false)?;
        if self.delete_state(&press.row).is_some() {
            return Err(DeleteBlock::Pending);
        }
        let row = &press.row;
        if self
            .writes
            .deletes
            .bound
            .get(&row.owner)
            .is_some_and(|keys| keys.contains(request_key))
        {
            return Err(DeleteBlock::KeyUsed);
        }
        let issued = self.issue();
        self.writes
            .deletes
            .bound
            .entry(row.owner.clone())
            .or_default()
            .insert(request_key.to_owned());
        self.writes.deletes.attempts.insert(
            row.clone(),
            Attempt {
                number: issued,
                key: request_key.to_owned(),
                state: DeleteState::Sending,
                issued: Some(issued),
            },
        );
        Ok((
            DeleteTicket {
                row: row.clone(),
                generation,
                attempt: issued,
                issued,
            },
            wire::delete(&row.id, request_key),
        ))
    }

    /// Review one retry of a NotSent or Ambiguous delete of this live row.
    pub fn review_delete_retry(&mut self, row: &RowKey) -> Result<DeletePress, DeleteBlock> {
        self.delete_link(row)?;
        let attempt = self
            .writes
            .deletes
            .attempts
            .get(row)
            .filter(|attempt| attempt.state.is_retryable())
            .ok_or(DeleteBlock::NotRetryable)?;
        Ok(self.remember_delete_review(row, Some(attempt.number)))
    }

    /// Revalidate the row and its reviewed attempt before emitting the same
    /// delete under a fresh ticket on the current link.
    pub fn press_delete_retry(
        &mut self,
        press: &DeletePress,
    ) -> Result<(DeleteTicket, Request), DeleteBlock> {
        let generation = self.use_delete_review(press, true)?;
        let issued = self.issue();
        let attempt = self
            .writes
            .deletes
            .attempts
            .get_mut(&press.row)
            .filter(|attempt| attempt.state.is_retryable() && Some(attempt.number) == press.attempt)
            .ok_or(DeleteBlock::NotRetryable)?;
        attempt.issued = Some(issued);
        attempt.state = DeleteState::Sending;
        Ok((
            DeleteTicket {
                row: press.row.clone(),
                generation,
                attempt: attempt.number,
                issued,
            },
            wire::delete(&press.row.id, &attempt.key),
        ))
    }

    /// Deliver a reply. Only a decoded positive receipt can retire its own
    /// still-active attempt across loss, replacement or a same-key retry.
    pub fn delete_reply(
        &mut self,
        ticket: &DeleteTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<DeleteOutcome> {
        let generation = self.usable_generation(&ticket.row.owner);
        let attempt = self.writes.deletes.attempts.get_mut(&ticket.row)?;
        if attempt.number != ticket.attempt {
            return None;
        }
        let result = wire::delete_outcome(call);
        if result.is_ok() {
            self.retire(
                &ticket.row.owner,
                vec![ticket.row.id.clone()],
                RetirementCause::DeleteReceipt,
            );
            return Some(DeleteOutcome::Received);
        }
        if generation != Some(ticket.generation) || attempt.issued != Some(ticket.issued) {
            return None;
        }
        attempt.issued = None;
        attempt.state = match result {
            Err(Failure::Refused(refusal)) if refusal.code == RefusalCode::SessionDeleteWaiting => {
                attempt.state = DeleteState::Continues;
                return Some(DeleteOutcome::Continues);
            }
            // It may have begun: only the same key finds that out.
            Err(Failure::Refused(refusal))
                if refusal.code == RefusalCode::SessionStoreUnavailable =>
            {
                DeleteState::Ambiguous
            }
            Err(Failure::Refused(refusal)) => {
                self.writes.deletes.retire(&ticket.row);
                return Some(DeleteOutcome::Refused(refusal));
            }
            Err(Failure::NotSent) => DeleteState::NotSent,
            Err(Failure::Ambiguous | Failure::Malformed) => DeleteState::Ambiguous,
            Ok(()) => unreachable!("positive receipt already handled"),
        };
        Some(DeleteOutcome::Retryable(attempt.state))
    }

    fn delete_link(&self, row: &RowKey) -> Result<Generation, DeleteBlock> {
        let generation = self
            .usable_generation(&row.owner)
            .ok_or(DeleteBlock::LinkUnavailable)?;
        self.row(row).ok_or(DeleteBlock::RowUnavailable)?;
        Ok(generation)
    }

    fn remember_delete_review(&mut self, row: &RowKey, attempt: Option<u64>) -> DeletePress {
        let review = self.issue();
        self.writes.deletes.reviews.insert(row.clone(), review);
        DeletePress {
            row: row.clone(),
            review,
            attempt,
        }
    }

    fn use_delete_review(
        &mut self,
        press: &DeletePress,
        retry: bool,
    ) -> Result<Generation, DeleteBlock> {
        if press.attempt.is_some() != retry
            || self.writes.deletes.reviews.get(&press.row) != Some(&press.review)
        {
            return Err(DeleteBlock::StalePress);
        }
        self.writes.deletes.reviews.remove(&press.row);
        self.delete_link(&press.row)
    }
}
