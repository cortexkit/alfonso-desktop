//! What is asked of a chat beside its list over the connection: one stored message
//! whole, which runner holds its session, and to stop a turn.
//!
//! What an answer means is `alfonso-chat`'s, passed on here under the same path.

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::CallError;

use super::{Op, call_options, conn::Conn};

pub(super) use alfonso_chat::refusal::CHAT_NO_LONGER_KEPT;
use alfonso_chat::refusal::{self, Refusal};
pub use alfonso_chat::transcript::*;

/// What a failed call says about a chat that no app may read.
pub fn not_readable(op: Op, error: &CallError) -> Option<NotReadable> {
    let CallError::Module(refusal) = error else {
        return None;
    };
    refusal::not_readable(op.name(), &Refusal::Module(refusal.clone()))
}

/// Why a chat read failed: the final refusal, or `failure`'s account of it.
pub(super) fn read_error<F>(
    op: Op,
    error: &CallError,
    failure: impl FnOnce() -> F,
) -> ReadError<F> {
    not_readable(op, error).map_or_else(|| ReadError::Failed(failure()), ReadError::NotReadable)
}

/// Entorhinal's record of a session; only its runner is used.
#[derive(Deserialize)]
struct Binding {
    runner: Option<String>,
}

/// The runner Entorhinal records for `harness`'s session `session`: None when
/// it records none, or doesn't know the session. A lookup that failed, or an
/// answer this app cannot read, says nothing.
pub async fn runner_of(
    conn: &Conn,
    harness: &str,
    session: &str,
) -> Result<Option<String>, String> {
    let params = serde_json::json!({ "harness": harness, "session": session });
    match conn
        .call(Op::AgentSessionForHarness, &params, call_options())
        .await
    {
        Ok(bytes) => super::decode::<Binding>(&bytes)
            .map(|binding| binding.runner)
            .map_err(|error| format!("its runner could not be read: {error}")),
        Err(CallError::Module(refusal)) if refusal.code == "not_found" => Ok(None),
        Err(error) => Err(format!("who hosts it is unknown: {error}")),
    }
}

/// Reads one full message from Occipital, with its size on the wire: about what
/// it costs to keep.
pub async fn fetch_exact_sized(
    conn: &Conn,
    key: &Key,
    ordinal: u64,
    message_id: &str,
) -> Result<(ExactMessage, usize), ReadError> {
    let op = Op::OccipitalTranscriptPage;
    match conn
        .call(op, &exact_params(key, ordinal), call_options())
        .await
    {
        Ok(bytes) => exact_message(&bytes, message_id)
            .map(|answer| (answer, bytes.len()))
            .map_err(ReadError::Failed),
        Err(error) => Err(read_error(op, &error, || {
            "The full call could not be read.".into()
        })),
    }
}

/* --------------------------------------------------------------- stop */

/// How a stop ended, when Occipital answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The named run has ended, cancelled.
    Stopped,
    /// The named run was not active when Occipital handled the request.
    NotActive,
}

/// Why the stop did not succeed, in words, and whether the request may have
/// reached Occipital anyway, in which case pressing Stop again should send
/// the same one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopFailed {
    pub reason: String,
    pub maybe_sent: bool,
}

#[derive(Deserialize)]
struct StopReply {
    state: String,
}

/// The params of a stop of `key`'s run `run_id`, under `request_id`.
fn stop_params(key: &Key, run_id: &str, request_id: &str) -> Value {
    serde_json::json!({
        "clientRequestId": request_id,
        "harness": key.0,
        "runId": run_id,
        "session": key.1,
    })
}

pub fn stop_outcome(result: Result<Vec<u8>, CallError>) -> Result<Stopped, StopFailed> {
    let failed = |reason: String, maybe_sent: bool| Err(StopFailed { reason, maybe_sent });
    match result {
        Ok(bytes) => match super::decode::<StopReply>(&bytes) {
            Ok(reply) if reply.state == "stopped" => Ok(Stopped::Stopped),
            Ok(reply) if reply.state == "not_active" => Ok(Stopped::NotActive),
            Ok(reply) => {
                log_line!(
                    "occipital {}: unknown state={:?}",
                    Op::OccipitalStop.name(),
                    reply.state
                );
                failed("the answer could not be read".into(), true)
            }
            Err(error) => {
                log_line!(
                    "occipital {}: unreadable answer: {error}",
                    Op::OccipitalStop.name()
                );
                failed("the answer could not be read".into(), true)
            }
        },
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal("occipital", Op::OccipitalStop.name(), &refusal);
            failed(
                match refusal.code.as_str() {
                    "unsupported" => {
                        "this session\u{2019}s runner doesn\u{2019}t let the app stop its turn"
                            .into()
                    }
                    // The session's runner refused; Occipital only passes the
                    // refusal on.
                    "enqueue_not_authorized" => {
                        "this Fonso\u{2019}s runner refused to stop it".into()
                    }
                    "not_found" => concat!(
                        crate::module_name!(OCCIPITAL),
                        " no longer serves this session"
                    )
                    .into(),
                    _ => super::refusal_words(refusal.detail.as_ref(), "this computer refused")
                        .into(),
                },
                false,
            )
        }
        Err(error) if super::maybe_sent(&error) => {
            log_line!("stop: no answer came back: {error}");
            failed("no answer came back".to_string(), true)
        }
        // Every other failure happened before the request left.
        Err(error) => failed(super::out_of_reach("occipital", &error), false),
    }
}

/// Asks Occipital to stop `key`'s run `run_id`, under `request_id`. The run
/// is named, so a late press never stops the next turn, and a repeat with
/// the same `request_id` gets the first answer, so a press after a lost
/// reply sends the same request. Only Occipital serves Stop. A failure is
/// logged.
pub async fn send_stop(
    write: &super::conn::Write,
    key: &Key,
    run_id: &str,
    request_id: &str,
) -> Result<Stopped, StopFailed> {
    let params = stop_params(key, run_id, request_id);
    let result = stop_outcome(write.call(Op::OccipitalStop, &params, call_options()).await);
    // Every stop is logged with the run it named, so a stop that didn't end
    // the turn can be traced to the run the app thought was running.
    match &result {
        Ok(stopped) => log_line!(
            "stop {}: run {run_id}, request {request_id}: {stopped:?}",
            key.1
        ),
        Err(failed) => log_line!(
            "stop {}: run {run_id}, request {request_id}: {}",
            key.1,
            failed.reason
        ),
    }
    result
}

#[cfg(feature = "test-support")]
pub fn recorded_stop(
    key: &Key,
    run: &str,
    request: &str,
    send: impl FnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<Stopped, StopFailed> {
    stop_outcome(send(Op::OccipitalStop, stop_params(key, run, request)))
}

#[cfg(test)]
mod step_log_tests;
#[cfg(test)]
mod tests;
