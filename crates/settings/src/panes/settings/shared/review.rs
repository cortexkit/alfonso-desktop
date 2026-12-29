use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use subc_client_rs::CallError;
use subc_control::config::{ConfigEdit, ConfigFleetPlan, ConfigFleetSubject, FLEET_LAYER};

use crate::{
    approval_registration::Rules,
    gate::Gate,
    wire::{
        setting_status::{PlanBinding, RecordKey, StatusEvidence, SubjectEvidence, ValidatedPlan},
        settings::{Edit, Level, Schema, ShowPair},
    },
};

use super::{
    super::levels::{Half, ShowTarget},
    CheckedRegistration, RegistrationIdentity, RegistrationObservation,
    admission::FrozenPair,
};

#[path = "companion.rs"]
mod companion;
#[path = "first_allow.rs"]
mod first_allow;
#[path = "press.rs"]
mod press;
#[path = "replies.rs"]
mod replies;
#[path = "retry.rs"]
mod retry;

use companion::{Companion, Held, SentCompanion};
pub use companion::{CompanionCall, CompanionState};
pub use first_allow::ReviewedChange;
use press::ActiveSigning;
pub use press::{DispatchTicket, PublishHandoff, PublishPress, SigningJob, SigningResult};
use replies::Dispatched;
pub use retry::{RetryProgress, RetryReply};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewId(u64);

