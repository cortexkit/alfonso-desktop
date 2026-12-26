//! The persona editor's rules that hold without a window: which answers of
//! `persona.list` and `persona.read` an editor takes, and what they let the
//! person change.
//!
//! Two kinds of state are kept apart. One [`WriteOwner`] lives as long as
//! the app runs and is shared by every window and every editor opening; it
//! knows, per computer, how many times a write to that computer's private
//! personas went out or came to an end (its write epoch). An [`Opening`] is
//! one editor opened on one computer over one connection: it holds the text
//! the person types and the answers that editor asked for. Nothing here is
//! saved, so after the app restarts every opening starts with nothing.
//!
//! Every list and read an opening asks for carries a ticket,
//! and only the newest ticket of each kind may install its answer, even when
//! an older one asked the very same thing: an answer that lands late, after
//! a newer one failed, says nothing about the state the newer one found.
//! A list or a read asked before a write went out, or before it ended, also
//! can't back a change after it: the write may have changed what they
//! describe.
//!
//! What a change needs ([`Opening::may_edit`] and the others) is worked out
//! afresh each time from what is held, so whatever is lost (a newer list
//! failing, a reconnection, a write going out) is lost at once for every
//! change that leaned on it. Typed text is never lost or replaced by an
//! answer: a read only confirms or withdraws the evidence the text was
//! drafted against, and the text never moves to another version by itself.
//!
//! A write goes out only through a reservation the opening makes when the
//! person reviews it, released once ([`press`]). The write owner keeps
//! each computer's one write from then on, and every request key it sent.
//! A write whose answer was lost is never sent again: a lookup of its key
//! says what became of it ([`outcomes`]).
//!
//! A change to a persona's options keeps to a few rules of its own
//! ([`options`]); whether a base declares an option is the service's to say.
//!
//! The instruction previews the person asks for, alone or as a pair that
//! compares two, are kept apart from all of that and back no change
//! ([`preview`]).

mod options;
mod outcomes;
mod press;
mod preview;
mod tickets;
mod watch;

#[cfg(test)]
mod options_tests;
#[cfg(test)]
mod outcomes_tests;
#[cfg(test)]
mod press_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod watch_tests;

pub use options::*;
pub use outcomes::*;
pub use press::*;
pub use preview::*;
pub use tickets::*;
pub use watch::*;

use press::{Reserved, Sent};
use preview::PreviewState;
use tickets::{Evidence, ListState, OriginalState, ReadState};

use std::collections::{HashMap, HashSet};

use crate::wire::persona_authoring::{
    Base, ExactVersion, PackageName, SlotReference,
    private::{
        Blocked, EditDraft, InstalledSelection, LoadedBase, PackageKind, PersonaList, RequestKey,
        base_selection,
    },
};

// --- Who and where ------------------------------------------------------------

/// A computer's immutable ID, as the caller knows it. A computer's name can
/// change and two computers can share one; this can't.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ComputerId(String);

impl ComputerId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The caller's token for one editor opening, unique among every opening of
/// the running app. An answer asked for by another opening never lands in
/// this one, even on the same computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OpeningToken(pub u64);

/// What an opening is bound to: itself, the computer whose personas it
/// edits, and the connection to that computer it was asked over. The
/// connection generation is the caller's count of connections to the
/// computer; a reconnection makes a new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub opening: OpeningToken,
    pub computer: ComputerId,
    pub generation: u64,
}

// --- The write owner ------------------------------------------------------------

/// The one keeper of writes for the running app, across windows and editor
/// openings, indexed by computer.
///
/// Its write epoch for a computer advances when a write to that computer
/// goes out and again when the write's outcome is settled. A list or read
/// asked under an earlier epoch then backs no change on any opening of that
/// computer until a list and a read asked under the new epoch land; the
/// openings' typed text and tickets are untouched. Other computers'
/// epochs don't move.
///
/// It also holds each computer's one write that went out and has no
/// settled outcome, and every request key sent since the app started.
#[derive(Clone, Debug, Default)]
pub struct WriteOwner {
    epochs: HashMap<ComputerId, u64>,
    /// The write out or unresolved, per computer: at most one each.
    writes: HashMap<ComputerId, Sent>,
    /// Every request key that went out, on any computer.
    spent: HashSet<RequestKey>,
    /// The last ticket number given out, to writes and to the reads that
    /// check them alike.
    write_tickets: u64,
}

