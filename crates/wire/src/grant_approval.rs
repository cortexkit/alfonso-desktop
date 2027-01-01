//! One-shot decisions on a card that a signature allows, independent of the
//! window implementation. One press of Allow asks the person once and signs
//! once, however much the card asks for ([`crate::signable`]).

use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

use chrono::TimeZone;

use crate::{
    approval_registration::{GrantBinding, LiveRoutes, Rules as Registration},
    approvals_under_way::UnderWay,
    gate::Operation,
    wire::consent::Approvals,
};

mod checks;
mod confirmation;
mod first_allow;
mod outcomes;
mod phase;
mod setup;
mod signing;
mod slots;
mod status;
#[cfg(test)]
mod tests;
mod transport;
mod under_way;

use checks::{ChoiceFacts, OpenFacts};
pub use confirmation::{ConfirmationFacts, ConfirmationTargets};
pub use first_allow::Reviewed;
pub use phase::SlotPhase;
pub use setup::{SetupOffer, SetupReadiness};
pub use signing::{
    AnswerRequest, SignError, Signer, SigningInput, SigningJob, SigningResult, Started,
};
use slots::State;
pub use status::{LostAnswer, StatusContext, StatusRead, StatusResult};
pub use transport::{AnswerOutcome, Continuation, Handoff, PendingSend, SendContext};

/// How far ahead of the filing computer's clock a grant's issue time may be and
/// still offer Allow.
const ISSUE_SKEW_MS: i64 = 300_000;

/// The live owners and the current time and zone for one rules call.
pub struct Current<'a, Z> {
    pub approvals: &'a Approvals,
    pub registration: &'a Registration,
    pub routes: &'a dyn LiveRoutes,
    pub zone: &'a Z,
    /// This computer's clock. Each card is judged by its own computer's,
    /// which `approvals` tells from it.
    pub now_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Decline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no current, actionable grant for this opening.
    Unavailable,
    /// The press was not for exactly this intent in its owning window.
    NotAuthorized,
    /// The filing computer and card already have an answer attempt.
    Busy,
    /// The signer declined to sign or failed to produce a signature.
    Signing(SignError),
    /// The signature did not verify with the registered key.
    UnverifiedSignature,
}

/// The window holds this handle only while this review is visible and owned
/// by it. Drop it on closure, cover, replacement, or loss of the owner.
pub struct Opening {
    state: Weak<Mutex<State>>,
    window: u64,
    token: u64,
    facts: Arc<OpenFacts>,
}

/// Identifies the exact listing an answer was sent for, even after its
/// dialog has closed. It cannot reserve a slot or start another answer.
pub struct Filing(Arc<OpenFacts>);

impl AnswerRequest {
    pub fn filing(&self) -> Filing {
        Filing(self.reservation.facts.clone())
    }
}

impl Filing {
    /// A matching id alone isn't enough: a request can disappear and be
    /// filed again with identical words before this answer arrives.
    pub fn pending_id(&self, current: &Current<'_, impl TimeZone>) -> Option<&str> {
        current.still_open(&self.0).then_some(&self.0.key.id)
    }

    /// The card's id, whether or not the card still waits.
    pub fn id(&self) -> &str {
        &self.0.key.id
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state.lock().unwrap().retire(self.window, self.token);
        }
    }
}

/// One prepared decision. It does not keep its opening alive or reserve a slot.
pub struct Intent {
    window: u64,
    opening: u64,
    facts: Arc<OpenFacts>,
    choice: Arc<ChoiceFacts>,
    release: u64,
    operation: Operation,
}

/// A proved decline, expressed as the operation the grant driver consumes.
pub(crate) struct PermissionDecline<'a>(&'a Operation);

impl PermissionDecline<'_> {
    pub(crate) fn operation(&self) -> &Operation {
        self.0
    }
}

impl Intent {
    /// Authorize this operation with the owning window's gate on a real press,
    /// then give the same intent and gate to [`Rules::start`].
    pub fn operation(&self) -> &Operation {
        &self.operation
    }

    /// Keep the grant driver's existing one-use authorization. The proof can
    /// authorize only this intent's decline, never its Allow.
    pub fn authorize_decline_once(
        &self,
        card: &crate::wire::consent::Card,
        decline: &crate::wire::consent::DeclineOnce,
        card_now: i64,
        gate: &mut crate::gate::Gate,
        now: Instant,
    ) -> Result<(), crate::gate::Refusal> {
        if self.choice.decision() != Decision::Decline
            || self.facts.key.id != card.id
            || self.facts.round() != card.round
            || !decline.names(card, "decline", card_now)
        {
            return Err(crate::gate::Refusal::NotAuthorized);
        }
        gate.authorize_permission_decline(PermissionDecline(&self.operation), now)
    }

