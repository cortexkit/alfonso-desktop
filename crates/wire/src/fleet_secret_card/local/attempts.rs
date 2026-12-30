//! What became of each fleet filing's Allow and Decline on this computer's
//! list, for the whole app.
//!
//! A press holds its filing here before anything leaves, so no other
//! window, opening or connection starts a second commit or choice for it.
//! What comes back moves the filing on: a refusal or a check the person
//! turned down frees only what it may. While the vault holds a grant without
//! an answer, or may hold one, nothing goes but the next step of that same
//! Allow, on a press ([`Attempts::again`]): the very same commit, or the one
//! choice. Neither a new Allow nor a Decline does.
//!
//! An Allow under way is also kept in a file
//! ([`crate::approvals_under_way`]). After a start of the app it comes back
//! once its filing is listed again unchanged ([`Attempts::take_back`]). It
//! then belongs to no window: the one that shows the card goes on with it.

use subc_client_rs::{CallError, CallOptions};

use super::replies::{self, Chosen, Committed};
use super::{Handoff, Review};
use crate::approvals_under_way::{Key, Kind, Stage, UnderWay, Written};
use crate::fleet_secret_card::MOST_SAFE;
use crate::wire::consent::{AnswerRequest, Approvals, Card};
use crate::wire::vault_answer::{Status, StatusTarget, Stopped};
use crate::wire::vault_cards::ApprovalRequest;
use crate::wire::{Op, maybe_sent};

/// The app-wide key of one filing on this computer's list: M, the card and
/// its round as served, an omitted round apart from an explicit zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttemptKey {
    /// None for a Decline pressed while M isn't known for sure: such a key
    /// stands for every M at once.
    pub(super) machine: Option<String>,
    pub(super) card: String,
    pub(super) round: Option<u64>,
}

impl AttemptKey {
    /// The key a Decline of marked `card` on this computer's list is held
    /// under: the card and its round as served, with `machine`, the M the
    /// app trusts now, or none when it trusts none. None for a card that
    /// isn't marked, or whose round isn't a safe nonnegative integer.
    pub fn decline(card: &Card, machine: Option<&str>) -> Option<Self> {
        let filing = card.fleet.as_deref()?;
        let round = match filing.round() {
            None => None,
            Some(round) => Some(round.as_u64().filter(|round| *round <= MOST_SAFE as u64)?),
        };
        Some(Self {
            machine: machine
                .filter(|machine| super::canonical(machine))
                .map(str::to_owned),
            card: card.id.clone(),
            round,
        })
    }

    /// The card's id.
    pub fn card(&self) -> &str {
        &self.card
    }

    /// The card's round as served, none when it omits one.
    pub fn round(&self) -> Option<u64> {
        self.round
    }

    /// Only a positive round can start another attempt on the same card.
    /// The initial round may be absent or zero, but replies must still use
    /// the exact key that was held.
    fn overlaps(&self, other: &Self) -> bool {
        self.card == other.card
            && self.round.unwrap_or(0) == other.round.unwrap_or(0)
            && match (&self.machine, &other.machine) {
                (Some(one), Some(other)) => one == other,
                _ => true,
            }
    }
}

/// Each filing's Allow and Decline so far, with the owner `O` (the app's
/// window) of the press that started an Allow, so its outcome goes back
/// there while that window still shows it.
#[derive(Debug)]
pub struct Attempts<O> {
    held: Vec<(AttemptKey, Attempt<O>)>,
    under_way: UnderWay,
}

impl<O> Default for Attempts<O> {
    fn default() -> Self {
        Self {
            held: Vec::new(),
            under_way: UnderWay::default(),
        }
    }
}

/// One Allow from its press until it is over.
#[derive(Debug)]
struct Allow<O> {
    /// The window of the press; none for one from before the app started.
    owner: Option<O>,
    handoff: Box<Handoff>,
    /// The epoch of the connection its last step went over.
    epoch: u64,
}