impl WriteOwner {
    pub fn new() -> Self {
        Self::default()
    }

    /// The computer's write epoch: 0 until a write to it went out.
    pub fn epoch(&self, computer: &ComputerId) -> u64 {
        self.epochs.get(computer).copied().unwrap_or(0)
    }

    /// A write to `computer` went out.
    pub fn write_dispatched(&mut self, computer: &ComputerId) {
        self.advance(computer);
    }

    /// The outcome of a write to `computer` was settled, whatever it was.
    pub fn write_settled(&mut self, computer: &ComputerId) {
        self.advance(computer);
    }

    fn advance(&mut self, computer: &ComputerId) {
        *self.epochs.entry(computer.clone()).or_insert(0) += 1;
    }
}

// --- One opening ------------------------------------------------------------------

/// One editor opened on one computer: the text typed in it and the list and
/// read answers it asked for.
///
/// Its draft revision counts every change to what it would save: each
/// edit of the text, and each change of the kept version it edits. It is
/// the editor's own counter, never a version of the service's.
#[derive(Clone, Debug)]
pub struct Opening {
    token: OpeningToken,
    computer: ComputerId,
    generation: u64,
    /// The last ticket number given out, for tickets of every kind, so no
    /// two tickets of the opening ever share a number.
    tickets: u64,
    revision: u64,
    /// The kept version chosen for editing.
    selection: Option<SlotReference>,
    /// The text typed for each kept version, with the version it was drafted
    /// against, by computer and version. Choosing another version keeps the
    /// text typed for this one.
    drafts: HashMap<(ComputerId, SlotReference), Drafted>,
    list: ListState,
    read: ReadState,
    /// The installed Catalog persona a copy starts from, as it was read.
    original: OriginalState,
    installed: Option<BoundSelection>,
    /// The highest installed selection revision the caller gave, so an
    /// earlier one can't come back and pass for current.
    highest_revision: Option<u64>,
    /// The reviewed writes held ready to send, by reservation number.
    reservations: HashMap<u64, Reserved>,
    /// The last reservation number given out.
    reservations_issued: u64,
    /// The instruction previews asked for and shown.
    previews: PreviewState,
}

/// Text typed for one kept version, and the version as the read that
/// loaded it gave it.
#[derive(Clone, Debug)]
struct Drafted {
    against: LoadedBase,
    text: EditDraft,
}

/// The caller's installed selection, with the binding it was given under.
#[derive(Clone, Debug)]
struct BoundSelection {
    computer: ComputerId,
    generation: u64,
    selection: InstalledSelection,
}

/// The installed selection given can't be taken: its revision is one the
/// caller gave before (or an earlier one) with other contents or under an
/// earlier binding. The opening then holds no installed selection, so
/// nothing that needs one goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleSelection;

impl Opening {
    /// A new opening on `computer` over connection `generation`. It holds no
    /// list, read or text, so every ordinary change needs fresh reads.
    pub fn new(token: OpeningToken, computer: ComputerId, generation: u64) -> Self {
        Self {
            token,
            computer,
            generation,
            tickets: 0,
            revision: 0,
            selection: None,
            drafts: HashMap::new(),
            list: ListState::default(),
            read: ReadState::default(),
            original: OriginalState::default(),
            installed: None,
            highest_revision: None,
            reservations: HashMap::new(),
            reservations_issued: 0,
            previews: PreviewState::default(),
        }
    }

