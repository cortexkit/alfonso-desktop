//! The second key: the Credential Vault here makes and keeps it, and signs an
//! everyday permission with it without asking the person
//! (`approver-tap-key-v1`). It counts on a computer once Connected Devices
//! there has it registered, which takes a statement about it that this
//! desktop's approval key signed, too (`tap-key-vectors-v1.0`).
//!
//! These are the requests and their replies only. When each may be made is
//! decided in [`crate::second_key`].

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::local::{LocalPlan, is_fingerprint};
use super::vault_kept::{Unanswered, answer};
use super::{Plan, safe_time};
use crate::wire::{Op, maybe_sent, not_offered, result_or_bare};

/// What a vault declares that keeps a second key. Without it no press is ever
/// enough by itself.
pub const CAPABILITY: &str = "approver-tap-key/v1";

/// Whether the vault that runs on this computer declares it.
pub fn served(catalog: &subc_client_rs::CatalogList) -> bool {
    crate::wire::provider_of(catalog, CAPABILITY)
        .is_ok_and(|module| module == Op::VaultApproverTapSign.module())
}

/// Asks which second key the vault keeps. Nobody is asked anything.
pub fn status() -> LocalPlan {
    LocalPlan::new(Op::VaultApproverTapKeyStatus, json!({}))
}

/// Has the vault make the second key, or take the one it has. Nobody is asked
/// anything: it counts nowhere until the approval key has signed for it.
pub fn create() -> LocalPlan {
    LocalPlan::new(Op::VaultApproverTapKeyCreate, json!({}))
}

/// Has the vault sign `input`, the text over one permission, with the second
/// key. The vault reads `record` and `payload` to know what it signs, and
/// refuses everything that isn't everyday.
pub(crate) fn sign(input: &[u8], record: &[u8], payload: &[u8]) -> LocalPlan {
    let params = json!({
        "input_b64url": URL_SAFE_NO_PAD.encode(input),
        "payload_b64url": URL_SAFE_NO_PAD.encode(payload),
        "statement_b64url": URL_SAFE_NO_PAD.encode(record),
    });
    LocalPlan::new(Op::VaultApproverTapSign, params)
}

/// The second key as the vault gives it, none of it checked yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub public: Box<[u8; 65]>,
    /// The statement about it, with its own signature over that. None until an
    /// approval key is registered on this computer.
    pub statement: Option<(Vec<u8>, Vec<u8>)>,
}

/// Why the vault said nothing of its second key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// It has no such call, or doesn't give it to this app.
    NotServed,
    /// Anything else: asked again later it may answer.
    Later,
}

/// Reads the answer to [`status`] or [`create`]; `Ok(None)` when the vault
/// keeps no second key.
pub fn read_held(reply: Result<&[u8], &CallError>) -> Result<Option<Held>, NoAnswer> {
    let value = answer(reply).map_err(|unanswered| match unanswered {
        Unanswered::Refused { code, .. } if code == "not_found" || not_offered(&code) => {
            NoAnswer::NotServed
        }
        _ => NoAnswer::Later,
    })?;
    let bytes = |member: &str| {
        let text = value.get(member)?.as_str()?;
        URL_SAFE_NO_PAD.decode(text).ok()
    };
    match value.get("state").and_then(Value::as_str) {
        Some("none") => Ok(None),
        Some("held") => {
            let public = bytes("public_key_b64url").and_then(|key| <[u8; 65]>::try_from(key).ok());
            Ok(Some(Held {
                public: Box::new(public.ok_or(NoAnswer::Later)?),
                statement: bytes("statement_b64url").zip(bytes("tap_key_signature_b64url")),
            }))
        }
        _ => Err(NoAnswer::Later),
    }
}

/// The three things that register a second key, the same on every computer.
/// None of them is secret.
#[derive(Clone, Copy, Debug)]
pub struct Parts<'a> {
    pub statement: &'a [u8],
    /// The approval key's signature over the statement.
    pub signature: &'a [u8],
    /// The second key's own.
    pub tap_key_signature: &'a [u8],
}

impl Parts<'_> {
    fn params(&self) -> Value {
        json!({
            "statement": URL_SAFE_NO_PAD.encode(self.statement),
            "signature": URL_SAFE_NO_PAD.encode(self.signature),
            "tap_key_signature": URL_SAFE_NO_PAD.encode(self.tap_key_signature),
        })
    }
}

/// Asks this computer's Connected Devices which second key it has registered.
pub fn status_here() -> LocalPlan {
    LocalPlan::new(Op::CallosumLocalTapKeyStatus, json!({}))
}

