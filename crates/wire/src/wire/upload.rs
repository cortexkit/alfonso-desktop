//! Uploading files: to prefrontal for photos in ask answers and in
//! questions about an ask, and to Occipital for files in chat messages.
//!
//! A Prefrontal upload has four steps: `attachment.begin` names the file's
//! SHA-256, size and type and gets an upload id, the size of each chunk and
//! the most bytes Prefrontal takes; `attachment.append` sends one chunk at
//! its offset, raw if Prefrontal agreed to larger chunks, otherwise base64;
//! `attachment.status` says which chunks have landed;
//! and `attachment.commit` seals the upload once every byte has, checking the
//! bytes against the SHA-256 named at the start. The ask write then names the
//! upload id in a `file` part.
//!
//! Chunks go up to [`IN_FLIGHT`] at a time. A chunk Prefrontal already holds is
//! never sent again: an upload interrupted part way, or tried again after a
//! failure, asks Prefrontal which chunks landed and sends only the rest, under
//! the same upload id while Prefrontal still knows it.
//!
//! An Occipital upload ([`upload_to_occipital`]) also has four steps:
//! `upload.begin` names the session, its harness, the file's name, type, size
//! and SHA-256, and asks for the model's prompt (`prompt: true`); `upload.chunk`
//! sends the next piece, raw, as a framed call's payload, in order from where
//! Occipital holds the bytes to; `upload.status` says how far that is; and
//! `upload.finish` ends it.
//!
//! `upload.begin` chooses the destination from what Occipital already knows.
//! A file headed for the prompt (`destination: "prompt"`) gets an attachment
//! id at finish, which the message names in a `file` part. When support is
//! unknown, the send checks it. A file headed for the session's project
//! gets a path at finish, which the message names in its text.
//! A file held for the prompt can still be placed in the project
//! ([`place_held`]) until a message carries it, which is how a file the model
//! turns away is sent after all.

use std::sync::Arc;

use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;

use super::{Op, call_options, conn::Write, transcript::folder_gone};

/// How many chunks of one file are on their way at once, as on the phone.
const IN_FLIGHT: usize = 8;
const LEGACY_CHUNK: usize = 47_613;
const MAX_RAW_CHUNK: usize = 1024 * 1024;

/// Prefrontal's answer to `attachment.begin`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Begun {
    attachment_id: String,
    /// The size of every chunk but the last, in bytes.
    chunk_bytes: usize,
    /// The most bytes Prefrontal takes for one file.
    max_bytes: u64,
}

/// Prefrontal's answer to `attachment.status`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Status {
    /// The offsets of the chunks Prefrontal holds.
    landed_offsets: Vec<u64>,
    /// `"staging"` while chunks may still come; open, so a new word passes.
    state: String,
}

/// Prefrontal's answer to `attachment.commit`. An upload missing chunks is not
/// refused: Prefrontal answers with `committed` false and the code
/// `attachment_incomplete`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Committed {
    committed: bool,
}

/// `attachment.begin`'s params: the file's SHA-256, size and type.
fn core_begin_params(digest: &str, size: usize, mime: &str) -> serde_json::Value {
    json!({ "sha256": digest, "size": size, "mime": mime, "max_chunk_bytes": MAX_RAW_CHUNK })
}

/// `attachment.append`'s params: one chunk, base64, at its offset.
fn append_params(id: &str, at: u64, chunk: &[u8]) -> serde_json::Value {
    let encoded = base64::engine::general_purpose::STANDARD.encode(chunk);
    json!({ "attachment_id": id, "offset": at, "bytes_b64": encoded })
}

fn framed_append_params(id: &str, offset: u64) -> serde_json::Value {
    json!({ "attachment_id": id, "offset": offset })
}

/// The params of `attachment.status` and `attachment.commit`.
fn upload_params(id: &str) -> serde_json::Value {
    json!({ "attachment_id": id })
}

/// An upload that did not finish, and why, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub reason: String,
    /// Set when waiting could let the upload through: the module or this
    /// computer couldn't be reached (`Some(true)`), or the module was
    /// starting, restarting or busy (`Some(false)`). A later try resumes
    /// the upload where it stopped.
    pub waits: Option<bool>,
    /// The module itself refused the step for a reason that can pass, and
    /// the time it named. None when it was only starting or couldn't be
    /// reached, which the app waits out without an end.
    pub(super) for_now: Option<super::outbox::ForNow>,
    /// Occipital refused for good to place the file in the chat's project
    /// folder, why, and the call it refused.
    pub(super) refusal: Option<(Refusal, Placing)>,
}

/// Why Occipital refused for good to place a file in the chat's project
/// folder, as its refusal names the cause (`destination_unsafe` with
/// `detail.cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// `not_permitted`: the computer's folder permissions or privacy
    /// settings don't let Occipital write in the folder. The upload stays
    /// whole, so the same placement can go through once they do.
    DestinationNotPermitted,
    /// `project_folder_changed`: the chat's project moved to another
    /// folder since the upload began. Nothing was written, and no later
    /// placement of this upload can go to the new folder.
    FolderChanged,
}

/// The call that places an Occipital upload in the chat's project folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Placing {
    /// `upload.finish` of a file headed for the folder.
    Finish,
    /// `upload.place` of a file Occipital took for the model's prompt.
    Place,
}

/// What a message does once a refused placement goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    /// Uploads its files that haven't started yet, in order, then sends.
    Uploads,
    /// Places its other files held for the prompt, then sends under its
    /// own id: the runner takes no message of files alone, so the message
    /// names every file by its path, and nothing of it was sent yet.
    Paths,
    /// Places its other files held for the prompt, then goes as a new
    /// message under a new id: the runner turned the message away for its
    /// files, and a repeat under that id would be turned away the same way.
    NewMessage,
}

/// A placement Occipital refused for good, kept with the upload it refused
/// until the message is tried again or put away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct Refused {
    pub refusal: Refusal,
    /// The call Occipital refused, which is the one a press makes again.
    pub call: Placing,
    pub then: Then,
}

impl Failed {
    /// An upload that stopped for a reason waiting will not fix.
    pub fn stopped(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            waits: None,
            for_now: None,
            refusal: None,
        }
    }

    /// The refused placement to keep with its upload, followed by `then`.
    pub(super) fn refused(&self, then: Then) -> Option<Refused> {
        self.refusal.map(|(refusal, call)| Refused {
            refusal,
            call,
            then,
        })
    }
}

/// Why a step of uploading `name` was refused or went unanswered. Only
/// `upload.finish` and `upload.place` place a file, so only their refusals
/// can say why a placement was refused.
pub fn described(op: Op, name: &str, error: &CallError) -> Failed {
    let places = matches!(op, Op::OccipitalUploadFinish | Op::OccipitalUploadPlace);
    described_as(op, places, name, error)
}

