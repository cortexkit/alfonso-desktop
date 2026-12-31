//! Turning a recording into text through Voice & Media (Colliculus), and
//! routing's pick of the engine for it.
//!
//! The app calls Colliculus on this computer. `context.for_agent` gives an
//! Alfonso's word list, which biases recognition toward its names, and its
//! privacy, which says whether audio may leave the computer. A recording
//! goes up as a WAV upload (`media.upload_begin`, framed
//! `media.upload_append` pieces, `media.upload_commit`), then `media.submit`
//! starts a job under routing's decision, `media.status` is read until the
//! job is over, and `media.result` gives the text.
//!
//! Routing's `route.select` (consumer `colliculus.voice_message`, kind
//! `transcribe`) picks the engine; this computer's recognizer is offered to
//! it as a local candidate. The request and the reading of its answer are
//! [`route_params`] and [`routed`], so following routing's published
//! samples changes only those two.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::conn::{CancelWrite, Conn, Write};
use super::{Op, call_options, decode};
use crate::voice::engine::{Audio, Decision, JOB_LIMIT, JOB_POLL, Routed};
use crate::voice::{End, Outcome};

pub mod engines;
mod preview;
pub use preview::{Availability, preview};

/// Routing's name for the desktop's and the phone's voice messages.
pub const CONSUMER: &str = "colliculus.voice_message";
/// Voice & Media, the module that takes the recordings.
const MEDIA: &str = "colliculus";
pub const KIND: &str = "transcribe";
pub const MIME: &str = "audio/wav";

/// The most of a recording one framed append carries.
pub const PIECE: usize = 1024 * 1024;

/// An Alfonso's word list and privacy, as Colliculus answers them.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub audio: Audio,
    /// The version covers both the word list and its privacy settings.
    pub version: Option<String>,
    pub bias_remote: bool,
    /// Keep the service's order in the cache. Each recording ranks its own copy.
    pub terms: Vec<Value>,
}

#[derive(Deserialize)]
struct PackReply {
    privacy: PrivacyReply,
    terms: Vec<Value>,
    version: Option<String>,
}

#[derive(Deserialize)]
struct PrivacyReply {
    transcribe: Transcribe,
}

#[derive(Deserialize)]
struct Transcribe {
    media: String,
    /// A service that does not state this permission cannot send hints online.
    #[serde(default)]
    bias_remote: bool,
}

pub fn pack_params(agent: &str) -> Value {
    json!({ "agent_id": agent, "purpose": "bias" })
}

fn refresh_params(agent: &str, previous: Option<&Pack>) -> Value {
    let mut params = pack_params(agent);
    if let Some(version) = previous.and_then(|pack| pack.version.as_deref()) {
        params["if_version"] = json!(version);
    }
    params
}

/// Reads `context.for_agent`'s reply.
pub fn pack(body: &[u8]) -> Result<Pack, serde_json::Error> {
    let reply: PackReply = decode(body)?;
    Ok(Pack {
        audio: Audio::from_wire(&reply.privacy.transcribe.media),
        version: reply.version.filter(|v| !v.trim().is_empty()),
        bias_remote: reply.privacy.transcribe.bias_remote,
        terms: reply.terms,
    })
}

fn refreshed(body: &[u8], previous: Option<Pack>) -> Option<Pack> {
    let result: Value = decode(body).ok()?;
    if let Some(unchanged) = result.get("unchanged") {
        let version = result["version"].as_str();
        return previous.filter(|old| {
            unchanged == true
                && version.is_some()
                && version == old.version.as_deref()
                && result.get("terms").is_none()
                && result.get("privacy").is_none()
        });
    }
    pack(body).ok()
}

/// Reads an Alfonso's word list and privacy.
pub async fn read_pack(conn: &Conn, agent: &str, previous: Option<Pack>) -> Option<Pack> {
    let body = conn
        .call(
            Op::ColliculusContextForAgent,
            &refresh_params(agent, previous.as_ref()),
            call_options(),
        )
        .await
        .ok()?;
    refreshed(&body, previous)
}

