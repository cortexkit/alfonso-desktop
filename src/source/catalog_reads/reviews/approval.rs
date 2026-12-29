//! Approve-here requests never reopen a route to send to a replacement.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use alfonso_core::panes::catalog::review::{
    ApprovalInterruption, Asked, AttemptOrigin, AttemptState, Sent,
};
use alfonso_core::wire::{Op, projects::Request, projects::review as wire};
use subc_client_rs::{CallError, RetryBackoff, SubcConsumer};
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::{CatalogEvent, Event, HERE};
use crate::shown::Shown;
use crate::source::catalog_reads::{self, ApprovalReadStamp};
use crate::source::module_catalog::{
    ApprovalPin, ApprovalPinState, PinContinuity, PinRefusal, Report,
};
use crate::source::{Data, Out};
use crate::state::App;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::source) struct Binding {
    pub(super) pin: ApprovalPin,
    pub(super) origin: AttemptOrigin,
}

#[derive(Default)]
pub(in crate::source) struct Held {
    openings: BTreeMap<u64, Binding>,
    original: BTreeMap<String, Binding>,
    pending: BTreeMap<String, Call>,
    deferred: Vec<Answer>,
    checks: Vec<Checkpoint>,
}

struct Checkpoint {
    call: Call,
    permit: oneshot::Sender<Option<Permit>>,
}

struct Permit(Option<Report>);

impl Permit {
    fn current(&self) -> bool {
        self.0.as_ref().is_none_or(Report::current)
    }
}

impl Held {
    pub(super) fn opening_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.openings.keys().copied()
    }

    pub(super) fn opening(&self, opening: u64) -> Option<ApprovalPin> {
        self.openings.get(&opening).map(|bound| bound.pin.clone())
    }

    pub(super) fn original(&self, key: &str) -> Option<Binding> {
        self.original.get(key).cloned()
    }

    pub(super) fn retire_opening(&mut self, opening: u64) {
        self.openings.remove(&opening);
        self.deferred
            .retain(|answer| !matches!(answer.call.kind, Kind::Read(id, _) if id == opening));
    }
}

/// A separate ticket for every handoff, even consecutive checks of one key.
/// Retiring the ticket and handing the request to the SDK are exclusive.
#[derive(Clone, Default)]
struct Ticket(Arc<AtomicU8>);

const OPENING: u8 = 0;
const HANDED_OFF: u8 = 1;
const RETIRED: u8 = 2;

