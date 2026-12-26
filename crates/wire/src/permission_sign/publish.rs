//! `fleet.record_publish`: every signed record of one press in one call, all
//! or none. It goes once. A lost answer is never asked for again: the list
//! read after it says what counts.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Prepared;
use crate::signable::Unsigned;
use crate::wire::setting_status::lower_hex;
use crate::wire::{Op, maybe_sent, result_or_bare};

/// The signed records of one press. It can be made only from a signature that
/// was checked.
pub struct Publication {
    containers: Vec<String>,
    ids: Vec<String>,
    /// The services' names, for the history that Approvals keeps; none for an
    /// Approvals that takes no names.
    subject_names: Option<Value>,
    /// The packages of the plugins the records turn on, one for each; empty
    /// for any other permission.
    plugins: Vec<String>,
}

/// What the call came to, by its answer alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Approvals has every record and sends it to the computers.
    Taken,
    /// Approvals refused the call, so it has none of them.
    Refused,
    /// The call never left this app.
    NotSent,
    /// It may or may not have arrived.
    Unknown,
}

impl Publication {
    pub(super) fn new(prepared: &Prepared, unsigned: &Unsigned, signature: &[u8]) -> Option<Self> {
        let containers = prepared
            .records
            .iter()
            .map(|record| {
                let container = record.signed.container(unsigned, signature)?;
                Some(URL_SAFE_NO_PAD.encode(container))
            })
            .collect::<Option<_>>()?;
        let ids = prepared.records.iter().map(|one| one.id.clone()).collect();
        Some(Self {
            containers,
            ids,
            subject_names: prepared.subject_names.clone(),
            plugins: match prepared.switches() {
                Some(_) => prepared.records.iter().map(|one| one.of.clone()).collect(),
                None => Vec::new(),
            },
        })
    }

    /// Each plugin that the records turn on, with its own signed record, which
    /// Service Connections takes from this app as well.
    pub fn plugins(&self) -> Vec<(String, String)> {
        let plugins = self.plugins.iter().cloned();
        plugins.zip(self.containers.iter().cloned()).collect()
    }

    /// The signed records in base64url, in the order they stood.
    pub fn containers(&self) -> &[String] {
        &self.containers
    }

    pub fn op(&self) -> Op {
        Op::FleetRecordPublish
    }

    pub fn params(&self) -> Value {
        let mut params = json!({ "containers_b64url": self.containers });
        if let Some(names) = &self.subject_names {
            params["subject_names"] = names.clone();
        }
        params
    }

    /// Reads the answer to this call.
    pub fn outcome(&self, reply: Result<&[u8], &CallError>) -> Outcome {
        match reply {
            Ok(body) => match result_or_bare(body) {
                Ok(reply) if self.is_answered_by(&reply) => Outcome::Taken,
                _ => Outcome::Unknown,
            },
            Err(CallError::Module(error)) => match error.code.as_str() {
                // Approvals checks and stores all of them in one step, so
                // one it refuses by a code of its own has left nothing.
                "elicitation_invalid_request"
                | "elicitation_request_conflict"
                | "elicitation_request_too_large"
                | "elicitation_operator_required"
                | "permissions_operator_required" => Outcome::Refused,
                code if crate::wire::not_offered(code) => Outcome::Refused,
                _ => Outcome::Unknown,
            },
            Err(error) if !maybe_sent(error) => Outcome::NotSent,
            Err(_) => Outcome::Unknown,
        }
    }

    /// Whether `reply` answers for every record, in the order sent. Another
    /// container with the same id and the same content can have come first,
    /// from another device, so the digest is only one a record can have.
    fn is_answered_by(&self, reply: &Value) -> bool {
        let Some(records) = reply["records"].as_array() else {
            return false;
        };
        records.len() == self.ids.len()
            && records.iter().zip(&self.ids).all(|(record, id)| {
                record["id"] == *id
                    && record["record_digest"]
                        .as_str()
                        .is_some_and(|digest| lower_hex(digest, 64))
                    && matches!(record["state"].as_str(), Some("queued" | "published"))
            })
    }
}
