//! Allow on a grant whose press also sets up this computer's approvals
//! ([`crate::approval_registration::first_allow`]): what the press was made
//! on, and the one way its answer goes on into the ordinary signature.

use std::{sync::Arc, time::Instant};

use chrono::TimeZone;

use super::{Current, Intent, OpenFacts, Refusal, Rules, Started, checks::Displayed, named};
use crate::{
    approval_registration::first_allow::{self, Carried},
    gate::Operation,
    wire::consent::observation::GrantReadMark,
};

/// What a grant's review showed when its Allow was pressed: this opening of
/// the review, the exact filing with its round, route, deadline and the
/// digest of the whole request as it was served, and the words and dates of
/// what is to be confirmed.
#[derive(Clone)]
pub struct Reviewed {
    opening: u64,
    facts: Arc<OpenFacts>,
    release: u64,
    displayed: Arc<Displayed>,
}

impl PartialEq for Reviewed {
    fn eq(&self, other: &Self) -> bool {
        self.opening == other.opening
            && self.facts == other.facts
            && self.release == other.release
            && self.displayed == other.displayed
    }
}

impl Eq for Reviewed {}

impl Reviewed {
    pub(super) fn new(
        opening: u64,
        facts: Arc<OpenFacts>,
        release: u64,
        displayed: Arc<Displayed>,
    ) -> Self {
        Self {
            opening,
            facts,
            release,
            displayed,
        }
    }
}

impl first_allow::Reviewed for Reviewed {
    fn operation(&self) -> Operation {
        Operation {
            kind: "grant.answer",
            target: named(&[
                &self.facts.key.computer,
                &self.facts.key.id,
                &self.facts.round().to_string(),
                &self.opening.to_string(),
            ]),
            choice: named(&["approve", &self.facts.frame_digest()]) + &self.facts.names_picked(),
        }
    }
}

impl Rules {
    /// Goes on with an Allow whose press set this computer's approvals up,
    /// as [`Self::start`] does with one pressed now, using up what that press
    /// left (`carried`) in place of an authorization at the gate. `intent` is
    /// the Allow the review offers now that the key is registered.
    ///
    /// Nothing starts unless a read that began after `since`, taken once the
    /// registration had been read, showed the grant again, what that shows is
    /// exactly what was pressed, and the Allow would be signed with the very
    /// key that press registered.
    pub fn start_carried(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        carried: Carried<Reviewed>,
        intent: Intent,
        since: &GrantReadMark,
        now: Instant,
    ) -> Result<Started, Refusal> {
        self.recheck(current);
        let allow = intent.choice.allow().ok_or(Refusal::NotAuthorized)?;
        if !current
            .approvals
            .grant_read_since(&intent.facts.key.id, since)
        {
            return Err(Refusal::Unavailable);
        }
        let displayed =
            Displayed::of(&allow.review, current.zone).map_err(|_| Refusal::Unavailable)?;
        let fresh = Reviewed::new(
            intent.opening,
            intent.facts.clone(),
            intent.release,
            Arc::new(displayed),
        );
        let key = carried
            .redeem(current.registration, &fresh, now)
            .ok_or(Refusal::NotAuthorized)?;
        if allow.binding.is_none() || allow.key() != key {
            return Err(Refusal::NotAuthorized);
        }
        // Compares the review, the registration and what they show with the
        // intent once more, as after any press, and reserves the answer.
        self.begin(current, intent)
    }
}
