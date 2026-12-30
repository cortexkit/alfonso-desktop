//! Reads the Remote Builds status already held by Motor on this computer.

use std::fmt;

use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use subc_client_rs::{
    CallError, SubcConsumer,
    consumer::{NotSentCause, OutcomeUnknownCause},
};

use super::{Op, Request, call, call_options, request};

const VALIDITY_MS: i64 = 660_000;
const MAX_TIMESTAMP_MS: i64 = 9_007_199_254_740_991;

/// A checked interval and its opaque account binding. The binding is only
/// available for comparison with another Remote Builds check.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Check {
    checked_at_ms: i64,
    valid_until_ms: i64,
    account_ref: AccountRef,
}

impl Check {
    pub fn checked_at_ms(&self) -> i64 {
        self.checked_at_ms
    }

    pub fn valid_until_ms(&self) -> i64 {
        self.valid_until_ms
    }

    pub fn same_account(&self, other: &Self) -> bool {
        self.account_ref == other.account_ref
    }

    /// Marks a saved drawing without exposing the account reference or
    /// preserving any of the check's authority.
    pub fn display_mark(&self) -> String {
        let mut mark = Sha256::new();
        mark.update(b"Alfonso Settings list: Remote Builds account\0");
        mark.update(self.account_ref.0);
        format!("{:x}", mark.finalize())
    }
}

impl fmt::Debug for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Check")
            .field("checked_at_ms", &self.checked_at_ms)
            .field("valid_until_ms", &self.valid_until_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AccountRef([u8; 16]);

/// The service's answer, evaluated using the wall clock at receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Positive(Check),
    Negative,
    Unknown,
    /// A true reply does not supply a usable check at the given time.
    Unusable,
}

/// A decoded reply whose freshness has not been checked yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    eligible: Option<bool>,
    check: Option<Check>,
}

impl Reply {
    pub fn at(&self, now_ms: i64) -> Status {
        match self.eligible {
            Some(false) => Status::Negative,
            None => Status::Unknown,
            Some(true) => self
                .check
                .filter(|check| (check.checked_at_ms..check.valid_until_ms).contains(&now_ms))
                .map_or(Status::Unusable, Status::Positive),
        }
    }
}

/// Never retain a module error or JSON diagnostic: either can quote the reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused,
    Timeout,
    Unreachable,
    Malformed,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "Remote Builds eligibility read was refused",
            Self::Timeout => "Remote Builds eligibility read timed out",
            Self::Unreachable => "Remote Builds eligibility could not be reached",
            Self::Malformed => "Remote Builds eligibility reply was malformed",
        })
    }
}

impl std::error::Error for Failure {}

impl Failure {
    fn from_call(error: CallError) -> Self {
        if error.outcome_cause() == Some(OutcomeUnknownCause::Deadline) {
            return Self::Timeout;
        }
        match error.not_sent_cause() {
            Some(
                NotSentCause::RouteOpenRefused { .. }
                | NotSentCause::DaemonRefusedBeforeForward { .. },
            ) => Self::Refused,
            Some(NotSentCause::InvalidResponse) => Self::Malformed,
            _ if matches!(error, CallError::Module(_)) => Self::Refused,
            _ => Self::Unreachable,
        }
    }
}

/// Uses the app's existing local operator connection, not a paired route.
pub async fn read(consumer: &SubcConsumer) -> Result<Reply, Failure> {
    read_with(async |(target, identity, body)| {
        call(consumer, target, identity, body, call_options()).await
    })
    .await
}

async fn read_with(
    send: impl AsyncFnOnce(Request) -> Result<Vec<u8>, CallError>,
) -> Result<Reply, Failure> {
    let bytes = send(request(Op::RemoteBuildsEligibility, &serde_json::json!({})))
        .await
        .map_err(Failure::from_call)?;
    decode_reply(&bytes)
}

#[derive(Deserialize)]
struct Fields {
    #[serde(deserialize_with = "required_nullable")]
    eligible: Option<bool>,
    #[serde(deserialize_with = "timestamp")]
    checked_at_ms: i64,
    #[serde(deserialize_with = "timestamp")]
    valid_until_ms: i64,
    #[serde(deserialize_with = "required_nullable")]
    account_ref: Option<AccountRef>,
}

// Serde otherwise treats a missing Option field as null, but the service
// must explicitly supply both nullable fields.
fn required_nullable<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(d)
}

fn timestamp<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    // Parse the number token as written, not as a float: exponent and
    // fractional spellings are not integers on this wire.
    let token = <&RawValue>::deserialize(d)?;
    token
        .get()
        .parse::<i64>()
        .ok()
        .filter(|ms| (0..=MAX_TIMESTAMP_MS).contains(ms))
        .ok_or_else(|| D::Error::custom("invalid eligibility timestamp"))
}

impl<'de> Deserialize<'de> for AccountRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let bytes = <[u8; 16]>::try_from(text.as_bytes())
            .ok()
            .filter(|bytes| bytes.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .ok_or_else(|| D::Error::custom("invalid eligibility account reference"))?;
        Ok(Self(bytes))
    }
}

/// Reads the bare body without going through a map that could erase a
/// duplicate field. Unknown fields do not affect the answer.
pub fn decode_reply(bytes: &[u8]) -> Result<Reply, Failure> {
    // A derived struct also accepts a sequence; the service sends an object.
    if bytes.trim_ascii_start().first() != Some(&b'{') {
        return Err(Failure::Malformed);
    }
    let Fields {
        eligible,
        checked_at_ms,
        valid_until_ms,
        account_ref,
    } = serde_json::from_slice(bytes).map_err(|_| Failure::Malformed)?;
    let check = account_ref
        .filter(|_| {
            eligible == Some(true)
                && checked_at_ms > 0
                && checked_at_ms.checked_add(VALIDITY_MS) == Some(valid_until_ms)
        })
        .map(|account_ref| Check {
            checked_at_ms,
            valid_until_ms,
            account_ref,
        });
    Ok(Reply { eligible, check })
}

#[cfg(test)]
mod tests;
