use std::collections::{BTreeMap, BTreeSet};

use super::super::{AppliedChoices, Generation, OwnerKey, PersonaPick, PickBlock, Sessions};
use super::{ModelRead, OpenDraft, OpenDraftId, OpenPicks, OpenPlace, OpenSnapshots};
use crate::wire::head_model::Selection;
use crate::wire::quick_sessions::{
    self as wire, Failure, Refusal, RefusalCode, Request, Row, Selector,
};
use subc_client_rs::CallError;

/// A reviewed first message, not a write. Only the matching editor's current
/// review can use it once, after revalidating all bound inputs.
#[derive(Clone, Debug)]
pub struct OpenPress {
    draft: OpenDraftId,
    review: u64,
    binding: Binding,
    retry: bool,
}

/// The immutable attribution of one `session.open` call. A retry gets a new
/// ticket; a replacement watch does not affect a current ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTicket {
    draft: OpenDraftId,
    owner: OwnerKey,
    generation: Generation,
    issued: u64,
}

impl OpenTicket {
    /// Send only on this computer's link.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }

    /// Send only on the link on which the press was accepted.
    pub fn generation(&self) -> Generation {
        self.generation
    }
}

/// Why an editor or reviewed press cannot emit an open write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenBlock {
    /// The editor is gone, or the review no longer matches the current input.
    StalePress,
    /// The selected owner's link cannot carry a write now.
    LinkUnavailable,
    /// Pick a project and one of its exact approved folders.
    FolderUnavailable,
    /// The selected owner doesn't open a session without a project, or its
    /// latest read of the choices no longer says that it does.
    ProjectNeeded,
    /// The latest model read did not offer the selected host, model, effort or tier.
    ModelUnavailable,
    /// There is no persona selection.
    PersonaMissing,
    /// The selection is not one of the owner's current sendable choices.
    Persona(PickBlock),
    /// There is no non-whitespace first message.
    BlankText,
    /// A Sending or Ambiguous attempt already owns this editor.
    Pending,
    /// A session exists but conflicts with this revision of the draft.
    Conflict,
    /// The last request of this editor may not go again as it was.
    NotRetryable,
    /// The owner already has an attempt or known session using this key.
    KeyUsed,
}

/// Why an explicit Check again cannot start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckBlock {
    /// Only an Ambiguous attempt on a still-open editor can be checked.
    NotAmbiguous,
    /// The attempt already has a check, possibly still waiting for a baseline.
    AlreadyChecking,
    /// The frozen attempt's original owner has no usable link.
    LinkUnavailable,
}

/// A Catalog persona that froze a different installed version on the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionNotice {
    /// The installed version reviewed before the write.
    pub reviewed: String,
    /// The version actually frozen on the session.
    pub started: String,
}

