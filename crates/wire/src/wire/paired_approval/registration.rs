//! Registration with Callosum on this computer, then with the paired vault.

use std::fmt;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::{Op, PairingFacts, Plan, ReplyError, reply, reply_or_error, safe_time};
use crate::wire::operator_confirmation;

/// A public key exported by the system's approval-key store.
pub enum ApprovalPublicKey<'a> {
    P256(&'a [u8; 65]),
    Rsa(&'a [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    NotWindowsRsaSpki,
    NotUncompressedSec1,
}

impl<'a> ApprovalPublicKey<'a> {
    pub(super) fn checked_bytes(self) -> Result<&'a [u8], BuildError> {
        match self {
            Self::P256(key) if key[0] == 4 => Ok(key),
            Self::P256(_) => Err(BuildError::NotUncompressedSec1),
            Self::Rsa(key) => Ok(windows_rsa_spki(key)?),
        }
    }
}

// The two producers accept the Windows key as SPKI, not the inner PKCS#1 key.
// With a 2048-bit modulus and exponent 65537, only the modulus bytes vary.
pub(crate) fn windows_rsa_spki(bytes: &[u8]) -> Result<&[u8; 294], BuildError> {
    const HEADER: &[u8] = &[
        0x30, 0x82, 0x01, 0x22, // SPKI sequence
        0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05,
        0x00, // rsaEncryption with NULL parameters
        0x03, 0x82, 0x01, 0x0f, 0x00, // bit string with no unused bits
        0x30, 0x82, 0x01, 0x0a, // PKCS#1 sequence
        0x02, 0x82, 0x01, 0x01, 0x00, // positive modulus with a sign byte
    ];
    const EXPONENT: &[u8] = &[0x02, 0x03, 0x01, 0x00, 0x01];
    let spki: &[u8; 294] = bytes
        .try_into()
        .map_err(|_| BuildError::NotWindowsRsaSpki)?;
    if spki.starts_with(HEADER)
        && spki.ends_with(EXPONENT)
        && spki[HEADER.len()] & 0x80 != 0
        && spki[spki.len() - EXPONENT.len() - 1] & 1 != 0
    {
        Ok(spki)
    } else {
        Err(BuildError::NotWindowsRsaSpki)
    }
}

/// The daemon binds this token to one confirmation and discards it after use.
#[derive(PartialEq, Eq)]
pub struct ConfirmationToken(pub(super) String);

impl fmt::Debug for ConfirmationToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConfirmationToken([redacted])")
    }
}

/// `computer` names the far computer by its transport fingerprint; the reply
/// instead names its static key. Only a typed-confirmation retry carries a token.
/// `desktop-approver-v2.6` records both key forms and the typed retry;
/// `desktop-approver-v2.0` records the same RSA SPKI in the daemon's vouch.
pub fn approval_key_confirm(
    fingerprint: &str,
    device_key: &[u8; 32],
    approval_key: ApprovalPublicKey<'_>,
    confirm: Option<&ConfirmationToken>,
) -> Result<Plan, BuildError> {
    let mut params = json!({
        "computer": fingerprint,
        "device_key": hex::encode(device_key),
        "approval_key": STANDARD.encode(approval_key.checked_bytes()?),
    });
    if let Some(token) = confirm {
        params["confirm"] = json!(token.0);
    }
    Ok(Plan::new(
        fingerprint,
        Op::CallosumApprovalKeyConfirm,
        params,
    ))
}

/// The same request on the person's yes to the pairing with that computer in
/// window `window`, whose question named this key too: it asks nothing, or is
/// refused as stale. Its recorded requests are in
/// `fixtures/computer-pairing-ops-v12`.
pub fn approval_key_confirm_in(
    window: u64,
    fingerprint: &str,
    device_key: &[u8; 32],
    approval_key: ApprovalPublicKey<'_>,
) -> Result<Plan, BuildError> {
    let params = json!({
        "approval_key": STANDARD.encode(approval_key.checked_bytes()?),
        "computer": fingerprint,
        "device_key": hex::encode(device_key),
        "window_id": window,
    });
    Ok(Plan::new(
        fingerprint,
        Op::CallosumApprovalKeyConfirm,
        params,
    ))
}

