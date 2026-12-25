use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fleet_records::{Record, Signer, signing_input};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use subc_control::config::{ConfigFleetPlan, FLEET_LAYER};

use super::{
    PlanChainError, RecordKey, StatusEvidence, lower_hex, subjects::subject_key,
    unique_json::UniqueJson,
};
use crate::wire::settings::{Edit, EditAction};

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
const MAX_PAYLOAD_CONTAINERS: usize = 127;

/// The local approval registration frozen for the edit. The review tracks
/// the computer and its connection separately from the service issuer.
pub struct PlanBinding<'a> {
    pub registered_at_ms: u64,
    pub signer_fingerprint: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlanError {
    InvalidEdit,
    RecordEncoding,
    RecordFormat,
    Projection,
    Subject,
    StatusSubject,
    Issuer,
    FleetId,
    IssueTime,
    Chain(PlanChainError),
    SignerFingerprint,
    PayloadEncoding,
    PayloadTooLarge,
    PayloadJson,
    InvalidIntent,
    PayloadMismatch,
    PayloadDigest,
}

/// Checked but unsigned material. Validation does not authorize dispatch.
pub struct ValidatedPlan {
    record_key: RecordKey,
    record_b64url: String,
    payload_b64url: String,
    signing_message: Vec<u8>,
}

impl ValidatedPlan {
    pub fn validate(
        plan: ConfigFleetPlan,
        edit: &Edit,
        status: &StatusEvidence,
        binding: PlanBinding<'_>,
    ) -> Result<Self, PlanError> {
        if edit.layer != FLEET_LAYER
            || edit.project_id.is_some()
            || edit.workspace_id.is_some()
            || edit.module_id.is_empty()
            || !edit.path.starts_with('/')
        {
            return Err(PlanError::InvalidEdit);
        }
        let expected_key = subject_key(&edit.module_id, &edit.path);
        if !status.matches_subject_key(&expected_key) {
            return Err(PlanError::StatusSubject);
        }

        let bytes = URL_SAFE_NO_PAD
            .decode(&plan.record_b64url)
            .map_err(|_| PlanError::RecordEncoding)?;
        let record = Record::decode(&bytes).map_err(|_| PlanError::RecordFormat)?;
        let Record::Setting(setting) = &record else {
            return Err(PlanError::RecordFormat);
        };
        if serde_json::to_value(&record).map_err(|_| PlanError::Projection)? != plan.record {
            return Err(PlanError::Projection);
        }
        if setting.subject.guard != edit.module_id
            || setting.subject.key != edit.path
            || plan.subject_key != expected_key
        {
            return Err(PlanError::Subject);
        }
        // The daemon issues a setting even when the target is every computer.
        // A device id here is not evidence that the daemon made this plan.
        if setting.issuer != "subc" {
            return Err(PlanError::Issuer);
        }
        if setting.fleet_id.trim().is_empty() {
            return Err(PlanError::FleetId);
        }
        if !(1..=MAX_SAFE_INTEGER).contains(&setting.issued_at_ms)
            || setting.issued_at_ms < binding.registered_at_ms
        {
            return Err(PlanError::IssueTime);
        }
        if !(1..=MAX_SAFE_INTEGER).contains(&setting.generation) {
            return Err(PlanError::Chain(PlanChainError::InvalidGeneration));
        }
        status
            .check_plan(
                &setting.id,
                setting.generation,
                setting.supersedes.as_deref(),
            )
            .map_err(PlanError::Chain)?;

        check_payload(&plan.payload_b64url, &edit.action, &setting.value_digest)?;
        if !lower_hex(binding.signer_fingerprint, 64) {
            return Err(PlanError::SignerFingerprint);
        }
        let signer = Signer::Device {
            fingerprint: binding.signer_fingerprint.into(),
        };
        let record_key =
            RecordKey::new(&setting.id, sha256(&bytes)).map_err(|_| PlanError::RecordFormat)?;
        Ok(Self {
            record_key,
            record_b64url: plan.record_b64url,
            payload_b64url: plan.payload_b64url,
            signing_message: signing_input(&record, &signer),
        })
    }

    pub fn record_key(&self) -> &RecordKey {
        &self.record_key
    }

    pub fn record_b64url(&self) -> &str {
        &self.record_b64url
    }

    pub fn payload_b64url(&self) -> &str {
        &self.payload_b64url
    }

    pub fn signing_message(&self) -> &[u8] {
        &self.signing_message
    }
}

fn check_payload(encoded: &str, action: &EditAction, digest: &str) -> Result<(), PlanError> {
    // Bound the allocation before decoding as well as the decoded payload.
    if encoded.len() > (MAX_PAYLOAD_BYTES * 4).div_ceil(3) {
        return Err(PlanError::PayloadTooLarge);
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| PlanError::PayloadEncoding)?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(PlanError::PayloadTooLarge);
    }
    serde_json::from_slice::<UniqueJson>(&bytes).map_err(|_| PlanError::PayloadJson)?;
    if bytes != expected_payload(action)? {
        return Err(PlanError::PayloadMismatch);
    }
    if sha256(&bytes) != digest {
        return Err(PlanError::PayloadDigest);
    }
    Ok(())
}

pub fn expected_payload(action: &EditAction) -> Result<Vec<u8>, PlanError> {
    // Serialize the wrapper as well as its value, without cloning the value.
    #[derive(Serialize)]
    #[serde(rename_all = "lowercase")]
    enum Payload<'a> {
        Set(&'a Value),
        Clear(bool),
    }

    let payload = match action {
        EditAction::Set(value) if valid_value(value, MAX_PAYLOAD_CONTAINERS - 1) => {
            Payload::Set(value)
        }
        EditAction::Set(_) => return Err(PlanError::InvalidIntent),
        EditAction::Remove => Payload::Clear(true),
    };
    let bytes = serde_jcs::to_vec(&payload).map_err(|_| PlanError::InvalidIntent)?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(PlanError::PayloadTooLarge);
    }
    Ok(bytes)
}

fn valid_value(value: &Value, levels_left: usize) -> bool {
    match value {
        Value::Array(values) => {
            levels_left > 0
                && values
                    .iter()
                    .all(|value| valid_value(value, levels_left - 1))
        }
        Value::Object(values) => {
            levels_left > 0
                && values
                    .values()
                    .all(|value| valid_value(value, levels_left - 1))
        }
        // Every f64 outside the safe integer range is integral or non-finite.
        Value::Number(number) => number
            .as_f64()
            .is_some_and(|value| value.abs() <= MAX_SAFE_INTEGER as f64),
        _ => true,
    }
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
