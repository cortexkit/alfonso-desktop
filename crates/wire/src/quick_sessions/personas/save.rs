use subc_client_rs::CallError;

use super::{AppliedChoices, Generation, OwnerKey, Personas, Revision, STARTERS, tick};
use crate::wire::quick_sessions::{
    self as wire, Candidate, Failure, Refusal, RefusalSlot, Request, SlotState,
};

/// The identity of one editor, distinct across windows and reopenings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DraftId(u64);

/// What an editor position holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftChoice<'a> {
    /// The configured slot at this index of the base revision, untouched.
    Configured(usize),
    /// An explicitly chosen candidate or restored starter, by exact selector.
    Chosen(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Configured(usize),
    Chosen(String),
}

/// A window's unsaved edit of one owner's three choices. It is based on one
/// revision and is never moved to a newer one on its own: when the choices
/// change, start a new editor from them.
///
/// An editor is not `Clone`: its open review authorizes one save, and a copy
/// would carry a second use of it.
///
/// ```compile_fail,E0599
/// fn copy(draft: alfonso_wire::panes::quick_sessions::SaveDraft) {
///     let _ = draft.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct SaveDraft {
    id: DraftId,
    owner: OwnerKey,
    base: Revision,
    entries: [Entry; 3],
    review: Option<u64>,
}

impl SaveDraft {
    /// This editor's identity.
    pub fn id(&self) -> DraftId {
        self.id
    }

    /// The owner whose choices this editor replaces.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }

    /// The revision the editor was based on.
    pub fn base(&self) -> Revision {
        self.base
    }

    /// What position 0, 1 or 2 holds.
    pub fn slot(&self, position: usize) -> Option<DraftChoice<'_>> {
        Some(match self.entries.get(position)? {
            Entry::Configured(index) => DraftChoice::Configured(*index),
            Entry::Chosen(selector) => DraftChoice::Chosen(selector),
        })
    }

    /// Put a candidate from the applied choices at a position. Returns false
    /// for a position outside 0 to 2. Any edit withdraws the reviewed press.
    pub fn choose(&mut self, position: usize, candidate: &Candidate) -> bool {
        let Some(entry) = self.entries.get_mut(position) else {
            return false;
        };
        *entry = Entry::Chosen(candidate.persona.clone());
        self.review = None;
        true
    }

    /// Replace all three positions with the starters, in their order.
    pub fn restore_starters(&mut self) {
        self.entries = STARTERS.map(|selector| Entry::Chosen(selector.to_owned()));
        self.review = None;
    }

    /// Exchange two positions. Returns false for a position outside 0 to 2.
    pub fn swap(&mut self, a: usize, b: usize) -> bool {
        if a > 2 || b > 2 {
            return false;
        }
        self.entries.swap(a, b);
        self.review = None;
        true
    }

    /// Close the review without saving. Nothing is sent and the press made
    /// for that review can no longer be used.
    pub fn cancel_review(&mut self) {
        self.review = None;
    }
}

/// One reviewed save, usable for a single press of the editor it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavePress {
    draft: DraftId,
    review: u64,
    owner: OwnerKey,
    generation: Generation,
    base: Revision,
    reviewed: [Candidate; 3],
}

impl SavePress {
    /// The three candidates reviewed, in the order they would be saved.
    pub fn reviewed(&self) -> &[Candidate; 3] {
        &self.reviewed
    }
}

/// Why a save sends nothing. The editor keeps its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveBlock {
    /// The owner's link is lost or was never connected.
    LinkUnusable,
    /// No read has applied, or the choices are Unverified.
    Unverified,
    /// Another save of this owner's choices has not answered yet.
    SaveInFlight,
    /// The choices changed since the editor was based on them.
    RevisionChanged,
    /// The press was already used, was withdrawn by an edit or cancel, or
    /// belongs to another editor or link.
    StalePress,
    /// The position does not hold a usable, eligible current candidate.
    UnusableSlot(u8),
    /// Two positions hold the same selector.
    DuplicateChoice,
}

/// A single-use ticket that matches one save write's result to its press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveTicket {
    draft: DraftId,
    owner: OwnerKey,
    generation: Generation,
    issued: u64,
}

impl SaveTicket {
    /// The editor whose press sent the save.
    pub fn draft(&self) -> DraftId {
        self.draft
    }

    /// The owner whose choices were saved.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }
}