/// [`described`], with `places` saying whether the step placed a file:
/// `upload.finish` of a file held for the prompt places nothing.
fn described_as(op: Op, places: bool, name: &str, error: &CallError) -> Failed {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal(op.module(), op.name(), refusal);
            let detail = refusal.detail.as_ref();
            let cause = detail.and_then(|d| d.get("cause")?.as_str());
            let refused = match (places, refusal.code.as_str(), cause) {
                (true, "destination_unsafe", Some("not_permitted")) => {
                    Some(Refusal::DestinationNotPermitted)
                }
                (true, "destination_unsafe", Some("project_folder_changed")) => {
                    Some(Refusal::FolderChanged)
                }
                _ => None,
            };
            let call = match op {
                Op::OccipitalUploadFinish => Placing::Finish,
                _ => Placing::Place,
            };
            // Neither placement refusal passes by waiting, whatever class the
            // refusal gives.
            let passes = refused.is_none() && super::transient_refusal(detail);
            let number = |member: &str| detail.and_then(|d| d.get(member)?.as_u64());
            let full = (refusal.code == "disk_floor")
                .then(|| disk_full(name, number("needed"), number("available")));
            // Said by `upload.begin`, before anything of the file went out.
            let no_folder = (cause == Some("project_folder_missing")).then(|| {
                let path = detail.and_then(|d| d.get("path")?.as_str());
                super::outbox::after_not_sent(&folder_gone(path, sentences::Language::English))
            });
            Failed {
                waits: passes.then_some(false),
                for_now: passes.then(|| super::outbox::ForNow::of_refusal(refusal)),
                refusal: refused.map(|refused| (refused, call)),
                ..Failed::stopped(
                    full.or(no_folder)
                        .unwrap_or_else(|| format!("this computer refused the file {name}")),
                )
            }
        }
        // A step whose answer was lost can be tried again: an upload goes
        // on from what the module holds, so nothing is held twice.
        other => Failed {
            waits: (super::waiting_helps(other) || super::maybe_sent(other))
                .then(|| other.route_open_refusal().is_none()),
            ..Failed::stopped(super::out_of_reach(op.module(), other))
        },
    }
}

/// Why the file `name` didn't go where a disk is nearly full: CortexKit leaves
/// some room free on it. `needed` counts that room as well.
fn disk_full(name: &str, needed: Option<u64>, available: Option<u64>) -> String {
    let short = needed
        .zip(available)
        .and_then(|(needed, available)| needed.checked_sub(available))
        .filter(|short| *short > 0);
    let first = format!("the disk of the Fonso\u{2019}s computer is too full for {name}");
    match short {
        Some(short) => format!("{first}; free {} there", crate::sizes::size(short)),
        None => first,
    }
}

fn unreadable_upload(op: Op, name: &str, error: impl std::fmt::Display) -> Failed {
    crate::log_line!("{} {}: unreadable answer: {error}", op.module(), op.name());
    Failed::stopped(format!("the answer about {name} could not be read"))
}

/// The largest integer a JSON number carries exactly.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// An `expires_at` Occipital sent, in Unix milliseconds: only a positive
/// whole number a JSON reader keeps exactly counts. Anything else is
/// unknown, never a time.
fn expiry(value: Option<&serde_json::Value>) -> Option<i64> {
    value?
        .as_u64()
        .filter(|ms| (1..=MAX_SAFE_INTEGER).contains(ms))
        .map(|ms| ms as i64)
}

/// An upload Prefrontal or Occipital began: its id, the chunk size it gave for
/// it, and for Occipital where the file goes, kept so a later try can
/// resume it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct Started {
    pub id: String,
    pub chunk: usize,
    /// Set when Occipital holds the file for the model's prompt.
    pub prompt: Option<Prompt>,
    /// When Occipital lets the upload go, in Unix milliseconds, known only
    /// for an upload whose `upload.begin` said, with an explicit
    /// `placement_checks_folder: true`, that every later placement reads
    /// the chat's project folder again before writing. Only such an upload
    /// may be placed later on a press. After a file held for the prompt
    /// finished, its finish's `expires_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_folder_until: Option<i64>,
    /// The placement of this upload Occipital refused for good, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<Refused>,
}

/// How Occipital holds a file for the model's prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct Prompt {
    /// Whether the runner takes files with no text. Before the first chat
    /// read Occipital may not know; the send itself then checks.
    pub media_only: Option<bool>,
    /// Whether the file is within the model's image limits, as far as the
    /// runner reports them. One that isn't is placed in the project instead.
    pub fits: bool,
}

/// Where an Occipital upload ended up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uploaded {
    /// In the session's project, at this path, which the message names in
    /// its text.
    Path(String),
    /// Held for the model's prompt: the message names `attachment` in a
    /// `file` part, and [`place_held`] takes `upload`. `media_only` as in
    /// [`Prompt`]; `checks_folder_until` as in [`Started`], from the
    /// finish.
    Held {
        attachment: String,
        upload: String,
        media_only: Option<bool>,
        checks_folder_until: Option<i64>,
    },
}

/// The lowercase hex SHA-256 of `bytes`, by which Agent Coordination and
/// Chat Views name an uploaded file.
pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The offsets of the chunks `size` bytes split into, `chunk` bytes each.
fn offsets(size: usize, chunk: usize) -> Vec<u64> {
    (0..size)
        .step_by(chunk.max(1))
        .map(|at| at as u64)
        .collect()
}

async fn step<T: serde::de::DeserializeOwned>(
    write: &Write,
    op: Op,
    params: serde_json::Value,
    name: &str,
) -> Result<T, Failed> {
    let places = matches!(op, Op::OccipitalUploadFinish | Op::OccipitalUploadPlace);
    step_as(write, op, places, params, name).await
}

/// [`step`], with `places` saying whether the step places a file, as in
/// [`described_as`].
async fn step_as<T: serde::de::DeserializeOwned>(
    write: &Write,
    op: Op,
    places: bool,
    params: serde_json::Value,
    name: &str,
) -> Result<T, Failed> {
    let reply = match op {
        Op::CoreAttachmentStatus | Op::OccipitalUploadStatus => {
            write.read(op, &params, call_options()).await
        }
        _ => write.call(op, &params, call_options()).await,
    };
    let bytes = reply.map_err(|error| described_as(op, places, name, &error))?;
    super::decode::<T>(&bytes).map_err(|error| unreadable_upload(op, name, error))
}

