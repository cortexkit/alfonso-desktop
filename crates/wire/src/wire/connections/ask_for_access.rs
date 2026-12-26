//! A plugin connection's preference for requests for more access.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{MODULE_ID, body_refusal};
use crate::wire::{
    Op, Request, log_write_refusal, log_write_refusal_parts, maybe_sent, out_of_reach, request,
    result_or_bare,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Need {
    pub asked_at_ms: u64,
    pub card_id: String,
    /// The service may send words from its sign-in page rather than scope codes.
    pub scopes: Vec<String>,
}

pub(super) fn preference_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_bool())
}

pub(super) fn need_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Need>, D::Error> {
    let need = serde_json::from_value::<Need>(Value::deserialize(deserializer)?).ok();
    Ok(need.filter(|need| !need.card_id.trim().is_empty()))
}

pub fn set(connection_id: &str, on: bool) -> Request {
    request(
        Op::ConnectionsAskForAccessSet,
        &json!({"connection_id": connection_id, "on": on}),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum SetError {
    Refused { code: String, message: String },
    Unreached,
    Unconfirmed,
}

/// Only an answer naming the connection we changed can confirm its preference.
pub fn set_reply(connection_id: &str, reply: Result<Vec<u8>, CallError>) -> Result<bool, SetError> {
    #[derive(Deserialize)]
    struct Set {
        connection_id: String,
        ask_for_access: bool,
    }

    let op = Op::ConnectionsAskForAccessSet.name();
    match reply {
        Ok(body) => {
            let unreadable = || {
                crate::log_line!(
                    "{op}: an answer this app cannot read for the connection it named"
                );
                SetError::Unconfirmed
            };
            let value = result_or_bare(&body).map_err(|_| unreadable())?;
            if let Some((code, message, detail)) = body_refusal(&value) {
                log_write_refusal_parts(MODULE_ID, op, code, message, detail);
                return Err(SetError::Refused {
                    code: code.to_owned(),
                    message: message.to_owned(),
                });
            }
            let answer: Set = serde_json::from_value(value).map_err(|_| unreadable())?;
            if answer.connection_id != connection_id {
                return Err(unreadable());
            }
            Ok(answer.ask_for_access)
        }
        Err(CallError::Module(refusal)) => {
            log_write_refusal(MODULE_ID, op, &refusal);
            Err(SetError::Refused {
                code: refusal.code,
                message: refusal.message,
            })
        }
        Err(error) => {
            let _ = out_of_reach(MODULE_ID, &error);
            Err(if maybe_sent(&error) {
                SetError::Unconfirmed
            } else {
                SetError::Unreached
            })
        }
    }
}

#[cfg(test)]
mod tests;
