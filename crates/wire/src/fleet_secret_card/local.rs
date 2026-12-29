//! Allow on a fleet card that this computer's own list of approvals holds.
//!
//! Such a card is the vault on this computer asking, for a named Fonso, to
//! use a secret here. Allowing it commits an unsigned envelope to this
//! computer's vault, which shows the person its own check, before the card
//! takes its one choice. This module decides when that Allow may be offered
//! and what one press of it hands on:
//!
//! - [`review`] checks a card against what the app trusts about this
//!   computer right now ([`Facts`]): the machine id M that this computer's
//!   own description gave on the current connection (never one read from
//!   the card), the vault's `secret.home` answer on that same connection,
//!   and the duration the person picked. The result is the immutable
//!   [`Review`] a window draws Allow from.
//! - A press compares the review it drew with the current one and, only if
//!   they are equal, [`Review::issue`]s the envelope once, from the app's
//!   clock. The [`Handoff`] it makes is the one thing a later step may
//!   commit; nothing here sends it.
//! - [`Attempts`] holds, for the whole app, what became of each filing's
//!   Allow and Decline, so two windows never start two, and an Allow the
//!   vault granted or may have granted is only ever gone on with.
//! - [`replies`] reads what the vault's commit and Approvals' choice came
//!   back with, from the raw reply, before anything that could drop
//!   evidence does.

use std::sync::Arc;

use serde_json::Value;

pub use super::MOST_SAFE;
use super::{Filing, Refusal, Route, allow_eligibility};
use crate::approvals_under_way::{self, Entry};
use crate::wire::consent::Card;
use crate::wire::vault_approval::{Authority, Duration};
use crate::wire::vault_cards::home::Home;
use crate::wire::vault_cards::{ApprovalRequest, SecretUse, Statement};

mod attempts;
pub mod replies;

pub use attempts::{Again, AttemptKey, Attempts, Commit, UNPROVEN};

#[cfg(test)]
mod attempts_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod replies_tests;

/// What the app trusts about this computer when it judges a card.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    /// M: the machine id this computer's own description reported on the
    /// current connection, none before it answers or after that connection
    /// went away.
    pub machine: Option<&'a str>,
    /// Whether M is also the box id a paired computer's entry names, so
    /// that it can't tell this computer from that one.
    pub collides: bool,
    /// The vault's answer to `secret.home` for this opening of the card,
    /// once it answered over the current connection; none otherwise.
    pub home: Option<&'a Home>,
    /// The duration the person has picked.
    pub duration: Option<Duration>,
    /// Where the facts above were observed.
    pub serving: Serving,
}

/// Where a review's facts were observed. A review drawn under one serving
/// never acts under another, even when every fact it shows comes back the
/// same: each number only ever moves on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Serving {
    /// The epoch of the connection to this computer's daemon: zero while
    /// there is none.
    pub epoch: u64,
    /// A number the app moves whenever anything in its lists of approvals
    /// changes, so a card replaced and put back is not the card drawn.
    pub list: u64,
    /// Which `secret.home` read the home came from.
    pub home: u64,
}

/// One card's Allow as a window draws it: the filing exactly as Approvals
/// served it, the statement the envelope will name, this computer's M,
/// the picked duration and the times the press is checked against. Two
/// reviews are equal only if every one of these is.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    card: String,
    round: Option<u64>,
    filing: Arc<Filing>,
    statement: Statement,
    machine: String,
    duration: Duration,
    created_at_ms: i64,
    expires_at_ms: i64,
    serving: Serving,
}