/// What part of the editor a refused save points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalTarget {
    /// The refusal names position 0, 1 or 2.
    Slot(u8),
    /// The refusal names no position and applies to the whole editor.
    WholeDraft,
    /// The refusal named a position that is not 0, 1 or 2, so it applies to
    /// the whole editor and its detail is flagged as malformed.
    MalformedDetail,
}

/// What a current save's result did. None resends anything, and the editor
/// is kept in every case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The computer stored the reviewed triple, every slot ready on the
    /// reviewed version. The choices are verified.
    Verified,
    /// The computer stored the triple, but a slot is not ready or reports
    /// another version. The slots are committed and the choices Unverified.
    ChangedOnSave,
    /// The computer stored the triple as reviewed, but a read applied while
    /// the save was out no longer offers a reviewed candidate as it was
    /// reviewed: it is missing, unusable, ineligible or on another version.
    /// The slots are committed, paired with the latest candidates, and the
    /// choices are Unverified until a fresh read.
    CandidatesChanged,
    /// The receipt named another triple. Nothing is committed and the choices
    /// are Unverified.
    OtherTriple,
    /// The save did not reach the computer. The choices are unchanged and a
    /// freshly reviewed press may send again.
    NotSent,
    /// The computer refused the save. The choices are unchanged.
    Refused {
        /// The refusal's code and details.
        refusal: Refusal,
        /// The part of the editor the refusal names.
        target: RefusalTarget,
    },
    /// The save may have reached the computer. The choices are Unverified.
    Ambiguous,
    /// The save returned an undecodable result. The choices are Unverified.
    Malformed,
}

#[derive(Debug)]
pub(super) struct PendingSave {
    issued: u64,
    generation: Generation,
    reviewed: [Candidate; 3],
}

impl Personas {
    /// Start an editor on the owner's applied choices, with every position
    /// holding its configured slot. Returns `None` before any read applied.
    pub fn edit(&mut self, key: &OwnerKey) -> Option<SaveDraft> {
        let base = self.owners.get(key)?.applied.as_ref()?.revision();
        Some(SaveDraft {
            id: DraftId(self.issue()),
            owner: key.clone(),
            base,
            entries: [0, 1, 2].map(Entry::Configured),
            review: None,
        })
    }

    /// Check the editor and open its review. The returned press saves exactly
    /// the reviewed candidates, once, from this editor, while nothing changes.
    pub fn review(&mut self, draft: &mut SaveDraft) -> Result<SavePress, SaveBlock> {
        draft.review = None;
        let (generation, reviewed) = self.check(draft)?;
        let review = self.issue();
        draft.review = Some(review);
        Ok(SavePress {
            draft: draft.id,
            review,
            owner: draft.owner.clone(),
            generation,
            base: draft.base,
            reviewed,
        })
    }

    /// Send the reviewed save. A press for the editor's open review is used up
    /// whether or not it sends. Any other press is stale and leaves the open
    /// review usable.
    pub fn press(
        &mut self,
        draft: &mut SaveDraft,
        press: &SavePress,
    ) -> Result<(SaveTicket, Request), SaveBlock> {
        if draft.review != Some(press.review) || press.draft != draft.id {
            return Err(SaveBlock::StalePress);
        }
        draft.review = None;
        let (generation, reviewed) = self.check(draft)?;
        if press.owner != draft.owner
            || press.generation != generation
            || press.base != draft.base
            || press.reviewed != reviewed
        {
            return Err(SaveBlock::StalePress);
        }
        let issued = self.issue();
        let owner = self.owners.get_mut(&draft.owner).expect("checked owner");
        let request = wire::set_personas(reviewed.each_ref().map(|c| c.persona.as_str()));
        owner.save = Some(PendingSave {
            issued,
            generation,
            reviewed,
        });
        Ok((
            SaveTicket {
                draft: draft.id,
                owner: draft.owner.clone(),
                generation,
                issued,
            },
            request,
        ))
    }

    /// Whether a save of this owner's choices awaits its result.
    pub fn save_pending(&self, key: &OwnerKey) -> bool {
        self.owners
            .get(key)
            .is_some_and(|owner| owner.save.is_some())
    }

