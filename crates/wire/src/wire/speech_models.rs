//! The models that turn speech into text on this computer. The Local AI
//! Engine (`synapse`) serves five operations about them, each answered inside
//! `{"result": …}`:
//!
//! - `models.catalog {task: "transcribe"}`: one row for each model, with its
//!   size, whether it is installed and whether it can run here.
//! - `models.download {catalog_id, request_key}`: starts a download, or joins
//!   the one that runs, and answers at once with the job's state.
//! - `model.status {job_id}`: how a download stands, and how it ended.
//! - `models.download.cancel {job_id}`: stops a download and deletes what had
//!   arrived.
//! - `models.remove {catalog_id}`: deletes an installed model.
//!
//! A refusal comes inside the result too, as `{"result": {"error": …}}`.
//! Pinned by the rows in `fixtures/models-catalog-speech-v1-pretag` and the
//! downloads in `fixtures/model-download-1205`. No recording holds a download
//! that runs, fails or is stopped, nor a refused removal: those are read over
//! the made-up samples in `fixtures/speech-models-made-up`.
//!
//! [`Models`] keeps what was read and says when to read again. It never starts
//! a download by itself: a write follows one press, and one whose answer was
//! lost is followed by a read.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, log_write_refusal_parts, maybe_sent, out_of_reach, result_or_bare};

#[cfg(test)]
mod tests;

/// The module that serves the operations.
pub const MODULE_ID: &str = "synapse";

/// The engine's name for turning speech into text.
pub const TASK: &str = "transcribe";

/// How often a download's progress is read while someone looks at it.
pub const FOLLOW: Duration = Duration::from_secs(1);

/// How long the first read of the list may take before the dialog says that it
/// waits: a shorter wait would only flash the words.
pub const SLOW: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Install {
    NotInstalled,
    Installed,
    /// An older copy that can't be used until it is downloaded again.
    Stale,
    /// A state newer than this app, which claims nothing.
    #[serde(other)]
    Unknown,
}

/// Why the engine can't run a model in one of its ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NotSupportedOnPlatform,
    DeviceMissing,
    DeviceBelowFloor,
    DriverMissing,
    WorkerMissing,
    #[serde(other)]
    Unknown,
}

impl Reason {
    /// How well the reason answers "why not here?", the best answer first. A
    /// model has a row for each kind of graphics chip, so on every computer
    /// some say only that they are for another kind.
    fn rank(self) -> u8 {
        match self {
            Self::DriverMissing => 0,
            Self::WorkerMissing => 1,
            Self::DeviceBelowFloor => 2,
            Self::DeviceMissing => 3,
            Self::Unknown => 4,
            Self::NotSupportedOnPlatform => 5,
        }
    }
}

/// One way of running a model.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Backend {
    pub runnable: bool,
    /// Null while it is runnable.
    #[serde(default)]
    pub reason: Option<Reason>,
}

/// One model's row.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    task: String,
    /// Names exactly the files a download fetches.
    pub manifest_digest: String,
    pub install_state: Install,
    pub backends: Vec<Backend>,
    /// How large the files are for the ways that run here. Zero where none
    /// does, which [`Model::size`] reads as unknown.
    #[serde(default)]
    download_bytes: Option<u64>,
    /// Only while a download of the model runs, whoever started it.
    #[serde(default)]
    pub download_job_id: Option<String>,
    /// The languages it understands, as codes. An older engine sends none of
    /// the members from here on.
    #[serde(default)]
    pub languages: Option<Vec<String>>,
    #[serde(default)]
    pub publisher: Option<String>,
    /// The engine's own sentence about the model.
    #[serde(default)]
    pub note: Option<String>,
    /// How long it takes to turn a minute of speech into text, in seconds, with
    /// the [`Backend`] a job gets when it names none. Only once that one was
    /// checked on this computer.
    #[serde(default)]
    pub seconds_per_minute: Option<f64>,
}

impl Model {
    /// Whether the engine can run it on this computer in any way.
    pub fn runs(&self) -> bool {
        self.backends.iter().any(|backend| backend.runnable)
    }

