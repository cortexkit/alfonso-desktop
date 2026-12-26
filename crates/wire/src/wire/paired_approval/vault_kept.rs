//! The approval key that the Credential Vault keeps for this desktop, on a
//! computer whose system has no key store of its own (`approver-key-v1`).
//! The vault makes it, registers it with Connected Devices and signs with it
//! after the CortexKit service checked the person. It answers only the
//! Alfonso on its own computer, so these calls go over this computer's own
//! connection and never over a pairing.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ecdsa::Signature;
use p256::NistP256;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::local::LocalPlan;
use crate::wire::{Op, maybe_sent, not_offered, result_or_bare};

/// What a vault declares that can sign the lifting of a "no". One without it
/// refuses the `denies` that come with such a text.
pub const SIGNS_LIFTS: &str = "approver-sign-lift/v1";

/// Asks whether the vault holds a key that is registered as this computer's.
/// Nobody is asked anything.
pub fn key_status() -> LocalPlan {
    LocalPlan::new(Op::VaultApproverKeyStatus, json!({}))
}

/// Has the vault make the key, or take the one it has, and register it with
/// Connected Devices and with itself. Nobody is asked anything: the person is
/// asked before each signature.
pub fn key_create() -> LocalPlan {
    LocalPlan::new(Op::VaultApproverKeyCreate, json!({}))
}

/// Removes the key and its registration.
pub fn key_delete() -> LocalPlan {
    LocalPlan::new(Op::VaultApproverKeyDelete, json!({}))
}

/// One text to sign and everything the vault reads to know what it stands
/// for, each part in the request's own order.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Text<'a> {
    pub(crate) input: &'a [u8],
    /// The statements of an envelope, or the records of a permission card.
    pub(crate) statements: &'a [&'a [u8]],
    /// The contents of each permission record; empty for an envelope.
    pub(crate) payloads: &'a [&'a [u8]],
    /// The envelope that a permission card's one signature covers beside its
    /// records.
    pub(crate) envelope: Option<Envelope<'a>>,
    /// The "no"s that a lift names by id and digest alone, in the lift's own
    /// order, for a vault that declares [`SIGNS_LIFTS`]; empty for any other
    /// text.
    pub(crate) denies: &'a [Denied<'a>],
    /// The statement about the second key ([`super::tap_key`]), which the same
    /// answer of the person signs, too. A vault from before that key refuses
    /// it before it asks anybody anything.
    pub(crate) second_key: Option<&'a [u8]>,
}

/// One "no" of a lift: its record and that record's contents.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Denied<'a> {
    pub(crate) record: &'a [u8],
    pub(crate) payload: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Envelope<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) statements: &'a [&'a [u8]],
}

/// Has the vault sign exactly `text.input` once the person confirmed it. The
/// vault reads the other parts to say what the person is asked, and refuses
/// an input it doesn't know or that they don't match. The person is asked at
/// every call, so only the job that one press started makes it, for a checked
/// card ([`crate::signable::Signable`]).
pub(crate) fn sign(text: Text<'_>) -> LocalPlan {
    let encoded = |parts: &[&[u8]]| -> Vec<String> {
        parts
            .iter()
            .map(|part| URL_SAFE_NO_PAD.encode(part))
            .collect()
    };
    let mut params = json!({
        "input_b64url": URL_SAFE_NO_PAD.encode(text.input),
        "statements_b64url": encoded(text.statements),
    });
    if !text.payloads.is_empty() {
        params["payloads_b64url"] = json!(encoded(text.payloads));
    }
    if !text.denies.is_empty() {
        let denies = text.denies.iter().map(|no| {
            json!({
                "record_b64url": URL_SAFE_NO_PAD.encode(no.record),
                "payload_b64url": URL_SAFE_NO_PAD.encode(no.payload),
            })
        });
        params["denies"] = denies.collect();
    }
    if let Some(envelope) = text.envelope {
        params["envelope"] = json!({
            "envelope_b64url": URL_SAFE_NO_PAD.encode(envelope.bytes),
            "statements_b64url": encoded(envelope.statements),
        });
    }
    if let Some(statement) = text.second_key {
        params["tap_statement_b64url"] = json!(URL_SAFE_NO_PAD.encode(statement));
    }
    LocalPlan::new(Op::VaultApproverSign, params)
}

/// What the vault keeps after a status read, a make or a removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// The key's public half, an uncompressed P-256 point. The vault says so
    /// only while Connected Devices and the vault both list it as this
    /// computer's.
    Held(Box<[u8; 65]>),
    None,
}

/// Why a status read, a make or a removal came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyRefusal {
    /// The vault or the CortexKit service here has no such call, or doesn't
    /// give it to this app.
    NotServed,
    /// Connected Devices couldn't be asked to register the key. It may work
    /// in a moment.
    RegistrationUnavailable,
    /// Connected Devices didn't register the key: because of another key,
    /// whose fingerprint this is, or for a reason it doesn't say.
    RegistrationRefused { fingerprint: Option<String> },
    /// Any other refusal that may pass, by its code.
    Later(String),
    /// Any other refusal, by its code.
    Refused(String),
    /// The call never left.
    NotSent,
    /// The call may have been carried out, but no answer says so.
    Lost,
}

