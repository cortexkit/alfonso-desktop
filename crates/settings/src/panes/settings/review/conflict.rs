//! What follows when Subconscious refuses a module draft's plan or approval
//! because the saved settings changed under it. The refused plan's digest
//! is never used again. The draft keeps its edits and waits, unreviewable,
//! for a read begun after the refusal: a read already under way when it
//! came, or one that fails, never counts. Once that read is in, Review…
//! opens a comparison of the settings saved now with the draft, which plans
//! nothing, and only the person's press of Revise draft… in that
//! comparison moves the draft onto exactly the read it showed, even at the
//! same generation. A new review is then a new press. Budgets' draft of the
//! spending limits keeps its own rule ([`LevelReview::after_read`]), and so
//! does a draft of the person's own settings for one project: it has no
//! comparison, and the next press of Review… moves it
//! ([`LevelReview::adopt_read`]).

use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, DraftPart};

use super::{LevelReview, Owner, Waiting, levels};

/// A refusal because the saved settings changed. Only a read started
/// after the refusal can replace what the review showed.
pub(super) struct Rebase {
    /// An ordinary budget conflict needs a newer module generation. When
    /// only the shared record changed, a new read at the same generation
    /// suffices: the replacement record can carry exactly the old value.
    pub(super) after_generation: Option<u64>,
    pub(super) after_read: u64,
    /// Once the required read returns, the conflict itself is no longer a
    /// read in progress. A personal draft can be discarded again.
    pub(super) read_returned: bool,
}

/// A comparison open over a draft, in the window that shows it.
pub(super) struct Comparing {
    owner: Owner,
    serial: u64,
}

/// One opening of a comparison, in one window. A press made in a
/// comparison closed since, or in another window's, names another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareId {
    pub key: DraftKey,
    pub owner: Owner,
    serial: u64,
}

/// What a press of Revise draft… adopts: the comparison it was drawn in,
/// the exact read whose settings that comparison showed, and the draft it
/// showed them beside. Once any of these is replaced the press does
/// nothing, and the comparison shows the newer read for another press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub compare: CompareId,
    read: u64,
    generation: u64,
    round: u64,
}

/// How far the read the comparison waits for has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareState {
    /// The read begun after the refusal is under way.
    Reading,
    /// It failed; the page offers to read again.
    Failed,
    /// It is in. Now saved is that read's pair ([`levels::Reads::pair`]),
    /// and a press of Revise draft… carries this.
    Fresh(Revision),
}

/// A comparison as the window that owns it draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// What Back to editing names: it closes this comparison and no later
    /// one.
    pub id: CompareId,
    pub state: CompareState,
}

