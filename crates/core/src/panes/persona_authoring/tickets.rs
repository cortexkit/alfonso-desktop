//! The tickets an opening gives out with each `persona.list` and
//! `persona.read` it asks for, and what an answer may install when it lands.
//!
//! A ticket names the opening, computer and connection it was asked over,
//! its number (never reused within the opening) and the computer's write
//! epoch when it was asked; a read's ticket also names the version read and
//! the draft revision. Only the newest ticket of each kind installs: the
//! newest list ticket, and the newest read ticket of the version chosen.
//! Any other answer is stale and changes nothing, so a late answer can
//! neither bring back what a newer failure withdrew nor withdraw what a
//! newer answer installed.
//!
//! An installed answer keeps backing changes while a newer ticket of its
//! kind is out; the newer one replaces it when it lands, or withdraws it
//! when it fails.

use super::{ComputerId, Drafted, Opening, OpeningToken};
use crate::wire::persona_authoring::{
    Digest, ExactVersion, Failure, PackageName, SlotReference,
    private::{Content, EditDraft, KeptVersion, PersonaList},
};

/// The ticket of one `persona.list` asked for. Its answer is given back
/// with it to [`Opening::list_landed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListTicket {
    opening: OpeningToken,
    computer: ComputerId,
    generation: u64,
    number: u64,
    epoch: u64,
}

/// The ticket of one `persona.read` asked for. Its answer is given back
/// with it to [`Opening::read_landed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadTicket {
    opening: OpeningToken,
    computer: ComputerId,
    generation: u64,
    number: u64,
    epoch: u64,
    revision: u64,
    slot: SlotReference,
}

impl ReadTicket {
    /// The version to read: the request is `read_params(ticket.digest())`.
    pub fn digest(&self) -> &Digest {
        &self.slot.digest
    }

    pub fn slot(&self) -> &SlotReference {
        &self.slot
    }
}

/// What an answer did when it landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    /// The answer was taken: a list is shown, or a read loaded the chosen
    /// version for editing or confirmed the version its text was drafted
    /// against.
    Installed,
    /// The answer of the newest ticket failed or contradicted what was held,
    /// so what it would back is withdrawn: no list, or no read evidence for
    /// the chosen version. Typed text is untouched.
    Withdrew,
    /// The answer of the newest read ticket agrees with the version the text
    /// was drafted against, but the text changed after the read was asked,
    /// so it confirms nothing and withdraws nothing.
    Unchanged,
    /// Not the newest ticket of its kind on this opening's computer and
    /// connection: the answer is dropped unseen.
    Stale,
}

/// The lists asked for and the one shown.
#[derive(Clone, Debug, Default)]
pub(super) struct ListState {
    /// The newest list ticket's number.
    pub(super) newest: Option<u64>,
    pub(super) shown: Option<ShownList>,
    /// Whether the newest ticket to land failed.
    failed: bool,
}

/// A list installed by the newest list ticket when it landed.
#[derive(Clone, Debug)]
pub(super) struct ShownList {
    pub(super) list: PersonaList,
    pub(super) number: u64,
    pub(super) epoch: u64,
}

/// One read of the installed Catalog persona a copy starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalTicket {
    opening: OpeningToken,
    computer: ComputerId,
    generation: u64,
    number: u64,
    name: PackageName,
    version: ExactVersion,
}

impl OriginalTicket {
    pub fn name(&self) -> &PackageName {
        &self.name
    }

    pub fn version(&self) -> &ExactVersion {
        &self.version
    }
}

/// Where the read of a copy's Catalog source stands. One version of a
/// package never changes, so what was read stays when the connection does.
#[derive(Clone, Debug, Default)]
pub(super) struct OriginalState {
    /// The newest ticket's number, while its answer is out.
    out: Option<u64>,
    held: Option<(PackageName, ExactVersion, Content)>,
    failed: bool,
}

