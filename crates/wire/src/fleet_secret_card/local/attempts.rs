//! What became of each fleet filing's Allow and Decline on this computer's
//! list, for the whole app and for as long as it runs.
//!
//! A press holds its filing here before anything leaves, so no other
//! window, opening or connection starts a second commit or choice for it.
//! What comes back moves the filing on: a grant waits for its one choice,
//! a refusal or a check the person turned down frees only what it may, and
//! an outcome nobody can be sure of holds the filing for good, Decline
//! included. Nothing is saved, so a restart starts with none.

use super::replies::Committed;
use super::{Handoff, Review};
use crate::fleet_secret_card::MOST_SAFE;
use crate::wire::consent::{AnswerRequest, Card};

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
}

impl<O> Default for Attempts<O> {
    fn default() -> Self {
        Self { held: Vec::new() }
    }
}

#[derive(Debug)]
enum Attempt<O> {
    /// A press handed this Allow on for its vault commit, and nothing has
    /// come back yet.
    Committing { owner: O, handoff: Box<Handoff> },
    /// The vault granted, and no choice has been handed off.
    Granted { owner: O, handoff: Box<Handoff> },
    /// The one choice was handed on to Approvals, and nothing has come
    /// back yet.
    Choosing { owner: O, handoff: Box<Handoff> },
    /// This Allow ended without a grant: no new Allow, but one Decline may
    /// still go.
    Ended,
    /// Nothing was granted, and the person's check asked for no new one
    /// before `until_ms`.
    Barred { until_ms: i64 },
    /// Nothing more goes for this filing, Decline included: its choice was
    /// handed off, or what became of it can't be known.
    Spent,
    /// A Decline was handed on, so nothing more goes.
    Declined,
}

impl<O> Attempts<O> {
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

    /// Whether the one Decline may go for `key` on `card` as it is listed
    /// now: no Allow is on its way and none was handed a choice or ended
    /// in doubt, and no Decline went before. After a grant with no choice
    /// handed off, only on the filing that was granted, unchanged.
    pub fn declines(&self, key: &AttemptKey, card: &Card) -> bool {
        self.overlapping(key).all(|attempt| match attempt {
            Attempt::Barred { .. } | Attempt::Ended => true,
            Attempt::Granted { handoff, .. } => same_filing(handoff.review(), card),
            Attempt::Committing { .. }
            | Attempt::Choosing { .. }
            | Attempt::Spent
            | Attempt::Declined => false,
        })
    }

