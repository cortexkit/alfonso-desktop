//! Presses: the one-use reservations an opening makes for a write the
//! person reviewed, and the write owner's record of each write sent.
//!
//! A [`Reservation`] is not leave to bypass the input gate; it only holds
//! the exact write the person saw, ready to go out once. Making one sends
//! nothing and spends no request key. It records the write it was made for
//! and everything that write rests on: the opening, the computer and the
//! connection, the draft revision, the list and read tickets an edit or a
//! private fork leans on, the version edited, the installed selection
//! revision the write used, the key, and the computer's write epoch.
//!
//! Releasing it reviews the write again from what the opening holds at that
//! moment. Only when every one of those is unchanged, the computer has no
//! other write out or unresolved, and the key was never sent before, does
//! the write go out, and then exactly once: the reservation is spent
//! whatever happens, every other reservation of the opening is dropped, and
//! the write epoch's advance retires every reservation any other opening of
//! that computer holds. Anything that changed (typing, choosing another
//! version and back, a reconnection, a list or read withdrawn or replaced,
//! another installed selection) leaves the reservation unable to send, and
//! a new review is needed.
//!
//! The write owner keeps each computer's one write from the moment it goes
//! out. One send through the connection is one dispatch here, even when the
//! connection itself sends again because the store was busy; a final
//! `store_busy` refusal is an answered refusal like any other.

use subc_client_rs::CallError;

use super::{
    Binding, CatalogForkEligibility, ComputerId, CreateEligibility, EditEligibility, NotEligible,
    Opening, OpeningToken, PrivateForkEligibility, WriteOwner, options::may_declare_options,
    outcomes::Lookup,
};
use crate::wire::persona_authoring::{
    ExactVersion, Failure, PackageName, Refusal, SlotReference, Slug,
    private::{
        Blocked, Confirmed, Create, Delete, Edit, EditDraft, FlatDraft, Fork, RequestKey, Write,
        write_reply,
    },
};

/// The handle of one reviewed write an opening holds ready to send. It can
/// only be made by the opening and only that opening can release it, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    opening: OpeningToken,
    number: u64,
}

/// Why no reservation was made, or why releasing one sent nothing. Nothing
/// went out and no request key was spent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotReserved {
    /// The opening's state can't back the write.
    NotEligible(NotEligible),
    /// The computer already has a write out, or one whose outcome is
    /// unknown. At most one is kept per computer.
    Busy,
    /// The request key went out with an earlier write. A key is never sent
    /// with another write, even after that one was refused or never sent.
    KeySpent,
    /// No reservation of this opening by that handle is held: it was spent,
    /// cancelled, dropped, or belongs to another opening.
    Retired,
    /// Something the reviewed write rested on changed after the review, so
    /// it can't be sent as reviewed.
    Changed,
}

impl From<NotEligible> for NotReserved {
    fn from(reason: NotEligible) -> Self {
        Self::NotEligible(reason)
    }
}

impl From<Blocked> for NotReserved {
    fn from(reason: Blocked) -> Self {
        Self::NotEligible(NotEligible::Blocked(reason))
    }
}

/// What the person reviewed, kept to review it again at release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Reviewed {
    Create(FlatDraft),
    /// The chosen version's typed text, as the opening holds it.
    Edit,
    PrivateFork {
        slug: Slug,
        source: SlotReference,
        title: Option<String>,
        /// What the copy has, when its source was read and may be changed.
        draft: Option<Box<EditDraft>>,
    },
    CatalogFork {
        slug: Slug,
        name: PackageName,
        version: ExactVersion,
        title: Option<String>,
        draft: Option<Box<EditDraft>>,
    },
    /// The deletion of exactly this kept version.
    Delete {
        slot: SlotReference,
    },
}

/// What a reviewed write rested on when it was reviewed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Basis {
    Create(CreateEligibility),
    Edit(EditEligibility),
    PrivateFork(PrivateForkEligibility),
    CatalogFork(CatalogForkEligibility),
    Delete(DeleteEligibility),
}

/// What the deletion of one kept private version rests on: the list ticket
/// whose complete list showed exactly that version (its name and digest)
/// under the computer's current write epoch. Worked out again at release,
/// it differs as soon as a newer list replaces that one or a write moves
/// the epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteEligibility {
    binding: Binding,
    slot: SlotReference,
    list: u64,
    epoch: u64,
}

impl DeleteEligibility {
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

/// One reservation an opening holds.
#[derive(Clone, Debug)]
pub(super) struct Reserved {
    reviewed: Reviewed,
    basis: Basis,
    write: Write,
    revision: u64,
    epoch: u64,
}

/// A write released to go out once: send `write()` as it is, then give its
/// answer to [`WriteOwner::write_answered`] with `ticket()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatch {
    ticket: WriteTicket,
    write: Write,
}

