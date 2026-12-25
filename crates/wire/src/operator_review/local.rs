//! Local review authority, separate from the SDK handles kept by the driver.

use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    time::Instant,
};

use subc_client_rs::{
    CallError, OperatorReviewAnswerOutcome, OperatorReviewDecision, OperatorReviewEndReason,
    ReviewWatchEvent,
};

use super::{ReceiptClock, ReviewDeadline, ReviewDeadlines, ReviewFacts, ReviewIdentity};

pub const CHECK_FAILED_MESSAGE: &str = "Verifying it’s you didn’t complete. You can try again.";

/// A subscription instance, even when the daemon reuses its wire watch number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalGeneration(u64);

/// Capture this with the drawn operation, not by looking up authority after a
/// press. The window must also check its opening, exposure, dwell and input gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalAuthority {
    generation: LocalGeneration,
    serial: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalStatus {
    Open,
    AwaitingReply,
    CheckFailed,
    CheckUnavailable,
    Confirmed,
    Declined,
    OutcomeUnknown,
    Expired,
}

impl LocalStatus {
    fn actionable(self) -> bool {
        matches!(
            self,
            Self::Open | Self::CheckFailed | Self::CheckUnavailable
        )
    }
}

#[derive(Debug)]
pub struct LocalReview<'a> {
    pub facts: &'a ReviewFacts,
    pub deadline: ReviewDeadline,
    pub generation: LocalGeneration,
    pub status: LocalStatus,
    pub authority: Option<LocalAuthority>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalWatchUpdate {
    Ignored,
    Staging,
    SnapshotReady,
    Opened,
    Ended,
    /// Retire the SDK subscription and reacquire a fresh snapshot.
    Refresh,
    /// Deliver the end for this ID and retire the whole SDK subscription.
    WithdrawnHere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalAnswerUpdate {
    Ignored,
    /// An old handoff finished; its result did not change the current row.
    Released,
    Applied,
    /// The current watch is no longer authoritative. Unsubscribe before reopening.
    Refresh,
}

/// Reservation made when handing an answer to the SDK, not while checking the press.
/// The driver answers on the original consumer and handle using this decision.
#[derive(Debug)]
pub struct LocalAttempt {
    identity: ReviewIdentity,
    authority: LocalAuthority,
    serial: u64,
    decision: OperatorReviewDecision,
}

impl LocalAttempt {
    pub fn identity(&self) -> &ReviewIdentity {
        &self.identity
    }

    pub fn generation(&self) -> LocalGeneration {
        self.authority.generation
    }

    pub fn decision(&self) -> OperatorReviewDecision {
        self.decision
    }
}

struct Row {
    facts: ReviewFacts,
    authority: LocalAuthority,
    status: LocalStatus,
}

enum Staged {
    Open(Box<Row>),
    Ended {
        reason: OperatorReviewEndReason,
        identity: Option<ReviewIdentity>,
    },
}

enum Phase {
    AwaitingBegin,
    Snapshot {
        watch: u64,
        count: u64,
        rows: HashMap<String, Staged>,
    },
    Live {
        watch: u64,
        rows: HashMap<String, Row>,
    },
}

struct Watch {
    generation: LocalGeneration,
    phase: Phase,
}

#[derive(Default)]
struct DeadlineHistory {
    identities: HashSet<ReviewIdentity>,
    // Keep this even when one digest ends: a repeated notice may end that
    // digest again, rather than the one remaining in the ledger.
    ambiguous_without_open: bool,
}

/// One local lifecycle for the driver, not one per window. Watch loss removes
/// all rows; a window can keep the facts of an already-open card for display.
#[derive(Default)]
pub struct LocalReviews {
    serial: u64,
    watch: Option<Watch>,
    deadlines: ReviewDeadlines,
    // An end notice names an ID, not a digest. Keep the index across watches
    // so an end without an open can clear an earlier deadline if its ID is unique.
    deadline_ids: HashMap<String, DeadlineHistory>,
    dispatched: HashMap<String, u64>,
}

fn next_serial(serial: &mut u64) -> u64 {
    *serial = serial
        .checked_add(1)
        .expect("local review serial exhausted");
    *serial
}

impl LocalReviews {
    /// Start a replacement only after retiring the previous SDK subscription.
    pub fn begin_watch(&mut self) -> LocalGeneration {
        let generation = LocalGeneration(next_serial(&mut self.serial));
        self.watch = Some(Watch {
            generation,
            phase: Phase::AwaitingBegin,
        });
        generation
    }

    /// Reconcile an already-open card against the rows only when this is true:
    /// missing from an incomplete snapshot is not the same as no longer open.
    pub fn snapshot_ready(&self) -> bool {
        self.watch
            .as_ref()
            .is_some_and(|watch| matches!(watch.phase, Phase::Live { .. }))
    }

    pub fn lose_watch(&mut self, generation: LocalGeneration) -> LocalWatchUpdate {
        if self.watch.as_ref().map(|watch| watch.generation) != Some(generation) {
            return LocalWatchUpdate::Ignored;
        }
        self.watch = None;
        LocalWatchUpdate::Refresh
    }

    /// Body parsing and canonical verification belong to the SDK. Check only
    /// sequence and snapshot accounting here, on events from that subscription.
    /// Sample `receipt` at delivery from the SDK, not when publishing to a window.
    pub fn event(
        &mut self,
        generation: LocalGeneration,
        event: &ReviewWatchEvent,
        receipt: ReceiptClock,
    ) -> LocalWatchUpdate {
        if self.watch.as_ref().map(|watch| watch.generation) != Some(generation) {
            return LocalWatchUpdate::Ignored;
        }
        match event {
            ReviewWatchEvent::SnapshotBegin { watch, count } => {
                let active = self.watch.as_mut().expect("generation matched");
                if !matches!(active.phase, Phase::AwaitingBegin) {
                    return self.lose_watch(generation);
                }
                active.phase = Phase::Snapshot {
                    watch: *watch,
                    count: *count,
                    rows: HashMap::new(),
                };
                LocalWatchUpdate::Staging
            }
            ReviewWatchEvent::Open(open) => {
                self.open(open.watch(), ReviewFacts::from_local(open), receipt)
            }
            ReviewWatchEvent::SnapshotEnd { watch } => self.finish_snapshot(*watch),
            ReviewWatchEvent::Ended {
                watch,
                request_id,
                reason,
            } => self.end(*watch, request_id, *reason),
            _ => self.lose_watch(generation),
        }
    }

    fn open(
        &mut self,
        wire_watch: u64,
        facts: ReviewFacts,
        receipt: ReceiptClock,
    ) -> LocalWatchUpdate {
        let active = self.watch.as_mut().expect("event has a current generation");
        let generation = active.generation;
        if !matches!(&active.phase, Phase::Snapshot { watch, .. } | Phase::Live { watch, .. } if *watch == wire_watch)
        {
            return self.lose_watch(generation);
        }
        let identity = facts.identity();
        let id = identity.request_id().to_owned();
        self.deadlines.observe(&facts, receipt);
        let history = self.deadline_ids.entry(id.clone()).or_default();
        history.identities.insert(identity.clone());
        history.ambiguous_without_open |= history.identities.len() > 1;
        let row = Row {
            facts,
            authority: LocalAuthority {
                generation,
                serial: next_serial(&mut self.serial),
            },
            status: LocalStatus::Open,
        };
        match &mut active.phase {
            Phase::Snapshot { count, rows, .. } if (rows.len() as u64) < *count => {
                if let Entry::Vacant(slot) = rows.entry(id) {
                    slot.insert(Staged::Open(Box::new(row)));
                    return LocalWatchUpdate::Staging;
                }
            }
            Phase::Live { rows, .. } => {
                if let Entry::Vacant(slot) = rows.entry(id) {
                    slot.insert(row);
                    return LocalWatchUpdate::Opened;
                }
            }
            _ => {}
        }
        self.lose_watch(generation)
    }

    fn finish_snapshot(&mut self, wire_watch: u64) -> LocalWatchUpdate {
        let active = self.watch.take().expect("event has a current generation");
        let Phase::Snapshot { watch, count, rows } = active.phase else {
            return LocalWatchUpdate::Refresh;
        };
        if watch != wire_watch || rows.len() as u64 != count {
            return LocalWatchUpdate::Refresh;
        }
        let mut live = HashMap::new();
        let mut withdrawn = false;
        for (id, slot) in rows {
            match slot {
                Staged::Open(row) => {
                    live.insert(id, *row);
                }
                Staged::Ended {
                    reason: OperatorReviewEndReason::WithdrawnHere,
                    ..
                } => withdrawn = true,
                Staged::Ended { identity, .. } => self.clear_deadline(&id, identity.as_ref()),
            }
        }
        if withdrawn {
            // The SDK revokes all handles from this watch, not just the ID
            // named by WithdrawnHere. Do not publish even a complete snapshot.
            return LocalWatchUpdate::Refresh;
        }
        self.watch = Some(Watch {
            generation: active.generation,
            phase: Phase::Live { watch, rows: live },
        });
        LocalWatchUpdate::SnapshotReady
    }

    fn end(
        &mut self,
        wire_watch: u64,
        id: &str,
        reason: OperatorReviewEndReason,
    ) -> LocalWatchUpdate {
        let active = self.watch.as_mut().expect("event has a current generation");
        let generation = active.generation;
        match &mut active.phase {
            Phase::Snapshot { watch, count, rows } if *watch == wire_watch => {
                if let Some(slot) = rows.get_mut(id) {
                    let Staged::Open(row) = slot else {
                        return self.lose_watch(generation);
                    };
                    // This is the same resolved request, not a second one.
                    *slot = Staged::Ended {
                        reason,
                        identity: Some(row.facts.identity().clone()),
                    };
                    return LocalWatchUpdate::Staging;
                }
                if (rows.len() as u64) < *count {
                    rows.insert(
                        id.into(),
                        Staged::Ended {
                            reason,
                            identity: None,
                        },
                    );
                    return LocalWatchUpdate::Staging;
                }
            }
            Phase::Live { watch, rows } if *watch == wire_watch => {
                let row = rows.remove(id);
                if reason == OperatorReviewEndReason::WithdrawnHere {
                    self.lose_watch(generation);
                    return LocalWatchUpdate::WithdrawnHere;
                }
                self.clear_deadline(id, row.as_ref().map(|row| row.facts.identity()));
                return LocalWatchUpdate::Ended;
            }
            _ => {}
        }
        self.lose_watch(generation)
    }

    fn clear_deadline(&mut self, id: &str, exact: Option<&ReviewIdentity>) {
        let Some(known) = self.deadline_ids.get_mut(id) else {
            return;
        };
        // A bare end cannot tell two different verified reviews apart.
        let identity = exact.cloned().or_else(|| {
            if known.ambiguous_without_open {
                None
            } else {
                known.identities.iter().next().cloned()
            }
        });
        if let Some(identity) = identity {
            known.identities.remove(&identity);
            self.deadlines.end(&identity);
            if known.identities.is_empty() {
                self.deadline_ids.remove(id);
            }
        }
    }

    fn live(&self) -> Option<&HashMap<String, Row>> {
        match &self.watch.as_ref()?.phase {
            Phase::Live { rows, .. } => Some(rows),
            _ => None,
        }
    }

    pub fn reviews(&self, now: Instant) -> impl Iterator<Item = LocalReview<'_>> {
        self.live()
            .into_iter()
            .flat_map(HashMap::values)
            .map(move |row| self.view(row, now))
    }

    pub fn review(&self, identity: &ReviewIdentity, now: Instant) -> Option<LocalReview<'_>> {
        let row = self.live()?.get(identity.request_id())?;
        (row.facts.identity() == identity).then(|| self.view(row, now))
    }

    fn view<'a>(&self, row: &'a Row, now: Instant) -> LocalReview<'a> {
        let identity = row.facts.identity();
        let deadline = self
            .deadlines
            .get(identity)
            .expect("every live row has a deadline");
        let status = if deadline.is_expired(now) {
            LocalStatus::Expired
        } else if self.dispatched.contains_key(identity.request_id()) {
            LocalStatus::AwaitingReply
        } else {
            row.status
        };
        LocalReview {
            facts: &row.facts,
            deadline,
            generation: row.authority.generation,
            status,
            authority: status.actionable().then_some(row.authority),
        }
    }

    /// Called only at the gated handoff, with the current clock and the drawn
    /// authority. Keeping the reservation here makes close and reopen unable
    /// to spend another press on a request with an outstanding reply.
    pub fn dispatch(
        &mut self,
        identity: &ReviewIdentity,
        authority: LocalAuthority,
        decision: OperatorReviewDecision,
        now: Instant,
    ) -> Option<LocalAttempt> {
        if self.review(identity, now)?.authority != Some(authority) {
            return None;
        }
        let serial = next_serial(&mut self.serial);
        self.dispatched.insert(identity.request_id().into(), serial);
        Some(LocalAttempt {
            identity: identity.clone(),
            authority,
            serial,
            decision,
        })
    }

    /// Reduce the SDK reply without retaining any raw error or response data.
    pub fn complete(
        &mut self,
        attempt: &LocalAttempt,
        reply: Result<OperatorReviewAnswerOutcome, CallError>,
        now: Instant,
    ) -> LocalAnswerUpdate {
        use OperatorReviewAnswerOutcome as Outcome;

        let status = match reply {
            Ok(Outcome::Confirmed) if attempt.decision == OperatorReviewDecision::Approve => {
                Some(LocalStatus::Confirmed)
            }
            Ok(Outcome::Declined) if attempt.decision == OperatorReviewDecision::Decline => {
                Some(LocalStatus::Declined)
            }
            Ok(Outcome::CheckFailed) => Some(LocalStatus::CheckFailed),
            Ok(Outcome::Busy | Outcome::LocalUnavailable) => Some(LocalStatus::CheckUnavailable),
            Ok(Outcome::NotOpen | Outcome::DigestMismatch) => None,
            // Some SDK NotSent errors are unusable replies, not proof of non-delivery.
            Err(error) if error.never_forwarded() == Some(true) => None,
            _ => Some(LocalStatus::OutcomeUnknown),
        };
        self.finish_attempt(attempt, status, now)
    }

    /// Dropping an SDK answer future after handoff is not proof of non-delivery.
    pub fn answer_lost(&mut self, attempt: &LocalAttempt, now: Instant) -> LocalAnswerUpdate {
        self.finish_attempt(attempt, Some(LocalStatus::OutcomeUnknown), now)
    }

    fn finish_attempt(
        &mut self,
        attempt: &LocalAttempt,
        status: Option<LocalStatus>,
        now: Instant,
    ) -> LocalAnswerUpdate {
        let id = attempt.identity.request_id();
        if self.dispatched.get(id) != Some(&attempt.serial) {
            return LocalAnswerUpdate::Ignored;
        }
        self.dispatched.remove(id);
        let Some(Watch {
            phase: Phase::Live { rows, .. },
            ..
        }) = &mut self.watch
        else {
            return LocalAnswerUpdate::Released;
        };
        let Some(row) = rows.get_mut(id) else {
            return LocalAnswerUpdate::Released;
        };
        if row.authority != attempt.authority
            || self
                .deadlines
                .get(&attempt.identity)
                .is_none_or(|deadline| deadline.is_expired(now))
        {
            return LocalAnswerUpdate::Released;
        }
        let Some(status) = status else {
            self.lose_watch(attempt.generation());
            return LocalAnswerUpdate::Refresh;
        };
        row.status = status;
        if status.actionable() {
            // A press captured before the check cannot become a fresh retry.
            row.authority.serial = next_serial(&mut self.serial);
        }
        LocalAnswerUpdate::Applied
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::LazyLock, time::Duration};

    use serde_json::Value;
    use subc_protocol::{FrameBuildError, operator_review::verify_canonical_review};

    use super::{LocalAnswerUpdate as Answer, LocalWatchUpdate as WatchUpdate, *};
    use crate::operator_review::{ReviewOrigin, ReviewScope};
    use OperatorReviewAnswerOutcome as Outcome;
    use OperatorReviewDecision::{Approve, Decline};
    use OperatorReviewEndReason::{Answered, Expired, WithdrawnHere};

    const WATCH: u64 = 7;
    const WALL: i64 = 1_796_687_999_000;
    static VECTORS: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(fixture!("operator-review-v1/samples.json")).unwrap()
    });

    fn steps(number: usize, case: usize) -> &'static [Value] {
        let sample = &VECTORS["samples"][number - 1];
        assert_eq!(sample["number"], number);
        sample["cases"][case]["steps"].as_array().unwrap()
    }

    // Test the core reducer with verified facts independently of the SDK
    // subscription. Only the SDK can construct a VerifiedOperatorReview.
    fn facts(number: usize, case: usize) -> ReviewFacts {
        let steps = steps(number, case);
        let summary = steps
            .iter()
            .find(|step| step["direction"] == "to_daemon")
            .unwrap()["body"]["summary"]
            .as_str()
            .unwrap();
        let frozen = steps
            .iter()
            .find(|step| step["kind"] == "canonicalize")
            .unwrap();
        let fields = &frozen["fields"];
        let digest = frozen["review_digest"].as_str().unwrap();
        let header = verify_canonical_review(
            frozen["canonical"].as_str().unwrap(),
            digest,
            fields["request_id"].as_str().unwrap(),
            fields["expires_at_ms"].as_u64().unwrap(),
            summary,
        )
        .unwrap();
        ReviewFacts::project(
            &header,
            digest,
            header.freeze().unwrap().check_code(),
            ReviewOrigin::Local,
            ReviewScope::Shared,
            None,
        )
    }

    fn receipt(at: Instant) -> ReceiptClock {
        ReceiptClock::new(WALL, at)
    }

    fn start(reviews: &mut LocalReviews, count: u64, now: Instant) -> LocalGeneration {
        let generation = reviews.begin_watch();
        assert_eq!(
            reviews.event(
                generation,
                &ReviewWatchEvent::SnapshotBegin {
                    watch: WATCH,
                    count
                },
                receipt(now)
            ),
            WatchUpdate::Staging
        );
        generation
    }

    fn finish(
        reviews: &mut LocalReviews,
        generation: LocalGeneration,
        now: Instant,
    ) -> WatchUpdate {
        reviews.event(
            generation,
            &ReviewWatchEvent::SnapshotEnd { watch: WATCH },
            receipt(now),
        )
    }

    fn ready(reviews: &mut LocalReviews, facts: &ReviewFacts, now: Instant) -> LocalGeneration {
        let generation = start(reviews, 1, now);
        assert_eq!(
            reviews.open(WATCH, facts.clone(), receipt(now)),
            WatchUpdate::Staging
        );
        assert_eq!(finish(reviews, generation, now), WatchUpdate::SnapshotReady);
        generation
    }

    fn end_event(id: &str, reason: OperatorReviewEndReason) -> ReviewWatchEvent {
        ReviewWatchEvent::Ended {
            watch: WATCH,
            request_id: id.into(),
            reason,
        }
    }

    fn authority(reviews: &LocalReviews, facts: &ReviewFacts, now: Instant) -> LocalAuthority {
        reviews
            .review(facts.identity(), now)
            .unwrap()
            .authority
            .unwrap()
    }

    fn approve(reviews: &mut LocalReviews, facts: &ReviewFacts, now: Instant) -> LocalAttempt {
        reviews
            .dispatch(
                facts.identity(),
                authority(reviews, facts, now),
                Approve,
                now,
            )
            .unwrap()
    }

    #[test]
    fn snapshot_is_atomic_and_uses_the_open_receipt_deadline() {
        let now = Instant::now();
        let expiry = now + Duration::from_secs(1);
        let facts = facts(5, 0);
        let mut reviews = LocalReviews::default();
        let generation = start(&mut reviews, 1, now);
        assert_eq!(
            reviews.open(WATCH, facts.clone(), receipt(now)),
            WatchUpdate::Staging
        );
        assert!(!reviews.snapshot_ready());
        assert_eq!(reviews.reviews(now).count(), 0);
        assert_eq!(
            finish(&mut reviews, generation, expiry),
            WatchUpdate::SnapshotReady
        );

        let last_press = expiry - Duration::from_millis(1);
        let drawn = authority(&reviews, &facts, last_press);
        let row = reviews.review(facts.identity(), expiry).unwrap();
        assert_eq!(row.status, LocalStatus::Expired);
        assert!(row.authority.is_none());
        assert!(
            reviews
                .dispatch(facts.identity(), drawn, Approve, expiry)
                .is_none()
        );
    }

    #[test]
    fn case_12_end_only_snapshot_and_staged_open_then_end_both_resolve_one_id() {
        let now = Instant::now();
        let mut reviews = LocalReviews::default();
        let mut pushes = steps(12, 0)
            .iter()
            .filter(|step| step["peer"] == "desktop" && step["type"] == "PUSH");
        let mut recorded = || {
            serde_json::from_value::<subc_control::OperatorReviewWatchEvent>(
                pushes.next().unwrap()["body"].clone(),
            )
            .unwrap()
        };
        let subc_control::OperatorReviewWatchEvent::SnapshotBegin { watch, count } = recorded()
        else {
            panic!("expected recorded begin");
        };
        let generation = reviews.begin_watch();
        assert_eq!(
            reviews.event(
                generation,
                &ReviewWatchEvent::SnapshotBegin { watch, count },
                receipt(now)
            ),
            WatchUpdate::Staging
        );
        let subc_control::OperatorReviewWatchEvent::Ended {
            watch,
            request_id,
            reason,
        } = recorded()
        else {
            panic!("expected recorded end");
        };
        assert_eq!(
            reviews.event(
                generation,
                &ReviewWatchEvent::Ended {
                    watch,
                    request_id,
                    reason
                },
                receipt(now)
            ),
            WatchUpdate::Staging
        );
        let subc_control::OperatorReviewWatchEvent::SnapshotEnd { watch } = recorded() else {
            panic!("expected recorded terminator");
        };
        assert_eq!(
            reviews.event(
                generation,
                &ReviewWatchEvent::SnapshotEnd { watch },
                receipt(now)
            ),
            WatchUpdate::SnapshotReady
        );
        assert_eq!(reviews.reviews(now).count(), 0);

        let facts = facts(5, 0);
        let generation = start(&mut reviews, 1, now);
        assert_eq!(
            reviews.open(WATCH, facts.clone(), receipt(now)),
            WatchUpdate::Staging
        );
        assert_eq!(
            reviews.event(
                generation,
                &end_event(facts.identity().request_id(), Expired),
                receipt(now)
            ),
            WatchUpdate::Staging
        );
        assert_eq!(
            finish(&mut reviews, generation, now),
            WatchUpdate::SnapshotReady
        );
        assert_eq!(reviews.reviews(now).count(), 0);
        assert!(reviews.deadlines.get(facts.identity()).is_none());
    }

    #[test]
    fn invalid_snapshots_revoke_the_whole_generation() {
        let now = Instant::now();
        let first = facts(3, 0);
        let different = facts(3, 1);
        assert_eq!(
            first.identity().request_id(),
            different.identity().request_id()
        );
        assert_ne!(first.identity(), different.identity());

        for fault in [
            "truncated",
            "wrong watch",
            "count mismatch",
            "duplicate",
            "conflict",
        ] {
            let mut reviews = LocalReviews::default();
            let count = if fault == "wrong watch" { 1 } else { 2 };
            let generation = start(&mut reviews, count, now);
            assert_eq!(
                reviews.open(WATCH, first.clone(), receipt(now)),
                WatchUpdate::Staging
            );
            let result = match fault {
                "truncated" => reviews.lose_watch(generation),
                "wrong watch" => reviews.event(
                    generation,
                    &ReviewWatchEvent::SnapshotEnd { watch: WATCH + 1 },
                    receipt(now),
                ),
                "count mismatch" => finish(&mut reviews, generation, now),
                "duplicate" => reviews.open(WATCH, first.clone(), receipt(now)),
                "conflict" => reviews.open(WATCH, different.clone(), receipt(now)),
                _ => unreachable!(),
            };
            assert_eq!(result, WatchUpdate::Refresh, "{fault}");
            assert!(!reviews.snapshot_ready());
            assert_eq!(reviews.reviews(now).count(), 0);
            assert_eq!(finish(&mut reviews, generation, now), WatchUpdate::Ignored);
            ready(&mut reviews, &first, now);
            assert_eq!(reviews.reviews(now).count(), 1);
        }
    }

    #[test]
    fn reconnect_and_changed_back_facts_cannot_restore_an_old_press_or_extend_time() {
        let now = Instant::now();
        let later = now + Duration::from_millis(100);
        let first = facts(3, 0);
        let different = facts(3, 1);
        let id = first.identity();
        let mut reviews = LocalReviews::default();
        let old = ready(&mut reviews, &first, now);
        let old_authority = authority(&reviews, &first, now);
        let attempt = approve(&mut reviews, &first, now);
        assert_eq!(reviews.lose_watch(old), WatchUpdate::Refresh);
        assert!(reviews.review(id, later).is_none());

        let changed = ready(&mut reviews, &different, later);
        assert!(reviews.review(id, later).is_none());
        assert_eq!(reviews.lose_watch(changed), WatchUpdate::Refresh);
        let restored = ready(&mut reviews, &first, later);
        assert_ne!(old, restored);
        assert_eq!(
            reviews.event(old, &end_event(id.request_id(), Answered), receipt(later)),
            WatchUpdate::Ignored
        );
        let row = reviews.review(id, later).unwrap();
        assert_eq!(row.status, LocalStatus::AwaitingReply);
        assert_eq!(row.deadline.remaining(later), Duration::from_millis(900));
        assert!(row.authority.is_none());

        assert_eq!(
            reviews.complete(&attempt, Ok(Outcome::Confirmed), later),
            Answer::Released
        );
        assert_ne!(authority(&reviews, &first, later), old_authority);
        assert!(
            reviews
                .dispatch(id, old_authority, Approve, later)
                .is_none()
        );
        let fresh = approve(&mut reviews, &first, later);
        assert_eq!(
            reviews.complete(&attempt, Ok(Outcome::Busy), later),
            Answer::Ignored
        );
        assert_eq!(
            reviews.review(id, later).unwrap().status,
            LocalStatus::AwaitingReply
        );
        assert_eq!(
            reviews.complete(&fresh, Ok(Outcome::Confirmed), later),
            Answer::Applied
        );
        assert_eq!(
            reviews.review(id, later).unwrap().status,
            LocalStatus::Confirmed
        );
    }

    #[test]
    fn only_a_matching_or_unambiguous_end_clears_a_review_deadline() {
        let now = Instant::now();
        let later = now + Duration::from_millis(100);
        let first = facts(3, 0);
        let second = facts(3, 1);
        let id = first.identity().request_id();
        let mut reviews = LocalReviews::default();
        let end = end_event(id, Answered);

        let unique = ready(&mut reviews, &first, now);
        assert_eq!(reviews.lose_watch(unique), WatchUpdate::Refresh);
        let unambiguous = start(&mut reviews, 1, now);
        assert_eq!(
            reviews.event(unambiguous, &end, receipt(now)),
            WatchUpdate::Staging
        );
        assert_eq!(
            finish(&mut reviews, unambiguous, now),
            WatchUpdate::SnapshotReady
        );
        assert!(reviews.deadlines.get(first.identity()).is_none());

        ready(&mut reviews, &first, now);
        ready(&mut reviews, &second, now);
        let ambiguous = start(&mut reviews, 1, now);
        assert_eq!(
            reviews.event(ambiguous, &end, receipt(now)),
            WatchUpdate::Staging
        );
        assert_eq!(
            finish(&mut reviews, ambiguous, now),
            WatchUpdate::SnapshotReady
        );
        assert!(reviews.deadlines.get(first.identity()).is_some());
        assert!(reviews.deadlines.get(second.identity()).is_some());

        let current = ready(&mut reviews, &second, later);
        assert_eq!(
            reviews.event(current, &end, receipt(later)),
            WatchUpdate::Ended
        );
        assert!(reviews.deadlines.get(second.identity()).is_none());
        assert_eq!(
            reviews.event(current, &end, receipt(later)),
            WatchUpdate::Ended
        );
        ready(&mut reviews, &first, later);
        assert_eq!(
            reviews
                .review(first.identity(), later)
                .unwrap()
                .deadline
                .remaining(later),
            Duration::from_millis(900)
        );
    }

    #[test]
    fn authoritative_end_and_exact_expiry_win_over_late_success() {
        let now = Instant::now();
        let facts = facts(5, 0);
        let id = facts.identity();
        for reason in [Answered, Expired, OperatorReviewEndReason::Withdrawn] {
            let mut reviews = LocalReviews::default();
            let generation = ready(&mut reviews, &facts, now);
            let attempt = approve(&mut reviews, &facts, now);
            assert_eq!(
                reviews.event(
                    generation,
                    &end_event(id.request_id(), reason),
                    receipt(now)
                ),
                WatchUpdate::Ended
            );
            assert_eq!(
                reviews.complete(&attempt, Ok(Outcome::Confirmed), now),
                Answer::Released
            );
            assert!(reviews.review(id, now).is_none());
        }

        let mut reviews = LocalReviews::default();
        let generation = ready(&mut reviews, &facts, now);
        let attempt = approve(&mut reviews, &facts, now);
        let expiry = now + Duration::from_secs(1);
        assert_eq!(
            reviews.complete(&attempt, Ok(Outcome::Confirmed), expiry),
            Answer::Released
        );
        assert_eq!(
            reviews.review(id, expiry).unwrap().status,
            LocalStatus::Expired
        );
        assert_eq!(
            reviews.event(
                generation,
                &end_event(id.request_id(), Expired),
                receipt(expiry)
            ),
            WatchUpdate::Ended
        );
    }

    #[test]
    fn revocation_invalidates_other_rows_but_preserves_their_deadlines() {
        let now = Instant::now();
        let later = now + Duration::from_millis(100);
        let revoked = facts(5, 0);
        let other = facts(3, 0);
        let mut reviews = LocalReviews::default();
        let generation = ready(&mut reviews, &revoked, now);
        assert_eq!(
            reviews.open(WATCH, other.clone(), receipt(now)),
            WatchUpdate::Opened
        );
        assert_eq!(reviews.reviews(now).count(), 2);
        assert_eq!(
            reviews.event(
                generation,
                &end_event(revoked.identity().request_id(), WithdrawnHere),
                receipt(now)
            ),
            WatchUpdate::WithdrawnHere
        );
        assert_eq!(reviews.reviews(now).count(), 0);
        assert!(!reviews.snapshot_ready());
        for facts in [&revoked, &other] {
            ready(&mut reviews, facts, later);
            assert_eq!(
                reviews
                    .review(facts.identity(), later)
                    .unwrap()
                    .deadline
                    .remaining(later),
                Duration::from_millis(900)
            );
        }
    }

    #[test]
    fn cancellation_and_check_unavailable_allow_only_fresh_explicit_decisions() {
        let now = Instant::now();
        let facts = facts(5, 0);
        let id = facts.identity();
        let mut reviews = LocalReviews::default();
        let generation = ready(&mut reviews, &facts, now);
        for (outcome, status) in [
            (Outcome::CheckFailed, LocalStatus::CheckFailed),
            (Outcome::Busy, LocalStatus::CheckUnavailable),
            (Outcome::LocalUnavailable, LocalStatus::CheckUnavailable),
        ] {
            let drawn = authority(&reviews, &facts, now);
            let attempt = approve(&mut reviews, &facts, now);
            assert_eq!(
                reviews.complete(&attempt, Ok(outcome), now),
                Answer::Applied
            );
            assert_eq!(reviews.review(id, now).unwrap().status, status);
            assert!(reviews.dispatch(id, drawn, Decline, now).is_none());
        }
        assert_eq!(
            CHECK_FAILED_MESSAGE,
            "Verifying it’s you didn’t complete. You can try again."
        );
        let attempt = reviews
            .dispatch(id, authority(&reviews, &facts, now), Decline, now)
            .unwrap();
        assert_eq!(attempt.decision(), Decline);
        assert_eq!(
            reviews.complete(&attempt, Ok(Outcome::Declined), now),
            Answer::Applied
        );
        let row = reviews.review(id, now).unwrap();
        assert_eq!(row.status, LocalStatus::Declined);
        assert!(row.authority.is_none());
        assert_eq!(
            reviews.event(
                generation,
                &end_event(id.request_id(), Answered),
                receipt(now)
            ),
            WatchUpdate::Ended
        );
        assert!(reviews.review(id, now).is_none());
    }

    #[test]
    fn not_open_digest_mismatch_and_proven_not_sent_require_a_fresh_snapshot() {
        let now = Instant::now();
        let facts = facts(5, 0);
        let id = facts.identity();
        let before_queue = CallError::from(FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        });
        assert_eq!(before_queue.never_forwarded(), Some(true));
        for reply in [
            Ok(Outcome::NotOpen),
            Ok(Outcome::DigestMismatch),
            Err(before_queue),
        ] {
            let mut reviews = LocalReviews::default();
            let old = ready(&mut reviews, &facts, now);
            let drawn = authority(&reviews, &facts, now);
            let attempt = approve(&mut reviews, &facts, now);
            assert_eq!(reviews.complete(&attempt, reply, now), Answer::Refresh);
            assert!(!reviews.snapshot_ready());
            assert!(reviews.review(id, now).is_none());
            assert_eq!(finish(&mut reviews, old, now), WatchUpdate::Ignored);
            ready(&mut reviews, &facts, now);
            assert!(reviews.dispatch(id, drawn, Approve, now).is_none());
            assert_eq!(reviews.review(id, now).unwrap().status, LocalStatus::Open);
        }
    }

    #[test]
    fn an_unusable_reply_is_uncertain_not_proven_unsent_or_a_decline() {
        let now = Instant::now();
        let facts = facts(5, 0);
        let id = facts.identity();
        let mut reviews = LocalReviews::default();
        let generation = ready(&mut reviews, &facts, now);
        let drawn = authority(&reviews, &facts, now);
        let attempt = approve(&mut reviews, &facts, now);
        let error = CallError::NotSent("private-sentinel reply data".into());
        assert_eq!(reviews.complete(&attempt, Err(error), now), Answer::Applied);
        let row = reviews.review(id, now).unwrap();
        assert_eq!(row.status, LocalStatus::OutcomeUnknown);
        let diagnostic = format!("{row:?} {attempt:?}");
        for private in [
            "private-sentinel",
            "0A1-1C2",
            "Example Computer",
            "Büro / Cal",
            id.request_id(),
            id.digest(),
        ] {
            assert!(!diagnostic.contains(private));
        }
        assert!(reviews.dispatch(id, drawn, Decline, now).is_none());
        let other = self::facts(3, 0);
        assert_eq!(
            reviews.open(WATCH, other.clone(), receipt(now)),
            WatchUpdate::Opened
        );
        assert!(
            reviews
                .dispatch(
                    other.identity(),
                    authority(&reviews, &other, now),
                    Decline,
                    now
                )
                .is_some()
        );

        assert_eq!(reviews.lose_watch(generation), WatchUpdate::Refresh);
        ready(&mut reviews, &facts, now);
        let fresh = approve(&mut reviews, &facts, now);
        assert_eq!(reviews.answer_lost(&fresh, now), Answer::Applied);
        assert_eq!(
            reviews.review(id, now).unwrap().status,
            LocalStatus::OutcomeUnknown
        );
        let empty = start(&mut reviews, 0, now);
        assert_eq!(finish(&mut reviews, empty, now), WatchUpdate::SnapshotReady);
        assert!(reviews.review(id, now).is_none());
    }
}
