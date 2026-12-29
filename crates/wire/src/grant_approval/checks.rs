use std::{borrow::Cow, sync::Arc};

use super::{ConfirmationFacts, Current, Decision};
use crate::{
    approval_registration::{
        ApprovalKey, ConnectionIdentity, GrantBinding, PairingIdentity, RouteGeneration,
    },
    grant_review::CarrierEvidence,
    permission_words as permission,
    signable::{Shown, Signable, Single},
    wire::consent::grant_frame::PendingGrant,
};

use chrono::TimeZone;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SlotKey {
    pub(super) computer: String,
    pub(super) id: String,
}

#[derive(PartialEq, Eq)]
pub(super) struct OpenFacts {
    pub(super) key: SlotKey,
    number: u64,
    round: u64,
    frame: [u8; 32],
    pub(super) route: ConnectionIdentity,
    pub(super) pairing: Option<PairingIdentity>,
    pub(super) carrier: Arc<CarrierEvidence>,
    pub(super) deadline_ms: i64,
    pub(super) answer_features: &'static [&'static str],
    /// The card's choice that allows, which an answer from anywhere names.
    pub(super) allow_choice: String,
    /// The record picked, on a card that offers a choice of them.
    pub(super) picked: Option<Picked>,
}

/// One record of a card that offers a choice, and whom it lets use what.
#[derive(PartialEq, Eq)]
pub(super) struct Picked {
    grant_id: String,
    digest: String,
    agent: String,
    secret: String,
}

impl OpenFacts {
    pub(super) fn pick(&self) -> Option<&str> {
        self.picked.as_ref().map(|one| one.grant_id.as_str())
    }

    /// Whether `now` is the same request of the same computer, whichever
    /// connection it was read over and however often it was read since.
    pub(super) fn same_filing(&self, now: &Self) -> bool {
        self.key == now.key
            && self.round == now.round
            && self.frame == now.frame
            && self.pairing == now.pairing
            && self.carrier == now.carrier
    }

    pub(super) fn round(&self) -> u64 {
        self.round
    }

    /// What a press on a card that offers a choice names to the input gate:
    /// the card, the choice, the Fonso, the secret and the record. Empty for
    /// any other card, whose one answer stands for all of it.
    pub(super) fn names_picked(&self) -> String {
        self.picked.as_ref().map_or_else(String::new, |picked| {
            super::named(&[
                &self.key.id,
                &self.allow_choice,
                &picked.agent,
                &picked.secret,
                &picked.digest,
            ])
        })
    }

    /// The digest of the whole request as it was served, in hex.
    pub(super) fn frame_digest(&self) -> String {
        hex::encode(self.frame)
    }
}

#[derive(PartialEq)]
pub(super) enum ChoiceFacts {
    Allow(Box<AllowFacts>),
    Decline,
}

impl ChoiceFacts {
    pub(super) fn decision(&self) -> Decision {
        match self {
            Self::Allow(_) => Decision::Allow,
            Self::Decline => Decision::Decline,
        }
    }

    pub(super) fn allow(&self) -> Option<&AllowFacts> {
        match self {
            Self::Allow(facts) => Some(facts),
            Self::Decline => None,
        }
    }
}

#[derive(PartialEq)]
pub(super) struct AllowFacts {
    pub(super) review: Arc<Signable>,
    /// The registered key that signs; None where nothing is signed because
    /// this computer's vault asks the person itself.
    pub(super) binding: Option<GrantBinding>,
    pub(super) displayed: Displayed,
}

impl AllowFacts {
    /// The key a signing job signs with. Only an Allow with one has a job.
    pub(super) fn key(&self) -> &ApprovalKey {
        let binding = self.binding.as_ref();
        binding
            .expect("only a signed Allow asks for its key")
            .approval_key()
    }
}

/// What a review shows of an Allow besides its card: the words of the
/// confirmation and the dates in the zone it was drawn in. It needs no
/// registration, so a review drawn before this computer's approvals are set
/// up has it as well.
#[derive(PartialEq, Eq)]
pub(super) struct Displayed {
    pub(super) confirmation: ConfirmationFacts,
    dates: Option<DisplayedDates>,
}

