use std::sync::atomic::Ordering;

use super::{Approvals, Arc, AtomicU64, BTreeMap, Card, GrantObservations, ReadRoute, ReadStart};

/// A window may have requested a status check before the write finished
/// without a receipt. Order those events on one counter so a late reply
/// to that earlier check cannot authorize a retry.
#[derive(Clone)]
pub(crate) struct GrantClock(Arc<AtomicU64>);

#[derive(Clone)]
pub(crate) struct ReadStamp {
    origin: Arc<AtomicU64>,
    number: u64,
}

fn next(origin: &AtomicU64) -> u64 {
    // The counter only orders events. It does not publish their contents.
    origin
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .expect("consent read sequence exhausted")
        + 1
}

impl GrantClock {
    pub(crate) fn stamp(&self) -> ReadStamp {
        ReadStamp {
            origin: self.0.clone(),
            number: next(&self.0),
        }
    }
}

impl ReadStart {
    pub(crate) fn began_after(&self, stamp: &ReadStamp) -> bool {
        Arc::ptr_eq(&self.origin, &stamp.origin) && self.number > stamp.number
    }
}

/// Keep the latest checked deadline for each card on the computer that
/// issued it, not the device answering it.
/// This includes extensions that are already off screen by the next poll.
#[derive(Default)]
pub(super) struct Deadlines {
    by_computer: BTreeMap<String, Issued>,
}

/// The deadlines one computer issued, on its own clock.
#[derive(Default)]
struct Issued {
    by_card: BTreeMap<String, i64>,
    earliest: Option<i64>,
}

impl GrantObservations {
    pub(super) fn next_number(&self) -> u64 {
        next(&self.origin)
    }

    pub(super) fn remember_deadline(&mut self, route: &ReadRoute, card: &Card) {
        self.remember_carrier_deadline(route.connection.computer(), card);
    }

    pub(super) fn remember_carrier_deadline(&mut self, computer: &str, card: &Card) {
        let Some(deadline) = card.grant_deadline_ms() else {
            return;
        };
        let deadlines = self.deadlines.get_mut().unwrap();
        let issued = deadlines
            .by_computer
            .entry(computer.to_owned())
            .or_default();
        let high = issued.by_card.entry(card.id.clone()).or_insert(deadline);
        *high = (*high).max(deadline);
        // Extending the earliest deadline may cause one early scan, never
        // a late eviction. Recomputing it on every update would scan the list.
        issued.earliest = Some(issued.earliest.map_or(*high, |old| old.min(*high)));
    }
}

impl Approvals {
    pub(crate) fn grant_clock(&self) -> GrantClock {
        GrantClock(self.grant_observations.origin.clone())
    }

    pub(crate) fn grant_deadline_ms(&self, computer: &str, id: &str) -> Option<i64> {
        let deadlines = self.grant_observations.deadlines.lock().unwrap();
        deadlines
            .by_computer
            .get(computer)?
            .by_card
            .get(id)
            .copied()
    }

    /// Forgets the deadlines past by now, `now_ms` being this computer's
    /// clock. The rules borrow the card list for reading. Pruning must not mark
    /// the display changed or discard the ordering barriers for older reads.
    pub(crate) fn prune_grant_deadlines(&self, now_ms: i64) {
        let mut deadlines = self.grant_observations.deadlines.lock().unwrap();
        deadlines.by_computer.retain(|computer, issued| {
            let now_ms = self.clock_on(Some(computer)).their_time(now_ms);
            if issued.earliest.is_none_or(|first| now_ms < first) {
                return true;
            }
            issued.by_card.retain(|_, deadline| *deadline > now_ms);
            issued.earliest = issued.by_card.values().min().copied();
            !issued.by_card.is_empty()
        });
    }
}