    /// Why it can't run here, for a model that can't.
    pub fn reason(&self) -> Reason {
        self.backends
            .iter()
            .filter_map(|backend| backend.reason)
            .min_by_key(|reason| reason.rank())
            .unwrap_or(Reason::Unknown)
    }

    /// The size of its download, when the engine says one.
    pub fn size(&self) -> Option<u64> {
        self.download_bytes.filter(|bytes| *bytes > 0)
    }

    pub fn installed(&self) -> bool {
        self.install_state == Install::Installed
    }

    /// Whether files of it take room on this computer, usable or not.
    pub fn on_disk(&self) -> bool {
        matches!(self.install_state, Install::Installed | Install::Stale)
    }
}

/// Why a download failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The disk has less room than the download needs. Nothing was fetched.
    NoSpace,
    /// The connection or the server gave up, or the engine was started again.
    /// The next download goes on from what had arrived.
    Interrupted,
    /// A file wasn't the one it should be, and was deleted.
    Damaged,
    Other,
}

impl Failure {
    fn of(error: &Value) -> Self {
        let code = error["code"].as_str().unwrap_or_default();
        match (code, error["details"]["reason"].as_str()) {
            ("download_failed", Some("storage_full")) => Self::NoSpace,
            ("download_failed", Some("network" | "http_status")) | ("module_restarted", _) => {
                Self::Interrupted
            }
            ("artifact_invalid", _) => Self::Damaged,
            _ => Self::Other,
        }
    }
}

/// How far a download is: the bytes that arrived, and all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    /// It hasn't begun to fetch, or stands at a step newer than this app.
    Queued,
    Downloading(Progress),
    /// Everything arrived and is being checked.
    Verifying,
    Committed,
    Failed(Failure),
    Cancelled,
}

impl JobState {
    pub fn runs(self) -> bool {
        matches!(self, Self::Queued | Self::Downloading(_) | Self::Verifying)
    }
}

/// A download's state, as every operation about one answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub job: String,
    pub state: JobState,
}

/// Why the engine didn't do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The model is in use: by another model, whose id this holds, or by
    /// something that runs right now.
    InUse(Option<String>),
    /// No way of running the model works here.
    CantRun,
    /// The engine doesn't know the model or the download any more.
    Unknown,
    Other,
}

impl Refusal {
    fn of(code: &str, details: Option<&Value>) -> Self {
        match code {
            "model_in_use" => {
                let holders = details.and_then(|details| details["holders"].as_array());
                Self::InUse(holders.into_iter().flatten().find_map(|holder| {
                    (holder["kind"] == "installed_model")
                        .then(|| holder["model_id"].as_str().map(str::to_owned))
                        .flatten()
                }))
            }
            "backend_unavailable" => Self::CantRun,
            "unknown_model" | "invalid_request" => Self::Unknown,
            _ => Self::Other,
        }
    }
}

/// The result of a reply, or the refusal that stands in its place. A failed
/// download has an `error` too, beside its state.
fn result(op: Op, body: &[u8]) -> Result<Result<Value, Refusal>, String> {
    let result = result_or_bare(body).map_err(|error| error.to_string())?;
    let error = &result["error"];
    let Some(code) = error["code"].as_str().filter(|_| result["state"].is_null()) else {
        return Ok(Ok(result));
    };
    let details = error.get("details");
    let message = error["message"].as_str().unwrap_or_default();
    log_write_refusal_parts(MODULE_ID, op.name(), code, message, details);
    Ok(Err(Refusal::of(code, details)))
}

/// The models of a `models.catalog` reply that turn speech into text. A row
/// this app can't read is left out and logged, so the others still show.
pub fn catalog(body: &[u8]) -> Result<Vec<Model>, String> {
    #[derive(Deserialize)]
    struct List {
        models: Vec<Value>,
    }
    let list = result(Op::SpeechModels, body)?.map_err(|refusal| format!("{refusal:?}"))?;
    let list: List = serde_json::from_value(list).map_err(|error| error.to_string())?;
    let sent = list.models.len();
    let rows: Vec<Model> = list
        .models
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    if rows.len() < sent {
        crate::log_line!(
            "models.catalog: {} of {sent} rows couldn't be read",
            sent - rows.len()
        );
    }
    Ok(rows.into_iter().filter(|row| row.task == TASK).collect())
}