/// Says that a recording has begun, so that the speech model this computer
/// would use is ready when the recording ends. It names no engine, because
/// Voice & Media knows which one it would take, and carries nothing of the
/// recording. No answer matters: without it, the text only comes later.
pub async fn prepare(conn: &Conn) {
    let _ = conn
        .call(Op::ColliculusPrepare, &prepare_params(), call_options())
        .await;
}

fn prepare_params() -> Value {
    json!({ "kind": KIND })
}

/// This computer's recognizer, as routing weighs it beside remote engines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCandidate {
    pub provider: &'static str,
    pub model: &'static str,
    /// The languages it recognizes, as tags such as `en-US`.
    pub languages: Vec<String>,
    /// How many phrases of a word list it takes, if it takes one.
    pub bias_phrases: Option<usize>,
}

/// What one recording needs of an engine.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The WAV file's size in bytes.
    pub input_bytes: usize,
    pub length: Duration,
    pub audio: Audio,
    /// Whether a word list goes with it.
    pub bias: bool,
    pub local: Option<&'a LocalCandidate>,
    /// An engine that just failed at this recording and isn't to be named
    /// again ([`Decision::next_without`]).
    pub without: Option<&'a str>,
}

/// `route.select`'s params for one recording.
pub fn route_params(wanted: &Wanted) -> Value {
    let mut params = json!({});
    // Voice and Media can offer an engine on this computer even without a
    // system recognizer. Its time limit is independent of its byte limit.
    let mut requirements = json!({
        "duration_ms": wanted.length.as_millis() as u64,
        "format": MIME,
        "input_bytes": wanted.input_bytes,
    });
    if let Some(local) = wanted.local {
        if let Some(language) = local.languages.first() {
            requirements["language"] = json!(language);
        }
        let mut candidate = json!({
            "formats": [MIME],
            "kind": KIND,
            "languages": local.languages,
            // A recording is turned into text after it ends, while the
            // person waits: not as they speak.
            "latency_class": "interactive",
            "local": true,
            "max_duration_ms": crate::voice::LONGEST.as_millis() as u64,
            "max_input_bytes": longest_wav(),
            "model": local.model,
            "provider": local.provider,
        });
        if let Some(max) = local.bias_phrases {
            candidate["bias_limit"] = json!({ "max": max, "unit": "phrases" });
        }
        params["caller_local"] = json!([candidate]);
    }
    if wanted.bias {
        requirements["bias"] = json!(true);
    }
    if let Some(engine) = wanted.without {
        params["exclude"] = json!([engine]);
    }
    params["consumer"] = json!(CONSUMER);
    params["kind"] = json!(KIND);
    params["privacy"] = json!(wanted.audio.wire());
    params["requirements"] = requirements;
    params
}

/// The size of the longest recording's WAV file.
pub fn longest_wav() -> u64 {
    crate::voice::WAV_HEADER as u64
        + crate::voice::LONGEST.as_secs() * u64::from(crate::voice::SAMPLE_RATE) * 2
}

#[derive(Deserialize)]
struct Selected {
    decision_id: String,
    engine: SelectedEngine,
}

#[derive(Deserialize)]
struct SelectedEngine {
    caller_local: bool,
    /// Runs on the computer that answered. Older versions of routing leave
    /// it out, and they know no such engine.
    #[serde(default)]
    local: bool,
    /// Older versions leave it out, too; it only names such an engine.
    #[serde(default)]
    provider: String,
    model: String,
    /// A caller-local engine is served by no module.
    module: Option<String>,
}

