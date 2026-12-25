//! Visibility checks for the app's own Settings reviews, not file reviews.

use super::{ApplyId, Card, LevelReview, Owner, PlanId, PlanRequest, Waiting};
use crate::gate::Operation;
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{Visibility, levels::Reads};
use crate::wire::settings::{DraftKey, DraftPart};

impl LevelReview {
    /// Do not offer a review or conflict comparison of only the visible
    /// subset. A visible draft still counts its invalid inputs.
    pub fn available_visible(
        &self,
        state: &SettingsState,
        reads: &Reads,
        key: &DraftKey,
        window: Owner,
        visibility: Visibility,
    ) -> Result<(), Waiting> {
        if !visibility.draft_edits_visible(state, key) {
            let invalid = state
                .drafts
                .get(key)
                .filter(|_| visibility.draft_page_allowed(state, key))
                .map_or(0, |draft| draft.issues().len());
            return Err(if invalid == 0 {
                Waiting::NoEdits
            } else {
                Waiting::Invalid(invalid)
            });
        }
        self.available(state, reads, key, window)
    }

    /// Recheck on the press that asks for a plan. The existing review check
    /// still runs against the original draft and settings reads.
    pub fn begin_visible(
        &mut self,
        state: &SettingsState,
        reads: &Reads,
        key: &DraftKey,
        window: Owner,
        visibility: Visibility,
    ) -> Result<PlanRequest, Waiting> {
        if !visibility.draft_edits_visible(state, key) {
            return Err(Waiting::NoEdits);
        }
        self.begin(state, reads, key, window)
    }

    /// Hide the whole card when any of its changes cannot be named now.
    pub fn card_visible(
        &self,
        state: &SettingsState,
        reads: &Reads,
        key: &DraftKey,
        window: Owner,
        visibility: Visibility,
    ) -> Option<Card> {
        if !visibility.draft_edits_visible(state, key) || self.has_hidden_review(visibility) {
            return None;
        }
        self.card(state, reads, key, window)
    }

    /// Recheck at Apply as well as when drawing. A queued press for a card
    /// drawn before a loss of visibility cannot send that plan.
    pub fn apply_sent_visible(
        &mut self,
        state: &SettingsState,
        reads: &Reads,
        plan: &PlanId,
        operation: &Operation,
        visibility: Visibility,
    ) -> Option<ApplyId> {
        if !visibility.draft_edits_visible(state, &plan.key) || self.has_hidden_review(visibility) {
            return None;
        }
        self.apply_sent(state, reads, plan, operation)
    }

    fn has_hidden_review(&self, visibility: Visibility) -> bool {
        self.active().is_some_and(|snapshot| {
            let key = &snapshot.id.key;
            key.part == DraftPart::Module
                && snapshot
                    .edits
                    .iter()
                    .any(|edit| !visibility.edit_allowed(&key.module_id, &edit.path))
        })
    }

    /// Close affected unsent reviews and comparisons at the moment their
    /// evidence is retired. A later positive cannot revive them. An approval
    /// already sent stays locked until its existing completion path runs.
    pub fn retire_hidden(&mut self, state: &SettingsState, visibility: Visibility) -> bool {
        let hidden = self
            .unsent()
            .is_some_and(|plan| !visibility.draft_edits_visible(state, &plan.key))
            || self.has_hidden_review(visibility);
        let closed = if hidden && let Some(sent) = &mut self.applying {
            // The account may already be eligible again before the reply
            // arrives. Detach the plan now, including under another dialog.
            sent.retired = self.open.take().map(Box::new);
            true
        } else {
            hidden && self.close()
        };
        let before = self.comparing.len();
        self.comparing
            .retain(|key, _| visibility.draft_edits_visible(state, key));
        closed || before != self.comparing.len()
    }
}
