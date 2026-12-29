//! Approve on a settings card whose press also sets up this computer's
//! approvals ([`crate::approval_registration::first_allow`]): what the press
//! was made on, and the one way its approval goes on into the ordinary
//! signature.

use std::time::Instant;

use super::{APPROVE, Current, Names, Refusal, Review, Rules, SigningJob, readable};
use crate::{
    approval_registration::first_allow::{self, Carried},
    gate::Operation,
    wire::consent::Card,
};

/// A settings card and the names it was shown with. The statement to sign
/// can't be fixed yet: it names the key and the time.
#[derive(Clone, PartialEq)]
pub struct Reviewed {
    card: Box<Card>,
    names: Names,
    digest: String,
}

impl Reviewed {
    pub fn card(&self) -> &Card {
        &self.card
    }

    fn of(card: &Card, names: Names) -> Result<Self, Refusal> {
        let plan = card.plan.as_ref().ok_or(Refusal::NotHere)?;
        let digest = plan.signable().map_err(Refusal::Unreadable)?.digest.clone();
        Ok(Self {
            card: Box::new(card.clone()),
            names,
            digest,
        })
    }
}

impl first_allow::Reviewed for Reviewed {
    fn operation(&self) -> Operation {
        Operation {
            kind: "settings_card.approve",
            target: self.card.id.clone(),
            choice: [APPROVE, &self.digest, &self.card.round.to_string()]
                .map(|part| format!("{}:{part}", part.len()))
                .concat(),
        }
    }
}

/// The card as it could be approved here once this computer's approvals are
/// set up; an error for one that couldn't be even then, or whose approval is
/// already under way or went.
pub fn reviewed(current: &Current<'_>, rules: &Rules) -> Result<Reviewed, Refusal> {
    if !matches!(current.origin, super::Origin::Here) {
        return Err(Refusal::NotHere);
    }
    let (card, names) = readable(current)?;
    if rules.under_way(&card.id).is_some() || rules.round(card).is_some() {
        return Err(Refusal::RoundSpent);
    }
    Reviewed::of(card, names)
}

impl Rules {
    /// Goes on with an approval whose press set this computer's approvals up,
    /// as [`Self::start`] does with one pressed now, using up what that press
    /// left (`carried`) in place of an authorization at the gate.
    ///
    /// `fresh` is the card as a read that began after the registration was
    /// read showed it. Nothing starts unless that card, the one held now and
    /// the one pressed are the same, and the statement is signed with the
    /// very key that press registered. The statement is issued now.
    pub fn start_carried(
        &mut self,
        current: &Current<'_>,
        carried: Carried<Reviewed>,
        fresh: &Card,
        now: Instant,
    ) -> Result<SigningJob, Refusal> {
        let held = reviewed(current, self)?;
        if *held.card != *fresh {
            return Err(Refusal::Changed);
        }
        let review: Review = self.review(current)?;
        let key = carried
            .redeem(current.registration, &held, now)
            .ok_or(Refusal::Changed)?;
        if review.binding.approval_key() != key {
            return Err(Refusal::Changed);
        }
        Ok(self.begin(review.prepare(current.now_ms)?))
    }
}
