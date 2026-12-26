//! Registration of this desktop's approval key with Connected Devices on this
//! computer itself, which lets the desktop approve requests from it. These
//! calls name no computer: they go over this computer's own connection, never
//! over a pairing. Replies are bare objects, and a refusal reads with
//! [`ConfirmRefusal`] as a paired confirmation's does
//! (`local-approval-key-v1.3`).

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use subc_client_rs::CallOptions;

use super::{
    ReplyError, WrongComputer,
    registration::{ApprovalPublicKey, BuildError, ConfirmRefusal, ConfirmationToken, RemoveReply},
    reply_or_error, safe_time,
};
use crate::wire::{Op, call_options, confirmation_options, conn::Conn};

/// A request for this computer's own Connected Devices. Like a paired
/// [`super::Plan`], it may contain a confirmation token, so it is not
/// printable.
pub struct LocalPlan {
    op: Op,
    params: Value,
}

impl LocalPlan {
    pub(super) fn new(op: Op, params: Value) -> Self {
        Self { op, params }
    }

    /// The request over this computer's own connection. A paired link would
    /// reach another computer's registration, so it gets none.
    pub fn for_connection(&self, conn: &Conn) -> Result<(Op, &Value), WrongComputer> {
        self.for_fingerprint(conn.paired_fingerprint())
    }

