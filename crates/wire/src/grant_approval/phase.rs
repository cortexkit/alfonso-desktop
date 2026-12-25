//! Read-only questions a window can ask the rules while it decides what to
//! show. None of them mints, authorizes, reserves or consumes anything, and
//! none returns the card's own data.

use chrono::TimeZone;

use super::{Current, Intent, Opening, Rules, checks::SlotKey};
use crate::wire::consent::Approvals;

/// Where the one answer slot for a filing computer and card stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotPhase {
    /// No answer is under way; a fresh press may start one.
    Free,
    /// A press was spent and its answer is being prepared, not yet sent.
    Reserved,
    /// The answer was handed to transport and has not come back.
    Outstanding,
    /// The answer may have arrived; the one automatic status read is still
    /// due or running.
    Checking,
    /// The answer may have arrived and the automatic status read ended
    /// without settling it.
    Unconfirmed,
    /// The vault may have granted what the card asks, and nothing was sent to
    /// Approvals yet. Only [`Rules::resend`] goes on from here.
    Unfinished,
    /// The card's answer is final, whoever gave it.
    Settled,
}

impl Rules {
    /// The slot for the card `id` filed by `computer`. None when no answer
    /// to it was ever reserved, or its slot passed its retention deadline.
    pub fn slot_phase(&self, computer: &str, id: &str) -> Option<SlotPhase> {
        self.state.lock().unwrap().phase(&SlotKey {
            computer: computer.into(),
            id: id.into(),
        })
    }

    /// The slot for the card `opening` shows ([`Self::slot_phase`]).
    pub fn opening_phase(&self, opening: &Opening) -> Option<SlotPhase> {
        self.state.lock().unwrap().phase(&opening.facts.key)
    }

    /// Whether `opening` is still the live opening of its window. A cancel,
    /// a later opening in the same window, or a recheck that found its card
    /// changed retires it, and then no intent can be prepared from it.
    pub fn holds(&self, opening: &Opening) -> bool {
        self.state
            .lock()
            .unwrap()
            .owns(opening.window, opening.token)
    }

    /// Whether the card `opening` shows could be allowed here but for its
    /// computer: it has two or more things to sign, and the services there
    /// don't take one signature for all of them. Only Decline is offered.
    pub fn needs_update(&self, current: &Current<'_, impl TimeZone>, opening: &Opening) -> bool {
        self.holds(opening) && current.refuses_list(&opening.facts)
    }

    /// Whether the card `opening` shows has two or more things to sign, so
    /// that allowing it rests on what its computer says at that moment.
    pub fn signs_list(&self, current: &Current<'_, impl TimeZone>, opening: &Opening) -> bool {
        current.signs_list(&opening.facts)
    }

    /// Whether [`Self::start`] would still accept `intent`'s facts now, given
    /// a press that authorized it: the slot was not released or taken since
    /// it was prepared, its opening is live, and its route and decision facts
    /// are unchanged. The gate's authorization is not consulted.
    pub fn intent_valid(&self, current: &Current<'_, impl TimeZone>, intent: &Intent) -> bool {
        {
            let state = self.state.lock().unwrap();
            if state.release_generation(&intent.facts.key) != intent.release
                || !state.owns(intent.window, intent.opening)
                || !matches!(state.phase(&intent.facts.key), None | Some(SlotPhase::Free))
            {
                return false;
            }
        }
        current
            .choice_facts(&intent.facts, intent.choice.decision())
            .as_ref()
            == Some(intent.choice.as_ref())
    }

    /// The earliest moment after `now_ms` at which a recheck may change what
    /// an open review offers or what an answer slot holds, without anything
    /// else changing: Allow becoming timely or its permission expiring, a
    /// card's delivery or answer deadline, or a slot's retention deadline.
    /// None when no such moment is ahead.
    pub fn next_boundary(&self, approvals: &Approvals, now_ms: i64) -> Option<i64> {
        let state = self.state.lock().unwrap();
        let cards = state.opened_keys().filter_map(|key| {
            let card = approvals.cards.get(&key.id)?;
            // The card's times are on its own computer's clock; the moments
            // asked for are on this one's.
            let clock = approvals.clock_of(&key.id);
            let reviews = card.signables().flat_map(|review| {
                [
                    Some(review.deliver_until_ms()),
                    Some(review.issued_at_ms().saturating_sub(super::ISSUE_SKEW_MS)),
                    review.first_end_ms(),
                ]
            });
            let moments = std::iter::once(card.grant_deadline_ms()).chain(reviews);
            Some(moments.flatten().map(move |at| clock.our_time(at)))
        });
        cards
            .flatten()
            .chain(
                state
                    .retention_deadlines()
                    .map(|(key, at)| approvals.clock_on(Some(&key.computer)).our_time(at)),
            )
            .filter(|&at| at > now_ms)
            .min()
    }
}