/// Read status with the empty params recorded in `desktop-approver-v2.6`.
pub fn consent_key_status(fingerprint: &str) -> Plan {
    Plan::new(fingerprint, Op::CallosumConsentKeyStatus, json!({}))
}

/// Remove this desktop's own key from the paired computer, over the same
/// route as [`consent_key_status`]. Connected Devices removes only the
/// calling device's key and never asks the person, because it only narrows
/// what this desktop may do. Empty params; it answers `{"state":"removed"}`
/// or `{"state":"none"}`, bare (`desktop-approver-v2.2`).
pub fn consent_key_remove(fingerprint: &str) -> Plan {
    Plan::new(fingerprint, Op::CallosumConsentKeyRemove, json!({}))
}

/// What a removal answered, from [`consent_key_remove`] on a paired computer or
/// [`super::local::local_approval_key_remove`] on this one: the key was
/// removed, or there was none to remove. Both answers report that the computer
/// holds no key for this desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveReply {
    Removed,
    None,
}

/// A refused removal names only its code; no sample set records one yet.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RemoveRefusal(pub String);

pub fn decode_remove(bytes: &[u8]) -> Result<RemoveReply, ReplyError<RemoveRefusal>> {
    let value = reply(bytes, |code, _| Ok(RemoveRefusal(code.into())))?;
    match value["state"].as_str() {
        Some("removed") => Ok(RemoveReply::Removed),
        Some("none") => Ok(RemoveReply::None),
        _ => Err(ReplyError::Malformed),
    }
}

