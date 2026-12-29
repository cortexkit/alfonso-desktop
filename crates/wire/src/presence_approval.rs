//! Queue and answer a paired computer's requests for proof of operator presence.
//! The caller drives the watch and clock. The rules emit plans, not writes.

use std::{collections::HashMap, sync::Arc, time::Instant};

use subc_client_rs::CallError;

use crate::{
    approval_registration::{ConnectedDevices, PresenceBinding, Rules as Registration},
    operator_review::ReceiptClock,
    wire::conn::PresenceReplyRoute,
    wire::paired_approval::{
        PairingFacts, Plan, ReplyError,
        presence::{
            AnswerRefusal, EndReason, MalformedNotice, PresenceRequest, WatchNotice, decode_answer,
            decode_watch_notice,
        },
    },
};

mod answering;
mod dismissed;
mod results;
mod review_answers;
mod reviews;
pub use crate::wire::paired_approval::presence::PresenceWatchMode;
pub use answering::{
    AnswerError, Decision, PreparedAnswer, Send, SignError, Signer, SigningInput, SigningJob,
    SigningResult,
};
pub use dismissed::{Dismissed, FILE as CLOSED_CONFIRMATIONS_FILE};
pub use results::{AnswerFor, AnswerOutcome};
pub use review_answers::{
    ReviewAnswerError, ReviewAnswerReceipt, ReviewAnswerStatus, ReviewPrompt, ReviewSend,
    ReviewSigner, ReviewSigningInput, ReviewSigningJob, ReviewSigningMaterial, ReviewSigningResult,
};
pub use reviews::{ReviewAuthority, ReviewChange, ReviewRow, WatchUpdate};

#[cfg(test)]
mod tests;

const HARD_END_GRACE_MS: u64 = 10_000;

/// One opening of the watch on a particular paired computer. Old events and
/// stream ends must carry their original watch, not the most recent opening.
#[derive(Clone, Debug)]
pub struct Watch {
    origin: Arc<()>,
    computer: String,
    generation: u64,
    mode: PresenceWatchMode,
}

impl PartialEq for Watch {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin)
            && self.computer == other.computer
            && self.generation == other.generation
    }
}

impl Eq for Watch {}

impl Watch {
    pub fn plan(&self) -> Plan {
        self.mode.plan(&self.computer)
    }

    pub fn mode(&self) -> PresenceWatchMode {
        self.mode
    }
}

/// The request is no longer in the queue. The original notice is remembered
/// until its hard end even when an answer or end removes it earlier.
#[derive(Debug, PartialEq, Eq)]
pub struct Exit {
    pub computer: String,
    pub request_id: String,
    pub reason: ExitReason,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExitReason {
    Watch(EndReason),
    Answered,
    Expired,
    /// Callosum no longer knows the request; it might have been answered or withdrawn.
    UnknownRequest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    Ready,
    Checking,
    Missing,
}

impl Setup {
    fn for_computer(registration: &Registration, computer: &str) -> Self {
        match registration.connected_devices(computer) {
            Some(ConnectedDevices::Registered) => Self::Ready,
            Some(
                ConnectedDevices::Unknown
                | ConnectedDevices::Confirming
                | ConnectedDevices::ConfirmOutcomeUnknown,
            ) => Self::Checking,
            _ => Self::Missing,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Answerable,
    /// The notice's hash does not match the summary. Only decline is possible.
    BadStatement,
    WatchClosed,
    SetupRequired,
    WrongFacts,
    Expired,
    Reserved,
    OutcomeUnknown,
}

impl Availability {
    fn answerable(self) -> bool {
        matches!(self, Self::Answerable | Self::BadStatement)
    }
}

pub struct Row<'a> {
    /// The transport fingerprint, not the notice's remote static key.
    pub computer: &'a str,
    pub request: &'a PresenceRequest,
    pub setup: Setup,
    pub availability: Availability,
    pub refusal: Option<&'a AnswerRefusal>,
}

/// Correlates a single outstanding answer. Clones report outcomes for the same
/// attempt; none can issue another plan or complete a later attempt.
#[derive(Clone)]
pub struct Receipt {
    watch: Watch,
    request_id: String,
    attempt: Arc<()>,
}

impl Receipt {
    fn new(watch: Watch, request_id: String) -> Self {
        Self {
            watch,
            request_id,
            attempt: Arc::new(()),
        }
    }

    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.attempt, &other.attempt)
    }
}