static NEXT_REVIEW: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId {
    pub review: ReviewId,
    pub epoch: u64,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairPhase {
    Initial,
    Refresh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairTicket {
    id: RequestId,
    phase: PairPhase,
    module: String,
}

static USER_LEVEL: Level = Level::User;
static SHOWN: ShowTarget = ShowTarget {
    project_id: None,
    through: None,
};
static ABOVE: ShowTarget = ShowTarget {
    project_id: None,
    through: Some(FLEET_LAYER),
};

impl PairTicket {
    pub fn id(&self) -> RequestId {
        self.id
    }

    pub fn phase(&self) -> PairPhase {
        self.phase
    }

    pub fn module(&self) -> &str {
        &self.module
    }

    pub fn level(&self) -> &Level {
        &USER_LEVEL
    }

    pub fn target(&self, half: Half) -> &ShowTarget {
        match half {
            Half::Shown => &SHOWN,
            Half::Above => &ABOVE,
        }
    }
}

/// Answer from the two actual show targets, with the schema decoded on the
/// same connection epoch. A missing half or schema is a failed read instead.
#[derive(Clone, Copy)]
pub struct PairReply<'a> {
    pub shown_target: &'a ShowTarget,
    pub above_target: &'a ShowTarget,
    pub schema: &'a Schema,
    pub pair: &'a ShowPair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusPhase {
    Base,
    PostPlan,
    PostLoss,
    Observe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusTicket {
    id: RequestId,
    phase: StatusPhase,
    filter: Option<String>,
}

impl StatusTicket {
    pub fn id(&self) -> RequestId {
        self.id
    }

    pub fn phase(&self) -> StatusPhase {
        self.phase
    }

    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanTicket(RequestId);

impl PlanTicket {
    pub fn id(&self) -> RequestId {
        self.0
    }
}

/// Arguments for one `config_plan_fleet` call on the issuing connection.
pub struct PlanRequest {
    pub ticket: PlanTicket,
    pub base_generations: BTreeMap<String, u64>,
    pub edit: ConfigEdit,
}

#[derive(Debug)]
pub enum Cause {
    /// The service gave no plan for this change, or one that isn't this
    /// change; `None` for the second.
    PlanFailed(Option<Box<CallError>>),
    CheckFailed,
    Ineligible,
    Invalidated,
    SignerCancelled,
    SignerFailed,
    BadSignature,
    Stale,
    RecordConflict,
    InvalidRequest,
    OperatorRequired,
    HubUnavailable,
    NotSent(Box<CallError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resend {
    Held,
    Revoked,
}

#[derive(Debug)]
pub enum ReviewState<'a> {
    Approvable,
    NotApprovable {
        cause: &'a Cause,
    },
    Signing,
    InFlight,
    Unknown {
        resend: Resend,
    },
    Published {
        record_key: &'a RecordKey,
        revision: u64,
    },
}

pub struct ReviewDraft<'a> {
    pub revision: u64,
    pub edit: &'a Edit,
    /// A second setting of the same module that the same press saves with
    /// the first, compared with the same reads.
    pub also: Option<&'a Edit>,
    pub schema: &'a Schema,
    pub reference: &'a ShowPair,
}

#[derive(Clone, Copy)]
struct Identity<Owner> {
    owner: Owner,
    id: ReviewId,
    revision: u64,
    sequence: u64,
    press_sequence: u64,
}

impl<Owner: Copy> Identity<Owner> {
    fn new(owner: Owner, revision: u64) -> Self {
        let id = NEXT_REVIEW
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("review identities exhausted");
        Self {
            owner,
            id: ReviewId(id),
            revision,
            sequence: 0,
            press_sequence: 0,
        }
    }

    fn request_id(&mut self, epoch: u64) -> RequestId {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("review requests exhausted");
        RequestId {
            review: self.id,
            epoch,
            sequence: self.sequence,
        }
    }

    fn press_id(&mut self, epoch: u64) -> RequestId {
        self.press_sequence = self
            .press_sequence
            .checked_add(1)
            .expect("review presses exhausted");
        RequestId {
            review: self.id,
            epoch,
            sequence: self.press_sequence,
        }
    }

    /// The press `id` was made for didn't act. Its number goes back, so the
    /// next press for the same change is the same operation: one the person
    /// has just confirmed to the computer must match what they pressed first.
    fn unpressed(&mut self, id: RequestId) {
        debug_assert_eq!(id.sequence, self.press_sequence);
        self.press_sequence -= 1;
    }

    fn pair(&mut self, frozen: &Frozen, phase: PairPhase, epoch: u64) -> PairTicket {
        PairTicket {
            id: self.request_id(epoch),
            phase,
            module: frozen.edit.module_id.clone(),
        }
    }

    fn status(&mut self, epoch: u64, phase: StatusPhase) -> StatusTicket {
        StatusTicket {
            id: self.request_id(epoch),
            phase,
            filter: None,
        }
    }
}

struct Frozen {
    registration: RegistrationIdentity,
    epoch: u64,
    edit: Edit,
    reference: Arc<FrozenPair>,
    also: Option<Companion>,
}

impl Frozen {
    fn match_pair(&self, ticket: &PairTicket, reply: Option<PairReply<'_>>) -> bool {
        Self::current_pair(ticket, reply).is_some_and(|reply| {
            (ticket.phase != PairPhase::Initial
                || reply.pair.shown.base_generation == self.reference.base_generation)
                && self.reference.matches(reply.schema, &self.edit, reply.pair)
                && self.also.as_ref().is_none_or(|also| also.matches(&reply))
        })
    }

    /// Whether `reply` describes every setting of the change, whatever its
    /// values are.
    fn describes(&self, reply: &PairReply<'_>) -> bool {
        FrozenPair::new(reply.schema, &self.edit, reply.pair).is_some()
            && self.also.as_ref().is_none_or(|also| also.described(reply))
    }

    fn current_pair<'a>(
        ticket: &PairTicket,
        reply: Option<PairReply<'a>>,
    ) -> Option<PairReply<'a>> {
        reply.filter(|reply| {
            reply.schema.module_id == ticket.module()
                && reply.pair.shown.base_generation == reply.pair.above.base_generation
                && [
                    (Half::Shown, reply.shown_target, &reply.pair.shown),
                    (Half::Above, reply.above_target, &reply.pair.above),
                ]
                .into_iter()
                .all(|(half, actual, show)| {
                    actual == ticket.target(half)
                        && show.module_id == ticket.module()
                        && show.through.as_deref() == actual.through
                        && show.project_id.is_none()
                        && show.file_error.is_none()
                })
        })
    }

    fn status(&self, rows: &[ConfigFleetSubject]) -> Option<Held> {
        let of =
            |edit: &Edit| StatusEvidence::from_status(rows, &edit.module_id, &edit.path, None).ok();
        let also = match &self.also {
            Some(also) => Some(of(also.edit())?),
            None => None,
        };
        Some(Held {
            first: of(&self.edit)?,
            also,
        })
    }

    /// The call that plans `edit`, one of the settings of this change.
    fn plan(&self, ticket: PlanTicket, edit: &Edit) -> PlanRequest {
        PlanRequest {
            ticket,
            base_generations: BTreeMap::from([(
                edit.module_id.clone(),
                self.reference.base_generation,
            )]),
            edit: edit.config_edit(),
        }
    }

    fn invalidation(&self, rules: &Rules, machine_id: Option<&str>) -> Option<Cause> {
        self.observation(rules, machine_id).err()
    }

    fn observation<'a>(
        &self,
        rules: &'a Rules,
        machine_id: Option<&str>,
    ) -> Result<RegistrationObservation<'a>, Cause> {
        let current = self
            .registration
            .observe(rules, machine_id.unwrap_or_default());
        if matches!(current, RegistrationObservation::Replaced) {
            Err(Cause::Ineligible)
        } else if rules.local_evidence().target.map(|target| target.epoch) != Some(self.epoch) {
            Err(Cause::Invalidated)
        } else {
            Ok(current)
        }
    }
}

