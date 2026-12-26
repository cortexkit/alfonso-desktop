use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{Reads, SettingsState};
use crate::panes::settings::{editing::DraftForms, review::admission, scope};
use crate::wire::projects::Listing;
use crate::wire::settings::{DraftKey, DraftPart, Level};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::panes::settings) struct PersonalBinding {
    workspace: Option<String>,
    pub(in crate::panes::settings) label: String,
    pub(in crate::panes::settings) stranded: bool,
}

/// Membership and the label under which authority was displayed. Compare
/// with current proof even if the same project and label have since returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonalProof {
    key: DraftKey,
    binding: PersonalBinding,
    epoch: u64,
    label_revision: u64,
    clash_revision: u64,
    schema_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::panes::settings) struct PageFacts {
    registry_epoch: u64,
    schema_revision: u64,
    label_revision: Option<u64>,
    clash_revision: Option<u64>,
    user_generation: Option<u64>,
    project_generation: Option<u64>,
    document_revision: Option<u64>,
}

impl PersonalProof {
    pub fn key(&self) -> &DraftKey {
        &self.key
    }

    pub fn label(&self) -> &str {
        &self.binding.label
    }
}

#[derive(Default)]
pub(super) struct Live {
    registry_live: bool,
    watch_live: bool,
    epoch: u64,
    serial: u64,
    // The serial for successful registry replies is not the membership
    // revision: an identical re-read must not revoke authority.
    membership_revision: u64,
    read_before_connection: u64,
    labels: BTreeMap<String, (String, u64)>,
    /// The labels as they were when both the registry and the watch were
    /// last live. They only keep rows in sight while either is read again,
    /// and never allow a change.
    drawn_labels: BTreeMap<String, String>,
    clashes: BTreeSet<(String, String)>,
    clash_revisions: BTreeMap<(String, String), u64>,
    schema_revisions: BTreeMap<String, u64>,
    generations: BTreeMap<(String, Option<String>), (u64, u64)>,
    document_revisions: BTreeMap<String, u64>,
}

impl Live {
    fn keep_labels(&mut self) {
        if self.registry_live && self.watch_live {
            let labels = self.labels.iter();
            self.drawn_labels = labels
                .map(|(id, (label, _))| (id.clone(), label.clone()))
                .collect();
        }
    }
}

fn schema_disagrees(state: &SettingsState, module: &str, digest: Option<&str>) -> bool {
    digest.is_some_and(|digest| {
        state
            .schemas
            .get(module)
            .and_then(|schema| schema.as_ref().ok())
            .is_none_or(|schema| schema.schema_digest != digest)
    })
}

fn generation_disagrees(state: &SettingsState, module: &str, generation: u64) -> bool {
    admission::announced(state, module)
        .and_then(|(approved, _)| approved)
        .is_some_and(|approved| approved != generation)
}

impl Reads {
    /// Retire presses made under the held schema even if the watch goes
    /// back to naming that schema before a replacement arrives.
    pub fn personal_watch_changed(&mut self, state: &SettingsState) {
        let mut generations = BTreeMap::new();
        if let Some(Ok(list)) = &state.modules {
            for row in list.modules.iter().chain(&list.projects) {
                if row.project_id.is_none()
                    && schema_disagrees(state, &row.module_id, row.schema_digest.as_deref())
                {
                    self.personal_schema_changed(&row.module_id);
                }
                if let Some(generation) = row.approved_generation {
                    let key = (row.module_id.clone(), row.project_id.clone());
                    let revision = self
                        .personal
                        .generations
                        .get(&key)
                        .filter(|(before, _)| *before == generation)
                        .map_or_else(
                            || {
                                self.personal.serial += 1;
                                self.personal.serial
                            },
                            |(_, revision)| *revision,
                        );
                    generations.insert(key, (generation, revision));
                }
            }
        }
        self.personal.generations = generations;
    }

    pub(in crate::panes::settings) fn page_facts(&self, project: &DraftKey) -> PageFacts {
        let Level::Project(id) = &project.level else {
            unreachable!("facts for a project page")
        };
        let live = &self.personal;
        let module = &project.module_id;
        PageFacts {
            registry_epoch: live.epoch,
            schema_revision: live
                .schema_revisions
                .get(module)
                .copied()
                .unwrap_or_default(),
            label_revision: live.labels.get(id).map(|(_, revision)| *revision),
            clash_revision: live
                .clash_revisions
                .get(&(module.clone(), id.clone()))
                .copied(),
            user_generation: live
                .generations
                .get(&(module.clone(), None))
                .map(|(_, revision)| *revision),
            project_generation: live
                .generations
                .get(&(module.clone(), Some(id.clone())))
                .map(|(_, revision)| *revision),
            document_revision: live.document_revisions.get(module).copied(),
        }
    }