/// Uploads `bytes` of type `mime`, named `name` in what the person reads, and
/// returns the committed upload id for an ask write. `earlier` is an upload of the same file
/// that did not finish: while Prefrontal still holds it, only the chunks it
/// lacks are sent. A failure returns the upload begun, if any, for the
/// next try.
pub async fn upload(
    write: Write,
    name: String,
    mime: String,
    bytes: Arc<[u8]>,
    earlier: Option<Started>,
) -> Result<String, (Failed, Option<Started>)> {
    let size = bytes.len();
    let digest = sha256(&bytes);
    // Resume an earlier upload Prefrontal still holds; otherwise begin anew.
    let mut resumed = None;
    if let Some(started) = earlier
        && let Ok(status) = step::<Status>(
            &write,
            Op::CoreAttachmentStatus,
            upload_params(&started.id),
            &name,
        )
        .await
        && status.state == "staging"
    {
        resumed = Some((started, status.landed_offsets));
    }
    let (started, landed) = match resumed {
        Some(resumed) => resumed,
        None => {
            let begun = step::<Begun>(
                &write,
                Op::CoreAttachmentBegin,
                core_begin_params(&digest, size, &mime),
                &name,
            )
            .await
            .map_err(|error| (error, None))?;
            if size as u64 > begun.max_bytes {
                return Err((
                    Failed::stopped(format!(
                        "{name} is larger than {} takes",
                        crate::module_names::PREFRONTAL
                    )),
                    None,
                ));
            }
            let started = Started {
                id: begun.attachment_id,
                chunk: begun.chunk_bytes,
                prompt: None,
                checks_folder_until: None,
                refused: None,
            };
            (started, Vec::new())
        }
    };
    finish(&write, &started, &bytes, &landed, &name)
        .await
        .map_err(|error| (error, Some(started.clone())))?;
    Ok(started.id)
}

/// Occipital's answer to `upload.begin`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Opened {
    upload_id: String,
    /// The size of every piece but the last, in bytes.
    chunk_bytes: usize,
    /// `prompt` or `folder`. An Occipital without the prompt path sends none,
    /// and places every file in the project.
    #[serde(default)]
    destination: Option<String>,
    /// Absent when the runner's support for a message of files alone is
    /// unknown. Only an explicit false requires paths before sending.
    #[serde(default)]
    media_only: Option<bool>,
    /// The model's image limits, when the runner reports them; unknown when
    /// absent.
    #[serde(default)]
    max_image_bytes: Option<u64>,
    #[serde(default)]
    max_image_dimension: Option<u32>,
    /// Whether every later placement of this upload reads the chat's
    /// project folder again before writing. Read as it came, so that a
    /// value of another kind leaves the begin readable: only `true` counts.
    #[serde(default)]
    placement_checks_folder: Option<serde_json::Value>,
    /// When Occipital lets the upload go ([`expiry`]).
    #[serde(default)]
    expires_at: Option<serde_json::Value>,
}

impl Opened {
    /// When Occipital lets the upload go, for an upload whose later
    /// placements check the folder again ([`Started::checks_folder_until`]).
    fn checks_folder_until(&self) -> Option<i64> {
        if self.placement_checks_folder != Some(serde_json::Value::Bool(true)) {
            return None;
        }
        expiry(self.expires_at.as_ref())
    }

    /// How Occipital holds `bytes` for the prompt, if it does.
    fn prompt(&self, bytes: &[u8]) -> Option<Prompt> {
        (self.destination.as_deref() == Some("prompt")).then(|| Prompt {
            media_only: self.media_only,
            fits: within(bytes, self.max_image_bytes, self.max_image_dimension),
        })
    }
}

/// Whether `bytes` are within an image limit the runner reported: at most
/// `max_bytes` bytes, and at most `max_side` pixels on the longest side when
/// the image's size can be read. A limit not reported doesn't bind.
fn within(bytes: &[u8], max_bytes: Option<u64>, max_side: Option<u32>) -> bool {
    if max_bytes.is_some_and(|max| bytes.len() as u64 > max) {
        return false;
    }
    let Some(max_side) = max_side else {
        return true;
    };
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .is_none_or(|(w, h)| w.max(h) <= max_side)
}

/// Occipital's answer to `upload.chunk` and `upload.status`: how many bytes
/// from the start it holds.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Holds {
    committed: u64,
}

/// Occipital's answer to `upload.place`, and to `upload.finish` for a file
/// placed in the project: where it was placed.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Placed {
    path: String,
}

/// Occipital's answer to `upload.finish` for a file held for the prompt.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Attached {
    attachment_id: String,
    /// When Occipital lets the held file go, unless a message carries it
    /// first ([`expiry`]).
    #[serde(default)]
    expires_at: Option<serde_json::Value>,
}

/// `upload.begin`'s params for `harness`'s session `session`.
fn begin_params(
    harness: &str,
    session: &str,
    name: &str,
    mime: &str,
    bytes: &[u8],
) -> serde_json::Value {
    json!({
        "harness": harness,
        "mime": mime,
        "name": name,
        "prompt": true,
        "session": session,
        "sha256": sha256(bytes),
        "size": bytes.len(),
    })
}

/// A retry must reproduce the original file part. A model change does not
/// authorise writing a file into the project or substituting a path for it.
pub(super) async fn retry_attachment(
    write: &Write,
    harness: &str,
    session: &str,
    file: &crate::attachments::Staged,
    only_files: bool,
) -> Result<String, Failed> {
    let opened = step::<Opened>(
        write,
        Op::OccipitalUploadBegin,
        begin_params(harness, session, &file.name, &file.mime, &file.bytes),
        &file.name,
    )
    .await?;
    let prompt = opened
        .prompt(&file.bytes)
        .filter(|p| p.fits && !(only_files && p.media_only == Some(false)))
        .ok_or_else(|| Failed::stopped("The selected model can’t take the original attachment."))?;
    let mut started = Started {
        prompt: Some(prompt),
        checks_folder_until: None,
        id: opened.upload_id,
        chunk: opened.chunk_bytes,
        refused: None,
    };
    match send_pieces(write, &mut started, &file.bytes, 0, &file.name).await? {
        Uploaded::Held { attachment, .. } => Ok(attachment),
        Uploaded::Path(_) => Err(Failed::stopped(
            "The attachment was not held for this message.",
        )),
    }
}

/// Uploads `bytes` named `name`, of type `mime`, into `harness`'s session
/// `session`, which Occipital serves, and returns where the file ended up.
/// `earlier` is an upload of the same file that did not finish: while
/// Occipital still holds it, sending resumes from where its bytes end. A
/// failure returns the upload begun, if any, for the next try.
pub async fn upload_to_occipital(
    write: &Write,
    harness: String,
    session: String,
    name: String,
    mime: String,
    bytes: Arc<[u8]>,
    earlier: Option<Started>,
) -> Result<Uploaded, (Failed, Option<Started>)> {
    let mut resumed = None;
    if let Some(started) = earlier
        && let Ok(holds) = step::<Holds>(
            write,
            Op::OccipitalUploadStatus,
            json!({ "upload_id": started.id }),
            &name,
        )
        .await
    {
        resumed = Some((started, holds.committed));
    }
    let (mut started, from) = match resumed {
        Some(resumed) => resumed,
        None => {
            let opened = step::<Opened>(
                write,
                Op::OccipitalUploadBegin,
                begin_params(&harness, &session, &name, &mime, &bytes),
                &name,
            )
            .await
            .map_err(|error| (error, None))?;
            let started = Started {
                prompt: opened.prompt(&bytes),
                checks_folder_until: opened.checks_folder_until(),
                id: opened.upload_id,
                chunk: opened.chunk_bytes,
                refused: None,
            };
            (started, 0)
        }
    };
    let sent = send_pieces(write, &mut started, &bytes, from, &name).await;
    sent.map_err(|error| (error, Some(started)))
}