enum Phase {
    Open,
    Signing(Receipt),
    Sending(Receipt),
    OutcomeUnknown,
    Conflicted,
    Ended,
}

#[derive(Clone, Default)]
struct ShortOpening(Arc<()>);

impl PartialEq for ShortOpening {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ShortOpening {}

struct Entry {
    watch: Watch,
    request: PresenceRequest,
    request_ref: Option<String>,
    opening: ShortOpening,
    phase: Phase,
    refusal: Option<AnswerRefusal>,
}

impl Entry {
    fn has_id(&self, computer: &str, request_id: &str) -> bool {
        self.watch.computer == computer && self.request.request_id == request_id
    }

    fn hard_end(&self) -> u64 {
        hard_end_ms(&self.request)
    }

    fn exit(&self, reason: ExitReason) -> Exit {
        Exit {
            computer: self.watch.computer.clone(),
            request_id: self.request.request_id.clone(),
            reason,
        }
    }

    fn end(&mut self, reason: ExitReason) -> Exit {
        self.phase = Phase::Ended;
        self.exit(reason)
    }

    fn binding(&self, registration: &Registration) -> Result<PresenceBinding, Availability> {
        let binding = registration
            .presence_binding(&self.watch.computer)
            .ok_or(Availability::SetupRequired)?;
        if binding.facts.pairing != self.request.pairing {
            return Err(Availability::WrongFacts);
        }
        Ok(binding)
    }
}

/// Until when a short request is retained, on the clock of the computer that filed it.
pub fn hard_end_ms(request: &PresenceRequest) -> u64 {
    request.expires_at_ms.saturating_add(HARD_END_GRACE_MS)
}

pub struct Rules {
    origin: Arc<()>,
    generation: u64,
    live: HashMap<String, Live>,
    // Insertion order chooses the oldest answerable request, across computers.
    queue: Vec<Entry>,
    dismissed: Dismissed,
    reviews: reviews::Reviews,
    results: results::Results,
}

struct Live {
    generation: u64,
    replaying: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            origin: Arc::new(()),
            generation: 0,
            live: HashMap::new(),
            queue: Vec::new(),
            dismissed: Dismissed::default(),
            reviews: reviews::Reviews::default(),
            results: results::Results::default(),
        }
    }
}

impl Rules {
    pub fn open_watch(&mut self, computer: &str) -> Watch {
        self.open_watch_with_mode(computer, PresenceWatchMode::Shared)
    }

    /// Record the mode of the watch that actually opened, after any refusal and
    /// fallback. The transport must close its old subscription before replacing it.
    pub fn open_watch_with_mode(&mut self, computer: &str, mode: PresenceWatchMode) -> Watch {
        self.generation = self.generation.checked_add(1).expect("watch generation");
        self.live.insert(
            computer.into(),
            Live {
                generation: self.generation,
                replaying: mode.results(),
            },
        );
        self.reviews.forget_watch(computer);
        Watch {
            origin: self.origin.clone(),
            computer: computer.into(),
            generation: self.generation,
            mode,
        }
    }

    /// Report `Watch::ended()` after the stream stops yielding events. A clean
    /// end and a failure both invalidate answers, without withdrawing requests.
    /// The result is returned for the caller to handle, unless the watch is stale.
    pub fn watch_finished(
        &mut self,
        watch: &Watch,
        end: Result<(), CallError>,
    ) -> Option<Result<(), CallError>> {
        if !self.is_live(watch) {
            return None;
        }
        self.live.remove(&watch.computer);
        self.reviews.forget_watch(&watch.computer);
        Some(end)
    }