    /// How long the answer may take: a signature waits for the person, and so
    /// does letting this app use a key to approve here.
    pub fn options(&self) -> CallOptions {
        match self.op {
            Op::VaultApproverSign | Op::CallosumLocalApprovalKeyRegister => confirmation_options(),
            _ => call_options(),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test_connection(&self, paired: Option<&str>) -> Result<(Op, &Value), WrongComputer> {
        self.for_fingerprint(paired)
    }

    fn for_fingerprint(
        &self,
        paired_fingerprint: Option<&str>,
    ) -> Result<(Op, &Value), WrongComputer> {
        paired_fingerprint
            .is_none()
            .then_some((self.op, &self.params))
            .ok_or(WrongComputer)
    }
}

/// Read this computer's registration, with the empty params recorded.
pub fn local_approval_key_status() -> LocalPlan {
    LocalPlan::new(Op::CallosumLocalApprovalKeyStatus, json!({}))
}

/// Register `approval_key` as the key this desktop approves this computer's
/// requests with. The key travels as URL-safe base64 without padding, unlike
/// the standard base64 of a paired confirmation. Only a typed-confirmation
/// retry carries a token.
pub fn local_approval_key_register(
    approval_key: ApprovalPublicKey<'_>,
    confirm: Option<&ConfirmationToken>,
) -> Result<LocalPlan, BuildError> {
    let mut params = json!({
        "public_key_b64url": URL_SAFE_NO_PAD.encode(approval_key.checked_bytes()?),
    });
    if let Some(token) = confirm {
        params["confirm"] = json!(token.0);
    }
    Ok(LocalPlan::new(Op::CallosumLocalApprovalKeyRegister, params))
}

/// Remove this computer's registration of this desktop's key. It deletes no
/// key from the desktop's own store. Empty params, and no confirmation step is
/// recorded for it.
pub fn local_approval_key_remove() -> LocalPlan {
    LocalPlan::new(Op::CallosumLocalApprovalKeyRemove, json!({}))
}

/// Tell this computer's Credential Vault that `approval_key` is this
/// desktop's key here. The vault verifies with it what the person approved,
/// and learns it from this app alone: it takes only the key that Connected
/// Devices names for this computer, asks the person nothing, and answers a
/// repeat like the first.
pub fn vault_key_register(approval_key: ApprovalPublicKey<'_>) -> Result<LocalPlan, BuildError> {
    let params = json!({
        "public_key_b64url": URL_SAFE_NO_PAD.encode(approval_key.checked_bytes()?),
    });
    Ok(LocalPlan::new(Op::VaultDesktopKeyRegister, params))
}

/// Tell this computer's Credential Vault that this desktop has no key here.
pub fn vault_key_remove() -> LocalPlan {
    LocalPlan::new(Op::VaultDesktopKeyRemove, json!({}))
}

/// What the vault said to [`vault_key_register`] or [`vault_key_remove`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultKeyReply {
    /// It holds what it was told.
    Told,
    /// It couldn't look just now, or didn't answer.
    Later(String),
    /// It has no such operation: an older vault, which learns whether an
    /// answer may be trusted another way. A newer one may take its place, so
    /// it is told again later.
    NotOffered(String),
    /// Asking again on this connection changes nothing.
    Refused(String),
}

impl VaultKeyReply {
    /// Reads the answer as the connection gave it.
    pub fn of(reply: Result<&[u8], &subc_client_rs::CallError>) -> Self {
        let bytes = match reply {
            Ok(bytes) => bytes,
            Err(subc_client_rs::CallError::Module(refusal))
                if matches!(refusal.code.as_str(), "not_found" | "invalid_params") =>
            {
                return Self::Refused(refusal.code.clone());
            }
            Err(subc_client_rs::CallError::Module(refusal))
                if crate::wire::not_offered(&refusal.code) =>
            {
                return Self::NotOffered(refusal.code.clone());
            }
            Err(error) => return Self::Later(error.to_string()),
        };
        let Ok(value) = crate::wire::result_or_bare(bytes) else {
            return Self::Refused("unreadable".into());
        };
        if let Some(error) = value.get("error") {
            let code = error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("unnamed")
                .to_owned();
            return if crate::wire::not_offered(&code) {
                Self::NotOffered(code)
            } else if error.get("class").and_then(Value::as_str) == Some("transient") {
                Self::Later(code)
            } else {
                Self::Refused(code)
            };
        }
        match value.get("state").and_then(Value::as_str) {
            Some("registered" | "none") => Self::Told,
            _ => Self::Refused("unreadable".into()),
        }
    }
}

/// This computer's registration of the desktop's approval key, as a reply
/// names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRegistration {
    /// Lower-case hex SHA-256 of the registered public key's bytes.
    pub fingerprint: String,
    /// When the key was registered, in milliseconds since the Unix epoch by
    /// this computer's clock.
    pub registered_at_ms: u64,
    /// This computer as a signed statement about it names it
    /// ([`own_computer`]); none when the reply doesn't say.
    pub computer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalStatus {
    Registered(LocalRegistration),
    /// No key is registered: `registered: false` with neither a fingerprint
    /// nor a time.
    Absent {
        /// As [`LocalRegistration::computer`]: a status says it whether or
        /// not a key is registered.
        computer: Option<String>,
    },
}

impl LocalStatus {
    /// This computer as the reply names it, for a signed statement.
    pub fn computer(&self) -> Option<&str> {
        match self {
            Self::Registered(registration) => registration.computer.as_deref(),
            Self::Absent { computer } => computer.as_deref(),
        }
    }
}

/// The member of a status reply that names this computer: its static public
/// key, 64 lower-case hex digits, which a statement signed for this computer
/// must carry. Connected Devices from before the member leaves it out.
const COMPUTER: &str = "computer";

/// [`COMPUTER`] as the reply gives it; none when it is missing or isn't a
/// key. That only keeps this app from signing for this computer: the
/// registration itself reads as before.
fn own_computer(value: &Value) -> Option<String> {
    value
        .get(COMPUTER)
        .and_then(Value::as_str)
        .filter(|text| is_fingerprint(text))
        .map(str::to_owned)
}

pub fn decode_local_status(bytes: &[u8]) -> Result<LocalStatus, ReplyError<ConfirmRefusal>> {
    let value = reply_or_error(bytes, ConfirmRefusal::in_reply)?;
    match value.get("registered") {
        Some(Value::Bool(true)) => registration(&value).map(LocalStatus::Registered),
        // A reply that says no key is registered and still names a key or a
        // time contradicts itself, so it proves no absence.
        Some(Value::Bool(false))
            if value.get("fingerprint").is_none() && value.get("registered_at_ms").is_none() =>
        {
            Ok(LocalStatus::Absent {
                computer: own_computer(&value),
            })
        }
        _ => Err(ReplyError::Malformed),
    }
}

/// A registration answers with the status it leaves. A first registration, a
/// repeat of it and a replacement all answer the same way.
pub fn decode_local_register(
    bytes: &[u8],
) -> Result<LocalRegistration, ReplyError<ConfirmRefusal>> {
    let value = reply_or_error(bytes, ConfirmRefusal::in_reply)?;
    match value.get("registered") {
        Some(Value::Bool(true)) => registration(&value),
        _ => Err(ReplyError::Malformed),
    }
}

/// `removed: true` reports that the registration was removed, and
/// `removed: false` that none was registered to remove. Neither proves that
/// none is registered now; only a later status read does.
pub fn decode_local_remove(bytes: &[u8]) -> Result<RemoveReply, ReplyError<ConfirmRefusal>> {
    let value = reply_or_error(bytes, ConfirmRefusal::in_reply)?;
    match value.get("removed") {
        Some(Value::Bool(true)) => Ok(RemoveReply::Removed),
        Some(Value::Bool(false)) => Ok(RemoveReply::None),
        _ => Err(ReplyError::Malformed),
    }
}

/// A registered reply counts only with both its fingerprint and a valid time.
fn registration(value: &Value) -> Result<LocalRegistration, ReplyError<ConfirmRefusal>> {
    let fingerprint = value
        .get("fingerprint")
        .and_then(Value::as_str)
        .filter(|text| is_fingerprint(text));
    let registered_at_ms = value.get("registered_at_ms").and_then(safe_time);
    match (fingerprint, registered_at_ms) {
        (Some(fingerprint), Some(registered_at_ms)) => Ok(LocalRegistration {
            fingerprint: fingerprint.into(),
            registered_at_ms,
            computer: own_computer(value),
        }),
        _ => Err(ReplyError::Malformed),
    }
}

/// An approval fingerprint is always 64 lower-case hex digits, so anything
/// else can never match this desktop's key. A computer's static public key
/// is written the same way.
pub(super) fn is_fingerprint(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
