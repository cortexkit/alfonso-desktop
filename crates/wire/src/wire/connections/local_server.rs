//! Two writes about an MCP server the person added, and what an overview says
//! of a local one whose program changed.
//!
//! - `connections.remove_mcp` removes the connection, what every Alfonso could
//!   do with it, its rules and its open requests. Service Connections has the
//!   person confirm it on this computer first. The adapter's settings keep the
//!   server's entry. Pinned by `fixtures/connections-app-v1.17/mcp-remove.json`
//!   and `fixtures/connections-local-mcp-v1.6/remove.json`.
//! - `connections.accept_mcp_change` accepts the changed settings entry of a
//!   local server, by the digest the person was shown. Pinned by
//!   `fixtures/connections-local-mcp-v1.6/accept-change.json`. No
//!   released Service Connections serves it yet.
//!
//! Both may wait as long as the check on this computer takes ([`options`]).
//! Nothing Service Connections wrote goes to the log, only the codes this app
//! knows by name.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions};

use super::{MODULE_ID, body_refusal};
use crate::wire::{Op, Request, maybe_sent, not_offered, out_of_reach, request, result_or_bare};

/// What an overview's row says while the server's settings entry isn't the one
/// the person accepted. That the member is there at all is what says so: every
/// part of it may be missing, and then this app says nothing of that part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The program the person accepted. None when Service Connections no
    /// longer knows it.
    pub reviewed: Option<Reviewed>,
    /// Which parts of the entry differ, in Service Connections' own words
    /// ([`Change::differs_in`]). None when it doesn't say.
    pub differs: Option<Vec<String>>,
}

/// The accepted program of a changed server.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Reviewed {
    pub command: String,
    pub args: Vec<String>,
    /// The names of its variables, never a value. None when they weren't kept.
    #[serde(default, deserialize_with = "names_or_none")]
    pub env_names: Option<Vec<String>>,
}

impl Change {
    /// Whether Service Connections says that the part `word` of the entry
    /// (`command`, `args`, `cwd` or `env`) differs.
    pub fn differs_in(&self, word: &str) -> bool {
        self.differs
            .as_ref()
            .is_some_and(|words| words.iter().any(|one| one == word))
    }

    fn read(value: &Value) -> Option<Self> {
        value.is_object().then(|| Self {
            reviewed: value
                .get("reviewed")
                .and_then(|reviewed| Reviewed::deserialize(reviewed).ok()),
            differs: value.get("differs").and_then(texts),
        })
    }
}

/// A list of text, or none when `value` is anything else.
fn texts(value: &Value) -> Option<Vec<String>> {
    Vec::<String>::deserialize(value).ok()
}

fn names_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Ok(texts(&Value::deserialize(deserializer)?))
}

/// The row's `change`, or none when it is anything but an object, so that an
/// odd value never leaves the whole row out.
pub(super) fn change_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Change>, D::Error> {
    Ok(Change::read(&Value::deserialize(deserializer)?))
}

/// Removes the added server whose connection is `connection`.
pub fn remove(connection: &str) -> Request {
    request(
        Op::ConnectionsRemoveMcp,
        &json!({ "connection_id": connection }),
    )
}

/// Accepts the settings entry with the digest `digest` for the local server
/// whose connection is `connection`.
pub fn accept(connection: &str, digest: &str) -> Request {
    request(
        Op::ConnectionsAcceptMcpChange,
        &json!({ "connection_id": connection, "server_digest": digest }),
    )
}

/// How long either write waits for its answer.
pub fn options(op: Op) -> CallOptions {
    crate::wire::operation_options(op, crate::wire::call_options(), None)
}

/// Why Service Connections did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The connection isn't a server the person added (`not_added_server`).
    NotAdded,
    /// There is no such connection (`unknown_connection`).
    UnknownConnection,
    /// This computer couldn't ask the person
    /// (`operator_confirmation_unavailable`).
    ConfirmationUnavailable,
    /// Service Connections isn't running right now.
    NotRunning,
    /// It is older than the operation.
    TooOld,
    /// The adapter's settings no longer hold the server
    /// (`server_not_configured`).
    ServerNotConfigured,
    /// The entry isn't the one the person was shown (`server_changed`).
    ServerChanged,
    /// The adapter couldn't be used (`adapter_unavailable`).
    AdapterUnavailable,
    /// The adapter answered wrongly (`adapter_protocol_error`).
    AdapterProtocolError,
    /// Only the computer that runs the server may ask for it
    /// (`local_server_needs_this_computer`).
    NeedsThisComputer,
    Other,
}

/// What one of the two writes came to. Only [`Answer::Lost`] leaves open
/// whether it was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// The entry to accept is the accepted one already, so nobody was asked
    /// and nothing changed.
    Unchanged,
    /// The person declined the check, so nothing was done.
    Declined,
    Refused(Refusal),
    /// No answer came, or none this app can read.
    Lost,
    /// The request never left this computer, for the reason these words give.
    NotSent(String),
}

/// What the call of [`remove`] came to.
pub fn remove_reply(reply: Result<Vec<u8>, CallError>) -> Answer {
    read(
        Op::ConnectionsRemoveMcp,
        &[("removed", Answer::Done)],
        reply,
    )
}

/// What the call of [`accept`] came to.
pub fn accept_reply(reply: Result<Vec<u8>, CallError>) -> Answer {
    read(
        Op::ConnectionsAcceptMcpChange,
        &[("accepted", Answer::Done), ("unchanged", Answer::Unchanged)],
        reply,
    )
}

/// `outcomes` are the words of the answers that this operation alone has.
fn read(op: Op, outcomes: &[(&str, Answer)], reply: Result<Vec<u8>, CallError>) -> Answer {
    let body = match reply {
        Ok(body) => body,
        Err(CallError::Module(refusal)) => return Answer::Refused(refused(op, &refusal.code)),
        Err(error) => {
            let words = out_of_reach(MODULE_ID, &error);
            return if maybe_sent(&error) {
                Answer::Lost
            } else {
                Answer::NotSent(words)
            };
        }
    };
    let Ok(value) = result_or_bare(&body) else {
        return lost(op);
    };
    if let Some((code, ..)) = body_refusal(&value) {
        return Answer::Refused(refused(op, code));
    }
    let outcome = value.get("outcome").and_then(Value::as_str);
    if outcome == Some("declined") {
        return Answer::Declined;
    }
    outcomes
        .iter()
        .find(|(word, _)| outcome == Some(*word))
        .map_or_else(|| lost(op), |(_, answer)| answer.clone())
}

fn lost(op: Op) -> Answer {
    crate::log_line!("{}: an answer this app cannot read", op.name());
    Answer::Lost
}

fn refused(op: Op, code: &str) -> Refusal {
    let refusal = match code {
        "not_added_server" => Refusal::NotAdded,
        "unknown_connection" => Refusal::UnknownConnection,
        "operator_confirmation_unavailable" => Refusal::ConfirmationUnavailable,
        "module_reloading" | "module_warming" => Refusal::NotRunning,
        "server_not_configured" => Refusal::ServerNotConfigured,
        "server_changed" => Refusal::ServerChanged,
        "adapter_unavailable" => Refusal::AdapterUnavailable,
        "adapter_protocol_error" => Refusal::AdapterProtocolError,
        "local_server_needs_this_computer" => Refusal::NeedsThisComputer,
        _ if not_offered(code) => Refusal::TooOld,
        _ => Refusal::Other,
    };
    crate::log_line!("{}: refused ({refusal:?})", op.name());
    refusal
}

#[cfg(test)]
mod tests;
