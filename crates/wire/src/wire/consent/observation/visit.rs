use std::sync::{Arc, atomic::AtomicU64};

use super::super::grant_frame::PendingGrant;
use super::Approvals;

/// Identifies a card's filing and retirement history, even without a live connection.
pub struct GrantVisitMarker {
    origin: Arc<AtomicU64>,
    computer: Option<String>,
    id: String,
    retirement: u64,
    invalidated: u64,
}

impl PartialEq for GrantVisitMarker {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin)
            && self.computer == other.computer
            && self.id == other.id
            && self.retirement == other.retirement
            && self.invalidated == other.invalidated
    }
}

impl Eq for GrantVisitMarker {}

/// A moment among the reads of these approvals. A grant observed since was
/// shown again by a read that began after it.
pub struct GrantReadMark {
    origin: Arc<AtomicU64>,
    number: u64,
}

impl Approvals {
    pub fn grant_read_mark(&self) -> GrantReadMark {
        GrantReadMark {
            origin: self.grant_observations.origin.clone(),
            number: self.grant_observations.next_number(),
        }
    }

    /// Whether a read or a watch item that began after `mark` showed grant
    /// `id` still waiting, as the one displayed.
    pub fn grant_read_since(&self, id: &str, mark: &GrantReadMark) -> bool {
        Arc::ptr_eq(&self.grant_observations.origin, &mark.origin)
            && self
                .grant_observations
                .entry(self.computer_of(id), id)
                .is_some_and(|entry| entry.event > mark.number && entry.observation.is_some())
    }

    /// Decline still needs proof of which computer filed the request, even
    /// when the checked envelope contains no review that can be signed.
    /// `now_ms` is this computer's clock; the card is judged by its own
    /// computer's.
    pub fn can_verify_filing(&self, computer: Option<&str>, id: &str, now_ms: i64) -> bool {
        let now_ms = self.clock_on(computer).their_time(now_ms);
        self.held_on(id, computer)
            && matches!(
                self.cards[id].pending_grant(id, now_ms),
                Some(
                    PendingGrant::Reviewed(_)
                        | PendingGrant::Offered(_)
                        | PendingGrant::DeclineOnly { .. }
                )
            )
    }

    /// Whether a card is still eligible for review on this filing route,
    /// while this computer's clock says `now_ms`.
    pub fn grant_eligible(&self, computer: Option<&str>, id: &str, now_ms: i64) -> bool {
        let now_ms = self.clock_on(computer).their_time(now_ms);
        self.held_on(id, computer)
            && matches!(
                self.cards[id].pending_grant(id, now_ms),
                Some(PendingGrant::Reviewed(_) | PendingGrant::Offered(_))
            )
    }

    /// Captures only retirements that affect this filing and id, not read or clock ticks.
    pub fn grant_visit_marker(&self, computer: Option<&str>, id: &str) -> GrantVisitMarker {
        let observations = &self.grant_observations;
        GrantVisitMarker {
            origin: observations.origin.clone(),
            computer: computer.map(str::to_owned),
            id: id.to_owned(),
            retirement: observations
                .entry(computer, id)
                .map_or(0, |entry| entry.retirement),
            invalidated: observations
                .route(computer)
                .map_or(0, |route| route.invalidated),
        }
    }

    /// Retires the grant evidence of a lost connection without changing the displayed list.
    pub fn retire_grant_route(&mut self, computer: Option<&str>) {
        self.stamp_list_failure(computer);
    }
}