    /// The Allow facts this operation binds, for the whole card; none for
    /// Decline. The person confirms them once.
    pub fn confirmation(&self) -> Option<&ConfirmationFacts> {
        self.choice
            .allow()
            .map(|allow| &allow.displayed.confirmation)
    }

    /// The approval key registration this Allow was prepared under. None for
    /// Decline and for an Allow that this computer's vault asks about itself,
    /// which don't depend on the key.
    pub fn allow_registration(&self) -> Option<AllowRegistration> {
        let binding = self.choice.allow()?.binding.clone();
        binding.map(AllowRegistration)
    }
}

/// The registration an Allow was prepared under, kept only to tell later
/// whether it changed. It shows nothing of the registration and can't be
/// used to prepare, authorize or send anything.
pub struct AllowRegistration(GrantBinding);

impl AllowRegistration {
    /// Whether `registration` still holds exactly this registration for the
    /// route it was checked on: the same key, route and revision, with no
    /// status read in progress. Equal revision numbers from other rules
    /// don't count. It doesn't consult the live connection, so true never
    /// means the Allow may still be sent; [`Rules::intent_valid`] decides
    /// that.
    pub fn still_holds(&self, registration: &Registration) -> bool {
        registration.still_registered(&self.0)
    }
}

/// One rules owner shares answer slots across all its windows.
#[derive(Default)]
pub struct Rules {
    state: Arc<Mutex<State>>,
    /// Where a delivery that asks a vault first is kept as well, for the next
    /// start of the app.
    under_way: UnderWay,
}

impl Rules {
    /// Start showing a review in `window`. A window can only own one active
    /// opening, even if it has not dropped the previous handle yet.
    pub fn open(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        window: u64,
        id: &str,
    ) -> Result<Opening, Refusal> {
        self.open_picked(current, window, id, None)
    }

    /// [`Self::open`] for a card that offers a choice of records, with the one
    /// `picked`: it alone is reviewed, confirmed and signed. Another pick is
    /// another opening, which ends what was pressed under this one but not
    /// sent. The card's Decline doesn't depend on the pick and isn't offered
    /// here ([`crate::fleet_secret_card::decline`]).
    pub fn open_picked(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        window: u64,
        id: &str,
        picked: Option<&str>,
    ) -> Result<Opening, Refusal> {
        self.recheck(current);
        self.state.lock().unwrap().retire_window(window);
        let (facts, _) = current.open_facts(id, picked).ok_or(Refusal::Unavailable)?;
        let facts = Arc::new(facts);
        let token = next_token();
        self.state
            .lock()
            .unwrap()
            .open(window, token, facts.clone());
        Ok(Opening {
            state: Arc::downgrade(&self.state),
            window,
            token,
            facts,
        })
    }

    /// Read the decision's facts without spending a press. If the slot is
    /// busy, a press can still be consumed and refused by [`Self::start`].
    pub fn prepare(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        opening: &Opening,
        decision: Decision,
    ) -> Result<Intent, Refusal> {
        self.recheck(current);
        let choice = current
            .choice_facts(&opening.facts, decision)
            .ok_or(Refusal::Unavailable)?;
        let state = self.state.lock().unwrap();
        if !state.owns(opening.window, opening.token) {
            return Err(Refusal::Unavailable);
        }
        Ok(Intent {
            window: opening.window,
            opening: opening.token,
            facts: opening.facts.clone(),
            choice: Arc::new(choice),
            release: state.release_generation(&opening.facts.key),
            // The number names this intent's exact facts without exposing them
            // in the operation or allowing a second intent to spend its press.
            operation: Operation {
                kind: "grant.answer",
                target: next_token().to_string(),
                choice: opening.facts.names_picked(),
            },
        })
    }

    /// Retire changed openings and reservations. Replacing, invalidating, or
    /// removing a card requires new evidence and a new press, not another use
    /// of an earlier intent.
    pub fn recheck(&mut self, current: &Current<'_, impl TimeZone>) {
        let openings = {
            let mut state = self.state.lock().unwrap();
            state.prune(current.approvals, current.now_ms);
            state.opening_checks()
        };
        for (window, opening) in openings {
            if !current.still_open(&opening.facts) {
                self.state.lock().unwrap().retire(window, opening.token);
                continue;
            }
            if let Some(attempt) = opening.attempt
                && current
                    .choice_facts(&opening.facts, attempt.choice.decision())
                    .as_ref()
                    != Some(attempt.choice.as_ref())
            {
                self.state
                    .lock()
                    .unwrap()
                    .invalidate_attempt(&opening.facts.key, attempt.token);
            }
        }
    }
}

/// `parts` as one text that no other parts give, each with its length.
fn named(parts: &[&str]) -> String {
    let parts = parts.iter();
    parts.map(|part| format!("{}:{part}", part.len())).collect()
}

fn next_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .expect("grant approval token space exhausted")
}
