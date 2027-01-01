//! Local operator calls for assigning addresses and reading provider checks.

mod assignments;
mod provider;
#[cfg(test)]
mod tests;
mod wider_access;

pub use assignments::*;
pub use provider::*;
pub use wider_access::*;

use serde::{Deserialize, Serialize};

macro_rules! codes {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
        #[serde(from = "String")]
        pub enum $name {
            $($variant,)+
            Other(String),
        }

        impl From<String> for $name {
            fn from(code: String) -> Self {
                match code.as_str() {
                    $($text => Self::$variant,)+
                    _ => Self::Other(code),
                }
            }
        }
    };
}
use codes;

/// A service-owned counter. Other computers only test equality, never order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Decimal(String);

impl TryFrom<String> for Decimal {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || (value.len() > 1 && value.starts_with('0'))
            || !value.bytes().all(|byte| byte.is_ascii_digit())
            || value.parse::<u64>().is_err()
        {
            return Err("expected unsigned decimal text");
        }
        Ok(Self(value))
    }
}

impl Decimal {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Gmail,
    AppleMail,
}

impl Provider {
    pub fn module(self) -> &'static str {
        match self {
            Self::Gmail => "plexus",
            Self::AppleMail => "cerebellum",
        }
    }
}

codes!(RefusalCode {
    AddressTaken => "address_taken",
    Changed => "changed_since_review",
    Expired => "review_ended",
    NotVerified => "not_verified",
    OperatorDeclined => "operator_declined",
    ConfirmationDeclined => "operator_confirmation_declined",
    PresenceUnavailable => "operator_presence_unavailable",
    SummaryInvalid => "operator_summary_invalid",
    TooMany => "too_many",
    NotAnAddress => "not_an_address",
    SubjectTooLong => "subject_too_long",
    Unreachable => "computer_unreachable",
    TooOld => "too_old",
    UnknownOperation => "unknown_operation",
    CallerForbidden => "caller_forbidden",
    SourceUnavailable => "source_unavailable",
    PermissionMissing => "permission_missing",
    AssignmentsPresent => "assignments_present",
    NotRestricted => "not_restricted",
});

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    pub code: RefusalCode,
    pub cause: Option<RefusalCode>,
    // The provider's message may contain diagnostics, not words for the page.
    #[serde(rename = "message")]
    _message: String,
    pub detail: Option<Box<Detail>>,
}

impl Refusal {
    /// The client unwraps an error envelope when it reports a module refusal.
    pub fn from_parts(code: String, message: String, detail: Option<serde_json::Value>) -> Self {
        Self {
            code: code.into(),
            cause: None,
            _message: message,
            detail: detail.and_then(|detail| serde_json::from_value(detail).ok()),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct Detail {
    #[serde(alias = "owner_agent_id")]
    pub agent_id: Option<String>,
    pub computer_id: Option<String>,
    pub assignment_id: Option<String>,
    pub revision: Option<Decimal>,
    pub max: Option<usize>,
    pub reason: Option<Reason>,
    pub cause: Option<RefusalCode>,
    pub addresses: Option<Vec<String>>,
}

#[derive(Debug)]
pub enum Error {
    Unreadable,
    Refused(Refusal),
}

pub fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    #[derive(Deserialize)]
    #[serde(untagged, deny_unknown_fields)]
    enum Envelope<T> {
        Result { result: T },
        Error { error: Refusal },
    }

    match serde_json::from_slice(body).map_err(|_| Error::Unreadable)? {
        Envelope::Result { result } => Ok(result),
        Envelope::Error { error } => Err(Error::Refused(error)),
    }
}
