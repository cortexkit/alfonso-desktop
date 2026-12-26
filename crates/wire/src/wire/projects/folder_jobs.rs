//! Entorhinal's folder jobs: one makes a new folder in a workspace's
//! folder, empty or cloned from a repository, and adds it as a project.
//! A job is started with `project.folder_add`, read by its id with
//! `project.folder_job`, followed through the notices of
//! `project.folder_jobs_watch` and stopped with `project.folder_cancel`.
//!
//! The calls go to this computer's Entorhinal, or to the paired computer a
//! Projects form named while that computer offers all four ([`Route`]).
//! Each call sends its request once; the app never sends a start or a
//! cancel again on its own. A reply is read whole or not at all, and how a
//! call failed is kept apart from what the computer answered ([`Answer`]).

mod status;
mod watch;

pub use status::{Added, Contents, Counts, FailReason, JobState, JobStatus, job_status};
pub use watch::{Cursor, JobsWatch, WatchEnd, resync};

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};

use super::{
    PRESENCE_UNAVAILABLE, Request, WRITE_WAIT, cannot_ask, cannot_ask_words, presence_words,
};
use crate::wire::{
    self, Op,
    bindings::Binding,
    call_options,
    conn::{CancelWrite, DetailsCatalog, PairedError, Watch},
    decode, maybe_sent,
    settings::lifecycle::OperatorPrompt,
};

/// What a new folder holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source<'a> {
    /// Nothing.
    Empty,
    /// A clone of the public repository at this `https://` address, sent
    /// exactly as given.
    Url(&'a str),
    /// A clone of the repository `owner/name` through the GitHub account
    /// connected as `installation_id`.
    Github {
        installation_id: u64,
        repository: &'a str,
    },
}

impl Source<'_> {
    fn params(self) -> Value {
        match self {
            Self::Empty => json!({"kind": "empty"}),
            Self::Url(url) => json!({"kind": "url", "url": url}),
            Self::Github {
                installation_id,
                repository,
            } => json!({
                "kind": "github",
                "installation_id": installation_id,
                "repository": repository,
            }),
        }
    }
}

/// The start of one folder job, built once and kept, so that a retry the
/// person asks for sends the very same request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddRequest(Request);

impl AddRequest {
    pub fn request(&self) -> &Request {
        &self.0
    }
}

/// Starts a job that makes the folder `name` in the folder of workspace
/// `workspace_id`, holding `source`, and adds it as a project in that
/// workspace. `request_key` names this one attempt: a retry of the same
/// attempt the person asks for sends the same key, and the computer refuses
/// a key already used with other parameters (`request_key_reused`).
pub fn folder_add(
    workspace_id: &str,
    name: &str,
    source: Source<'_>,
    request_key: &str,
) -> AddRequest {
    AddRequest(Request::new(
        Op::ProjectFolderAdd,
        json!({
            "workspace_id": workspace_id,
            "name": name,
            "source": source.params(),
            "request_key": request_key,
        }),
    ))
}

/// Reads the status of job `job_id`.
pub fn folder_job(job_id: &str) -> Request {
    Request::new(Op::ProjectFolderJob, json!({"job_id": job_id}))
}

/// Opens the notices that the computer's folder jobs may have changed.
pub fn folder_jobs_watch() -> Request {
    Request::new(Op::ProjectFolderJobsWatch, json!({}))
}

/// Asks the computer to stop job `job_id`.
pub fn folder_cancel(job_id: &str) -> Request {
    Request::new(Op::ProjectFolderCancel, json!({"job_id": job_id}))
}

/// A started job, from `project.folder_add`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Started {
    pub job_id: String,
}

/// Why the computer refused to start a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddRefusal {
    /// `folder_exists`: the destination folder already exists.
    FolderExists,
    /// `git_missing`: Git isn't installed on the computer.
    GitMissing,
    /// `workspace_folder_missing`: the workspace has no folder on the
    /// computer.
    WorkspaceFolderMissing,
    /// `root_key_conflict`: a request that names an existing project
    /// asked for a folder that isn't one of that project's.
    RootKeyConflict,
    /// `project_not_found`: a request that names an existing project
    /// named one the computer doesn't know.
    ProjectNotFound,
    /// `request_key_reused`: the request's key was already used for a
    /// request with other parameters.
    KeyReused,
    /// The computer asks the person before it writes a job down, and nobody
    /// confirmed this one: nothing was started and the key wasn't used.
    NotConfirmed(Unconfirmed),
    /// Another code. Whether a job was started is not known from it.
    Other(String),
}