    pub(in crate::panes::settings) fn generation_current(
        &self,
        key: &DraftKey,
        generation: u64,
    ) -> bool {
        let project = match &key.level {
            Level::Project(id) => Some(id.clone()),
            _ => None,
        };
        self.personal
            .generations
            .get(&(key.module_id.clone(), project))
            .or_else(|| {
                self.personal
                    .generations
                    .get(&(key.module_id.clone(), None))
            })
            .is_none_or(|(approved, _)| *approved == generation)
    }

    /// Withdraw every read of the module's user document, including the
    /// inherited values on project and workspace pages. Held values stay
    /// visible, but an answer already in flight cannot restore a read pair.
    pub fn user_document_changed(&mut self, module: &str) -> Vec<DraftKey> {
        *self
            .personal
            .document_revisions
            .entry(module.into())
            .or_default() += 1;
        let keys: Vec<_> = self
            .pages
            .keys()
            .filter(|key| key.module_id == module)
            .cloned()
            .collect();
        for key in &keys {
            self.pages.remove(key);
        }
        keys
    }

    pub fn personal_schema_changed(&mut self, module: &str) {
        *self
            .personal
            .schema_revisions
            .entry(module.into())
            .or_default() += 1;
    }

    /// A replacement daemon may use the same numbers for different data.
    /// A pair that pre-dates the connection cannot prove the user document.
    pub fn personal_connection_changed(&mut self) {
        self.personal.read_before_connection = self.last_id;
    }

    /// Only the driver's current successful reply counts. Keep ordinary
    /// reviews' frozen membership separate from personal proof.
    pub fn personal_registry(&mut self, listing: Option<&Listing>) -> bool {
        let changed = self.take_personal_registry(listing);
        self.personal.keep_labels();
        changed
    }

    fn take_personal_registry(&mut self, listing: Option<&Listing>) -> bool {
        let live = &mut self.personal;
        let changed = live.registry_live != listing.is_some()
            || live.membership_revision != self.membership.registry_read;
        live.registry_live = listing.is_some();
        live.membership_revision = self.membership.registry_read;
        if changed {
            live.epoch += 1;
            live.clash_revisions.clear();
        }
        let Some(listing) = listing else {
            live.labels.clear();
            return changed;
        };
        let labels = scope::personal_labels(listing);
        if labels.len() == live.labels.len()
            && labels
                .iter()
                .all(|(id, label)| live.labels.get(id).is_some_and(|(old, _)| old == label))
        {
            return changed;
        }
        live.serial += 1;
        live.labels = labels
            .into_iter()
            .map(|(id, label)| {
                let revision = live
                    .labels
                    .get(&id)
                    .filter(|(old, _)| old == &label)
                    .map_or(live.serial, |(_, revision)| *revision);
                (id, (label, revision))
            })
            .collect();
        true
    }

    /// Start trusting watch facts only after a live snapshot, not after a
    /// one-shot list. A stream end also retires the registry proof: an old
    /// reply must not qualify as the successful listing after recovery.
    pub fn personal_watch(&mut self, live: bool) -> bool {
        let changed = self.personal.watch_live != live;
        self.personal.watch_live = live;
        self.personal.keep_labels();
        if !live {
            changed | self.personal_registry(None)
        } else {
            changed
        }
    }

    /// Recheck all bound drafts, even those without an open review or a
    /// window. Stranding does not cancel an Apply or release its locks.
    pub fn recheck_personal(&mut self, state: &mut SettingsState) -> bool {
        let live = &mut self.personal;
        if !live.registry_live {
            return false;
        }
        let listing = &self.membership.projects;
        let clashes = if live.watch_live {
            admission::personal_clashes(state, listing)
        } else {
            BTreeSet::new()
        };
        if clashes != live.clashes {
            live.serial += 1;
            for key in clashes.symmetric_difference(&live.clashes) {
                live.clash_revisions.insert(key.clone(), live.serial);
            }
            live.clashes = clashes;
        }
        let mut changed = false;
        for (key, draft) in &mut state.drafts {
            let DraftPart::PersonalProject(id) = &key.part else {
                continue;
            };
            let Some(binding) = draft
                .personal_binding
                .as_mut()
                .filter(|binding| !binding.stranded)
            else {
                continue;
            };
            if listing.get(id) != Some(&binding.workspace)
                || live.clashes.contains(&(key.module_id.clone(), id.clone()))
            {
                Arc::make_mut(binding).stranded = true;
                changed = true;
            } else if live.watch_live
                && let Some((label, _)) = live.labels.get(id)
                && binding.label != *label
            {
                Arc::make_mut(binding).label.clone_from(label);
                changed = true;
            }
        }
        changed
    }

