//! The window side of answering a full review, from this computer's daemon
//! (`operator_local`) or from a paired computer (`review_answers`): what a
//! review's dialog may answer now, the press that answers it, and what
//! follows the press.
//!
//! A press acts only as its dialog drew it. The dialog draws each answer for
//! one opening and one version of what may answer the review, which this
//! module numbers ([`Operation::full_review`]). At the press it checks again,
//! before anything else, that the same opening still shows on top in its
//! window, uncovered and in sight for the input gate's wait
//! (`presence_review::revealed`); that the review is still open, before its
//! deadline, with the same authority it was drawn for; and only then asks the
//! window's gate, which uses the press once. Approve, whose answer opens the
//! system's check of the person, takes the app's one check in that same step
//! (`App::allows_verifying`): while any review's check is open, in any window
//! and from either source, Approve on every other review is drawn off and
//! does nothing, while Decline, which opens no check, still answers.
//!
//! A paired Approve's check runs on a worker, which asks the window right
//! before it opens the check ([`may_verify`]) and hands the result back
//! ([`checked`]): a cover, a move to another window, a menu, a closed dialog
//! or a changed review since the press ends it with nothing sent. Taking the
//! window's focus, as the system's check does, is none of those. The app's
//! check is given back when the check returns, whatever came of it, or when
//! the work that carries the press's ticket is dropped before then; never
//! because a window, a dialog or a review's time ended while that work may
//! still run. The review's own attempt lasts until its answer's outcome is
//! known, in core. A local answer is the daemon's to check: it is handed
//! over at the press with the ticket, and the app's check is held until the
//! daemon's reply has come back.
//!
//! The person's own Close or Escape keeps a review from opening again by
//! itself until its time runs out, across new watches too ([`closed`]); a
//! review that ended is never offered again anyway. A shared review is
//! hidden here altogether; one only this computer can answer can still be
//! opened again from where it is listed.
//!
//! A review the person's own answer ended closes without a word. When a
//! local review is no longer listed, the system's prompt already tells the
//! person it is over. Expiry, a local withdrawal and the end of a paired
//! review that wasn't answered here still show a message for ten seconds.
//!
//! The steps that run off the window (a paired check and a paired send) are
//! handed out as typed work ([`take_checks`], [`take_sends`]), which the
//! live driver ([`live`]) runs. It also opens each new review's dialog.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alfonso_core::gate::{Operation, Verification, Verifying};
use alfonso_core::operator_review::{
    ReviewDeadline, ReviewFacts, ReviewIdentity, ReviewOrigin, ReviewScope,
    local::{LocalAuthority, LocalStatus},
};
use alfonso_core::panes::approval_key::{self as words, System};
use alfonso_core::presence_approval::{Availability, ReviewAnswerStatus, ReviewAuthority};
use alfonso_core::wire::paired_approval::presence::EndReason;
use rune::Tx;
use subc_client_rs::OperatorReviewDecision;
use tokio::sync::oneshot;

use super::super::{ApprovalKeys, operator_local};
use super::review_answers::{
    ReviewCheck, ReviewChecked, ReviewDispatch, ReviewReply, ReviewVerification,
};
use crate::dialog::one_holder::By;
use crate::dialog::presence::{APPROVE, DECLINE};
use crate::dialog::presence_review::{self, Answer, Card, Decision, Reveal, Standing, When};
use crate::state::{App, WindowId};

/// What the review dialogs of every window answer through.
#[derive(Default)]
pub(crate) struct Desk {
    /// The app's one system check of the person, for any review's Approve.
    verification: Verification,
    /// Every review a dialog was given, by its identity.
    reviews: HashMap<ReviewIdentity, Known>,
    /// Numbers the reviews and each version of their authority.
    issued: u64,
    /// Local answers handed to the daemon's service, until it has taken
    /// them and, for Approve, until its reply has come back.
    local: Vec<LocalHandoff>,
    /// Paired Approves whose system check has yet to open.
    checks: Vec<PairedCheck>,
    /// Paired answers ready to go to their computer.
    sends: Vec<ReviewDispatch>,
    /// Paired answers handed over that may still wait to go out.
    pub(in crate::source::approval_key) waiting: super::review_answers::Waiting,
    /// The reviews the person closed, until their deadline.
    closed: HashMap<ReviewIdentity, ReviewDeadline>,
    /// Whether another check was in progress when the windows last updated
    /// their Approve buttons. A cancelled task can free the check without
    /// notifying the window, so the poll looks for a change here too.
    stood_busy: bool,
    /// The reviews whose dialog has opened by itself, until their deadline.
    offered: HashMap<ReviewIdentity, ReviewDeadline>,
    result_offers: Vec<(ReviewIdentity, Card)>,
    /// What the driver's own work brought for the next poll.
    arrived: live::Arrived,
    /// Offers new reviews in a test, which has no live sources.
    #[cfg(test)]
    offers: bool,
}