fn job_status(result: Value) -> Result<Status, String> {
    #[derive(Deserialize)]
    struct Wire {
        job_id: String,
        state: String,
        /// Both only while it downloads.
        #[serde(default)]
        bytes_done: Option<u64>,
        #[serde(default)]
        bytes_total: Option<u64>,
        /// Only when it failed.
        #[serde(default)]
        error: Value,
    }
    let wire: Wire = serde_json::from_value(result).map_err(|error| error.to_string())?;
    let state = match wire.state.as_str() {
        "downloading" => match (wire.bytes_done, wire.bytes_total) {
            (Some(done), Some(total)) if total > 0 => {
                let done = done.min(total);
                JobState::Downloading(Progress { done, total })
            }
            _ => JobState::Queued,
        },
        "verifying" => JobState::Verifying,
        "committed" => JobState::Committed,
        "failed" => {
            let code = wire.error["code"].as_str().unwrap_or_default();
            crate::log_line!("models.download: the download failed: code={code:?}");
            JobState::Failed(Failure::of(&wire.error))
        }
        "cancelled" => JobState::Cancelled,
        // The person can only wait through a step this app doesn't know, too.
        _ => JobState::Queued,
    };
    Ok(Status {
        job: wire.job_id,
        state,
    })
}

/// A read that brought nothing. The log says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread;

/// What a read of the list came to.
pub fn catalog_reply(reply: Result<Vec<u8>, CallError>) -> Result<Vec<Model>, Unread> {
    match reply {
        Ok(body) => catalog(&body).map_err(|error| {
            crate::log_line!("models.catalog: an answer this app can't read: {error}");
            Unread
        }),
        Err(error) => {
            // For the log alone: the dialog says the same whatever the cause.
            let _ = out_of_reach(MODULE_ID, &error);
            Err(Unread)
        }
    }
}

/// What a read of one download came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Stands(Status),
    /// The engine has forgotten it.
    Unknown,
    Unread,
}

pub fn status_reply(reply: Result<Vec<u8>, CallError>) -> Followed {
    let op = Op::SpeechModelStatus;
    let body = match reply {
        Ok(body) => body,
        Err(error) => {
            let _ = out_of_reach(MODULE_ID, &error);
            return Followed::Unread;
        }
    };
    match result(op, &body) {
        Ok(Ok(value)) => match job_status(value) {
            Ok(status) => Followed::Stands(status),
            Err(error) => {
                crate::log_line!("{}: an answer this app can't read: {error}", op.name());
                Followed::Unread
            }
        },
        Ok(Err(Refusal::Unknown)) => Followed::Unknown,
        Ok(Err(_)) => Followed::Unread,
        Err(error) => {
            crate::log_line!("{}: an answer this app can't read: {error}", op.name());
            Followed::Unread
        }
    }
}

/// What a press asks for, about one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// `key` names this one download: the engine starts no second one for a
    /// request that comes again with the same key.
    Download {
        key: String,
    },
    Stop {
        job: String,
    },
    Remove,
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Download { .. } => Op::SpeechModelDownload,
            Self::Stop { .. } => Op::SpeechModelStop,
            Self::Remove => Op::SpeechModelRemove,
        }
    }

    /// The request's params, for the model `id`.
    pub fn params(&self, id: &str) -> Value {
        match self {
            Self::Download { key } => json!({ "catalog_id": id, "request_key": key }),
            Self::Stop { job } => json!({ "job_id": job }),
            Self::Remove => json!({ "catalog_id": id }),
        }
    }
}

/// What a write's call came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// How the download it started or stopped stands.
    Job(Status),
    Removed,
    Refused(Refusal),
    /// It never left this computer, for the reason these words give.
    NotSent(String),
    /// No answer came, or one this app can't read: it may have been taken.
    Lost,
}