    /// Deliver a save's result. A reply for a withdrawn or older link, or for
    /// a save already answered, returns `None` and changes nothing.
    pub fn save_reply(
        &mut self,
        ticket: &SaveTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<SaveOutcome> {
        let owner = self.owners.get_mut(&ticket.owner)?;
        if owner.current() != Some(ticket.generation)
            || owner.save.as_ref().is_none_or(|save| {
                save.issued != ticket.issued || save.generation != ticket.generation
            })
        {
            return None;
        }
        let pending = owner.save.take().expect("checked save");
        let outcome = match wire::set_personas_outcome(call) {
            Ok(slots) => {
                let submitted = pending.reviewed.each_ref().map(|c| c.persona.as_str());
                if slots.each_ref().map(|slot| slot.persona.as_str()) != submitted {
                    SaveOutcome::OtherTriple
                } else {
                    let as_reviewed =
                        slots
                            .iter()
                            .zip(&pending.reviewed)
                            .all(|(slot, candidate)| {
                                slot.state == SlotState::Ready
                                    && slot.version.as_deref() == Some(candidate.version.as_str())
                            });
                    let applied = owner
                        .applied
                        .as_ref()
                        .expect("a save needs applied choices");
                    // A read may have applied while the save was out. Its
                    // candidates are the latest facts, so the reviewed ones
                    // only count while that read still offers them unchanged.
                    let still_offered = pending
                        .reviewed
                        .iter()
                        .all(|reviewed| applied.offers(reviewed));
                    let outcome = match (as_reviewed, still_offered) {
                        (false, _) => SaveOutcome::ChangedOnSave,
                        (true, false) => SaveOutcome::CandidatesChanged,
                        (true, true) => SaveOutcome::Verified,
                    };
                    let revision = Revision(tick(&mut self.serial));
                    let saved = applied.saved(revision, slots, outcome == SaveOutcome::Verified);
                    owner.apply(saved, &mut self.serial);
                    outcome
                }
            }
            Err(Failure::NotSent) => SaveOutcome::NotSent,
            Err(Failure::Refused(refusal)) => SaveOutcome::Refused {
                target: match refusal.slot {
                    RefusalSlot::Index(index) => RefusalTarget::Slot(index),
                    RefusalSlot::Absent => RefusalTarget::WholeDraft,
                    RefusalSlot::Malformed => RefusalTarget::MalformedDetail,
                },
                refusal,
            },
            Err(Failure::Ambiguous) => SaveOutcome::Ambiguous,
            Err(Failure::Malformed) => SaveOutcome::Malformed,
        };
        if matches!(
            outcome,
            SaveOutcome::OtherTriple
                | SaveOutcome::ChangedOnSave
                | SaveOutcome::CandidatesChanged
                | SaveOutcome::Ambiguous
                | SaveOutcome::Malformed
        ) && let Some(applied) = &mut owner.applied
        {
            applied.unverify();
        }
        if !matches!(outcome, SaveOutcome::NotSent | SaveOutcome::Refused { .. }) {
            // A read issued before this result may predate the save on the
            // computer, so it must not replace what the save established.
            owner.read = None;
        }
        Some(outcome)
    }

    fn check(&self, draft: &SaveDraft) -> Result<(Generation, [Candidate; 3]), SaveBlock> {
        let owner = self
            .owners
            .get(&draft.owner)
            .ok_or(SaveBlock::LinkUnusable)?;
        let generation = owner.current().ok_or(SaveBlock::LinkUnusable)?;
        let applied = owner
            .applied
            .as_ref()
            .filter(|applied| applied.is_verified())
            .ok_or(SaveBlock::Unverified)?;
        if owner.save.is_some() {
            return Err(SaveBlock::SaveInFlight);
        }
        if applied.revision() != draft.base {
            return Err(SaveBlock::RevisionChanged);
        }
        let mut reviewed = Vec::with_capacity(3);
        for (position, entry) in (0u8..).zip(&draft.entries) {
            reviewed.push(resolve(applied, entry).ok_or(SaveBlock::UnusableSlot(position))?);
        }
        let reviewed: [Candidate; 3] = reviewed.try_into().expect("three positions");
        let [a, b, c] = reviewed.each_ref().map(|c| c.persona.as_str());
        if a == b || a == c || b == c {
            return Err(SaveBlock::DuplicateChoice);
        }
        Ok((generation, reviewed))
    }
}

/// The candidate a position would save: an untouched slot only if it is
/// sendable as configured, a chosen selector only if exactly one usable,
/// eligible candidate carries it.
fn resolve(applied: &AppliedChoices, entry: &Entry) -> Option<Candidate> {
    match entry {
        Entry::Configured(index) => applied.slots()[*index]
            .sendable_candidate()
            .map(|paired| paired.candidate.clone()),
        Entry::Chosen(selector) => applied
            .candidates()
            .iter()
            .find(|candidate| candidate.candidate.persona == *selector)
            .filter(|candidate| candidate.is_pickable())
            .map(|candidate| candidate.candidate.clone()),
    }
}