/// One review as the dialogs know it.
struct Known {
    /// The number its dialogs are held by, under the one-holder rule.
    number: u64,
    /// What answers it now, and that authority's version, as last drawn.
    authority: Option<(Held, u64)>,
    /// Its deadline when last listed, which a closed review keeps.
    deadline: Option<ReviewDeadline>,
    /// The paired watch that listed it last: once that same watch no longer
    /// lists it, it ended; a new watch may yet list it again.
    listed_on: std::sync::Weak<()>,
    /// The verified name of its computer, and whether any of the person's
    /// devices may answer it, for the words it shows once no longer listed.
    computer: String,
    shared: bool,
    /// What its dialog does once it knows the review is over, even if the
    /// watch is later lost.
    ended: Option<End>,
    not_counted: Option<words::AnswerFailure>,
    /// The person's answer here that is on its way or may have arrived.
    answering: Option<Decision>,
    /// That answer ended the review: its dialogs close.
    answered: bool,
    /// When a dialog first said why the review ended.
    said: Option<Instant>,
}

#[derive(Clone, Copy)]
enum End {
    Silent,
    Says(&'static str),
}

impl End {
    fn standing(self, mut standing: Standing) -> Option<Standing> {
        match self {
            Self::Silent => None,
            Self::Says(words) => {
                standing.when = When::Ended(words);
                Some(standing)
            }
        }
    }
}

/// How long a dialog says why its review ended before it closes, as a short
/// request's does.
const SAID_FOR: Duration = Duration::from_secs(10);

/// What answers a review: the local service's authority for it, or the
/// paired watch's.
#[derive(Clone, PartialEq)]
enum Held {
    Local(LocalAuthority),
    Paired(ReviewAuthority),
}

/// A review as its source lists it now.
struct Listed<'a> {
    facts: &'a ReviewFacts,
    deadline: ReviewDeadline,
    held: Option<Held>,
    state: State,
}

#[derive(Clone, Copy)]
enum State {
    Local(LocalStatus),
    Paired {
        availability: Availability,
        answer: Option<ReviewAnswerStatus>,
    },
}

/// The press a check follows: its window, its opening, when that opening
/// came into sight, and the app's check it holds.
pub(crate) struct Handoff {
    window: WindowId,
    opening: u64,
    reveal: Reveal,
    ticket: Verifying,
}

/// A paired Approve whose system check has yet to open.
pub(crate) struct PairedCheck {
    check: ReviewCheck,
    handoff: Arc<Handoff>,
}

/// A paired Approve's check that has returned, for the window to take.
pub(crate) struct Checked {
    checked: ReviewChecked,
    handoff: Arc<Handoff>,
}

/// A local answer handed to the daemon's service.
struct LocalHandoff {
    identity: ReviewIdentity,
    /// Whether the service took it, until it says.
    heard: Option<oneshot::Receiver<bool>>,
    /// Whether it is an Approve. The service, not the window, holds the
    /// app's check for it, and gives it back when the daemon's reply has
    /// come back or when it won't send the answer at all.
    approve: bool,
    /// The service's count of the Approves it took and finished, and what
    /// it was at the handoff: it moves on once when the service takes the
    /// answer and once more when the daemon's reply comes back.
    count: Arc<AtomicU64>,
    at: u64,
}

const HELD: &str = "full-review";

impl ApprovalKeys {
    /// The app's one system check of the person, for any review's Approve.
    pub(crate) fn verification(&mut self) -> &mut Verification {
        &mut self.full_reviews.verification
    }

    /// Whether that check is open now.
    pub(crate) fn verifies(&self) -> bool {
        self.full_reviews.verification.busy()
    }
}

