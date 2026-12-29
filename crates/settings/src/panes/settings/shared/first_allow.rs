//! Apply on a shared setting whose press also sets up this computer's
//! approvals (`alfonso_wire::approval_registration::first_allow`): what the
//! press was made on, and the one way it goes on into the ordinary signature.
//!
//! The service can plan such a change only for a registered key, so before
//! the set-up there is no plan and no review to press on. The press is made on
//! the change itself and the values it was compared with. Afterwards an
//! ordinary review is prepared, with its own fresh reads, and only one of
//! exactly that change over exactly those values can take the press.

use std::{sync::Arc, time::Instant};

use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::{
    approval_registration::{
        Rules,
        first_allow::{Carried, Reviewed},
    },
    gate::Operation,
    wire::{
        Op,
        settings::{Edit, EditAction},
    },
};

use super::{
    super::admission::FrozenPair, Companion, Outcome, RegistrationObservation, Review, ReviewDraft,
    press::SigningJob,
};

/// One change of a shared setting as the person saw it: in which opening of
/// the review, which revision of the draft, the whole change, and the value
/// and sources of the setting it was compared with.
#[derive(Clone, PartialEq)]
pub struct ReviewedChange {
    opening: u64,
    revision: u64,
    edit: Edit,
    reference: Arc<FrozenPair>,
    also: Option<Box<Companion>>,
}

impl ReviewedChange {
    /// None when the values the draft was made on don't describe a change
    /// that can be shared.
    pub fn new(opening: u64, draft: &ReviewDraft<'_>) -> Option<Self> {
        Some(Self {
            opening,
            revision: draft.revision,
            edit: draft.edit.clone(),
            reference: Arc::new(FrozenPair::new(draft.schema, draft.edit, draft.reference)?),
            also: Companion::of(draft).ok()?.map(Box::new),
        })
    }
}

impl Reviewed for ReviewedChange {
    fn operation(&self) -> Operation {
        let action = |edit: &Edit| match &edit.action {
            EditAction::Set(value) => json!({ "set": value }),
            EditAction::Remove => json!("remove"),
        };
        let digest = |edit: &Edit| hex::encode(Sha256::digest(action(edit).to_string().as_bytes()));
        let also = self.also.as_deref().map(Companion::edit);
        let parts = |parts: &[&str]| -> String {
            parts
                .iter()
                .map(|part| format!("{}:{part}", part.len()))
                .collect()
        };
        let mut target = parts(&[
            &self.opening.to_string(),
            &self.revision.to_string(),
            &self.edit.module_id,
            &self.edit.path,
            &self.reference.base_generation.to_string(),
        ]);
        let mut choice = parts(&["publish", &digest(&self.edit)]);
        if let Some(also) = also {
            target.push_str(&parts(&[&also.path]));
            choice.push_str(&parts(&[&digest(also)]));
        }
        Operation {
            kind: Op::FleetSettingPublish.name(),
            target,
            choice,
        }
    }
}

impl<Owner: Copy + Eq> Review<Owner> {
    /// Goes on with an Apply whose press set this computer's approvals up,
    /// as [`Self::publish`] does with one pressed now, using up what that
    /// press left (`carried`) in place of a press at the gate. `opening` is
    /// the opening of the dialog this review is shown in.
    ///
    /// The review was prepared after the registration, so its reads are
    /// fresh. Nothing is signed unless it is ready, for the very change that
    /// was pressed, over the same values, and under the key the press
    /// registered.
    pub fn publish_carried(
        &mut self,
        owner: Owner,
        opening: u64,
        carried: Carried<ReviewedChange>,
        rules: &Rules,
        machine_id: Option<&str>,
        now: Instant,
    ) -> Option<SigningJob> {
        if owner != self.identity.owner || self.refresh.is_some() {
            return None;
        }
        let Outcome::Ready(prepared) = &self.outcome else {
            return None;
        };
        let checked = match prepared.frozen.observation(rules, machine_id) {
            Ok(RegistrationObservation::Eligible(checked)) => checked,
            Ok(_) => return None,
            Err(cause) => {
                self.reject(cause);
                return None;
            }
        };
        let fresh = ReviewedChange {
            opening,
            revision: self.identity.revision,
            edit: prepared.frozen.edit.clone(),
            reference: prepared.frozen.reference.clone(),
            also: prepared.frozen.also.clone().map(Box::new),
        };
        let key = carried.redeem(rules, &fresh, now)?;
        if hex::encode(key.fingerprint()) != prepared.frozen.registration.key_fingerprint {
            return None;
        }
        let (epoch, version) = (checked.epoch(), checked.version());
        let id = self.identity.press_id(epoch);
        Some(self.begin_signing(id, version))
    }
}