impl Dispatch {
    pub fn ticket(&self) -> &WriteTicket {
        &self.ticket
    }

    pub fn write(&self) -> &Write {
        &self.write
    }
}

/// The write owner's ticket for one write sent to one computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteTicket {
    pub(super) computer: ComputerId,
    pub(super) number: u64,
}

impl WriteTicket {
    pub fn computer(&self) -> &ComputerId {
        &self.computer
    }
}

/// A computer's write that went out and has no settled outcome yet.
#[derive(Clone, Debug)]
pub(super) struct Sent {
    pub(super) number: u64,
    pub(super) write: Write,
    /// The connection it went out over, as the opening that sent it counts
    /// them.
    pub(super) generation: u64,
    /// The answer that came proved neither that the write was made nor that
    /// it wasn't. Its ticket is spent; the write keeps the computer busy
    /// and is never sent again by itself.
    pub(super) unresolved: bool,
    /// The newest read that checks what became of the write, once it was
    /// unresolved.
    pub(super) check: Option<Lookup>,
}

/// What the answer to a dispatched write did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    /// The service confirmed the write. The computer is free again.
    Confirmed(Confirmed),
    /// The service refused the write, a final `store_busy` included. The
    /// computer is free again; the key stays spent.
    Refused(Refusal),
    /// The write proved never to have left. The computer is free again;
    /// the key stays spent.
    NotSent,
    /// The write may have been made or not: it may have left before the
    /// connection failed, or an answer came that doesn't confirm it. The
    /// computer stays busy with it.
    Unresolved,
    /// Not the answer of the computer's current write: it changes nothing.
    Stale,
}

impl Opening {
    /// Reserves a new persona made from `draft`, sent with `key`.
    pub fn reserve_create(
        &mut self,
        owner: &WriteOwner,
        draft: FlatDraft,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        self.reserve(owner, Reviewed::Create(draft), key)
    }

    /// Reserves the edit of the chosen version to its typed text, sent with
    /// `key`.
    pub fn reserve_edit(
        &mut self,
        owner: &WriteOwner,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        self.reserve(owner, Reviewed::Edit, key)
    }

    /// Reserves a fork of the kept private version `source` as the new
    /// persona `slug`, with the reviewed `title` or none, sent with `key`.
    /// `draft` is what the copy has, once the source was read; without it
    /// the copy is the source as it is.
    pub fn reserve_private_fork(
        &mut self,
        owner: &WriteOwner,
        slug: Slug,
        source: SlotReference,
        title: Option<String>,
        draft: Option<EditDraft>,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        let reviewed = Reviewed::PrivateFork {
            slug,
            source,
            title,
            draft: draft.map(Box::new),
        };
        self.reserve(owner, reviewed, key)
    }