/// Makes again the `upload.finish` of upload `id`, a file headed for the
/// project folder whose bytes Occipital already holds whole, and returns
/// where it was placed. Asks for nothing else: no new upload, no status and
/// no piece.
pub async fn finish_placing(write: &Write, id: &str, name: &str) -> Result<String, Failed> {
    step::<Placed>(
        write,
        Op::OccipitalUploadFinish,
        json!({ "upload_id": id }),
        name,
    )
    .await
    .map(|placed| placed.path)
}

/// Places a file Occipital holds for the prompt, upload `id` (its upload id,
/// not its attachment id), in the
/// session's project instead, and returns its path. Occipital answers the
/// same path to a repeat, and refuses once a message has carried the file.
pub async fn place_held(write: &Write, id: &str, name: &str) -> Result<String, Failed> {
    step::<Placed>(
        write,
        Op::OccipitalUploadPlace,
        json!({ "upload_id": id }),
        name,
    )
    .await
    .map(|placed| placed.path)
}

/// Sends upload `started`'s pieces in order from byte `from`, then finishes
/// it: a file held for the prompt keeps its id, unless it is over the
/// model's limits, when it is placed in the project like any other. Once a
/// file held for the prompt finished, `started` holds its finish's expiry.
async fn send_pieces(
    write: &Write,
    started: &mut Started,
    bytes: &[u8],
    from: u64,
    name: &str,
) -> Result<Uploaded, Failed> {
    let mut at = from as usize;
    while at < bytes.len() {
        let end = (at + started.chunk.max(1)).min(bytes.len());
        let head = chunk_head(&started.id, at);
        let reply = write
            .framed(
                Op::OccipitalUploadChunk,
                &head["params"],
                bytes[at..end].to_vec(),
                call_options(),
            )
            .await
            .map_err(|error| described(Op::OccipitalUploadChunk, name, &error))?;
        let holds = super::decode::<Holds>(&reply)
            .map_err(|error| unreadable_upload(Op::OccipitalUploadChunk, name, error))?;
        // Occipital says how far it holds the bytes; the next piece starts
        // there, so a piece it already had is never sent twice.
        if holds.committed as usize <= at {
            return Err(Failed::stopped(format!(
                "{} took none of {name}'s piece at byte {at}",
                crate::module_names::OCCIPITAL,
            )));
        }
        at = holds.committed as usize;
    }
    let finish = json!({ "upload_id": started.id });
    match started.prompt {
        None => step::<Placed>(write, Op::OccipitalUploadFinish, finish, name)
            .await
            .map(|placed| Uploaded::Path(placed.path)),
        Some(prompt) => {
            // This finish keeps the file for the prompt and places nothing.
            let attached =
                step_as::<Attached>(write, Op::OccipitalUploadFinish, false, finish, name).await?;
            // A later placement still needs the begin's promise to check
            // the folder, and the held file lasts until the finish's time.
            started.checks_folder_until = started
                .checks_folder_until
                .and(expiry(attached.expires_at.as_ref()));
            if prompt.fits {
                Ok(Uploaded::Held {
                    attachment: attached.attachment_id,
                    upload: started.id.clone(),
                    media_only: prompt.media_only,
                    checks_folder_until: started.checks_folder_until,
                })
            } else {
                place_held(write, &started.id, name)
                    .await
                    .map(Uploaded::Path)
            }
        }
    }
}

/// The head of a framed `upload.chunk` call: the same `{method, params}`
/// object an unframed request carries, since Occipital reads the method from
/// it. The piece's bytes go after it as the frame's payload.
fn chunk_head(id: &str, offset: usize) -> serde_json::Value {
    json!({
        "method": Op::OccipitalUploadChunk.name(),
        "params": { "offset": offset, "upload_id": id },
    })
}

/// The text of a message to a session Occipital serves that carries files: what the
/// person wrote, a blank line, then a line naming each file's path, in the
/// order the files were added, as the phone writes it.
pub fn text_naming(text: &str, paths: &[String]) -> String {
    let lines: Vec<String> = paths
        .iter()
        .map(|path| format!("Uploaded file: {path}"))
        .collect();
    match (text.is_empty(), lines.is_empty()) {
        (_, true) => text.to_string(),
        (true, false) => lines.join("\n"),
        (false, false) => format!("{text}\n\n{}", lines.join("\n")),
    }
}

/// Sends the chunks of upload `started` that Prefrontal lacks, checks that it
/// holds every one, and seals it.
async fn finish(
    write: &Write,
    started: &Started,
    bytes: &Arc<[u8]>,
    landed: &[u64],
    name: &str,
) -> Result<(), Failed> {
    let (id, chunk, size) = (started.id.as_str(), started.chunk, bytes.len());
    send_chunks(write, id, bytes, chunk, landed, name).await?;
    // Every chunk answered; Prefrontal seals the upload only if it holds them
    // all and they match the SHA-256 named at the start.
    let status = step::<Status>(write, Op::CoreAttachmentStatus, upload_params(id), name).await?;
    let missing: Vec<u64> = offsets(size, chunk)
        .into_iter()
        .filter(|at| !status.landed_offsets.contains(at))
        .collect();
    if !missing.is_empty() {
        return Err(Failed::stopped(format!(
            "{} of {name}'s chunks did not reach {}",
            missing.len(),
            crate::module_names::PREFRONTAL,
        )));
    }
    let committed =
        step::<Committed>(write, Op::CoreAttachmentCommit, upload_params(id), name).await?;
    if !committed.committed {
        return Err(Failed::stopped(format!(
            "{} did not seal {name}",
            crate::module_names::PREFRONTAL,
        )));
    }
    Ok(())
}

