//! Prepare canonical vault envelopes from the device that Connected Devices
//! registered. These builders do not sign, authorize, or choose a route.

use super::{
    AccessEnvelope, Duration, Item, MOST_ITEMS, ManifestEnvelope, SecretUseEnvelope, Statement,
    is_fingerprint, statement_sha256,
};
use crate::wire::paired_approval::{canonical, registration::RegisteredFacts};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

pub enum Form<'a> {
    SecretUse {
        statements: &'a [Statement],
        duration: Duration,
    },
    SecretDelete(&'a [Statement]),
    Manifest(&'a Statement),
    Access(&'a Statement),
    BrokerAction(&'a Statement),
    RecoveryPasskey {
        statement: &'a Statement,
        payload_sha256: &'a str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareError {
    InvalidDeviceFingerprint,
    InvalidTime,
    StatementCount,
    RepeatedStatement,
    InvalidStatementEncoding,
    InvalidPayloadDigest,
}

/// Holds the one encoding used for the signature, the digest that binds a
/// person's press to those bytes, and the request.
pub struct Envelope {
    canonical: String,
    request: Option<RequestKind>,
}

#[derive(Clone, Copy)]
enum RequestKind {
    Secret,
    Access,
    RecoveryPasskey,
}

/// The already encoded transport fields recorded for the passkey seal. The
/// caller supplies the corresponding digest to envelope preparation; neither
/// the seal nor its digest is derived by these wire builders.
pub struct PasskeyTransport<'a> {
    pub credential_id_b64url: &'a str,
    pub kem_ciphertext_b64url: &'a str,
    pub sealed_prf_b64url: &'a str,
}

impl Envelope {
    pub fn bytes(&self) -> &[u8] {
        self.canonical.as_bytes()
    }

    pub fn sha256(&self) -> [u8; 32] {
        Sha256::digest(self.bytes()).into()
    }

    pub fn base64url(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.bytes())
    }

    /// Encode a recorded vault request without choosing a daemon connection or
    /// sending anything. The recorded single permanent secret grant and access
    /// approval take just the envelope and signature.
    pub fn request(&self, signature_der: &[u8]) -> Option<Value> {
        let method = match self.request? {
            RequestKind::Secret => "secret.approve",
            RequestKind::Access => "access.approve",
            RequestKind::RecoveryPasskey => return None,
        };
        Some(json!({
            "method": method,
            "params": {
                "envelope_b64url": self.base64url(),
                "signature_b64url": URL_SAFE_NO_PAD.encode(signature_der),
            },
        }))
    }

    pub fn passkey_request(
        &self,
        signature_der: &[u8],
        transport: &PasskeyTransport<'_>,
    ) -> Option<Value> {
        if !matches!(self.request, Some(RequestKind::RecoveryPasskey)) {
            return None;
        }
        Some(json!({
            "method": "recovery.passkey_seal_phone",
            "params": {
                "credential_id_b64url": transport.credential_id_b64url,
                "envelope_b64url": self.base64url(),
                "kem_ciphertext_b64url": transport.kem_ciphertext_b64url,
                "sealed_prf_b64url": transport.sealed_prf_b64url,
                "signature_b64url": URL_SAFE_NO_PAD.encode(signature_der),
            },
        }))
    }
}

pub fn prepare(
    form: Form<'_>,
    facts: &RegisteredFacts,
    issued_at_ms: i64,
) -> Result<Envelope, PrepareError> {
    let device_fingerprint = facts.pairing.device_fingerprint.as_str();
    // A fingerprint of nothing but zeros has the right shape and names no
    // device.
    if !is_fingerprint(device_fingerprint) || device_fingerprint.bytes().all(|digit| digit == b'0')
    {
        return Err(PrepareError::InvalidDeviceFingerprint);
    }
    if !(0..=canonical::MAX_SAFE_INTEGER).contains(&issued_at_ms) {
        return Err(PrepareError::InvalidTime);
    }

    let (value, request) = match form {
        Form::SecretUse {
            statements,
            duration,
        } => (
            json!(SecretUseEnvelope {
                decision: "allow",
                device_fingerprint,
                duration: duration.as_str(),
                grant_expires_at_ms: duration.expires_at_ms(issued_at_ms),
                issued_at_ms,
                items: items(statements)?,
                v: "ck-secret-use-envelope/v1",
            }),
            // A single grant, permanent or for an hour, is recorded as a
            // signed request (`vault-app-approval-vectors-v1.1`).
            (statements.len() == 1 && matches!(duration, Duration::Permanent | Duration::Hour))
                .then_some(RequestKind::Secret),
        ),
        Form::SecretDelete(statements) => (
            json!(SecretUseEnvelope {
                decision: "delete",
                device_fingerprint,
                duration: "none",
                grant_expires_at_ms: super::delete_expires_at_ms(statements)
                    .ok_or(PrepareError::InvalidStatementEncoding)?,
                issued_at_ms,
                items: items(statements)?,
                v: "ck-secret-use-envelope/v1",
            }),
            None,
        ),
        Form::Manifest(statement) => (
            json!(ManifestEnvelope {
                decision: "allow",
                device_fingerprint,
                issued_at_ms,
                proposal_id: &statement.request_id,
                statement_sha256: digest(statement)?,
                v: "ck-manifest-binding-envelope/v1",
            }),
            None,
        ),
        Form::Access(statement) => (
            single(
                statement,
                device_fingerprint,
                issued_at_ms,
                "ck-vault-access-envelope/v1",
            )?,
            Some(RequestKind::Access),
        ),
        Form::BrokerAction(statement) => (
            single(
                statement,
                device_fingerprint,
                issued_at_ms,
                "ck-broker-action-envelope/v1",
            )?,
            None,
        ),
        Form::RecoveryPasskey {
            statement,
            payload_sha256,
        } => {
            if payload_sha256.len() != 64 || !payload_sha256.bytes().all(lower_hex) {
                return Err(PrepareError::InvalidPayloadDigest);
            }
            (
                json!({
                    "decision": "allow",
                    "device_fingerprint": device_fingerprint,
                    "issued_at_ms": issued_at_ms,
                    "payload_sha256": payload_sha256,
                    "request_id": statement.request_id,
                    "statement_sha256": digest(statement)?,
                    "v": "ck-vault-recovery-passkey-envelope/v1",
                }),
                Some(RequestKind::RecoveryPasskey),
            )
        }
    };
    let canonical = canonical::encode(&value).map_err(|_| PrepareError::InvalidTime)?;
    Ok(Envelope { canonical, request })
}

/// The envelope over an automation's requests to a vault whose permissions
/// hold on all computers. Such a vault knows a computer by its approval key,
/// so the envelope names `key_fingerprint` rather than the pairing.
pub(crate) fn prepare_shared(
    statements: &[Statement],
    key_fingerprint: &str,
    issued_at_ms: i64,
) -> Result<Envelope, PrepareError> {
    if key_fingerprint.len() != 64 || !key_fingerprint.bytes().all(lower_hex) {
        return Err(PrepareError::InvalidDeviceFingerprint);
    }
    if !(0..=canonical::MAX_SAFE_INTEGER).contains(&issued_at_ms) {
        return Err(PrepareError::InvalidTime);
    }
    // The one duration an automation's statements allow: this version.
    let duration = Duration::Version;
    let value = json!(SecretUseEnvelope {
        decision: "allow",
        device_fingerprint: key_fingerprint,
        duration: duration.as_str(),
        grant_expires_at_ms: duration.expires_at_ms(issued_at_ms),
        issued_at_ms,
        items: items(statements)?,
        v: "ck-secret-use-envelope/v1",
    });
    let canonical = canonical::encode(&value).map_err(|_| PrepareError::InvalidTime)?;
    Ok(Envelope {
        canonical,
        request: Some(RequestKind::Secret),
    })
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

fn digest(statement: &Statement) -> Result<String, PrepareError> {
    statement_sha256(&statement.statement_b64url)
        .map_err(|_| PrepareError::InvalidStatementEncoding)
}

fn single(
    statement: &Statement,
    device_fingerprint: &str,
    issued_at_ms: i64,
    v: &'static str,
) -> Result<Value, PrepareError> {
    Ok(json!(AccessEnvelope {
        decision: "allow",
        device_fingerprint,
        issued_at_ms,
        request_id: &statement.request_id,
        statement_sha256: digest(statement)?,
        v,
    }))
}

fn items(statements: &[Statement]) -> Result<Vec<Item<'_>>, PrepareError> {
    if statements.is_empty() || statements.len() > MOST_ITEMS {
        return Err(PrepareError::StatementCount);
    }
    let mut items = Vec::with_capacity(statements.len());
    for statement in statements {
        if items
            .iter()
            .any(|item: &Item| item.request_id == statement.request_id)
        {
            return Err(PrepareError::RepeatedStatement);
        }
        items.push(Item {
            request_id: &statement.request_id,
            statement_sha256: digest(statement)?,
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests;
