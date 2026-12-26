//! Asking Subconscious for CortexKit's signed list of signing keys
//! (`trust.keys_get`, pinned in `trust-keys-get-v1`).
//!
//! Subconscious only delivers the list. Whoever uses it checks its signature,
//! so it leaves here as the exact text that was signed.

use subc_client_rs::{SubcConsumer, TrustKeysError, TrustKeysReply};

/// Why there is no list, in words for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoKeyList {
    /// This app has no connection to Subconscious.
    NoConnection,
    /// Subconscious has none, and found none on the internet.
    NoneStored,
    /// Subconscious doesn't know the request.
    TooOld,
    /// With the code of the refusal.
    Refused(String),
    /// No answer in time, or one that can't be read.
    NoAnswer(String),
}

impl std::fmt::Display for NoKeyList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoConnection => f.write_str("no connection to the CortexKit service"),
            Self::NoneStored => f.write_str("the CortexKit service has no list of signing keys"),
            Self::TooOld => {
                f.write_str("the CortexKit service is too old to have a list of signing keys")
            }
            Self::Refused(code) => {
                write!(
                    f,
                    "the CortexKit service refused its list of signing keys ({code})"
                )
            }
            Self::NoAnswer(why) => {
                write!(
                    f,
                    "no list of signing keys from the CortexKit service ({why})"
                )
            }
        }
    }
}

/// Has Subconscious look for a newer list on the internet, and gives the
/// newest one it has then. That is an older one where it found none.
pub async fn newest(consumer: &SubcConsumer) -> Result<String, NoKeyList> {
    signed(consumer.trust_keys_get(true).await)
}

fn signed(reply: Result<TrustKeysReply, TrustKeysError>) -> Result<String, NoKeyList> {
    match reply {
        Ok(reply) => reply.envelope.ok_or(NoKeyList::NoneStored),
        Err(TrustKeysError::Unsupported) => Err(NoKeyList::TooOld),
        Err(TrustKeysError::ConnectionClosed) => Err(NoKeyList::NoConnection),
        Err(TrustKeysError::Refused(body)) => Err(NoKeyList::Refused(body.code)),
        Err(error) => Err(NoKeyList::NoAnswer(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Vec<u8> {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/trust-keys-get-v1/"
        );
        std::fs::read(format!("{folder}{name}")).unwrap()
    }

    fn answered(name: &str) -> Result<String, NoKeyList> {
        signed(Ok(serde_json::from_slice(&sample(name)).unwrap()))
    }

    /// Any change to the text would break its signature.
    #[test]
    fn a_list_comes_as_the_exact_text_that_was_signed() {
        for name in [
            "reply-refresh-advanced.json",
            "reply-refresh-unchanged.json",
            // No newer list could be had, and the older one counts.
            "reply-refresh-failed.json",
        ] {
            let reply: serde_json::Value = serde_json::from_slice(&sample(name)).unwrap();
            assert_eq!(
                answered(name).as_deref(),
                Ok(reply["envelope"].as_str().unwrap())
            );
        }
    }

    #[test]
    fn an_answer_without_a_list_says_why_for_the_log() {
        let refusal = serde_json::from_slice(&sample("refresh-refused.error.json")).unwrap();
        for (got, why) in [
            (
                answered("reply-none-stored.json"),
                "the CortexKit service has no list of signing keys",
            ),
            (
                signed(Err(TrustKeysError::Unsupported)),
                "the CortexKit service is too old to have a list of signing keys",
            ),
            (
                signed(Err(TrustKeysError::ConnectionClosed)),
                "no connection to the CortexKit service",
            ),
            (
                signed(Err(TrustKeysError::Refused(Box::new(refusal)))),
                "the CortexKit service refused its list of signing keys (operator_carrier_required)",
            ),
            (
                signed(Err(TrustKeysError::Timeout)),
                "no list of signing keys from the CortexKit service \
                 (signing key list request timed out)",
            ),
        ] {
            assert_eq!(got.unwrap_err().to_string(), why);
        }
    }
}
