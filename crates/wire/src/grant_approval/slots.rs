use std::{collections::BTreeMap, sync::Arc};

use super::{
    AnswerOutcome, Intent, LostAnswer, Refusal, SlotPhase,
    checks::{ChoiceFacts, OpenFacts, SlotKey},
    outcomes::{Fold, ReplyEvidence},
    transport::Whole,
};
use crate::wire::{
    conn::CancelWrite,
    consent::{
        Approvals,
        observation::{GrantClock, ReadStamp, ReadStart},
    },
};

#[derive(Default)]
pub(super) struct State {
    openings: BTreeMap<u64, ActiveOpening>,
    slots: BTreeMap<SlotKey, Slot>,
}

struct ActiveOpening {
    token: u64,
    facts: Arc<OpenFacts>,
}

pub(super) struct OpeningCheck {
    pub(super) token: u64,
    pub(super) facts: Arc<OpenFacts>,
    pub(super) attempt: Option<Attempt>,
}

#[derive(Clone)]
pub(super) struct Attempt {
    pub(super) token: u64,
    opening: u64,
    pub(super) choice: Arc<ChoiceFacts>,
    pub(super) facts: Arc<OpenFacts>,
    cancel: Option<Arc<CancelWrite>>,
}

impl Attempt {
    /// The attempt of a press from before the app started: it belongs to no
    /// opening, and no opening has the number 0.
    pub(super) fn from_before(token: u64, facts: Arc<OpenFacts>, choice: ChoiceFacts) -> Self {
        Self {
            token,
            opening: 0,
            choice: Arc::new(choice),
            facts,
            cancel: None,
        }
    }
}

#[derive(Clone)]
pub(super) struct StatusBasis {
    pub(super) token: u64,
    pub(super) facts: Arc<OpenFacts>,
}

struct Slot {
    release: u64,
    phase: Phase,
    deadline_ms: i64,
}

#[derive(Default)]
enum Phase {
    #[default]
    Free,
    Reserved(Attempt),
    Outstanding(Attempt),
    SpentUncertain {
        basis: StatusBasis,
        stamp: ReadStamp,
        automatic: Automatic,
        /// A grant already made by the vault or an hour already signed at
        /// the press must keep its original bytes if the answer was lost.
        retry: Option<(Attempt, Arc<Whole>)>,
    },
    /// A press can repeat the original delivery, never issue a new grant.
    Unfinished {
        attempt: Attempt,
        whole: Arc<Whole>,
    },
    Settled,
}

/// Progress of the one status read an answer lost in transport gets without
/// a press. Each newly uncertain attempt starts with its own read due.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Automatic {
    Due,
    Running,
    Spent,
}

impl Slot {
    fn reserved(&self) -> Option<&Attempt> {
        match &self.phase {
            Phase::Reserved(attempt) => Some(attempt),
            _ => None,
        }
    }

    fn active(&self) -> Option<&Attempt> {
        match &self.phase {
            Phase::Reserved(attempt) | Phase::Outstanding(attempt) => Some(attempt),
            _ => None,
        }
    }

    fn release(&mut self) {
        self.release = self
            .release
            .checked_add(1)
            .expect("grant release generation exhausted");
        self.phase = Phase::Free;
    }

    fn invalidate(&mut self, token: u64) {
        if let Some(attempt) = self.active().filter(|attempt| attempt.token == token) {
            if let Some(cancel) = &attempt.cancel {
                cancel.cancel();
            }
            // Stopping a started write cannot prove that nothing reached the computer.
            if self.reserved().is_some() {
                self.release();
            }
        }
    }
}

impl State {
    pub(super) fn prune(&mut self, approvals: &Approvals, now_ms: i64) {
        self.slots.retain(|key, slot| {
            if let Some(deadline) = approvals.grant_deadline_ms(&key.computer, &key.id) {
                slot.deadline_ms = slot.deadline_ms.max(deadline);
            }
            if approvals.clock_on(Some(&key.computer)).their_time(now_ms) < slot.deadline_ms {
                return true;
            }
            if let Some(attempt) = slot.active() {
                slot.invalidate(attempt.token);
            }
            // An earlier press cannot reuse an expired slot, even if the
            // identifier is later filed again.
            self.openings.retain(|_, opening| opening.facts.key != *key);
            // A write already in transport may still return a checked
            // extension. Keep the attempt until it completes or is abandoned,
            // without keeping the opening.
            matches!(slot.phase, Phase::Outstanding(_))
        });
        approvals.prune_grant_deadlines(now_ms);
    }

