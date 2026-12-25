use super::{DraftForms, LevelReview, Owner, editing, levels};
use crate::panes::settings::Page;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, DraftPart, Level};

/// A control belongs to the window and visit that drew it. The window
/// advances `visit` when its Settings place changes, not on focus changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDisplay {
    pub owner: Owner,
    pub visit: u64,
    pub page: Page,
    pub level: Level,
}

/// Authority displayed for one side of a project's Settings page. This is
/// not a write authorization; Apply still needs the ordinary input gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagePress {
    display: PageDisplay,
    key: DraftKey,
    round: u64,
    revision: u64,
    sibling_round: u64,
    sibling_revision: u64,
    claim: Option<DraftKey>,
    schema: String,
    generation: u64,
    display_generation: Option<u64>,
    facts: levels::PageFacts,
    proof: Option<levels::PersonalProof>,
}

impl PagePress {
    pub fn key(&self) -> &DraftKey {
        &self.key
    }
}

impl LevelReview {
    /// A read can change which draft edits are valid. Retire held controls
    /// without clearing the notices and comparisons the read is settling.
    pub fn draft_refreshed(&mut self, key: &DraftKey) {
        if editing::personal::sibling(key).is_some() {
            *self.revisions.entry(key.clone()).or_default() += 1;
        }
    }

    /// A commit can leave a newer user document even at an equal reported
    /// generation. No review from before that commit can regain authority.
    pub fn user_document_changed(&mut self, module: &str) {
        self.retire_module_reviews(module);
    }

    fn claims(&self, state: &SettingsState, key: &DraftKey) -> bool {
        let draft = state.drafts.get(key);
        if draft.is_some_and(editing::Draft::personal_stranded) {
            return false;
        }
        draft.is_some_and(editing::Draft::claims_page)
            || self.active_key() == Some(key)
            || self.locked(key)
            || self.comparing.contains_key(key)
            || self.rebase.get(key).is_some_and(|wait| !wait.read_returned)
    }

    /// The one draft whose actions the footer should offer on this project
    /// page and its setting subpages, independent of which controls it shows.
    pub fn page_claim(&self, state: &SettingsState, project: &DraftKey) -> Option<DraftKey> {
        if project.part != DraftPart::Module {
            return None;
        }
        let personal = editing::personal::sibling(project)?;
        [project.clone(), personal]
            .into_iter()
            .find(|key| self.claims(state, key))
    }

    pub fn sibling_claims(&self, state: &SettingsState, key: &DraftKey) -> bool {
        editing::personal::sibling(key).is_some_and(|other| self.claims(state, &other))
    }

    pub fn can_stage(&self, state: &SettingsState, key: &DraftKey, owner: Owner) -> bool {
        !self.locked_for(key, owner)
            && !self.sibling_claims(state, key)
            && !(matches!(key.part, DraftPart::PersonalProject(_))
                && self.rebase.get(key).is_some_and(|wait| !wait.read_returned))
            && !state
                .drafts
                .get(key)
                .is_some_and(editing::Draft::personal_stranded)
    }

    /// Use the actual window place, not the last poll's visible draft or
    /// the current focus. A personal key still displays at Project level.
    /// Each control also keeps its own field or list-item target.
    pub fn page_press(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        display: &PageDisplay,
        key: &DraftKey,
    ) -> Option<PagePress> {
        let project = DraftKey::new(display.page.module()?, display.level.clone());
        let personal = editing::personal::sibling(&project)?;
        let other = if key == &project {
            &personal
        } else if key == &personal {
            &project
        } else {
            return None;
        };
        let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
        let generation = state.show_pairs.get(key)?.shown.base_generation;
        Some(PagePress {
            display: display.clone(),
            key: key.clone(),
            round: self.round(key),
            revision: self.revisions.get(key).copied().unwrap_or_default(),
            sibling_round: self.round(other),
            sibling_revision: self.revisions.get(other).copied().unwrap_or_default(),
            claim: self.page_claim(state, &project),
            schema: schema.schema_digest.clone(),
            generation,
            display_generation: reads
                .shown(state, &project)
                .map(|show| show.base_generation),
            facts: reads.page_facts(&project),
            proof: reads.personal_proof(state, key),
        })
    }

    pub fn page_press_holds(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        display: &PageDisplay,
        press: &PagePress,
    ) -> bool {
        self.page_press(state, reads, display, &press.key).as_ref() == Some(press)
    }

    /// Add and text editors use the same check as the action that would
    /// submit them, so they can close without trying to stage anything.
    pub fn page_stage_holds(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        display: &PageDisplay,
        press: &PagePress,
    ) -> bool {
        let key = press.key();
        let project = DraftKey::new(&key.module_id, display.level.clone());
        self.page_press_holds(state, reads, display, press)
            && self.can_stage(state, key, display.owner)
            && reads.pair(state, key).is_some()
            && reads.generation_current(key, press.generation)
            && press
                .display_generation
                .is_none_or(|generation| reads.generation_current(&project, generation))
            && (!matches!(key.part, DraftPart::PersonalProject(_))
                || press.proof.is_some() && reads.personal_read(key).is_some())
    }

    /// The common staging entry for project-file and personal controls,
    /// including controls reached from a Settings search result.
    pub fn edit_page<R>(
        &mut self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        display: &PageDisplay,
        press: &PagePress,
        edit: impl FnOnce(&mut DraftForms<'_>) -> R,
    ) -> Option<R> {
        let key = press.key();
        if !self.page_stage_holds(state, reads, display, press) {
            return None;
        }
        let before = state.drafts.get(key).cloned();
        let edited = if matches!(key.part, DraftPart::PersonalProject(_)) {
            reads.edit_personal(state, press.proof.as_ref()?, edit)
        } else {
            state.latching(key, |state| {
                let mut forms = state.draft_forms(key)?;
                let edited = edit(&mut forms);
                if forms.draft().is_empty() {
                    state.drafts.remove(key);
                }
                Some(edited)
            })
        };
        if before.as_ref() != state.drafts.get(key) {
            self.draft_changed(key);
        }
        edited
    }
}