/// Why a checked card can't be put to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NotDisplayed {
    Unreadable,
    /// The confirmation can't show the whole request.
    CannotFit,
}

impl Displayed {
    pub(super) fn of(review: &Signable, zone: &impl TimeZone) -> Result<Self, NotDisplayed> {
        match review.shown() {
            Shown::Automation {
                review: automation, ..
            } => Ok(Self {
                confirmation: ConfirmationFacts::automation(review, automation)
                    .ok_or(NotDisplayed::CannotFit)?,
                // Its page shows no date of what is allowed: an automation's
                // approval lasts for its version.
                dates: None,
            }),
            Shown::Permission(review) | Shown::Choice { review, .. } => {
                let permission = permission::project(Some(review), zone)
                    .map_err(|_| NotDisplayed::Unreadable)?;
                Ok(Self {
                    confirmation: ConfirmationFacts::permission(&permission)
                        .ok_or(NotDisplayed::CannotFit)?,
                    dates: Some(DisplayedDates::of(permission)),
                })
            }
        }
    }
}

/// With the same checked review, only these parts of the projection can
/// change with the zone. Compare the rendered facts, not the zone's identity.
#[derive(PartialEq, Eq)]
struct DisplayedDates {
    delivery_note: String,
    caption: Cow<'static, str>,
    row_durations: Vec<Option<Cow<'static, str>>>,
}

impl DisplayedDates {
    fn of(permission: permission::Permission<'_>) -> Self {
        Self {
            row_durations: permission
                .rows
                .iter()
                .map(|row| row.duration.as_ref().map(|fact| fact.value.clone()))
                .collect(),
            delivery_note: permission.delivery_note,
            caption: permission.caption,
        }
    }
}

