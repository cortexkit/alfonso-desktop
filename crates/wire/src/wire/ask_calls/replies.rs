//! Whom an Alfonso's answer to another Alfonso's message went to. A
//! `peer_send` that answers a message by its id (`reply_to_pmid`) and names
//! no recipient leaves the chat only that id. When the chat no longer holds
//! the arrival of the message it answers, only Prefrontal's record of the
//! send says where it went. Occipital serves that record by the call's key
//! through `session.tool_records`, in the same read as the records of the
//! chat's `ask` calls ([`super::AskCalls`]).

use alfonso_chat::ask_calls::{Recipient, unaddressed};
use serde_json::Value;

use super::super::transcript::Part;

/// How many reads may find a reply's record missing before it is taken as
/// never coming. Prefrontal writes a send's record as the send ends, and a
/// missing one is asked for again only after the loading window the read
/// names; a record still missing after that belongs to a send made before
/// such records were kept, and asking on would read it for as long as the
/// chat is open.
pub(super) const MAX_READS: u8 = 3;

/// The key of a stored `peer_send` call whose recipient only its record
/// can give: an [`unaddressed`] reply that ended without failing. A refused
/// or unanswered send reached nobody, and a running one has no record yet.
pub fn unaddressed_reply(part: &Part) -> Option<&str> {
    let Part::Tool {
        tool,
        call_key: Some(key),
        input,
        arguments,
        status,
        is_error,
        finished_at_ms,
        unanswered,
        ..
    } = part
    else {
        return None;
    };
    let ended = finished_at_ms.is_some() || status.is_some() || is_error.is_some();
    let failed = *is_error == Some(true) || status.as_deref() == Some("error");
    if tool != "peer_send" || !ended || failed || unanswered.is_some() {
        return None;
    }
    // The input as the chat reads it: as given, else the whole arguments.
    let parsed;
    let input = match input {
        Some(input) => &**input,
        None => {
            parsed = arguments
                .as_deref()
                .and_then(|json| serde_json::from_str(json).ok())
                .unwrap_or_default();
            &parsed
        }
    };
    unaddressed(input).then_some(key.as_str())
}

/// The recipient a send's record confirms: a send that succeeded, to an
/// Alfonso named by id. Prefrontal may hold a message until its recipient
/// is free (`held`); its recipient is known all the same, though it has not
/// been delivered. A record that is refused, names no Alfonso (as for an
/// outside session), or names a message by something that is no message id
/// confirms nobody.
pub(super) fn confirmed(record: &Value) -> Option<Recipient> {
    let text = |name| record.get(name).and_then(Value::as_str);
    if text("outcome") != Some("success") || !matches!(text("state"), Some("sent" | "held")) {
        return None;
    }
    let agent = text("toAgent").filter(|id| !id.trim().is_empty())?;
    let message = match record.get("messageId") {
        None | Some(Value::Null) => None,
        Some(id) => Some(id.as_str().filter(|id| message_id(id))?.to_owned()),
    };
    Some(Recipient {
        agent: agent.to_owned(),
        message,
    })
}

/// Whether `id` has the shape of an id Prefrontal gives a message.
fn message_id(id: &str) -> bool {
    id.len() > "pm_".len()
        && id.starts_with("pm_")
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