/// What `route.select`'s answer means for a recording.
pub fn routed(result: Result<Vec<u8>, CallError>) -> Routed {
    match result {
        Ok(body) => match decode::<Selected>(&body) {
            Ok(selected) if selected.engine.caller_local => Routed::Local,
            // Routing can name an engine of another module, as a model on this
            // computer that the Local AI Engine runs. A recording goes to Voice
            // & Media alone, which doesn't know that model.
            Ok(Selected { engine, .. })
                if engine
                    .module
                    .as_deref()
                    .is_some_and(|module| module != MEDIA) =>
            {
                Routed::NoRoute
            }
            Ok(selected) => Routed::Remote(Decision {
                decision_id: selected.decision_id,
                runs_here: (selected.engine.local)
                    .then(|| format!("{}/{}", selected.engine.provider, selected.engine.model)),
                model: selected.engine.model,
                module: selected.engine.module,
            }),
            Err(error) => {
                log_line!("voice: routing's answer is unreadable: {error}");
                Routed::Unreachable
            }
        },
        Err(CallError::Module(refusal)) if refusal.code == "consumer_not_owned" => Routed::NotOwned,
        Err(CallError::Module(refusal)) if refusal.code == "no_route" => Routed::NoRoute,
        Err(CallError::CapabilityUnprovided { .. }) => Routed::NotOwned,
        Err(error) => {
            log_line!("voice: routing couldn't pick an engine: {error}");
            Routed::Unreachable
        }
    }
}

/// The most times routing is asked for one recording's engine.
const SELECT_TRIES: usize = 4;
/// The longest wait that routing may ask for before the next try.
const SELECT_WAIT_MOST: Duration = Duration::from_secs(5);

/// How long to wait before routing is asked again: it has no current list of the
/// vault's keys, as after the computer slept, and says when it expects one.
fn not_ready(result: &Result<Vec<u8>, CallError>) -> Option<Duration> {
    let Err(CallError::Module(refusal)) = result else {
        return None;
    };
    if refusal.code != "routing_not_ready" {
        return None;
    }
    let detail = refusal.detail.as_ref()?;
    let after = detail.get("retry_after_ms")?.as_u64()?;
    let again = detail.get("retryable").and_then(Value::as_bool) != Some(false);
    again.then(|| Duration::from_millis(after).min(SELECT_WAIT_MOST))
}

/// Asks routing for the engine for one recording.
pub async fn select(conn: &Conn, wanted: &Wanted<'_>) -> Routed {
    let Conn::Here(consumer) = conn else {
        return Routed::Unreachable;
    };
    let params = &route_params(wanted);
    let ask = || super::call_routing(consumer, Op::RoutingSelect, params, call_options());
    routed(select_with(ask).await)
}

/// Asks with `ask` until routing is ready, a few times at most.
///
/// Not `impl AsyncFn`: the app runs this on another thread, and the compiler
/// can't tell that such a closure's future may go there.
async fn select_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    ask: impl Fn() -> F,
) -> Result<Vec<u8>, CallError> {
    for _ in 1..SELECT_TRIES {
        let result = ask().await;
        match not_ready(&result) {
            Some(wait) => tokio::time::sleep(wait).await,
            None => return result,
        }
    }
    ask().await
}

/// The SHA-256 of `bytes`, as hex.
pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn begin_params(wav: &[u8]) -> Value {
    json!({ "bytes": wav.len(), "mime": MIME, "sha256": sha256(wav) })
}

/// The params of a framed append's head; the piece goes as its payload.
pub fn append_params(upload_id: &str, offset: usize) -> Value {
    json!({ "offset": offset, "upload_id": upload_id })
}

pub fn upload_params(upload_id: &str) -> Value {
    json!({ "upload_id": upload_id })
}

/// One recording handed to Voice & Media under routing's `decision`.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    /// The box's Alfonso, whose word list it is.
    pub agent: Option<&'a str>,
    /// The app's own id for the job, the same for a repeat of one request.
    pub client_job_id: &'a str,
    pub decision: &'a Decision,
    /// The committed upload's id.
    pub object_id: &'a str,
    pub bytes: usize,
    pub sha256: &'a str,
    pub terms: &'a [Value],
    /// The successful selection specifically required an engine that takes hints.
    pub bias_required: bool,
    pub bias_remote: bool,
}

impl<'a> Job<'a> {
    fn permitted_terms(&self) -> &'a [Value] {
        if self.bias_required
            && self.decision.module.as_deref() == Some(MEDIA)
            && (self.bias_remote || self.decision.runs_here.is_some())
        {
            self.terms
        } else {
            &[]
        }
    }
}