    /// Reserves a fork of the installed Catalog persona `name` at exactly
    /// `version` as the new persona `slug`, with the reviewed `title` or
    /// none, sent with `key`. `draft` is what the copy has, once that
    /// persona was read; without it the copy is the source as it is.
    #[expect(
        clippy::too_many_arguments,
        reason = "each is one member of the request"
    )]
    pub fn reserve_catalog_fork(
        &mut self,
        owner: &WriteOwner,
        slug: Slug,
        name: PackageName,
        version: ExactVersion,
        title: Option<String>,
        draft: Option<EditDraft>,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        let reviewed = Reviewed::CatalogFork {
            slug,
            name,
            version,
            title,
            draft: draft.map(Box::new),
        };
        self.reserve(owner, reviewed, key)
    }

    /// Reserves the deletion of exactly the kept version `slot`, sent with
    /// `key`. Only a current complete list of this computer that shows that
    /// very version can back it.
    pub fn reserve_delete(
        &mut self,
        owner: &WriteOwner,
        slot: SlotReference,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        self.reserve(owner, Reviewed::Delete { slot }, key)
    }

    /// Whether the kept version `slot` may be deleted: the list that may
    /// back a change (complete, from the newest list ticket on this
    /// connection, asked under the current write epoch) has a row of
    /// exactly that name and digest. Whether something still uses it is the
    /// service's to say, when the deletion is sent.
    pub fn may_delete(
        &self,
        owner: &WriteOwner,
        slot: &SlotReference,
    ) -> Result<DeleteEligibility, NotEligible> {
        let (list, list_ticket) = self.list_authority(owner).ok_or(NotEligible::NoList)?;
        if self.list.newest != Some(list_ticket) {
            return Err(NotEligible::NoList);
        }
        if !list.rows().iter().any(|row| row.slot() == slot) {
            return Err(NotEligible::NotSelectable);
        }
        Ok(DeleteEligibility {
            binding: self.binding(),
            slot: slot.clone(),
            list: list_ticket,
            epoch: owner.epoch(&self.computer),
        })
    }

    /// The write `reservation` holds, to show the person, while it is held.
    pub fn reserved(&self, reservation: &Reservation) -> Option<&Write> {
        if reservation.opening != self.token {
            return None;
        }
        self.reservations
            .get(&reservation.number)
            .map(|reserved| &reserved.write)
    }

    /// The write `reservation` would send if it were released now, or why
    /// it would send nothing: the same review [`Opening::release`] makes,
    /// without spending the reservation. A caller asks this before the
    /// person's press passes the input gate, so a press on a review that no
    /// longer holds uses up no authorization.
    pub fn holds(
        &self,
        owner: &WriteOwner,
        reservation: &Reservation,
    ) -> Result<&Write, NotReserved> {
        if reservation.opening != self.token {
            return Err(NotReserved::Retired);
        }
        let reserved = self
            .reservations
            .get(&reservation.number)
            .ok_or(NotReserved::Retired)?;
        if reserved.revision != self.revision || reserved.epoch != owner.epoch(&self.computer) {
            return Err(NotReserved::Changed);
        }
        owner.admits(&self.computer, reserved.write.key())?;
        let (basis, write) =
            self.review(owner, &reserved.reviewed, reserved.write.key().clone())?;
        if basis != reserved.basis || write != reserved.write {
            return Err(NotReserved::Changed);
        }
        Ok(&reserved.write)
    }

    /// Sends `reservation`'s write, if it is still exactly the write the
    /// person reviewed and everything it rested on holds ([`Opening::holds`]).
    /// The reservation is spent whether or not it sends; on sending, every
    /// other reservation of this opening is dropped too, and the write
    /// epoch's advance retires those of every other opening of the
    /// computer.
    pub fn release(
        &mut self,
        owner: &mut WriteOwner,
        reservation: &Reservation,
    ) -> Result<Dispatch, NotReserved> {
        let held = self.holds(owner, reservation).cloned();
        if reservation.opening == self.token {
            self.reservations.remove(&reservation.number);
        }
        let write = held?;
        self.reservations.clear();
        Ok(owner.dispatch(&self.computer, self.generation, write))
    }

    /// The person backed out of `reservation` before it was sent. Nothing
    /// goes out and its key stays unspent.
    pub fn cancel(&mut self, reservation: &Reservation) {
        if reservation.opening == self.token {
            self.reservations.remove(&reservation.number);
        }
    }

    /// Closes the editor. Its text, tickets and reservations go with it; a
    /// write it sent stays with the write owner.
    pub fn close(self) {}

    pub(super) fn retire_reservations(&mut self) {
        self.reservations.clear();
    }

    fn reserve(
        &mut self,
        owner: &WriteOwner,
        reviewed: Reviewed,
        key: RequestKey,
    ) -> Result<Reservation, NotReserved> {
        owner.admits(&self.computer, &key)?;
        let (basis, write) = self.review(owner, &reviewed, key)?;
        self.reservations_issued += 1;
        let number = self.reservations_issued;
        self.reservations.insert(
            number,
            Reserved {
                reviewed,
                basis,
                write,
                revision: self.revision,
                epoch: owner.epoch(&self.computer),
            },
        );
        Ok(Reservation {
            opening: self.token,
            number,
        })
    }

    /// What `reviewed` rests on now, and the write it builds now with `key`.
    fn review(
        &self,
        owner: &WriteOwner,
        reviewed: &Reviewed,
        key: RequestKey,
    ) -> Result<(Basis, Write), NotReserved> {
        let installed = self.installed();
        Ok(match reviewed {
            Reviewed::Create(draft) => {
                let basis = self.may_create(draft.extends.as_ref())?;
                let create = Create::new(draft.clone(), installed, key)?;
                may_declare_options(draft)?;
                (Basis::Create(basis), Write::Create(create))
            }
            Reviewed::Edit => {
                let basis = self.may_edit(owner)?;
                let (Some(loaded), Some(text)) = (self.loaded(), self.text()) else {
                    return Err(NotEligible::NotRead.into());
                };
                let edit = Edit::new(loaded, text, installed, key)?;
                self.may_change_options()?;
                (Basis::Edit(basis), Write::Edit(edit))
            }
            Reviewed::PrivateFork {
                slug,
                source,
                title,
                draft,
            } => {
                let basis = self.may_fork_private(owner, source)?;
                let mut fork =
                    Fork::private(slug.clone(), source.digest.clone(), title.clone(), key);
                if let Some(draft) = draft {
                    let read = self
                        .loaded()
                        .filter(|loaded| loaded.slot() == *source)
                        .ok_or(NotEligible::NotRead)?;
                    fork = fork.changed(read, draft, installed)?;
                }
                (Basis::PrivateFork(basis), Write::Fork(fork))
            }
            Reviewed::CatalogFork {
                slug,
                name,
                version,
                title,
                draft,
            } => {
                let basis = self.may_fork_catalog(name, version)?;
                let Some(selection) = installed else {
                    return Err(Blocked::NoSelection { name: name.clone() }.into());
                };
                let fork = Fork::catalog(
                    slug.clone(),
                    name.clone(),
                    version.clone(),
                    selection,
                    title.clone(),
                    key,
                )?;
                let fork = match draft {
                    Some(draft) => {
                        let read = self.original(name, version).ok_or(NotEligible::NotRead)?;
                        fork.changed(read, draft, installed)?
                    }
                    None => fork,
                };
                (Basis::CatalogFork(basis), Write::Fork(fork))
            }
            Reviewed::Delete { slot } => {
                let basis = self.may_delete(owner, slot)?;
                let delete = Delete::new(slot.digest.clone(), key);
                (Basis::Delete(basis), Write::Delete(delete))
            }
        })
    }
}

