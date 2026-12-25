use super::super::{OwnerKey, Sessions};
use crate::wire::head_model::{Choices, Selection};

/// A caller-supplied editor instance. Never reuse an ID for a different window
/// or after closing and reopening an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OpenDraftId(u64);

impl OpenDraftId {
    /// Wrap an identity allocated by the caller.
    pub fn new(id: u64) -> Self {
        Self(id)
    }
}

/// Where a first message's session works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenPlace {
    /// Nothing is picked yet.
    Unpicked,
    /// In a project on the selected owner.
    Project {
        /// The exact project ID.
        id: String,
        /// The exact approved path, if picked.
        folder: Option<String>,
    },
    /// Without a project: the owner makes the session a folder of its own.
    OwnFolder,
    /// Without a project, in exactly this folder of the owner.
    Folder(String),
}

impl OpenPlace {
    /// The project picked, if one is.
    pub fn project_id(&self) -> Option<&str> {
        match self {
            Self::Project { id, .. } => Some(id),
            Self::Unpicked | Self::OwnFolder | Self::Folder(_) => None,
        }
    }
}

/// The current picks in one first-message editor. These are not authoritative
/// until checked against current snapshots and applied persona choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPicks {
    /// The project and folder, or that the session has none.
    pub place: OpenPlace,
    /// The exact runner, without normalization.
    pub runner: String,
    /// The exact harness, without normalization.
    pub harness: String,
    /// The selected model, effort and service tier.
    pub model: Option<Selection>,
    /// The exact persona selector, if picked.
    pub persona: Option<String>,
}

/// The latest result of reading models for a specific owner, runner and harness.
#[derive(Clone, Copy, Debug)]
pub enum ModelRead<'a> {
    /// The latest read hasn't answered.
    Pending,
    /// The latest read failed, even if an older list is cached.
    Failed(&'a str),
    /// The latest read succeeded, possibly with an empty list.
    Read(&'a Choices),
}

impl<'a> ModelRead<'a> {
    /// What stands in place of the model list and whether it is a failure.
    pub fn notice(self) -> Option<(&'a str, bool)> {
        match self {
            Self::Pending => Some(("Reading the models it can run…", false)),
            Self::Failed(reason) => Some((reason, true)),
            Self::Read(choices) if choices.models.is_empty() => {
                Some(("No model is offered here.", false))
            }
            Self::Read(_) => None,
        }
    }
}

/// The caller's latest model snapshot, scoped to one owner and host.
#[derive(Clone, Copy, Debug)]
pub struct ModelSnapshot<'a> {
    /// The owner the caller read from.
    pub owner: &'a OwnerKey,
    /// The runner the caller read for.
    pub runner: &'a str,
    /// The harness the caller read for.
    pub harness: &'a str,
    /// The caller's revision for this state of the latest read.
    pub revision: u64,
    /// The latest read's state, not the last successful list.
    pub read: ModelRead<'a>,
}

/// The caller's current approved folders for a project on one owner. A session
/// without a project is not checked against it.
#[derive(Clone, Copy, Debug)]
pub struct FolderSnapshot<'a> {
    /// The owner of the project.
    pub owner: &'a OwnerKey,
    /// The exact project ID.
    pub project_id: &'a str,
    /// The caller's revision for this set of approved paths.
    pub revision: u64,
    /// The project's approved absolute paths on that computer.
    pub approved: &'a [String],
}

/// Supply current snapshots again at the actual press and at an explicit retry.
#[derive(Clone, Copy, Debug)]
pub struct OpenSnapshots<'a> {
    /// The current model read for the chosen host.
    pub models: ModelSnapshot<'a>,
    /// The current project folders on the chosen owner.
    pub folders: FolderSnapshot<'a>,
}

/// The mutable part of a first-message editor. A submitted attempt owns a
/// separate, frozen copy of its request, so editing never alters a write.
#[derive(Debug)]
pub struct OpenDraft {
    pub(super) owner: OwnerKey,
    pub(super) picks: Option<OpenPicks>,
    pub(super) text: String,
    pub(super) revision: u64,
    pub(super) review: Option<u64>,
}

impl OpenDraft {
    /// The selected owner.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }

    /// Picks on the current owner. An owner change clears them all.
    pub fn picks(&self) -> Option<&OpenPicks> {
        self.picks.as_ref()
    }

    /// The exact unsent text, or the updated text after a settlement or edit.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn changed(&mut self) {
        self.revision = self
            .revision
            .checked_add(1)
            .expect("first-message revision space exhausted");
        self.review = None;
    }
}

impl Sessions {
    /// Begin an editor on an owner. Returns false if the ID is already in use.
    /// The caller must allocate a fresh ID for every new instance.
    pub fn create_open_draft(&mut self, id: OpenDraftId, owner: OwnerKey, text: String) -> bool {
        if self.writes.opens.drafts.contains_key(&id)
            || self.writes.opens.attempts.contains_key(&id)
        {
            return false;
        }
        self.writes.opens.drafts.insert(
            id,
            OpenDraft {
                owner,
                picks: None,
                text,
                revision: 0,
                review: None,
            },
        );
        true
    }

    /// The editor's current text and picks, if the instance is still open.
    pub fn open_draft(&self, id: OpenDraftId) -> Option<&OpenDraft> {
        self.writes.opens.drafts.get(&id)
    }

    /// Change the owner, clearing all dependent picks but not the text.
    pub fn set_open_owner(&mut self, id: OpenDraftId, owner: OwnerKey) {
        if let Some(draft) = self.writes.opens.drafts.get_mut(&id)
            && draft.owner != owner
        {
            draft.owner = owner;
            draft.picks = None;
            draft.changed();
        }
    }

    /// Replace the picks without changing the owner or text.
    pub fn set_open_picks(&mut self, id: OpenDraftId, picks: OpenPicks) {
        if let Some(draft) = self.writes.opens.drafts.get_mut(&id)
            && draft.picks.as_ref() != Some(&picks)
        {
            draft.picks = Some(picks);
            draft.changed();
        }
    }

    /// Edit the first message without changing a submitted attempt.
    pub fn set_open_text(&mut self, id: OpenDraftId, text: String) {
        if let Some(draft) = self.writes.opens.drafts.get_mut(&id)
            && draft.text != text
        {
            draft.text = text;
            draft.changed();
        }
    }

    /// Cancel an open confirmation without binding a key or sending anything.
    pub fn cancel_open_review(&mut self, id: OpenDraftId) {
        if let Some(draft) = self.writes.opens.drafts.get_mut(&id) {
            draft.review = None;
        }
    }

    /// Close an instance and drop its Check again hold, if any. Its late open
    /// reply may still update the rail but cannot edit a reopened editor.
    pub fn close_open_draft(&mut self, id: OpenDraftId) {
        if let Some(owner) = self.writes.opens.close(id) {
            self.release_check(&owner, id);
        }
    }
}
