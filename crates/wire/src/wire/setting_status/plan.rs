use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fleet_records::{Record, Setting, Signer, signing_input};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use subc_control::config::{ConfigFleetPlan, ConfigFleetRenewal, FLEET_LAYER};

use super::{
    PlanChainError, RecordKey, StatusEvidence, lower_hex, subjects::subject_key,
    unique_json::UniqueJson,
};
use crate::wire::{
    Op, Request, request,
    settings::{Edit, EditAction},
};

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

        let (record, bytes) = decoded(&plan)?;
        let setting = checked_setting(&record, &plan, &edit.module_id, &edit.path, &binding)?;
        status
            .check_plan(
                &setting.id,
                setting.generation,
                setting.supersedes.as_deref(),
            )
            .map_err(PlanError::Chain)?;

        check_payload(&plan.payload_b64url, &edit.action, &setting.value_digest)?;
        Self::unsigned(plan, &record, &bytes, binding.signer_fingerprint)
    }

    /// The same for a value that another key signed before and that the
    /// service prepared for this one (`config.fleet_renew`), with that value.
    /// Nobody asked for a change here, so what is signed is whatever the
    /// record already held: a value, never the removal of one. It always
    /// follows the held record.
    pub fn renewed(
        renewal: ConfigFleetRenewal,
        binding: PlanBinding<'_>,
    ) -> Result<(Self, Value), PlanError> {
        let ConfigFleetRenewal {
            module_id,
            pointer,
            plan,
            ..
        } = renewal;
        if module_id.is_empty() || !pointer.starts_with('/') {
            return Err(PlanError::InvalidEdit);
        }
        let (record, bytes) = decoded(&plan)?;
        let setting = checked_setting(&record, &plan, &module_id, &pointer, &binding)?;
        if setting.generation == 1
            || setting
                .supersedes
                .as_deref()
                .is_none_or(|held| held == setting.id || !lower_hex(held, 32))
        {
            return Err(PlanError::Chain(PlanChainError::Predecessor));
        }
        let mut payload = payload_json(&plan.payload_b64url)?;
        let value = payload
            .as_object_mut()
            .and_then(|payload| payload.remove("set"))
            .ok_or(PlanError::PayloadMismatch)?;
        let action = EditAction::Set(value.clone());
        check_payload(&plan.payload_b64url, &action, &setting.value_digest)?;
        let plan = Self::unsigned(plan, &record, &bytes, binding.signer_fingerprint)?;
        Ok((plan, value))
    }

    fn unsigned(
        plan: ConfigFleetPlan,
        record: &Record,
        bytes: &[u8],
        fingerprint: &str,
    ) -> Result<Self, PlanError> {
        let Record::Setting(setting) = record else {
            return Err(PlanError::RecordFormat);
        };
        if !lower_hex(fingerprint, 64) {
            return Err(PlanError::SignerFingerprint);
        }
        let signer = Signer::Device {
            fingerprint: fingerprint.into(),
        };
        let record_key =
            RecordKey::new(&setting.id, sha256(bytes)).map_err(|_| PlanError::RecordFormat)?;
        Ok(Self {
            record_key,
            record_b64url: plan.record_b64url,
            payload_b64url: plan.payload_b64url,
            signing_message: signing_input(record, &signer),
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

    /// The one call that publishes this setting with `signature`, made by
    /// the key `signer` over [`Self::signing_message`].
    pub fn publication(&self, signer: &str, signature: &[u8]) -> Request {
        self.publication_with_digests(signer, signature, None)
    }

    /// With a list signature, each publication carries the whole list so a
    /// computer can verify this setting without receiving any of the others.
    pub(crate) fn publication_with_digests(
        &self,
        signer: &str,
        signature: &[u8],
        digests: Option<&[String]>,
    ) -> Request {
        #[derive(Serialize)]
        struct Params<'a> {
            record_b64url: &'a str,
            payload_b64url: &'a str,
            signer: &'a str,
            signature_b64url: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            digests: Option<&'a [String]>,
        }
        request(
            Op::FleetSettingPublish,
            &Params {
                record_b64url: &self.record_b64url,
                payload_b64url: &self.payload_b64url,
                signer,
                signature_b64url: URL_SAFE_NO_PAD.encode(signature),
                digests,
            },
        )
    }
}

/// The record in `plan` with its exact bytes, once both of its forms agree.
fn decoded(plan: &ConfigFleetPlan) -> Result<(Record, Vec<u8>), PlanError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(&plan.record_b64url)
        .map_err(|_| PlanError::RecordEncoding)?;
    let record = Record::decode(&bytes).map_err(|_| PlanError::RecordFormat)?;
    if !matches!(record, Record::Setting(_)) {
        return Err(PlanError::RecordFormat);
    }
    if serde_json::to_value(&record).map_err(|_| PlanError::Projection)? != plan.record {
        return Err(PlanError::Projection);
    }
    Ok((record, bytes))
}

/// The setting `record` is for, once it is the one at `pointer` of `module`,
/// issued by this computer's service since the key was registered.
fn checked_setting<'a>(
    record: &'a Record,
    plan: &ConfigFleetPlan,
    module: &str,
    pointer: &str,
    binding: &PlanBinding<'_>,
) -> Result<&'a Setting, PlanError> {
    let Record::Setting(setting) = record else {
        return Err(PlanError::RecordFormat);
    };
    if setting.subject.guard != module
        || setting.subject.key != pointer
        || plan.subject_key != subject_key(module, pointer)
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
    Ok(setting)
}

/// A payload's exact bytes, its size bounded before and after decoding.
fn payload_bytes(encoded: &str) -> Result<Vec<u8>, PlanError> {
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
    Ok(bytes)
}

fn payload_json(encoded: &str) -> Result<Value, PlanError> {
    let UniqueJson(payload) =
        serde_json::from_slice(&payload_bytes(encoded)?).map_err(|_| PlanError::PayloadJson)?;
    Ok(payload)
}

fn check_payload(encoded: &str, action: &EditAction, digest: &str) -> Result<(), PlanError> {
    let bytes = payload_bytes(encoded)?;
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

#[cfg(test)]
mod list_tests;
