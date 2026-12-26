//! Requests and replies for setting up approval keys and answering a paired
//! computer's presence requests. Building a plan neither authorizes nor sends it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::CallOptions;

use super::{Op, Reach, conn::Conn, result_or_bare};

pub(crate) mod canonical;
pub mod local;
pub mod presence;
pub mod registration;
pub mod signature;
pub mod tap_key;
pub mod vault_kept;

/// A request bound to the paired computer for which it was built. Confirmation
/// goes through the local daemon; the other calls use that computer's link.
/// The request may contain a confirmation token, so the plan is not printable.
pub struct Plan {
    fingerprint: String,
    op: Op,
    params: Value,
}

impl Plan {
    fn new(fingerprint: &str, op: Op, params: Value) -> Self {
        Self {
            fingerprint: fingerprint.to_owned(),
            op,
            params,
        }
    }

    pub fn target_fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// How long the answer may take: this computer's Connected Devices asks
    /// the person before it vouches for a key to the paired computer.
    pub fn options(&self) -> CallOptions {
        if self.op == Op::CallosumApprovalKeyConfirm {
            super::confirmation_options()
        } else {
            super::call_options()
        }
    }

    /// Get the request for the connection the caller will use. A local
    /// connection cannot substitute for a lost paired link.
    pub fn for_connection(&self, conn: &Conn) -> Result<(Op, &Value), WrongComputer> {
        self.for_fingerprint(conn.paired_fingerprint())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test_connection(&self, paired: Option<&str>) -> Result<(Op, &Value), WrongComputer> {
        self.for_fingerprint(paired)
    }

    fn for_fingerprint(
        &self,
        paired_fingerprint: Option<&str>,
    ) -> Result<(Op, &Value), WrongComputer> {
        let matches = match self.op.reach() {
            Reach::ThisComputer => paired_fingerprint.is_none(),
            Reach::Holder => paired_fingerprint == Some(self.target_fingerprint()),
        };
        matches
            .then_some((self.op, &self.params))
            .ok_or(WrongComputer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongComputer;

/// Identities reported by Callosum. Its `computer` is the remote static key,
/// not the transport fingerprint used to select a connection.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PairingFacts {
    pub computer: String,
    pub device_fingerprint: String,
    pub pairing_id: String,
}

/// A refusal is distinct from a reply we could not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyError<R> {
    Refused(R),
    Malformed,
}

fn reply<R>(
    bytes: &[u8],
    refusal: impl FnOnce(&str, Option<&Value>) -> Result<R, ReplyError<R>>,
) -> Result<Value, ReplyError<R>> {
    reply_or_error(bytes, |code, error| refusal(code, error.get("detail")))
}

/// [`reply`] for a refusal read from its whole body, not only from its code
/// and detail.
fn reply_or_error<R>(
    bytes: &[u8],
    refusal: impl FnOnce(&str, &Value) -> Result<R, ReplyError<R>>,
) -> Result<Value, ReplyError<R>> {
    let value = result_or_bare(bytes).map_err(|_| ReplyError::Malformed)?;
    let error = value
        .get("error")
        .or_else(|| value.get("code").map(|_| &value));
    if let Some(error) = error {
        let code = error["code"]
            .as_str()
            .filter(|code| !code.is_empty())
            .ok_or(ReplyError::Malformed)?;
        return Err(ReplyError::Refused(refusal(code, error)?));
    }
    Ok(value)
}

/// A time in milliseconds since the Unix epoch, valid only as a whole number
/// from 0 through 2^53 - 1, the largest a JSON number holds exactly. A
/// string, a fraction or a negative number is not a time.
fn safe_time(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .filter(|&time| time <= canonical::MAX_SAFE_INTEGER as u64)
}

#[cfg(test)]
mod tests;