    pub fn binding(&self) -> Binding {
        Binding {
            opening: self.token,
            computer: self.computer.clone(),
            generation: self.generation,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The connection to the same computer was made again as `generation`.
    /// Lists, reads and the installed selection held or asked for over the
    /// old connection are dropped; the typed text and the chosen version
    /// stay, so a fresh list and read can confirm them.
    pub fn reconnect(&mut self, generation: u64) {
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        self.drop_answers();
    }

    /// The opening now edits another computer's personas. Besides what a
    /// reconnection drops, the chosen version is dropped and has to be
    /// chosen again: a version of the same digest on the other computer is
    /// a different persona. Text typed on the first computer is kept for it.
    pub fn switch_computer(&mut self, computer: ComputerId, generation: u64) {
        if computer == self.computer {
            self.reconnect(generation);
            return;
        }
        self.computer = computer;
        self.generation = generation;
        self.drop_answers();
        if self.selection.take().is_some() {
            self.revision += 1;
        }
    }

    /// Drops what was asked or given over the connection, and every
    /// reservation made from it.
    fn drop_answers(&mut self) {
        self.list = ListState::default();
        self.read = ReadState::default();
        self.installed = None;
        self.retire_reservations();
        self.previews.advance();
    }

    /// Chooses the kept version to edit, or none. Choosing another version
    /// drops every read of the one before; choosing it again later needs a
    /// new read, even if nothing changed meanwhile.
    pub fn select(&mut self, slot: Option<SlotReference>) {
        if slot == self.selection {
            return;
        }
        self.selection = slot;
        self.read = ReadState::default();
        self.previews.advance();
        self.revision += 1;
        self.retire_reservations();
    }

    pub fn selection(&self) -> Option<&SlotReference> {
        self.selection.as_ref()
    }

    /// The version the chosen version's text was drafted against, once a
    /// read loaded it.
    pub fn loaded(&self) -> Option<&LoadedBase> {
        self.drafted().map(|drafted| &drafted.against)
    }

    /// The text typed for the chosen version, once a read loaded it.
    pub fn text(&self) -> Option<&EditDraft> {
        self.drafted().map(|drafted| &drafted.text)
    }

    /// Changes the chosen version's text. The draft revision moves only when
    /// the text changed. Returns whether it did.
    pub fn edit(&mut self, change: impl FnOnce(&mut EditDraft)) -> bool {
        let Some(slot) = self.selection.clone() else {
            return false;
        };
        let Some(drafted) = self.drafts.get_mut(&(self.computer.clone(), slot)) else {
            return false;
        };
        let mut text = drafted.text.clone();
        change(&mut text);
        if text == drafted.text {
            return false;
        }
        drafted.text = text;
        self.revision += 1;
        self.previews.advance();
        self.retire_reservations();
        true
    }

    fn drafted(&self) -> Option<&Drafted> {
        let slot = self.selection.clone()?;
        self.drafts.get(&(self.computer.clone(), slot))
    }

    /// Takes the caller's installed selection for this opening's computer and
    /// connection. Its revision must be above every revision given before,
    /// or be the one held with the same contents; otherwise it is refused
    /// and the opening holds none. The caller reads Catalog; this never does.
    pub fn set_installed(&mut self, selection: InstalledSelection) -> Result<(), StaleSelection> {
        let same_as_held = self.installed().is_some_and(|held| *held == selection);
        let newer = self
            .highest_revision
            .is_none_or(|highest| selection.revision > highest);
        if !newer && !same_as_held {
            self.clear_installed();
            return Err(StaleSelection);
        }
        self.highest_revision = Some(selection.revision);
        if !same_as_held {
            self.previews.advance();
        }
        self.installed = Some(BoundSelection {
            computer: self.computer.clone(),
            generation: self.generation,
            selection,
        });
        Ok(())
    }

    /// The caller has no installed selection to give any more.
    pub fn clear_installed(&mut self) {
        if self.installed.take().is_some() {
            self.previews.advance();
        }
    }

    /// The installed selection, when it was given for this opening's
    /// computer and connection.
    pub fn installed(&self) -> Option<&InstalledSelection> {
        self.installed
            .as_ref()
            .filter(|bound| bound.computer == self.computer && bound.generation == self.generation)
            .map(|bound| &bound.selection)
    }
}

// --- What a change needs ------------------------------------------------------------

/// Why a change can't be made from what an opening holds. Nothing is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotEligible {
    /// No kept version is chosen.
    NothingSelected,
    /// No list can back the change: none landed for the newest ticket on
    /// this connection, the newest failed or left rows out, or it was asked
    /// before the last write to this computer went out or ended.
    NoList,
    /// The list has no selectable row for exactly this version.
    NotSelectable,
    /// The list or the read says this version is not the latest.
    NotLatest,
    /// No read of this version backs the change: none landed, the newest
    /// failed or disagreed with the version the text was drafted against,
    /// or it was asked before the last write to this computer went out or
    /// ended.
    NotRead,
    /// The list, the read and the text's version disagree on the integer
    /// version, as when an earlier text's digest came back as a newer one.
    OtherVersion,
    /// The installed selection can't back the change.
    Blocked(Blocked),
    /// The change to the persona's options breaks a rule or lacks the
    /// previews that would back it.
    Options(OptionsBlocked),
}

/// What a new persona made from a flat draft rests on: the installed
/// selection revision a Catalog base used, if any. No list is needed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateEligibility {
    binding: Binding,
    selection_revision: Option<u64>,
}