struct Prepared {
    frozen: Box<Frozen>,
    plan: ValidatedPlan,
    predecessor: Option<SubjectEvidence>,
    /// The plan of [`Frozen::also`], and what its setting held before.
    also: Option<(ValidatedPlan, Option<SubjectEvidence>)>,
}

impl Prepared {
    /// Everything one press signs, in the order it is sent.
    fn plans(&self) -> Vec<&ValidatedPlan> {
        let also = self.also.as_ref().map(|(plan, _)| plan);
        std::iter::once(&self.plan).chain(also).collect()
    }
}

enum Work {
    Pair(PairTicket, Box<Frozen>),
    Base(StatusTicket, Box<Frozen>),
    /// The last member is the first setting's plan while the second one's is
    /// being made.
    Plan(PlanTicket, Box<Frozen>, Box<Held>, Option<ValidatedPlan>),
    PostPlan(StatusTicket, Box<Prepared>),
}

impl Work {
    fn frozen(&self) -> &Frozen {
        match self {
            Self::Pair(_, frozen) | Self::Base(_, frozen) | Self::Plan(_, frozen, ..) => frozen,
            Self::PostPlan(_, prepared) => &prepared.frozen,
        }
    }
}

/// The next operation to issue, or the end of preparation. None at a reply
/// entry point means the callback did not belong to an outstanding request.
pub enum Preparation<Owner> {
    ReadStatus(StatusTicket),
    Plan(PlanRequest),
    Finished(Review<Owner>),
}

/// A window holds one of these for as long as it shows the review. An
/// activation delivered during preparation cannot borrow the window’s gate
/// to sign, even if the previous review had a working Apply button.
pub enum Opening<Owner> {
    Preparing(PendingReview<Owner>),
    Reviewed(Review<Owner>),
}

impl<Owner: Copy + Eq> Opening<Owner> {
    pub fn publish(
        &mut self,
        input: PublishPress<Owner>,
        gate: &mut Gate,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<SigningJob> {
        let Self::Reviewed(review) = self else {
            return None;
        };
        review.publish(input, gate, rules, machine_id)
    }
}

/// An opening that cannot approve anything until its own post-plan read passes.
pub struct PendingReview<Owner> {
    identity: Identity<Owner>,
    work: Option<Work>,
}

impl<Owner: Copy + Eq> PendingReview<Owner> {
    /// Begin from the facts shown to the person, then issue a fresh pair read.
    /// The reference alone does not establish that the shown values are still current.
    pub fn begin(
        owner: Owner,
        draft: ReviewDraft<'_>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Result<(Self, PairTicket), Review<Owner>> {
        let mut identity = Identity::new(owner, draft.revision);
        let Some(registration) =
            machine_id.and_then(|id| RegistrationIdentity::from_rules(rules, id))
        else {
            return Err(Review::rejected(identity, Cause::Ineligible));
        };
        let RegistrationObservation::Eligible(checked) =
            registration.observe(rules, machine_id.unwrap_or_default())
        else {
            return Err(Review::rejected(identity, Cause::Ineligible));
        };
        let reference = FrozenPair::new(draft.schema, draft.edit, draft.reference);
        let (Some(reference), Ok(also)) = (reference, Companion::of(&draft)) else {
            return Err(Review::rejected(identity, Cause::CheckFailed));
        };
        let frozen = Box::new(Frozen {
            registration,
            epoch: checked.epoch(),
            edit: draft.edit.clone(),
            reference: Arc::new(reference),
            also,
        });
        let ticket = identity.pair(&frozen, PairPhase::Initial, frozen.epoch);
        let pending = Self {
            identity,
            work: Some(Work::Pair(ticket.clone(), frozen)),
        };
        Ok((pending, ticket))
    }