impl WriteOwner {
    /// Whether `computer` has no write out and none unresolved.
    pub fn is_free(&self, computer: &ComputerId) -> bool {
        !self.writes.contains_key(computer)
    }

    /// The write to `computer` whose outcome is unknown, if any: it keeps
    /// the computer busy and is never sent again by itself.
    pub fn unresolved(&self, computer: &ComputerId) -> Option<&Write> {
        self.writes
            .get(computer)
            .filter(|sent| sent.unresolved)
            .map(|sent| &sent.write)
    }

    /// Whether `key` went out with a write since the app started.
    pub fn is_spent(&self, key: &RequestKey) -> bool {
        self.spent.contains(key)
    }

    /// Gives the answer to the write `ticket` was given for, read by the
    /// production reader of write replies. Only the computer's current
    /// write, still waiting for its answer, hears it.
    pub fn write_answered(
        &mut self,
        ticket: &WriteTicket,
        reply: Result<&[u8], &CallError>,
    ) -> Answered {
        self.finish_write(ticket, |write| write_reply(write, reply))
    }

    /// The transport did not start a task for this dispatch. Unlike a lost
    /// reply, there is no remote outcome to check or wait for.
    pub fn write_not_started(&mut self, ticket: &WriteTicket) -> Answered {
        self.finish_write(ticket, |_| Err(Failure::Unanswered { maybe_sent: false }))
    }

    fn finish_write(
        &mut self,
        ticket: &WriteTicket,
        answer: impl FnOnce(&Write) -> Result<Confirmed, Failure>,
    ) -> Answered {
        let Some(sent) = self
            .writes
            .get_mut(&ticket.computer)
            .filter(|sent| sent.number == ticket.number && !sent.unresolved)
        else {
            return Answered::Stale;
        };
        let answered = match answer(&sent.write) {
            Ok(confirmed) => Answered::Confirmed(confirmed),
            Err(Failure::Refused(refusal)) => Answered::Refused(refusal),
            Err(Failure::Unanswered { maybe_sent: false }) => Answered::NotSent,
            Err(Failure::Unanswered { maybe_sent: true } | Failure::Malformed) => {
                // An unresolved write is not settled here: nothing in this
                // module sends it again, so it keeps the computer busy.
                sent.unresolved = true;
                return Answered::Unresolved;
            }
        };
        self.writes.remove(&ticket.computer);
        self.write_settled(&ticket.computer);
        answered
    }

    fn admits(&self, computer: &ComputerId, key: &RequestKey) -> Result<(), NotReserved> {
        if !self.is_free(computer) {
            return Err(NotReserved::Busy);
        }
        if self.is_spent(key) {
            return Err(NotReserved::KeySpent);
        }
        Ok(())
    }

    fn dispatch(&mut self, computer: &ComputerId, generation: u64, write: Write) -> Dispatch {
        self.spent.insert(write.key().clone());
        self.write_tickets += 1;
        let ticket = WriteTicket {
            computer: computer.clone(),
            number: self.write_tickets,
        };
        self.writes.insert(
            computer.clone(),
            Sent {
                number: ticket.number,
                write: write.clone(),
                generation,
                unresolved: false,
                check: None,
            },
        );
        self.write_dispatched(computer);
        Dispatch { ticket, write }
    }
}