impl CreateEligibility {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn selection_revision(&self) -> Option<u64> {
        self.selection_revision
    }
}

/// What an edit of the chosen version rests on: the version and the newest
/// one the save replaces, the draft
/// revision, and the list and read tickets that showed it latest under the
/// current write epoch. Worked out again later, it differs as soon as any
/// of these does, so a change made from the first can be told stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditEligibility {
    binding: Binding,
    revision: u64,
    slot: SlotReference,
    version: u64,
    replaces: u64,
    list: u64,
    read: u64,
    epoch: u64,
}

impl EditEligibility {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn slot(&self) -> &SlotReference {
        &self.slot
    }

    /// The service's integer version of the version edited.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The integer version of the persona's latest version, which the save
    /// replaces: the version edited, or one the service made after it by
    /// itself. Whoever uses the persona uses that one.
    pub fn replaces(&self) -> u64 {
        self.replaces
    }

    /// The ticket numbers of the list and the read it rests on.
    pub fn tickets(&self) -> (u64, u64) {
        (self.list, self.read)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// What a fork of a kept private version rests on: the list ticket that
/// showed the version selectable under the current write epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateForkEligibility {
    binding: Binding,
    slot: SlotReference,
    list: u64,
    epoch: u64,
}

impl PrivateForkEligibility {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn slot(&self) -> &SlotReference {
        &self.slot
    }

    pub fn list(&self) -> u64 {
        self.list
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// What a fork of an installed Catalog persona rests on: the installed
/// selection revision that listed it at exactly the version chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogForkEligibility {
    binding: Binding,
    selection_revision: u64,
}

impl CatalogForkEligibility {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn selection_revision(&self) -> u64 {
        self.selection_revision
    }
}

impl Opening {
    /// A new persona from a flat draft needs no list. A Catalog base must be
    /// installed at exactly one exact version in the installed selection
    /// for this computer and connection; no base and the built-in one need
    /// nothing.
    pub fn may_create(&self, base: Option<&Base>) -> Result<CreateEligibility, NotEligible> {
        let selection_revision =
            base_selection(base, self.installed()).map_err(NotEligible::Blocked)?;
        Ok(CreateEligibility {
            binding: self.binding(),
            selection_revision,
        })
    }

