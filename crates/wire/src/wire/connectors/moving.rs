//! A sign-in that moves to another of the person's computers, which then
//! keeps it: what the vault's list says of one on its way, and the vault's
//! answers to starting such a move and to stopping it.
//!
//! The vault says in each answer how the sign-in stands, and that is what
//! counts, whatever was asked: stopping a move that came too late is answered
//! with `moved`.

use serde::Deserialize;
use serde_json::Value;

use crate::wire::result_or_bare;
use crate::wire::vault_cards::ConfirmationRefusal;

/// A sign-in on its way, as its row in the vault's list says it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Moving {
    /// The computer it goes to, by its `fed-computer:` member id.
    pub to: String,
    pub since_ms: i64,
}

/// Reads the row's `moving`. What the app can't read counts as absent, so
/// that the row stays in the list.
pub(super) fn or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Moving>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| {
        let read = Moving::deserialize(&value).ok();
        if read.is_none() {
            crate::log_line!("connectors.list: unreadable move of a sign-in");
        }
        read
    }))
}

/// How the sign-in stands after a call that starts or stops its move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The other computer keeps it now.
    Moved,
    /// The other computer hasn't answered yet.
    Moving,
    /// The move was stopped: this computer goes on keeping it.
    Cancelled,
    #[serde(other)]
    Unknown,
}

/// The vault's answer to `admin.login_move` or `admin.login_move_cancel`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Stands {
        credential_id: String,
        state: State,
        /// The other computer, by its member id.
        to: String,
    },
    Refused(Refusal),
    Unreadable,
}

/// Why the vault did neither. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    /// The vault's own words about it, as sent.
    pub message: Option<String>,
    /// Why this computer's check of the person ended without a yes, where the
    /// vault gives a reason beside the code.
    pub check: Option<ConfirmationRefusal>,
}

/// Reads the answer, bare or wrapped in `{"result": …}`.
pub fn decode_reply(body: &[u8]) -> Reply {
    #[derive(Deserialize)]
    struct Stands {
        credential_id: String,
        state: State,
        to: String,
    }

    let Ok(result) = result_or_bare(body) else {
        return Reply::Unreadable;
    };
    if let Some(error) = result.get("error") {
        let Some(code) = error.get("code").and_then(Value::as_str) else {
            return Reply::Unreadable;
        };
        return Reply::Refused(Refusal {
            code: code.to_owned(),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned),
            check: ConfirmationRefusal::decode(code, error),
        });
    }
    match serde_json::from_value(result) {
        Ok(Stands {
            credential_id,
            state,
            to,
        }) => Reply::Stands {
            credential_id,
            state,
            to,
        },
        Err(_) => Reply::Unreadable,
    }
}

#[cfg(test)]
mod tests;
