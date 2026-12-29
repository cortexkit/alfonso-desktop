//! Entorhinal drives the change of residence; Engram holds and transfers the file.

mod driver;
pub mod file;
mod rediscover;
mod transfer;

pub use driver::*;
pub use file::*;
pub use rediscover::*;
pub use transfer::*;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use subc_client_rs::CallError;

use super::{Op, agent_details::OpenWork, call_options, conn::Conn};
use crate::gate::Operation;

/// A refusal is separate from an unreadable or lost reply. The module's
/// technical message is not used as screen copy.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refusal {
    pub code: String,
    pub detail: Option<Value>,
}

impl Refusal {
    pub fn reason(&self) -> Option<&str> {
        self.detail.as_ref()?.get("reason")?.as_str()
    }

    /// Some versions identify the services that reported open work without
    /// listing the work itself. Read agent.open_work again in that case.
    pub fn open_work(&self) -> Option<OpenWork> {
        if self.code != "delegated_work_open" {
            return None;
        }
        serde_json::from_value(self.detail.clone()?).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    Unanswered { maybe_sent: bool },
    UnreadableReply,
    InvalidBytes,
}

impl Error {
    pub fn cannot_ask(&self) -> bool {
        matches!(self, Self::Refused(refusal) if super::projects::cannot_ask(&refusal.code, refusal.detail.as_ref()))
    }
}

impl Error {
    pub fn may_have_landed(&self) -> bool {
        matches!(
            self,
            Self::Unanswered { maybe_sent: true } | Self::UnreadableReply
        )
    }
}

fn call_error(error: CallError) -> Error {
    match error {
        CallError::Module(body) => refused(Refusal {
            code: body.code,
            detail: body.detail,
        }),
        other => Error::Unanswered {
            maybe_sent: super::maybe_sent(&other),
        },
    }
}

fn refused(refusal: Refusal) -> Error {
    log_line!("archive: refused ({})", refusal.code);
    Error::Refused(refusal)
}

/// Unary calls answer an envelope; watch frames in the published contract
/// carry the status directly. Recognize refusals before decoding the body.
pub fn reply<T: DeserializeOwned>(result: Result<Vec<u8>, CallError>) -> Result<T, Error> {
    body(&result.map_err(call_error)?)
}

pub fn body<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::UnreadableReply)?;
    if value.get("code").is_some() {
        return Err(refused(
            serde_json::from_value(value).map_err(|_| Error::UnreadableReply)?,
        ));
    }
    let value = match value {
        Value::Object(mut object) if object.contains_key("result") => {
            object.remove("result").unwrap()
        }
        other => other,
    };
    serde_json::from_value(value).map_err(|_| Error::UnreadableReply)
}

async fn call<T: DeserializeOwned>(
    conn: &Conn,
    op: Op,
    params: &impl serde::Serialize,
) -> Result<T, Error> {
    reply(conn.call(op, params, options(op)).await)
}

fn options(op: Op) -> subc_client_rs::CallOptions {
    // The operator prompt can still be open after a normal read times out.
    match op {
        Op::ArchiveDelete | Op::AgentArchive | Op::AgentRestore => super::confirmation_options(),
        _ => call_options(),
    }
}

fn operation(op: Op, target: &str, choice: &str) -> Operation {
    Operation {
        kind: op.name(),
        target: target.into(),
        choice: choice.into(),
    }
}

#[cfg(test)]
mod tests;
