//! The three persona choices each computer keeps for its quick-session picker,
//! and the editor that replaces them. The caller requests every read and save
//! and delivers its result; nothing here reads or writes on its own.

use std::collections::BTreeMap;

use subc_client_rs::CallError;

use super::{Generation, OwnerKey};
use crate::wire::quick_sessions::{self as wire, Failure, Request};

mod choices;
mod save;

pub use choices::{AppliedChoices, ChoiceCandidate, ChoiceSlot, ItemProblem};
pub use save::{
    DraftChoice, DraftId, RefusalTarget, SaveBlock, SaveDraft, SaveOutcome, SavePress, SaveTicket,
};

use choices::Tokens;
use save::PendingSave;

/// The three starter selectors, in picker order. Restoring the starters puts
/// exactly these in an editor; they still pass every save check like any pick.
pub const STARTERS: [&str; 3] = [
    "@cortexkit/persona-session-chat",
    "@cortexkit/persona-session-code",
    "@cortexkit/persona-session-code-web",
];

/// The version of one owner's applied choices. An editor saves only onto the
/// revision it was based on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(u64);

/// Per owner and selector, a token that advances when an applied read or save
/// adds or removes the selector from the slots, or changes its slot state,
/// eligibility, version, or whether its slot or paired candidate is usable.
/// Reordering slots or changing a title or description leaves it unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChangeToken(u64);

/// A persona that a first message may use right now, with the values a press
/// binds to. Check it again with [`Personas::check_pick`] before sending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonaPick {
    selector: String,
    token: ChangeToken,
    version: String,
}

impl PersonaPick {
    /// The exact selector to send.
    pub fn selector(&self) -> &str {
        &self.selector
    }

    /// The selector's change token when the pick was made.
    pub fn token(&self) -> ChangeToken {
        self.token
    }

    /// The candidate version the pick was made against.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// Why a persona cannot be used for a first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickBlock {
    /// No read has applied, or the choices are Unverified.
    Unverified,
    /// The selector is not one of the owner's three current choices.
    NotChosen,
    /// The slot's identity or version is unusable.
    SlotUnusable,
    /// The slot is not installed or cannot run in a quick session.
    SlotNotReady,
    /// No candidate carries the slot's exact selector.
    NoCandidate,
    /// The paired candidate's identity or version is unusable.
    CandidateUnusable,
    /// The service reported the paired candidate as ineligible.
    Ineligible,
    /// The slot and its paired candidate report different versions.
    VersionDiffers,
    /// The selector's change token or version moved since the pick was made.
    Changed,
}

/// A single-use ticket that matches one persona read's result to its request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadTicket {
    owner: OwnerKey,
    generation: Generation,
    issued: u64,
}

impl ReadTicket {
    /// The owner whose choices were read.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }
}

/// What a current persona read did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadOutcome {
    /// The read replaced the applied choices and verified them.
    Applied,
    /// The read changed nothing: the revision, the change tokens and the
    /// verification all stay as they were.
    Failed(Failure),
}

/// Applied persona choices per owner, and the reads and saves that change them.
#[derive(Debug, Default)]
pub struct Personas {
    owners: BTreeMap<OwnerKey, Owner>,
    serial: u64,
}

#[derive(Debug, Default)]
struct Owner {
    link: Option<Link>,
    applied: Option<AppliedChoices>,
    tokens: Tokens,
    read: Option<u64>,
    save: Option<PendingSave>,
}

#[derive(Debug)]
struct Link {
    generation: Generation,
    usable: bool,
}

impl Owner {
    fn current(&self) -> Option<Generation> {
        self.link
            .as_ref()
            .filter(|link| link.usable)
            .map(|link| link.generation)
    }

    /// Withdraw every call of the previous link. Its late replies then find
    /// no matching read or save and apply nothing.
    fn withdraw(&mut self) {
        if let Some(applied) = &mut self.applied {
            applied.unverify();
        }
        self.read = None;
        self.save = None;
    }

    fn apply(&mut self, applied: AppliedChoices, serial: &mut u64) {
        self.tokens.update(&applied, || tick(serial));
        self.applied = Some(applied);
    }
}

impl Personas {
    /// Create an empty store with no links and no choices.
    pub fn new() -> Self {
        Self::default()
    }

    /// Make a new link usable. A different generation withdraws the previous
    /// link's reads and saves and leaves the choices Unverified until a read
    /// on the new link applies. The same generation never restores a lost link.
    pub fn connect(&mut self, key: &OwnerKey, generation: Generation) {
        let owner = self.owners.entry(key.clone()).or_default();
        if owner
            .link
            .as_ref()
            .is_some_and(|link| link.generation == generation)
        {
            return;
        }
        owner.withdraw();
        owner.link = Some(Link {
            generation,
            usable: true,
        });
    }