    /// An edit of the chosen version needs a current complete list whose
    /// row for exactly that version is selectable and latest, and a current
    /// read of it, at the same integer version the text was drafted
    /// against, that says it is the latest.
    ///
    /// A version that is no longer the latest may still be edited while only
    /// versions the service made by itself, for updates of the base, follow
    /// it: the service takes that save as an edit of the newest of them. A
    /// version somebody else saved in between ends that.
    pub fn may_edit(&self, owner: &WriteOwner) -> Result<EditEligibility, NotEligible> {
        let slot = self
            .selection
            .as_ref()
            .ok_or(NotEligible::NothingSelected)?;
        let (list, list_ticket) = self.list_authority(owner).ok_or(NotEligible::NoList)?;
        let row = list.selectable(slot).ok_or(NotEligible::NotSelectable)?;
        let latest = if row.is_latest() {
            row
        } else {
            list.renewed_since(row).ok_or(NotEligible::NotLatest)?
        };
        let followed = latest.slot() != slot;
        let drafted = self.drafted().ok_or(NotEligible::NotRead)?;
        let evidence = self
            .read_authority(owner, followed)
            .ok_or(NotEligible::NotRead)?;
        if evidence.version != row.version() || drafted.against.version() != row.version() {
            return Err(NotEligible::OtherVersion);
        }
        if !evidence.latest && !followed {
            return Err(NotEligible::NotLatest);
        }
        Ok(EditEligibility {
            binding: self.binding(),
            revision: self.revision,
            slot: slot.clone(),
            version: row.version(),
            replaces: latest.version(),
            list: list_ticket,
            read: evidence.number,
            epoch: owner.epoch(&self.computer),
        })
    }

    /// A fork of the kept private version `slot` needs a current complete
    /// list whose row for exactly that version is selectable; it need not
    /// be the latest.
    pub fn may_fork_private(
        &self,
        owner: &WriteOwner,
        slot: &SlotReference,
    ) -> Result<PrivateForkEligibility, NotEligible> {
        let (list, list_ticket) = self.list_authority(owner).ok_or(NotEligible::NoList)?;
        list.selectable(slot).ok_or(NotEligible::NotSelectable)?;
        Ok(PrivateForkEligibility {
            binding: self.binding(),
            slot: slot.clone(),
            list: list_ticket,
            epoch: owner.epoch(&self.computer),
        })
    }

    /// A fork of the Catalog persona `name` needs the installed selection
    /// for this computer and connection to list exactly one installed
    /// persona of that name, at exactly `version`. No other version is
    /// forked in its place; the service checks the installation again.
    pub fn may_fork_catalog(
        &self,
        name: &PackageName,
        version: &ExactVersion,
    ) -> Result<CatalogForkEligibility, NotEligible> {
        let selection = self
            .installed()
            .ok_or_else(|| NotEligible::Blocked(Blocked::NoSelection { name: name.clone() }))?;
        let installed = selection
            .pin(name, PackageKind::Persona)
            .map_err(NotEligible::Blocked)?;
        if installed != *version {
            return Err(NotEligible::Blocked(Blocked::OtherVersion {
                name: name.clone(),
            }));
        }
        Ok(CatalogForkEligibility {
            binding: self.binding(),
            selection_revision: selection.revision,
        })
    }

    /// The list that may back a change, with its ticket number: the one the
    /// newest list ticket installed on this connection, complete, and asked
    /// under the computer's current write epoch.
    fn list_authority(&self, owner: &WriteOwner) -> Option<(&PersonaList, u64)> {
        let shown = self.list.shown.as_ref()?;
        let current = shown.list.is_complete() && shown.epoch == owner.epoch(&self.computer);
        current.then_some((&shown.list, shown.number))
    }

    /// The read evidence that may back an edit of the chosen version: one
    /// the newest read ticket for it installed, not withdrawn since, asked
    /// under the computer's current write epoch. When the list says newer
    /// versions `followed` it, a read that agrees with the text but says the
    /// version isn't the latest counts too.
    fn read_authority(&self, owner: &WriteOwner, followed: bool) -> Option<&Evidence> {
        let older = self.read.older.as_ref().filter(|_| followed);
        self.read
            .evidence
            .as_ref()
            .or(older)
            .filter(|evidence| evidence.epoch == owner.epoch(&self.computer))
    }
}
