//! Explains why a change with an accepted approval is asking again.

use super::{Phase, Round, Rules, plan::ChangeKey};
use crate::clock::Zone;
use crate::wire::consent::{Card, served_time::Clock};

const TEN_MINUTES_MS: i64 = 10 * 60 * 1000;

/// A successful reply for a settings change that still waits.
pub struct Accepted {
    pub(super) round: Round,
    pub(super) change: Proposed,
    pub(super) at: i64,
}

pub(super) struct Proposed {
    key: ChangeKey,
    watch: Option<Watching>,
}

struct Watching {
    digest: String,
    seen: bool,
}

impl Proposed {
    pub(super) fn filed(card: &Card, local: bool) -> Option<Self> {
        let plan = card.plan.as_ref()?;
        Some(Self {
            key: plan.change_key()?,
            watch: plan
                .listed_digest()
                .filter(|_| local)
                .map(|digest| Watching {
                    digest: digest.to_owned(),
                    seen: false,
                }),
        })
    }

    fn ended(&mut self, empty: bool, saw: &impl Fn(&str) -> bool) -> bool {
        self.watch.as_mut().is_some_and(|watch| {
            watch.seen |= saw(&watch.digest);
            empty && watch.seen
        })
    }
}

impl Accepted {
    /// Shows a past approval in a screenshot without sending an answer.
    pub fn pictured(card: &Card, at: i64) -> Option<Self> {
        Some(Self {
            round: Round {
                computer: None,
                card: card.id.clone(),
                round: card.round,
                created_at: card.created_at,
            },
            change: Proposed::filed(card, true)?,
            at,
        })
    }

    /// Only a new request can say it is asking again. The old card may still
    /// be in the list between the answer and the watch reporting its removal.
    pub fn line<'a>(
        approvals: impl IntoIterator<Item = &'a Self>,
        card: &Card,
        computer: Option<&str>,
        clock: Clock,
        now: i64,
        zone: Zone,
        can_approve: bool,
    ) -> Option<String> {
        if card.state != "pending" {
            return None;
        }
        let filed = clock.our_time(card.created_at);
        let mut approvals = approvals
            .into_iter()
            .filter(|yes| {
                if yes.round.computer.as_deref() != computer || !yes.recent(now.max(filed)) {
                    return false;
                }
                let same_id = card.id == yes.round.card;
                let new_round = same_id && card.round > yes.round.round;
                let new_filing =
                    (!same_id || card.created_at != yes.round.created_at) && filed > yes.at;
                new_round || new_filing
            })
            .peekable();
        approvals.peek()?;
        let key = card.plan.as_ref()?.change_key()?;
        let yes = approvals.find(|yes| yes.change.key == key)?;
        let at = zone.at(yes.at)?;
        let next = if can_approve {
            " Approve it again, or decline it."
        } else {
            ""
        };
        Some(format!(
            "You approved this at {}, but it couldn’t be applied.{next}",
            at.format("%H:%M")
        ))
    }

    fn recent(&self, now: i64) -> bool {
        now < self.at.saturating_add(TEN_MINUTES_MS)
    }
}

impl Rules {
    pub fn accepted(&self) -> impl Iterator<Item = &Accepted> {
        self.accepted.iter()
    }

    pub(super) fn remember(&mut self, round: Round, mut change: Proposed, at: i64) {
        self.accepted.retain(|yes| {
            if !yes.recent(at) {
                return false;
            }
            if yes.round.computer != round.computer || yes.change.key != change.key {
                return true;
            }
            if let Some(watch) = &mut change.watch {
                watch.seen |= yes.change.watch.as_ref().is_some_and(|old| old.seen);
            }
            false
        });
        self.accepted.push(Accepted { round, change, at });
    }

    /// Only the local settings watch can say that the plan it had shown
    /// stopped waiting altogether. A different digest can be the same edit
    /// after the settings revision moved, and paired cards have no watch of
    /// the waiting changes. Retire a known completed change even if its
    /// reply is still on the way, but don't free its round for another send.
    pub fn observe_watch(&mut self, empty: bool, saw: impl Fn(&str) -> bool) -> bool {
        for phase in self.rounds.values_mut() {
            if let Phase::Sent { change, .. } = phase
                && change
                    .as_mut()
                    .is_some_and(|change| change.ended(empty, &saw))
            {
                *change = None;
            }
        }
        let before = self.accepted.len();
        self.accepted
            .retain_mut(|yes| !yes.change.ended(empty, &saw));
        self.accepted.len() != before
    }
}
