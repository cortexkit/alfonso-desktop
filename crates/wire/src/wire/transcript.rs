//! Reading and watching chats over the connection: `session.transcript_page`
//! for a page of messages, newest or older, `session.transcript_watch` for
//! what is appended after it, and the watches on live words and notices.
//!
//! What to ask and when, what an answer means, and what a chat holds after it
//! is `alfonso-chat`'s, passed on here under the same path. This side does the
//! waiting: on the connection, on the clock, and on who runs the chat.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::CallError;
use tokio::sync::mpsc;

use super::{Op, call_options, conn::Conn};

use alfonso_chat::follow::{self, Refusal};
pub use alfonso_chat::transcript::*;

mod driver;
use driver::Driver;

#[path = "transcript_cache.rs"]
pub mod cache;

/// What a failed call says about a chat that no app may read.
pub fn not_readable(op: Op, error: &CallError) -> Option<NotReadable> {
    let CallError::Module(refusal) = error else {
        return None;
    };
    follow::not_readable(op.name(), &Refusal::Module(refusal.clone()))
}

/// Why a chat read failed: the final refusal, or `failure`'s account of it.
pub(super) fn read_error<F>(
    op: Op,
    error: &CallError,
    failure: impl FnOnce() -> F,
) -> ReadError<F> {
    not_readable(op, error).map_or_else(|| ReadError::Failed(failure()), ReadError::NotReadable)
}

/// The task that reads one chat, and how it hears what the app does with it.
pub struct Reading {
    task: tokio::task::AbortHandle,
    shown: tokio::sync::watch::Sender<bool>,
    bindings: Option<BindingSender>,
}

impl Reading {
    /// `shown` tells `task` whether anything shows the chat,
    /// and `bindings` may later tell it which runner holds the session.
    pub fn new(
        task: tokio::task::AbortHandle,
        shown: tokio::sync::watch::Sender<bool>,
        bindings: Option<BindingSender>,
    ) -> Self {
        Self {
            task,
            shown,
            bindings,
        }
    }
}

impl FollowTask for Reading {
    fn stop(&self) {
        self.task.abort();
    }

    fn show(&self, shown: bool) {
        self.shown.send_replace(shown);
    }
}

fn reading_of<'a>(chats: &'a mut Transcripts, key: &Key) -> Option<&'a mut Reading> {
    let follow: &mut dyn std::any::Any = chats.follow_of(key)?;
    follow.downcast_mut()
}

/// Whether the task that reads `key` still waits for its session's owner.
pub fn needs_bindings(chats: &mut Transcripts, key: &Key) -> bool {
    reading_of(chats, key).is_some_and(|reading| reading.bindings.is_some())
}

/// Delivers late ownership to the existing task, leaving its generation,
/// held messages, claim and reader untouched.
pub fn attach_bindings(chats: &mut Transcripts, key: &Key, state: BindingState) {
    if let Some(sender) = reading_of(chats, key).and_then(|reading| reading.bindings.take()) {
        let _ = sender.send(state);
    }
}