    /// The project of `key`'s draft and its workspace, unless something known
    /// speaks against showing the person's own settings for it.
    fn personal_member<'a>(
        &self,
        state: &SettingsState,
        key: &'a DraftKey,
    ) -> Option<(&'a String, Option<String>)> {
        let DraftPart::PersonalProject(id) = &key.part else {
            return None;
        };
        if key.level != Level::User
            || admission::announced(state, &key.module_id)
                .is_some_and(|(_, digest)| schema_disagrees(state, &key.module_id, digest))
            || admission::personal_contradicted(
                state,
                &key.module_id,
                id,
                &self.membership.projects,
            )
        {
            return None;
        }
        let workspace = self.membership.projects.get(id)?.clone();
        if state
            .drafts
            .get(key)
            .and_then(|draft| draft.personal_binding.as_ref())
            .is_some_and(|binding| binding.stranded || binding.workspace != workspace)
        {
            return None;
        }
        Some((id, workspace))
    }

    /// The label the project of `key`'s draft is drawn under: the proven one,
    /// or the last proven one while the registry is read again or the watch
    /// opens again. It is no proof, so a control drawn then does nothing.
    pub fn personal_drawn(&self, state: &SettingsState, key: &DraftKey) -> Option<&str> {
        let (id, _) = self.personal_member(state, key)?;
        let live = &self.personal;
        match live.registry_live {
            // Before the first proof there is nothing to keep.
            true if live.drawn_labels.is_empty() => None,
            true => live.labels.get(id).map(|(label, _)| label.as_str()),
            false => live.drawn_labels.get(id).map(String::as_str),
        }
    }

    pub fn personal_proof(&self, state: &SettingsState, key: &DraftKey) -> Option<PersonalProof> {
        let live = &self.personal;
        if !live.registry_live || !live.watch_live {
            return None;
        }
        let (id, workspace) = self.personal_member(state, key)?;
        let (label, label_revision) = live.labels.get(id)?;
        Some(PersonalProof {
            key: key.clone(),
            binding: PersonalBinding {
                workspace,
                label: label.clone(),
                stranded: false,
            },
            epoch: live.epoch,
            label_revision: *label_revision,
            clash_revision: live
                .clash_revisions
                .get(&(key.module_id.clone(), id.clone()))
                .copied()
                .unwrap_or_default(),
            schema_revision: live
                .schema_revisions
                .get(&key.module_id)
                .copied()
                .unwrap_or_default(),
        })
    }

    pub(in crate::panes::settings) fn personal_draft_proof(
        &self,
        state: &SettingsState,
        key: &DraftKey,
    ) -> Option<PersonalProof> {
        let proof = self.personal_proof(state, key)?;
        if state.show_pairs.get(key).is_some_and(|pair| {
            generation_disagrees(state, &key.module_id, pair.shown.base_generation)
        }) {
            return None;
        }
        let bound = state.drafts.get(key)?.personal_binding.as_deref()?;
        (&proof.binding == bound).then_some(proof)
    }

    /// Check membership at the point of staging, then use the existing
    /// forms for validation and mutation. The window still checks the
    /// control's page, owner and draft revision before invoking this seam.
    pub fn edit_personal<R>(
        &self,
        state: &mut SettingsState,
        proof: &PersonalProof,
        edit: impl FnOnce(&mut DraftForms<'_>) -> R,
    ) -> Option<R> {
        let key = &proof.key;
        if self.personal_proof(state, key).as_ref() != Some(proof) {
            return None;
        }
        self.personal_read(key)?;
        let pair = self.pair(state, key)?;
        if generation_disagrees(state, &key.module_id, pair.shown.base_generation) {
            return None;
        }
        let before = state.drafts.get(key).cloned();
        let result = state.latching(key, |state| Some(edit(&mut state.draft_forms(key)?)))?;
        let draft = state.drafts.get_mut(key)?;
        if draft.is_empty() {
            state.drafts.remove(key);
        } else if before.as_ref() != Some(draft)
            || draft.personal_binding.as_deref() != Some(&proof.binding)
        {
            // Even if later edits restore the same values, they are not the
            // revision offered by an earlier Discard button.
            draft.personal_binding = Some(Arc::new(proof.binding.clone()));
        }
        Some(result)
    }

    pub(in crate::panes::settings) fn personal_read(&self, key: &DraftKey) -> Option<u64> {
        self.ready_id(key)
            .filter(|id| *id > self.personal.read_before_connection)
    }
}
