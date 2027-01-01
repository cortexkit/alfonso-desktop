//! Evidence from the served approval, before any labels or choices are projected.

use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::{Card, OPTION_EFFECTS};
use crate::gate::Operation;

const ELIGIBLE: &[&str] = &[
    "consent",
    "tool_permission",
    "macos_permission",
    "sandbox_escape",
    "grant",
    "secret_use",
    "vault_access",
    "vault_recovery_passkey",
    "config_plan",
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Offer {
    choice: String,
    deadline: i64,
}

impl Offer {
    pub(super) fn read(record: &Value) -> Option<Self> {
        let kind = record["kind"].as_str()?;
        if !ELIGIBLE.contains(&kind)
            || record["state"] != "pending"
            || record["onExpiry"] != "deny"
            || record["scope"]["operation"] == "service.sign_in"
            || ["signIn", "cardPicks", "flowInstall", "flowDecision"]
                .iter()
                .any(|key| !record[key].is_null())
            || (kind == "config_plan" && record["declineDoes"] != "leaves_the_file")
            || (kind != "config_plan" && !record["declineDoes"].is_null())
        {
            return None;
        }
        let deadline = record["expiresAtMs"].as_i64()?;
        let filed = record["createdAtMs"].as_i64()?;
        if !(1..=9_007_199_254_740_991).contains(&deadline) || deadline <= filed {
            return None;
        }
        let choice = record["default"].as_str()?;
        if !matches!(choice, "deny" | "decline") {
            return None;
        }
        let mut ids = BTreeSet::new();
        let mut decline = None;
        for option in record["options"].as_array()? {
            let id = option["id"].as_str()?;
            let effect = option["effect"].as_str()?;
            if !ids.insert(id) || !OPTION_EFFECTS.contains(&effect) {
                return None;
            }
            if effect == "decline" {
                // Only plain choices qualify. Extra fields could make this
                // decline save a rule, ask for a check or carry a selection.
                if decline.replace(id).is_some()
                    || option
                        .as_object()?
                        .keys()
                        .any(|key| !matches!(key.as_str(), "id" | "effect" | "label"))
                {
                    return None;
                }
            }
        }
        (decline == Some(choice)).then(|| Self {
            choice: choice.to_owned(),
            deadline,
        })
    }
}

/// A refusal of just the pending request, with no different effect from expiry.
/// Only the card reader can establish this from the served choice and policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclineOnce {
    operation: Operation,
    card: String,
    round: u64,
    choice: String,
    deadline: i64,
}

impl DeclineOnce {
    pub const KIND: &str = "ask.decline_once";

    pub fn operation(&self) -> &Operation {
        &self.operation
    }

    pub fn choice(&self) -> &str {
        &self.choice
    }

    pub fn names(&self, card: &Card, choice: &str, now: i64) -> bool {
        self.card == card.id
            && self.round == card.round
            && self.choice == choice
            && now < self.deadline
            && card
                .decline_offer(choice)
                .is_some_and(|offer| offer.deadline == self.deadline)
    }
}

impl Card {
    fn decline_offer(&self, choice: &str) -> Option<&Offer> {
        let offer = self.decline_once.as_ref()?;
        (offer.choice == choice
            && ELIGIBLE.contains(&self.kind.as_str())
            && self.state == "pending"
            && self.expires_at == Some(offer.deadline)
            && self.picks.is_none()
            && self.folder_choices.is_none()
            && self.lasting.as_ref().is_none_or(|v| {
                v.as_ref().is_ok_and(|lasting| {
                    lasting.answer(choice).is_none() && lasting.lists().next().is_none()
                })
            })
            && self.choices.is_none()
            && self.sign_in.is_none()
            && (self.kind != "config_plan" || (self.plan.is_some() && self.settings.is_some()))
            && !self.unreadable_spend()
            && !matches!(&self.vault, Some(Err(_)))
            && (!matches!(self.kind.as_str(), "vault_access" | "secret_use")
                || self.vault.is_some())
            && !matches!(&self.transient_preview, Some(Err(_)))
            && (self.is_grant()
                || self
                    .options
                    .iter()
                    .any(|option| option.id == choice && option.effect == "decline")))
        .then_some(offer)
    }

    /// Bind the proved refusal to the route and revision of the drawn control.
    pub fn decline_once(&self, choice: &str, route: String, revision: u64) -> Option<DeclineOnce> {
        let offer = self.decline_offer(choice)?;
        Some(DeclineOnce {
            operation: Operation {
                kind: DeclineOnce::KIND,
                target: route,
                choice: json!([self.id, self.round, revision, choice]).to_string(),
            },
            card: self.id.clone(),
            round: self.round,
            choice: choice.to_owned(),
            deadline: offer.deadline,
        })
    }
}

#[cfg(test)]
mod tests;