    /// Holds the filing `handoff` was issued for, with it and the `owner`
    /// of the press that issued it, if that filing is [`Attempts::free`] at
    /// `now_ms`; otherwise gives the handoff back, held nowhere.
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
        self.held
            .push((key, Attempt::Committing { owner, handoff }));
        Ok(())
    }

    /// Every Allow handed on and not over yet, with the owner of the press
    /// that issued it.
    pub fn handed_on(&self) -> impl Iterator<Item = (&O, &Handoff)> {
        self.held.iter().filter_map(|(_, attempt)| match attempt {
            Attempt::Committing { owner, handoff }
            | Attempt::Granted { owner, handoff }
            | Attempt::Choosing { owner, handoff } => Some((owner, &**handoff)),
            _ => None,
        })
    }

    /// The grant `key` holds with no choice handed off, and the owner of
    /// the press that made it.
    pub fn granted(&self, key: &AttemptKey) -> Option<(&O, &Handoff)> {
        self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Granted { owner, handoff } if held == key => Some((owner, &**handoff)),
            _ => None,
        })
    }

    /// Takes the vault's raw reply to the commit `key` has on its way, as
    /// received at `received_at_ms` on the app's clock, and moves the
    /// filing on as [`Attempts::committed`] does with what it proves.
    /// Returns the press's owner and what the reply proved; none when
    /// `key` has no commit on its way.
    pub fn commit_returned(
        &mut self,
        key: &AttemptKey,
        reply: &Result<Vec<u8>, subc_client_rs::CallError>,
        received_at_ms: i64,
    ) -> Option<(O, Committed)>
    where
        O: Clone,
    {
        let handoff = self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Committing { handoff, .. } if held == key => Some(handoff),
            _ => None,
        })?;
        let outcome = super::replies::committed(
            handoff.request(),
            handoff.review().request_id(),
            reply,
            received_at_ms,
        );
        let owner = self.committed(key, &outcome)?;
        Some((owner, outcome))
    }

    /// The commit `key` has on its way, to hand to the transport.
    pub fn commit_of(&self, key: &AttemptKey) -> Option<&Handoff> {
        self.held.iter().find_map(|(held, attempt)| match attempt {
            Attempt::Committing { handoff, .. } if held == key => Some(&**handoff),
            _ => None,
        })
    }

    /// Takes what the vault's commit for `key` came back with. A grant is
    /// final at once and waits for its choice; a refusal ends this Allow;
    /// a check the person turned down frees the filing for a new press, at
    /// once or once the wait it asked for is over; a commit that never
    /// left frees it at once; anything else holds it for good. Returns the
    /// owner of the press, none when `key` had no commit on its way.
    pub fn committed(&mut self, key: &AttemptKey, outcome: &Committed) -> Option<O>
    where
        O: Clone,
    {
        let at = self.held.iter().position(|(held, attempt)| {
            held == key && matches!(attempt, Attempt::Committing { .. })
        })?;
        let (key, attempt) = self.held.remove(at);
        let Attempt::Committing { owner, handoff } = attempt else {
            unreachable!("found as committing")
        };
        let next = match outcome {
            Committed::Granted => Some(Attempt::Granted {
                owner: owner.clone(),
                handoff,
            }),
            Committed::Refused => Some(Attempt::Ended),
            Committed::Cancelled { retry_at_ms, .. } => {
                retry_at_ms.map(|until_ms| Attempt::Barred { until_ms })
            }
            Committed::NotSent => None,
            Committed::Uncertain => Some(Attempt::Spent),
        };
        if let Some(next) = next {
            self.held.push((key, next));
        }
        Some(owner)
    }

    /// The one choice for the grant `key` holds, if `current`, the review
    /// the press's window shows now, is the very one the grant was made
    /// from and still open at `now_ms` on the actual clock. Taking it hands
    /// the choice on: no second one can be taken, unless the transport
    /// proves this one never left ([`Attempts::chose`]).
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
                && matches!(attempt, Attempt::Granted { handoff, .. }
                    if handoff.review() == current && current.open_at(now_ms))
        })?;
        let (key, attempt) = self.held.remove(at);
        let Attempt::Granted { owner, handoff } = attempt else {
            unreachable!("found as granted")
        };
        let review = handoff.review();
        let request = AnswerRequest::fleet_choice(
            review.card(),
            review.round.unwrap_or_default(),
            (review.filing(), review.duration()),
            crate::fleet_secret_card::Action::Allow,
            review.filing().member("requirePresence") == Some(&serde_json::Value::Bool(true)),
        );
        self.held.push((key, Attempt::Choosing { owner, handoff }));
        Some(request)
    }

    /// Takes what came of the choice for `key`: proven never to have left
    /// (`handed_off` false), the grant is again one with no choice handed
    /// off; otherwise nothing more goes for the filing.
    pub fn chose(&mut self, key: &AttemptKey, handed_off: bool) -> Option<O>
    where
        O: Clone,
    {
        let at = self.held.iter().position(|(held, attempt)| {
            held == key && matches!(attempt, Attempt::Choosing { .. })
        })?;
        let (key, attempt) = self.held.remove(at);
        let Attempt::Choosing { owner, handoff } = attempt else {
            unreachable!("found as choosing")
        };
        self.held.push((
            key,
            if handed_off {
                Attempt::Spent
            } else {
                Attempt::Granted {
                    owner: owner.clone(),
                    handoff,
                }
            },
        ));
        Some(owner)
    }

    /// Holds the one Decline of `card` under `key`, if it
    /// [`Attempts::declines`]: from then on nothing more goes for the
    /// filing, unless the Decline never reached the transport
    /// ([`Attempts::undecline`]).
    pub fn decline(&mut self, key: &AttemptKey, card: &Card) -> bool {
        if !self.declines(key, card) {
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

    /// Frees `key` for a new press after an Allow that was never handed
    /// to the transport, or bars a new one until `retry_at_ms`.
    pub fn release(&mut self, key: &AttemptKey, retry_at_ms: Option<i64>) {
        self.held
            .retain(|(held, attempt)| held != key || matches!(attempt, Attempt::Declined));
        if let Some(until_ms) = retry_at_ms {
            self.held.push((key.clone(), Attempt::Barred { until_ms }));
        }
    }
}

/// Whether `card`, as listed now, is still the filing `review` was made
/// from: the same id, round and filing as served.
fn same_filing(review: &Review, card: &Card) -> bool {
    card.id == review.card() && card.fleet.as_deref() == Some(review.filing())
}