/// Why nobody confirmed the start of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unconfirmed {
    /// The person said no, or nobody answered in time.
    Declined,
    /// The computer has no way to ask anybody.
    CannotAsk,
    /// The computer has no approval key set up to ask with.
    NoKey,
    /// Another confirmation is still open there.
    Busy,
}

impl Unconfirmed {
    fn of(code: &str, detail: Option<&Value>) -> Option<Self> {
        let reason = detail.and_then(|detail| detail.get("reason")?.as_str());
        Some(match code {
            "operator_declined" => Self::Declined,
            "operator_confirmation_busy" => Self::Busy,
            PRESENCE_UNAVAILABLE if cannot_ask(code, detail) => Self::CannotAsk,
            PRESENCE_UNAVAILABLE if reason == Some("no_key") => Self::NoKey,
            // It asked, and the check wasn't finished in time.
            PRESENCE_UNAVAILABLE => Self::Declined,
            _ => return None,
        })
    }

    /// The words for a job on this computer: the sentence every change of
    /// Entorhinal's has for it, with the service's own advice `prompt` after
    /// it when this computer can't ask.
    pub fn words(self, prompt: Option<&OperatorPrompt>) -> Cow<'static, str> {
        let code = match self {
            Self::Declined => "operator_declined",
            Self::CannotAsk | Self::NoKey => PRESENCE_UNAVAILABLE,
            Self::Busy => "operator_confirmation_busy",
        };
        let first = presence_words(code).unwrap_or_default();
        match self {
            Self::CannotAsk => cannot_ask_words(first, prompt),
            Self::Declined | Self::NoKey | Self::Busy => first.into(),
        }
    }
}

impl AddRefusal {
    fn of(code: String, detail: Option<&Value>) -> Self {
        if let Some(why) = Unconfirmed::of(&code, detail) {
            return Self::NotConfirmed(why);
        }
        match code.as_str() {
            "folder_exists" => Self::FolderExists,
            "git_missing" => Self::GitMissing,
            "workspace_folder_missing" => Self::WorkspaceFolderMissing,
            "root_key_conflict" => Self::RootKeyConflict,
            "project_not_found" => Self::ProjectNotFound,
            "request_key_reused" => Self::KeyReused,
            _ => Self::Other(code),
        }
    }
}

/// Why the computer refused to cancel a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CancelRefusal {
    /// `folder_job_not_cancellable`: the job is registering its project or
    /// is no longer running. Its status says which.
    NotCancellable,
    /// Another code.
    Other(String),
}

impl CancelRefusal {
    fn of(code: String) -> Self {
        match code.as_str() {
            "folder_job_not_cancellable" => Self::NotCancellable,
            _ => Self::Other(code),
        }
    }
}

/// What one folder-job call came back with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T, R> {
    /// The computer's reply, read whole.
    Reply(T),
    /// The computer refused the request, with its code.
    Refused(R),
    /// A reply came that isn't one whole answer to this request. What the
    /// request did is not known.
    Unreadable,
    /// No reply came ([`Lost`]).
    Lost(Lost),
}

/// How a call that brought no reply failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// The request never left this computer, so it changed nothing.
    NotSent,
    /// The request may have arrived; what it did is not known.
    Unknown,
}

/// Where a folder job's calls go.
#[derive(Clone, Copy)]
pub enum Route<'a> {
    /// This computer's Entorhinal, over the app's own connection.
    Here(&'a SubcConsumer),
    /// The paired computer a Projects form named, through the offers seen
    /// on `binding`, the link to it the form was reviewed on. A call goes
    /// only on that link: a start or a cancel only while the computer
    /// offers all four folder-job operations with their kinds
    /// ([`DetailsCatalog::folder_jobs`]), a status read or the notices
    /// while it offers those two.
    Paired {
        catalog: &'a DetailsCatalog,
        binding: &'a Binding,
    },
}