impl Desk {
    fn next(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    /// The number `identity`'s dialogs are held by, given on first sight.
    fn number(&mut self, identity: &ReviewIdentity) -> u64 {
        if let Some(known) = self.reviews.get(identity) {
            return known.number;
        }
        let number = self.next();
        self.reviews.insert(
            identity.clone(),
            Known {
                number,
                authority: None,
                deadline: None,
                listed_on: std::sync::Weak::new(),
                computer: String::new(),
                shared: false,
                ended: None,
                not_counted: None,
                answering: None,
                answered: false,
                said: None,
            },
        );
        number
    }

    /// The person's answer to `identity` was handed over.
    fn answering(&mut self, identity: &ReviewIdentity, decision: Decision) {
        if let Some(known) = self.reviews.get_mut(identity) {
            known.answering = Some(decision);
        }
    }

    fn identity_of(&self, held: &(String, String)) -> Option<ReviewIdentity> {
        (held.0 == HELD).then_some(())?;
        let number: u64 = held.1.parse().ok()?;
        self.reviews
            .iter()
            .find(|(_, known)| known.number == number)
            .map(|(identity, _)| identity.clone())
    }

    /// The version of `held` for `identity`'s dialogs: the one drawn before,
    /// unless what answers the review changed, even to the same facts.
    fn version(&mut self, identity: &ReviewIdentity, held: Option<Held>) -> Option<u64> {
        let fresh = self.issued + 1;
        let known = self.reviews.get_mut(identity)?;
        let Some(held) = held else {
            known.authority = None;
            return None;
        };
        if let Some((was, version)) = &known.authority
            && *was == held
        {
            return Some(*version);
        }
        known.authority = Some((held, fresh));
        self.issued = fresh;
        Some(fresh)
    }
}

/// `identity` as its source lists it now, if it does.
fn listed<'a>(
    keys: &'a ApprovalKeys,
    identity: &ReviewIdentity,
    now: Instant,
) -> Option<Listed<'a>> {
    match identity.origin() {
        ReviewOrigin::Local => {
            let (_, rows) = keys.local_reviews.as_ref()?;
            let (facts, deadline, _, status, authority) =
                rows.iter().find(|row| row.0.identity() == identity)?;
            Some(Listed {
                facts,
                deadline: *deadline,
                held: (*authority).map(Held::Local),
                state: State::Local(*status),
            })
        }
        ReviewOrigin::Paired(_) => {
            let row = keys
                .presence
                .review_rows(&keys.registration, now)
                .find(|row| row.facts.identity() == identity)?;
            Some(Listed {
                facts: row.facts,
                deadline: row.deadline,
                held: row.authority.cloned().map(Held::Paired),
                state: State::Paired {
                    availability: row.availability,
                    answer: row.answer_status,
                },
            })
        }
    }
}

/// Whether `identity`'s source follows its reviews now: for this computer,
/// while the local service has a complete list; for a paired computer, on
/// its open watch for full reviews, which `Paired` names.
enum Watching {
    No,
    Local,
    Paired(Arc<()>),
}

fn watching(keys: &ApprovalKeys, identity: &ReviewIdentity) -> Watching {
    match identity.origin() {
        ReviewOrigin::Local if keys.local_reviews.is_some() => Watching::Local,
        ReviewOrigin::Local => Watching::No,
        ReviewOrigin::Paired(peer) => keys
            .computers
            .get(peer)
            .and_then(|held| held.watch.as_ref())
            .filter(|run| run.ready && run.may_carry_reviews())
            .map_or(Watching::No, |run| Watching::Paired(run.visit.clone())),
    }
}