    fn is_live(&self, watch: &Watch) -> bool {
        Arc::ptr_eq(&watch.origin, &self.origin)
            && self
                .live
                .get(&watch.computer)
                .is_some_and(|live| live.generation == watch.generation)
    }

    /// Whether a watch on `computer` is open, so the end of a request whose
    /// answer's result never came can still arrive on it.
    pub fn watching(&self, computer: &str) -> bool {
        self.live.contains_key(computer)
    }

    /// Feed one event from the watch. An end for a known request applies even
    /// if that request was not redelivered on the live generation. `now_ms`
    /// is on the watch's computer.
    pub fn watch_event(
        &mut self,
        watch: &Watch,
        pairing: Option<&PairingFacts>,
        bytes: &[u8],
        now_ms: u64,
    ) -> Result<Option<Exit>, MalformedNotice> {
        if !self.is_live(watch) {
            return Ok(None);
        }
        if watch.mode.reviews() || watch.mode.results() {
            return Err(MalformedNotice);
        }
        Ok(self
            .apply_notice(watch, pairing, bytes, now_ms, None, None)?
            .short_exit)
    }

    /// Feed the original bytes and the clock pair sampled by the transport at
    /// receipt. The current clocks account for time spent waiting in the queue.
    /// `now_ms` is on the watch's computer and applies only to short requests;
    /// full reviews use their own deadline on `now`.
    pub fn watch_event_at(
        &mut self,
        watch: &Watch,
        registration: &Registration,
        bytes: &[u8],
        (receipt, reply_route): (ReceiptClock, Option<PresenceReplyRoute>),
        now_ms: u64,
        now: Instant,
    ) -> Result<WatchUpdate, MalformedNotice> {
        self.apply_notice(
            watch,
            registration
                .last_known_facts(&watch.computer)
                .map(|facts| &facts.pairing),
            bytes,
            now_ms,
            Some((registration, receipt, now)),
            reply_route,
        )
    }