    pub fn pair_finished(
        &mut self,
        ticket: &PairTicket,
        reply: Option<PairReply<'_>>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<Preparation<Owner>> {
        let work = self.take_work(
            rules,
            machine_id,
            |work| matches!(work, Work::Pair(live, _) if live == ticket),
        )?;
        let Work::Pair(_, frozen) = (match work {
            Ok(work) => work,
            Err(review) => return Some(Preparation::Finished(review)),
        }) else {
            unreachable!("matched the initial pair")
        };
        if !frozen.match_pair(ticket, reply) {
            let mut review = Review::rejected(self.identity, Cause::CheckFailed);
            // Correct targets and a matching generation between the halves
            // aren't enough: a malformed value or missing source is not a
            // verified change to the comparison either.
            review.initial_pair_changed =
                Frozen::current_pair(ticket, reply).is_some_and(|reply| frozen.describes(&reply));
            return Some(Preparation::Finished(review));
        }
        let next = self.identity.status(frozen.epoch, StatusPhase::Base);
        self.work = Some(Work::Base(next.clone(), frozen));
        Some(Preparation::ReadStatus(next))
    }

    /// The filter is what the caller sent, not a value copied out of the ticket
    /// on completion. `None` for rows indicates a failed read or timeout.
    pub fn status_finished(
        &mut self,
        ticket: &StatusTicket,
        actual_filter: Option<&str>,
        rows: Option<&[ConfigFleetSubject]>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<Preparation<Owner>> {
        let work = match self.take_work(
            rules,
            machine_id,
            |work| matches!(work, Work::Base(live, _) | Work::PostPlan(live, _) if live == ticket),
        )? {
            Ok(work) => work,
            Err(review) => return Some(Preparation::Finished(review)),
        };
        if actual_filter.is_some() || actual_filter != ticket.filter() {
            return Some(self.rejected(Cause::CheckFailed));
        }
        let Some(held) = rows.and_then(|rows| work.frozen().status(rows)) else {
            return Some(self.rejected(Cause::CheckFailed));
        };
        Some(match work {
            Work::Base(_, frozen) => {
                let ticket = PlanTicket(self.identity.request_id(frozen.epoch));
                let request = frozen.plan(ticket, &frozen.edit);
                self.work = Some(Work::Plan(ticket, frozen, Box::new(held), None));
                Preparation::Plan(request)
            }
            Work::PostPlan(_, prepared) => {
                let moved = |status: &StatusEvidence,
                             plan: &ValidatedPlan,
                             predecessor: Option<&SubjectEvidence>| {
                    predecessor != status.subject() || status.contains_id(plan.record_key().id())
                };
                let also = prepared.also.as_ref().zip(held.also.as_ref());
                if moved(&held.first, &prepared.plan, prepared.predecessor.as_ref())
                    || also.is_some_and(|((plan, predecessor), status)| {
                        moved(status, plan, predecessor.as_ref())
                    })
                {
                    self.rejected(Cause::CheckFailed)
                } else {
                    Preparation::Finished(Review {
                        identity: self.identity,
                        outcome: Outcome::Ready(prepared),
                        refresh: None,
                        initial_pair_changed: false,
                        companion: None,
                    })
                }
            }
            _ => unreachable!("matched a status read"),
        })
    }

    pub fn plan_finished(
        &mut self,
        ticket: PlanTicket,
        reply: Result<ConfigFleetPlan, CallError>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<Preparation<Owner>> {
        let work = self.take_work(
            rules,
            machine_id,
            |work| matches!(work, Work::Plan(live, ..) if *live == ticket),
        )?;
        let Work::Plan(_, frozen, held, first) = (match work {
            Ok(work) => work,
            Err(review) => return Some(Preparation::Finished(review)),
        }) else {
            unreachable!("matched the plan request")
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                return Some(self.rejected(Cause::PlanFailed(Some(Box::new(error)))));
            }
        };
        let (edit, status) = match (&first, &frozen.also, &held.also) {
            (Some(_), Some(also), Some(status)) => (also.edit(), status),
            _ => (&frozen.edit, &held.first),
        };
        let registration = &frozen.registration;
        let Ok(plan) = ValidatedPlan::validate(
            reply,
            edit,
            status,
            PlanBinding {
                registered_at_ms: registration.registered_at_ms,
                signer_fingerprint: &registration.key_fingerprint,
            },
        ) else {
            return Some(self.rejected(Cause::PlanFailed(None)));
        };
        let (plan, also) = match (first, &frozen.also) {
            // The service plans one setting at a time, so the second one's
            // plan follows the first's.
            (None, Some(also)) => {
                let ticket = PlanTicket(self.identity.request_id(frozen.epoch));
                let request = frozen.plan(ticket, also.edit());
                self.work = Some(Work::Plan(ticket, frozen, held, Some(plan)));
                return Some(Preparation::Plan(request));
            }
            (None, None) => (plan, None),
            (Some(first), _) => {
                let held = held.also.as_ref().and_then(StatusEvidence::subject);
                (first, Some((plan, held.cloned())))
            }
        };
        let next = self.identity.status(frozen.epoch, StatusPhase::PostPlan);
        let prepared = Box::new(Prepared {
            frozen,
            plan,
            predecessor: held.first.subject().cloned(),
            also,
        });
        self.work = Some(Work::PostPlan(next.clone(), prepared));
        Some(Preparation::ReadStatus(next))
    }

    /// Deliver every observation, including the start and end of reads that do
    /// not change the registration's version. Only a replacement or connection
    /// change retires preparation; transient unavailability does not.
    pub fn observe_registration(
        &mut self,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<Review<Owner>> {
        let cause = self
            .work
            .as_ref()?
            .frozen()
            .invalidation(rules, machine_id)?;
        self.close(cause)
    }

    pub fn edited(&mut self, revision: u64) -> Option<Review<Owner>> {
        if revision <= self.identity.revision {
            return None;
        }
        self.invalidate()
    }

    /// The owner, reviewed declaration, or permission to write is no longer current.
    pub fn invalidate(&mut self) -> Option<Review<Owner>> {
        self.close(Cause::Invalidated)
    }

    fn take_work(
        &mut self,
        rules: &Rules,
        machine_id: Option<&str>,
        matches: impl FnOnce(&Work) -> bool,
    ) -> Option<Result<Work, Review<Owner>>> {
        if !matches(self.work.as_ref()?) {
            return None;
        }
        if let Some(review) = self.observe_registration(rules, machine_id) {
            return Some(Err(review));
        }
        self.work.take().map(Ok)
    }

    fn close(&mut self, cause: Cause) -> Option<Review<Owner>> {
        self.work.take()?;
        Some(Review::rejected(self.identity, cause))
    }

    fn rejected(&self, cause: Cause) -> Preparation<Owner> {
        Preparation::Finished(Review::rejected(self.identity, cause))
    }
}

enum Outcome {
    Ready(Box<Prepared>),
    Signing {
        prepared: Box<Prepared>,
        active: ActiveSigning,
    },
    Dispatched(Box<Dispatched>),
    Published {
        record_key: RecordKey,
        revision: u64,
    },
    Rejected(Cause),
}

/// A finished preparation, bound to the window and draft that opened it.
pub struct Review<Owner> {
    identity: Identity<Owner>,
    outcome: Outcome,
    // A refresh can outlive the signing job it cancels.
    refresh: Option<Box<PairTicket>>,
    initial_pair_changed: bool,
    /// The second setting's call once the first one's left. Its answer can
    /// come after the first setting is known to be saved.
    companion: Option<Box<SentCompanion>>,
}

impl<Owner: Copy + Eq> Review<Owner> {
    fn rejected(identity: Identity<Owner>, cause: Cause) -> Self {
        Self {
            identity,
            outcome: Outcome::Rejected(cause),
            refresh: None,
            initial_pair_changed: false,
            companion: None,
        }
    }

    pub fn id(&self) -> ReviewId {
        self.identity.id
    }

    /// An initial check failed because a verified pair differed from the
    /// reference, not because the pair was unreadable or for another target.
    pub fn initial_pair_changed(&self) -> bool {
        self.initial_pair_changed
    }

    pub fn state(&self) -> ReviewState<'_> {
        match &self.outcome {
            Outcome::Ready(_) => ReviewState::Approvable,
            Outcome::Signing { .. } => ReviewState::Signing,
            Outcome::Dispatched(dispatched) => dispatched.state(),
            Outcome::Published {
                record_key,
                revision,
            } => ReviewState::Published {
                record_key,
                revision: *revision,
            },
            Outcome::Rejected(cause) => ReviewState::NotApprovable { cause },
        }
    }

    /// Deliver connection and registration changes as they happen, including
    /// read starts and completions that do not change the registration version.
    pub fn observe_registration(&mut self, rules: &Rules, machine_id: Option<&str>) {
        self.update_registration(rules, machine_id);
    }

    fn update_registration<'a>(
        &mut self,
        rules: &'a Rules,
        machine_id: Option<&str>,
    ) -> Option<CheckedRegistration<'a>> {
        let epoch = rules.local_evidence().target.map(|target| target.epoch);
        if self
            .refresh
            .as_ref()
            .is_some_and(|ticket| Some(ticket.id().epoch) != epoch)
        {
            self.refresh = None;
        }
        let cause = match &mut self.outcome {
            Outcome::Ready(prepared) => prepared.frozen.invalidation(rules, machine_id),
            Outcome::Signing { prepared, active } => active
                .signing_key(&prepared.frozen, rules, machine_id)
                .err(),
            Outcome::Dispatched(dispatched) => {
                return dispatched.observe_registration(rules, machine_id);
            }
            Outcome::Published { .. } | Outcome::Rejected(_) => None,
        };
        if let Some(cause) = cause {
            self.reject(cause);
        }
        None
    }