pub fn submit_params(job: &Job) -> Value {
    let mut input = json!({
        "audio": {
            "bytes": job.bytes,
            "mime": MIME,
            "object_id": job.object_id,
            "sha256": job.sha256,
        },
    });
    let terms = job.permitted_terms();
    if !terms.is_empty() {
        input["bias"] = json!({ "terms": terms });
    }
    let mut params = json!({
        "client_job_id": job.client_job_id,
        "decision_id": job.decision.decision_id,
        "input": input,
        "kind": KIND,
        "model": job.decision.model,
    });
    if let Some(agent) = job.agent {
        params["agent_id"] = json!(agent);
    }
    params
}

pub fn job_params(job_id: &str) -> Value {
    json!({ "job_id": job_id })
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Began {
    pub upload_id: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Received {
    pub received: u64,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct UploadState {
    pub received: u64,
    pub state: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Committed {
    pub bytes: u64,
    pub sha256: String,
    pub state: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Submitted {
    pub job_id: String,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct JobState {
    pub status: String,
    /// Only a failed job says why.
    pub failure: Option<Value>,
}

/// What to do after reading a job's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Queued or running: read it again after [`JOB_POLL`].
    Wait,
    /// Done: read its result.
    Read,
    /// Failed, or a state this build doesn't know.
    Failed,
}

pub fn next(state: &JobState) -> Next {
    match state.status.as_str() {
        "queued" | "running" => Next::Wait,
        "done" => Next::Read,
        _ => Next::Failed,
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct JobResult {
    pub text: String,
    pub no_speech: bool,
}

/// What a finished job's result means for the box.
pub fn outcome(result: JobResult) -> Outcome {
    if result.no_speech {
        Outcome::Ended(End::NoSpeech)
    } else {
        Outcome::Text(result.text)
    }
}

/// What a refused `media.submit` means: an engine whose limits the
/// recording exceeds can't handle it; a spending limit was reached, with
/// an approval card for it open or not (`colliculus-own-spend-limit-v1`);
/// anything else couldn't turn it into text.
pub fn submit_refused(refusal: &subc_protocol::ErrorBody) -> End {
    match refusal.code.as_str() {
        "input_too_large" => End::NoEngine,
        "spend_limit_reached" => {
            let detail = refusal.detail.as_ref();
            let reason = detail
                .and_then(|detail| detail.get("limit")?.get("reason"))
                .and_then(Value::as_str);
            crate::spend_pause::voice_message_held(reason, sentences::Language::English)
                .map_or_else(
                    || End::SpendLimit {
                        card: detail
                            .and_then(|detail| detail.get("card_id"))
                            .and_then(Value::as_str)
                            .is_some(),
                    },
                    End::SpendHeld,
                )
        }
        _ => End::Failed,
    }
}

/// What a job that failed after it was taken means. Unlike a refusal, its
/// failure's `detail` is flat: `reason` and `scope` stand in it themselves
/// (`spend-limit-v1.1`).
pub fn job_failed(failure: Option<&Value>) -> End {
    let member = |name: &str| failure?.get("detail")?.get(name)?.as_str();
    match failure.and_then(|failure| failure.get("code")?.as_str()) {
        Some("spend_limit_reached") => End::SpendHeld(crate::spend_pause::voice_message_ended(
            member("reason"),
            member("scope"),
            sentences::Language::English,
        )),
        _ => End::Failed,
    }
}

/// Whether a refused `media.result` means the job isn't over yet.
pub fn not_done(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "job_not_done")
}

/// Uploads `wav`, submits it as `job` describes (its `object_id`,
/// `bytes` and `sha256` are filled here) and waits for the text. Every
/// step goes through `write`, so cancelling it stops the steps not yet
/// taken; a cancelled run ends as failed, which the app no longer shows.
pub async fn transcribe(write: &Write, cancel: &CancelWrite, wav: &[u8], job: Job<'_>) -> Outcome {
    match run(write, cancel, wav, job).await {
        Ok(outcome) => outcome,
        Err(end) => Outcome::Ended(end),
    }
}

async fn run(
    write: &Write,
    cancel: &CancelWrite,
    wav: &[u8],
    job: Job<'_>,
) -> Result<Outcome, End> {
    let began: Began = step(write, Op::ColliculusUploadBegin, &begin_params(wav)).await?;
    let mut at = 0;
    while at < wav.len() {
        let end = (at + PIECE).min(wav.len());
        let reply = write
            .framed(
                Op::ColliculusUploadAppend,
                &append_params(&began.upload_id, at),
                wav[at..end].to_vec(),
                call_options(),
            )
            .await
            .map_err(|error| failed(Op::ColliculusUploadAppend, &error))?;
        let received: Received = decoded(Op::ColliculusUploadAppend, &reply)?;
        // Colliculus says how much of the upload it holds; the next piece
        // starts there, so no byte goes twice.
        if received.received as usize <= at {
            log_line!("voice: Voice & Media took none of the piece at byte {at}");
            return Err(End::Failed);
        }
        at = received.received as usize;
    }
    let committed: Committed = step(
        write,
        Op::ColliculusUploadCommit,
        &upload_params(&began.upload_id),
    )
    .await?;
    let digest = sha256(wav);
    if committed.sha256 != digest || committed.bytes != wav.len() as u64 {
        log_line!("voice: Voice & Media committed other bytes than the recording");
        return Err(End::Failed);
    }
    let job = Job {
        object_id: &began.upload_id,
        bytes: wav.len(),
        sha256: &digest,
        ..job
    };
    log_line!(
        "voice: submitting {} spelling hints",
        job.permitted_terms().len()
    );
    let submitted: Submitted = match write
        .call(Op::ColliculusSubmit, &submit_params(&job), call_options())
        .await
    {
        Ok(reply) => decoded(Op::ColliculusSubmit, &reply)?,
        Err(CallError::Module(refusal)) => {
            log_line!(
                "voice: Voice & Media refused the recording: {}",
                refusal.code
            );
            return Err(submit_refused(&refusal));
        }
        Err(error) => return Err(failed(Op::ColliculusSubmit, &error)),
    };
    let params = job_params(&submitted.job_id);
    let started = tokio::time::Instant::now();
    loop {
        let state: JobState = step(write, Op::ColliculusStatus, &params).await?;
        match next(&state) {
            Next::Read => break,
            Next::Failed => {
                log_line!(
                    "voice: Voice & Media's job ended {}: {}",
                    state.status,
                    state
                        .failure
                        .as_ref()
                        .and_then(|failure| failure.get("code"))
                        .and_then(Value::as_str)
                        .unwrap_or("no code")
                );
                return Err(job_failed(state.failure.as_ref()));
            }
            Next::Wait if started.elapsed() >= JOB_LIMIT => {
                log_line!(
                    "voice: Voice & Media's job ran past {} s",
                    JOB_LIMIT.as_secs()
                );
                return Err(End::Failed);
            }
            Next::Wait => {
                tokio::select! {
                    () = tokio::time::sleep(JOB_POLL) => {}
                    () = cancel.wait() => return Err(End::Failed),
                }
            }
        }
    }
    let result: JobResult = step(write, Op::ColliculusResult, &params).await?;
    Ok(outcome(result))
}

async fn step<T: serde::de::DeserializeOwned>(
    write: &Write,
    op: Op,
    params: &Value,
) -> Result<T, End> {
    let reply = write
        .call(op, params, call_options())
        .await
        .map_err(|error| failed(op, &error))?;
    decoded(op, &reply)
}

fn decoded<T: serde::de::DeserializeOwned>(op: Op, reply: &[u8]) -> Result<T, End> {
    decode(reply).map_err(|_| {
        log_line!("voice: {}'s answer is unreadable", op.name());
        End::Failed
    })
}

fn failed(op: Op, error: &CallError) -> End {
    // A speech service's words can quote what it was given, including a
    // spelling hint, so only its code is written down.
    match error {
        CallError::Module(refusal) => log_line!("voice: {} failed: {}", op.name(), refusal.code),
        error => log_line!("voice: {} failed: {error}", op.name()),
    }
    End::Failed
}

#[cfg(test)]
mod tests;