/// Sends every chunk of `bytes` not in `landed`, [`IN_FLIGHT`] at a time.
async fn send_chunks(
    write: &Write,
    id: &str,
    bytes: &Arc<[u8]>,
    chunk: usize,
    landed: &[u64],
    name: &str,
) -> Result<(), Failed> {
    let mut pending = offsets(bytes.len(), chunk)
        .into_iter()
        .filter(|at| !landed.contains(at))
        .collect::<Vec<_>>()
        .into_iter();
    let mut running = tokio::task::JoinSet::new();
    loop {
        while running.len() < IN_FLIGHT
            && let Some(at) = pending.next()
        {
            let start = at as usize;
            let end = (start + chunk).min(bytes.len());
            let (id, bytes) = (id.to_string(), bytes.clone());
            let (write, name) = (write.clone(), name.to_string());
            running.spawn(async move {
                let part = &bytes[start..end];
                let op = Op::CoreAttachmentAppend;
                // A resumed legacy upload can still have the smaller chunk
                // size. Use its original alignment and wire format.
                if chunk <= LEGACY_CHUNK {
                    let params = append_params(&id, at, part);
                    return step::<serde_json::Value>(&write, op, params, &name)
                        .await
                        .map(|_| ());
                }
                let answer = write
                    .framed(
                        op,
                        &framed_append_params(&id, at),
                        part.to_vec(),
                        call_options(),
                    )
                    .await
                    .map_err(|error| described(op, &name, &error))?;
                super::decode::<serde_json::Value>(&answer)
                    .map(|_| ())
                    .map_err(|error| unreadable_upload(op, &name, error))
            });
        }
        match running.join_next().await {
            Some(Ok(Ok(()))) => {}
            Some(Ok(Err(error))) => return Err(error),
            Some(Err(error)) => {
                return Err(Failed::stopped(format!("sending {name} stopped: {error}")));
            }
            None => return Ok(()),
        }
    }
}