/// Registers the second key on this computer. Nobody is asked: the approval
/// key's signature is the person's yes.
pub fn register_here(parts: Parts<'_>) -> LocalPlan {
    LocalPlan::new(Op::CallosumLocalTapKeyRegister, parts.params())
}

/// [`status_here`] on the paired computer `fingerprint`.
pub fn status_there(fingerprint: &str) -> Plan {
    Plan::new(fingerprint, Op::CallosumTapKeyStatus, json!({}))
}

/// [`register_here`] on the paired computer `fingerprint`.
pub fn register_there(fingerprint: &str, parts: Parts<'_>) -> Plan {
    Plan::new(fingerprint, Op::CallosumTapKeyRegister, parts.params())
}

/// What Connected Devices on one computer has registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registered {
    /// The second key's fingerprint; none for no key.
    pub fingerprint: Option<String>,
    /// On a paired computer, the pairing it holds the key for.
    pub pairing_id: Option<String>,
}

/// Why a read or a registration of the second key came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// This computer holds no approval key of this desktop, or another one
    /// than the statement names. The approval key's own set-up mends that.
    ApprovalKey,
    /// The registration itself is wrong, there as anywhere.
    Registration,
    /// An older Connected Devices, or one that doesn't take it from this app.
    NotServed,
    /// It couldn't be done just now, and nothing changed.
    Later,
    /// It may have been done, but no answer says so.
    Lost,
}

/// Reads the answer to [`status_here`] or [`register_here`].
pub fn read_here(reply: Result<&[u8], &CallError>) -> Result<Registered, Refusal> {
    let value = registered(reply)?;
    let fingerprint = value.get("fingerprint").and_then(Value::as_str);
    match (value.get("registered"), fingerprint) {
        (Some(Value::Bool(true)), Some(own))
            if is_fingerprint(own)
                && value.get("registered_at_ms").and_then(safe_time).is_some() =>
        {
            Ok(Registered {
                fingerprint: Some(own.to_owned()),
                pairing_id: None,
            })
        }
        (Some(Value::Bool(false)), None) => Ok(Registered {
            fingerprint: None,
            pairing_id: None,
        }),
        _ => Err(Refusal::Lost),
    }
}

/// Reads the answer to [`status_there`] or [`register_there`].
pub fn read_there(reply: Result<&[u8], &CallError>) -> Result<Registered, Refusal> {
    let value = registered(reply)?;
    let fingerprint = value.get("fingerprint").and_then(Value::as_str);
    let pairing_id = value.get("pairing_id").and_then(Value::as_str);
    let pairing_id = pairing_id.map(str::to_owned);
    if pairing_id.is_none() {
        return Err(Refusal::Lost);
    }
    match (value.get("state").and_then(Value::as_str), fingerprint) {
        (Some("registered" | "already_registered" | "replaced"), Some(own))
            if is_fingerprint(own) =>
        {
            Ok(Registered {
                fingerprint: Some(own.to_owned()),
                pairing_id,
            })
        }
        (Some("none"), None) => Ok(Registered {
            fingerprint: None,
            pairing_id,
        }),
        _ => Err(Refusal::Lost),
    }
}

fn registered(reply: Result<&[u8], &CallError>) -> Result<Value, Refusal> {
    let bytes = match reply {
        Ok(bytes) => bytes,
        Err(CallError::Module(body)) => return Err(refused(&body.code, body.detail.as_ref())),
        Err(error) if maybe_sent(error) => return Err(Refusal::Lost),
        Err(_) => return Err(Refusal::Later),
    };
    let value = result_or_bare(bytes).map_err(|_| Refusal::Lost)?;
    let error = value.get("error");
    let error = error.or_else(|| value.get("code").map(|_| &value));
    match error {
        Some(error) => Err(refused(
            error["code"].as_str().unwrap_or_default(),
            error.get("detail"),
        )),
        None => Ok(value),
    }
}

/// This computer's codes are the paired ones after `fed_`.
fn refused(code: &str, detail: Option<&Value>) -> Refusal {
    if not_offered(code) {
        return Refusal::NotServed;
    }
    let reason = detail.and_then(|detail| detail["reason"].as_str());
    match (code.strip_prefix("fed_").unwrap_or(code), reason) {
        ("tap_key_refused", Some("no_approval_key" | "other_approval_key")) => Refusal::ApprovalKey,
        ("tap_key_refused" | "tap_key_invalid", _) => Refusal::Registration,
        ("operator_app_only" | "not_exposed", _) => Refusal::NotServed,
        _ => Refusal::Later,
    }
}

#[cfg(test)]
mod tests;