/// Reads the answer to [`key_status`], [`key_create`] or [`key_delete`] as
/// the connection gave it.
pub fn read_key(reply: Result<&[u8], &CallError>) -> Result<KeyState, KeyRefusal> {
    let value = answer(reply).map_err(|unanswered| match unanswered {
        Unanswered::Refused {
            code,
            transient,
            detail,
        } => match code.as_str() {
            "not_found" => KeyRefusal::NotServed,
            code if not_offered(code) => KeyRefusal::NotServed,
            "approver_registration_unavailable" => KeyRefusal::RegistrationUnavailable,
            "approver_registration_refused" => KeyRefusal::RegistrationRefused {
                fingerprint: detail
                    .get("fingerprint")
                    .and_then(Value::as_str)
                    .filter(|text| super::local::is_fingerprint(text))
                    .map(str::to_owned),
            },
            _ if transient => KeyRefusal::Later(code),
            _ => KeyRefusal::Refused(code),
        },
        Unanswered::NotSent => KeyRefusal::NotSent,
        Unanswered::Lost => KeyRefusal::Lost,
    })?;
    match value.get("state").and_then(Value::as_str) {
        Some("none") => Ok(KeyState::None),
        Some("held") => value
            .get("public_key_b64url")
            .and_then(Value::as_str)
            .and_then(|text| URL_SAFE_NO_PAD.decode(text).ok())
            .and_then(|bytes| <[u8; 65]>::try_from(bytes).ok())
            .map(|key| KeyState::Held(Box::new(key)))
            .ok_or(KeyRefusal::Lost),
        _ => Err(KeyRefusal::Lost),
    }
}

/// Why the vault gave no signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignRefusal {
    /// The person said no.
    Declined,
    /// The person couldn't be asked, or didn't answer in time.
    PresenceUnavailable,
    /// The vault couldn't use its own store just now.
    StoreError,
    /// The person's account on this computer has no password to ask for.
    PasswordMissing,
    /// The vault has no key for this computer.
    KeyMissing,
    /// The vault doesn't know this text, or it doesn't match what came with
    /// it: this app and the vault disagree.
    NotSignable,
    /// As [`KeyRefusal::NotServed`].
    NotServed,
    /// Any other refusal, by its code.
    Refused(String),
    /// The call never left.
    NotSent,
    /// The person may have been asked and have confirmed, but no readable
    /// signature came. The call is never repeated for them.
    Lost,
}

/// Reads the answer to [`sign`]: a signature in DER, not yet checked against
/// the registered key. Every signature has two forms that are both valid, and
/// the vault gives either; whoever verifies an answer takes only the one with
/// the low S, so it is brought to that form here, as the system's keys are.
pub fn read_signature(reply: Result<&[u8], &CallError>) -> Result<Vec<u8>, SignRefusal> {
    read_signatures(reply).map(|(signature, _)| signature)
}

/// [`read_signature`], with the one over the statement about the second key
/// where the call asked for that, too. An answer that lacks it still signs
/// the text.
pub fn read_signatures(
    reply: Result<&[u8], &CallError>,
) -> Result<(Vec<u8>, Option<Vec<u8>>), SignRefusal> {
    let value = answer(reply).map_err(|unanswered| match unanswered {
        Unanswered::Refused { code, .. } => match code.as_str() {
            "operator_declined" => SignRefusal::Declined,
            "operator_presence_unavailable" => SignRefusal::PresenceUnavailable,
            "store_error" => SignRefusal::StoreError,
            "account_password_missing" => SignRefusal::PasswordMissing,
            "approver_key_missing" => SignRefusal::KeyMissing,
            "text_not_signable" => SignRefusal::NotSignable,
            "not_found" => SignRefusal::NotServed,
            code if not_offered(code) => SignRefusal::NotServed,
            _ => SignRefusal::Refused(code),
        },
        Unanswered::NotSent => SignRefusal::NotSent,
        Unanswered::Lost => SignRefusal::Lost,
    })?;
    let member = |name: &str| {
        let text = value.get(name)?.as_str()?;
        low_s(&URL_SAFE_NO_PAD.decode(text).ok()?)
    };
    let signature = member("signature_b64url").ok_or(SignRefusal::Lost)?;
    Ok((signature, member("tap_signature_b64url")))
}

/// The P-256 signature `der` in the form with the low S; none when it isn't
/// one.
pub(crate) fn low_s(der: &[u8]) -> Option<Vec<u8>> {
    let signature = Signature::<NistP256>::from_der(der).ok()?;
    let low = signature.normalize_s().unwrap_or(signature);
    Some(low.to_der().as_bytes().to_vec())
}

pub(super) enum Unanswered {
    Refused {
        code: String,
        transient: bool,
        detail: Value,
    },
    NotSent,
    Lost,
}

/// The result inside an answer. A refusal stands in it as `error`; one that
/// the service gives before the vault runs, or for parameters nobody can
/// read, comes as the call's own error.
pub(super) fn answer(reply: Result<&[u8], &CallError>) -> Result<Value, Unanswered> {
    let bytes = match reply {
        Ok(bytes) => bytes,
        Err(CallError::Module(refusal)) => {
            return Err(Unanswered::Refused {
                code: refusal.code.clone(),
                transient: false,
                detail: refusal.detail.clone().unwrap_or(Value::Null),
            });
        }
        Err(error) if maybe_sent(error) => return Err(Unanswered::Lost),
        Err(_) => return Err(Unanswered::NotSent),
    };
    let value = result_or_bare(bytes).map_err(|_| Unanswered::Lost)?;
    let Some(error) = value.get("error") else {
        return Ok(value);
    };
    let Some(code) = error.get("code").and_then(Value::as_str) else {
        return Err(Unanswered::Lost);
    };
    Err(Unanswered::Refused {
        code: code.to_owned(),
        transient: error.get("class").and_then(Value::as_str) == Some("transient"),
        detail: error.get("detail").cloned().unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests;