    pub(super) fn open(&mut self, window: u64, token: u64, facts: Arc<OpenFacts>) {
        self.openings.insert(window, ActiveOpening { token, facts });
    }

    pub(super) fn owns(&self, window: u64, token: u64) -> bool {
        self.openings
            .get(&window)
            .is_some_and(|opening| opening.token == token)
    }

    pub(super) fn retire_window(&mut self, window: u64) {
        if let Some(opening) = self.openings.remove(&window)
            && let Some(slot) = self.slots.get_mut(&opening.facts.key)
            && let Some(attempt) = slot.active()
            && attempt.opening == opening.token
        {
            slot.invalidate(attempt.token);
        }
    }

    pub(super) fn retire(&mut self, window: u64, token: u64) {
        if self.owns(window, token) {
            self.retire_window(window);
        }
    }

    pub(super) fn opening_checks(&self) -> Vec<(u64, OpeningCheck)> {
        self.openings
            .iter()
            .map(|(&window, opening)| {
                let attempt = self
                    .slots
                    .get(&opening.facts.key)
                    .and_then(Slot::active)
                    .filter(|attempt| attempt.opening == opening.token)
                    .cloned();
                (
                    window,
                    OpeningCheck {
                        token: opening.token,
                        facts: opening.facts.clone(),
                        attempt,
                    },
                )
            })
            .collect()
    }

    pub(super) fn release_generation(&self, key: &SlotKey) -> u64 {
        self.slots.get(key).map_or(0, |slot| slot.release)
    }

    pub(super) fn reserve(&mut self, intent: &Intent, valid: bool) -> Result<u64, Refusal> {
        let key = &intent.facts.key;
        if self.release_generation(key) != intent.release {
            return Err(Refusal::NotAuthorized);
        }
        if self
            .slots
            .get(key)
            .is_some_and(|slot| !matches!(slot.phase, Phase::Free))
        {
            return Err(Refusal::Busy);
        }
        if !valid || !self.owns(intent.window, intent.opening) {
            return Err(Refusal::Unavailable);
        }
        let token = super::next_token();
        let slot = self.slots.entry(key.clone()).or_insert(Slot {
            release: 0,
            deadline_ms: intent.facts.deadline_ms,
            phase: Phase::Free,
        });
        slot.deadline_ms = slot.deadline_ms.max(intent.facts.deadline_ms);
        slot.phase = Phase::Reserved(Attempt {
            token,
            opening: intent.opening,
            choice: intent.choice.clone(),
            facts: intent.facts.clone(),
            cancel: None,
        });
        Ok(token)
    }

    pub(super) fn is_reserved(&self, key: &SlotKey, token: u64) -> bool {
        self.slots
            .get(key)
            .and_then(Slot::reserved)
            .is_some_and(|attempt| attempt.token == token)
    }

    pub(super) fn release_reserved(&mut self, key: &SlotKey, token: u64) {
        if self.is_reserved(key, token) {
            self.invalidate_attempt(key, token);
        }
    }

    pub(super) fn invalidate_attempt(&mut self, key: &SlotKey, token: u64) {
        if let Some(slot) = self.slots.get_mut(key) {
            slot.invalidate(token);
        }
    }

    pub(super) fn attach_cancel(
        &mut self,
        key: &SlotKey,
        token: u64,
        cancel: Arc<CancelWrite>,
    ) -> Option<()> {
        let Phase::Reserved(attempt) = &mut self.slots.get_mut(key)?.phase else {
            return None;
        };
        if attempt.token != token || attempt.cancel.is_some() {
            return None;
        }
        attempt.cancel = Some(cancel);
        Some(())
    }

    pub(super) fn begin_handoff(&mut self, key: &SlotKey, token: u64) -> Option<()> {
        let slot = self.slots.get_mut(key)?;
        let attempt = slot.reserved()?.clone();
        if attempt.token != token || attempt.cancel.is_none() {
            return None;
        }
        slot.phase = Phase::Outstanding(attempt);
        Some(())
    }