impl Ticket {
    fn handoff(&self) -> bool {
        self.0
            .compare_exchange(OPENING, HANDED_OFF, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn retire(&self) -> bool {
        self.0.swap(RETIRED, Ordering::AcqRel) == HANDED_OFF
    }
}

#[derive(Clone)]
struct Call {
    binding: Binding,
    stamp: Option<ApprovalReadStamp>,
    ticket: Ticket,
    kind: Kind,
}

#[derive(Clone)]
enum Kind {
    Read(u64, Asked),
    Apply(String),
    Status(String),
}

impl Kind {
    fn key(&self) -> Option<&str> {
        match self {
            Self::Read(..) => None,
            Self::Apply(key) | Self::Status(key) => Some(key),
        }
    }
}

pub(crate) struct Answer {
    call: Call,
    /// A checkpoint refusal ends the call without handing off a request.
    reply: Option<Reply>,
}

impl Answer {
    pub(in crate::source) fn is_read(&self) -> bool {
        matches!(self.call.kind, Kind::Read(..))
    }
}

enum Reply {
    Wire(Result<Vec<u8>, CallError>),
    Pin(PinRefusal),
}

impl Answer {
    fn cannot_ask(&self) -> bool {
        matches!(&self.reply, Some(Reply::Wire(Err(CallError::Module(refusal))))
            if alfonso_core::wire::projects::cannot_ask(&refusal.code, refusal.detail.as_ref()))
    }
}

pub(in crate::source) enum OpenFailure {
    Wire(CallError),
    Pin(PinRefusal),
}

impl From<CallError> for OpenFailure {
    fn from(error: CallError) -> Self {
        PinRefusal::from_error(&error).map_or(Self::Wire(error), Self::Pin)
    }
}

fn current_origin(data: &Data) -> Option<AttemptOrigin> {
    crate::source::project_computers::approval_origin(data)
}

fn same_connection(expected: &AttemptOrigin, current: &AttemptOrigin) -> bool {
    compatible_opening(expected, current) && expected.service == current.service
}

/// If the stream of installed packages ends, a review may stay open while
/// the same service supplies a fresh list. The gap still breaks continuity
/// for a read or approval sent before the stream ended.
fn compatible_opening(expected: &AttemptOrigin, current: &AttemptOrigin) -> bool {
    expected.connection == current.connection
        && expected.epoch == current.epoch
        && !matches!((&expected.service, &current.service), (Some(a), Some(b)) if a.incarnation != b.incarnation)
        && !matches!((&expected.computer, &current.computer), (Some(a), Some(b)) if a != b)
}

pub(super) fn ask(s: &mut App, opening: u64, asked: Asked, pin: ApprovalPin) {
    if asked.route != HERE
        || !matches!(
            asked.request.op(),
            Op::CatalogReviewPrepare | Op::CatalogReviewGet | Op::CatalogReviewSource
        )
    {
        return;
    }
    let Some(origin) = current_origin(&s.data) else {
        return;
    };
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let Some(stamp) = held.approval_read_stamp() else {
        return;
    };
    let binding = Binding { pin, origin };
    let openings = &mut held.reviews.approval.openings;
    if asked.request.is_approval_prepare() {
        // Keep the binding even if dispatch is suspended, so a later source
        // range cannot go over the unpinned route used for Install or Update.
        openings.entry(opening).or_insert_with(|| binding.clone());
    }
    let Some(original) = openings.get_mut(&opening) else {
        return;
    };
    if original.pin != binding.pin
        || binding.origin.service.is_none()
        || !compatible_opening(&original.origin, &binding.origin)
    {
        return;
    }
    // Bind the new read to the current stream of installed packages, not
    // the one that ended. A directory refresh cannot erase a known id.
    original.origin.service.clone_from(&binding.origin.service);
    if original.origin.computer.is_none() {
        original
            .origin
            .computer
            .clone_from(&binding.origin.computer);
    }
    let request = super::accepting(s, asked.request.clone());
    dispatch(
        s,
        Call {
            binding,
            stamp: Some(stamp),
            ticket: Ticket::default(),
            kind: Kind::Read(opening, asked),
        },
        request,
    );
}

pub(super) fn send(
    s: &mut App,
    sent: Sent,
    opening: Option<u64>,
    pin: ApprovalPin,
    origin: AttemptOrigin,
) {
    if sent.route != HERE || !catalog_reads::is_local_approval(&s.data.cloud_catalog, &sent.key) {
        return;
    }
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let Some(attempt) = held.reviews.attempts.get(&sent.key) else {
        return;
    };
    let kind = match (sent.request.op(), &attempt.state) {
        (Op::CatalogReviewApply, AttemptState::Sent) if sent.request == attempt.tuple.request() => {
            Kind::Apply(sent.key.clone())
        }
        (Op::CatalogReviewStatus, AttemptState::Checking)
            if sent.request == wire::status(&sent.key) =>
        {
            Kind::Status(sent.key.clone())
        }
        _ => return,
    };
    let stamp = held.approval_read_stamp();
    let transport = &mut held.reviews.approval;
    if transport.pending.contains_key(&sent.key) {
        return;
    }
    let binding = Binding { pin, origin };
    if matches!(kind, Kind::Apply(_)) {
        if transport.original.contains_key(&sent.key) {
            return;
        }
        // A ready review can resume on the same service with no further
        // source reads. Its opening then still names the previous watch,
        // but the approval press and its call must use the same stream
        // of installed packages.
        if stamp.is_none()
            || !attempt
                .origin
                .as_ref()
                .is_some_and(|pressed| pressed.uninterrupted_with(&binding.origin))
            || !opening
                .and_then(|id| transport.openings.get(&id))
                .is_some_and(|checked| {
                    checked.pin == binding.pin
                        && checked.origin.service.is_some()
                        && compatible_opening(&checked.origin, &binding.origin)
                })
        {
            not_started(s, &sent);
            return;
        }
        transport.original.insert(sent.key.clone(), binding.clone());
    }
    let call = Call {
        binding,
        stamp,
        ticket: Ticket::default(),
        kind,
    };
    transport.pending.insert(sent.key, call.clone());
    dispatch(s, call, sent.request);
}

pub(super) fn not_started(s: &mut App, sent: &Sent) {
    let when = match sent.request.op() {
        Op::CatalogReviewApply => ApprovalInterruption::BeforeHandoff,
        Op::CatalogReviewStatus => ApprovalInterruption::Status,
        _ => return,
    };
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        held.reviews.attempts.approval_interrupted(&sent.key, when)
    });
}

