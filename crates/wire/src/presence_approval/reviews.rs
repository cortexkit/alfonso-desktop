use super::review_answers::ReviewAttempts;
use super::*;
use crate::{
    approval_registration::{PairingIdentity, PairingStamp},
    operator_review::{ReviewDeadline, ReviewDeadlines, ReviewFacts, ReviewIdentity},
    wire::paired_approval::presence::FullNotice,
};

/// A checked opening of one review, not permission to send an answer. The
/// answer path must check it again after a press and after system verification.
#[derive(Clone)]
pub struct ReviewAuthority {
    pub(super) watch: Watch,
    request_id: String,
    opening: Arc<()>,
    reply_route: Option<PresenceReplyRoute>,
}

impl ReviewAuthority {
    /// Only the event that opened this review supplies its return route.
    /// A replay can shorten the deadline but cannot replace that route.
    pub fn reply_route(&self) -> Option<&PresenceReplyRoute> {
        self.reply_route.as_ref()
    }
}

impl PartialEq for ReviewAuthority {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.opening, &other.opening)
    }
}

impl Eq for ReviewAuthority {}

pub struct ReviewRow<'a> {
    pub computer: &'a str,
    pub facts: &'a ReviewFacts,
    pub request_ref: Option<&'a str>,
    pub deadline: ReviewDeadline,
    pub availability: Availability,
    pub authority: Option<&'a ReviewAuthority>,
    pub answer_status: Option<ReviewAnswerStatus>,
    pub(super) opening: &'a ReviewAuthority,
    pub(super) stamp: &'a PairingStamp,
}

pub enum ReviewChange {
    Opened,
    Replayed,
    Ambiguous,
    /// A new verified full notice collided with another claim on its id.
    FullCollision,
    Ignored,
    Ended {
        identities: Vec<ReviewIdentity>,
        reason: EndReason,
    },
}

#[derive(Default)]
pub struct WatchUpdate {
    pub short_exit: Option<Exit>,
    pub review: Option<ReviewChange>,
    pub outcome: Option<AnswerOutcome>,
}

#[derive(Default)]
pub(super) struct Reviews {
    // The owner clears a peer's slots whenever its watch ends or is replaced.
    slots: HashMap<String, HashMap<String, Slot>>,
    pub(super) deadlines: ReviewDeadlines,
    pub(super) answers: ReviewAttempts,
}

enum Slot {
    Short(ShortClaim),
    Full(Box<ReviewEntry>),
    Ambiguous(Vec<Claim>),
    Closed,
}

struct ShortClaim {
    reference: Option<String>,
    expires_at_ms: u64,
}

enum Claim {
    Short(ShortClaim),
    Full(FullClaim),
}

#[derive(PartialEq, Eq)]
struct FullClaim {
    identity: ReviewIdentity,
    reference: Option<String>,
}

struct ReviewEntry {
    facts: ReviewFacts,
    reference: Option<String>,
    pairing: PairingFacts,
    stamp: PairingStamp,
    binding: Option<PresenceBinding>,
    authority: ReviewAuthority,
}

impl ReviewEntry {
    fn claim(&self) -> FullClaim {
        FullClaim {
            identity: self.facts.identity().clone(),
            reference: self.reference.clone(),
        }
    }

    fn availability(
        &self,
        registration: &Registration,
        now: Instant,
        deadline: ReviewDeadline,
    ) -> Availability {
        if deadline.is_expired(now) {
            return Availability::Expired;
        }
        let computer = &self.authority.watch.computer;
        if registration
            .pairing_identity(computer)
            .is_none_or(|pairing| pairing.stamp() != &self.stamp)
        {
            return Availability::WrongFacts;
        }
        let Some(binding) = registration.presence_binding(computer) else {
            return Availability::SetupRequired;
        };
        if binding.facts.pairing != self.pairing {
            return Availability::WrongFacts;
        }
        if self.binding.as_ref() != Some(&binding) {
            return Availability::SetupRequired;
        }
        Availability::Answerable
    }

    fn row(
        &self,
        registration: &Registration,
        now: Instant,
        deadline: ReviewDeadline,
    ) -> ReviewRow<'_> {
        let availability = self.availability(registration, now, deadline);
        ReviewRow {
            computer: &self.authority.watch.computer,
            facts: &self.facts,
            request_ref: self.reference.as_deref(),
            deadline,
            availability,
            authority: (availability == Availability::Answerable).then_some(&self.authority),
            answer_status: None,
            opening: &self.authority,
            stamp: &self.stamp,
        }
    }
}