    fn apply_notice(
        &mut self,
        watch: &Watch,
        pairing: Option<&PairingFacts>,
        bytes: &[u8],
        now_ms: u64,
        review_clock: Option<(&Registration, ReceiptClock, Instant)>,
        reply_route: Option<PresenceReplyRoute>,
    ) -> Result<WatchUpdate, MalformedNotice> {
        if !self.is_live(watch) {
            return Ok(WatchUpdate::default());
        }
        let review_peer =
            (watch.mode.reviews() && review_clock.is_some()).then_some(watch.computer.as_str());
        let mut update = WatchUpdate::default();
        match decode_watch_notice(bytes, review_peer, watch.mode.results())? {
            WatchNotice::Result(result) if watch.mode.results() => {
                let (registration, _, now) = review_clock.ok_or(MalformedNotice)?;
                update.outcome = self.apply_answer_result(watch, registration, result, now);
            }
            WatchNotice::Replayed if watch.mode.results() => {
                self.live.get_mut(&watch.computer).unwrap().replaying = false;
            }
            WatchNotice::Result(_) | WatchNotice::Replayed => return Err(MalformedNotice),
            WatchNotice::Short(request, request_ref) => {
                // The same shared request id goes to several devices, each
                // with its own pairing. A notice for another device must not
                // occupy this device's slot or open the setup dialog.
                if request.broadcast_name().is_some() && pairing != Some(&request.pairing) {
                    return Err(MalformedNotice);
                }
                if let Some((registration, _, _)) = review_clock.filter(|_| review_peer.is_some())
                    && !reviews::matches_current_pairing(registration, watch, &request.pairing)
                {
                    return Err(MalformedNotice);
                }
                if now_ms < request.expires_at_ms {
                    update.review = self.correlate_short(
                        watch,
                        &request,
                        &request_ref,
                        now_ms,
                        review_clock.map(|(_, _, now)| now),
                    );
                }
                if self.reviews.blocks_short(watch, &request.request_id) {
                    self.conflict_short(watch, &request.request_id);
                    return Ok(update);
                }
                if self.dismissed.contains(&request) {
                    return Ok(update);
                }
                if let Some(entry) = self.entry_mut(&watch.computer, &request.request_id) {
                    // Replaying a shared request can make it visible again, but
                    // never transfers a pending signature to the new watch.
                    if matches!(entry.phase, Phase::Conflicted) && now_ms < request.expires_at_ms {
                        *entry = Entry {
                            watch: watch.clone(),
                            request,
                            request_ref,
                            opening: ShortOpening::default(),
                            phase: Phase::Open,
                            refusal: None,
                        };
                    } else if (matches!(entry.phase, Phase::Open)
                        || (request.broadcast_name().is_some()
                            && !matches!(entry.phase, Phase::Ended)))
                        && watch.generation > entry.watch.generation
                        && entry.request == request
                        && entry.request_ref == request_ref
                        && now_ms < entry.hard_end()
                    {
                        entry.watch = watch.clone();
                    }
                } else if now_ms < hard_end_ms(&request) {
                    self.queue.push(Entry {
                        watch: watch.clone(),
                        request,
                        request_ref,
                        opening: ShortOpening::default(),
                        phase: Phase::Open,
                        refusal: None,
                    });
                }
            }
            WatchNotice::Full(notice) => {
                let (registration, receipt, now) = review_clock.ok_or(MalformedNotice)?;
                update.review = Some(self.review_open(
                    watch,
                    registration,
                    notice,
                    receipt,
                    reply_route,
                    (now_ms, now),
                )?);
            }
            WatchNotice::End {
                request_id,
                request_ref,
                reason,
                full_end_shape,
            } => {
                let mut change = self.reviews.end(
                    watch,
                    &request_id,
                    request_ref.as_deref(),
                    &reason,
                    full_end_shape,
                )?;
                if change.is_none()
                    && let Some((registration, _, _)) = review_clock
                {
                    change = self.reviews.end_without_open(
                        watch,
                        registration,
                        &request_id,
                        request_ref.as_deref(),
                        &reason,
                        full_end_shape,
                    )?;
                }
                if let Some(change) = change {
                    update.review = Some(change);
                } else {
                    update.short_exit = self
                        .entry_mut(&watch.computer, &request_id)
                        .filter(|entry| {
                            !matches!(entry.phase, Phase::Conflicted | Phase::Ended)
                                && now_ms < entry.hard_end()
                        })
                        .map(|entry| {
                            // Connected Devices sends "answered" to the
                            // device whose answer it took, and usually
                            // before that answer's own reply. Every other
                            // device is told "withdrawn".
                            let own = matches!(reason, EndReason::Answered)
                                && matches!(entry.phase, Phase::Sending(_) | Phase::OutcomeUnknown);
                            entry.end(if own {
                                ExitReason::Answered
                            } else {
                                ExitReason::Watch(reason)
                            })
                        });
                }
            }
        }
        Ok(update)
    }

    /// Advance the queue on each filing computer's clock. Already reported
    /// exits are forgotten at the hard end without reporting a second exit.
    pub fn expire(&mut self, now_on: impl Fn(&str) -> u64) -> Vec<Exit> {
        self.reviews.expire(&now_on, None);
        let mut exits = Vec::new();
        self.queue.retain(|entry| {
            let keep = now_on(&entry.watch.computer) < entry.hard_end();
            if !keep && !matches!(entry.phase, Phase::Conflicted | Phase::Ended) {
                exits.push(entry.exit(ExitReason::Expired));
            }
            keep
        });
        exits
    }