impl<O> Allow<O> {
    fn status(&self) -> Box<Status> {
        let review = self.handoff.review();
        Box::new(Status::new(StatusTarget::fleet(
            review.card(),
            review.key().round(),
            review.filing(),
            review.duration(),
        )))
    }
}

#[derive(Debug)]
enum Attempt<O> {
    /// The vault commit was handed on, and nothing has come back yet.
    Committing {
        allow: Allow<O>,
        /// The vault may have had the same commit before.
        again: bool,
    },
    /// The vault granted, and no choice is known to have arrived.
    Granted {
        allow: Allow<O>,
        /// A choice was handed on, so it may have arrived after all.
        sent: bool,
        stopped: Stopped,
    },
    /// The choice was handed on to Approvals, and nothing has come back yet.
    Choosing { allow: Allow<O>, sent: bool },
    /// This Allow ended without a grant: no new Allow, but one Decline may
    /// still go.
    Ended,
    /// Nothing was granted, and the person's check asked for no new one
    /// before `until_ms`.
    Barred { until_ms: i64 },
    /// The vault granted and Approvals took the choice. Nothing more goes.
    Allowed,
    /// What the vault made of the commit can't be known: only the same commit
    /// can go, which it answers as it did before.
    Spent {
        allow: Allow<O>,
        stopped: Stopped,
        status: Box<Status>,
    },
    /// A Decline was handed on, so nothing more goes.
    Declined,
}

impl<O> Attempt<O> {
    fn allow(&self) -> Option<&Allow<O>> {
        match self {
            Self::Committing { allow, .. }
            | Self::Granted { allow, .. }
            | Self::Choosing { allow, .. }
            | Self::Spent { allow, .. } => Some(allow),
            Self::Ended | Self::Barred { .. } | Self::Allowed | Self::Declined => None,
        }
    }
}

/// A commit on its way as the task that sends it needs it.
pub struct Commit {
    request: ApprovalRequest,
    request_id: String,
    kept: Key,
    under_way: UnderWay,
}

impl Commit {
    pub fn request(&self) -> &ApprovalRequest {
        &self.request
    }

    /// Sends the commit through `call`, once, after it is on disk. The time
    /// `call` gets is the one a person may take to confirm: with less, the
    /// app would call an approval lost while its question is still open.
    pub async fn send<F>(
        self,
        call: impl FnOnce(Op, serde_json::Value, CallOptions) -> F,
    ) -> Result<Vec<u8>, CallError>
    where
        F: Future<Output = Result<Vec<u8>, CallError>>,
    {
        self.under_way.written().await;
        let request = &self.request;
        let reply = call(request.op, request.params.clone(), request.options()).await;
        if let Err(error) = &reply
            && maybe_sent(error)
        {
            crate::log_line!(
                "{}: the answer to {} was lost: {error}",
                request.op.module(),
                request.op.name()
            );
        }
        self.returned(&reply);
        reply
    }

    /// Notes a grant as soon as the vault's `reply` is here, so that the app
    /// closing before a window takes the reply doesn't lose it.
    pub fn returned(&self, reply: &Result<Vec<u8>, CallError>) {
        let read = replies::committed(&self.request, &self.request_id, reply, 0);
        if read == Committed::Granted {
            self.under_way.granted(&self.kept);
        }
    }
}

/// The next step of an Allow that stopped, taken by a press.
pub enum Again {
    /// The same commit, held as [`Attempts::commit_of`].
    Commit(AttemptKey),
    /// The one choice, made from the card as it is served now.
    Choice(AttemptKey, Box<AnswerRequest>),
}

impl<O> Attempts<O> {
    /// Keeps every Allow from here on in `under_way`, too.
    pub fn keep_in(&mut self, under_way: UnderWay) {
        self.under_way = under_way;
    }

