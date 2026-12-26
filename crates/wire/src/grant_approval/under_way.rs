//! A permission card's delivery in the app's file of approvals under way
//! ([`crate::approvals_under_way`]): what is kept of it, and how it comes back
//! after a start of the app.
//!
//! The kept answer carries the person's signature. Before anything is offered
//! for it, both kept requests are built again from the card as it is served
//! now and the kept signature, which this computer's registered key must have
//! made over the text the card gives. They come back only if they are the same
//! byte for byte. So the file can't make the app send another card's answer, a
//! Decline or anything signed elsewhere.

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::TimeZone;

use super::{
    Current, Rules,
    checks::{AllowFacts, ChoiceFacts, Displayed, OpenFacts, vault_asks},
    signing::{AnswerRequest, VaultParams},
    slots::Attempt,
    transport::Whole,
};
use crate::{
    approval_registration::RouteGeneration,
    approvals_under_way::{self, Answer, Entry, Key, Kind, Stage, UnderWay},
    signable::Signable,
    wire::consent::grant_frame::PendingGrant,
};

/// One delivery's entry, for the task that delivers it.
#[derive(Clone)]
pub(super) struct Keep {
    pub(super) under_way: UnderWay,
    pub(super) entry: Entry,
}

impl OpenFacts {
    /// The card's entry with these requests. None for an answer that asks no
    /// vault first: it is one write, and nothing stands without it.
    pub(super) fn entry(&self, whole: &Whole) -> Option<Entry> {
        let (op, request) = whole.vault_request()?;
        let key = self.kept_key();
        Some(Entry {
            answer: Answer::Permission {
                answer: String::from_utf8(whole.answer().to_vec()).ok()?,
            },
            computer: key.computer,
            card: key.card,
            round: key.round,
            digest: key.digest,
            stage: Stage::Asked,
            operation: approvals_under_way::Operation::of(op)?,
            request: String::from_utf8(request.to_vec()).ok()?,
            until: approvals_under_way::until(self.deadline_ms),
        })
    }

    /// Which entry is this very card's, on this computer's list or that
    /// paired computer's.
    pub(super) fn kept_key(&self) -> Key {
        Key {
            kind: Kind::Permission,
            computer: match self.route.generation() {
                RouteGeneration::Here(_) => None,
                RouteGeneration::Paired(_) => Some(self.key.computer.clone()),
            },
            card: self.key.id.clone(),
            round: Some(self.round()),
            digest: self.frame_digest(),
        }
    }
}

impl<Z: TimeZone> Current<'_, Z> {
    /// The card of `kept` as it is served now, unchanged and readable here.
    fn card_of(&self, kept: &Entry) -> Option<(OpenFacts, Arc<Signable>)> {
        let (facts, pending) = self.open_facts(&kept.card, None)?;
        let PendingGrant::Reviewed(review) = pending else {
            return None;
        };
        (facts.kept_key() == kept.key()).then(|| (facts, review.clone()))
    }

    /// The delivery `kept` stands for, built anew.
    fn delivery(&self, kept: &Entry) -> Option<(OpenFacts, ChoiceFacts, Whole)> {
        let (facts, review) = self.card_of(kept)?;
        let Answer::Permission { answer } = &kept.answer else {
            return None;
        };
        let issued_at_ms = kept.envelopes()?.first()?["issued_at_ms"].as_i64()?;
        let (binding, (vault, params)) = if vault_asks(&facts, &review) {
            let asked = AnswerRequest::unsigned_params(&facts, &review, issued_at_ms)?;
            (None, asked)
        } else {
            let binding = self.registration.binding_for(&facts.route, self.routes)?;
            let signature = kept.params()?["signature_b64url"].as_str()?.to_owned();
            let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
            let unsigned = review.unsigned(binding.approval_key(), issued_at_ms)?;
            if !binding.approval_key().verify(&unsigned.text, &signature) {
                return None;
            }
            let signed = AnswerRequest::signed_params(&facts, &review, unsigned, &signature);
            (Some(binding), signed)
        };
        let whole = Whole::of(vault, &params);
        let again = facts.entry(&whole)?;
        if again.operation != kept.operation
            || again.request != kept.request
            || again.answer
                != (Answer::Permission {
                    answer: answer.clone(),
                })
        {
            return None;
        }
        let displayed = Displayed::of(&review, self.zone).ok()?;
        let choice = ChoiceFacts::Allow(Box::new(AllowFacts {
            review,
            binding,
            displayed,
        }));
        Some((facts, choice, whole))
    }
}

impl Rules {
    /// Keeps every delivery from here on in `under_way`, too.
    pub fn keep_in(&mut self, under_way: UnderWay) {
        self.under_way = under_way;
    }

    /// Brings back each delivery from before the start whose card is served
    /// again, unchanged, as one that [`Self::resend`] goes on with. Its press
    /// belongs to no opening, so no window's closing stops it. An answer that
    /// may have arrived comes back the same way: the vault and Approvals take
    /// the same bytes again as given before. Returns the slots, each by its
    /// computer and card.
    pub fn take_back(&mut self, current: &Current<'_, impl TimeZone>) -> Vec<(String, String)> {
        let mut back = Vec::new();
        for kept in self.under_way.waiting(Kind::Permission) {
            let Some((facts, choice, whole)) = current.delivery(&kept) else {
                continue;
            };
            let key = facts.key.clone();
            let attempt = Attempt::from_before(super::next_token(), Arc::new(facts), choice);
            let brought =
                self.state
                    .lock()
                    .unwrap()
                    .bring_back(key.clone(), attempt, Arc::new(whole));
            if brought {
                self.under_way.found(&kept.key());
                back.push((key.computer, key.id));
            }
        }
        back
    }

    /// Whether card `id` is one that a delivery from before the start stands
    /// for, which can't be checked before this computer's approval key is
    /// known for the card's computer. Until then nothing may be answered: a
    /// Decline could go beside a grant.
    pub fn waits_for_key(&self, current: &Current<'_, impl TimeZone>, id: &str) -> bool {
        self.under_way
            .waiting(Kind::Permission)
            .iter()
            .filter(|kept| kept.card == id)
            .any(|kept| {
                current.card_of(kept).is_some_and(|(facts, review)| {
                    !vault_asks(&facts, &review)
                        && current
                            .registration
                            .binding_for(&facts.route, current.routes)
                            .is_none()
                })
            })
    }

    /// What the task that delivers `whole` keeps of it.
    pub(super) fn keep(&self, facts: &OpenFacts, whole: &Whole) -> Option<Box<Keep>> {
        Some(Box::new(Keep {
            under_way: self.under_way.clone(),
            entry: facts.entry(whole)?,
        }))
    }
}

/// The parts of an answer that [`Whole`] is built of.
pub(super) type Parts = (Option<VaultParams>, serde_json::Value);