/// The reads asked for of the chosen version, and what they confirmed.
#[derive(Clone, Debug, Default)]
pub(super) struct ReadState {
    /// The newest read ticket's number.
    newest: Option<u64>,
    pub(super) evidence: Option<Evidence>,
    /// What the newest read said when it agreed with the text's version but
    /// no longer called it the latest. It backs an edit only while the list
    /// says that the service made every newer version by itself.
    pub(super) older: Option<Evidence>,
}

/// What the newest read of the chosen version to install said.
#[derive(Clone, Debug)]
pub(super) struct Evidence {
    pub(super) number: u64,
    pub(super) epoch: u64,
    pub(super) version: u64,
    pub(super) latest: bool,
}

impl Opening {
    /// Asks for the list of kept versions. Every call gives a new ticket,
    /// even when nothing changed since the last.
    pub fn issue_list(&mut self, owner: &super::WriteOwner) -> ListTicket {
        let number = self.next_ticket();
        self.list.newest = Some(number);
        ListTicket {
            opening: self.token,
            computer: self.computer.clone(),
            generation: self.generation,
            number,
            epoch: owner.epoch(&self.computer),
        }
    }

    /// Gives `ticket`'s list answer. The newest ticket's list is shown,
    /// complete or not, though only a complete one asked under the current
    /// write epoch backs a change. A failure shows no list, never an empty
    /// one.
    pub fn list_landed(
        &mut self,
        ticket: &ListTicket,
        reply: Result<PersonaList, Failure>,
    ) -> Landed {
        let current = self.is_bound(&ticket.opening, &ticket.computer, ticket.generation)
            && self.list.newest == Some(ticket.number);
        if !current {
            return Landed::Stale;
        }
        match reply {
            Ok(list) => {
                self.list.shown = Some(ShownList {
                    list,
                    number: ticket.number,
                    epoch: ticket.epoch,
                });
                self.list.failed = false;
                Landed::Installed
            }
            Err(_) => {
                self.list.shown = None;
                self.list.failed = true;
                Landed::Withdrew
            }
        }
    }

    /// The list shown: the newest list ticket's, once one landed.
    pub fn list(&self) -> Option<&PersonaList> {
        self.list.shown.as_ref().map(|shown| &shown.list)
    }

    /// Gives the list a `persona.list_watch` frame or a hint read of its own
    /// just brought. An equal list on the current write epoch changes nothing
    /// and keeps every ticket, so a review already open on it still holds.
    /// A changed list (or a list from an earlier write epoch) takes a new list
    /// ticket and is shown as the opening's list. It never touches the text
    /// typed, the chosen version, the read that loaded that text or the draft
    /// revision: a press still writes only the version and text it showed.
    /// A review already open on an older list is no longer valid: when its
    /// reservation is checked again, the list ticket and versions it was made
    /// from differ from what the opening holds now, so its press sends nothing.
    pub fn list_from_watch(&mut self, owner: &super::WriteOwner, list: PersonaList) -> bool {
        let epoch = owner.epoch(&self.computer);
        if self
            .list
            .shown
            .as_ref()
            .is_some_and(|shown| shown.list == list && shown.epoch == epoch)
        {
            return false;
        }
        let ticket = self.issue_list(owner);
        self.list_landed(&ticket, Ok(list));
        true
    }

    /// Whether the newest list ticket to land failed.
    pub fn list_failed(&self) -> bool {
        self.list.failed
    }

    /// Asks for a read of the chosen version, or nothing when none is
    /// chosen. Every call gives a new ticket, even when nothing changed
    /// since the last. A read needs no list: any kept version may be read.
    pub fn issue_read(&mut self, owner: &super::WriteOwner) -> Option<ReadTicket> {
        let slot = self.selection.clone()?;
        let number = self.next_ticket();
        self.read.newest = Some(number);
        Some(ReadTicket {
            opening: self.token,
            computer: self.computer.clone(),
            generation: self.generation,
            number,
            epoch: owner.epoch(&self.computer),
            revision: self.revision,
            slot,
        })
    }

