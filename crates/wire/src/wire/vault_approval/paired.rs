//! Prepare canonical vault envelopes from the device that Connected Devices
//! registered. These builders do not sign, authorize, or choose a route.

use super::{
    AccessEnvelope, Duration, Item, MOST_ITEMS, SecretUseEnvelope, Statement, is_fingerprint,
    statement_sha256,
};
use crate::wire::paired_approval::{canonical, registration::RegisteredFacts};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareError {
    InvalidDeviceFingerprint,
    InvalidTime,
    StatementCount,
    RepeatedStatement,
    InvalidStatementEncoding,
}

/// Holds the one encoding used for the signature, the digest that binds a
/// person's press to those bytes, and the request.
pub struct Envelope {
    canonical: String,
    /// The vault's operation that takes it.
    method: &'static str,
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

    /// The vault request that carries this envelope and its signature, without
    /// choosing a daemon connection or sending anything.
    pub fn request(&self, signature_der: &[u8]) -> Value {
        json!({
            "method": self.method,
            "params": {
                "envelope_b64url": self.base64url(),
                "signature_b64url": URL_SAFE_NO_PAD.encode(signature_der),
            },
        })
    }
}

/// The envelope that approves `statement`, a plugin's enrollment or its access
/// to the vault, for the device `facts` name.
pub fn prepare(
    statement: &Statement,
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
    let value = json!(AccessEnvelope {
        decision: "allow",
        device_fingerprint,
        issued_at_ms,
        request_id: &statement.request_id,
        statement_sha256: digest(statement)?,
        v: "ck-vault-access-envelope/v1",
    });
    let canonical = canonical::encode(&value).map_err(|_| PrepareError::InvalidTime)?;
    Ok(Envelope {
        canonical,
        method: "access.approve",
    })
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
        method: "secret.approve",
    })
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

fn digest(statement: &Statement) -> Result<String, PrepareError> {
    statement_sha256(&statement.statement_b64url)
        .map_err(|_| PrepareError::InvalidStatementEncoding)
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
