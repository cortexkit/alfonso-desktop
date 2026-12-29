use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::fleet_secret_card::{Refusal, grant_expires_at_ms};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{SecretUse, fleet_statement};

pub(super) struct Envelope {
    bytes: Vec<u8>,
    digest: String,
}

impl Envelope {
    /// Builds the signed route's envelope from exactly one original fleet
    /// statement. Card, route and registration checks belong to the review;
    /// recorded statement bytes alone never authorize an answer.
    pub(super) fn issue(
        items: &[(&str, &str)],
        duration: Duration,
        fingerprint: &str,
        issued_at_ms: i64,
    ) -> Result<Self, Refusal> {
        let [(request_id, encoded)] = items else {
            return Err(Refusal::Unreadable);
        };
        let statement = fleet_statement(encoded).map_err(|_| Refusal::Unreadable)?;
        if statement.request_id != *request_id {
            return Err(Refusal::Unreadable);
        }
        if !lower_hex(fingerprint, 64) {
            return Err(Refusal::Readiness);
        }
        if !statement.durations.contains(&duration)
            || !matches!(
                duration,
                Duration::Once | Duration::Hour | Duration::Session
            )
            || matches!(statement.use_, SecretUse::Local(_)) && duration != Duration::Once
        {
            return Err(Refusal::Duration);
        }
        if issued_at_ms >= statement.request_expires_at_ms {
            return Err(Refusal::Deadline);
        }
        let grant_expires_at_ms =
            grant_expires_at_ms(issued_at_ms, duration).ok_or(Refusal::Deadline)?;
        let statement = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| Refusal::Unreadable)?;
        let value = json!({
            "v": "ck-secret-use-envelope/v1",
            "decision": "allow",
            "duration": duration.as_str(),
            "device_fingerprint": fingerprint,
            "issued_at_ms": issued_at_ms,
            "grant_expires_at_ms": grant_expires_at_ms,
            "items": [{
                "request_id": request_id,
                "statement_sha256": hex::encode(Sha256::digest(&statement)),
            }],
        });
        let bytes = cingulate_grant::canonicalize(
            &serde_json::to_vec(&value).map_err(|_| Refusal::Unreadable)?,
        )
        .map_err(|_| Refusal::Unreadable)?;
        let digest = hex::encode(Sha256::digest(&bytes));
        Ok(Self { bytes, digest })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn digest(&self) -> &str {
        &self.digest
    }
}

pub(super) fn lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