/// Reads the reply to `write`.
pub fn answer(write: &Write, reply: Result<Vec<u8>, CallError>) -> Answer {
    let name = write.op().name();
    let body = match reply {
        Ok(body) => body,
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal(MODULE_ID, name, &refusal);
            return Answer::Refused(Refusal::of(&refusal.code, refusal.detail.as_ref()));
        }
        Err(error) => {
            let words = out_of_reach(MODULE_ID, &error);
            return if maybe_sent(&error) {
                Answer::Lost
            } else {
                Answer::NotSent(words)
            };
        }
    };
    let read = result(write.op(), &body).and_then(|result| match (result, write) {
        (Err(refusal), _) => Ok(Answer::Refused(refusal)),
        (Ok(value), Write::Remove) if value["catalog_id"].is_string() => Ok(Answer::Removed),
        (Ok(_), Write::Remove) => Err("no model named".into()),
        (Ok(value), _) => job_status(value).map(Answer::Job),
    });
    read.unwrap_or_else(|error| {
        crate::log_line!("{name}: an answer this app can't read: {error}");
        Answer::Lost
    })
}

/// Reads the list of models, once.
pub async fn read(consumer: &SubcConsumer) -> Result<Vec<Model>, Unread> {
    let (target, identity, body) = super::request(Op::SpeechModels, &json!({ "task": TASK }));
    catalog_reply(super::call(consumer, target, identity, body, call_options()).await)
}

/// Reads how the download `job` stands, once.
pub async fn follow(consumer: &SubcConsumer, job: &str) -> Followed {
    let params = json!({ "job_id": job });
    let (target, identity, body) = super::request(Op::SpeechModelStatus, &params);
    status_reply(super::call(consumer, target, identity, body, call_options()).await)
}

/// Sends `write` for the model `id`, once.
pub async fn send(consumer: &SubcConsumer, write: &Write, id: &str) -> Answer {
    let (target, identity, body) = super::request(write.op(), &write.params(id));
    answer(
        write,
        super::call(consumer, target, identity, body, call_options()).await,
    )
}

/// Why a press didn't lead to what it asked for, until the next press or until
/// the dialog is opened again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Refused(Refusal),
    NotSent(String),
    /// The answer was lost, and the read after it says that nothing came of
    /// the press.
    NothingCame,
    /// The answer was lost, and so was the read after it.
    NobodyKnows,
}

/// A model's download as last heard of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    id: String,
    pub state: JobState,
    /// How far it was when it last said so, which one that failed doesn't.
    pub got: Option<Progress>,
    /// When a read of it was last answered. None asks for one at once.
    answered: Option<Instant>,
    asked: bool,
}

impl Job {
    fn new(status: Status) -> Self {
        let mut job = Self {
            id: status.job,
            state: JobState::Queued,
            got: None,
            answered: None,
            asked: false,
        };
        job.stand(status.state);
        job
    }

    /// The engine's id for it, which stopping it names.
    pub fn id(&self) -> &str {
        &self.id
    }

    fn stand(&mut self, state: JobState) {
        if let JobState::Downloading(progress) = state {
            self.got = Some(progress);
        }
        self.state = state;
    }
}

/// A write whose answer is awaited.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    write: Write,
    /// The answer was lost, and the read that follows says what became of it.
    lost: bool,
}

/// One read of the list. Its answer counts only while nothing newer is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(u64);

/// A read that is due, already noted as sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    List(Ticket),
    /// The download `job` of the model `id`.
    Job {
        id: String,
        job: String,
    },
}

/// The models as far as this app knows, their downloads, and when to read
/// again.
#[derive(Debug, Default)]
pub struct Models {
    rows: Option<Vec<Model>>,
    /// The last read of the list brought nothing.
    unread: bool,
    /// The last download of each model that has one to tell of, by the
    /// model's id.
    jobs: BTreeMap<String, Job>,
    sent: BTreeMap<String, Sent>,
    trouble: BTreeMap<String, (Write, Trouble)>,
    /// The key of each download that was asked for and whose job isn't known
    /// yet. A press that asks again takes the same one.
    keys: BTreeMap<String, String>,
    /// Numbers the reads of the list and what happened between them.
    serial: u64,
    /// A read that left before this one says nothing about what a write, or
    /// the end of a download, changed after it.
    counts_from: u64,
    reading: Option<Ticket>,
    /// Since when a first list is awaited.
    waits_since: Option<Instant>,
    slow: bool,
    /// A read of the list is due as soon as the dialog is in sight.
    due: bool,
}

