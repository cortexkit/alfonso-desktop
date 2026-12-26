use serde::{Deserialize, Deserializer};
use serde_json::Value;
use subc_client_rs::CallError;

use super::replies::{
    Page, PersonaChoices, Row, Slot, decode_delete, decode_list, decode_open, decode_personas,
    decode_set_personas,
};
use crate::wire::maybe_sent;

/// A quick-session refusal code. Unknown codes keep their exact identity, not
/// the provider's message text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusalCode {
    ProjectNotFound,
    SessionNeedsFolder,
    FolderNotApproved,
    /// The folder picked for a session without a project isn't there.
    FolderNotFound,
    /// It holds too much, such as a whole home folder or disk.
    FolderTooBroad,
    /// It can't be used just now. The same choice may work a moment later.
    FolderUnavailable,
    PersonaNotInstalled,
    NotASessionPersona,
    HostUnavailable,
    ModelUnavailable,
    SessionPartsUnsupported,
    RequestKeyReused,
    InvalidParams,
    SessionDeliveryUnsupported,
    /// The computer has no such session.
    SessionUnknown,
    /// It couldn't read or write its sessions, so what the request did isn't
    /// known.
    SessionStoreUnavailable,
    /// The computer goes on with a delete by itself, also after a restart, as
    /// soon as the program that runs the chat answers. Its watch says when the
    /// session is gone.
    SessionDeleteWaiting,
    /// The service lets only a trusted copy of the app ask for this.
    OperatorCarrierRequired,
    Other(String),
}

impl From<&str> for RefusalCode {
    fn from(code: &str) -> Self {
        match code {
            "project_not_found" => Self::ProjectNotFound,
            "session_needs_folder" => Self::SessionNeedsFolder,
            "folder_not_approved" => Self::FolderNotApproved,
            "folder_not_found" => Self::FolderNotFound,
            "folder_too_broad" => Self::FolderTooBroad,
            "folder_unavailable" => Self::FolderUnavailable,
            "persona_not_installed" => Self::PersonaNotInstalled,
            "not_a_session_persona" => Self::NotASessionPersona,
            "host_unavailable" => Self::HostUnavailable,
            "model_unavailable" => Self::ModelUnavailable,
            "session_parts_unsupported" => Self::SessionPartsUnsupported,
            "request_key_reused" => Self::RequestKeyReused,
            "invalid_params" => Self::InvalidParams,
            "session_delivery_unsupported" => Self::SessionDeliveryUnsupported,
            "session_unknown" => Self::SessionUnknown,
            "session_store_unavailable" => Self::SessionStoreUnavailable,
            "session_delete_waiting" => Self::SessionDeleteWaiting,
            "operator_carrier_required" => Self::OperatorCarrierRequired,
            other => Self::Other(other.to_owned()),
        }
    }
}

impl<'de> Deserialize<'de> for RefusalCode {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        String::deserialize(input).map(|code| Self::from(code.as_str()))
    }
}

/// A refusal's attribution to a slot of the exact triple submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalSlot {
    /// No slot was named; the refusal applies to the whole request.
    Absent,
    /// A zero-based slot index from 0 through 2.
    Index(u8),
    /// A slot member was present but was not an integer from 0 through 2.
    Malformed,
}

/// Structured details from a module refusal, without the provider's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The code naming the refusal.
    pub code: RefusalCode,
    /// Whether the refusal can be attributed to an individual slot.
    pub slot: RefusalSlot,
    /// The unsupported capability, if named.
    pub capability: Option<String>,
    /// A missing dependency package, if named.
    pub package: Option<String>,
    /// A missing dependency version, if named.
    pub version: Option<String>,
}

impl Refusal {
    fn from_details(code: &str, detail: Option<&Value>) -> Self {
        let detail = detail.and_then(Value::as_object);
        let slot = match detail.and_then(|detail| detail.get("slot")) {
            None => RefusalSlot::Absent,
            Some(slot) => match slot.as_u64() {
                Some(0) => RefusalSlot::Index(0),
                Some(1) => RefusalSlot::Index(1),
                Some(2) => RefusalSlot::Index(2),
                _ => RefusalSlot::Malformed,
            },
        };
        let text = |field| {
            detail
                .and_then(|detail| detail.get(field))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        Self {
            code: RefusalCode::from(code),
            slot,
            capability: text("capability"),
            package: text("package"),
            version: text("version"),
        }
    }
}

/// A call that supplied no usable result. None of these outcomes proves absence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The module decisively rejected the request.
    Refused(Refusal),
    /// The call did not reach the module.
    NotSent,
    /// The call may have reached the module, without a decisive result.
    Ambiguous,
    /// A read or persona save returned an undecodable success body.
    Malformed,
}

fn call_failure(error: &CallError) -> Failure {
    match error {
        CallError::Module(refusal) => Failure::Refused(Refusal::from_details(
            &refusal.code,
            refusal.detail.as_ref(),
        )),
        error if maybe_sent(error) => Failure::Ambiguous,
        _ => Failure::NotSent,
    }
}

/// Read a list call's outcome. A decoded page may still carry row or cursor faults.
pub fn list_outcome(call: Result<&[u8], &CallError>) -> Result<Page, Failure> {
    decode_list(call.map_err(call_failure)?).map_err(|_| Failure::Malformed)
}

/// Read a persona read's outcome without applying the choices.
pub fn personas_outcome(call: Result<&[u8], &CallError>) -> Result<PersonaChoices, Failure> {
    decode_personas(call.map_err(call_failure)?).map_err(|_| Failure::Malformed)
}

/// Read a persona save's outcome, leaving comparison against the submitted triple to the caller.
pub fn set_personas_outcome(call: Result<&[u8], &CallError>) -> Result<[Slot; 3], Failure> {
    decode_set_personas(call.map_err(call_failure)?).map_err(|_| Failure::Malformed)
}

/// Return an open row only when it decodes and matches the attempt's owner and
/// key. The caller still checks known evidence and compares the frozen request
/// before considering the open confirmed.
pub fn open_outcome(
    call: Result<&[u8], &CallError>,
    owner: &str,
    request_key: &str,
) -> Result<Row, Failure> {
    let row = decode_open(call.map_err(call_failure)?).map_err(|_| Failure::Ambiguous)?;
    if row.computer.id != owner || row.open_request_key != request_key {
        return Err(Failure::Ambiguous);
    }
    Ok(row)
}

/// Return success only for a decoded positive delete receipt. Attribution to
/// the original attempt is the caller's responsibility.
pub fn delete_outcome(call: Result<&[u8], &CallError>) -> Result<(), Failure> {
    match decode_delete(call.map_err(call_failure)?) {
        Ok(true) => Ok(()),
        Ok(false) | Err(_) => Err(Failure::Ambiguous),
    }
}
