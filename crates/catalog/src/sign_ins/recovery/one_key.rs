//! One recovery key for all of the person's computers: the step that comes
//! before a new key's words when their other computers already share a key.
//! Offer their key first. Creating an independent key is an explicit choice.

use super::Ids;
use crate::sign_ins::key_import::Target;
use crate::sign_ins::passkey_file::short_id;
use crate::wire::recovery::{Prepared, Status};

pub const TITLE: &str = "Your other computers already have a recovery key";
/// Opens the dialog that takes the other computers' key.
pub const USE_THEIRS: &str = "Use the same key";
/// Goes on to a key of this computer's own.
pub const MAKE_SECOND: &str = "Make a second key";

/// The step's text, for the other computers' key `id`.
pub fn text(id: &str) -> String {
    format!(
        "Its ID is {}. You can use the same recovery key for the vault on each computer.",
        short_id(id)
    )
}

/// The key the step offers, when the person asks for a new one here: the one
/// their other computers share, as the vault last said in its state, or in
/// its answer to the new key (`prepared`), which is the newer of the two.
/// None when this computer already keeps that key: a new one then replaces it.
pub fn offered(status: Option<&Status>, prepared: Option<&Prepared>) -> Option<Target> {
    let theirs = prepared
        .and_then(|prepared| prepared.fleet_recovery_key_id.as_ref())
        .or_else(|| status?.fleet_recovery_key_id.as_ref())?;
    let own = status.and_then(|status| status.recovery_key_id.as_ref());
    (own != Some(theirs)).then(|| Target {
        expect_id: theirs.clone(),
        joining: own.is_none(),
    })
}

/// How a second key goes on from the step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Second {
    /// The vault wasn't asked for a key yet: the dialog's first step follows.
    FromTheStart,
    /// With the key the vault prepared before the step.
    Prepared,
    /// That key's ten minutes are over, so the vault prepares another.
    Anew,
}

/// How a second key goes on at `now_ms`, with `prepared` the key the vault
/// prepared before the step, if it did.
pub fn second(prepared: Option<&Ids>, now_ms: i64) -> Second {
    match prepared {
        None => Second::FromTheStart,
        Some(ids) if now_ms < ids.expires_at_ms => Second::Prepared,
        Some(_) => Second::Anew,
    }
}

#[cfg(test)]
mod tests;