impl Call {
    fn permitted(&self, data: &Data) -> bool {
        let held = Shown::peek(&data.cloud_catalog);
        if self.ticket.0.load(Ordering::Acquire) != OPENING
            || held.approval_pin() != ApprovalPinState::Ready(self.binding.pin.clone())
        {
            return false;
        }
        let Some(current) = current_origin(data) else {
            return false;
        };
        if !same_connection(&self.binding.origin, &current) {
            return false;
        }
        match &self.kind {
            Kind::Read(opening, _) => self.read_eligible(held, *opening),
            Kind::Apply(key) => {
                self.inventory_current(held)
                    && held.reviews.attempts.get(key).is_some_and(|attempt| {
                        attempt.state == AttemptState::Sent
                            && attempt
                                .origin
                                .as_ref()
                                .is_some_and(|original| original.uninterrupted_with(&current))
                    })
            }
            Kind::Status(key) => self.can_check_status(held, key, &current),
        }
    }

    fn inventory_current(&self, held: &catalog_reads::Held) -> bool {
        self.stamp
            .as_ref()
            .is_some_and(|stamp| held.approval_read_stamp().as_ref() == Some(stamp))
    }

    fn read_eligible(&self, held: &catalog_reads::Held, opening: u64) -> bool {
        self.inventory_current(held)
            && held
                .reviews
                .approval
                .openings
                .get(&opening)
                .is_some_and(|original| {
                    original.pin == self.binding.pin
                        && original.origin.uninterrupted_with(&self.binding.origin)
                })
    }

    fn can_check_status(
        &self,
        held: &catalog_reads::Held,
        key: &str,
        current: &AttemptOrigin,
    ) -> bool {
        let Some(attempt) = held.reviews.attempts.get(key) else {
            return false;
        };
        if attempt.state != AttemptState::Checking || !attempt.is_on(Some(current)) {
            return false;
        }
        let Some(original) = held.reviews.approval.original.get(key) else {
            return false;
        };
        if held.approval_pin_continuity(&original.pin) != PinContinuity::Replaced
            && original.origin.uninterrupted_with(current)
        {
            return true;
        }
        let Some(id) = current.computer.as_ref() else {
            return false;
        };
        let original_id = attempt
            .origin
            .as_ref()
            .and_then(|origin| origin.computer.as_ref());
        original_id == Some(id) && self.binding.origin.computer.as_ref() == Some(id)
    }
}

fn dispatch(s: &mut App, call: Call, request: Request) {
    let Some(live) = s.live.as_ref().filter(|_| call.permitted(&s.data)) else {
        answer_now(s, call, None);
        return;
    };
    let out = live.out.clone();
    #[cfg(test)]
    if let Some(routes) = Shown::peek(&s.data.cloud_catalog).approval_routes.clone() {
        let calls = Shown::peek(&s.data.cloud_catalog)
            .calls
            .clone()
            .expect("offline requests");
        live.runtime.spawn(async move {
            let reply = run(
                &out,
                &call,
                || true,
                async || routes.open(&call.binding.pin.target).await,
                async |handle| routes.request(handle, request, calls).await,
            )
            .await;
            deliver(&out, call, reply);
            routes.finished();
        });
        return;
    }
    let Some(consumer) = live.consumer.get().cloned() else {
        answer_now(s, call, None);
        return;
    };
    live.runtime.spawn(async move {
        let reply = route(&out, &call, &consumer, request).await;
        deliver(&out, call, reply);
    });
}

async fn route(out: &Out, call: &Call, consumer: &SubcConsumer, request: Request) -> Option<Reply> {
    let ((target, identity, body), options) = request.route_parts();
    let mut open = options.clone();
    open.route_retry = RetryBackoff {
        max_attempts: 1,
        ..open.route_retry
    };
    let deadline = Instant::now() + options.timeout;
    run(
        out,
        call,
        || consumer.current_epoch() == call.binding.pin.epoch,
        async move || {
            Some(
                consumer
                    .open_route_with_target_pin(
                        target,
                        identity,
                        call.binding.pin.target.clone(),
                        open,
                    )
                    .await
                    .map_err(OpenFailure::from),
            )
        },
        async move |handle| {
            let mut options = options;
            options.timeout = deadline.saturating_duration_since(Instant::now());
            let (_, reply) = consumer.request_cancellable_with_reply(&handle, body, false, options);
            Some(reply.await.map(|reply| reply.into_body()))
        },
    )
    .await
}

async fn checkpoint(out: &Out, call: &Call) -> Option<Permit> {
    let call = call.clone();
    let (permit, take) = oneshot::channel();
    if !out.change(move |data| {
        Shown::quiet(&mut data.cloud_catalog)
            .reviews
            .approval
            .checks
            .push(Checkpoint { call, permit });
    }) {
        return None;
    }
    take.await.ok().flatten()
}