/// Where `identity` stands for its dialogs now, and the version of what
/// answers it, which the dialogs draw their answers for.
fn standing(keys: &mut ApprovalKeys, identity: &ReviewIdentity, now: Instant) -> Option<Standing> {
    let local = matches!(identity.origin(), ReviewOrigin::Local);
    let checking = keys.full_reviews.verification.busy();
    let check_missing = keys.system == System::Linux && keys.daemon.is_none();
    let watching = watching(keys, identity);
    let found = listed(keys, identity, now).map(|listed| {
        let facts = listed.facts.presentation();
        (
            listed.deadline,
            listed.held.filter(|_| !listed.deadline.is_expired(now)),
            listed.state,
            facts.computer_name().to_owned(),
            facts.scope() == ReviewScope::Shared,
        )
    });
    let watch_open = match identity.origin() {
        ReviewOrigin::Paired(peer) => keys.watch_open(peer),
        ReviewOrigin::Local => !matches!(watching, Watching::No),
    };
    let desk = &mut keys.full_reviews;
    let mut standing = Standing {
        when: When::Left(Duration::ZERO),
        cancelled: false,
        refusal: None,
        status: None,
        approve: None,
        decline: None,
        answering: None,
    };
    if let Some(failure) = desk
        .reviews
        .get(identity)
        .and_then(|known| known.not_counted)
    {
        desk.version(identity, None);
        standing.when = When::NotCounted(failure);
        return Some(standing);
    }
    let Some((deadline, held, state, computer, shared)) = found else {
        desk.version(identity, None);
        let known = desk.reviews.get_mut(identity)?;
        // While the watch is away, the service can still be checking a
        // press it took here. A complete list, or the review's expiry,
        // ends the dialog even if that press hasn't had a reply.
        let answering = local
            && matches!(watching, Watching::No)
            && known.ended.is_none()
            && known.answering.is_some()
            && known
                .deadline
                .is_some_and(|deadline| !deadline.is_expired(now));
        if known.answered || answering {
            standing.answering = known.answering;
            standing.when = When::Left(
                known
                    .deadline
                    .map_or(Duration::ZERO, |deadline| deadline.remaining(now)),
            );
            return Some(standing);
        }
        if let Some(end) = known.ended {
            return end.standing(standing);
        }
        // The local service lists every open review once its list is
        // complete; a paired watch, those it carried since it opened.
        let ended = match &watching {
            Watching::No => false,
            Watching::Local => true,
            Watching::Paired(watch) => known
                .listed_on
                .upgrade()
                .is_some_and(|listed| Arc::ptr_eq(&listed, watch)),
        };
        let end = match known.deadline {
            Some(deadline) if deadline.is_expired(now) => End::Says(words::EXPIRED),
            _ if ended && local => End::Silent,
            _ if ended && known.shared => End::Says(words::SHARED_ENDED),
            _ if ended => End::Says(words::ALREADY_ANSWERED),
            // Its watch went, or a new one hasn't listed it yet: it can't
            // be answered until it is listed again.
            Some(deadline) => {
                standing.status = Some(if local {
                    words::LOCAL_WATCH_CLOSED.into()
                } else {
                    words::watch_closed(&known.computer)
                });
                standing.when = When::Left(deadline.remaining(now));
                return Some(standing);
            }
            None => End::Says(words::ALREADY_ANSWERED),
        };
        known.ended = Some(end);
        if matches!(end, End::Silent) {
            // If the service lists it as open again, it can open a fresh
            // dialog. The person's own Close is still remembered separately.
            desk.offered.remove(identity);
        }
        return end.standing(standing);
    };
    let end = if deadline.is_expired(now) {
        Some(words::EXPIRED)
    } else {
        match state {
            State::Local(LocalStatus::Expired)
            | State::Paired {
                answer: Some(ReviewAnswerStatus::Expired),
                ..
            } => Some(words::EXPIRED),
            State::Paired {
                answer: Some(ReviewAnswerStatus::NoLongerOpen),
                ..
            } => Some(if shared {
                words::SHARED_ENDED
            } else {
                words::ALREADY_ANSWERED
            }),
            _ => None,
        }
    };
    if let Some(known) = desk.reviews.get_mut(identity) {
        known.deadline = Some(deadline);
        if let Some(words) = end {
            known.ended.get_or_insert(End::Says(words));
        } else {
            // Listed as open again, so its earlier end no longer describes it.
            known.ended = None;
            known.said = None;
        }
        known.listed_on = match &watching {
            Watching::Paired(watch) => Arc::downgrade(watch),
            Watching::No | Watching::Local => std::sync::Weak::new(),
        };
        known.computer.clone_from(&computer);
        known.shared = shared;
        match state {
            State::Paired { answer, .. } => match answer {
                Some(ReviewAnswerStatus::Acknowledged) => known.answered = true,
                Some(
                    ReviewAnswerStatus::Checking
                    | ReviewAnswerStatus::Sending
                    | ReviewAnswerStatus::OutcomeUnknown,
                ) => {}
                _ => known.answering = None,
            },
            State::Local(LocalStatus::Confirmed | LocalStatus::Declined) => known.answered = true,
            // The daemon's reply says what became of a local answer
            // ([`replied_here`]).
            State::Local(_) => {}
        }
        let unknown = matches!(
            state,
            State::Local(LocalStatus::OutcomeUnknown)
                | State::Paired {
                    answer: Some(ReviewAnswerStatus::OutcomeUnknown),
                    ..
                }
        );
        standing.answering = known.answering.filter(|_| !unknown);
    }
    if let Some(closed) = desk.closed.get_mut(identity) {
        *closed = (*closed).min(deadline);
    }
    if let Some(words) = end {
        desk.version(identity, None);
        standing.answering = None;
        return desk
            .reviews
            .get(identity)
            .and_then(|known| known.ended)
            .unwrap_or(End::Says(words))
            .standing(standing);
    }
    standing.when = When::Left(deadline.remaining(now));
    match state {
        State::Local(status) => match status {
            LocalStatus::CheckFailed => standing.cancelled = true,
            LocalStatus::CheckUnavailable => {
                standing.status = Some(words::CHECK_UNAVAILABLE.into());
            }
            LocalStatus::OutcomeUnknown => {
                standing.status = Some(words::outcome_unknown(&computer, watch_open));
            }
            LocalStatus::Open
            | LocalStatus::Expired
            | LocalStatus::AwaitingReply
            | LocalStatus::Confirmed
            | LocalStatus::Declined => {}
        },
        State::Paired {
            availability,
            answer,
        } => {
            match availability {
                Availability::SetupRequired | Availability::WrongFacts => {
                    standing.status = Some(words::CHECK_UNAVAILABLE.into());
                }
                Availability::WatchClosed => {
                    standing.status = Some(words::watch_closed(&computer));
                }
                Availability::OutcomeUnknown => {
                    standing.status = Some(words::outcome_unknown(&computer, watch_open));
                }
                _ => {}
            }
            match answer {
                Some(ReviewAnswerStatus::CheckCancelled) => standing.cancelled = true,
                Some(
                    ReviewAnswerStatus::SigningFailed
                    | ReviewAnswerStatus::SignatureDoesNotVerify
                    | ReviewAnswerStatus::NotSent
                    | ReviewAnswerStatus::Refused(_),
                ) => standing.refusal = Some(words::UNSENT.into()),
                _ => {}
            }
            if check_missing && held.is_some() {
                standing.status = Some(words::CHECK_UNAVAILABLE.into());
            }
        }
    }
    let paired = matches!(state, State::Paired { .. });
    // The press reaches the window before the service reports it as pending.
    // Neither answer is available during that handoff, even on a slow reply.
    let version = desk.version(identity, held.filter(|_| standing.answering.is_none()));
    standing.decline = version;
    standing.approve = version.filter(|_| !checking && !(paired && check_missing));
    Some(standing)
}