    /// Gives `ticket`'s read answer.
    ///
    /// Only the newest read ticket of the version still chosen is heard.
    /// Its failure, or an answer of another version, a non-latest one or
    /// another persona than the text was drafted against, withdraws the read
    /// evidence even when the text changed since the read was asked. A
    /// non-latest answer that otherwise agrees is kept apart, for a version
    /// that only the service's own versions followed. An
    /// agreeing answer confirms the evidence only when the draft revision is
    /// still the one the read was asked at. A first read loads the version
    /// for editing on the same condition. Typed text is never replaced, and
    /// never moved onto another version.
    pub fn read_landed(
        &mut self,
        ticket: &ReadTicket,
        reply: Result<KeptVersion, Failure>,
    ) -> Landed {
        let current = self.is_bound(&ticket.opening, &ticket.computer, ticket.generation)
            && self.read.newest == Some(ticket.number)
            && self.selection.as_ref() == Some(&ticket.slot);
        if !current {
            return Landed::Stale;
        }
        self.read.older = None;
        let Ok(kept) = reply else {
            self.read.evidence = None;
            return Landed::Withdrew;
        };
        let evidence = Evidence {
            number: ticket.number,
            epoch: ticket.epoch,
            version: kept.base().version(),
            latest: kept.is_latest(),
        };
        let key = (self.computer.clone(), ticket.slot.clone());
        match self.drafts.get(&key) {
            Some(drafted) => {
                let base = kept.base();
                let agrees = base.slot() == drafted.against.slot()
                    && base.version() == drafted.against.version();
                if !agrees || !kept.is_latest() {
                    self.read.evidence = None;
                    self.read.older =
                        (agrees && self.revision == ticket.revision).then_some(evidence);
                    return Landed::Withdrew;
                }
                if self.revision != ticket.revision {
                    return Landed::Unchanged;
                }
                self.read.evidence = Some(evidence);
                Landed::Installed
            }
            None => {
                if kept.base().slot() != ticket.slot {
                    self.read.evidence = None;
                    return Landed::Withdrew;
                }
                if self.revision != ticket.revision {
                    return Landed::Unchanged;
                }
                let against = kept.into_base();
                let text = EditDraft::of(&against);
                self.drafts.insert(key, Drafted { against, text });
                self.read.evidence = Some(evidence);
                Landed::Installed
            }
        }
    }

    /// Asks for what the Catalog persona `name` at `version` is made of, or
    /// nothing when that is held already.
    pub fn issue_original(
        &mut self,
        name: &PackageName,
        version: &ExactVersion,
    ) -> Option<OriginalTicket> {
        if self.original(name, version).is_some() {
            return None;
        }
        let number = self.next_ticket();
        self.original = OriginalState {
            out: Some(number),
            ..OriginalState::default()
        };
        Some(OriginalTicket {
            opening: self.token,
            computer: self.computer.clone(),
            generation: self.generation,
            number,
            name: name.clone(),
            version: version.clone(),
        })
    }

    /// Gives `ticket`'s answer. Only the newest ticket on this connection is
    /// heard.
    pub fn original_landed(
        &mut self,
        ticket: &OriginalTicket,
        reply: Result<Content, Failure>,
    ) -> Landed {
        let current = self.is_bound(&ticket.opening, &ticket.computer, ticket.generation)
            && self.original.out == Some(ticket.number);
        if !current {
            return Landed::Stale;
        }
        self.original.out = None;
        match reply {
            Ok(content) => {
                self.original.held = Some((ticket.name.clone(), ticket.version.clone(), content));
                self.original.failed = false;
                Landed::Installed
            }
            Err(_) => {
                self.original.failed = true;
                Landed::Withdrew
            }
        }
    }

    /// What the Catalog persona `name` at `version` is made of, once read.
    pub fn original(&self, name: &PackageName, version: &ExactVersion) -> Option<&Content> {
        self.original
            .held
            .as_ref()
            .filter(|(held, at, _)| held == name && at == version)
            .map(|(_, _, content)| content)
    }

    /// Whether the newest read of a Catalog persona to answer failed.
    pub fn original_failed(&self) -> bool {
        self.original.failed
    }

    fn next_ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    fn is_bound(&self, opening: &OpeningToken, computer: &ComputerId, generation: u64) -> bool {
        *opening == self.token && *computer == self.computer && generation == self.generation
    }
}
