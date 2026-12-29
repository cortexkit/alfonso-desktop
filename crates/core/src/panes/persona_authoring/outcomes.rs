//! What became of a write whose answer was lost.
//!
//! Such a write is unresolved: it may have been made or not. It keeps its
//! computer busy, its key stays spent, and it is never sent again. The
//! service keeps the key of every write it made in the same transaction as
//! the write, so a lookup of that key ([`CheckTicket`]) can settle it:
//!
//! - A receipt says the write was made.
//! - No receipt, over a newer connection than the one the write went out
//!   over, says it wasn't: that connection ended before the request arrived.
//!   Should the request get through after all, the service refuses the
//!   person's next save by itself, because the name is taken or the version
//!   has moved on.
//! - No receipt over the write's own connection says nothing yet, as the
//!   request may still be on its way, and neither does a lost or unreadable
//!   answer.

use serde_json::Value;
use subc_client_rs::CallError;

use super::{ComputerId, WriteOwner, WriteTicket};
use crate::wire::persona_authoring::private::{
    Confirmed, Recorded, request_status_params, request_status_reply,
};

/// The ticket of one read that checks what became of a computer's
/// unresolved write ([`WriteOwner::issue_check`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckTicket {
    write: WriteTicket,
    number: u64,
}

impl CheckTicket {
    pub fn computer(&self) -> &ComputerId {
        self.write.computer()
    }

    pub fn write(&self) -> &WriteTicket {
        &self.write
    }
}

/// What a check read said of an unresolved write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    /// The service returned the exact write's receipt. The computer is free again.
    Made,
    /// The service keeps nothing of the write, asked over a newer connection
    /// than the write's: it never arrived. The computer is free again.
    NotMade,
    /// Nothing settles it: the write stays unresolved and keeps the computer busy.
    Unknown,
    /// No longer the active check of the computer's unresolved write.
    Stale,
}

/// The newest receipt lookup of an unresolved write.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lookup {
    number: u64,
    /// The connection it was asked over, as the caller counts them.
    generation: u64,
    /// Its answer hasn't come.
    out: bool,
}

impl WriteOwner {
    /// The identity of the write that a step can check, without copying its contents.
    pub fn unresolved_ticket(&self, computer: &ComputerId) -> Option<WriteTicket> {
        let sent = self.writes.get(computer).filter(|sent| sent.unresolved)?;
        Some(WriteTicket {
            computer: computer.clone(),
            number: sent.number,
        })
    }

    /// Whether a lookup over connection `generation` can settle `computer`'s
    /// unresolved write as nothing before could: the write went out over an
    /// earlier connection, and no lookup was asked over this one yet.
    pub fn check_due(&self, computer: &ComputerId, generation: u64) -> bool {
        self.writes.get(computer).is_some_and(|sent| {
            sent.unresolved
                && sent.generation < generation
                && sent
                    .check
                    .is_none_or(|lookup| lookup.generation < generation)
        })
    }

    /// Starts or joins the receipt lookup for `computer`'s unresolved write
    /// over connection `generation`. Only the first caller gets parameters
    /// to send; callers joining a lookup out over the same connection get
    /// the same ticket without sending another read. There is no lookup when
    /// the computer has no unresolved write.
    pub fn issue_check(
        &mut self,
        computer: &ComputerId,
        generation: u64,
    ) -> Option<(CheckTicket, Option<Value>)> {
        let sent = self
            .writes
            .get_mut(computer)
            .filter(|sent| sent.unresolved)?;
        let joined = sent
            .check
            .filter(|lookup| lookup.out && lookup.generation == generation);
        let (number, params) = match joined {
            Some(lookup) => (lookup.number, None),
            None => {
                self.write_tickets += 1;
                sent.check = Some(Lookup {
                    number: self.write_tickets,
                    generation,
                    out: true,
                });
                (self.write_tickets, Some(request_status_params(&sent.write)))
            }
        };
        Some((
            CheckTicket {
                write: WriteTicket {
                    computer: computer.clone(),
                    number: sent.number,
                },
                number,
            },
            params,
        ))
    }

    /// Gives the receipt lookup's answer, or `None` if the read never
    /// started. The ticket is spent either way.
    pub fn check_landed(
        &mut self,
        ticket: &CheckTicket,
        reply: Option<Result<&[u8], &CallError>>,
    ) -> Checked {
        self.check_landed_with_receipt(ticket, reply).0
    }

    /// Also returns the confirmed receipt so a save can offer actions for
    /// the exact persona version it made, even when its first answer was lost.
    pub fn check_landed_with_receipt(
        &mut self,
        ticket: &CheckTicket,
        reply: Option<Result<&[u8], &CallError>>,
    ) -> (Checked, Option<Confirmed>) {
        let computer = ticket.computer();
        let Some(sent) = self
            .writes
            .get_mut(computer)
            .filter(|sent| sent.unresolved && sent.number == ticket.write.number)
        else {
            return (Checked::Stale, None);
        };
        let Some(lookup) = sent
            .check
            .as_mut()
            .filter(|lookup| lookup.out && lookup.number == ticket.number)
        else {
            return (Checked::Stale, None);
        };
        lookup.out = false;
        let newer = lookup.generation > sent.generation;
        let checked = match reply.map(|reply| request_status_reply(&sent.write, reply)) {
            Some(Ok(Recorded::Made(receipt))) => (Checked::Made, Some(receipt)),
            Some(Ok(Recorded::Nothing)) if newer => (Checked::NotMade, None),
            Some(Ok(Recorded::Nothing) | Err(_)) | None => return (Checked::Unknown, None),
        };
        self.writes.remove(computer);
        self.write_settled(computer);
        checked
    }
}