/// A paired computer's watch said `identities` ended, and why: a dialog
/// showing one of them says so from now on. Only this notice sets those
/// words; a watch that merely closed says nothing about its reviews. A
/// reason this app doesn't know leaves the dialog's general words, and a
/// review whose time already ran out here keeps saying it expired.
pub(in crate::source::approval_key) fn ended(
    keys: &mut ApprovalKeys,
    identities: &[ReviewIdentity],
    reason: &EndReason,
    now: Instant,
) {
    for identity in identities {
        let Some(known) = keys.full_reviews.reviews.get_mut(identity) else {
            continue;
        };
        if known
            .deadline
            .is_some_and(|deadline| deadline.is_expired(now))
        {
            continue;
        }
        // Only the device whose answer it took is told "answered", which can
        // come before that answer's own reply.
        if matches!(reason, EndReason::Answered) && known.answering.is_some() {
            known.answered = true;
            continue;
        }
        let words = match reason {
            EndReason::Expired => words::EXPIRED,
            // Another device's answer and a withdrawal share their words.
            EndReason::Answered | EndReason::Withdrawn if known.shared => words::SHARED_ENDED,
            EndReason::Withdrawn => words::WITHDRAWN,
            EndReason::Answered => words::ALREADY_ANSWERED,
            EndReason::Unknown(_) => continue,
        };
        known.ended = Some(End::Says(words));
    }
}

/// A notice from the local service names why a review already verified on its
/// watch ended.
pub(in crate::source::approval_key) fn ended_here(
    keys: &mut ApprovalKeys,
    identity: &ReviewIdentity,
    words: &'static str,
    now: Instant,
) {
    if let Some(known) = keys.full_reviews.reviews.get_mut(identity) {
        let words = if known
            .deadline
            .is_some_and(|deadline| deadline.is_expired(now))
        {
            words::EXPIRED
        } else {
            words
        };
        known.ended = Some(End::Says(words));
    }
}

pub(super) fn answer_outcome(
    keys: &mut ApprovalKeys,
    facts: &ReviewFacts,
    failure: Option<words::AnswerFailure>,
) {
    let desk = &mut keys.full_reviews;
    let identity = facts.identity();
    if let Some(failure) = failure {
        desk.number(identity);
        let known = desk.reviews.get_mut(identity).unwrap();
        known.not_counted = Some(failure);
        known.answering = None;
        desk.result_offers
            .push((identity.clone(), Card::verified(facts.presentation())));
    } else if let Some(known) = desk.reviews.get_mut(identity) {
        known.answered = true;
    }
}

/// This computer's daemon replied to the person's answer to `identity`, or
/// the service couldn't hand it over: `taken` when that answer ended it.
pub(in crate::source::approval_key) fn replied_here(
    keys: &mut ApprovalKeys,
    identity: &ReviewIdentity,
    taken: bool,
) {
    if let Some(known) = keys.full_reviews.reviews.get_mut(identity) {
        known.answered |= taken;
        if !taken {
            known.answering = None;
        }
        keys.changed();
    }
}

/// Whether the dialog held as `held` has nothing left to say: the person's
/// own answer ended its review, or it said why the review ended for long
/// enough.
pub(crate) fn gone(s: &App, held: &(String, String)) -> bool {
    let now = crate::gate::now(s);
    let desk = &s.data.approval_keys.full_reviews;
    desk.identity_of(held)
        .and_then(|identity| desk.reviews.get(&identity))
        .is_some_and(|known| known.gone(now))
}