/// The test stand-in substitutes exactly the open and handle calls, not the
/// checkpoints or ticket used by the real transport.
async fn run<H>(
    out: &Out,
    call: &Call,
    epoch_current: impl Fn() -> bool,
    open: impl AsyncFnOnce() -> Option<Result<H, OpenFailure>>,
    request: impl AsyncFnOnce(H) -> Option<Result<Vec<u8>, CallError>>,
) -> Option<Reply> {
    if !checkpoint(out, call).await?.current() || !epoch_current() {
        return None;
    }
    let handle = match open().await? {
        Ok(handle) => handle,
        Err(OpenFailure::Wire(error)) => return Some(Reply::Wire(Err(error))),
        Err(OpenFailure::Pin(refused)) => return Some(Reply::Pin(refused)),
    };
    if !checkpoint(out, call).await?.current() || !epoch_current() || !call.ticket.handoff() {
        return None;
    }
    request(handle).await.map(Reply::Wire)
}

fn answer_now(s: &mut App, call: Call, reply: Option<Reply>) {
    Shown::quiet(&mut s.data.cloud_catalog)
        .events
        .push(event(call, reply));
    s.wake_for_poll();
}

fn deliver(out: &Out, call: Call, reply: Option<Reply>) {
    out.change(move |data| {
        Shown::quiet(&mut data.cloud_catalog)
            .events
            .push(event(call, reply))
    });
}

fn event(call: Call, reply: Option<Reply>) -> CatalogEvent {
    CatalogEvent::Review(Event::Pinned(Box::new(Answer { call, reply })))
}

fn interrupt(held: &mut catalog_reads::Held, key: &str, call: &Call) -> bool {
    let handed_off = call.ticket.retire();
    let when = match call.kind {
        Kind::Apply(_) if handed_off => ApprovalInterruption::AfterHandoff,
        Kind::Apply(_) => ApprovalInterruption::BeforeHandoff,
        Kind::Status(_) => ApprovalInterruption::Status,
        Kind::Read(..) => return false,
    };
    held.reviews.approval.pending.remove(key);
    held.reviews.attempts.approval_interrupted(key, when)
}

fn replaced(
    held: &catalog_reads::Held,
    binding: &Binding,
    current: Option<&AttemptOrigin>,
) -> bool {
    held.approval_pin_continuity(&binding.pin) == PinContinuity::Replaced
        || current.is_none_or(|current| !same_connection(&binding.origin, current))
}

/// A lost connection or a replaced spawn is not a verdict on a write that
/// reached the transport. Retire the ticket even when its reply is still out.
fn reconcile(held: &mut catalog_reads::Held, current: Option<&AttemptOrigin>) -> bool {
    let retired: Vec<_> = held
        .reviews
        .approval
        .openings
        .iter()
        .filter(|(_, binding)| {
            held.approval_pin_continuity(&binding.pin) == PinContinuity::Replaced
                || current.is_none_or(|now| !compatible_opening(&binding.origin, now))
        })
        .map(|(opening, _)| *opening)
        .collect();
    for opening in retired {
        held.reviews.retire_approval_opening(opening);
    }
    let stale: Vec<_> = held
        .reviews
        .approval
        .pending
        .iter()
        .filter(|(key, call)| {
            replaced(held, &call.binding, current)
                || (matches!(call.kind, Kind::Status(_))
                    && !held
                        .reviews
                        .attempts
                        .get(key)
                        .is_some_and(|attempt| attempt.is_on(current)))
        })
        .map(|(key, call)| (key.clone(), call.clone()))
        .collect();
    let mut changed = false;
    for (key, call) in stale {
        changed |= interrupt(held, &key, &call);
    }
    let applying: Vec<_> = held
        .reviews
        .approval
        .original
        .iter()
        .filter(|(key, original)| {
            held.reviews
                .attempts
                .get(key)
                .is_some_and(|attempt| attempt.state == AttemptState::Applying)
                && replaced(held, original, current)
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in applying {
        changed |= held
            .reviews
            .attempts
            .approval_interrupted(&key, ApprovalInterruption::AfterHandoff);
    }
    changed
}

/// Check replies after draining the installed-watch notices: a notice can
/// retire a prepare or source range from earlier in the same drain.
pub(in crate::source) fn arrivals(s: &mut App, mut answers: Vec<Answer>) -> bool {
    let current = current_origin(&s.data);
    let mut arrived = false;
    let mut changed = false;
    let mut cannot_ask = false;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        changed |= reconcile(held, current.as_ref());
        let mut waiting = std::mem::take(&mut held.reviews.approval.deferred);
        waiting.append(&mut answers);
        for answer in waiting {
            let refusal = answer.cannot_ask();
            let landed = finish(held, current.as_ref(), answer, &mut arrived);
            changed |= landed;
            cannot_ask |= landed && refusal;
        }
        changed
    });
    if cannot_ask {
        s.data.operator_prompt_after_refusal(true);
    }
    if arrived || cannot_ask {
        s.wake_for_poll();
    }
    // Transport checkpoints use facts after applying the installed-watch
    // notices, not the previous window state while the inbox is draining.
    let checks = std::mem::take(
        &mut Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .approval
            .checks,
    );
    for Checkpoint { call, permit } in checks {
        let checked = call
            .permitted(&s.data)
            .then(|| Permit(Shown::peek(&s.data.cloud_catalog).approval_catalog.report()));
        let _ = permit.send(checked);
    }
    changed
}

