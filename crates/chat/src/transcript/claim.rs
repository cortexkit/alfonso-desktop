//! Answers to transcript reads that asked the reader to check a held copy.

use super::Value;
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct ClaimError {
    pub code: String,
    pub message: String,
    pub terminal: bool,
}

impl std::fmt::Display for ClaimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

#[derive(Deserialize)]
struct Refusal {
    error: ClaimError,
    /// Some readers explain how they observed the chat; not all refusals do.
    #[serde(default)]
    diagnostics: Option<Value>,
}

#[derive(Debug)]
pub enum ClaimReply<T> {
    Verdict(T),
    Refused(ClaimError),
}

impl<T> ClaimReply<T> {
    pub(super) fn verdict(self) -> Result<T, String> {
        match self {
            Self::Verdict(verdict) => Ok(verdict),
            Self::Refused(error) => Err(format!(
                "the reader could not check the held claim: {error}"
            )),
        }
    }
}

pub(super) fn decode<T: DeserializeOwned, U>(
    body: Value,
    what: &str,
    verdict: impl FnOnce(T) -> Result<U, String>,
) -> Result<ClaimReply<U>, String> {
    let unreadable = |error| format!("{what} this app cannot read: {error}");
    if body.get("error").is_some() {
        let Refusal { error, diagnostics } = serde_json::from_value(body).map_err(unreadable)?;
        if let Some(diagnostics) = diagnostics {
            log_line!(
                "transcript: the reader reported {} with diagnostics: {diagnostics}",
                error.code
            );
        }
        return Ok(ClaimReply::Refused(error));
    }
    verdict(serde_json::from_value(body).map_err(unreadable)?).map(ClaimReply::Verdict)
}