    /// Brings back each Allow from before the start whose filing this
    /// computer's list holds again, unchanged. Returns whether any came back.
    pub fn take_back(&mut self, approvals: &Approvals) -> bool {
        let mut any = false;
        for entry in self.under_way.waiting(Kind::Fleet) {
            let Some(card) = approvals
                .cards
                .get(&entry.card)
                .filter(|card| approvals.computer_of(&card.id).is_none())
            else {
                continue;
            };
            let Some(handoff) = Handoff::continued(card, &entry) else {
                continue;
            };
            let key = handoff.review().key();
            if self.overlapping(&key).next().is_some() {
                continue;
            }
            self.under_way.found(&entry.key());
            let allow = Allow {
                owner: None,
                handoff,
                epoch: 0,
            };
            let attempt = match entry.stage {
                Stage::Asked => Attempt::Spent {
                    status: allow.status(),
                    allow,
                    stopped: Stopped::Unconfirmed,
                },
                Stage::Granted => Attempt::Granted {
                    allow,
                    sent: false,
                    stopped: Stopped::Unanswered(UNPROVEN.into()),
                },
            };
            self.held.push((key, attempt));
            any = true;
        }
        any
    }

    fn overlapping<'a>(&'a self, key: &'a AttemptKey) -> impl Iterator<Item = &'a Attempt<O>> {
        self.held
            .iter()
            .filter(move |(held, _)| held.overlaps(key))
            .map(|(_, attempt)| attempt)
    }

    /// Whether a new Allow may start for `key` at `now_ms`: nothing else
    /// happened to the filing but checks the person turned down, and any
    /// wait the last of them asked for has passed.
    pub fn free(&self, key: &AttemptKey, now_ms: i64) -> bool {
        self.overlapping(key)
            .all(|attempt| matches!(attempt, Attempt::Barred { until_ms } if now_ms >= *until_ms))
    }

    /// Whether a window may show the filing's Allow at all: a wait the
    /// person's check asked for keeps it shown, and a press before the
    /// wait is over is refused ([`Attempts::free`]).
    pub fn shows_allow(&self, key: &AttemptKey) -> bool {
        self.overlapping(key)
            .all(|attempt| matches!(attempt, Attempt::Barred { .. }))
    }

    /// Whether the one Decline may go for `key`: no Allow of the filing is on
    /// its way, was granted or ended in doubt, and no Decline went before. A
    /// Decline beside a grant would say "no access" while the access exists.
    pub fn declines(&self, key: &AttemptKey) -> bool {
        self.overlapping(key)
            .all(|attempt| matches!(attempt, Attempt::Barred { .. } | Attempt::Ended))
    }

    /// Holds the filing `handoff` was issued for, with it and the `owner`
    /// of the press that issued it, if that filing is [`Attempts::free`] at
    /// `now_ms`; otherwise gives the handoff back, held nowhere. The commit
    /// may leave once the entries it is kept among are written
    /// ([`UnderWay::written`]).
    pub fn hand_on(
        &mut self,
        owner: O,
        handoff: Box<Handoff>,
        now_ms: i64,
    ) -> Result<(), Box<Handoff>> {
        let key = handoff.review().key();
        if !self.free(&key, now_ms) {
            return Err(handoff);
        }
        self.held.retain(|(held, _)| !held.overlaps(&key));
        self.under_way.asked(handoff.entry());
        let allow = Allow {
            owner: Some(owner),
            epoch: handoff.review().serving().epoch,
            handoff,
        };
        let again = false;
        self.held.push((key, Attempt::Committing { allow, again }));
        Ok(())
    }

    /// Every Allow that is not over yet, with the window of its press if that
    /// is known.
    pub fn handed_on(&self) -> impl Iterator<Item = (Option<&O>, &Handoff)> {
        self.held.iter().filter_map(|(_, attempt)| {
            let allow = attempt.allow()?;
            Some((allow.owner.as_ref(), &*allow.handoff))
        })
    }

    fn allow_of(&self, key: &AttemptKey) -> Option<&Allow<O>> {
        self.held
            .iter()
            .filter(|(held, _)| held == key)
            .find_map(|(_, attempt)| attempt.allow())
    }

