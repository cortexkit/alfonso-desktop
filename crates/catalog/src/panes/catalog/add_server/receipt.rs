//! What a key's create came to, for the add that waits on it. A create
//! lets the add go only when it kept the key under exactly the name this
//! server's key takes, as a new incarnation the app can name, and the
//! vault's list the app already holds doesn't say otherwise. Nothing is
//! read to check: there is no read between the create and the add.
//!
//! Every other answer stops before the add, and says what may be in the
//! vault now ([`Saved`]): a key kept and not used, a key that may have been
//! kept, none, or the one kept before.

use subc_client_rs::CallError;

use crate::wire::connectors::Connector;
use crate::wire::login::create::{self, Failure, Refusal};
use crate::wire::maybe_sent;

/// How many hex digits an incarnation has.
const INCARNATION_DIGITS: usize = 32;

/// The key a create kept for this add: the id the add names and the
/// incarnation it was kept as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    credential_id: String,
    incarnation: String,
}

impl Receipt {
    pub fn credential_id(&self) -> &str {
        &self.credential_id
    }

    pub fn incarnation(&self) -> &str {
        &self.incarnation
    }

    /// Whether the vault's list shows exactly this key: a row under its id,
    /// as the same incarnation, that the vault calls in order.
    pub fn listed_in(&self, rows: &[Connector]) -> bool {
        let mut under = rows.iter().filter(|row| row.id == self.credential_id);
        matches!(
            (under.next(), under.next()),
            (Some(row), None)
                if row.incarnation == self.incarnation
                    && row.status.state == crate::wire::connectors::State::Ok
        )
    }
}

/// Why a create didn't let the add go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The request never left this computer, or the route refused it
    /// before the vault read it.
    NotSent,
    /// No answer came after the request may have left.
    Lost,
    /// An answer this app can't read.
    Unreadable,
    /// The vault already keeps a key under this name (`exists`).
    Exists,
    /// The vault refused the key, and kept nothing.
    Refused,
    /// The vault kept a key under another id than this server's.
    OtherId,
    /// The vault named no incarnation, or one that isn't 32 lowercase hex
    /// digits.
    BadIncarnation,
    /// The vault's list the app holds shows this id as another incarnation.
    Conflict,
    /// The create kept the key, and the opening changed or closed before
    /// the add could go.
    Changed,
}

/// What may be in the vault after a create stopped the add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Nothing was kept.
    Nothing,
    /// The key may have been kept.
    Maybe,
    /// The key was kept and isn't used.
    NotUsed,
    /// A key was kept under this name before; it can be removed in
    /// Sign-ins & keys.
    Already,
}

impl Stop {
    pub fn saved(&self) -> Saved {
        match self {
            Stop::NotSent | Stop::Refused => Saved::Nothing,
            Stop::Lost | Stop::Unreadable => Saved::Maybe,
            Stop::Exists => Saved::Already,
            Stop::OtherId | Stop::BadIncarnation | Stop::Conflict | Stop::Changed => Saved::NotUsed,
        }
    }
}

/// Whether `incarnation` is exactly 32 lowercase hex digits.
fn incarnation_ok(incarnation: &str) -> bool {
    incarnation.len() == INCARNATION_DIGITS
        && incarnation
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// What the create of the key `credential_id` came to, judged against
/// `held`, the vault's list the app holds now, if it holds one. A row
/// missing from that list is no conflict: the key is new.
pub fn check(
    reply: Result<&[u8], &CallError>,
    credential_id: &str,
    held: Option<&[Connector]>,
) -> Result<Receipt, Stop> {
    let created = match reply {
        Err(CallError::Module(_)) => return Err(Stop::NotSent),
        Err(error) if maybe_sent(error) => return Err(Stop::Lost),
        Err(_) => return Err(Stop::NotSent),
        Ok(body) => match create::decode_created(body) {
            Ok(created) => created,
            Err(Failure::Unreadable) => return Err(Stop::Unreadable),
            Err(Failure::Refused(Refusal::Exists)) => return Err(Stop::Exists),
            Err(Failure::Refused(_)) => return Err(Stop::Refused),
        },
    };
    if created.id != credential_id {
        return Err(Stop::OtherId);
    }
    if !incarnation_ok(&created.incarnation) {
        return Err(Stop::BadIncarnation);
    }
    let conflict = held.is_some_and(|rows| {
        rows.iter()
            .any(|row| row.id == created.id && row.incarnation != created.incarnation)
    });
    if conflict {
        return Err(Stop::Conflict);
    }
    Ok(Receipt {
        credential_id: created.id,
        incarnation: created.incarnation,
    })
}

#[cfg(test)]
impl Receipt {
    pub(crate) fn for_test(credential_id: &str, incarnation: &str) -> Self {
        Self {
            credential_id: credential_id.into(),
            incarnation: incarnation.into(),
        }
    }
}