    pub fn request_pair_refresh(
        &mut self,
        owner: Owner,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<PairTicket> {
        if owner != self.identity.owner {
            return None;
        }
        self.observe_registration(rules, machine_id);
        if self.refresh.is_some() {
            return None;
        }
        let (frozen, epoch) = match &mut self.outcome {
            Outcome::Ready(prepared) | Outcome::Signing { prepared, .. } => {
                (&*prepared.frozen, prepared.frozen.epoch)
            }
            Outcome::Dispatched(dispatched) => {
                let epoch = dispatched.observe_epoch?;
                dispatched.pair_refresh_started();
                (&*dispatched.prepared.frozen, epoch)
            }
            Outcome::Published { .. } | Outcome::Rejected(_) => return None,
        };
        let ticket = self.identity.pair(frozen, PairPhase::Refresh, epoch);
        if matches!(self.outcome, Outcome::Signing { .. }) {
            self.invalidate();
        }
        self.refresh = Some(Box::new(ticket.clone()));
        Some(ticket)
    }

    /// An absent reply is a timeout or failed read. A reply to a retired
    /// ticket cannot invalidate a more recent, still live refresh.
    pub fn pair_finished(
        &mut self,
        ticket: &PairTicket,
        reply: Option<PairReply<'_>>,
        rules: &Rules,
        machine_id: Option<&str>,
    ) {
        if self.refresh.as_deref() != Some(ticket) {
            return;
        }
        self.refresh = None;
        self.observe_registration(rules, machine_id);
        let invalid = match &mut self.outcome {
            Outcome::Ready(prepared) => !prepared.frozen.match_pair(ticket, reply),
            Outcome::Dispatched(dispatched) => {
                dispatched.pair_refresh_finished(ticket, reply);
                false
            }
            _ => false,
        };
        if invalid {
            self.invalidate();
        }
    }

    pub fn edited(&mut self, revision: u64) {
        if revision > self.identity.revision {
            self.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        match &mut self.outcome {
            Outcome::Ready(_) | Outcome::Signing { .. } => self.reject(Cause::Invalidated),
            Outcome::Dispatched(dispatched) => dispatched.revoke(),
            Outcome::Rejected(_) | Outcome::Published { .. } => {}
        }
    }

    fn reject(&mut self, cause: Cause) {
        self.refresh = None;
        self.outcome = Outcome::Rejected(cause);
    }
}