/// The card's Allow on this computer's list, as far as `facts` and the
/// clock at `now_ms` allow it, or why not. The card must allow it on this
/// route at all ([`allow_eligibility`]), and then:
///
/// - M must be canonical (32 lower-case hex), named by no paired computer,
///   and match the machine the issuing list resolved for this member;
/// - the home must be the vault's explicit fleet home on this computer,
///   confirming approvals for the statement's member fingerprint;
/// - the duration must be one the statement offers, and once only for a
///   local program;
/// - the card's filing time and deadline must be safe nonnegative integers
///   with the filing time at or before `now_ms` and the deadline after it.
pub fn review(card: &Card, facts: &Facts<'_>, now_ms: i64) -> Result<Review, Refusal> {
    let fleet = allow_eligibility(card, Route::Local)?;
    if !super::CHECKED_ROUTES.contains(&Route::Local) {
        return Err(Refusal::Off);
    }
    let filing = card.fleet.clone().ok_or(Refusal::Unreadable)?;
    let round = match filing.round() {
        None => None,
        Some(round) => Some(
            safe(Some(round))
                .and_then(|round| u64::try_from(round).ok())
                .ok_or(Refusal::Unreadable)?,
        ),
    };
    let machine = facts
        .machine
        .filter(|machine| canonical(machine))
        .filter(|_| !facts.collides && facts.serving.epoch != 0)
        .ok_or(Refusal::Machine)?;
    let statement = &fleet.item.decoded;
    // A card that offers a choice names no computer. That the vault here
    // answers for the statement's member, checked next, proves the same.
    if !fleet.offers_records() && fleet.computer.machine_id.as_deref() != Some(machine) {
        return Err(Refusal::Machine);
    }
    let home = facts.home.ok_or(Refusal::Home)?;
    if !home_confirms(home, &statement.member_id) {
        return Err(Refusal::Home);
    }
    let local_program = matches!(statement.use_, SecretUse::Local(_));
    let duration = facts
        .duration
        .filter(|duration| statement.durations.contains(duration))
        .filter(|duration| match duration {
            Duration::Once => true,
            Duration::Hour | Duration::Session => !local_program,
            _ => false,
        })
        .ok_or(Refusal::Duration)?;
    let created_at_ms = safe(filing.created_at_ms()).ok_or(Refusal::Deadline)?;
    let expires_at_ms = safe(filing.member("expiresAtMs")).ok_or(Refusal::Deadline)?;
    if expires_at_ms != statement.request_expires_at_ms {
        return Err(Refusal::Deadline);
    }
    let review = Review {
        card: card.id.clone(),
        round,
        filing,
        statement: fleet.item.clone(),
        machine: machine.to_owned(),
        duration,
        created_at_ms,
        expires_at_ms,
        serving: facts.serving,
    };
    if !review.open_at(now_ms) {
        return Err(Refusal::Deadline);
    }
    Ok(review)
}

/// Whether the vault answered that it is the explicit fleet home and can
/// confirm for the member named in the filing. This says nothing about
/// which computer actually filed the card.
pub fn home_confirms(home: &Home, member: &str) -> bool {
    home.is_explicit_fleet_home()
        && matches!(home.authority(), Authority::Confirm(fingerprint)
            if member.strip_prefix("fed-computer:") == Some(fingerprint.as_str()))
}