impl Known {
    fn gone(&self, now: Instant) -> bool {
        self.not_counted.is_none()
            && (self.answered
                || matches!(self.ended, Some(End::Silent))
                || self
                    .said
                    .is_some_and(|since| now.saturating_duration_since(since) >= SAID_FOR))
    }
}

/// The held key of review number `number`, under the one-holder rule. It
/// names no review: local and paired reviews, and reviews of one request
/// with different contents, each have their own number.
fn held_key(number: u64) -> (String, String) {
    (HELD.into(), number.to_string())
}

/// Opens the review `identity` in a dialog in the window `by` names, from
/// what its source lists now. A review the person closed doesn't open by
/// itself again, and a shared one they closed doesn't open here at all,
/// until it ends or its time runs out. Returns the opening that shows it.
pub(crate) fn show(s: &mut App, by: By<'_>, identity: &ReviewIdentity) -> Option<u64> {
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let facts = listed(keys, identity, now)?.facts.clone();
    let shared = facts.presentation().scope() == ReviewScope::Shared;
    let closed = keys
        .full_reviews
        .closed
        .get(identity)
        .is_some_and(|deadline| !deadline.is_expired(now));
    if closed && (shared || matches!(by, By::Itself(_))) {
        return None;
    }
    let number = keys.full_reviews.number(identity);
    let standing = standing(keys, identity, now)?;
    let answering = identity.clone();
    presence_review::open(
        s,
        by,
        held_key(number),
        Card::verified(facts.presentation()),
        standing,
        Rc::new(move |s: &mut App, answer: Answer, tx: &mut Tx| press(s, &answering, answer, tx)),
    )
}

/// A press on a review's Approve or Decline, as its dialog checked it.
fn press(s: &mut App, identity: &ReviewIdentity, answer: Answer, _: &mut Tx) {
    let Answer {
        window,
        opening,
        decision,
        press,
        operation,
    } = answer;
    // The same opening, uncovered, in sight for the gate's wait.
    let Some(reveal) = presence_review::revealed(s, window, opening) else {
        return;
    };
    let now = crate::gate::now(s);
    let keys = &s.data.approval_keys;
    let Some(listed) = listed(keys, identity, now) else {
        return;
    };
    let Some(held) = listed.held.filter(|_| !listed.deadline.is_expired(now)) else {
        return;
    };
    let Some((drawn, version)) = keys
        .full_reviews
        .reviews
        .get(identity)
        .and_then(|known| known.authority.clone())
    else {
        return;
    };
    let approve = decision == Decision::Approve;
    if drawn != held || operation != Operation::full_review(approve, opening, version) {
        return;
    }
    let control = if approve { APPROVE } else { DECLINE };
    match held {
        Held::Paired(authority) if approve => {
            if keys.system == System::Linux && keys.daemon.is_none() {
                return;
            }
            let Some(ticket) = s.allows_verifying(window, control, &operation, press) else {
                return;
            };
            let keys = &mut s.data.approval_keys;
            match ReviewCheck::begin(keys, &authority, now) {
                Ok(check) => {
                    keys.full_reviews.checks.push(PairedCheck {
                        check,
                        handoff: Arc::new(Handoff {
                            window,
                            opening,
                            reveal,
                            ticket,
                        }),
                    });
                    keys.full_reviews.answering(identity, decision);
                }
                Err(_) => {
                    keys.full_reviews.verification.release(&ticket);
                }
            }
        }
        Held::Paired(authority) => {
            if !s.allows_press(window, control, &operation, press) {
                return;
            }
            let keys = &mut s.data.approval_keys;
            if let Ok(dispatch) = ReviewDispatch::decline(keys, &authority, now) {
                keys.full_reviews.sends.push(dispatch);
                keys.full_reviews.answering(identity, decision);
            }
        }
        Held::Local(authority) => {
            let Some((endpoint, _)) = keys.local_reviews.as_ref() else {
                return;
            };
            let endpoint = endpoint.clone();
            let at = endpoint.1.load(Ordering::Acquire);
            let ticket = if approve {
                let Some(ticket) = s.allows_verifying(window, control, &operation, press) else {
                    return;
                };
                Some(ticket)
            } else if s.allows_press(window, control, &operation, press) {
                None
            } else {
                return;
            };
            let sent = if approve {
                OperatorReviewDecision::Approve
            } else {
                OperatorReviewDecision::Decline
            };
            let desk = &mut s.data.approval_keys.full_reviews;
            let approve = ticket.is_some();
            // The ticket goes with the answer to the service, which keeps it
            // until the daemon has replied; an answer the service can't take
            // drops it, which gives the check back.
            if let Some(heard) =
                operator_local::answer(&endpoint, identity.clone(), authority, sent, ticket)
            {
                desk.answering(identity, decision);
                desk.local.push(LocalHandoff {
                    identity: identity.clone(),
                    heard: Some(heard),
                    approve,
                    count: endpoint.1.clone(),
                    at,
                });
            }
        }
    }
    s.data.approval_keys.changed();
    restand(s);
}