impl Slot {
    fn expired(&self, deadlines: &ReviewDeadlines, now_ms: u64, now: Option<Instant>) -> bool {
        let review_expired =
            |id| now.is_some_and(|now| deadlines.get(id).is_some_and(|at| at.is_expired(now)));
        match self {
            Self::Short(claim) => now_ms >= claim.expires_at_ms,
            Self::Full(entry) => review_expired(entry.facts.identity()),
            Self::Ambiguous(claims) => claims.iter().all(|claim| match claim {
                Claim::Short(claim) => now_ms >= claim.expires_at_ms,
                Claim::Full(claim) => review_expired(&claim.identity),
            }),
            Self::Closed => false,
        }
    }
}

impl Reviews {
    pub(super) fn forget_watch(&mut self, computer: &str) {
        self.slots.remove(computer);
    }

    pub(super) fn blocks_short(&self, watch: &Watch, id: &str) -> bool {
        self.slots
            .get(&watch.computer)
            .and_then(|slots| slots.get(id))
            .is_some_and(|slot| !matches!(slot, Slot::Short(_)))
    }

    pub(super) fn expire(&mut self, now_on: impl Fn(&str) -> u64, now: Option<Instant>) {
        self.slots.retain(|computer, slots| {
            let now_ms = now_on(computer);
            slots.retain(|_, slot| !slot.expired(&self.deadlines, now_ms, now));
            !slots.is_empty()
        });
        if let Some(now) = now {
            self.answers.expire(&self.deadlines, now);
        }
    }

    pub(super) fn end(
        &mut self,
        watch: &Watch,
        id: &str,
        reference: Option<&str>,
        reason: &EndReason,
        full_end_shape: bool,
    ) -> Result<Option<ReviewChange>, MalformedNotice> {
        let Some(slot) = self
            .slots
            .get_mut(&watch.computer)
            .and_then(|slots| slots.get_mut(id))
        else {
            return Ok(None);
        };
        let matches_full = |claim: &FullClaim| claim.reference.as_deref() == reference;
        let (matched, unresolved) = match slot {
            Slot::Short(_) => return Ok(None),
            Slot::Closed => return Ok(Some(ReviewChange::Ignored)),
            Slot::Full(entry) => {
                if !full_end_shape || entry.reference.as_deref() != reference {
                    return Err(MalformedNotice);
                }
                (vec![entry.facts.identity().clone()], Vec::new())
            }
            Slot::Ambiguous(claims) => {
                let full: Vec<_> = claims
                    .iter()
                    .filter_map(|claim| match claim {
                        Claim::Full(full) => Some(full),
                        Claim::Short(_) => None,
                    })
                    .collect();
                let matched: Vec<_> = full
                    .iter()
                    .filter(|claim| matches_full(claim))
                    .map(|claim| claim.identity.clone())
                    .collect();
                if !full.is_empty() && (!full_end_shape || matched.is_empty()) {
                    return Err(MalformedNotice);
                }
                let unresolved = full
                    .iter()
                    .filter(|claim| !matches_full(claim))
                    .map(|claim| claim.identity.clone())
                    .collect();
                (matched, unresolved)
            }
        };
        if matches!(reason, EndReason::Unknown(_)) {
            return Err(MalformedNotice);
        }
        // An end of one contender closes the ambiguous slot, not the other
        // contenders' reviews on a later watch. Their time floors still apply.
        for id in &matched {
            if !unresolved.contains(id) {
                self.deadlines.end(id);
                self.answers.ended(id);
            }
        }
        *slot = Slot::Closed;
        Ok(Some(ReviewChange::Ended {
            identities: matched,
            reason: reason.clone(),
        }))
    }

    pub(super) fn end_without_open(
        &mut self,
        watch: &Watch,
        registration: &Registration,
        id: &str,
        reference: Option<&str>,
        reason: &EndReason,
        full_end_shape: bool,
    ) -> Result<Option<ReviewChange>, MalformedNotice> {
        if !watch.mode.reviews()
            || self
                .slots
                .get(&watch.computer)
                .is_some_and(|slots| slots.contains_key(id))
        {
            return Ok(None);
        }
        let Some(pairing) = registration.pairing_identity(&watch.computer) else {
            return Ok(None);
        };
        let Some(identity) =
            self.answers
                .ended_without_open(&watch.computer, pairing.stamp(), id, reference)
        else {
            return Ok(None);
        };
        if !full_end_shape || matches!(reason, EndReason::Unknown(_)) {
            return Err(MalformedNotice);
        }
        self.deadlines.end(&identity);
        self.answers.ended(&identity);
        self.slots
            .entry(watch.computer.clone())
            .or_default()
            .insert(id.into(), Slot::Closed);
        Ok(Some(ReviewChange::Ended {
            identities: vec![identity],
            reason: reason.clone(),
        }))
    }

