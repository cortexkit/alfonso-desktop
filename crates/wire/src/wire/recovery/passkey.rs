//! A passkey file: a small copy of the vault's recovery key, sealed so that
//! one passkey opens it. The vault (`claustrum`) answers two operations from
//! this app, on the route the daemon trusts as this app's:
//!
//! - `recovery.passkey_prepare {}`: the input the new passkey's PRF (its
//!   way of turning an input into a secret only it can make again) is run
//!   over, the relying party the passkey is made for, the kept key's id, and
//!   a request that lasts ten minutes. Nothing about the key changes, but
//!   the vault holds only a few requests, so a new one may push out the
//!   oldest.
//! - `recovery.passkey_seal {request_id, credential_id_b64url,
//!   prf_output_b64url}`: after this computer's check, the file sealed with
//!   the passkey's PRF output, and the name the vault gives it. The request
//!   is used up either way, so a seal is never sent twice for one prepare.
//!
//! Answers and refusals are wrapped as the recovery key's are
//! ([`super::Failure`]). The PRF output is a secret: it lives only in
//! [`PrfOutput`], goes out in a body that erases itself, and nothing here
//! formats or logs it.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::json;
use subc_client_rs::CallError;
use zeroize::Zeroizing;

use super::{Envelope, Failure, answered};
use crate::wire::login::create::{KeyRequest, encode};
use crate::wire::{Op, Request, request};

/// The relying party every recovery passkey belongs to. A file records no
/// relying party, so a passkey made for any other couldn't open it.
pub const RP_ID: &str = "recovery.cortexkit.io";

/// How many bytes the PRF's input and output each have.
pub const PRF_BYTES: usize = 32;

pub fn prepare_request() -> Request {
    request(Op::VaultRecoveryPasskeyPrepare, &json!({}))
}

/// Prepares a passkey for a key not yet kept. The vault's check took place
/// when it prepared the key, so sealing this file needs no second check.
pub fn prepare_for_create_request(create_request_id: &str) -> Request {
    request(
        Op::VaultRecoveryPasskeyPrepare,
        &json!({ "create_request_id": create_request_id }),
    )
}

/// What the vault prepared for one passkey file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub request_id: String,
    /// The kept key the file will hold.
    pub recovery_key_id: String,
    /// What the passkey's PRF is run over; not a secret.
    pub prf_input: Vec<u8>,
    /// The vault seals only until then, by this computer's clock.
    pub expires_at_ms: i64,
}

/// `recovery.passkey_prepare`'s answer. One for another relying party, or
/// whose PRF input isn't [`PRF_BYTES`] long, is unreadable: no passkey this
/// app makes could open what the vault would seal for it.
pub fn decode_prepare(reply: Result<&[u8], &CallError>) -> Result<Prepared, Failure> {
    #[derive(Deserialize)]
    struct Answer {
        request_id: String,
        rp_id: String,
        prf_input_b64url: String,
        recovery_key_id: String,
        expires_at_ms: i64,
    }
    let body = answered(reply)?;
    let answer = serde_json::from_slice::<Envelope<Answer>>(body)
        .map_err(|_| Failure::Unreadable)?
        .result;
    let prf_input = URL_SAFE_NO_PAD
        .decode(&answer.prf_input_b64url)
        .map_err(|_| Failure::Unreadable)?;
    if answer.rp_id != RP_ID
        || prf_input.len() != PRF_BYTES
        || answer.request_id.is_empty()
        || !key_id(&answer.recovery_key_id)
    {
        return Err(Failure::Unreadable);
    }
    Ok(Prepared {
        request_id: answer.request_id,
        recovery_key_id: answer.recovery_key_id,
        prf_input,
        expires_at_ms: answer.expires_at_ms,
    })
}

/// A recovery key id as the vault writes it: 32 lowercase hex digits.
pub(super) fn key_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The secret a passkey's PRF gave for the vault's input. Not `Clone`,
/// never shown by debug formatting, and wiped when dropped.
pub struct PrfOutput(Zeroizing<Vec<u8>>);

impl PrfOutput {
    /// The output in `bytes`, if it is [`PRF_BYTES`] long. `bytes` is wiped
    /// either way.
    pub fn new(bytes: impl Into<Zeroizing<Vec<u8>>>) -> Option<Self> {
        let bytes = bytes.into();
        (bytes.len() == PRF_BYTES).then_some(Self(bytes))
    }

    /// The secret itself, for a request body that erases itself.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for PrfOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PrfOutput([redacted])")
    }
}

/// Seals the file for `request_id` with what the passkey `credential_id`
/// answered. The body erases itself once sent.
pub fn seal_request(request_id: &str, credential_id: &[u8], prf_output: &PrfOutput) -> KeyRequest {
    // In the order the vault's sample writes them.
    #[derive(Serialize)]
    struct Params<'a> {
        credential_id_b64url: &'a str,
        prf_output_b64url: &'a str,
        request_id: &'a str,
    }
    let credential = URL_SAFE_NO_PAD.encode(credential_id);
    let output = Zeroizing::new(URL_SAFE_NO_PAD.encode(prf_output.bytes()));
    encode(
        Op::VaultRecoveryPasskeySeal,
        &Params {
            credential_id_b64url: &credential,
            prf_output_b64url: &output,
            request_id,
        },
    )
}

/// The sealed file the vault answered.
#[derive(Clone, PartialEq, Eq)]
pub struct Sealed {
    pub file: Vec<u8>,
    /// The name the vault gives the file. The app names the file it saves
    /// by its own rule instead, so a name never becomes a path.
    pub file_name: String,
    /// The key the file holds.
    pub recovery_key_id: String,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealed")
            .field("file", &format_args!("{} bytes", self.file.len()))
            .field("file_name", &self.file_name)
            .field("recovery_key_id", &self.recovery_key_id)
            .finish()
    }
}

/// `recovery.passkey_seal`'s answer. An empty file is unreadable.
pub fn decode_seal_body(reply: Result<Vec<u8>, CallError>) -> Result<Sealed, Failure> {
    let body = Zeroizing::new(reply.map_err(|error| Failure::from_call(&error))?);
    decode_seal(Ok(&body))
}

pub fn decode_seal(reply: Result<&[u8], &CallError>) -> Result<Sealed, Failure> {
    #[derive(Deserialize)]
    struct Answer<'a> {
        #[serde(borrow)]
        file_b64url: std::borrow::Cow<'a, str>,
        file_name: String,
        recovery_key_id: String,
    }
    let body = answered(reply)?;
    let answer = serde_json::from_slice::<Envelope<Answer<'_>>>(body)
        .map_err(|_| Failure::Unreadable)?
        .result;
    match answer.file_b64url {
        std::borrow::Cow::Borrowed(encoded) => {
            sealed(encoded, answer.file_name, answer.recovery_key_id)
        }
        // A JSON escape requires a copy, which should not outlive decoding.
        std::borrow::Cow::Owned(encoded) => {
            let encoded = Zeroizing::new(encoded);
            sealed(&encoded, answer.file_name, answer.recovery_key_id)
        }
    }
}

fn sealed(encoded: &str, file_name: String, recovery_key_id: String) -> Result<Sealed, Failure> {
    let file = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| Failure::Unreadable)?;
    if file.is_empty() || !key_id(&recovery_key_id) {
        return Err(Failure::Unreadable);
    }
    Ok(Sealed {
        file,
        file_name,
        recovery_key_id,
    })
}

#[cfg(test)]
mod tests;
