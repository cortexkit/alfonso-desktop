//! Choosing a folder for a chat waiting to be restored on this computer.

use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use subc_client_rs::CallError;

use super::{Op, Request, maybe_sent, request};

#[derive(Serialize)]
struct Choice<'a> {
    session_ref: &'a str,
    folder: &'a str,
}

/// Build the local request. The runner checks that the folder is approved for
/// the chat's project, so send the chosen path unchanged.
pub fn choose(session_ref: &str, folder: &str) -> Option<Request> {
    if [session_ref, folder]
        .into_iter()
        .any(|value| value.is_empty() || value.contains('\0'))
    {
        return None;
    }
    Some(request(
        Op::HarnessChooseFolder,
        &Choice {
            session_ref,
            folder,
        },
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Restoring,
    Missing,
    NotWaiting,
    Refused,
    NotSent,
    Unknown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Accepted<'a> {
    #[serde(borrow)]
    result: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceResult {
    state: ChoiceState,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChoiceState {
    Restoring,
}

// Serde can also decode a struct from positional values in an array. The
// runner's acceptance names each field in an object, at both levels.
fn decode_object<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Option<T> {
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

fn accepted(body: &[u8]) -> Option<ChoiceState> {
    let reply: Accepted<'_> = decode_object(body)?;
    let result: ChoiceResult = decode_object(reply.result.get().as_bytes())?;
    Some(result.state)
}

/// Interpret one answer. A lost or unreadable reply does not show whether
/// the runner saved the choice; it is not permission to send another request.
pub fn outcome(response: Result<Vec<u8>, CallError>) -> Outcome {
    match response {
        Ok(body) => match accepted(&body) {
            Some(ChoiceState::Restoring) => Outcome::Restoring,
            None => Outcome::Unknown,
        },
        Err(CallError::Module(refusal)) => match refusal.code.as_str() {
            "folder_missing" => Outcome::Missing,
            "not_waiting" => Outcome::NotWaiting,
            "" => Outcome::Unknown,
            _ => Outcome::Refused,
        },
        Err(error) if maybe_sent(&error) => Outcome::Unknown,
        Err(_) => Outcome::NotSent,
    }
}

/// Only a chat waiting for a folder can use a choice. The old path may be
/// omitted, and the runner and Chat Views name it differently.
pub fn previous<'a>(code: &str, detail: Option<&'a Value>) -> Option<Option<&'a str>> {
    let detail = detail?;
    if detail.get("reason")?.as_str()? != "needs_folder" {
        return None;
    }
    let field = match code {
        "provider_unavailable" if detail.get("cause")?.as_str()? == "session_restoring" => "path",
        "session_restoring" => "folder",
        _ => return None,
    };
    Some(
        detail
            .get(field)
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty()),
    )
}

#[cfg(test)]
mod tests;