impl Route<'_> {
    /// Sends the start of a job once, unless `cancel` was set first.
    pub async fn add(&self, add: &AddRequest, cancel: &CancelWrite) -> Answer<Started, AddRefusal> {
        let request = add.request();
        if cancel.cancelled() {
            return Answer::Lost(Lost::NotSent);
        }
        let result = match *self {
            Self::Here(consumer) => here(request.call(consumer).await),
            Self::Paired { catalog, binding } => paired(
                catalog
                    .folder_change(binding, request.op(), request.body(), WRITE_WAIT, cancel)
                    .await,
            ),
        };
        answer(request.op(), result, AddRefusal::of, started)
    }

    /// Reads the status of job `job_id` once.
    pub async fn job(&self, job_id: &str) -> Answer<JobStatus, String> {
        let request = folder_job(job_id);
        let result = match *self {
            Self::Here(consumer) => here(request.call(consumer).await),
            Self::Paired { catalog, binding } => paired(
                catalog
                    .folder_job(binding, request.body(), call_options().timeout)
                    .await,
            ),
        };
        answer(
            request.op(),
            result,
            |code, _| code,
            |body| job_status(body, job_id),
        )
    }

    /// Asks once to stop job `job_id`, unless `cancel` was set first. The
    /// reply is the job's status, which is its actual end if it had
    /// already ended.
    pub async fn cancel(
        &self,
        job_id: &str,
        cancel: &CancelWrite,
    ) -> Answer<JobStatus, CancelRefusal> {
        let request = folder_cancel(job_id);
        if cancel.cancelled() {
            return Answer::Lost(Lost::NotSent);
        }
        let result = match *self {
            Self::Here(consumer) => here(request.call(consumer).await),
            Self::Paired { catalog, binding } => paired(
                catalog
                    .folder_change(binding, request.op(), request.body(), WRITE_WAIT, cancel)
                    .await,
            ),
        };
        answer(
            request.op(),
            result,
            |code, _| CancelRefusal::of(code),
            |body| job_status(body, job_id),
        )
    }

    /// Opens the notices once. A refusal may only come at the watch's end
    /// ([`JobsWatch::next`]).
    pub async fn watch(&self) -> Result<JobsWatch, WatchEnd> {
        let request = folder_jobs_watch();
        match *self {
            Self::Here(consumer) => {
                let (target, identity, body) = wire::request(request.op(), request.params());
                consumer
                    .subscribe(target, identity, body, SubscribeOptions::default())
                    .await
                    .map(|watch| JobsWatch(Watch::Here(watch)))
                    .map_err(WatchEnd::here)
            }
            Self::Paired { catalog, binding } => catalog
                .folder_jobs_watch(
                    binding,
                    serde_json::to_vec(request.params()).expect("watch params encode"),
                    SubscribeOptions::default().route_open_timeout,
                )
                .await
                .map(JobsWatch)
                .map_err(WatchEnd::paired),
        }
    }
}

/// A call's result, with a refusal's code and detail, and an unsent request
/// told apart from one that may have arrived.
type Sent = Result<Vec<u8>, Unanswered>;

enum Unanswered {
    Refused(String, Option<Value>),
    Lost(Lost),
}

fn here(result: Result<Vec<u8>, CallError>) -> Sent {
    result.map_err(|error| match error {
        CallError::Module(refusal) => Unanswered::Refused(refusal.code, refusal.detail),
        error if maybe_sent(&error) => {
            log_line!("project folder job: {error}");
            Unanswered::Lost(Lost::Unknown)
        }
        error => {
            log_line!("project folder job not sent: {error}");
            Unanswered::Lost(Lost::NotSent)
        }
    })
}

fn paired(result: Result<Vec<u8>, PairedError>) -> Sent {
    result.map_err(|error| match error {
        PairedError::Refused { code, detail, .. } => Unanswered::Refused(code, detail),
        PairedError::Failed(reason) => {
            log_line!("project folder job: paired: {reason}");
            Unanswered::Lost(Lost::Unknown)
        }
        PairedError::NotSent(reason) => {
            log_line!("project folder job not sent: paired: {reason}");
            Unanswered::Lost(Lost::NotSent)
        }
        PairedError::OperationNotShared => {
            log_line!("project folder job not sent: the paired computer doesn't offer it");
            Unanswered::Lost(Lost::NotSent)
        }
    })
}

fn answer<T, R>(
    op: Op,
    result: Sent,
    refusal: impl FnOnce(String, Option<&Value>) -> R,
    reply: impl FnOnce(&[u8]) -> Option<T>,
) -> Answer<T, R> {
    match result {
        Ok(body) => reply(&body).map_or_else(
            || {
                log_line!("{}: a reply this app doesn't read", op.name());
                Answer::Unreadable
            },
            Answer::Reply,
        ),
        Err(Unanswered::Refused(code, detail)) => {
            log_line!("{}: refused: {code}", op.name());
            Answer::Refused(refusal(code, detail.as_ref()))
        }
        Err(Unanswered::Lost(lost)) => Answer::Lost(lost),
    }
}

/// A started job's id, from a success body `{"result": …}`.
fn started(body: &[u8]) -> Option<Started> {
    decode::<Started>(body)
        .ok()
        .filter(|started| !started.job_id.is_empty())
}

#[cfg(test)]
mod tests;