impl Review {
    pub fn card(&self) -> &str {
        &self.card
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    pub fn machine(&self) -> &str {
        &self.machine
    }

    /// Where the review's facts were observed.
    pub fn serving(&self) -> Serving {
        self.serving
    }

    /// The filing exactly as Approvals served it when this review was made.
    pub fn filing(&self) -> &Filing {
        &self.filing
    }

    /// The request id of the one statement the envelope names.
    pub fn request_id(&self) -> &str {
        &self.statement.request_id
    }

    /// The choice a press names to the input gate: Allow, and on a card that
    /// offers several ways to answer also which one, whom it lets use what,
    /// and the statement.
    pub fn choice_named(&self) -> String {
        if !self.filing.offers_choice() {
            return super::ALLOW.into();
        }
        let choice = self.filing.choice_id(super::Action::Allow, self.duration);
        let named = [choice].into_iter().chain(self.statement.names());
        super::paired::components(named)
    }

    /// Whether an Allow may still go at `now_ms` on the actual clock: a
    /// safe nonnegative time no earlier than the filing and strictly before
    /// its deadline. The deadline's own millisecond is already too late.
    pub fn open_at(&self, now_ms: i64) -> bool {
        (0..=MOST_SAFE).contains(&now_ms)
            && self.created_at_ms <= now_ms
            && now_ms < self.expires_at_ms
    }

    /// The app-wide key this filing's Allow is held under: M, the card and
    /// its round as served, an omitted round apart from an explicit zero.
    ///
    /// An Allow from before the app started names no M, so its key stands for
    /// every M: the list it is on can only be this computer's own.
    pub fn key(&self) -> AttemptKey {
        AttemptKey {
            machine: (!self.machine.is_empty()).then(|| self.machine.clone()),
            card: self.card.clone(),
            round: self.round,
        }
    }

    /// Issues this review's one envelope at `now_ms`, the app's clock read
    /// at the press, and the `secret.approve` that carries it. Refused,
    /// with nothing issued, when the time is outside the filing's window
    /// or the grant it works out would end past [`MOST_SAFE`].
    pub fn issue(self, now_ms: i64) -> Result<Box<Handoff>, Refusal> {
        if !self.open_at(now_ms) {
            return Err(Refusal::Deadline);
        }
        if !matches!(
            self.duration,
            Duration::Once | Duration::Hour | Duration::Session
        ) {
            return Err(Refusal::Duration);
        }
        let grant_expires_at_ms =
            super::grant_expires_at_ms(now_ms, self.duration).ok_or(Refusal::Deadline)?;
        let (envelope_b64url, request) = crate::wire::vault_answer::fleet_local_commit(
            &self.statement,
            self.duration,
            now_ms,
            &self.card,
        )
        .map_err(|_| Refusal::Unreadable)?;
        Ok(Box::new(Handoff {
            review: self,
            issued_at_ms: now_ms,
            grant_expires_at_ms,
            envelope_b64url,
            request,
        }))
    }
}

/// One press's Allow, issued once and never again: the review it acted on,
/// the envelope and the vault request that carries it. It can't be copied,
/// so whatever commits it takes the only one.
#[derive(Debug)]
pub struct Handoff {
    review: Review,
    issued_at_ms: i64,
    grant_expires_at_ms: i64,
    envelope_b64url: String,
    request: ApprovalRequest,
}

impl Handoff {
    /// The Allow `kept` before the app started, for the filing `card` is now.
    /// Its commit is built from the card as a press builds it, and there is
    /// none when that doesn't give the kept one byte for byte: the card
    /// changed, or the entry was never this app's.
    ///
    /// Its review names no machine and no connection. No window can show an
    /// equal one, so it never stands for a press made now.
    pub(super) fn continued(card: &Card, kept: &Entry) -> Option<Box<Self>> {
        let approvals_under_way::Answer::Fleet { choice, duration } = &kept.answer else {
            return None;
        };
        let fleet = allow_eligibility(card, Route::Local).ok()?;
        let filing = card.fleet.clone()?;
        let duration = Duration::parse(duration.as_deref()?)
            .filter(|duration| fleet.item.decoded.durations.contains(duration))?;
        let round = match filing.round() {
            None => None,
            Some(round) => Some(u64::try_from(safe(Some(round))?).ok()?),
        };
        let review = Review {
            card: card.id.clone(),
            round,
            statement: fleet.item.clone(),
            machine: String::new(),
            duration,
            created_at_ms: safe(filing.created_at_ms())?,
            expires_at_ms: safe(filing.member("expiresAtMs"))?,
            serving: Serving {
                epoch: 0,
                list: 0,
                home: 0,
            },
            filing,
        };
        let issued_at_ms = kept.envelopes()?.first()?["issued_at_ms"].as_i64()?;
        let handoff = review.issue(issued_at_ms).ok()?;
        let now = handoff.entry();
        (now.key() == kept.key()
            && now.operation == kept.operation
            && now.request == kept.request
            && *choice == handoff.choice())
        .then_some(handoff)
    }

    fn choice(&self) -> &'static str {
        let filing = &self.review.filing;
        filing.choice_id(super::Action::Allow, self.review.duration)
    }

    /// What is kept of this Allow in the app's file.
    pub(super) fn entry(&self) -> Entry {
        let review = &self.review;
        let (_, _, body) = crate::wire::request(self.request.op, &self.request.params);
        Entry {
            answer: approvals_under_way::Answer::Fleet {
                choice: self.choice().to_owned(),
                duration: Some(review.duration.as_str().to_owned()),
            },
            computer: None,
            card: review.card.clone(),
            round: review.round,
            digest: approvals_under_way::digest(&serde_json::json!([
                review.card,
                review.round,
                review.filing.members,
            ])),
            stage: approvals_under_way::Stage::Asked,
            operation: approvals_under_way::Operation::of(self.request.op)
                .expect("a fleet commit's own operation"),
            request: String::from_utf8(body).expect("a request is JSON"),
            until: approvals_under_way::until(review.expires_at_ms),
        }
    }

    pub fn review(&self) -> &Review {
        &self.review
    }

    pub fn issued_at_ms(&self) -> i64 {
        self.issued_at_ms
    }

    pub fn grant_expires_at_ms(&self) -> i64 {
        self.grant_expires_at_ms
    }

    pub fn envelope_b64url(&self) -> &str {
        &self.envelope_b64url
    }

    /// `secret.approve` with the envelope and the card's id as `card_ref`.
    pub fn request(&self) -> &ApprovalRequest {
        &self.request
    }
}

/// A member's value as a nonnegative integer no larger than [`MOST_SAFE`].
fn safe(value: Option<&Value>) -> Option<i64> {
    value?
        .as_i64()
        .filter(|value| (0..=MOST_SAFE).contains(value))
}

/// Whether `machine` is a machine id as a computer's own description gives
/// one: exactly 32 lower-case hex digits.
fn canonical(machine: &str) -> bool {
    machine.len() == 32
        && machine
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