/// The last attempt of an open editor, including results of Check again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenState {
    /// A single write was emitted and has not answered.
    Sending,
    /// An explicit retry may send the same request if its binding still holds.
    NotSent,
    /// The write may have arrived. Only an explicit Check again can settle it.
    Ambiguous,
    /// The service refused the request. The text is kept and the key is
    /// spent unless a temporary folder or spending check failed before
    /// the service recorded either id.
    Refused(Refusal),
    /// A decisive receipt or enumeration agrees with the frozen request.
    Confirmed {
        /// The row reported by the service, even if its ID was already retired.
        row: Box<Row>,
        /// A change from the Catalog version reviewed at the press, if any.
        version_notice: Option<VersionNotice>,
    },
    /// One mismatched row or multiple rows named the attempt's key. Nothing is
    /// deleted and the editor keeps its text.
    Conflict(Vec<Row>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Binding {
    owner: OwnerKey,
    generation: Generation,
    revision: u64,
    models_revision: u64,
    folders_revision: u64,
    persona: PersonaPick,
}

#[derive(Debug)]
struct Frozen {
    binding: Binding,
    key: String,
    place: OpenPlace,
    runner: String,
    harness: String,
    model: Selection,
    request: Request,
}

impl Frozen {
    fn agrees(&self, row: &Row) -> bool {
        let place = match &self.place {
            OpenPlace::Project { id, folder } => {
                row.project_id.as_ref() == Some(id) && Some(&row.folder) == folder.as_ref()
            }
            // The owner names the folder it made; nothing here foretells it.
            OpenPlace::OwnFolder => row.project_id.is_none() && row.own_folder,
            // The row has the folder's real path, which differs from the one
            // picked where a link leads there. The key already says that the
            // session is this attempt's.
            OpenPlace::Folder(_) => row.project_id.is_none() && !row.own_folder,
            OpenPlace::Unpicked => false,
        };
        place
            && row.runner == self.runner
            && row.harness == self.harness
            && row.persona == self.binding.persona.selector()
            && row.model.same_as(&self.model)
    }

    fn version_notice(&self, row: &Row) -> Option<VersionNotice> {
        let reviewed = self.binding.persona.version();
        (wire::classify_selector(&row.persona) == Selector::Catalog
            && row.persona_version != reviewed)
            .then(|| VersionNotice {
                reviewed: reviewed.to_owned(),
                started: row.persona_version.clone(),
            })
    }
}

#[derive(Debug)]
pub(super) struct Attempt {
    revision: u64,
    state: OpenState,
    frozen: Option<Frozen>,
    issued: Option<u64>,
}

#[derive(Debug, Default)]
pub(super) struct Opens {
    pub(super) drafts: BTreeMap<OpenDraftId, OpenDraft>,
    pub(super) attempts: BTreeMap<OpenDraftId, Attempt>,
    bound: BTreeMap<OwnerKey, BTreeSet<String>>,
}

impl Opens {
    pub(super) fn withdraw(&mut self, owner: &OwnerKey) {
        self.attempts.retain(|id, attempt| {
            if attempt.issued.is_some()
                && attempt
                    .frozen
                    .as_ref()
                    .is_some_and(|frozen| &frozen.binding.owner == owner)
            {
                attempt.issued = None;
                attempt.state = OpenState::Ambiguous;
            }
            self.drafts.contains_key(id) || attempt.issued.is_some()
        });
    }

    pub(super) fn close(&mut self, id: OpenDraftId) -> Option<OwnerKey> {
        self.drafts.remove(&id)?;
        let attempt = self.attempts.get(&id)?;
        if attempt.issued.is_some() {
            return None;
        }
        self.attempts
            .remove(&id)?
            .frozen
            .map(|frozen| frozen.binding.owner)
    }

    pub(super) fn settle(&mut self, id: OpenDraftId, mut rows: Vec<Row>) {
        let Some(attempt) = self.attempts.get_mut(&id) else {
            return;
        };
        let Some(frozen) = attempt.frozen.take() else {
            return;
        };
        let confirmed = rows.len() == 1 && frozen.agrees(&rows[0]);
        attempt.state = if confirmed {
            let row = rows.pop().expect("unique matching row");
            if let Some(draft) = self.drafts.get_mut(&id)
                && draft.revision == attempt.revision
            {
                draft.text.clear();
                draft.changed();
            }
            OpenState::Confirmed {
                version_notice: frozen.version_notice(&row),
                row: Box::new(row),
            }
        } else {
            OpenState::Conflict(rows)
        };
    }
}

impl Sessions {
    /// The last attempt on this still-open editor. Closing does not undo a write.
    pub fn open_state(&self, id: OpenDraftId) -> Option<&OpenState> {
        self.open_draft(id)?;
        self.writes
            .opens
            .attempts
            .get(&id)
            .map(|attempt| &attempt.state)
    }

    /// Whether a new first-message review can start with the supplied snapshots.
    pub fn can_open(&self, id: OpenDraftId, snapshots: OpenSnapshots<'_>) -> Result<(), OpenBlock> {
        self.fresh_open_allowed(id)?;
        self.open_binding(id, snapshots).map(|_| ())
    }

    /// Open a confirmation without emitting a write or binding a request key.
    pub fn review_open(
        &mut self,
        id: OpenDraftId,
        snapshots: OpenSnapshots<'_>,
    ) -> Result<OpenPress, OpenBlock> {
        self.fresh_open_allowed(id)?;
        let binding = self.open_binding(id, snapshots)?;
        Ok(self.remember_open_review(id, binding, false))
    }

    /// Use a current confirmation once. The caller allocates the fresh key and
    /// message ID, then sends the returned request only on the ticket's link.
    pub fn press_open(
        &mut self,
        id: OpenDraftId,
        press: &OpenPress,
        snapshots: OpenSnapshots<'_>,
        request_key: &str,
        client_message_id: &str,
    ) -> Result<(OpenTicket, Request), OpenBlock> {
        let binding = self.use_open_review(id, press, snapshots, false)?;
        self.fresh_open_allowed(id)?;
        if self.known_open_key(&binding.owner, request_key)
            || self
                .writes
                .opens
                .bound
                .get(&binding.owner)
                .is_some_and(|keys| keys.contains(request_key))
        {
            return Err(OpenBlock::KeyUsed);
        }
        let draft = &self.writes.opens.drafts[&id];
        let picks = draft.picks.as_ref().expect("validated picks");
        let (project_id, folder) = match &picks.place {
            OpenPlace::Project { id, folder } => (Some(id.as_str()), folder.as_deref()),
            OpenPlace::OwnFolder => (None, None),
            OpenPlace::Folder(folder) => (None, Some(folder.as_str())),
            OpenPlace::Unpicked => unreachable!("validated place"),
        };
        let model = picks.model.as_ref().expect("validated model");
        let request = wire::open(
            &wire::Open {
                runner: &picks.runner,
                harness: &picks.harness,
                text: &draft.text,
                client_message_id,
                model,
                persona: binding.persona.selector(),
                project_id,
                folder,
            },
            request_key,
        );
        let frozen = Frozen {
            binding,
            key: request_key.to_owned(),
            place: picks.place.clone(),
            runner: picks.runner.clone(),
            harness: picks.harness.clone(),
            model: model.clone(),
            request,
        };
        let ticket = self.open_ticket(id, &frozen.binding);
        let request = frozen.request.clone();
        self.writes
            .opens
            .bound
            .entry(ticket.owner.clone())
            .or_default()
            .insert(frozen.key.clone());
        self.writes.opens.attempts.insert(
            id,
            Attempt {
                revision: frozen.binding.revision,
                state: OpenState::Sending,
                frozen: Some(frozen),
                issued: Some(ticket.issued),
            },
        );
        Ok((ticket, request))
    }

    /// Review one retry of a request that never left, or that was refused
    /// because its folder didn't answer. It cannot change any of the request's
    /// picks, text, key or message ID.
    pub fn review_open_retry(
        &mut self,
        id: OpenDraftId,
        snapshots: OpenSnapshots<'_>,
    ) -> Result<OpenPress, OpenBlock> {
        let binding = self.open_binding(id, snapshots)?;
        self.retry_frozen(id, &binding)?;
        Ok(self.remember_open_review(id, binding, true))
    }

    /// Revalidate a retry review and issue the frozen request on a fresh ticket.
    pub fn press_open_retry(
        &mut self,
        id: OpenDraftId,
        press: &OpenPress,
        snapshots: OpenSnapshots<'_>,
    ) -> Result<(OpenTicket, Request), OpenBlock> {
        let binding = self.use_open_review(id, press, snapshots, true)?;
        let request = self.retry_frozen(id, &binding)?.request.clone();
        let ticket = self.open_ticket(id, &binding);
        let attempt = self
            .writes
            .opens
            .attempts
            .get_mut(&id)
            .expect("validated retry");
        attempt.state = OpenState::Sending;
        attempt.issued = Some(ticket.issued);
        Ok((ticket, request))
    }

    /// Deliver the first reply on the current open ticket. Returns false for
    /// withdrawn, replaced or replayed tickets, which never apply a row.
    pub fn open_reply(&mut self, ticket: &OpenTicket, call: Result<&[u8], &CallError>) -> bool {
        if self.usable_generation(&ticket.owner) != Some(ticket.generation) {
            return false;
        }
        let id = ticket.draft;
        let Some(attempt) = self.writes.opens.attempts.get_mut(&id) else {
            return false;
        };
        if attempt.issued != Some(ticket.issued) {
            return false;
        }
        attempt.issued = None;
        let frozen = attempt.frozen.as_ref().expect("open in flight");
        let result = wire::open_outcome(call, ticket.owner.as_str(), &frozen.key);
        let state = match result {
            Ok(row)
                if self
                    .observe_open(&ticket.owner, ticket.issued, row.clone())
                    .is_ok() =>
            {
                self.writes.settle(id, vec![row]);
                None
            }
            Err(Failure::Refused(refusal)) => Some(OpenState::Refused(refusal)),
            Err(Failure::NotSent) => Some(OpenState::NotSent),
            Ok(_) | Err(Failure::Ambiguous | Failure::Malformed) => Some(OpenState::Ambiguous),
        };
        if !self.writes.opens.drafts.contains_key(&id) {
            self.writes.opens.attempts.remove(&id);
        } else if let Some(state) = state {
            let attempt = self
                .writes
                .opens
                .attempts
                .get_mut(&id)
                .expect("accepted open");
            if matches!(state, OpenState::Refused(_)) && !repeats(&state) {
                attempt.frozen = None;
            }
            attempt.state = state;
        }
        true
    }

    /// Press Check again on an Ambiguous attempt. The list waits for the
    /// original owner's watch to deliver its first valid notice. No write is
    /// emitted.
    pub fn check_again(&mut self, id: OpenDraftId) -> Result<(), CheckBlock> {
        let frozen = self.ambiguous_open(id).ok_or(CheckBlock::NotAmbiguous)?;
        let owner = frozen.binding.owner.clone();
        if self.has_check(&owner, id) {
            return Err(CheckBlock::AlreadyChecking);
        }
        // A list can be asked for one project's sessions but not for those
        // without one, which are looked for among all of the owner's.
        let project = match &frozen.place {
            OpenPlace::Project { id, .. } => Some(id.clone()),
            OpenPlace::OwnFolder | OpenPlace::Folder(_) | OpenPlace::Unpicked => None,
        };
        let key = frozen.key.clone();
        if !self.hold_check(&owner, id, project, key) {
            return Err(CheckBlock::LinkUnavailable);
        }
        Ok(())
    }

    /// Whether an explicit check is still holding the original owner's watch.
    pub fn check_running(&self, id: OpenDraftId) -> bool {
        self.ambiguous_open(id)
            .is_some_and(|frozen| self.has_check(&frozen.binding.owner, id))
    }

    fn ambiguous_open(&self, id: OpenDraftId) -> Option<&Frozen> {
        self.open_draft(id)?;
        let attempt = self.writes.opens.attempts.get(&id)?;
        (attempt.state == OpenState::Ambiguous).then_some(attempt.frozen.as_ref()?)
    }

    fn open_ticket(&mut self, draft: OpenDraftId, binding: &Binding) -> OpenTicket {
        OpenTicket {
            draft,
            owner: binding.owner.clone(),
            generation: binding.generation,
            issued: self.issue(),
        }
    }

    fn remember_open_review(
        &mut self,
        id: OpenDraftId,
        binding: Binding,
        retry: bool,
    ) -> OpenPress {
        let review = self.issue();
        self.writes
            .opens
            .drafts
            .get_mut(&id)
            .expect("validated draft")
            .review = Some(review);
        OpenPress {
            draft: id,
            review,
            binding,
            retry,
        }
    }

    fn use_open_review(
        &mut self,
        id: OpenDraftId,
        press: &OpenPress,
        snapshots: OpenSnapshots<'_>,
        retry: bool,
    ) -> Result<Binding, OpenBlock> {
        let draft = self
            .writes
            .opens
            .drafts
            .get_mut(&id)
            .ok_or(OpenBlock::StalePress)?;
        if press.draft != id || draft.review != Some(press.review) || press.retry != retry {
            return Err(OpenBlock::StalePress);
        }
        draft.review = None;
        let binding = self.open_binding(id, snapshots)?;
        if binding != press.binding {
            return Err(OpenBlock::StalePress);
        }
        Ok(binding)
    }

    fn fresh_open_allowed(&self, id: OpenDraftId) -> Result<(), OpenBlock> {
        let revision = self.open_draft(id).ok_or(OpenBlock::StalePress)?.revision;
        match self.writes.opens.attempts.get(&id) {
            Some(Attempt {
                state: OpenState::Sending | OpenState::Ambiguous,
                ..
            }) => Err(OpenBlock::Pending),
            Some(Attempt {
                state: OpenState::Conflict(_),
                revision: submitted,
                ..
            }) if *submitted == revision => Err(OpenBlock::Conflict),
            _ => Ok(()),
        }
    }

    fn retry_frozen(&self, id: OpenDraftId, binding: &Binding) -> Result<&Frozen, OpenBlock> {
        let attempt = self
            .writes
            .opens
            .attempts
            .get(&id)
            .ok_or(OpenBlock::NotRetryable)?;
        let frozen = attempt
            .frozen
            .as_ref()
            .filter(|frozen| repeats(&attempt.state) && &frozen.binding == binding);
        frozen.ok_or(OpenBlock::NotRetryable)
    }

    fn open_binding(
        &self,
        id: OpenDraftId,
        snapshots: OpenSnapshots<'_>,
    ) -> Result<Binding, OpenBlock> {
        let draft = self.open_draft(id).ok_or(OpenBlock::StalePress)?;
        let owner = &draft.owner;
        let generation = self
            .usable_generation(owner)
            .ok_or(OpenBlock::LinkUnavailable)?;
        if draft.text.trim().is_empty() {
            return Err(OpenBlock::BlankText);
        }
        let picks = draft.picks.as_ref().ok_or(OpenBlock::FolderUnavailable)?;
        let folders = snapshots.folders;
        // No folder is approved for a session without a project, so no list
        // of them is one of the things it was reviewed on.
        let folders_revision = match &picks.place {
            OpenPlace::Project { id, folder }
                if folders.owner == owner
                    && folders.project_id == id
                    && folder
                        .as_ref()
                        .is_some_and(|path| folders.approved.contains(path)) =>
            {
                folders.revision
            }
            OpenPlace::Project { .. } | OpenPlace::Unpicked => {
                return Err(OpenBlock::FolderUnavailable);
            }
            OpenPlace::OwnFolder | OpenPlace::Folder(_)
                if self
                    .personas
                    .choices(owner)
                    .is_some_and(AppliedChoices::opens_without_project) =>
            {
                0
            }
            OpenPlace::OwnFolder | OpenPlace::Folder(_) => {
                return Err(OpenBlock::ProjectNeeded);
            }
        };
        if !model_is_offered(owner, picks, snapshots) {
            return Err(OpenBlock::ModelUnavailable);
        }
        let selector = picks.persona.as_deref().ok_or(OpenBlock::PersonaMissing)?;
        let persona = self
            .personas
            .pick(owner, selector)
            .map_err(OpenBlock::Persona)?;
        Ok(Binding {
            owner: owner.clone(),
            generation,
            revision: draft.revision,
            models_revision: snapshots.models.revision,
            folders_revision,
            persona,
        })
    }
}

/// Whether the very request that ended in `state` may go again. The service
/// opened nothing in either case, and asks for the same request once the
/// folder answers.
fn repeats(state: &OpenState) -> bool {
    match state {
        OpenState::NotSent => true,
        OpenState::Refused(refusal) => matches!(
            refusal.code,
            RefusalCode::FolderUnavailable | RefusalCode::SpendingNotChecked
        ),
        _ => false,
    }
}

fn model_is_offered(owner: &OwnerKey, picks: &OpenPicks, snapshots: OpenSnapshots<'_>) -> bool {
    let models = snapshots.models;
    if models.owner != owner || models.runner != picks.runner || models.harness != picks.harness {
        return false;
    }
    let (ModelRead::Read(choices), Some(model)) = (models.read, &picks.model) else {
        return false;
    };
    choices.models.iter().any(|choice| {
        choice.provider == model.provider
            && choice.model == model.model
            && model
                .variant
                .as_ref()
                .is_none_or(|variant| choice.variants.contains(variant))
            && model
                .service_tier
                .as_ref()
                .is_none_or(|tier| choice.service_tiers.contains(tier))
    })
}