impl Models {
    /// The models as last read. None before a first read was answered.
    pub fn rows(&self) -> Option<&[Model]> {
        self.rows.as_deref()
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.rows()?.iter().find(|row| row.id == id)
    }

    /// Whether the last read of the list brought nothing.
    pub fn unread(&self) -> bool {
        self.unread
    }

    /// Whether the first list has been awaited long enough to say so.
    pub fn slow(&self) -> bool {
        self.slow
    }

    /// The model's last download, unless it ended with the model installed.
    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.get(id)
    }

    /// The write on the model `id` whose answer is awaited.
    pub fn sending(&self, id: &str) -> Option<&Write> {
        self.sent.get(id).map(|sent| &sent.write)
    }

    /// Why the last press on the model `id` came to nothing.
    pub fn trouble(&self, id: &str) -> Option<(&Write, &Trouble)> {
        self.trouble
            .get(id)
            .map(|(write, trouble)| (write, trouble))
    }

    /// The dialog came into sight, its window came forward or the connection
    /// came back: the list and every download that runs are read once.
    pub fn look(&mut self) {
        self.due = true;
        for job in self.jobs.values_mut() {
            job.answered = None;
        }
    }

    /// The person asks to look again: a list that couldn't be read is awaited
    /// like a first one.
    pub fn look_again(&mut self) {
        self.look();
        self.unread &= self.rows.is_some();
    }

    /// Forgets what earlier presses came to, as the dialog is opened afresh. A
    /// download that failed stays: nobody may have seen it yet.
    pub fn put_away(&mut self) {
        self.trouble.clear();
        self.jobs.retain(|_, job| job.state != JobState::Cancelled);
    }

    fn begin(&mut self, id: &str, write: Write) -> Write {
        self.trouble.remove(id);
        let sent = Sent {
            write: write.clone(),
            lost: false,
        };
        self.sent.insert(id.to_owned(), sent);
        self.newer();
        write
    }

    /// Notes a press on Download for the model `id` and gives the write to
    /// send. None while an earlier write there awaits its answer, and while a
    /// download of it runs. `fresh` makes the key, unless an earlier press's
    /// download may exist: then its key goes again.
    pub fn download(&mut self, id: &str, fresh: impl FnOnce() -> String) -> Option<Write> {
        if self.sent.contains_key(id) || self.job(id).is_some_and(|job| job.state.runs()) {
            return None;
        }
        self.jobs.remove(id);
        let key = self.keys.entry(id.to_owned()).or_insert_with(fresh).clone();
        Some(self.begin(id, Write::Download { key }))
    }

    /// Notes a press on Stop. None unless a download of the model runs.
    pub fn stop(&mut self, id: &str) -> Option<Write> {
        if self.sent.contains_key(id) {
            return None;
        }
        let job = self.job(id).filter(|job| job.state.runs())?.id.clone();
        Some(self.begin(id, Write::Stop { job }))
    }

    /// Notes a press on Remove. None while another write there is under way.
    pub fn remove(&mut self, id: &str) -> Option<Write> {
        let removable = !self.sent.contains_key(id) && self.model(id)?.on_disk();
        removable.then(|| self.begin(id, Write::Remove))
    }

    /// From here on an answer to a read of the list that has already left is
    /// old.
    fn newer(&mut self) {
        self.serial += 1;
        self.counts_from = self.serial;
    }

    /// Takes the answer to the write on the model `id`.
    pub fn answered(&mut self, id: &str, answer: Answer) {
        let Some(sent) = self.sent.get_mut(id) else {
            return;
        };
        let write = sent.write.clone();
        self.due = true;
        let trouble = match answer {
            Answer::Lost => {
                sent.lost = true;
                if let Some(job) = self.jobs.get_mut(id) {
                    job.answered = None;
                }
                self.newer();
                return;
            }
            Answer::Job(status) => {
                self.keys.remove(id);
                self.stands(id, status);
                None
            }
            Answer::Removed => {
                self.jobs.remove(id);
                self.set_install(id, Install::NotInstalled);
                None
            }
            Answer::Refused(refusal) => {
                // The engine started nothing under this key, and may have
                // refused the key itself.
                self.keys.remove(id);
                let gone = matches!(write, Write::Stop { .. }) && refusal == Refusal::Unknown;
                if gone {
                    self.jobs.remove(id);
                    None
                } else {
                    Some(Trouble::Refused(refusal))
                }
            }
            Answer::NotSent(words) => Some(Trouble::NotSent(words)),
        };
        self.sent.remove(id);
        if let Some(trouble) = trouble {
            self.trouble.insert(id.to_owned(), (write, trouble));
        }
        self.newer();
    }

    fn set_install(&mut self, id: &str, state: Install) {
        let rows = self.rows.as_deref_mut().unwrap_or_default();
        if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
            row.install_state = state;
            row.download_job_id = None;
        }
    }

    /// Notes how a download of the model `id` stands.
    fn stands(&mut self, id: &str, status: Status) {
        let state = status.state;
        match self.jobs.get_mut(id).filter(|job| job.id == status.job) {
            Some(job) => job.stand(state),
            None => {
                self.jobs.insert(id.to_owned(), Job::new(status));
            }
        }
        if state == JobState::Committed {
            // Shown as installed at once; the list says the same when it is
            // read again.
            self.jobs.remove(id);
            self.set_install(id, Install::Installed);
        }
        if !state.runs() {
            self.newer();
            self.due = true;
        }
        self.overtake(id, state.runs());
    }

    /// Drops what an earlier press on Download or Stop came to, once a
    /// download of the model `id` runs, or runs no more. A Stop that still
    /// awaits its answer then has nothing left to wait for: a download that
    /// ended is read no more, so a lost answer would never be settled.
    fn overtake(&mut self, id: &str, runs: bool) {
        if !runs && matches!(self.sending(id), Some(Write::Stop { .. })) {
            self.sent.remove(id);
        }
        self.trouble.retain(|held, (write, _)| {
            let over = match write {
                Write::Download { .. } => runs,
                Write::Stop { .. } => !runs,
                Write::Remove => false,
            };
            held != id || !over
        });
    }

    /// The reads that are due now, noted as sent. `in_sight` says whether a
    /// window shows the dialog: out of sight nothing is read.
    pub fn next_reads(&mut self, in_sight: bool, now: Instant) -> Vec<Ask> {
        let mut asks = Vec::new();
        if !in_sight {
            return asks;
        }
        if self.due && self.reading.is_none() {
            self.due = false;
            self.serial += 1;
            let ticket = Ticket(self.serial);
            self.reading = Some(ticket);
            if self.rows.is_none() && !self.unread {
                self.waits_since.get_or_insert(now);
            }
            asks.push(Ask::List(ticket));
        }
        for (id, job) in &mut self.jobs {
            if job.wait(now).is_some_and(|wait| wait.is_zero()) {
                job.asked = true;
                asks.push(Ask::Job {
                    id: id.clone(),
                    job: job.id.clone(),
                });
            }
        }
        asks
    }

    /// How long until something is due again while the dialog is in sight.
    pub fn due_in(&self, in_sight: bool, now: Instant) -> Option<Duration> {
        if !in_sight {
            return None;
        }
        let slow = self
            .waits_since
            .filter(|_| !self.slow)
            .map(|since| (since + SLOW).saturating_duration_since(now));
        self.jobs
            .values()
            .filter_map(|job| job.wait(now))
            .chain(slow)
            .min()
    }

    /// Notes that the first list takes long enough to say so. Returns whether
    /// that is new.
    pub fn grew_slow(&mut self, now: Instant) -> bool {
        let slow = self.waits_since.is_some_and(|since| now >= since + SLOW);
        let new = slow && !self.slow;
        self.slow |= slow;
        new
    }

    /// Takes the answer to the read `ticket` of the list. Returns whether what
    /// a window shows changed.
    pub fn list_answered(&mut self, ticket: Ticket, answer: Result<Vec<Model>, Unread>) -> bool {
        if self.reading != Some(ticket) {
            return false;
        }
        self.reading = None;
        if ticket.0 < self.counts_from {
            // It left before a write did, or before a download ended: what it
            // says may be over already.
            self.due = true;
            return false;
        }
        self.waits_since = None;
        let mut changed = std::mem::take(&mut self.slow);
        let unread = answer.is_err();
        changed |= self.unread != unread;
        self.unread = unread;
        if let Ok(rows) = answer {
            changed |= self.rows.as_ref() != Some(&rows);
            for row in &rows {
                changed |= self.found(row);
            }
            self.rows = Some(rows);
        }
        changed | self.settle_lost(unread)
    }

    /// Takes over what the newly read `row` says of its model's download.
    fn found(&mut self, row: &Model) -> bool {
        let held = self.jobs.get(&row.id);
        match &row.download_job_id {
            Some(job) if held.is_none_or(|held| held.id != *job) => {
                let status = Status {
                    job: job.clone(),
                    state: JobState::Queued,
                };
                self.jobs.insert(row.id.clone(), Job::new(status));
                self.keys.remove(&row.id);
                self.overtake(&row.id, true);
                true
            }
            // It was installed by a later download, which another program
            // asked for.
            None if row.installed() && held.is_some_and(|held| !held.state.runs()) => {
                self.jobs.remove(&row.id);
                true
            }
            _ => false,
        }
    }

    /// Settles the downloads and removals whose answer was lost, by the list
    /// just read, or by its failure.
    fn settle_lost(&mut self, unread: bool) -> bool {
        let lost: Vec<(String, Write)> = self
            .sent
            .iter()
            .filter(|(_, sent)| sent.lost && !matches!(sent.write, Write::Stop { .. }))
            .map(|(id, sent)| (id.clone(), sent.write.clone()))
            .collect();
        let any = !lost.is_empty();
        for (id, write) in lost {
            self.sent.remove(&id);
            let row = self.model(&id);
            let done = match write {
                Write::Remove => row.is_none_or(|row| !row.on_disk()),
                _ => row.is_some_and(Model::installed) || self.jobs.contains_key(&id),
            };
            if !unread && done {
                self.keys.remove(&id);
                continue;
            }
            let trouble = if unread {
                Trouble::NobodyKnows
            } else {
                Trouble::NothingCame
            };
            self.trouble.insert(id, (write, trouble));
        }
        any
    }

    /// Takes the answer to a read of the download `job` of the model `id`.
    /// Returns whether what a window shows changed.
    pub fn job_answered(&mut self, id: &str, job: &str, answer: Followed, now: Instant) -> bool {
        let Some(held) = self.jobs.get_mut(id).filter(|held| held.id == job) else {
            return false;
        };
        held.asked = false;
        held.answered = Some(now);
        // A download that ended stays ended, whatever a read that left before
        // says.
        if !held.state.runs() {
            return false;
        }
        let before = held.state;
        let unread = answer == Followed::Unread;
        match answer {
            Followed::Stands(status) if status.job == job => self.stands(id, status),
            Followed::Unknown => {
                self.jobs.remove(id);
                self.due = true;
                self.overtake(id, false);
            }
            Followed::Stands(_) | Followed::Unread => {}
        }
        let after = self.jobs.get(id).map(|held| held.state);
        let mut changed = after != Some(before);
        if self.sent.get(id).is_some_and(|sent| sent.lost)
            && let Some(sent) = self.sent.remove(id)
        {
            changed = true;
            if after.is_some_and(JobState::runs) {
                let trouble = if unread {
                    Trouble::NobodyKnows
                } else {
                    Trouble::NothingCame
                };
                self.trouble.insert(id.to_owned(), (sent.write, trouble));
            }
        }
        changed
    }

    /// The models as rows a picture or a test gives.
    pub fn shown(rows: Vec<Model>) -> Self {
        let mut models = Self::default();
        for row in &rows {
            models.found(row);
        }
        models.rows = Some(rows);
        models
    }

    /// The same with `status` as the state of a download of the model `id`.
    pub fn with_job(mut self, id: &str, status: Status) -> Self {
        self.stands(id, status);
        self
    }
}

impl Job {
    /// How long until it is read again: none while it doesn't run or an
    /// answer is awaited.
    fn wait(&self, now: Instant) -> Option<Duration> {
        (self.state.runs() && !self.asked).then(|| {
            self.answered.map_or(Duration::ZERO, |at| {
                (at + FOLLOW).saturating_duration_since(now)
            })
        })
    }
}