    pub(super) fn answer_result(&mut self, watch: &Watch, identity: &ReviewIdentity) {
        self.deadlines.end(identity);
        self.answers.ended(identity);
        let slot = self
            .slots
            .entry(watch.computer.clone())
            .or_default()
            .entry(identity.request_id().into());
        // A replayed result may arrive before the first open on this watch.
        // It must not close a different review that reused the same id.
        if let std::collections::hash_map::Entry::Occupied(mut held) = slot
            && matches!(held.get(), Slot::Full(entry) if entry.facts.identity() == identity)
        {
            held.insert(Slot::Closed);
        }
    }
}

impl Rules {
    /// Drop expired review bodies while keeping their deadline floors, so a
    /// late replay cannot start the countdown again.
    pub fn expire_reviews(&mut self, now_on: impl Fn(&str) -> u64, now: Instant) {
        self.reviews.expire(now_on, Some(now));
    }

    pub fn review_rows<'a, 'r>(
        &'a self,
        registration: &'r Registration,
        now: Instant,
    ) -> impl Iterator<Item = ReviewRow<'a>> + use<'a, 'r> {
        self.reviews
            .slots
            .values()
            .flat_map(HashMap::values)
            .filter_map(move |slot| {
                let Slot::Full(entry) = slot else {
                    return None;
                };
                let deadline = self.reviews.deadlines.get(entry.facts.identity())?;
                if deadline.is_expired(now) {
                    return None;
                }
                let mut row = entry.row(registration, now, deadline);
                row.answer_status = self.reviews.answers.status(&row);
                if let Some(availability) = row.answer_status.and_then(ReviewAnswerStatus::blocks) {
                    row.availability = availability;
                    row.authority = None;
                }
                Some(row)
            })
    }

    /// Validate the original watch, opening, registration and effective deadline
    /// immediately before a gated answer or a pre-send continuation.
    pub fn review_for_answer(
        &self,
        authority: &ReviewAuthority,
        registration: &Registration,
        now: Instant,
    ) -> Option<(ReviewRow<'_>, &PresenceBinding)> {
        let (mut row, binding) = self.checked_review(authority, registration, now)?;
        row.answer_status = self.reviews.answers.status(&row);
        if row
            .answer_status
            .and_then(ReviewAnswerStatus::blocks)
            .is_some()
        {
            return None;
        }
        Some((row, binding))
    }

    /// Validated watch facts apart from the attempt's own reservation.
    pub(super) fn checked_review(
        &self,
        authority: &ReviewAuthority,
        registration: &Registration,
        now: Instant,
    ) -> Option<(ReviewRow<'_>, &PresenceBinding)> {
        let watch = &authority.watch;
        if !self.is_live(watch) {
            return None;
        }
        let Slot::Full(entry) = self
            .reviews
            .slots
            .get(&watch.computer)?
            .get(&authority.request_id)?
        else {
            return None;
        };
        if entry.authority != *authority {
            return None;
        }
        let deadline = self.reviews.deadlines.get(entry.facts.identity())?;
        let row = entry.row(registration, now, deadline);
        row.authority?;
        Some((row, entry.binding.as_ref()?))
    }

    /// The registration owner calls this on every intervening change for the
    /// pairing, including changes reverted before the next notice or UI poll.
    pub fn invalidate_review_registration(&mut self, computer: &str) {
        if let Some(slots) = self.reviews.slots.get_mut(computer) {
            for slot in slots.values_mut() {
                if let Slot::Full(entry) = slot {
                    entry.binding = None;
                    entry.authority.opening = Arc::new(());
                }
            }
        }
    }

    pub(super) fn conflict_short(&mut self, watch: &Watch, request_id: &str) {
        if let Some(entry) = self.entry_mut(&watch.computer, request_id)
            && matches!(entry.phase, Phase::Open | Phase::Signing(_))
        {
            entry.phase = Phase::Conflicted;
        }
    }

    pub(super) fn correlate_short(
        &mut self,
        watch: &Watch,
        request: &PresenceRequest,
        reference: &Option<String>,
        now_ms: u64,
        now: Option<Instant>,
    ) -> Option<ReviewChange> {
        let slots = self
            .reviews
            .slots
            .entry(watch.computer.clone())
            .or_default();
        let id = &request.request_id;
        let incoming = ShortClaim {
            reference: reference.clone(),
            expires_at_ms: request.expires_at_ms,
        };
        match slots
            .remove(id)
            .filter(|slot| !slot.expired(&self.reviews.deadlines, now_ms, now))
        {
            None => {
                slots.insert(id.clone(), Slot::Short(incoming));
            }
            Some(Slot::Short(existing)) if existing.reference == incoming.reference => {
                slots.insert(id.clone(), Slot::Short(existing));
            }
            Some(Slot::Closed) => {
                slots.insert(id.clone(), Slot::Closed);
            }
            Some(slot) => {
                slots.insert(id.clone(), clash(slot, Claim::Short(incoming)).0);
                return Some(ReviewChange::Ambiguous);
            }
        }
        None
    }

    pub(super) fn review_open(
        &mut self,
        watch: &Watch,
        registration: &Registration,
        notice: FullNotice,
        receipt: ReceiptClock,
        reply_route: Option<PresenceReplyRoute>,
        (now_ms, now): (u64, Instant),
    ) -> Result<ReviewChange, MalformedNotice> {
        let pairing = registration
            .pairing_identity(&watch.computer)
            .filter(|pairing| pairing_matches(pairing, &notice.pairing))
            .ok_or(MalformedNotice)?;
        let binding = registration
            .presence_binding(&watch.computer)
            .filter(|binding| binding.facts.pairing == notice.pairing);
        let id = notice.facts.identity().request_id().to_owned();
        let slots = self
            .reviews
            .slots
            .entry(watch.computer.clone())
            .or_default();
        if matches!(slots.get(&id), Some(Slot::Closed)) {
            return Ok(ReviewChange::Ignored);
        }
        let deadline = self.reviews.deadlines.observe(&notice.facts, receipt);
        if deadline.is_expired(now) {
            return Ok(ReviewChange::Ignored);
        }
        let incoming = ReviewEntry {
            facts: notice.facts,
            reference: notice.request_ref,
            pairing: notice.pairing,
            stamp: pairing.stamp().clone(),
            binding,
            authority: ReviewAuthority {
                watch: watch.clone(),
                request_id: id.clone(),
                opening: Arc::new(()),
                reply_route,
            },
        };
        let (slot, change) = match slots
            .remove(&id)
            .filter(|slot| !slot.expired(&self.reviews.deadlines, now_ms, Some(now)))
        {
            None => (Slot::Full(Box::new(incoming)), ReviewChange::Opened),
            Some(Slot::Full(existing))
                if existing.facts.identity() == incoming.facts.identity()
                    && existing.reference == incoming.reference =>
            {
                if existing.stamp != incoming.stamp || existing.binding != incoming.binding {
                    (Slot::Full(Box::new(incoming)), ReviewChange::Opened)
                } else {
                    (Slot::Full(existing), ReviewChange::Replayed)
                }
            }
            Some(slot) => {
                let (slot, added) = clash(slot, Claim::Full(incoming.claim()));
                let change = if added {
                    ReviewChange::FullCollision
                } else {
                    ReviewChange::Replayed
                };
                (slot, change)
            }
        };
        slots.insert(id.clone(), slot);
        self.conflict_short(watch, &id);
        Ok(change)
    }
}

