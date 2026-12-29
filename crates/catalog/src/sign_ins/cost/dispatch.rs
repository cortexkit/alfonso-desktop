use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use super::{BalanceWork, ConnectionGeneration, Coordinator, EditRefusal, InventorySequence};
use super::{OpeningToken, ReadTicket};
use crate::wire::Request;
use crate::wire::connectors::cost::{
    Failure, Refusal, Setting, decode_edit_reply, refusal_sentence,
};

/// Permission to send the exact prepared request once.
#[must_use]
pub struct DispatchTicket {
    key: String,
    stamp: Arc<()>,
    request: Request,
}

impl fmt::Debug for DispatchTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DispatchTicket").finish_non_exhaustive()
    }
}

impl DispatchTicket {
    pub fn credential_key(&self) -> &str {
        &self.key
    }

    pub fn request(&self) -> &Request {
        &self.request
    }
}

pub enum EditDelivery<'a> {
    Delivered(&'a [u8]),
    NotDelivered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchOutcome {
    Acknowledged,
    MalformedOrMismatched,
    StaleName,
    Refused(Refusal),
    UnknownOutcome,
}

#[derive(Debug)]
#[must_use]
pub struct DispatchEffects {
    pub credential_key: String,
    pub outcome: DispatchOutcome,
    /// The vault's own sentence, for the one refusal it words itself.
    pub sentence: Option<String>,
    pub openings_ended: Vec<OpeningToken>,
    /// An inventory issued at or before this sequence cannot clear the barrier.
    pub barrier: Option<InventorySequence>,
    pub balance_invalidated: bool,
    pub balance_ticket: Option<ReadTicket>,
    pub reread_required: bool,
}

#[derive(Default)]
pub(super) struct Dispatches {
    flights: BTreeMap<String, Flight>,
    barriers: BTreeMap<String, InventorySequence>,
}

struct Flight {
    stamp: Arc<()>,
    /// The serial of the opening whose press sent the edit.
    opening: u64,
    /// Whether the edit named a synced key's versions.
    synced: bool,
    submitted: Setting,
}

impl Dispatches {
    pub(super) fn require_unbarred(&self, key: &str) -> Result<(), EditRefusal> {
        if self.barriers.contains_key(key) {
            return Err(EditRefusal::FreshInventoryRequired);
        }
        Ok(())
    }

    pub(super) fn begin(
        &mut self,
        key: String,
        (opening, synced): (u64, bool),
        submitted: Setting,
        request: Request,
    ) -> Result<DispatchTicket, EditRefusal> {
        self.require_unbarred(&key)?;
        let std::collections::btree_map::Entry::Vacant(slot) = self.flights.entry(key.clone())
        else {
            return Err(EditRefusal::FlightInProgress);
        };
        // The ticket keeps its stamp alive even after the flight ends, so it
        // cannot match a later flight (including from another coordinator).
        let stamp = Arc::new(());
        slot.insert(Flight {
            stamp: stamp.clone(),
            opening,
            synced,
            submitted,
        });
        Ok(DispatchTicket {
            key,
            stamp,
            request,
        })
    }

    pub(super) fn accept_inventory(&mut self, sequence: InventorySequence) {
        self.barriers.retain(|_, barrier| sequence <= *barrier);
    }
}

impl Coordinator {
    /// Reconcile one live dispatch; duplicate or retired tickets have no effect.
    pub fn complete_dispatch(
        &mut self,
        ticket: &DispatchTicket,
        now: u64,
        highest_issued_sequence: InventorySequence,
        delivery: EditDelivery<'_>,
    ) -> Option<DispatchEffects> {
        let key = ticket.credential_key();
        let flight = self.dispatches.flights.get(key)?;
        if !Arc::ptr_eq(&flight.stamp, &ticket.stamp) {
            return None;
        }
        let mut sentence = None;
        let outcome = match delivery {
            EditDelivery::Delivered(body) => match decode_edit_reply(body) {
                Ok(setting) if setting == flight.submitted => DispatchOutcome::Acknowledged,
                Ok(_) | Err(Failure::Unreadable) => DispatchOutcome::MalformedOrMismatched,
                Err(Failure::Refused(Refusal::NotFound)) => DispatchOutcome::StaleName,
                Err(Failure::Refused(refusal)) => {
                    if refusal == Refusal::SyncUpdateNeeded {
                        sentence = refusal_sentence(body);
                    }
                    DispatchOutcome::Refused(refusal)
                }
            },
            EditDelivery::NotDelivered => DispatchOutcome::UnknownOutcome,
        };
        // The vault knows another state of the key than the person saw, and
        // changed nothing. The opening that sent the edit stays, and the next
        // list says what the key is now.
        let moved_on = match outcome {
            DispatchOutcome::StaleName => flight.synced,
            DispatchOutcome::Refused(Refusal::StatementOutdated) => true,
            _ => false,
        };
        let sender = flight.opening;
        self.dispatches.flights.remove(key);
        self.editor.answered(sender, moved_on);
        let mut effects = self.reconcile(
            key.to_owned(),
            outcome,
            highest_issued_sequence,
            moved_on.then_some(sender),
        );
        effects.sentence = sentence;
        if effects.balance_invalidated
            && let BalanceWork::Read(ticket) = self.balances.work(now)
        {
            effects.balance_ticket = Some(ticket);
        }
        Some(effects)
    }

    /// Inventory from the previous connection no longer authorizes reads or
    /// edits, but its sequence mark and existing barriers survive. Dropped
    /// flights are reported in credential-key order.
    pub fn change_connection(
        &mut self,
        generation: ConnectionGeneration,
        highest_issued_sequence: InventorySequence,
    ) -> Vec<DispatchEffects> {
        if generation == self.generation {
            return Vec::new();
        }
        self.generation = generation;
        self.inventory_current = false;
        let dropped = std::mem::take(&mut self.dispatches.flights);
        let effects = dropped
            .into_keys()
            .map(|key| {
                self.reconcile(
                    key,
                    DispatchOutcome::UnknownOutcome,
                    highest_issued_sequence,
                    None,
                )
            })
            .collect();
        self.balances.retire();
        self.editor.retire();
        effects
    }

    fn reconcile(
        &mut self,
        key: String,
        outcome: DispatchOutcome,
        highest_issued_sequence: InventorySequence,
        waits: Option<u64>,
    ) -> DispatchEffects {
        let reread_required = !matches!(
            outcome,
            DispatchOutcome::Refused(Refusal::ApprovalDeclined | Refusal::ApprovalUnavailable)
        );
        let mut effects = DispatchEffects {
            credential_key: key,
            outcome,
            sentence: None,
            openings_ended: Vec::new(),
            barrier: None,
            balance_invalidated: false,
            balance_ticket: None,
            reread_required,
        };
        if reread_required {
            let key = &effects.credential_key;
            self.dispatches
                .barriers
                .insert(key.clone(), highest_issued_sequence);
            effects.barrier = Some(highest_issued_sequence);
            effects.openings_ended = self.editor.end_openings(key, waits);
            effects.balance_invalidated = self.balances.invalidate_key(key);
        }
        effects
    }
}