    pub(super) fn finish_outstanding(
        &mut self,
        key: &SlotKey,
        token: u64,
        reply: ReplyEvidence,
        clock: &GrantClock,
        whole: &Arc<Whole>,
    ) -> AnswerOutcome {
        let ReplyEvidence { fold, deadline_ms } = reply;
        let outcome = fold.outcome();
        let Some(slot) = self.slots.get_mut(key) else {
            return no_success(outcome);
        };
        let Phase::Outstanding(attempt) = &slot.phase else {
            return no_success(outcome);
        };
        if attempt.token != token {
            return no_success(outcome);
        }
        if let Some(deadline_ms) = deadline_ms {
            slot.deadline_ms = slot.deadline_ms.max(deadline_ms);
        }
        let retired = attempt
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.cancelled());
        match fold {
            // Approvals didn't take the answer, and the vault's grant stands
            // all the same: a Decline now would say "no access" beside it.
            Fold::Refused if whole.asks_vault() => {
                slot.phase = Phase::Unfinished {
                    attempt: attempt.clone(),
                    whole: whole.clone(),
                }
            }
            Fold::NotSent | Fold::Refused | Fold::VaultRefused(_) | Fold::VaultHeld => {
                slot.release()
            }
            Fold::Unfinished => {
                slot.phase = Phase::Unfinished {
                    attempt: attempt.clone(),
                    whole: whole.clone(),
                }
            }
            Fold::Unknown | Fold::RecheckTime => {
                let keep_hour = fold == Fold::Unknown
                    && attempt
                        .facts
                        .carrier
                        .issues_hour(&attempt.facts.allow_choice);
                slot.phase = Phase::SpentUncertain {
                    basis: StatusBasis {
                        token,
                        facts: attempt.facts.clone(),
                    },
                    stamp: clock.stamp(),
                    automatic: Automatic::Due,
                    retry: (whole.asks_vault() || keep_hour)
                        .then(|| (attempt.clone(), whole.clone())),
                }
            }
            Fold::Settled(_) => slot.phase = Phase::Settled,
        }
        if retired {
            no_success(outcome)
        } else {
            outcome
        }
    }

    /// Takes up the unfinished delivery for `key` again, for the same filing
    /// as `facts` find it now, with nothing else changed but what can stop it.
    pub(super) fn resume(
        &mut self,
        key: &SlotKey,
        facts: Arc<OpenFacts>,
        cancel: Arc<CancelWrite>,
    ) -> Option<(Attempt, Arc<Whole>)> {
        let slot = self.slots.get_mut(key)?;
        let Phase::Unfinished { attempt, whole } = &slot.phase else {
            return None;
        };
        let (mut attempt, whole) = (attempt.clone(), whole.clone());
        attempt.cancel = Some(cancel);
        attempt.facts = facts;
        slot.phase = Phase::Outstanding(attempt.clone());
        Some((attempt, whole))
    }

    /// Holds `whole`, a delivery from before the app started, as unfinished
    /// for `key`, unless something else already answers the card.
    pub(super) fn bring_back(&mut self, key: SlotKey, attempt: Attempt, whole: Arc<Whole>) -> bool {
        let deadline_ms = attempt.facts.deadline_ms;
        let slot = self.slots.entry(key).or_insert(Slot {
            release: 0,
            deadline_ms,
            phase: Phase::Free,
        });
        if !matches!(slot.phase, Phase::Free) {
            return false;
        }
        // A press prepared before counts for the slot as it was then.
        slot.release();
        slot.phase = Phase::Unfinished { attempt, whole };
        true
    }

    pub(super) fn unfinished(&self, key: &SlotKey) -> Option<&OpenFacts> {
        match &self.slots.get(key)?.phase {
            Phase::Unfinished { attempt, .. } => Some(&attempt.facts),
            _ => None,
        }
    }

    pub(super) fn status_basis(&self, key: &SlotKey) -> Option<StatusBasis> {
        match &self.slots.get(key)?.phase {
            Phase::Outstanding(attempt) => Some(StatusBasis {
                token: attempt.token,
                facts: attempt.facts.clone(),
            }),
            Phase::SpentUncertain { basis, .. } => Some(basis.clone()),
            _ => None,
        }
    }

    /// Take the automatic read of the uncertain attempt now in the slot, at
    /// most once. The basis names that attempt, so a later attempt in the same
    /// slot keeps its own read.
    pub(super) fn claim_automatic(&mut self, key: &SlotKey) -> Option<StatusBasis> {
        let Phase::SpentUncertain {
            basis, automatic, ..
        } = &mut self.slots.get_mut(key)?.phase
        else {
            return None;
        };
        if *automatic != Automatic::Due {
            return None;
        }
        *automatic = Automatic::Running;
        Some(basis.clone())
    }

    /// The automatic read for `basis` ended without settling its attempt.
    pub(super) fn automatic_ended(&mut self, basis: &StatusBasis) {
        if let Some(slot) = self.slots.get_mut(&basis.facts.key)
            && let Phase::SpentUncertain {
                basis: spent,
                automatic,
                ..
            } = &mut slot.phase
            && spent.token == basis.token
            && *automatic == Automatic::Running
        {
            *automatic = Automatic::Spent;
        }
    }

    pub(super) fn lost_answer(&self, key: &SlotKey) -> Option<LostAnswer> {
        match &self.slots.get(key)?.phase {
            Phase::SpentUncertain {
                automatic: Automatic::Spent,
                ..
            } => Some(LostAnswer::Unconfirmed),
            Phase::SpentUncertain { .. } => Some(LostAnswer::Checking),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn retention_deadline(&self, key: &SlotKey) -> Option<i64> {
        Some(self.slots.get(key)?.deadline_ms)
    }

    /// Where the slot for `key` stands, for a caller deciding what to show.
    /// None when no answer to that card was ever reserved, or the slot was
    /// dropped at its retention deadline.
    pub(super) fn phase(&self, key: &SlotKey) -> Option<SlotPhase> {
        Some(match &self.slots.get(key)?.phase {
            Phase::Free => SlotPhase::Free,
            Phase::Reserved(_) => SlotPhase::Reserved,
            Phase::Outstanding(_) => SlotPhase::Outstanding,
            Phase::SpentUncertain {
                automatic: Automatic::Spent,
                ..
            } => SlotPhase::Unconfirmed,
            Phase::SpentUncertain { .. } => SlotPhase::Checking,
            Phase::Unfinished { .. } => SlotPhase::Unfinished,
            Phase::Settled => SlotPhase::Settled,
        })
    }

    /// The cards the open reviews show, by slot key.
    pub(super) fn opened_keys(&self) -> impl Iterator<Item = &SlotKey> {
        self.openings.values().map(|opening| &opening.facts.key)
    }

    /// Every slot's retention deadline, at which [`Self::prune`] drops it, on
    /// the clock of the computer that filed the slot's card.
    pub(super) fn retention_deadlines(&self) -> impl Iterator<Item = (&SlotKey, i64)> + '_ {
        self.slots.iter().map(|(key, slot)| (key, slot.deadline_ms))
    }

    pub(super) fn status_began_after_loss(&self, basis: &StatusBasis, start: &ReadStart) -> bool {
        self.slots.get(&basis.facts.key).is_some_and(|slot| {
            matches!(&slot.phase, Phase::SpentUncertain { basis: spent, stamp, .. }
                if spent.token == basis.token && start.began_after(stamp))
        })
    }

    pub(super) fn apply_status(&mut self, basis: &StatusBasis, answered: bool) {
        let Some(slot) = self.slots.get_mut(&basis.facts.key) else {
            return;
        };
        let Phase::SpentUncertain {
            basis: spent,
            retry,
            ..
        } = &mut slot.phase
        else {
            return;
        };
        if spent.token != basis.token {
            return;
        }
        match (answered, retry.take()) {
            (true, _) => slot.phase = Phase::Settled,
            (false, Some((attempt, whole))) => slot.phase = Phase::Unfinished { attempt, whole },
            (false, None) => slot.release(),
        }
    }
}

pub(super) fn no_success(outcome: AnswerOutcome) -> AnswerOutcome {
    match outcome {
        AnswerOutcome::Accepted => AnswerOutcome::Unknown,
        other => other,
    }
}