impl<Z: TimeZone> Current<'_, Z> {
    /// Whether one signature can answer all of card `id`: it has one thing to
    /// sign, or the computer that filed it takes one signature for a list.
    fn signs_whole(&self, id: &str, review: &Signable) -> bool {
        !review.signs_list() || self.approvals.takes_list(id)
    }

    /// The time on the computer that filed card `id`, which is what every
    /// time of the card is on.
    fn their_time(&self, id: &str) -> i64 {
        self.approvals.clock_of(id).their_time(self.now_ms)
    }

    pub(super) fn open_facts(
        &self,
        id: &str,
        pick: Option<&str>,
    ) -> Option<(OpenFacts, PendingGrant<'_>)> {
        // `computer_of` also returns None for a missing id. Only a card
        // actually indexed in Approvals can select the local route.
        self.approvals.cards.get(id)?;
        let route = match self.approvals.computer_of(id) {
            Some(computer) => self.routes.paired(computer)?,
            None => self.routes.here()?,
        };
        let (card, number) =
            self.approvals
                .observed_grant(&route, id, self.routes, self.registration)?;
        let there = self.their_time(id);
        let (pending, picked) = match (card.pending_grant(id, there)?, pick) {
            (PendingGrant::Offered(choices), Some(pick)) => {
                let record = choices.record(pick)?;
                let review = record.signable();
                if review.hour_id().is_some() {
                    let at = self.approvals.grant_issued_at(
                        &route,
                        id,
                        number,
                        self.routes,
                        self.registration,
                    )?;
                    if at < review.issued_at_ms() || at >= card.grant_deadline_ms()? {
                        return None;
                    }
                }
                if there >= review.deliver_until_ms() || !review.in_answer_scope() {
                    return None;
                }
                let [agent, secret, _] = choices.asks().item.names();
                let offers = &choices.asks().records;
                let offer = offers.iter().find(|offer| offer.grant_id == pick)?;
                let picked = Picked {
                    grant_id: pick.to_owned(),
                    digest: offer.digest.clone(),
                    agent: agent.to_owned(),
                    secret: secret.to_owned(),
                };
                (PendingGrant::Reviewed(review), Some(picked))
            }
            // A choice is made on such a card and on no other.
            (PendingGrant::Offered(_), None) | (_, Some(_)) => return None,
            (pending, None) => (pending, None),
        };
        let pairing = match route.generation() {
            RouteGeneration::Here(_) => None,
            RouteGeneration::Paired(_) => {
                Some(self.registration.pairing_identity(route.computer())?)
            }
        };
        let facts = OpenFacts {
            key: SlotKey {
                computer: route.computer().into(),
                id: id.into(),
            },
            number,
            round: card.round,
            frame: card.grant_frame_fingerprint()?,
            route: route.identity(),
            pairing,
            carrier: card.grant_carrier()?.clone(),
            deadline_ms: card.grant_deadline_ms()?,
            answer_features: card.grant_answer_features()?,
            allow_choice: card
                .signable_for(pick)
                .map_or("approve", |review| review.allow_choice())
                .to_owned(),
            picked,
        };
        Some((facts, pending))
    }

    pub(super) fn still_open(&self, opening: &OpenFacts) -> bool {
        self.facts_again(opening)
            .is_some_and(|(found, _)| found == *opening)
    }

    /// The facts of `opening`'s card now, for the record picked there.
    fn facts_again(&self, opening: &OpenFacts) -> Option<(OpenFacts, PendingGrant<'_>)> {
        self.open_facts(&opening.key.id, opening.pick())
    }

    pub(super) fn choice_facts(
        &self,
        opening: &OpenFacts,
        decision: Decision,
    ) -> Option<ChoiceFacts> {
        if decision == Decision::Decline {
            let declines = opening.picked.is_none() && self.still_open(opening);
            return declines.then_some(ChoiceFacts::Decline);
        }
        let review = self.allow_review(opening)?;
        let binding = if vault_asks(opening, review) {
            None
        } else {
            Some(self.registration.binding_for(&opening.route, self.routes)?)
        };
        Some(ChoiceFacts::Allow(Box::new(AllowFacts {
            review: review.clone(),
            binding,
            displayed: Displayed::of(review, self.zone).ok()?,
        })))
    }

    /// When an envelope for the vault that filed card `id` is issued now.
    pub(super) fn vault_issued_at(&self, id: &str) -> i64 {
        self.approvals.clock_of(id).vault_issued_at(self.now_ms)
    }

    pub(super) fn hour_start(&self, opening: &OpenFacts) -> Option<i64> {
        let route = match opening.route.generation() {
            RouteGeneration::Here(_) => self.routes.here()?,
            RouteGeneration::Paired(_) => self.routes.paired(&opening.key.computer)?,
        };
        if route.identity() != opening.route {
            return None;
        }
        self.approvals.grant_issued_at(
            &route,
            &opening.key.id,
            opening.number,
            self.routes,
            self.registration,
        )
    }

    pub(super) fn signs_list(&self, opening: &OpenFacts) -> bool {
        matches!(self.facts_again(opening), Some((_, PendingGrant::Reviewed(review)))
            if review.signs_list())
    }

    pub(super) fn refuses_list(&self, opening: &OpenFacts) -> bool {
        self.signs_list(opening) && !self.approvals.takes_list(&opening.key.id)
    }

    /// The common, registration-independent review checks for Allow and setup.
    /// A card with several things to sign passes only where one signature for
    /// all of them is taken: there is no way back to one for each.
    pub(super) fn allow_review(&self, opening: &OpenFacts) -> Option<&Arc<Signable>> {
        let (found, PendingGrant::Reviewed(review)) = self.facts_again(opening)? else {
            return None;
        };
        (found == *opening
            && self.signs_whole(&opening.key.id, review)
            && allow_time(review, self.their_time(&opening.key.id)))
        .then_some(review)
    }
}

/// Whether an Allow of `review` is left to the vault's own question. A vault
/// takes no signature over an envelope alone from the app on its own computer:
/// it asks the person there itself, once, before it grants.
pub(super) fn vault_asks(opening: &OpenFacts, review: &Signable) -> bool {
    matches!(opening.route.generation(), RouteGeneration::Here(_))
        && !review.signs_list()
        && matches!(review.single(), Single::Vault)
}

fn allow_time(review: &Signable, now_ms: i64) -> bool {
    review.issued_at_ms() <= now_ms.saturating_add(super::ISSUE_SKEW_MS)
        && review.first_end_ms().is_none_or(|end| now_ms < end)
}