fn pairing_matches(current: &PairingIdentity, carried: &PairingFacts) -> bool {
    current.pairing_id() == carried.pairing_id
        && current.remote_static_key() == carried.computer
        && current.device_fingerprint() == carried.device_fingerprint
}

pub(super) fn matches_current_pairing(
    registration: &Registration,
    watch: &Watch,
    carried: &PairingFacts,
) -> bool {
    registration
        .pairing_identity(&watch.computer)
        .is_some_and(|pairing| pairing_matches(&pairing, carried))
}

fn clash(existing: Slot, incoming: Claim) -> (Slot, bool) {
    let mut claims = match existing {
        Slot::Short(short) => vec![Claim::Short(short)],
        Slot::Full(full) => vec![Claim::Full(full.claim())],
        Slot::Ambiguous(claims) => claims,
        Slot::Closed => return (Slot::Closed, false),
    };
    if let Some(claim) = claims.iter_mut().find(|claim| match (&**claim, &incoming) {
        (Claim::Short(a), Claim::Short(b)) => a.reference == b.reference,
        (Claim::Full(a), Claim::Full(b)) => a == b,
        _ => false,
    }) {
        if let (Claim::Short(a), Claim::Short(b)) = (claim, incoming) {
            a.expires_at_ms = a.expires_at_ms.min(b.expires_at_ms);
        }
        (Slot::Ambiguous(claims), false)
    } else {
        claims.push(incoming);
        (Slot::Ambiguous(claims), true)
    }
}