    pub fn rows<'a, 'r, F: Fn(&str) -> u64>(
        &'a self,
        registration: &'r Registration,
        now_on: F,
    ) -> impl Iterator<Item = Row<'a>> + use<'a, 'r, F> {
        self.queue.iter().filter_map(move |entry| {
            let now_ms = now_on(&entry.watch.computer);
            if matches!(entry.phase, Phase::Conflicted | Phase::Ended)
                || self
                    .reviews
                    .blocks_short(&entry.watch, &entry.request.request_id)
                || now_ms >= entry.hard_end()
            {
                return None;
            }
            // A shared request could have been answered on another device
            // while disconnected. Wait for a fresh notice on the new watch.
            if entry.request.broadcast_name().is_some()
                && (!self.is_live(&entry.watch)
                    || now_ms >= entry.request.expires_at_ms
                    || registration
                        .last_known_facts(&entry.watch.computer)
                        .is_some_and(|facts| facts.pairing != entry.request.pairing))
            {
                return None;
            }
            Some(Row {
                computer: &entry.watch.computer,
                request: &entry.request,
                setup: Setup::for_computer(registration, &entry.watch.computer),
                availability: self.availability(entry, registration, now_ms),
                refusal: entry.refusal.as_ref(),
            })
        })
    }

    pub fn current<'a>(
        &'a self,
        registration: &Registration,
        now_on: impl Fn(&str) -> u64,
    ) -> Option<Row<'a>> {
        self.rows(registration, now_on)
            .find(|row| row.availability.answerable())
    }

    fn entry_mut(&mut self, computer: &str, request_id: &str) -> Option<&mut Entry> {
        self.queue
            .iter_mut()
            .find(|entry| entry.has_id(computer, request_id))
    }

    fn availability(
        &self,
        entry: &Entry,
        registration: &Registration,
        now_ms: u64,
    ) -> Availability {
        if self
            .reviews
            .blocks_short(&entry.watch, &entry.request.request_id)
        {
            return Availability::WrongFacts;
        }
        match entry.phase {
            Phase::Signing(_) | Phase::Sending(_) => return Availability::Reserved,
            Phase::OutcomeUnknown => return Availability::OutcomeUnknown,
            Phase::Conflicted => return Availability::WrongFacts,
            Phase::Ended => unreachable!("ended requests are not queued"),
            Phase::Open => {}
        }
        if now_ms >= entry.request.expires_at_ms {
            Availability::Expired
        } else if !self.is_live(&entry.watch) {
            Availability::WatchClosed
        } else if let Err(reason) = entry.binding(registration) {
            reason
        } else if !entry.request.summary_matches() {
            Availability::BadStatement
        } else {
            Availability::Answerable
        }
    }

    /// Settle the one emitted plan. A malformed or lost reply cannot establish
    /// whether the answer reached Callosum, so it blocks any further answer.
    /// `now_ms` is on the computer that received the answer.
    pub fn answer_finished(
        &mut self,
        receipt: &Receipt,
        reply: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Option<Exit> {
        if matches!(reply, Err(CallError::NotSent(_))) {
            self.results.short_not_sent(receipt);
        }
        let entry = self.entry_mut(&receipt.watch.computer, &receipt.request_id)?;
        if !matches!(&entry.phase, Phase::Sending(held) if held.matches(receipt))
            || now_ms >= entry.hard_end()
        {
            return None;
        }
        let refusal = match reply {
            Ok(bytes) => match decode_answer(&bytes) {
                Ok(()) => return Some(entry.end(ExitReason::Answered)),
                Err(ReplyError::Refused(refusal)) => Some(refusal),
                Err(ReplyError::Malformed) => None,
            },
            Err(CallError::Module(body)) => {
                Some(AnswerRefusal::from_code(&body.code, body.detail.as_ref()))
            }
            Err(CallError::NotSent(_)) => {
                entry.phase = Phase::Open;
                return None;
            }
            Err(_) => None,
        };
        match refusal {
            Some(AnswerRefusal::UnknownRequest) => Some(entry.end(ExitReason::UnknownRequest)),
            Some(AnswerRefusal::Expired) => Some(entry.end(ExitReason::Expired)),
            Some(AnswerRefusal::Unknown(code)) if code == "fed_outcome_unknown" => {
                entry.phase = Phase::OutcomeUnknown;
                None
            }
            Some(refusal) => {
                entry.refusal = Some(refusal);
                entry.phase = Phase::Open;
                None
            }
            None => {
                entry.phase = Phase::OutcomeUnknown;
                None
            }
        }
    }
}