    /// The window of the press whose Allow `key` holds, if it is this app
    /// run's and not over yet.
    pub fn owner(&self, key: &AttemptKey) -> Option<&O> {
        self.allow_of(key)?.owner.as_ref()
    }

    /// The Allow `key` holds and the epoch of the connection its last step
    /// went over, for the read that may tell what became of it.
    pub fn went_over(&self, key: &AttemptKey) -> Option<(&Handoff, u64)> {
        let allow = self.allow_of(key)?;
        Some((&allow.handoff, allow.epoch))
    }

    /// The grant `key` holds without an answer known to have arrived.
    pub fn granted(&self, key: &AttemptKey) -> Option<&Handoff> {
        self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Granted { allow, .. } if held == key => Some(&*allow.handoff),
            _ => None,
        })
    }

    /// The Allow of `card` that stopped before its answer arrived, and why.
    /// None for a card that changed since: its Allow was another's.
    pub fn stopped<'a>(&'a self, card: &Card) -> Option<(&'a Handoff, &'a Stopped)> {
        self.held.iter().find_map(|(_, attempt)| match attempt {
            Attempt::Granted { allow, stopped, .. } | Attempt::Spent { allow, stopped, .. }
                if same_filing(allow.handoff.review(), card) =>
            {
                Some((&*allow.handoff, stopped))
            }
            _ => None,
        })
    }

    /// The status reads of uncertain fleet commits, shared by every window.
    pub fn statuses(&self) -> impl Iterator<Item = &Status> {
        self.held.iter().filter_map(|(_, attempt)| match attempt {
            Attempt::Spent { status, .. } => Some(&**status),
            _ => None,
        })
    }

    pub fn status_mut(&mut self, target: &StatusTarget) -> Option<&mut Status> {
        self.held
            .iter_mut()
            .find_map(|(key, attempt)| match attempt {
                Attempt::Spent { status, .. }
                    if key.card == target.id() && status.target().same_filing(target) =>
                {
                    Some(&mut **status)
                }
                _ => None,
            })
    }

    /// Takes the next step of the Allow of `card` that stopped, over the
    /// connection at `epoch`: call it on an authorized press only. While a
    /// step is on its way there is none to take, so the vault never has the
    /// same commit twice at once, which would ask the person twice.
    pub fn again(&mut self, card: &Card, epoch: u64) -> Option<Again> {
        let at = self.held.iter().position(|(key, attempt)| {
            matches!(attempt, Attempt::Granted { allow, .. } | Attempt::Spent { allow, .. }
                if same_filing(allow.handoff.review(), card))
                && self
                    .overlapping(key)
                    .all(|other| !matches!(other, Attempt::Declined))
        })?;
        let (key, attempt) = self.held.remove(at);
        let (next, step) = match attempt {
            Attempt::Spent { mut allow, .. } => {
                allow.epoch = epoch;
                let again = true;
                (
                    Attempt::Committing { allow, again },
                    Again::Commit(key.clone()),
                )
            }
            Attempt::Granted {
                mut allow, sent, ..
            } => {
                allow.epoch = epoch;
                let request = Box::new(choice(allow.handoff.review()));
                (
                    Attempt::Choosing { allow, sent },
                    Again::Choice(key.clone(), request),
                )
            }
            _ => unreachable!("found as stopped"),
        };
        self.held.push((key, next));
        Some(step)
    }

    /// Takes the vault's raw reply to the commit `key` has on its way, as
    /// received at `received_at_ms` on the app's clock, and moves the
    /// filing on as [`Attempts::committed`] does with what it proves, which
    /// it returns; none when `key` has no commit on its way.
    pub fn commit_returned(
        &mut self,
        key: &AttemptKey,
        reply: &Result<Vec<u8>, subc_client_rs::CallError>,
        received_at_ms: i64,
    ) -> Option<Committed> {
        let (handoff, again) = self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Committing { allow, again } if held == key => Some((&allow.handoff, *again)),
            _ => None,
        })?;
        let request = handoff.request();
        let outcome = replies::committed(
            request,
            handoff.review().request_id(),
            reply,
            received_at_ms,
        );
        let outcome = match outcome {
            // That this one never left says nothing of the one before.
            Committed::NotSent if again => Committed::Uncertain,
            Committed::Refused if again && replies::too_late(request, reply) => Committed::TooLate,
            outcome => outcome,
        };
        self.committed(key, &outcome).then_some(outcome)
    }

    /// The commit `key` has on its way, for the task that sends it.
    pub fn commit(&self, key: &AttemptKey) -> Option<Commit> {
        let handoff = self.commit_of(key)?;
        Some(Commit {
            request: handoff.request().clone(),
            request_id: handoff.review().request_id().to_owned(),
            kept: handoff.entry().key(),
            under_way: self.under_way.clone(),
        })
    }

    /// Waits until everything held here so far is on disk.
    pub fn written(&self) -> Written {
        self.under_way.written()
    }

    /// The commit `key` has on its way.
    pub fn commit_of(&self, key: &AttemptKey) -> Option<&Handoff> {
        self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Committing { allow, .. } if held == key => Some(&*allow.handoff),
            _ => None,
        })
    }

    /// Takes what the vault's commit for `key` came back with. A grant is
    /// final at once and waits for its choice; a refusal ends this Allow;
    /// a check the person turned down frees the filing for a new press, at
    /// once or once the wait it asked for is over; a commit that never
    /// left, or that turned out to have granted nothing, frees it at once;
    /// after anything else only the same commit may go. Returns whether `key`
    /// had a commit on its way.
    pub fn committed(&mut self, key: &AttemptKey, outcome: &Committed) -> bool {
        let Some(at) = self.held.iter().position(|(held, attempt)| {
            held == key && matches!(attempt, Attempt::Committing { .. })
        }) else {
            return false;
        };
        let (key, attempt) = self.held.remove(at);
        let Attempt::Committing { allow, .. } = attempt else {
            unreachable!("found as committing")
        };
        let entry = allow.handoff.entry().key();
        match outcome {
            Committed::Granted => self.under_way.granted(&entry),
            Committed::Uncertain => {}
            _ => self.under_way.over(&entry),
        }
        let next = match outcome {
            Committed::Granted => Some(Attempt::Granted {
                allow,
                sent: false,
                stopped: Stopped::Unanswered(String::new()),
            }),
            Committed::Refused => Some(Attempt::Ended),
            Committed::Cancelled { retry_at_ms, .. } => {
                retry_at_ms.map(|until_ms| Attempt::Barred { until_ms })
            }
            Committed::NotSent | Committed::TooLate => None,
            Committed::Uncertain => Some(Attempt::Spent {
                status: allow.status(),
                allow,
                stopped: Stopped::Unconfirmed,
            }),
        };
        if let Some(next) = next {
            self.held.push((key, next));
        }
        true
    }

    /// The one choice for the grant `key` holds, right after the vault's yes
    /// and without another press, if `current`, the review the press's window
    /// shows now, is the very one the grant was made from and still open at
    /// `now_ms` on the actual clock. Otherwise it goes with a press
    /// ([`Attempts::again`]). Taking it hands the choice on: no second one can
    /// be taken until this one came back.
    pub fn choose(
        &mut self,
        key: &AttemptKey,
        current: &Review,
        now_ms: i64,
    ) -> Option<AnswerRequest> {
        // A Decline already went as the filing's one choice.
        if self
            .held
            .iter()
            .any(|(held, attempt)| held.overlaps(key) && matches!(attempt, Attempt::Declined))
        {
            return None;
        }
        let at = self.held.iter().position(|(held, attempt)| {
            held == key
                && matches!(attempt, Attempt::Granted { allow, .. }
                    if allow.handoff.review() == current && current.open_at(now_ms))
        })?;
        let (key, attempt) = self.held.remove(at);
        let Attempt::Granted { allow, sent, .. } = attempt else {
            unreachable!("found as granted")
        };
        let request = choice(allow.handoff.review());
        self.held.push((key, Attempt::Choosing { allow, sent }));
        Some(request)
    }

    /// Takes what came of the choice for `key`. Only Approvals having taken
    /// it ends the Allow; otherwise the grant stands without its answer, for
    /// the reason `why`, and the choice may go again on a press. Returns
    /// whether `key` had a choice on its way.
    pub fn chose(&mut self, key: &AttemptKey, outcome: &Chosen, why: &str) -> bool {
        let Some(at) = self
            .held
            .iter()
            .position(|(held, attempt)| held == key && matches!(attempt, Attempt::Choosing { .. }))
        else {
            return false;
        };
        let (key, attempt) = self.held.remove(at);
        let Attempt::Choosing { allow, sent } = attempt else {
            unreachable!("found as choosing")
        };
        let next = if *outcome == Chosen::Taken {
            self.under_way.over(&allow.handoff.entry().key());
            Attempt::Allowed
        } else {
            Attempt::Granted {
                allow,
                sent: sent || *outcome != Chosen::NotSent,
                stopped: Stopped::Unanswered(why.to_owned()),
            }
        };
        self.held.push((key, next));
        true
    }

    /// A read of its whole list showed that the filing of `card` in `round`
    /// no longer waits, so nothing is left to finish for it.
    pub fn no_longer_waits(&self, card: &str, round: u64) {
        self.under_way.answered(Kind::Fleet, card, round);
    }

    /// Whether the person allowed the filing of `card` in `round` here: the
    /// vault granted it and a choice was handed off. When such a card
    /// leaves its list, that is this app's own answer, not somebody else's.
    pub fn allowed(&self, card: &str, round: u64) -> bool {
        self.held.iter().any(|(held, attempt)| {
            held.card == card
                && held.round.unwrap_or(0) == round
                && matches!(
                    attempt,
                    Attempt::Allowed | Attempt::Granted { sent: true, .. }
                )
        })
    }

    /// Holds the one Decline of the filing `key`, if it
    /// [`Attempts::declines`]: from then on nothing more goes for the
    /// filing, unless the Decline never reached the transport
    /// ([`Attempts::undecline`]).
    pub fn decline(&mut self, key: &AttemptKey) -> bool {
        if !self.declines(key) {
            return false;
        }
        self.held.push((key.clone(), Attempt::Declined));
        true
    }

    /// Lets go of the Decline held under `key` when it was never handed to
    /// the transport: it only permits a new press.
    pub fn undecline(&mut self, key: &AttemptKey) {
        if let Some(at) = self
            .held
            .iter()
            .rposition(|(held, attempt)| held == key && matches!(attempt, Attempt::Declined))
        {
            self.held.remove(at);
        }
    }

    /// The commit `key` has on its way was never handed to the transport. The
    /// filing is free for a new press again, unless the vault may have had the
    /// same commit before.
    pub fn release(&mut self, key: &AttemptKey) {
        let again = self.held.iter().any(|(held, attempt)| {
            held == key && matches!(attempt, Attempt::Committing { again: true, .. })
        });
        let outcome = if again {
            Committed::Uncertain
        } else {
            Committed::NotSent
        };
        self.committed(key, &outcome);
    }
}

/// Why no answer is known, when nobody can say more.
pub const UNPROVEN: &str = "The answer could not be confirmed.";

/// The one choice that allows the filing `review` was made from.
fn choice(review: &Review) -> AnswerRequest {
    AnswerRequest::fleet_choice(
        review.card(),
        review.round.unwrap_or_default(),
        (review.filing(), review.duration()),
        crate::fleet_secret_card::Action::Allow,
        review.filing().member("requirePresence") == Some(&serde_json::Value::Bool(true)),
    )
}

/// Whether `card`, as listed now, is still the filing `review` was made
/// from: the same id, round and filing as served.
fn same_filing(review: &Review, card: &Card) -> bool {
    card.id == review.card() && card.fleet.as_deref() == Some(review.filing())
}
