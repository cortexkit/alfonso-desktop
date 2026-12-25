//! Keeping a saved key or an agent secret on this computer alone, while the
//! vault keeps keys and secrets in step across the person's computers. The
//! vault lists a key or secret kept that way with `this_computer_only` set.
//! Keeping a synced one here alone deletes its copies on the other
//! computers, so the page asks first; keeping one that never synced, or
//! sharing one again, needs no question from the page.

use serde_json::{Value, json};

use crate::wire::sync::Item;
use crate::wire::{Op, Request};

/// The words in a marked row's quiet line.
pub const MARK: &str = "This computer only";
/// The row's button while the key or secret is shared.
pub const KEEP: &str = "Keep only on this computer";
/// The row's button while the key or secret is kept here alone.
pub const SHARE: &str = "Share with your other computers";
/// The question's button that keeps it here and deletes the other copies.
pub const CONFIRM: &str = "Keep only here";
pub const CANCEL: &str = "Cancel";

/// What the row's button changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Keep it on this computer alone.
    Keep,
    /// Let it sync to the person's other computers again.
    Share,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keep => KEEP,
            Self::Share => SHARE,
        }
    }
}

/// The change a row offers: only while keys and secrets sync, and only the
/// one that undoes how the row is kept now.
pub fn offer(marked: bool, sync_on: bool) -> Option<Change> {
    sync_on.then_some(if marked { Change::Share } else { Change::Keep })
}

/// Whether a press on `change` asks the person first. Only keeping a synced
/// key or secret here deletes anything (its copies elsewhere); the vault
/// itself asks on this computer at the Careful and Locked safety levels,
/// whichever way the change goes.
pub fn asks_first(change: Change, synced: bool) -> bool {
    change == Change::Keep && synced
}

/// The page's question before keeping the synced key or secret `name` on
/// this computer alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    /// One sentence a line.
    pub lines: [String; 2],
}

/// A synced version identifies its writer, not all the computers that
/// received it. A computer that is offline removes its copy at the next sync.
pub fn question(name: &str) -> Question {
    Question {
        title: format!("Keep “{name}” only on this computer?"),
        lines: [
            "Your other computers delete their copies the next time they sync.".into(),
            "It stays on this computer.".into(),
        ],
    }
}

/// The sentence under a row after the vault refused the change with
/// `code`; None for a refusal these words don't cover.
pub fn refusal(code: &str) -> Option<&'static str> {
    Some(match code {
        "approval_declined" => "Not changed. Verifying it’s you didn’t complete.",
        "statement_outdated" | "not_found" => {
            "Its copies changed since this list was read. Read again, then try again."
        }
        "sync_conflict_unresolved" => {
            "Its copies differ between your computers. Choose which copy to keep first."
        }
        _ => return None,
    })
}

/// The vault's answer to setting or clearing the mark, on a key or a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The mark as the vault now holds it. The row itself changes only when
    /// the list is read again.
    Set(bool),
    /// Refused with this code; nothing changed.
    Refused(String),
    Unreadable,
}

/// Reads the vault's answer, bare or wrapped in `{"result": …}`.
pub fn decode_reply(body: &[u8]) -> Reply {
    let Ok(mut reply) = serde_json::from_slice::<Value>(body) else {
        return Reply::Unreadable;
    };
    let result = reply.get_mut("result").map(Value::take).unwrap_or(reply);
    if let Some(error) = result.get("error") {
        return error
            .get("code")
            .and_then(Value::as_str)
            .map_or(Reply::Unreadable, |code| Reply::Refused(code.to_owned()));
    }
    result
        .get("this_computer_only")
        .and_then(Value::as_bool)
        .map_or(Reply::Unreadable, Reply::Set)
}

/// Whether a refusal with `code` means the list the press was made over
/// no longer holds: the list is read again, and nothing is sent again.
pub fn rereads(code: &str) -> bool {
    matches!(
        code,
        "statement_outdated" | "not_found" | "sync_conflict_unresolved"
    )
}

/// The request that keeps the agent secret `name` on this computer alone
/// (`keep`) or lets it sync again, carrying a synced secret's reviewed set
/// of values `items`.
pub fn secret_request(name: &str, keep: bool, items: Option<&[Item]>) -> Request {
    let mut params = json!({"op": SECRET_OP, "v": 1, "name": name, "this_computer_only": keep});
    if let Some(items) = items {
        params["items"] = json!(items);
    }
    crate::wire::request(Op::VaultOperator, &params)
}

/// The operator operations, as the input gate names them.
pub const KEY_OP: &str = "admin.set_this_computer_only";
pub const SECRET_OP: &str = "admin.secret_set_this_computer_only";

/// The words of the press that makes `change`, which the input gate is
/// told: on a synced key or secret, keeping it here is pressed in the
/// question, not on the row.
pub fn pressed_words(change: Change, synced: bool) -> &'static str {
    if asks_first(change, synced) {
        CONFIRM
    } else {
        change.label()
    }
}

#[cfg(test)]
mod tests;