/// A write reply can invalidate a list read queued behind it in the inbox.
pub(in crate::source) fn write_arrived(s: &mut App, answer: Answer) -> bool {
    let current = current_origin(&s.data);
    let cannot_ask = answer.cannot_ask();
    let mut changed = false;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        changed = finish(held, current.as_ref(), answer, &mut false);
        changed
    });
    if changed && cannot_ask {
        s.data.operator_prompt_after_refusal(true);
        s.wake_for_poll();
    }
    changed
}

fn finish(
    held: &mut catalog_reads::Held,
    current: Option<&AttemptOrigin>,
    answer: Answer,
    arrived: &mut bool,
) -> bool {
    let call = &answer.call;
    if let Some(key) = call.kind.key()
        && !held
            .reviews
            .approval
            .pending
            .get(key)
            .is_some_and(|pending| Arc::ptr_eq(&call.ticket.0, &pending.ticket.0))
    {
        return false;
    }
    if replaced(held, &call.binding, current) {
        return false;
    }
    let active = held.approval_pin_continuity(&call.binding.pin) == PinContinuity::Current;
    if let Kind::Read(opening, _) = call.kind {
        if !call.read_eligible(held, opening) {
            return false;
        }
        if !active {
            // Return the waiting ticket's result only if the same service
            // comes back. Keep the outcome, not the request to send again.
            held.reviews.approval.deferred.push(answer);
            return false;
        }
    }
    let Answer { call, reply } = answer;
    let refused = match reply.as_ref() {
        Some(Reply::Pin(refused)) => Some(*refused),
        Some(Reply::Wire(Err(error))) => PinRefusal::from_error(error),
        _ => None,
    };
    if let Some(refused) = refused
        && held
            .approval_catalog
            .route_refused(&call.binding.pin, refused)
    {
        reconcile(held, current);
        return true;
    }
    match &call.kind {
        Kind::Read(opening, asked) => {
            let reply = match reply {
                Some(Reply::Wire(reply)) => reply,
                Some(Reply::Pin(_)) => return false,
                None => {
                    const WHY: &str = "approval read interrupted";
                    Err(if call.ticket.0.load(Ordering::Acquire) == HANDED_OFF {
                        CallError::OutcomeUnknown(WHY.into())
                    } else {
                        alfonso_core::wire::withheld(WHY)
                    })
                }
            };
            let Some(stamp) = call.stamp else {
                return false;
            };
            held.reviews
                .queue_approval_arrival(super::read(*opening, asked.clone(), reply), stamp);
            *arrived = true;
            false
        }
        Kind::Apply(key) | Kind::Status(key) => {
            if call.ticket.0.load(Ordering::Acquire) != HANDED_OFF {
                return interrupt(held, key, &call);
            }
            let Some(Reply::Wire(reply)) = reply else {
                return interrupt(held, key, &call);
            };
            if !active {
                // A catalog pause isn't evidence that the earlier write or
                // status answer belongs to a different spawn.
                held.reviews.approval.deferred.push(Answer {
                    call,
                    reply: Some(Reply::Wire(reply)),
                });
                return false;
            }
            held.reviews.approval.pending.remove(key);
            call.ticket.retire();
            if matches!(call.kind, Kind::Apply(_)) {
                catalog_reads::local_outcome_on(held, key, current, |attempts| {
                    attempts.apply_answered(key, wire::apply_reply(reply))
                })
            } else {
                catalog_reads::local_outcome_on(held, key, current, |attempts| {
                    attempts.status_answered(key, wire::status_reply(reply))
                })
            }
        }
    }
}