#[cfg(test)]
mod framed_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_splits_into_chunks_at_their_offsets() {
        assert_eq!(offsets(5, 47_613), vec![0]);
        assert_eq!(offsets(10, 4), vec![0, 4, 8]);
        assert_eq!(offsets(8, 4), vec![0, 4]);
        assert!(offsets(0, 4).is_empty());
    }

    /// A begin answered with `promise` as `placement_checks_folder` and
    /// `expires` as `expires_at`; `None` leaves the field out.
    fn begun_with(
        promise: Option<serde_json::Value>,
        expires: Option<serde_json::Value>,
    ) -> Option<i64> {
        let mut begin = json!({"upload_id": "u", "chunk_bytes": 4, "destination": "folder"});
        if let Some(promise) = promise {
            begin["placement_checks_folder"] = promise;
        }
        if let Some(expires) = expires {
            begin["expires_at"] = expires;
        }
        // A field of the wrong kind never makes the begin unreadable.
        let opened: Opened = serde_json::from_value(begin).unwrap();
        opened.checks_folder_until()
    }

    #[test]
    fn only_an_explicit_promise_with_a_safe_expiry_lets_a_placement_wait_for_a_press() {
        let at = json!(1_767_312_000_000_u64);
        assert_eq!(
            begun_with(Some(json!(true)), Some(at.clone())),
            Some(1_767_312_000_000)
        );
        assert_eq!(
            begun_with(Some(json!(true)), Some(json!(MAX_SAFE_INTEGER))),
            Some(MAX_SAFE_INTEGER as i64)
        );
        for promise in [
            None,
            Some(json!(null)),
            Some(json!(false)),
            Some(json!("true")),
            Some(json!(1)),
            Some(json!([true])),
        ] {
            assert_eq!(
                begun_with(promise.clone(), Some(at.clone())),
                None,
                "{promise:?}"
            );
        }
        for expires in [
            None,
            Some(json!(null)),
            Some(json!(0)),
            Some(json!(-1)),
            Some(json!(1_767_312_000_000.5)),
            Some(json!(1.767_312e12)),
            Some(json!("1767312000000")),
            Some(json!(MAX_SAFE_INTEGER + 1)),
            Some(json!(u64::MAX)),
            Some(json!(true)),
        ] {
            assert_eq!(
                begun_with(Some(json!(true)), expires.clone()),
                None,
                "{expires:?}"
            );
        }
    }

    /// Chat Views' own refusal of a file for a project folder that was moved or
    /// renamed since.
    #[test]
    fn a_file_for_a_missing_project_folder_names_the_folder() {
        let refusal = fixture!("phone-uploads-folder-gone-v1-pretag/02-for-the-folder.json");
        let error = CallError::Module(serde_json::from_str(refusal).unwrap());
        let failed = described(Op::OccipitalUploadBegin, "notes.md", &error);
        assert_eq!(
            failed.reason,
            "this chat works in /path/to/project, and that folder isn\u{2019}t there any more. \
             Put it back, then send again."
        );
        assert!(failed.waits.is_none() && failed.refusal.is_none());
    }

    #[test]
    fn a_finish_that_keeps_the_file_for_the_prompt_places_nothing() {
        let mut body = subc_protocol::ErrorBody::new("destination_unsafe", "refused");
        body.detail = Some(json!({"cause": "not_permitted"}));
        let error = CallError::Module(body);
        let held = described_as(Op::OccipitalUploadFinish, false, "shot.png", &error);
        assert_eq!(held.refusal, None);
        assert_eq!(held.reason, "this computer refused the file shot.png");
        let placed = described(Op::OccipitalUploadFinish, "shot.png", &error);
        assert_eq!(
            placed.refusal,
            Some((Refusal::DestinationNotPermitted, Placing::Finish))
        );
        // A held file's finish lasts until its own time, read as a begin's is.
        let attached: Attached =
            serde_json::from_value(json!({"attachment_id": "a", "size": 13, "expires_at": "soon"}))
                .unwrap();
        assert_eq!(expiry(attached.expires_at.as_ref()), None);
        let attached: Attached = serde_json::from_value(
            json!({"attachment_id": "a", "size": 13, "expires_at": 1_767_312_000_000_u64}),
        )
        .unwrap();
        assert_eq!(
            expiry(attached.expires_at.as_ref()),
            Some(1_767_312_000_000)
        );
    }

    fn sample(name: &str) -> serde_json::Value {
        let text = match name {
            "begin" => {
                fixture!("phone-reader-upload-reference-v1/10-head-upload-begin.request.json")
            }
            "opened" => fixture!("phone-reader-upload-reference-v1/10-head-upload-begin.json"),
            "chunk" => fixture!("phone-reader-upload-reference-v1/11-head-upload-chunk.json"),
            "placed" => fixture!("phone-reader-upload-reference-v1/12-head-upload-finish.json"),
            _ => fixture!("phone-reader-upload-reference-v1/13-head-send.request.json"),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_occipital_upload_begins_and_answers_as_recorded() {
        let begin = sample("begin");
        let size = begin["size"].as_u64().unwrap() as usize;
        // The recording keeps only the file's digest, so the params are
        // checked field by field, apart from the digest of this stand-in.
        let params = begin_params(
            begin["harness"].as_str().unwrap(),
            begin["session"].as_str().unwrap(),
            begin["name"].as_str().unwrap(),
            begin["mime"].as_str().unwrap(),
            &vec![0; size],
        );
        for key in ["harness", "mime", "name", "session", "size"] {
            assert_eq!(params[key], begin[key], "{key}");
        }
        // This recording predates the prompt path; the app also asks for it,
        // which an Occipital without it ignores (phone-uploads-prompt-v3).
        assert_eq!(params["prompt"], true);
        assert_eq!(
            params.as_object().unwrap().len(),
            begin.as_object().unwrap().len() + 1
        );
        let served = |name: &str| serde_json::to_vec(&sample(name)).unwrap();
        let opened: Opened = super::super::decode(&served("opened")).unwrap();
        assert_eq!(opened.chunk_bytes, 1_048_576);
        let holds: Holds = super::super::decode(&served("chunk")).unwrap();
        assert_eq!(holds.committed as usize, size);
        let placed: Placed = super::super::decode(&served("placed")).unwrap();
        assert_eq!(placed.path, "/home/ada/garden/probe-image.png");
    }

    #[test]
    fn occipital_says_how_far_it_holds_and_its_refusals_read_with_their_reason() {
        let status: Holds = super::super::decode(fixture_bytes!(
            "phone-uploads-v1/09-chunked-status-partway.json"
        ))
        .unwrap();
        assert_eq!(status.committed, 1_048_576);
        let refused = |bytes: &[u8]| {
            described(
                Op::OccipitalUploadChunk,
                "notes.txt",
                &CallError::Module(serde_json::from_slice(bytes).unwrap()),
            )
            .reason
        };
        for (bytes, code) in [
            (
                &fixture_bytes!("phone-uploads-v1/19-aborted-chunk-offset-gap.json")[..],
                "offset_gap",
            ),
            (
                &fixture_bytes!("phone-uploads-v1/20-aborted-finish-incomplete.json")[..],
                "checksum_mismatch",
            ),
            (
                &fixture_bytes!("phone-uploads-v1/23-begin-too-large.json")[..],
                "upload_too_large",
            ),
        ] {
            let reason = refused(bytes);
            assert_eq!(reason, "this computer refused the file notes.txt", "{code}");
        }
    }

    #[test]
    fn a_framed_chunk_carries_its_method_and_the_recorded_params() {
        let recorded: serde_json::Value = serde_json::from_str(fixture!(
            "phone-reader-upload-reference-v1/11-head-upload-chunk.request.json"
        ))
        .unwrap();
        let id = recorded["upload_id"].as_str().unwrap();
        let offset = recorded["offset"].as_u64().unwrap() as usize;
        let head = chunk_head(id, offset);
        // Occipital reads the method from the head, as from an unframed body.
        assert_eq!(head["method"], "upload.chunk");
        assert_eq!(head["params"], recorded);
        let framed = subc_protocol::framed_body::encode(&head, b"piece").unwrap();
        let (decoded, payload) = subc_protocol::framed_body::decode(&framed).unwrap();
        assert_eq!((decoded, payload), (head, &b"piece"[..]));
    }

    #[test]
    fn a_message_names_each_occipital_upload_as_the_phone_writes_it() {
        let send = sample("send");
        let recorded = send["text"].as_str().unwrap();
        let (typed, _) = recorded.split_once("\n\nUploaded file: ").unwrap();
        let placed: Placed =
            super::super::decode(&serde_json::to_vec(&sample("placed")).unwrap()).unwrap();
        assert_eq!(text_naming(typed, &[placed.path]), recorded);
        assert_eq!(text_naming("hi", &[]), "hi");
        assert_eq!(
            text_naming("", &["/a".into(), "/b".into()]),
            "Uploaded file: /a\nUploaded file: /b"
        );
    }

    /// One of Prefrontal's recorded upload samples: its request, and its reply
    /// as the daemon delivers it, a result wrapped in `{"result": …}`.
    fn core_sample(name: &str) -> (serde_json::Value, Vec<u8>, bool) {
        let path = format!(
            "{}/../../fixtures/attachment-upload-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let sample: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let result = sample["outcome"] == "result";
        let reply = if result {
            serde_json::to_vec(&json!({ "result": sample["reply"] })).unwrap()
        } else {
            serde_json::to_vec(&sample["reply"]).unwrap()
        };
        (sample["request"].clone(), reply, result)
    }

    #[test]
    fn a_core_upload_sends_what_core_recorded_and_reads_its_answers() {
        let hello = b"hello";
        let (begin, reply, _) = core_sample("01-begin");
        assert_eq!(begin["method"], Op::CoreAttachmentBegin.name());
        // The recorded legacy begin omits the optional raw chunk size.
        let mut requested = core_begin_params(&sha256(hello), hello.len(), "text/plain");
        assert_eq!(
            requested.as_object_mut().unwrap().remove("max_chunk_bytes"),
            Some(json!(1048576))
        );
        assert_eq!(begin["params"], requested);
        let begun: Begun = super::super::decode(&reply).unwrap();
        let id = begun.attachment_id.clone();
        assert_eq!((begun.chunk_bytes, begun.max_bytes), (47_613, 20_971_520));
        let (append, _, _) = core_sample("03-append");
        assert_eq!(append["method"], Op::CoreAttachmentAppend.name());
        assert_eq!(append["params"], append_params(&id, 0, hello));
        let (status, reply, _) = core_sample("04-status-after-append");
        assert_eq!(status["method"], Op::CoreAttachmentStatus.name());
        assert_eq!(status["params"], upload_params(&id));
        let held: Status = super::super::decode(&reply).unwrap();
        assert_eq!(
            (held.landed_offsets, held.state.as_str()),
            (vec![0], "staging")
        );
        let (commit, reply, _) = core_sample("05-commit");
        assert_eq!(commit["method"], Op::CoreAttachmentCommit.name());
        assert_eq!(commit["params"], upload_params(&id));
        let sealed: Committed = super::super::decode(&reply).unwrap();
        assert!(sealed.committed);
    }

    /// Chat Views leaves two gigabytes free on a disk.
    #[test]
    fn a_nearly_full_disk_says_how_much_to_free() {
        let refused = |detail| {
            let mut body = subc_protocol::ErrorBody::new("disk_floor", "less than 2 GiB free");
            body.detail = detail;
            described(
                Op::OccipitalUploadBegin,
                "demo.zip",
                &CallError::Module(body),
            )
            .reason
        };
        assert_eq!(
            refused(Some(serde_json::json!({
                "volume": "project", "available": 1_000_000_000u64, "needed": 2_500_000_000u64
            }))),
            "the disk of the Fonso\u{2019}s computer is too full for demo.zip; free 1.5 GB there"
        );
        assert_eq!(
            refused(None),
            "the disk of the Fonso\u{2019}s computer is too full for demo.zip"
        );
    }

    #[test]
    fn an_incomplete_or_expired_core_upload_is_not_taken_as_sealed_or_resumable() {
        // Missing chunks are a result with committed false, not a refusal.
        let (_, reply, result) = core_sample("refused-commit-gap");
        assert!(result);
        let gap: Committed = super::super::decode(&reply).unwrap();
        assert!(!gap.committed);
        // An expired upload reads as a status the app does not resume.
        let (_, reply, _) = core_sample("expired-status");
        let expired: Status = super::super::decode(&reply).unwrap();
        assert_ne!(expired.state, "staging");
        // An attachment refusal names the file, not the module's diagnosis.
        let (_, reply, result) = core_sample("refused-begin-too-large");
        assert!(!result);
        let error = CallError::Module(serde_json::from_slice(&reply).unwrap());
        let reason = described(Op::CoreAttachmentBegin, "big.zip", &error).reason;
        assert_eq!(reason, "this computer refused the file big.zip");
    }

    /// Prefrontal forgets the pieces of a file that arrived damaged, so the
    /// next try finds its upload empty and sends every piece again.
    #[test]
    fn a_core_upload_that_arrived_damaged_is_sent_whole_again() {
        let (_, reply, result) = core_sample("refused-commit-digest-mismatch");
        assert!(!result && !reply.is_empty());
        let (_, reply, _) = core_sample("digest-mismatch-status");
        let status: Status = super::super::decode(&reply).unwrap();
        assert_eq!(status.state, "staging");
        assert_eq!(status.landed_offsets, [0u64; 0]);
        let (first, _, _) = core_sample("digest-mismatch-begin");
        let (again, reply, _) = core_sample("digest-mismatch-begin-again");
        assert_eq!(again["params"], first["params"]);
        let begun: Begun = super::super::decode(&reply).unwrap();
        let (append, _, _) = core_sample("digest-mismatch-append-again");
        assert_eq!(
            append["params"],
            append_params(&begun.attachment_id, 0, b"hello")
        );
        let (_, reply, _) = core_sample("digest-mismatch-commit-again");
        let sealed: Committed = super::super::decode(&reply).unwrap();
        assert!(sealed.committed);
        // The size of a piece is always the reply's.
        let (_, reply, _) = core_sample("framed-begin");
        let begun: Begun = super::super::decode(&reply).unwrap();
        assert_eq!(begun.chunk_bytes, 1_048_576);
    }

    #[test]
    fn core_names_a_file_by_its_hex_sha256() {
        assert_eq!(
            sha256(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    fn prompt(name: &str) -> &'static [u8] {
        match name {
            "begin" => fixture_bytes!("phone-uploads-prompt-v3/01-begin-photo.request.json"),
            "opened" => fixture_bytes!("phone-uploads-prompt-v3/01-begin-photo.json"),
            "finished" => fixture_bytes!("phone-uploads-prompt-v3/02-finish-photo.json"),
            "video" => fixture_bytes!("phone-uploads-prompt-v3/03-begin-video.json"),
            "placed" => fixture_bytes!("phone-uploads-prompt-v3/07-place.json"),
            "alone" => fixture_bytes!("phone-uploads-prompt-v3/10-begin-photo-alone.json"),
            _ => unreachable!(),
        }
    }

    #[test]
    fn missing_model_facts_do_not_turn_a_prompt_upload_into_a_folder_upload() {
        for bytes in [
            fixture_bytes!("phone-uploads-held-v1/01-begin-nothing-held.json").as_slice(),
            fixture_bytes!("phone-uploads-held-v1/07-begin-notes-nothing-held.json").as_slice(),
        ] {
            let opened: Opened = super::super::decode(bytes).unwrap();
            assert!(opened.prompt(b"bytes").unwrap().fits);
        }
        let attached: Attached =
            super::super::decode(fixture_bytes!("phone-uploads-held-v1/02-finish.json")).unwrap();
        assert_eq!(attached.attachment_id, "00000000000000000000000000000001");
        let folder: Opened = super::super::decode(fixture_bytes!(
            "phone-uploads-held-v1/03-begin-type-refused.json"
        ))
        .unwrap();
        assert_eq!(folder.prompt(b"bytes"), None);
    }

    #[test]
    fn a_begin_asks_for_the_prompt_and_reads_where_occipital_puts_the_file() {
        let recorded: serde_json::Value = serde_json::from_slice(prompt("begin")).unwrap();
        let begin = &recorded["params"];
        let params = begin_params(
            "opencode2",
            begin["session"].as_str().unwrap(),
            begin["name"].as_str().unwrap(),
            begin["mime"].as_str().unwrap(),
            &vec![0; begin["size"].as_u64().unwrap() as usize],
        );
        for key in ["mime", "name", "prompt", "session", "size"] {
            assert_eq!(params[key], begin[key], "{key}");
        }
        let small = [0u8; 46];
        let opened: Opened = super::super::decode(prompt("opened")).unwrap();
        assert_eq!(
            opened.prompt(&small),
            Some(Prompt {
                media_only: Some(false),
                fits: true
            })
        );
        let alone: Opened = super::super::decode(prompt("alone")).unwrap();
        assert_eq!(alone.prompt(&small).unwrap().media_only, Some(true));
        // A file the model can't take goes to the folder.
        let video: Opened = super::super::decode(prompt("video")).unwrap();
        assert_eq!(video.prompt(&small), None);
        // So does every file from an Occipital without the prompt path.
        let old: Opened = super::super::decode(fixture_bytes!(
            "phone-reader-upload-reference-v1/10-head-upload-begin.json"
        ))
        .unwrap();
        assert_eq!(old.prompt(&small), None);
        let attached: Attached = super::super::decode(prompt("finished")).unwrap();
        assert_eq!(attached.attachment_id, "00000000000000000000000000000001");
        let placed: Placed = super::super::decode(prompt("placed")).unwrap();
        assert!(placed.path.ends_with("/photo.jpg"));
    }

    #[test]
    fn a_quick_sessions_picture_stays_in_the_prompt_on_both_hosts() {
        // The folder-check addition must not change prompt delivery or the
        // session and file each host sees, including on an older service.
        for set in [
            "phone-reader-quick-session-v2",
            "phone-reader-quick-session-v3",
        ] {
            check_session_photos(set);
        }
    }

    fn check_session_photos(set: &str) {
        for host in ["model-runner", "opencode2"] {
            let frame = |name: &str| {
                std::fs::read(format!("../../fixtures/{set}/{host}-{name}.json")).unwrap()
            };
            let request = |name: &str| {
                serde_json::from_slice::<serde_json::Value>(&frame(&format!("{name}.request")))
                    .unwrap()
            };
            let begin = request("06-upload-begin");
            let size = begin["params"]["size"].as_u64().unwrap();
            assert!(matches!(size, 70 | 3592));
            // The captured chunk contains its header, not the picture bytes.
            let opened: Opened = super::super::decode(&frame("06-upload-begin")).unwrap();
            assert!(opened.prompt(&vec![0; size as usize]).unwrap().fits);
            assert_eq!(request("07-upload-chunk"), chunk_head(&opened.upload_id, 0));
            let held: Holds = super::super::decode(&frame("07-upload-chunk")).unwrap();
            assert_eq!(held.committed, size);
            let finish = request("08-upload-finish");
            assert_eq!(finish["method"], Op::OccipitalUploadFinish.name());
            assert_eq!(finish["params"]["upload_id"], opened.upload_id);
            let attached: Attached = super::super::decode(&frame("08-upload-finish")).unwrap();
            assert_eq!(
                request("09-send-picture")["params"]["parts"][0]["attachment_id"],
                attached.attachment_id
            );
        }
    }

    #[test]
    fn a_prompt_without_runner_facts_does_not_require_text() {
        let opened: Opened = super::super::decode(fixture_bytes!(
            "phone-uploads-held-v1/01-begin-nothing-held.json"
        ))
        .unwrap();
        assert_eq!(opened.prompt(b"photo").unwrap().media_only, None);
    }

    #[test]
    fn a_recorded_movie_goes_to_the_folder_without_changing_its_bytes() {
        use super::super::decode;
        let movie = fixture_bytes!("phone-uploads-video-v2/IMG_0042.MOV");
        let frame: serde_json::Value = serde_json::from_str(fixture!(
            "phone-uploads-video-v2/01-begin-video.request.json"
        ))
        .unwrap();
        let mut params = begin_params("opencode2", "s", "IMG_0042.MOV", "video/quicktime", movie);
        // Desktop supplies the harness explicitly; the paired request omits it.
        assert_eq!(
            params.as_object_mut().unwrap().remove("harness"),
            Some(json!("opencode2"))
        );
        assert_eq!(frame["params"], params);
        for reply in [
            fixture_bytes!("phone-uploads-video-v2/01-begin-video.json").as_slice(),
            fixture_bytes!("phone-uploads-video-v2/04-begin-video-over-prompt-size.json")
                .as_slice(),
        ] {
            let opened: Opened = decode(reply).unwrap();
            assert_eq!(opened.destination.as_deref(), Some("folder"));
            assert_eq!(opened.prompt(movie), None);
        }
        let held: Holds = decode(fixture_bytes!("phone-uploads-video-v2/02-status.json")).unwrap();
        assert_eq!(held.committed, movie.len() as u64);
        let placed: Placed =
            decode(fixture_bytes!("phone-uploads-video-v2/03-finish.json")).unwrap();
        assert!(placed.path.ends_with("/IMG_0042.MOV"));
    }

    #[test]
    fn recorded_placement_checks_cover_both_ways_a_file_reaches_the_folder() {
        use super::super::decode;
        let opened: Opened = decode(fixture_bytes!(
            "phone-uploads-folder-check-v1/01-begin.json"
        ))
        .unwrap();
        let held: Opened = decode(fixture_bytes!(
            "phone-uploads-folder-check-v1/04-begin-prompt.json"
        ))
        .unwrap();
        let finished: Attached = decode(fixture_bytes!(
            "phone-uploads-folder-check-v1/05-finish-prompt.json"
        ))
        .unwrap();
        assert_eq!(opened.checks_folder_until(), Some(1_767_312_000_000));
        assert_eq!(held.checks_folder_until(), Some(1_767_312_000_000));
        assert_eq!(
            expiry(finished.expires_at.as_ref()),
            Some(1_767_312_000_000)
        );
        for (op, call, bytes) in [
            (
                Op::OccipitalUploadFinish,
                Placing::Finish,
                fixture_bytes!("phone-uploads-folder-check-v1/03-finish-folder-changed.json")
                    .as_slice(),
            ),
            (
                Op::OccipitalUploadPlace,
                Placing::Place,
                fixture_bytes!("phone-uploads-folder-check-v1/06-place-folder-changed.json")
                    .as_slice(),
            ),
        ] {
            let error = CallError::Module(serde_json::from_slice(bytes).unwrap());
            let failure = described(op, "notes.txt", &error);
            assert_eq!(failure.refusal, Some((Refusal::FolderChanged, call)));
            assert_eq!(failure.waits, None);
        }
    }

    #[test]
    fn a_folder_check_does_not_change_which_uploads_go_in_the_prompt() {
        use super::super::decode;
        let read = |bytes| decode::<Opened>(bytes).unwrap();
        for reply in [
            fixture_bytes!("phone-uploads-folder-check-v1/01-begin.json").as_slice(),
            fixture_bytes!("phone-uploads-not-permitted-v2/01-begin.json").as_slice(),
            fixture_bytes!("phone-uploads-held-v2/03-begin-type-refused.json").as_slice(),
        ] {
            assert!(read(reply).prompt(b"bytes").is_none());
        }
        for (opened, finished) in [
            (
                fixture_bytes!("phone-uploads-folder-check-v1/04-begin-prompt.json").as_slice(),
                fixture_bytes!("phone-uploads-folder-check-v1/05-finish-prompt.json").as_slice(),
            ),
            (
                fixture_bytes!("phone-uploads-held-v2/01-begin-nothing-held.json").as_slice(),
                fixture_bytes!("phone-uploads-held-v2/02-finish.json").as_slice(),
            ),
            (
                fixture_bytes!("phone-uploads-prompt-v4/01-begin-photo.json").as_slice(),
                fixture_bytes!("phone-uploads-prompt-v4/02-finish-photo.json").as_slice(),
            ),
        ] {
            let opened = read(opened);
            assert!(opened.prompt(b"bytes").unwrap().fits);
            let held: Attached = decode(finished).unwrap();
            // These three recordings use matching IDs. The send must still
            // use the finish reply, not assume all uploads work that way.
            assert_eq!(held.attachment_id, opened.upload_id);
        }
        let unknown = read(fixture_bytes!(
            "phone-uploads-files-need-text-v2/01-begin-media_only-unknown.json"
        ));
        assert_eq!(unknown.prompt(b"bytes").unwrap().media_only, None);
    }

    #[test]
    fn a_file_over_the_models_limit_is_not_held_for_the_prompt() {
        let opened: Opened = super::super::decode(prompt("opened")).unwrap();
        // 5,242,880 bytes is the most the sample's model takes.
        let large = vec![0u8; 5_242_881];
        assert_eq!(opened.prompt(&large).map(|p| p.fits), Some(false));
        // An image whose longest side is over 8,000 pixels doesn't fit either.
        let mut png = Vec::new();
        image::DynamicImage::new_luma8(8_001, 1)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(!within(&png, None, Some(8_000)));
        assert!(within(&png, None, Some(8_001)));
        // A limit not reported doesn't bind.
        assert!(within(&large, None, None));
    }
}