/// Every window's review on top, as it stands now: a check that opened
/// or returned turns Approve off or on in every other review at once.
fn restand(s: &mut App) {
    let now = crate::gate::now(s);
    let desk = &mut s.data.approval_keys.full_reviews;
    desk.stood_busy = desk.verification.busy();
    for which in s.windows.ids() {
        let Some(identity) = presence_review::on_top(s, which)
            .and_then(|(_, held)| s.data.approval_keys.full_reviews.identity_of(held))
        else {
            continue;
        };
        if let Some(standing) = standing(&mut s.data.approval_keys, &identity, now) {
            presence_review::stand(s, which, standing);
        }
    }
}

/// The window's poll: local answers the daemon's service has taken or
/// finished, a check given back by work that was dropped, the reviews the
/// person closed whose time has run out, and the review on top here as it
/// stands now. Returns whether the dialog changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    live::run(s);
    let now = crate::gate::now(s);
    let offers = std::mem::take(&mut s.data.approval_keys.full_reviews.result_offers);
    for (identity, card) in offers {
        let keys = &mut s.data.approval_keys;
        let number = keys.full_reviews.number(&identity);
        if let Some(standing) = standing(keys, &identity, now) {
            let window = super::window_in_use(s);
            presence_review::open(
                s,
                By::Itself(window),
                held_key(number),
                card,
                standing,
                Rc::new(|_, _, _| {}),
            );
        }
    }
    let desk = &mut s.data.approval_keys.full_reviews;
    let local = desk.local.len();
    let mut refused = Vec::new();
    desk.local.retain_mut(|handoff| {
        let waits = handoff.pending();
        if !waits && handoff.heard.is_some() {
            refused.push(handoff.identity.clone());
        }
        waits
    });
    for identity in refused {
        replied_here(&mut s.data.approval_keys, &identity, false);
    }
    let desk = &mut s.data.approval_keys.full_reviews;
    let returned = desk.local.len() != local || desk.verification.busy() != desk.stood_busy;
    desk.closed.retain(|_, deadline| !deadline.is_expired(now));
    desk.offered.retain(|_, deadline| !deadline.is_expired(now));
    // A review whose time ran out, and that no dialog shows any more, is
    // forgotten; one that comes again starts afresh.
    let shown: Vec<ReviewIdentity> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| {
            let window = s.windows.get(window);
            window
                .dialog
                .iter()
                .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
                .filter_map(|dialog| match dialog.held() {
                    Some(crate::dialog::one_holder::Held::Presence(origin, number)) => s
                        .data
                        .approval_keys
                        .full_reviews
                        .identity_of(&(origin, number)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let desk = &mut s.data.approval_keys.full_reviews;
    desk.reviews.retain(|identity, known| {
        known
            .deadline
            .is_none_or(|deadline| !deadline.is_expired(now))
            || desk.closed.contains_key(identity)
            || shown.contains(identity)
    });
    if returned {
        restand(s);
    }
    let mut changed = false;
    let top = presence_review::on_top(s, which)
        .and_then(|(_, held)| s.data.approval_keys.full_reviews.identity_of(held));
    // A covered local review can end too. Close it before it can come back
    // on top, but don't start the timer for any message it hasn't shown yet.
    for identity in shown.iter().filter(|identity| {
        matches!(identity.origin(), ReviewOrigin::Local) && Some(*identity) != top.as_ref()
    }) {
        standing(&mut s.data.approval_keys, identity, now);
    }
    if let Some(identity) = top
        && let Some(standing) = standing(&mut s.data.approval_keys, &identity, now)
    {
        // A quiet page has no other reason to draw the next second or expiry.
        // The countdown follows the request's deadline, not wall-clock seconds.
        if let When::Left(left) = standing.when {
            let fraction = left.subsec_nanos();
            let delay = if fraction == 0 {
                1.
            } else {
                f64::from(fraction) / 1e9
            };
            tx.wake_at(tx.clock() + delay);
        } else if matches!(standing.when, When::Ended(_))
            && let Some(known) = s.data.approval_keys.full_reviews.reviews.get_mut(&identity)
        {
            let since = *known.said.get_or_insert(now);
            let left = SAID_FOR.saturating_sub(now.saturating_duration_since(since));
            tx.wake_at(tx.clock() + left.as_secs_f64());
        }
        changed = presence_review::stand(s, which, standing);
    }
    if s.data
        .approval_keys
        .full_reviews
        .reviews
        .values()
        .any(|known| known.gone(now))
    {
        crate::dialog::presence::close_gone(s);
    }
    presence_review::poll(s, which) || changed
}

impl LocalHandoff {
    /// Whether the handoff still waits: for the service to take it, or, for
    /// Approve, for the daemon's reply. The service gives the app's check
    /// back itself, before either is seen here.
    fn pending(&mut self) -> bool {
        if let Some(heard) = &mut self.heard {
            match heard.try_recv() {
                Ok(true) => self.heard = None,
                Err(oneshot::error::TryRecvError::Empty) => return true,
                Ok(false) | Err(oneshot::error::TryRecvError::Closed) => return false,
            }
        }
        self.approve && self.count.load(Ordering::Acquire) < self.at + 2
    }
}

/// The person closed the review held as `held` with Close or Escape: it
/// doesn't open by itself again until its time runs out, however often its
/// source repeats it, and a shared one stays hidden here. The review's
/// identity keeps it, so a review of the same request with other contents,
/// or from another computer, is not kept closed.
pub(crate) fn closed(s: &mut App, held: &(String, String)) {
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let Some(identity) = keys.full_reviews.identity_of(held) else {
        return;
    };
    if matches!(identity.origin(), ReviewOrigin::Local) {
        crate::source::approvers::refresh(&mut s.data);
    }
    let keys = &mut s.data.approval_keys;
    if let Some(known) = keys.full_reviews.reviews.get_mut(&identity)
        && known.not_counted.take().is_some()
    {
        known.answered = true;
        return;
    }
    let deadline = listed(keys, &identity, now)
        .map(|listed| listed.deadline)
        .or_else(|| keys.full_reviews.reviews.get(&identity)?.deadline);
    if let Some(deadline) = deadline {
        keys.full_reviews.closed.insert(identity, deadline);
    }
}

/// The paired checks pressed since the last call, for the worker that
/// opens each.
pub(crate) fn take_checks(s: &mut App) -> Vec<PairedCheck> {
    std::mem::take(&mut s.data.approval_keys.full_reviews.checks)
}

impl PairedCheck {
    /// Opens the system's check, once `ask`, which asks the window, says
    /// right before it that the check may still open ([`may_verify`]).
    pub(crate) fn verify(
        self,
        ask: impl FnOnce(&Arc<Handoff>, ReviewVerification) -> bool,
    ) -> Checked {
        let handoff = self.handoff;
        let checked = self
            .check
            .verify(|verification| ask(&handoff, verification));
        Checked { checked, handoff }
    }
}

/// Whether the check `handoff` was pressed for may still open: its press
/// still holds the app's check, the review still waits for exactly this
/// check, and the same opening still shows as it did at the press.
pub(crate) fn may_verify(s: &App, handoff: &Handoff, verification: &ReviewVerification) -> bool {
    let keys = &s.data.approval_keys;
    keys.full_reviews.verification.holds(&handoff.ticket)
        && verification.can_verify(keys, crate::gate::now(s))
        && presence_review::unchanged(s, handoff.window, handoff.opening, handoff.reveal)
}

/// A paired Approve's check returned: the app's check is given back, and
/// the answer is readied to send only while its press's opening still shows
/// as it did and the review still stands as it did.
pub(crate) fn checked(s: &mut App, checked: Checked) {
    let Checked { checked, handoff } = checked;
    let shows = presence_review::unchanged(s, handoff.window, handoff.opening, handoff.reveal);
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let held = keys.full_reviews.verification.release(&handoff.ticket);
    if let Ok(dispatch) = checked.finish(keys, shows && held, now) {
        keys.full_reviews.sends.push(dispatch);
    }
    restand(s);
}

/// The paired answers readied since the last call, for the worker that
/// sends each on its original route.
pub(crate) fn take_sends(s: &mut App) -> Vec<ReviewDispatch> {
    std::mem::take(&mut s.data.approval_keys.full_reviews.sends)
}

/// A paired answer's reply came back: it settles its own attempt only.
pub(crate) fn settled(s: &mut App, reply: ReviewReply) -> Option<ReviewAnswerStatus> {
    let now = crate::gate::now(s);
    let status = reply.settle(&mut s.data.approval_keys, now);
    restand(s);
    status
}

pub(crate) mod live;
#[cfg(test)]
tests_in! { source: mod tests; }