pub async fn read_attachment_details(conn: &Conn, key: &Key) -> Result<ChatDetails, ReadError> {
    let op = Op::OccipitalSessionDetails;
    match conn
        .call(op, &attachment_details_params(key), call_options())
        .await
    {
        Ok(bytes) => chat_details(&bytes).map_err(ReadError::Failed),
        Err(error) => Err(read_error(op, &error, || describe(&error, false))),
    }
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

/// Whether Occipital serves the session, without looking up Broca workers.
async fn lookup(conn: &Conn, harness: &str, session: &str) -> Result<Readable, String> {
    lookup_with(harness, || runner_of(conn, harness, session)).await
}

async fn lookup_with<F, Fut>(harness: &str, read_runner: F) -> Result<Readable, String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Option<String>, String>>,
{
    let direct = readable_for(harness, None);
    if direct == Readable::Ready {
        return Ok(direct);
    }
    read_runner()
        .await
        .map(|runner| readable_for(harness, runner.as_deref()))
}

/// A failed Entorhinal lookup leaves the chat Unrecorded and logs why. Reads
/// wait until a later check or the binding watch records its runner.
async fn readable(conn: &Conn, harness: &str, session: &str) -> Readable {
    lookup(conn, harness, session)
        .await
        .unwrap_or_else(|reason| {
            log_line!("transcript: {session}: {reason}");
            Readable::Unrecorded
        })
}

/// How often a followed session's runner is checked while its binding watch is
/// unavailable. Healthy watches announce a move without a timed lookup.
const RECHECK: Duration = Duration::from_secs(60);

/// A changed readiness from Entorhinal's answer. A failed lookup cannot
/// change readiness.
fn moved_to(was: Readable, answer: Result<Readable, String>) -> Option<Readable> {
    answer.ok().filter(|now| *now != was)
}

pub type BindingState = tokio::sync::watch::Receiver<super::sessions::State>;
pub type BindingSender = tokio::sync::oneshot::Sender<BindingState>;

pub struct Bindings {
    state: Option<BindingState>,
    pending: Option<tokio::sync::oneshot::Receiver<BindingState>>,
}

/// A known owner supplies the state immediately; otherwise the driver keeps
/// the sender until ownership is learned, without restarting this follow.
pub fn bindings(state: Option<BindingState>) -> (Option<BindingSender>, Bindings) {
    if state.is_some() {
        (
            None,
            Bindings {
                state,
                pending: None,
            },
        )
    } else {
        let (tx, rx) = tokio::sync::oneshot::channel();
        (
            Some(tx),
            Bindings {
                state: None,
                pending: Some(rx),
            },
        )
    }
}

impl Bindings {
    async fn changed(&mut self) {
        if let Some(receiver) = &mut self.state {
            if receiver.changed().await.is_err() {
                self.state = None;
            }
        } else if let Some(pending) = self.pending.as_mut() {
            let received = pending.await;
            self.pending = None;
            if let Ok(receiver) = received {
                self.state = Some(receiver);
            }
        } else {
            std::future::pending::<()>().await;
        }
    }
}

fn watched_readable(sessions: &Bindings, harness: &str, session: &str) -> Option<Readable> {
    let direct = readable_for(harness, None);
    if direct == Readable::Ready {
        return Some(direct);
    }
    sessions
        .state
        .as_ref()?
        .borrow()
        .runner(harness, session)
        .map(|runner| readable_for(harness, runner))
}

/// The same reader-restart path handles a watch change and a fallback lookup.
async fn moved_with<F, Fut>(
    harness: &str,
    session: &str,
    readable: Readable,
    sessions: &mut Bindings,
    recheck: Duration,
    mut lookup: F,
) where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Readable, String>>,
{
    let mut due = tokio::time::Instant::now() + recheck;
    let mut watching = watched_readable(sessions, harness, session).is_some();
    loop {
        let watched = watched_readable(sessions, harness, session);
        if let Some(now) = watched.and_then(|now| moved_to(readable, Ok(now))) {
            log_line!("transcript: {session}: readiness changed from {readable:?} to {now:?}");
            return;
        }
        if watching && watched.is_none() {
            due = tokio::time::Instant::now();
        }
        watching = watched.is_some();
        tokio::select! {
            () = sessions.changed() => {},
            () = tokio::time::sleep_until(due), if !watching => {
                let lookup = lookup();
                tokio::pin!(lookup);
                let answer = loop {
                    tokio::select! {
                        biased;
                        () = sessions.changed() => {
                            if let Some(readable) = watched_readable(sessions, harness, session) {
                                // Healthy bindings supersede an in-flight fallback;
                                // its late answer must not restart the reader.
                                break Ok(readable);
                            }
                        }
                        answer = &mut lookup => break answer,
                    }
                };
                let answer = watched_readable(sessions, harness, session).map(Ok).unwrap_or(answer);
                if moved_to(readable, answer).is_some() { return; }
                due = tokio::time::Instant::now() + recheck;
            }
        }
    }
}

/// Follows `key` once Entorhinal records a runner this app can read, sending
/// its transcript and display stream to `tx`. A change in readiness restarts
/// the follow; saved messages stay visible while reads wait. `resume` is the
/// claim held when the transcript was last read. The display stream and
/// notices are watched only while `shown` says something shows the chat. It
/// runs until its task is stopped or `tx` closes.
///
/// What to ask, and when, is [`follow::Follow`]'s to say.
pub async fn follow_session(
    conn: Conn,
    key: Key,
    resume: Option<Held>,
    shown: tokio::sync::watch::Receiver<bool>,
    mut sessions: Bindings,
    tx: mpsc::UnboundedSender<Update>,
) {
    let mut driver = Driver::new(conn.clone(), key.clone(), resume, shown, tx);
    let (harness, session) = key;
    loop {
        let readable = match watched_readable(&sessions, &harness, &session) {
            Some(readable) => readable,
            None => readable(&conn, &harness, &session).await,
        };
        if !driver.readable(readable) {
            return;
        }
        tokio::select! {
            // Readiness changes stop the readers or let them start.
            () = driver.run() => return,
            () = moved_with(&harness, &session, readable, &mut sessions,
                RECHECK, || lookup(&conn, &harness, &session)) => {}
        }
    }
}

/// Reads the newest or an older page of `key`'s Simple history.
pub async fn fetch_simple(
    conn: &Conn,
    key: &Key,
    asked: &SimpleRequest,
) -> Result<Page, ReadError> {
    let started = Instant::now();
    let result = fetch_page(conn, &simple_params(key, asked)).await;
    let took = started.elapsed().as_millis();
    let which = match &asked.before {
        None => "Simple newest page".to_owned(),
        Some(Before::Ordinal(ordinal)) => format!("Simple page before {ordinal}"),
        Some(Before::Cursor(cursor)) => format!("Simple page before {cursor}"),
    };
    let session = &key.1;
    match &result {
        Ok(page) => log_line!(
            "transcript: {session}: {which} read in {took} ms, {} rows",
            page.messages.len()
        ),
        Err(ReadError::Failed(reason)) => {
            log_line!("transcript: {session}: {which} failed after {took} ms: {reason}")
        }
        Err(ReadError::NotReadable(_)) => {}
    }
    result
}

pub async fn fetch_older(conn: &Conn, key: &Key, asked: &OlderRequest) -> Result<Page, ReadError> {
    fetch_page(conn, &older_params(key, &asked.before)).await
}

/// The session's newest page, read only for its facts: its last run,
/// activity and what this app may do there. A stop that named a run the
/// reader no longer had active reads it, so the app learns which run is.
pub async fn fetch_facts(conn: &Conn, key: &Key) -> Result<Page, ReadError> {
    fetch_page(conn, &facts_params(key)).await
}

async fn fetch_page(conn: &Conn, params: &Value) -> Result<Page, ReadError> {
    let op = Op::OccipitalTranscriptPage;
    match conn.call(op, params, call_options()).await {
        Ok(bytes) => page(&bytes).map_err(ReadError::Failed),
        Err(error) => Err(read_error(op, &error, || describe(&error, false))),
    }
}

/// Reads one full message from Occipital.
pub async fn fetch_exact(
    conn: &Conn,
    key: &Key,
    ordinal: u64,
    message_id: &str,
) -> Result<ExactMessage, ReadError> {
    fetch_exact_sized(conn, key, ordinal, message_id)
        .await
        .map(|(answer, _)| answer)
}

/// The wire size estimates the cost of retaining the decoded answer.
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

/// What the chat's rules need to know of a failure on the connection.
fn refusal_of(error: &CallError) -> Refusal {
    match error {
        // Whether a restarting module is part of an update is this app's to
        // know, so its words are made here.
        CallError::Module(refusal)
            if matches!(refusal.code.as_str(), "module_reloading" | "module_warming") =>
        {
            Refusal::Other(super::read_refusal(
                "occipital",
                "this chat",
                &refusal.code,
                &refusal.message,
                true,
                None,
            ))
        }
        CallError::Module(refusal) => Refusal::Module(refusal.clone()),
        error if error.is_route_dead() => Refusal::RouteDead(error.to_string()),
        other => Refusal::Other(unanswered(other)),
    }
}

/// As [`refusal_of`], for a request: a lost route has no watch to open again,
/// so it is a failure like any other there.
fn call_refusal_of(error: &CallError) -> Refusal {
    match refusal_of(error) {
        Refusal::RouteDead(_) => Refusal::Other(unanswered(error)),
        refusal => refusal,
    }
}

fn unanswered(error: &CallError) -> String {
    super::out_of_reach("The transcript\u{2019}s reader", error)
}

/// What the chat is told of a failed read, as [`follow::read_failure`] words
/// it.
pub fn read_failure(error: &CallError, session: &str, what: &str) -> Update {
    logged(|lines| follow::read_failure(&call_refusal_of(error), session, what, lines))
}

pub(super) use follow::CHAT_NO_LONGER_KEPT;

fn describe(error: &CallError, retries: bool) -> String {
    logged(|lines| follow::describe(&call_refusal_of(error), retries, lines))
}

fn logged<T>(rule: impl FnOnce(&mut Vec<String>) -> T) -> T {
    let mut lines = Vec::new();
    let said = rule(&mut lines);
    for line in lines {
        log_line!("{line}");
    }
    said
}

#[cfg(test)]
mod alone;
#[cfg(test)]
mod attachment_limit_tests;
#[cfg(test)]
mod audit_tests;
#[cfg(test)]
mod claim_retry_tests;
#[cfg(test)]
mod driver_tests;
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
mod reply_method_tests;
#[cfg(test)]
mod running_tests;
#[cfg(test)]
mod sessions_watch_tests;
#[cfg(test)]
mod step_log_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod turn_ends_tests;
#[cfg(test)]
mod wake_tests;
#[cfg(test)]
mod watch_capacity_tests;