    /// Withdraw this generation at once: the choices become Unverified and
    /// pending reads and saves can no longer apply. A loss reported for any
    /// other generation has no effect.
    pub fn link_lost(&mut self, key: &OwnerKey, generation: Generation) {
        if let Some(owner) = self.owners.get_mut(key)
            && let Some(link) = &mut owner.link
            && link.generation == generation
        {
            link.usable = false;
            owner.withdraw();
        }
    }

    /// Start a read at the caller's request. Returns `None` while the link is
    /// unusable. A newer read supersedes every earlier one.
    pub fn request_read(&mut self, key: &OwnerKey) -> Option<(ReadTicket, Request)> {
        let owner = self.owners.get_mut(key)?;
        let generation = owner.current()?;
        let issued = tick(&mut self.serial);
        owner.read = Some(issued);
        Some((
            ReadTicket {
                owner: key.clone(),
                generation,
                issued,
            },
            wire::personas(),
        ))
    }

    /// Whether a read issued by the caller can still apply.
    pub fn read_pending(&self, key: &OwnerKey) -> bool {
        self.owners
            .get(key)
            .is_some_and(|owner| owner.read.is_some())
    }

    /// Deliver a read's result. Only the latest read issued on the current
    /// link, and not overtaken by a save's result, applies; any other reply
    /// returns `None` and changes nothing.
    pub fn read_reply(
        &mut self,
        ticket: &ReadTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<ReadOutcome> {
        let owner = self.owners.get_mut(&ticket.owner)?;
        if owner.current() != Some(ticket.generation) || owner.read != Some(ticket.issued) {
            return None;
        }
        owner.read = None;
        Some(match wire::personas_outcome(call) {
            Ok(read) => {
                let revision = Revision(tick(&mut self.serial));
                owner.apply(AppliedChoices::read(revision, read), &mut self.serial);
                ReadOutcome::Applied
            }
            Err(failure) => ReadOutcome::Failed(failure),
        })
    }

    /// The owner's applied choices, including Unverified ones. `None` until
    /// a read has applied.
    pub fn choices(&self, key: &OwnerKey) -> Option<&AppliedChoices> {
        self.owners.get(key)?.applied.as_ref()
    }

    /// The current change token of a selector on this owner, if it was ever
    /// among the applied slots.
    pub fn token(&self, key: &OwnerKey, selector: &str) -> Option<ChangeToken> {
        self.owners.get(key)?.tokens.get(selector)
    }

    /// Resolve a first message's persona against the owner's current three
    /// choices. Only the exact selector of a verified, ready slot whose paired
    /// candidate is usable, eligible and on the same version is sendable.
    pub fn pick(&self, key: &OwnerKey, selector: &str) -> Result<PersonaPick, PickBlock> {
        let owner = self.owners.get(key).ok_or(PickBlock::Unverified)?;
        let applied = owner
            .applied
            .as_ref()
            .filter(|applied| applied.is_verified())
            .ok_or(PickBlock::Unverified)?;
        let slot = applied
            .slots()
            .iter()
            .find(|slot| slot.slot.persona == selector)
            .ok_or(PickBlock::NotChosen)?;
        let candidate = slot.sendable_candidate().ok_or_else(|| why_not(slot))?;
        Ok(PersonaPick {
            selector: selector.to_owned(),
            token: owner
                .tokens
                .get(selector)
                .expect("every applied slot has a token"),
            version: candidate.candidate.version.clone(),
        })
    }

    /// Check that an earlier pick is still sendable with the same change
    /// token and version.
    pub fn check_pick(&self, key: &OwnerKey, pick: &PersonaPick) -> Result<(), PickBlock> {
        let current = self.pick(key, &pick.selector)?;
        if current.token != pick.token || current.version != pick.version {
            return Err(PickBlock::Changed);
        }
        Ok(())
    }

    fn issue(&mut self) -> u64 {
        tick(&mut self.serial)
    }
}

fn why_not(slot: &ChoiceSlot) -> PickBlock {
    use crate::wire::quick_sessions::SlotState;
    if slot.problem.is_some() {
        return PickBlock::SlotUnusable;
    }
    if slot.slot.state != SlotState::Ready {
        return PickBlock::SlotNotReady;
    }
    let Some(paired) = &slot.paired else {
        return PickBlock::NoCandidate;
    };
    if paired.problem.is_some() {
        PickBlock::CandidateUnusable
    } else if !paired.candidate.eligible {
        PickBlock::Ineligible
    } else {
        PickBlock::VersionDiffers
    }
}

fn tick(serial: &mut u64) -> u64 {
    *serial = serial
        .checked_add(1)
        .expect("persona choice identity space exhausted");
    *serial
}

#[cfg(test)]
mod tests;