impl LevelReview {
    /// Why `window` can't review `key`'s draft while the saved settings
    /// that changed under its last review haven't been compared with it.
    pub(super) fn conflicted(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Waiting {
        if key.part != DraftPart::Module {
            return Waiting::BaseChanged;
        }
        match self.comparing.get(key) {
            Some(open) if open.owner == window => Waiting::Comparing,
            Some(_) => Waiting::Elsewhere,
            None if self.fresh(state, reads, key).is_some() => Waiting::Compare,
            None if self.reread_failed(reads, key) => Waiting::RereadFailed,
            None => Waiting::Rereading,
        }
    }

    /// Whether a window other than `window` has the comparison of `key`'s
    /// draft open: until it goes back to editing or leaves the draft, that
    /// window holds the draft, as the window reviewing a draft holds it.
    pub(super) fn compared_elsewhere(&self, key: &DraftKey, window: Owner) -> bool {
        self.comparing
            .get(key)
            .is_some_and(|open| open.owner != window)
    }

    /// The read a comparison of `key`'s draft shows: the level's latest,
    /// complete and begun after the refusal, with its pair's generation.
    fn fresh(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
    ) -> Option<(u64, u64)> {
        let wait = self.rebase.get(key)?;
        let read = reads.ready_id(key).filter(|read| *read > wait.after_read)?;
        let pair = reads.pair(state, key)?;
        Some((read, pair.shown.base_generation))
    }

    /// Whether the read begun after the refusal is over without a pair to
    /// compare: it failed, its halves were read at different generations,
    /// one half answered only with older settings, or it read through the
    /// wrong workspace. Nothing more will come of it, so the person may read
    /// again; a read still under way is not over.
    fn reread_failed(&self, reads: &levels::Reads, key: &DraftKey) -> bool {
        self.rebase.get(key).is_some_and(|wait| {
            reads.started_id(key) > wait.after_read && reads.status(key).retry_reason().is_some()
        })
    }

    pub(super) fn open_comparison(&mut self, key: &DraftKey, owner: Owner) {
        self.serial += 1;
        self.comparing.insert(
            key.clone(),
            Comparing {
                owner,
                serial: self.serial,
            },
        );
    }

    /// Window `window`'s press of Review… on `key`'s draft once the read
    /// after the refusal is in: it opens the comparison, which plans,
    /// applies and sends nothing. Says whether it opened.
    pub fn compare(
        &mut self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> bool {
        if self.available(state, reads, key, window) != Err(Waiting::Compare) {
            return false;
        }
        self.open_comparison(key, window);
        true
    }

    /// Window `window`'s press of Review… on `key`'s draft of the person's
    /// own settings for one project, before the review begins: a draft made
    /// over older settings moves onto the ones read now, so the review shows
    /// what the person's file holds now beside the draft. An edit that asks
    /// for what that file already holds is dropped, and a draft left with no
    /// edit ends. A save made elsewhere never moves such a draft by itself,
    /// and one that can't be reviewed now stays as it is. Says whether the
    /// draft changed.
    pub fn adopt_read(
        &mut self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> bool {
        if !matches!(key.part, DraftPart::PersonalProject(_))
            || self.available(state, reads, key, window).is_err()
            || reads.personal_draft_proof(state, key).is_none()
            || !state.adopt_draft(key)
        {
            return false;
        }
        self.draft_changed(key);
        if !state.drafts.contains_key(key) {
            self.ended(key);
        }
        true
    }

    /// The comparison of `key`'s draft, to the window that owns it alone.
    pub fn comparison(
        &self,
        state: &SettingsState,
        reads: &levels::Reads,
        key: &DraftKey,
        window: Owner,
    ) -> Option<Comparison> {
        let open = self
            .comparing
            .get(key)
            .filter(|open| open.owner == window)?;
        let id = CompareId {
            key: key.clone(),
            owner: open.owner,
            serial: open.serial,
        };
        let progress = match self.fresh(state, reads, key) {
            Some((read, generation)) if state.drafts.contains_key(key) && !self.locked(key) => {
                CompareState::Fresh(Revision {
                    compare: id.clone(),
                    read,
                    generation,
                    round: self.round(key),
                })
            }
            _ if self.reread_failed(reads, key) => CompareState::Failed,
            _ => CompareState::Reading,
        };
        Some(Comparison {
            id,
            state: progress,
        })
    }

    /// The comparisons open now, for the app to close one whose window no
    /// longer shows its draft.
    pub fn comparisons(&self) -> impl Iterator<Item = CompareId> + '_ {
        self.comparing.iter().map(|(key, open)| CompareId {
            key: key.clone(),
            owner: open.owner,
            serial: open.serial,
        })
    }

    /// Closes the comparison `id` names, as Back to editing or its window's
    /// leaving does: the draft and the refusal it waits on stay. Says
    /// whether it closed.
    pub fn close_comparison(&mut self, id: &CompareId) -> bool {
        let named = self
            .comparing
            .get(&id.key)
            .is_some_and(|open| open.owner == id.owner && open.serial == id.serial);
        if named {
            self.comparing.remove(&id.key);
        }
        named
    }

    /// The press of Revise draft… that `revision` carries: the draft moves
    /// onto the read its comparison showed, keeps every edit and is checked
    /// again against that read, and the comparison closes back to editing.
    /// Nothing is sent and nothing is planned. It does nothing once the
    /// comparison has closed, the read or the draft has been replaced, or
    /// the draft's approval is out. Says whether the draft moved.
    pub fn revise(
        &mut self,
        state: &mut SettingsState,
        reads: &levels::Reads,
        revision: &Revision,
    ) -> bool {
        let key = &revision.compare.key;
        let shown = self.comparing.get(key).is_some_and(|open| {
            open.owner == revision.compare.owner && open.serial == revision.compare.serial
        });
        if !shown
            || self.locked(key)
            || self.active_key() == Some(key)
            || self.round(key) != revision.round
            || self.fresh(state, reads, key) != Some((revision.read, revision.generation))
            || !state.revise_draft(key, revision.generation)
        {
            return false;
        }
        self.rebase.remove(key);
        self.comparing.remove(key);
        self.notices.remove(key);
        self.set_aside.remove(key);
        self.draft_refreshed(key);
        true
    }
}
