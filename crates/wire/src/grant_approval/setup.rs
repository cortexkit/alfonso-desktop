use chrono::TimeZone;

use super::{
    Current, OpenFacts, Opening, Rules, SlotPhase, State,
    checks::{Displayed, NotDisplayed, vault_asks},
    first_allow::Reviewed,
};
use crate::approval_registration::{
    ApprovalKey, GrantSetupAction, GrantSetupProof, SetupRegistration, Ticket,
};
use std::sync::{Arc, Mutex, Weak};

/// A review's setup readiness. No state authorizes a press or issues a read.
#[derive(PartialEq, Eq)]
pub enum SetupReadiness {
    /// There is no live, timely, reviewable filing with a free answer slot.
    Unavailable,
    /// The checked review will not fit the approval confirmation.
    CannotFit,
    /// No current status proof on the filing route. The read owner decides
    /// whether a read is due, is in flight, or already failed.
    NoStatusProof,
    /// A fitting review, but its registration cannot start setup.
    UnavailableRegistration,
    Registered,
    Offer(SetupOffer),
}

/// Captures an offer's exact filing, answer generation and registration.
/// The driver still owns the surface, dispatch and confirmation tickets.
#[derive(Clone)]
pub struct SetupOffer {
    state: Weak<Mutex<State>>,
    opening: u64,
    facts: Arc<OpenFacts>,
    release: u64,
    registration: GrantSetupProof,
    displayed: Arc<Displayed>,
}

impl PartialEq for SetupOffer {
    fn eq(&self, other: &Self) -> bool {
        self.opening == other.opening
            && self.facts == other.facts
            && self.release == other.release
            && self.registration == other.registration
            && self.displayed == other.displayed
    }
}

impl Eq for SetupOffer {}

impl Rules {
    /// Evaluate only on a changed fact or at [`Self::next_boundary`]. Fit is
    /// checked before registration so even an unread route cannot suggest setup
    /// or cause a read for an oversized review.
    pub fn setup_readiness(
        &self,
        current: &Current<'_, impl TimeZone>,
        opening: &Opening,
    ) -> SetupReadiness {
        let release = {
            let state = self.state.lock().unwrap();
            if !state.owns(opening.window, opening.token) {
                return SetupReadiness::Unavailable;
            }
            let Some(release) = free_release(&state, &opening.facts) else {
                return SetupReadiness::Unavailable;
            };
            release
        };
        let Some(review) = current.allow_review(&opening.facts) else {
            return SetupReadiness::Unavailable;
        };
        let displayed = match Displayed::of(review, current.zone) {
            Ok(displayed) => displayed,
            Err(NotDisplayed::Unreadable) => return SetupReadiness::Unavailable,
            Err(NotDisplayed::CannotFit) => return SetupReadiness::CannotFit,
        };
        if vault_asks(&opening.facts, review) {
            // Nothing is signed, so there is no key to set up.
            return SetupReadiness::Registered;
        }
        match current
            .registration
            .grant_setup_on(&opening.facts.route, current.routes)
        {
            SetupRegistration::NoStatusProof => SetupReadiness::NoStatusProof,
            SetupRegistration::Unavailable => SetupReadiness::UnavailableRegistration,
            SetupRegistration::Registered => SetupReadiness::Registered,
            SetupRegistration::Offer(registration) => SetupReadiness::Offer(SetupOffer {
                state: Arc::downgrade(&self.state),
                opening: opening.token,
                facts: opening.facts.clone(),
                release,
                registration,
                displayed: Arc::new(displayed),
            }),
        }
    }

    /// Check the exact offer at the first press, including the settled status
    /// revision. The existing registration operation still consumes the gate.
    pub fn setup_offer_valid(
        &self,
        current: &Current<'_, impl TimeZone>,
        opening: &Opening,
        offer: &SetupOffer,
    ) -> bool {
        matches!(self.setup_readiness(current, opening), SetupReadiness::Offer(now) if now == *offer)
    }
}

impl SetupOffer {
    /// The computer that filed the request, not one of its recipients.
    pub fn computer(&self) -> &str {
        self.facts.route.computer()
    }

    pub fn action(&self) -> GrantSetupAction {
        self.registration.action()
    }

    /// What the review shows, for an Allow whose press sets this computer up
    /// first.
    pub fn reviewed(&self) -> Reviewed {
        Reviewed::new(
            self.opening,
            self.facts.clone(),
            self.release,
            self.displayed.clone(),
        )
    }

    /// Check the filing, answer slot and key after setup starts. Covering the
    /// dialog retires its Allow and Decline controls, not the setup chain.
    /// The owner must also check its surface and current operation or challenge;
    /// a registration step can legitimately replace the initial status proof.
    pub fn still_current(&self, current: &Current<'_, impl TimeZone>) -> bool {
        self.filing_current(current)
            && self
                .registration
                .holds(current.registration, current.routes)
    }

    /// Bind the chain's first action if it is making the missing approval key.
    /// Call after the existing start consumes the press, before dispatch.
    pub fn track_key_creation(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        ticket: &Ticket,
    ) -> bool {
        self.filing_current(current)
            && self
                .registration
                .track_creation(current.registration, current.routes, ticket)
    }

    /// Advance from Missing only after observing the key this ticket actually
    /// created, before applying its completion to the registration chain.
    /// A make-if-absent result alone does not prove which ticket made a key.
    pub fn key_created(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        ticket: &Ticket,
        created: &ApprovalKey,
    ) -> bool {
        self.filing_current(current)
            && self
                .registration
                .key_created(current.registration, current.routes, ticket, created)
    }

    fn filing_current(&self, current: &Current<'_, impl TimeZone>) -> bool {
        self.state.upgrade().is_some_and(|state| {
            free_release(&state.lock().unwrap(), &self.facts) == Some(self.release)
        }) && current.allow_review(&self.facts).is_some()
    }
}

fn free_release(state: &State, facts: &OpenFacts) -> Option<u64> {
    matches!(state.phase(&facts.key), None | Some(SlotPhase::Free))
        .then(|| state.release_generation(&facts.key))
}