/// `vault-app-approval-vectors-v2` records the RSA registration with the
/// complete SPKI encoded as hex, rather than only the inner RSA key.
pub fn phone_keys_register(
    fingerprint: &str,
    deposit_key: &[u8; 32],
    approval_key: ApprovalPublicKey<'_>,
) -> Result<Plan, BuildError> {
    Ok(Plan::new(
        fingerprint,
        Op::VaultPhoneKeysRegister,
        json!({
            "deposit_pub": hex::encode(deposit_key),
            "approval_pub": hex::encode(approval_key.checked_bytes()?),
        }),
    ))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RegisteredFacts {
    #[serde(flatten)]
    pub pairing: PairingFacts,
    #[serde(rename = "fingerprint")]
    pub approval_key_fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmReply {
    Registered(RegisteredFacts),
    AlreadyRegistered(RegisteredFacts),
    Replaced(RegisteredFacts),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum VouchRefusal {
    NotAllowed,
    NotPaired,
    BadKey,
    KeyTypeUnsupported,
    Unknown(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfirmRefusal {
    AppOnly,
    NotEnrolled,
    NotPaired,
    PeerUnreachable {
        retryable: Option<bool>,
    },
    BadRequest,
    Busy,
    ConfirmationRefused,
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// the refusal's code, Connected Devices' own sentence saying why, and
    /// whether the person was asked and said no.
    Unconfirmed {
        code: String,
        sentence: String,
        declined: bool,
    },
    VouchRefused(VouchRefusal),
    TypedConfirmationRequired {
        token: ConfirmationToken,
        summary: String,
    },
    ConfirmationStale,
    OutcomeUnknown,
    Unknown(String),
}

impl ConfirmRefusal {
    pub fn from_error(error: &ErrorBody) -> Result<Self, ReplyError<Self>> {
        Self::decode(&error.code, &error.message, error.detail.as_ref())
    }

    /// A refusal inside a reply's body, for [`reply_or_error`].
    pub(super) fn in_reply(code: &str, error: &Value) -> Result<Self, ReplyError<Self>> {
        let message = error["message"].as_str().unwrap_or_default();
        Self::decode(code, message, error.get("detail"))
    }

    fn decode(code: &str, message: &str, detail: Option<&Value>) -> Result<Self, ReplyError<Self>> {
        if let Some(sentence) = operator_confirmation::sentence_of(code, message, detail) {
            return Ok(Self::Unconfirmed {
                code: code.into(),
                sentence,
                declined: operator_confirmation::declined(code, detail),
            });
        }
        let detail = detail.unwrap_or(&Value::Null);
        Ok(match code {
            "fed_operator_app_only" => Self::AppOnly,
            "fed_not_enrolled" => Self::NotEnrolled,
            "fed_not_paired" => Self::NotPaired,
            "fed_peer_unreachable" => Self::PeerUnreachable {
                retryable: detail["retryable"].as_bool(),
            },
            "fed_bad_request" => Self::BadRequest,
            "fed_busy" => Self::Busy,
            "fed_operator_confirmation_refused" => Self::ConfirmationRefused,
            "fed_approval_key_refused" => Self::VouchRefused(match detail["reason"].as_str() {
                Some("not_allowed") => VouchRefusal::NotAllowed,
                Some("not_paired") => VouchRefusal::NotPaired,
                Some("bad_key") => VouchRefusal::BadKey,
                Some("key_type_unsupported") => VouchRefusal::KeyTypeUnsupported,
                Some(other) => VouchRefusal::Unknown(other.into()),
                None => return Err(ReplyError::Malformed),
            }),
            "fed_operator_typed_confirmation_required" => Self::TypedConfirmationRequired {
                token: ConfirmationToken(
                    detail["confirm"]
                        .as_str()
                        .filter(|text| !text.is_empty())
                        .ok_or(ReplyError::Malformed)?
                        .into(),
                ),
                summary: detail["summary"]
                    .as_str()
                    .ok_or(ReplyError::Malformed)?
                    .into(),
            },
            "fed_operator_confirmation_stale" => Self::ConfirmationStale,
            "fed_outcome_unknown" => Self::OutcomeUnknown,
            other => Self::Unknown(other.into()),
        })
    }
}

pub fn decode_confirm(bytes: &[u8]) -> Result<ConfirmReply, ReplyError<ConfirmRefusal>> {
    let value = reply_or_error(bytes, ConfirmRefusal::in_reply)?;
    let status = match value["state"].as_str() {
        Some("registered") => ConfirmReply::Registered,
        Some("already_registered") => ConfirmReply::AlreadyRegistered,
        Some("replaced") => ConfirmReply::Replaced,
        _ => return Err(ReplyError::Malformed),
    };
    serde_json::from_value(value)
        .map(status)
        .map_err(|_| ReplyError::Malformed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusReply {
    Registered(RegisteredFacts),
    /// With no key, Callosum still reports the pairing facts, as in
    /// `desktop-approver-v2.6`'s `consent_key_status.none`.
    None(PairingFacts),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum StatusRefusal {
    NotExposed,
    /// `fed_not_exposed` carrying `detail.reason` `"vault_hold"`.
    VaultHeld,
    Invalid,
    Unavailable,
    Unknown(String),
}

impl StatusRefusal {
    pub fn from_code(code: &str) -> Self {
        match code {
            "fed_not_exposed" => Self::NotExposed,
            "consent_key_invalid" => Self::Invalid,
            "consent_key_unavailable" => Self::Unavailable,
            other => Self::Unknown(other.into()),
        }
    }

    /// Reads the reason in `detail` beside `code`: only `detail.reason`
    /// `"vault_hold"` makes a hold, while `fed_not_exposed` without it stays
    /// [`StatusRefusal::NotExposed`] as on an older computer.
    pub fn from_error(code: &str, detail: Option<&Value>) -> Self {
        if crate::wire::vault_hold_refusal(code, detail) {
            Self::VaultHeld
        } else {
            Self::from_code(code)
        }
    }
}

pub fn decode_status(bytes: &[u8]) -> Result<StatusReply, ReplyError<StatusRefusal>> {
    decode_status_observation(bytes).map(|observation| observation.reply)
}

/// Whether the paired computer counts this desktop's registered key for
/// permission approvals, from the `fleet_records` and `fleet_since_ms` that
/// Connected Devices reports beside a registration (`config-consent-v6.1`).
/// It is only ever a fresh observation, so it stays out of the saved
/// [`RegisteredFacts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    /// `fleet_records: true` with a valid start time, in milliseconds since
    /// the Unix epoch by the paired computer's clock.
    Eligible { since_ms: u64 },
    /// `fleet_records: false` with an explicit null start time: the computer
    /// that vouched for the key lost its permission to confirm desktops, and
    /// the same key may be vouched for again.
    Lost,
    /// Any other shape: a field left out, the two fields contradicting each
    /// other, a value of the wrong type or a time out of range. The
    /// registration still stands for other approvals but proves nothing about
    /// permissions. A reply with no registration carries this too.
    Unverified,
}

/// A status reply with the permission eligibility read beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusObservation {
    pub reply: StatusReply,
    pub eligibility: Eligibility,
}

/// Read status as [`decode_status`] does, keeping the eligibility fields too.
/// No combination of those fields makes an otherwise valid reply malformed.
pub fn decode_status_observation(
    bytes: &[u8],
) -> Result<StatusObservation, ReplyError<StatusRefusal>> {
    let value = reply(bytes, |code, detail| {
        Ok(StatusRefusal::from_error(code, detail))
    })?;
    let (reply, eligibility) = match value["state"].as_str() {
        Some("registered") => {
            let eligibility = eligibility(&value);
            (
                serde_json::from_value(value).map(StatusReply::Registered),
                eligibility,
            )
        }
        Some("none") if value.get("fingerprint").is_none() => (
            serde_json::from_value(value).map(StatusReply::None),
            Eligibility::Unverified,
        ),
        _ => return Err(ReplyError::Malformed),
    };
    Ok(StatusObservation {
        reply: reply.map_err(|_| ReplyError::Malformed)?,
        eligibility,
    })
}

/// Each field may be left out (`None`), sent as null or sent with a value;
/// only the two shapes Connected Devices gives a meaning count.
fn eligibility(status: &Value) -> Eligibility {
    match (status.get("fleet_records"), status.get("fleet_since_ms")) {
        (Some(Value::Bool(true)), Some(since)) => safe_time(since)
            .map_or(Eligibility::Unverified, |since_ms| Eligibility::Eligible {
                since_ms,
            }),
        (Some(Value::Bool(false)), Some(Value::Null)) => Eligibility::Lost,
        _ => Eligibility::Unverified,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneKeysReply {
    Stored,
    /// An idempotent retry according to the registration contract; not sample-proven.
    AlreadyStored,
    /// The vault held another key for this desktop that Connected Devices no
    /// longer proves, and took the new, proven one in its place: what a set
    /// up after Turn off gets (`vault-app-approval-vectors-v1.2`).
    Replaced,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PhoneKeysRefusal {
    NotFound,
    ApprovalKeyUnproven,
    PhoneKeyConflict,
    PhoneNotRegistered,
    InvalidParams,
    OutcomeUnknown,
    /// `fed_not_exposed` without `detail.reason`: an older computer sends this
    /// for a held vault (`desktop-approver-v2.1` records it for `secret.list`),
    /// so the code alone does not prove a hold.
    NotExposed,
    /// `fed_not_exposed` with `detail.reason` `"vault_hold"`
    /// (`desktop-approver-v2.6` records it for `secret.list`): Connected
    /// Devices says a person there has not allowed this device the vault.
    VaultHeld,
    Unknown(String),
}

impl PhoneKeysRefusal {
    pub fn from_code(code: &str) -> Self {
        match code {
            "not_found" => Self::NotFound,
            "approval_key_unproven" => Self::ApprovalKeyUnproven,
            "phone_key_conflict" => Self::PhoneKeyConflict,
            "phone_not_registered" => Self::PhoneNotRegistered,
            "invalid_params" => Self::InvalidParams,
            "fed_outcome_unknown" => Self::OutcomeUnknown,
            "fed_not_exposed" => Self::NotExposed,
            other => Self::Unknown(other.into()),
        }
    }

    /// Reads the reason in `detail` beside `code`: only `detail.reason`
    /// `"vault_hold"` proves a hold, while `fed_not_exposed` without it stays
    /// [`PhoneKeysRefusal::NotExposed`].
    pub fn from_error(code: &str, detail: Option<&Value>) -> Self {
        if crate::wire::vault_hold_refusal(code, detail) {
            Self::VaultHeld
        } else {
            Self::from_code(code)
        }
    }
}

pub fn decode_phone_keys(bytes: &[u8]) -> Result<PhoneKeysReply, ReplyError<PhoneKeysRefusal>> {
    let value = reply(bytes, |code, detail| {
        Ok(PhoneKeysRefusal::from_error(code, detail))
    })?;
    match value["status"].as_str() {
        Some("stored") => Ok(PhoneKeysReply::Stored),
        Some("already_stored") => Ok(PhoneKeysReply::AlreadyStored),
        Some("replaced") => Ok(PhoneKeysReply::Replaced),
        _ => Err(ReplyError::Malformed),
    }
}
