//! An Alfonso's transcript, from the session reader the Alfonso apps share:
//! `session.transcript_page` for a page of messages, newest or older, and
//! `session.transcript_watch` for what is appended after the page.
//!
//! Occipital, the apps' chat server, serves the
//! sessions a runner hosts: Broca's workers and the heads on Thalamus's
//! runners.
//! Messages are decoded one at a time, so one message this app cannot read is
//! reported and skipped rather than losing the page. A part of a type this
//! app does not know is kept by that type rather than failing its message.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::clock::Zone;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::activity::Activity;

mod account_limit;
mod apply;
mod changes;
mod claim;
mod countdown;
mod display;
mod ending;
mod fallback;
mod handover;
mod identity;
mod live;
mod model_list;
mod noting;
pub mod opening;
mod part;
mod places;
mod plain;
mod reply_method;
mod retention;
pub use retention::WatchedFloor;
mod running;
pub mod saved;
mod turn_ends;
pub use account_limit::AccountLimitReset;
pub use changes::Changes;
pub use claim::{ClaimError, ClaimReply};
pub use display::{
    Admitted, Announced, Baseline, BaselineBlock, Batch, BlockKind, Display, Expiry, Frame,
    LiveCall, Mode, Phase, Sequenced, WatchSeq, display, display_params,
};
#[cfg(test)]
use ending::{ACCOUNT_SEARCH, PLAIN_FAILURE, moment};
pub use ending::{ACCOUNT_SEARCH_LINE, Ending, MEDIA_LIMIT, Tone};
pub use fallback::{FallbackRound, RoundEnd};
pub use handover::{Piece, Pieces, Placement, UNMATCHED_GRACE};
pub use identity::LiveId;
pub use live::{Block, Live};
pub use model_list::WITHDRAWN as MODEL_LIST_WITHDRAWN;
pub use model_list::{ModelList, computer_label};
pub use reply_method::ReplyMethod;
pub use running::{CallFacts, NoFacts, Running, answers_claim, moving_words};
use turn_ends::{ClaimHistory, TurnEnds};
pub use turn_ends::{ReportedEnds, ReportedSaid, TurnEnd};

#[cfg(test)]
mod claim_retry_tests;
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod final_page_tests;
#[cfg(test)]
mod identity_tests;
#[cfg(test)]
mod live_reply_method_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod ordered_watch_tests;
#[cfg(test)]
mod plain_feed_tests;
#[cfg(test)]
mod running_tests;
#[cfg(test)]
mod spend_limit_tests;

/// How many messages a page asks for, the newest page and each older one.
/// A full page keeps scrolling back to as few reads as possible.
pub const PAGE: u64 = 100;

/// Who wrote a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    /// A tool result. Its call, with the result's size, is a part of the
    /// assistant message before it.
    Tool,
    /// Any role this app does not recognize.
    Other(String),
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            other => Role::Other(other.to_string()),
        })
    }
}

/// One part of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Markdown.
    Text(String),
    /// Chat Views removed a closing line and left no other words in this part.
    ClosingOnly,
    /// The model's reasoning before or between its replies, with the part's
    /// key within its message when the reader gives one (Occipital does), by
    /// which Magic Context names the reasoning it dropped.
    Reasoning {
        text: String,
        part_key: Option<String>,
    },
    /// Text the harness put into the session in a user message, such as a
    /// notice or a reminder, rather than something the person wrote.
    Injected {
        text: String,
        host_code: Option<String>,
    },
    /// A note the chat's host program wrote, of a kind this app knows, rather
    /// than something the person wrote. Its exact words went to the model;
    /// the app says what happened instead.
    HostNote(HostNote),
    Tool {
        tool: String,
        /// The call's arguments as JSON text, cut short when
        /// `arguments_truncated` says so.
        arguments: Option<String>,
        /// The full result, supplied only by an exact message read: the text
        /// the model was given, never the runner's stored form of it.
        content: Option<String>,
        /// The files the call returned beside that text, in order, such as a
        /// screenshot. Like `content`, only an exact message read lists them,
        /// and only from a runner that serves a tool's files by reference;
        /// elsewhere a file stays a line in the text.
        media: Vec<ToolFile>,
        arguments_truncated: bool,
        /// The size of the call's result in bytes, when the reader knows it.
        output_bytes: Option<u64>,
        /// How the call ended, such as "completed" or "error", when the
        /// reader says.
        status: Option<Box<str>>,
        /// Whether the call failed. Broca's pages mark a failure only this
        /// way, with no `status`.
        is_error: Option<bool>,
        /// When the call began running and when its answer was recorded,
        /// in Unix milliseconds, each when the runner recorded it.
        started_at_ms: Option<u64>,
        finished_at_ms: Option<u64>,
        /// Why the call ended without an answer, such as "interrupted" or
        /// "denied". An open set: a value this app doesn't know is shown as
        /// sent.
        unanswered: Option<Box<str>>,
        /// The call's key, which a live tool frame for the same call also
        /// carries, when the reader gives one (Occipital does;
        /// Prefrontal doesn't).
        call_key: Option<String>,
        /// The id the model gave the call, which a live tool frame for the
        /// same call carries too. It tells a stored call from one the stream
        /// shows when either has no key ([`LiveCall::stored_as`]).
        call_id: Option<Box<str>>,
        /// The tool schema version whose provider may supply a display view.
        schema_pin: Option<String>,
        /// Arguments bounded for a row; absent or non-object arguments stay plain.
        input: Option<Box<serde_json::Map<String, Value>>>,
        /// JSON Pointers to strings shortened in `input`, in member order.
        input_truncated_fields: Vec<String>,
        /// The part's key within its message, by which Magic Context names
        /// the part it stamped or dropped, when the reader gives one
        /// (Occipital does).
        part_key: Option<String>,
        /// The model's provider ran the call itself, such as a hosted web
        /// search, so nothing on this computer ran it. Occipital marks such a
        /// part and leaves the mark out otherwise.
        provider_executed: bool,
    },
    /// A file the message carries, such as an image the person attached:
    /// its name, type and size in bytes, each when the reader gives it.
    /// Occipital also names its digest, by which [`super::media`] reads an
    /// image, and an image's size in pixels as drawn, when it knows them.
    File {
        name: Option<String>,
        mime: Option<String>,
        bytes: Option<u64>,
        sha256: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        /// A video's shown size and length, when Occipital has read the
        /// file as a video ([`page_video`]).
        video: Option<super::media::VideoFacts>,
    },
    /// The agent's message to the person, written with prefrontal's `say`
    /// tool. Occipital serves such a call as this part, in place of a tool
    /// call, once the call is stored without an error.
    Message(Box<SayMessage>),
    /// A part whose stored data could not be read. Its position in the
    /// parts is enough to draw the marker; the view does not use its key.
    Unreadable,
    /// A part of a type this app does not draw yet, by that type.
    Other(String),
}

/// What the agent said with `say`, as Occipital serves it in a `message`
/// part (`phone-reader-say-v1`). Its text is Markdown with display tags
/// such as badges and tables, which draw only as the message's `rich_ui`
/// stamp allows: the stamp names the tag dialect and catalog the reply was
/// written for, exactly as for the agent's ordinary reply text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SayMessage {
    pub text: String,
    /// The person's message it answers, once prefrontal's record names it.
    pub reply_to: Option<SayReply>,
    /// The images, files, links and changes it carries. Absent until
    /// prefrontal's record is stored, and on a message that names none. Read
    /// item by item: one this app can't read is left out, and the message and
    /// its other items still show.
    #[serde(default, deserialize_with = "readable_media")]
    pub media: Vec<SayMedia>,
    /// `chat`, `info`, `attention` or `urgent`: how strongly it asks for
    /// the person's attention. An open set.
    pub level: Option<String>,
    /// The `say` call whose live message gives way to this stored part.
    pub call_id: Option<String>,
    pub call_key: Option<String>,
    /// The part's key within its message, as for a tool part.
    pub part_key: Option<String>,
}

/// The person's message a `say` answers, and the words of it the agent
/// quoted. Prefrontal keeps a quote only when it matched the person's own
/// words exactly, and this app keeps one only when marked `verified`, so a
/// quote the agent made up never shows as the person's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SayReply {
    pub message_id: String,
    pub quote: Option<String>,
    /// Absent unless the quote was matched.
    #[serde(default)]
    pub verified: bool,
}

/// An image, video, file, link or change set a `say` carries. Files are
/// artifacts, so they open by their id; a link is never fetched. Members a
/// kind doesn't have are absent, and a kind this app doesn't know keeps its
/// name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SayMedia {
    pub kind: String,
    /// The item's bytes in prefrontal; for a change set, the unified diff,
    /// read only when the person opens it.
    pub artifact: Option<String>,
    pub mime: Option<String>,
    pub byte_count: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A file's display name.
    pub name: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    /// A change set's repository.
    pub repo: Option<DiffRepo>,
    /// A change set is exactly one of a pull request, a commit (its full
    /// SHA) or a range of commits.
    pub pr: Option<PullRequest>,
    pub commit: Option<String>,
    pub range: Option<CommitRange>,
    /// A change set's files, at most 200. Absent on every other kind.
    #[serde(default)]
    pub files: Vec<DiffFile>,
    /// A change set's added and removed lines over every file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// A file's shown size and length when Occipital read it as a video,
    /// the same facts a video's file part carries ([`page_video`]). Absent
    /// for a file it doesn't read as a video, and for one whose read hadn't
    /// finished when the page was made; a later page carries them.
    #[serde(default, deserialize_with = "say_video")]
    pub video: Option<super::media::VideoFacts>,
}

/// The `video` member of a `say` file item, read as a file part's is: a
/// value that can't be read is logged and counts as absent, so it never
/// hides the file or the message's other items.
fn say_video<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<super::media::VideoFacts>, D::Error> {
    Ok(page_video(&Value::deserialize(d)?))
}

/// The repository a change set is in. With `host` and `owner` it has a web
/// page; a checkout on a computer names only `name`, and links nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffRepo {
    pub host: Option<String>,
    pub owner: Option<String>,
    pub name: String,
}

/// A pull request by its number, and the commit it was at, as a full SHA.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub head: Option<String>,
}

/// The commits after `base` up to `head`, both full SHAs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRange {
    pub base: String,
    pub head: String,
}

/// One file of a change set: its lines added and removed, or that it is
/// binary, which has no line counts. `from` is a renamed file's old path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffFile {
    pub path: String,
    pub from: Option<String>,
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// Absent unless the file is binary.
    #[serde(default)]
    pub binary: bool,
}

/// A `say` message's items, each read on its own: one this app can't read is
/// logged and left out, so it can't hide the message or its other items.
fn readable_media<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<SayMedia>, D::Error> {
    let items = Vec::<Value>::deserialize(d)?;
    Ok(items
        .into_iter()
        .filter_map(|item| match serde_json::from_value(item) {
            Ok(media) => Some(media),
            Err(error) => {
                log_line!("transcript: left out an item a message carries: {error}");
                None
            }
        })
        .collect())
}

impl SayMessage {
    /// The `message` part `value`, or none when it has no text. A quote
    /// that wasn't matched is dropped here, so nothing later can draw it.
    fn of(value: &Value) -> Option<Self> {
        let mut said: SayMessage = serde_json::from_value(value.clone()).ok()?;
        if let Some(reply) = said.reply_to.as_mut()
            && !reply.verified
        {
            reply.quote = None;
        }
        Some(said)
    }
}

/// A note the chat's host program wrote into the chat, by the `hostCode`
/// Occipital serves on it: why the reply stopped, or why the agent was asked
/// to go on. The same codes may come from any runner, so the words name the
/// agent and its host, never one program, as the phone's do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostNote {
    /// The person stopped the previous reply.
    Interrupted,
    /// The person stopped the reply during a tool call.
    InterruptedForToolUse,
    /// The reply's stream was cut before it finished.
    ContinuedAfterInterruption,
    /// The host program restarted while the agent was working.
    ContinuedAfterRestart,
    /// The reply stopped at its length limit.
    ContinuedAfterOutputLimit,
}

impl HostNote {
    /// The note a host code names. A code this app doesn't know is none, so
    /// its note stays the host's own text.
    pub fn of(code: &str) -> Option<Self> {
        match code {
            "interrupted" => Some(Self::Interrupted),
            "interrupted_for_tool_use" => Some(Self::InterruptedForToolUse),
            "continued_after_interruption" => Some(Self::ContinuedAfterInterruption),
            "continued_after_restart" => Some(Self::ContinuedAfterRestart),
            "continued_after_output_limit" => Some(Self::ContinuedAfterOutputLimit),
            _ => None,
        }
    }

    /// The host code, as a saved chat keeps it.
    pub fn code(self) -> &'static str {
        match self {
            Self::Interrupted => "interrupted",
            Self::InterruptedForToolUse => "interrupted_for_tool_use",
            Self::ContinuedAfterInterruption => "continued_after_interruption",
            Self::ContinuedAfterRestart => "continued_after_restart",
            Self::ContinuedAfterOutputLimit => "continued_after_output_limit",
        }
    }

    /// What happened, in the phone's words for it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Interrupted => "You stopped the previous reply.",
            Self::InterruptedForToolUse => "You stopped the reply during a tool call.",
            Self::ContinuedAfterInterruption => {
                "The reply was cut off, so the Fonso was asked to go on."
            }
            Self::ContinuedAfterRestart => {
                "The Fonso\u{2019}s host restarted, so the Fonso was asked to go on."
            }
            Self::ContinuedAfterOutputLimit => {
                "The reply reached its length limit, so the Fonso was asked to go on."
            }
        }
    }
}

/// A file a tool call returned, described as a file a message carries is,
/// without a name: [`super::media`] reads its thumbnail or its bytes by its
/// digest, as for a photo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolFile {
    pub mime: Option<String>,
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
    /// An image's size in pixels, when the reader knows it.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ToolFile {
    /// The file `value` describes, or none when it isn't one: a reader that
    /// later lists another kind of thing beside files isn't drawn as one.
    fn of(value: &Value) -> Option<Self> {
        if value.get("type").and_then(Value::as_str) != Some("file") {
            return None;
        }
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let pixels = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
        };
        Some(Self {
            mime: text("mime"),
            bytes: value.get("byteCount").and_then(Value::as_u64),
            sha256: text("sha256"),
            width: pixels("width"),
            height: pixels("height"),
        })
    }
}

/// The `video` member of a file part: the same facts the thumbnail read
/// answers, read with its decoder, so the chat can give the video's tile its
/// size before that read answers. Occipital leaves the member out for a file
/// it doesn't read as a video (WebM, for one), for a video whose read hadn't
/// finished when the page was made, and on pages from before it sent them;
/// the chat then waits for the thumbnail read as it always has. A member
/// that can't be read counts as absent, so it never hides the file.
fn page_video(value: &Value) -> Option<super::media::VideoFacts> {
    if value.is_null() {
        return None;
    }
    serde_json::from_value(value.clone())
        .inspect_err(|error| log_line!("transcript: unreadable video facts on a file: {error}"))
        .ok()
}

/// The host code of the two sentences Claude Code puts around a message the
/// person sent while it was working.
const CLAUDE_CODE_MID_TURN: &str = "claude_code_mid_turn";

impl Part {
    /// The text of an injected part that the chat draws as a notice.
    ///
    /// Claude Code's sentences around a mid-turn message are neither a notice
    /// nor the person's words, so the chat draws nothing for them and this
    /// answers `None`. The step log asks here only for a step's one line, so
    /// that line names the person. An opened step shows the step as the model
    /// read it, wrapper included.
    pub fn chat_notice_text(&self) -> Option<&str> {
        match self {
            Self::Injected { text, host_code }
                if host_code.as_deref() != Some(CLAUDE_CODE_MID_TURN) =>
            {
                Some(text)
            }
            _ => None,
        }
    }
}

/// One message of the transcript.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(from = "Stored")]
pub struct Message {
    pub message_id: String,
    /// Its place in the session's history; older messages have lower ones.
    /// Absent on history from before a session moved onto a runner, which
    /// Occipital serves unnumbered.
    pub ordinal: Option<u64>,
    pub role: Role,
    pub reply_method: ReplyMethod,
    pub parts: Vec<Part>,
    /// Each part's place in its message (`order`), by the part's index: the
    /// place a live block of the same order gives way to it at. Empty when
    /// no part carries one ([`Message::placement`]).
    pub orders: Vec<Option<u64>>,
    /// Messages sent during one tool call can land as parts of one stored row.
    /// The host names each message's words part in `hostFrames`, in stored order.
    pub host_frames: Vec<HostFrame>,
    /// Present only when the producer opted this reply into display tags.
    pub rich_ui: Option<RichUi>,
    /// When it was written. Absent when the session's runner does not
    /// record write times.
    pub created_at_ms: Option<i64>,
    /// The id a client sent this message with, when Prefrontal can tell: how a
    /// message the person sent from this app is found once it arrives.
    pub client_message_id: Option<String>,
    /// Who sent it, when it isn't the person's own ([`Marks`]).
    #[serde(flatten)]
    pub marks: Marks,
    /// Why the reply failed, as its host stored it: a reply the provider
    /// refused has no words of its own, and this is all there is to show.
    /// Prefrontal sends it on OpenCode 1 replies
    /// (`transcript-claim-vectors-v1.2`).
    pub error: Option<MessageError>,
    /// The requested and answering models, only when the host knows a fallback occurred.
    pub model_fallback: Option<ModelFallback>,
    /// Present when the runner wrote the entry rather than the model.
    pub runner_entry: Option<RunnerEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HostFrame {
    /// Index into the decoded message's `parts`, not the runner's part number.
    pub part: usize,
    pub code: String,
}

/// What the step log says of an assistant step that holds no reply.
#[derive(Debug, PartialEq, Eq)]
pub enum StepReply {
    /// The model's reply never came, or its host stored it as failed. The
    /// words say which, and the row is drawn as a failure.
    Failed(String),
    /// The runner wrote the empty entry itself, so nothing failed. `summary`
    /// is the row's quiet line and `detail` what it says when opened.
    RunnerWritten {
        summary: &'static str,
        detail: String,
    },
}

/// Whether the message at `at` is a step with no reply, and of which kind.
///
/// An assistant message stored with nothing in it is a reply the model never
/// gave. Pi stores a request whose reply stream ended empty (HTTP 200, no
/// content, no usage) that way, and the turn ends without the model
/// answering. A reply its host marked as failed has ended too, turn or not.
///
/// An empty entry the runner marks as its own is neither: Thalamus writes
/// one where Claude Code saved no reply for a step that finished, so that the
/// run always names a reply. Whatever its code, it is not a failure.
pub fn step_reply(messages: &[Message], at: usize, in_turn: bool) -> Option<StepReply> {
    let message = messages.get(at)?;
    if message.role != Role::Assistant {
        return None;
    }
    if message.parts.is_empty()
        && let Some(entry) = &message.runner_entry
    {
        let (summary, detail) = match &entry.code {
            RunnerEntryCode::HostStoredNoReply => (
                "No reply saved",
                "The host saved no reply for this step, so the runner wrote this empty entry."
                    .into(),
            ),
            RunnerEntryCode::Other(code) => (
                "Written by the runner",
                format!("The runner wrote this empty entry. Its reason: {code}."),
            ),
        };
        return Some(StepReply::RunnerWritten { summary, detail });
    }
    if let Some(error) = &message.error {
        return Some(StepReply::Failed(format!("Failed: {}", error.summary())));
    }
    // The host can store the newest reply before its first part arrives.
    // Until the turn ends, an unmarked empty reply there may still be written.
    (message.parts.is_empty() && (at + 1 < messages.len() || !in_turn))
        .then(|| StepReply::Failed("Failed, no reply".into()))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ModelFallback {
    pub requested: String,
    pub answered: String,
    // Older saved chats parse so the format check can discard them quietly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ModelFallbackReason>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ModelFallbackReason {
    pub by: ModelFallbackBy,
    /// The provider's refusal category, an open lowercase id. Absent when
    /// the provider named none, which a runner then leaves out: the reason
    /// still stands on `by` and `cause`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub cause: ModelFallbackCause,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelFallbackBy {
    Client,
    Provider,
    #[serde(untagged)]
    Other(String),
}

impl<'de> Deserialize<'de> for ModelFallbackBy {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Ok(match name.as_str() {
            "client" => Self::Client,
            "provider" => Self::Provider,
            _ => Self::Other(name),
        })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelFallbackCause {
    RefusedHere,
    Round,
    #[serde(untagged)]
    Other(String),
}

impl<'de> Deserialize<'de> for ModelFallbackCause {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Ok(match name.as_str() {
            "refused_here" => Self::RefusedHere,
            "round" => Self::Round,
            _ => Self::Other(name),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RunnerEntry {
    pub code: RunnerEntryCode,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunnerEntryCode {
    HostStoredNoReply,
    #[serde(untagged)]
    Other(String),
}

impl<'de> Deserialize<'de> for RunnerEntryCode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let code = String::deserialize(d)?;
        Ok(match code.as_str() {
            "host_stored_no_reply" => Self::HostStoredNoReply,
            _ => Self::Other(code),
        })
    }
}

/// The error a host stored on a reply that failed.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MessageError {
    /// The host's name for the kind of failure, such as `APIError` or
    /// `ProviderAuthError`. Open, so a new name passes as it is.
    pub name: String,
    /// The provider's or host's own words. May be empty.
    pub message: String,
    /// The provider's HTTP status, when the failure was a provider's answer.
    pub status_code: Option<u16>,
    /// Whether the host judged that sending again may work.
    pub is_retryable: Option<bool>,
}

impl MessageError {
    /// The provider's words to show separately from the app's summary.
    /// A blank reply has nothing for the reader to open.
    pub fn said(&self) -> Option<&str> {
        let words = self.message.trim();
        (!words.is_empty()).then_some(words)
    }

    /// What failed, in this app's own words: the provider's or host's text
    /// is quoted apart from it ([`MessageError::said`]), never shown as
    /// the app's.
    pub fn summary(&self) -> String {
        match (self.name.as_str(), self.status_code) {
            ("APIError", Some(status)) if self.is_retryable == Some(true) => format!(
                "The model\u{2019}s provider couldn\u{2019}t answer just now ({status}). Sending again may work."
            ),
            ("APIError", Some(status)) => {
                format!("The model\u{2019}s provider refused this request ({status}).")
            }
            ("APIError", None) => "The model\u{2019}s provider refused this request.".into(),
            ("ProviderAuthError", _) => {
                "The model\u{2019}s provider needs signing in again.".into()
            }
            ("MessageAbortedError", _) => "The reply was stopped before it finished.".into(),
            ("MessageOutputLengthError", _) => {
                "The reply stopped at the model\u{2019}s output limit.".into()
            }
            _ => "The reply failed.".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RichUi {
    pub dialect: String,
    pub catalog_digest: String,
}

/// A message as its host serves it, read into a [`Message`] with its
/// optional members read leniently. Hosts serve replies without the tag a
/// model writes at a reply's start (Broca since 0.4.19), so the text is
/// kept as served.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    pub message_id: String,
    /// Its place in the session's history; older messages have lower ones.
    /// Absent on history from before a session moved onto a runner, which
    /// Occipital serves unnumbered.
    pub ordinal: Option<u64>,
    pub role: Role,
    #[serde(default)]
    pub reply_method: ReplyMethod,
    // Keep the raw part keys long enough to resolve the host's references.
    pub parts: Vec<Value>,
    // Absent on a row that holds no message a host wrapped in its own
    // sentences, and on every row from a runner older than the list.
    #[serde(default, deserialize_with = "present_host_frames")]
    pub host_frames: Option<Value>,
    // A malformed or absent opt-in must not hide an otherwise readable message.
    #[serde(default, deserialize_with = "optional_rich_ui")]
    pub rich_ui: Option<RichUi>,
    /// When it was written. Absent when the session's runner does not
    /// record write times.
    pub created_at_ms: Option<i64>,
    /// The id a client sent this message with, when Prefrontal can tell: how a
    /// message the person sent from this app is found once it arrives.
    pub client_message_id: Option<String>,
    /// Who sent it, when it isn't the person's own ([`Marks`]).
    #[serde(flatten)]
    pub marks: Marks,
    // A malformed error must not hide an otherwise readable message.
    #[serde(default, deserialize_with = "optional_error")]
    pub error: Option<MessageError>,
    // An absent or unreadable fallback claim must not hide the reply itself.
    #[serde(default, deserialize_with = "optional_model_fallback")]
    pub model_fallback: Option<ModelFallback>,
    // Model replies have no mark; an unreadable mark must not hide the entry.
    #[serde(default, deserialize_with = "optional_runner_entry")]
    pub runner_entry: Option<RunnerEntry>,
}

fn present_host_frames<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    // An explicit null is an unreadable list, not an absent member.
    Value::deserialize(d).map(Some)
}

fn resolve_host_frames(value: Value, parts: &[Value]) -> Option<Vec<HostFrame>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WireFrame {
        part_key: String,
        code: String,
    }

    let frames: Vec<WireFrame> = serde_json::from_value(value).ok()?;
    let mut seen = HashSet::new();
    frames
        .into_iter()
        .map(|frame| {
            let mut matching = parts.iter().enumerate().filter(|(_, part)| {
                part.get("partKey").and_then(Value::as_str) == Some(frame.part_key.as_str())
            });
            let (part, _) = matching.next()?;
            (matching.next().is_none() && seen.insert(part)).then_some(HostFrame {
                part,
                code: frame.code,
            })
        })
        .collect()
}

fn optional_model_fallback<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<ModelFallback>, D::Error> {
    #[derive(Deserialize)]
    struct WireFallback {
        requested: String,
        answered: String,
        #[serde(flatten)]
        extra: serde_json::Map<String, Value>,
    }

    // A null member says the same as a missing one: no fallback. Only a
    // member that is there and can't be read is worth a line in the log.
    let value = Value::deserialize(d)?;
    if value.is_null() {
        return Ok(None);
    }
    let Ok(WireFallback {
        requested,
        answered,
        extra,
    }) = serde_json::from_value(value)
    else {
        log_line!("transcript: unreadable model fallback");
        return Ok(None);
    };
    // The wire puts the reason's fields beside the model names. A partial
    // or unreadable reason must not hide the two models.
    let reason = if ["by", "category", "cause"]
        .iter()
        .any(|field| extra.contains_key(*field))
    {
        match serde_json::from_value(Value::Object(extra)) {
            Ok(reason) => Some(reason),
            Err(_) => {
                log_line!("transcript: unreadable model fallback reason");
                None
            }
        }
    } else {
        None
    };
    Ok(Some(ModelFallback {
        requested,
        answered,
        reason,
    }))
}

fn optional_runner_entry<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RunnerEntry>, D::Error> {
    let entry = match Value::deserialize(d)? {
        // A null mark says the same as a missing one: the model's own reply.
        Value::Null => return Ok(None),
        object @ Value::Object(_) => serde_json::from_value(object).ok(),
        _ => None,
    };
    match entry {
        Some(entry) => Ok(Some(entry)),
        None => {
            log_line!("transcript: unreadable runner entry");
            Ok(None)
        }
    }
}

fn optional_error<'de, D: Deserializer<'de>>(d: D) -> Result<Option<MessageError>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

fn optional_rich_ui<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RichUi>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

impl From<Stored> for Message {
    fn from(stored: Stored) -> Self {
        let Stored {
            message_id,
            ordinal,
            role,
            reply_method,
            parts,
            host_frames,
            rich_ui,
            created_at_ms,
            client_message_id,
            marks,
            error,
            model_fallback,
            runner_entry,
        } = stored;
        let host_frames = host_frames.map_or_else(Vec::new, |value| {
            resolve_host_frames(value, &parts).unwrap_or_else(|| {
                log_line!("transcript: unreadable hostFrames on {message_id}");
                Vec::new()
            })
        });
        let orders: Vec<Option<u64>> = parts
            .iter()
            .map(|part| part.get("order").and_then(Value::as_u64))
            .collect();
        Message {
            message_id,
            ordinal,
            reply_method: reply_method.for_role(&role),
            role,
            parts: parts.iter().map(Part::of).collect(),
            orders: if orders.iter().any(Option::is_some) {
                orders
            } else {
                Vec::new()
            },
            host_frames,
            rich_ui,
            created_at_ms,
            client_message_id,
            marks,
            error,
            model_fallback,
            runner_entry,
        }
    }
}

/// The marks Occipital puts on a message a module sent rather than the
/// person. At most one mark identifies the sender; a hand-off also says
/// what the sender's message carries.
/// A runner sets them only once it serves llm-runner's `message_marks`, and
/// `sent_by` once it serves the senders of messages.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Marks {
    /// The words are another agent's, carried by a module: a head's brief
    /// and steers to its worker, or a peer's message to a head.
    pub speaks_for: Option<SpeaksFor>,
    /// The module's own message to the agent, such as Prefrontal's status line
    /// or Magic Context's reminders.
    pub notice: Option<NoticeMark>,
    /// A module's message that set neither mark.
    pub sent_by: Option<SentBy>,
    /// What a voice call hands the agent: the person's words inside the
    /// call module's framing. Absent means false, because an Occipital that
    /// doesn't mark hand-offs yet sends no member for one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hand_off: bool,
}

/// The agent whose words a message or a notice carries.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpeaksFor {
    pub agent_id: String,
}

/// The module that sent a notice, and how the runner delivered it, such as
/// `steer`, when it names a mode.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NoticeMark {
    pub sender: String,
    pub delivered_as: Option<String>,
}

/// The module that sent a message with neither mark.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SentBy {
    pub module: String,
}

/// The model a send naming none would use next.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct NextModel {
    pub provider: String,
    pub model: String,
    /// The effort chosen for the chat, when one is.
    pub variant: Option<String>,
    /// The effort the runner sends when none is chosen, from the vendor's
    /// documented default; Occipital names it only without `variant`. It
    /// is kept apart from `variant` so that sending the selection back, as
    /// the model picker does, never turns the vendor's default into a
    /// choice the chat keeps.
    #[serde(rename = "defaultVariant")]
    pub default_variant: Option<String>,
    /// The service tier, such as `"fast"`, that a send naming none would use
    /// next. Occipital sends it beside `model` rather than inside it, so it
    /// is set from there ([`with_tier`]); absent when the reader doesn't
    /// say, which for a session whose runner can't be given a tier means
    /// the tier is unknown.
    #[serde(skip)]
    pub service_tier: Option<String>,
}

/// The bounds Occipital enforces for this session, after combining its model
/// and runner limits. Counts are always present; byte and image bounds may be unknown.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentLimits {
    pub max_images: u64,
    pub max_files: u64,
    pub image_bytes: Option<u64>,
    pub image_long_edge_px: Option<u64>,
    // Older servers and models without a known combined file limit omit it.
    #[serde(default)]
    pub files_bytes: Option<u64>,
}

/// What the composer reads from Occipital's wrapped session.details reply.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDetails {
    /// The chat's attachment limits. Older Occipital versions omit them, so
    /// the composer uses its defaults.
    pub attachments: Option<AttachmentLimits>,
    /// The tool the agent talks to the person with, when its plan gives it
    /// one: `say`. Absent for every other agent, and from Occipital
    /// versions before it.
    pub message_tool: Option<String>,
    /// The fallback round in force when the details were read; none when
    /// they name none, or one this app can't use ([`fallback`]).
    #[serde(default, deserialize_with = "fallback::deserialize")]
    pub fallback: Option<FallbackRound>,
}

/// The chat details in Occipital's wrapped session.details reply.
pub fn chat_details(body: &[u8]) -> Result<ChatDetails, String> {
    super::decode::<ChatDetails>(body)
        .map_err(|error| format!("session details this app cannot read: {error}"))
}

/// The optional limits in Occipital's wrapped session.details reply.
pub fn attachment_details(body: &[u8]) -> Result<Option<AttachmentLimits>, String> {
    chat_details(body).map(|details| details.attachments)
}

/// The details request for `key`'s attachment limits and message tool. It
/// names the harness, as every other read of an Occipital chat does: without
/// one, Occipital looks for the session on Broca and refuses any other
/// runner's chat.
pub fn attachment_details_params(key: &Key) -> Value {
    serde_json::json!({
        "harness": key.0,
        "session": key.1,
        "attachmentLimits": true,
        "messageTool": true,
    })
}

/// Identifies one read so an older model's late reply cannot replace a newer
/// answer after a model change or a chat reopening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentRequest {
    model: Option<(String, String)>,
    generation: u64,
}

#[derive(Default)]
struct AttachmentAnswer {
    request: Option<AttachmentRequest>,
    good: Option<AttachmentLimits>,
    /// The agent talks to the person with `say`, as the last good answer
    /// said.
    says: bool,
}

/// Session bounds read once on opening and once per model change. Failed
/// reads keep a previous answer; without one, the composer uses defaults.
#[derive(Default)]
pub struct AttachmentDetails {
    by_session: HashMap<Key, AttachmentAnswer>,
    generation: u64,
}

impl AttachmentDetails {
    pub fn of(&self, key: &Key) -> Option<AttachmentLimits> {
        self.by_session.get(key).and_then(|answer| answer.good)
    }

    /// Whether `key`'s agent talks to the person with `say`, as the last
    /// good read said.
    pub fn says(&self, key: &Key) -> bool {
        self.by_session.get(key).is_some_and(|answer| answer.says)
    }

    pub fn due(&self, key: &Key, model: &Option<(String, String)>) -> bool {
        self.by_session
            .get(key)
            .and_then(|answer| answer.request.as_ref())
            .is_none_or(|request| &request.model != model)
    }

    pub fn begin(&mut self, key: &Key, model: Option<(String, String)>) -> AttachmentRequest {
        self.generation += 1;
        let request = AttachmentRequest {
            model,
            generation: self.generation,
        };
        self.by_session.entry(key.clone()).or_default().request = Some(request.clone());
        request
    }

    pub fn apply(
        &mut self,
        key: &Key,
        request: &AttachmentRequest,
        result: Result<ChatDetails, String>,
    ) {
        if let Some(answer) = self.by_session.get_mut(key)
            && answer.request.as_ref() == Some(request)
            && let Ok(details) = result
        {
            answer.good = details.attachments;
            answer.says = details.message_tool.as_deref() == Some("say");
        }
    }

    /// Drops the answer and outstanding request for a chat that will now
    /// be read from another computer.
    pub fn forget(&mut self, key: &Key) {
        self.by_session.remove(key);
    }

    /// Whether an answer or a request is held for the chat.
    pub fn holds(&self, key: &Key) -> bool {
        self.by_session.contains_key(key)
    }

    /// The next opening reads again, retaining the last good answer meanwhile.
    pub fn released(&mut self, key: &Key) {
        if let Some(answer) = self.by_session.get_mut(key) {
            answer.request = None;
        }
    }
}

/// `model` with the service tier the reply states beside it.
fn with_tier(model: Option<NextModel>, tier: Option<String>) -> Option<NextModel> {
    model.map(|model| NextModel {
        service_tier: tier,
        ..model
    })
}

/// The run a session last started, as its reader last saw it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub run_id: String,
    /// `"active"` while the run goes on, `"paused"` while it waits to go on;
    /// then how it ended, such as `"completed"`, `"max_steps"`, `"error"`
    /// or `"cancelled"`. Open, so a new word passes as it is.
    pub state: String,
    /// Why a run that goes on waits or is paused, or why it was cut off,
    /// such as `"compaction_wait"`, `"auth_required"` or `"runner_crash"`.
    /// Open, like `state`.
    pub reason: Option<String>,
    /// What failed, for a run that ended in `"error"`.
    pub error: Option<RunError>,
    /// The earliest time the runner resumes a run it paused for an account
    /// limit (`reason: "account_limit"`), in milliseconds since the epoch;
    /// absent when the runner names none (`phone-reader-account-pause-v1`).
    pub resume_not_before_ms: Option<i64>,
    /// What the run waits on, when the runner says (runner contract 0.8.45,
    /// `phone-reader-run-awaits-v2`). Absent says nothing, not that the run
    /// doesn't wait. One this app can't read is left out rather than losing
    /// the rest of the run, as Occipital does with one it can't read.
    #[serde(default, deserialize_with = "optional_awaits")]
    pub awaits: Option<Awaits>,
    /// The spending limit a paused run reached, as Chat Views passes it
    /// (samples in `fixtures/phone-reader-spend-limit-v1`). The runner takes
    /// it away once the run goes on or ends. One this app can't read is left
    /// out, and the pause still shows, without it.
    #[serde(default, deserialize_with = "optional_spend_limit")]
    pub spend_limit: Option<RunSpendLimit>,
}

fn optional_spend_limit<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<RunSpendLimit>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// The limit a run paused at, in Chat Views' words for it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSpendLimit {
    pub scope: String,
    /// The agent, project or sign-in the limit covers; absent for the
    /// overall limit.
    #[serde(default)]
    pub id: Option<String>,
    pub period: String,
    pub limit_nanos: u64,
    pub spent_nanos: u64,
    pub resets_at_ms: i64,
    /// The person's approval card for this pause, while it is open.
    #[serde(default)]
    pub card_id: Option<String>,
}

impl RunSpendLimit {
    /// The limit as the Spending Tracker names it everywhere else.
    pub fn limit(&self) -> crate::spend_pause::SpendLimit {
        crate::spend_pause::SpendLimit {
            scope: self.scope.clone(),
            id: self.id.clone(),
            period: self.period.clone(),
            limit_nanos: self.limit_nanos,
            spent_nanos: self.spent_nanos,
            resets_at_ms: self.resets_at_ms,
        }
    }
}

fn optional_awaits<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Awaits>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// What a run waits on: who ends the wait, why, and when it moves.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Awaits {
    /// Who ends the wait: `runner` (it goes on by itself), `caller` (whoever
    /// sent the turn, by sending again), `person` (the person must act, as
    /// `person` says) or `nobody` (the run's ending is final). Open: one this
    /// app doesn't know is no information, never a failure.
    pub party: String,
    /// The runner's reason code, such as `account_limit` or
    /// `provider_retry`. Open.
    pub reason: Option<String>,
    /// When the wait began, in milliseconds since the epoch.
    pub since_ms: i64,
    /// When the wait is expected to move by itself, if known.
    pub next_ms: Option<i64>,
    /// When the runner gives up, if it will.
    pub deadline_ms: Option<i64>,
    /// Which try this is, from 1, when the wait is a retry.
    pub attempt: Option<u32>,
    /// What the person must do, when `party` is `person`.
    pub person: Option<PersonAction>,
    /// Words about the wait, labelled by whose they are; they open under the
    /// wait's line, never in it.
    pub message: Option<Said>,
}

/// What the person must do to end a wait.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PersonAction {
    /// `sign_in`, `approve` or `answer`. Open.
    pub action: String,
    /// What to act on, as a label to show, such as an account's name.
    pub on: Option<String>,
}

/// Words someone else wrote, shown as a quote under this app's own line.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    /// Whose words they are: `runner`, `plugin` (a sign-in plugin), `host`
    /// (the program running the Alfonso) or `provider` (the model's
    /// provider). Open.
    pub from: String,
}

impl Said {
    /// Whose words these are, for "Show what … said" and the quote's
    /// caption: "its runner", "the model's provider".
    pub fn who(&self) -> String {
        who_said(&self.from)
    }
}

/// Whose words a quote of `from` holds: the runner, a sign-in plugin, the
/// host program running the Alfonso, or the model's provider.
pub fn who_said(from: &str) -> String {
    match from {
        "runner" => "its runner".into(),
        "plugin" => "its sign-in plugin".into(),
        "host" => "its host program".into(),
        "provider" => "the model\u{2019}s provider".into(),
        other => format!("its {}", other.replace('_', " ")),
    }
}

/// What made a run fail.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunError {
    /// The kind of failure, such as `"permanent"` (the provider refused the
    /// request), `"transient"`, `"auth_required"`, `"provider_unavailable"`,
    /// `"context_overflow"` or `"compaction"`. Open.
    pub class: String,
    /// When the provider can be used again, for `"provider_unavailable"`,
    /// or when the model's account frees up, for an account wait.
    /// Occipital also sends `retryAfterSecs` for a `"transient"` failure, one
    /// that may not happen again; it is left out, since a wait of seconds is
    /// over long before anyone reads it.
    pub resets_at_ms: Option<i64>,
    /// The code the runner contract names for the failure, when it names
    /// one: `account_limit_exhausted`, `account_selection_refused` and
    /// `concurrency_full` are waits on the model's accounts, which the
    /// agent's side goes on from, and `account_selection_final` means no
    /// account may serve it. Open.
    pub provider_code: Option<String>,
    /// Which case of `provider_code` this is, where the code has several,
    /// as the withdrawn list of AI models does ([`ModelList`]). Open.
    pub cause: Option<String>,
    /// Which account limit stopped the run, when the runner knows. The set of
    /// values isn't fixed: one the app doesn't know reads as a plain usage limit.
    pub limit_window: Option<String>,
}

/// What a session's reader lets this app do in it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Sender {
    /// Whether the app may stop the session's running turn. Absent means no.
    #[serde(default)]
    pub interrupt: bool,
    /// How a message from this app may be delivered, such as `steer` (into
    /// the running turn, at its next tool step) and `idle_start` (as the
    /// next turn). Absent means none is named.
    #[serde(default)]
    pub modes: Vec<String>,
    /// Whether "Send now" may move a queued message into the running turn:
    /// the runner offers it and the chat's host takes a steer. Absent means
    /// no, as from Occipital builds before it said so.
    #[serde(default)]
    pub promote: bool,
}

impl Sender {
    /// Whether a message may be added to the running turn ([`Mode::Steer`]).
    pub fn steers(&self) -> bool {
        self.modes.iter().any(|mode| mode == "steer")
    }
}

/// One page of messages, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// Lines about messages this app could not read and skipped.
    pub unreadable: Vec<String>,
    /// Where the page before this one starts, when there is one.
    pub before: Option<Before>,
    /// Why the page is empty, when the reader says: for example
    /// `provider_unavailable` for a session it does not serve.
    pub empty_reason: Option<String>,
    /// Names the history this page belongs to, for claims. A claim against
    /// another version cannot be matched.
    pub version: Option<String>,
    /// The opaque name of the copy served by this newest page, if requested.
    pub held_copy: Option<String>,
    /// The reader's opaque stamp of activity, including any joined messages.
    pub activity_token: Option<String>,
    pub activity: Option<Activity>,
    pub model: Option<NextModel>,
    /// Only Occipital sends these; Prefrontal's pages carry neither.
    pub last_run: Option<LastRun>,
    pub sender: Option<Sender>,
    /// The runner is still taking in the chat's history ([`Transcript::intake`]):
    /// Occipital's `historyIntake`, whatever its value, which only a newest
    /// page carries.
    pub history_intake: bool,
    /// The runner has lost touch with the program running the chat
    /// ([`Transcript::host_unknown`]): Occipital's `host`, whatever its value,
    /// which only a newest page carries.
    pub host_unknown: bool,
    /// The types of file a message to the session may carry, when the reader
    /// says: empty when it takes none. Occipital reports the supported types.
    pub accepts: Option<Vec<String>>,
    /// This app's sends the session's runner holds or turned away
    /// ([`QueuedSend`]): empty when the page lists none, as it does when it
    /// holds none. Only Occipital lists them.
    pub queued: Vec<QueuedSend>,
    /// The newest call still running, when the page was asked for it
    /// ([`running`]). A newest page asked for it and without one says that
    /// no call is known to run.
    pub running: Option<Running>,
    /// For each of the page's messages a runner streamed under an id it
    /// minted, that id ([`LiveId`]), from an ordered page's `liveIDs`. It
    /// joins the reply shown live to its stored message, and is kept with
    /// neither the messages nor the claim.
    pub live_ids: Vec<LiveId>,
    /// The reader's turn-end attribution for this page's rows, if supplied.
    pub turn_ends: Option<ReportedEnds>,
    /// Whether turns with no recorded method sent a message, when the reader knows.
    pub turn_said: Option<ReportedSaid>,
    /// The fallback round in force ([`fallback`]). A newest page always
    /// carries the session's facts, so none here says no round is in force;
    /// an older page's says nothing and is never used.
    pub fallback: Option<FallbackRound>,
}

mod queued;
use queued::queued_sends;
pub use queued::{HoldWindow, QueuedSend, queued_notice};

#[derive(Deserialize)]
struct RawPage {
    #[serde(flatten)]
    rows: RawResync,
    #[serde(flatten)]
    facts: RawPageFacts,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPageFacts {
    empty_reason: Option<String>,
    version: Option<String>,
    held_copy: Option<String>,
    activity_token: Option<String>,
    activity: Option<Activity>,
    model: Option<NextModel>,
    service_tier: Option<String>,
    last_run: Option<LastRun>,
    sender: Option<Sender>,
    /// `true`, `false`, or `"unknown"` while Prefrontal can't tell whether the
    /// session's model takes files ([`accepts`]).
    accepts_attachments: Option<Value>,
    accepted_mime_types: Option<Vec<String>>,
    /// Present, with any value, while the runner takes in the history.
    history_intake: Option<Value>,
    /// Present, with any value, while the runner can't tell whether the
    /// chat's program is alive; `"unknown"` is today's only spelling.
    host: Option<Value>,
    /// Absent when the list is empty.
    queued_sends: Option<Vec<Value>>,
    /// Only on a read that asked for it.
    running: Option<Value>,
    /// On an ordered page, the live id of each of its messages that a
    /// runner streamed under one.
    #[serde(rename = "liveIDs")]
    live_ids: Option<Vec<Value>>,
    turn_ends: Option<Value>,
    turn_said: Option<Value>,
    fallback: Option<Value>,
}

/// Where to read the page before one: before a numbered message, or, into
/// history older than a cut, from Occipital's opaque cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Before {
    Ordinal(u64),
    Cursor(String),
}

impl Before {
    /// A page's way back: its cursor when it has one, since Occipital gives a
    /// cursor rather than an ordinal where unnumbered history remains.
    fn of(ordinal: Option<u64>, cursor: Option<String>) -> Option<Before> {
        cursor.map(Before::Cursor).or(ordinal.map(Before::Ordinal))
    }

    /// The read params that ask for the page it names.
    fn param(&self) -> (&'static str, Value) {
        match self {
            Before::Ordinal(ordinal) => ("beforeOrdinal", Value::from(*ordinal)),
            Before::Cursor(cursor) => ("beforeCursor", Value::from(cursor.as_str())),
        }
    }
}

/// The file types a page says a message may carry: none when it takes no
/// files, the listed types when it does, and unknown when it says neither.
/// An `"unknown"` capability offers no files rather than guessing; any
/// other answer this app doesn't know offers none too.
fn accepts(takes: Option<Value>, types: Option<Vec<String>>) -> Option<Vec<String>> {
    match takes {
        Some(Value::Bool(true)) => Some(types.unwrap_or_default()),
        Some(_) => Some(Vec::new()),
        None => types,
    }
}

/// What the reader says about the messages the app holds, as
/// the `transcript-claim-v1.1` samples pin it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The compared part of what the app holds still matches; `new_turns` follow it.
    Matched,
    /// Held messages were rewritten in place. `resync` holds the history
    /// from the first rewritten message on.
    Diverged,
    /// The reader no longer knows the claimed history, for example after a
    /// revert. `resync` is a whole newest page.
    CursorExpired,
    /// The claim could not be checked within the reader's window; `resync`
    /// is a newest page instead.
    OutsideWindow,
    /// The messages the app holds still stand: the answer (`unchanged:
    /// true`) carries only the session's facts. Applied only when it
    /// answers the claim the app made ([`running::answers_claim`]).
    Unchanged,
    /// Any outcome this app does not recognize; the app reads the newest page
    /// again.
    Other(String),
}

impl<'de> Deserialize<'de> for Outcome {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "matched" => Outcome::Matched,
            "diverged" => Outcome::Diverged,
            "cursor_expired" => Outcome::CursorExpired,
            "outside_window" => Outcome::OutsideWindow,
            other => Outcome::Other(other.to_string()),
        })
    }
}

/// A claim's answer in a `transcript_watch` notice: the reader's verdict on
/// the claim the app sent, and what to hold instead when it cannot match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claimed {
    pub outcome: Outcome,
    /// On a matched claim, the oldest compared row. Earlier rows are
    /// unconfirmed, not rewrites, so a match leaves them in place.
    pub vouched_from_message_id: Option<String>,
    /// The messages after the claim's newest one, oldest first.
    pub new_turns: Vec<Message>,
    /// After `Diverged`, `CursorExpired` or `OutsideWindow`: the messages to
    /// hold instead, oldest first.
    pub resync: Option<Vec<Message>>,
    /// With `resync`, where the page before it starts, when there is one.
    pub resync_before: Option<Before>,
    pub unreadable: Vec<String>,
    /// The history's version now, for the next claim.
    pub version: Option<String>,
    pub held_copy: Option<String>,
    pub activity_token: Option<String>,
    pub activity: Option<Activity>,
    pub model: Option<NextModel>,
    /// The session's last run, when the notice says; absent says nothing
    /// about it.
    pub last_run: Option<LastRun>,
    /// What the reader lets this app do in the session, when the answer
    /// says. A chat read on from a claim, as one reopened from the app's
    /// cache is, learns it only from here.
    pub sender: Option<Sender>,
    /// Every claim verdict reports history intake, even when it carries
    /// no other session facts. Only a running intake has a marker.
    pub history_intake: bool,
    /// Whether the runner has lost touch with the chat's program. Unlike
    /// `historyIntake`, `host` comes only with the session's facts.
    pub host_unknown: Option<bool>,
    /// The sends the runner holds or turned away ([`QueuedSend`]), when the
    /// answer says, by the same rule: an answer with the session's facts and
    /// no list lists none.
    pub queued: Option<Vec<QueuedSend>>,
    /// The newest call still running, when the answer says, by the same
    /// rule: an answer with the session's facts and no call says that none
    /// is known to run ([`running::said`]). Only a read that asked for it
    /// is told.
    pub running: Option<Option<Running>>,
    /// The claim the answer says it answers, as the reader repeats it.
    pub answers: Option<Value>,
    /// For each message the answer carries that a runner streamed under an
    /// id it minted, that id ([`Page::live_ids`]).
    pub live_ids: Vec<LiveId>,
    turn_ends: Option<ReportedEnds>,
    turn_said: Option<ReportedSaid>,
    /// The fallback round in force, when the answer carries the session's
    /// facts: `Some(None)` says no round is in force, and `None` says
    /// nothing ([`fallback`]).
    pub fallback: Option<Option<FallbackRound>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawClaimed {
    /// Absent from an `unchanged` answer.
    claim: Option<Outcome>,
    #[serde(default)]
    unchanged: bool,
    answers: Option<Value>,
    /// Absent on a reply that carries no turns.
    new_turns: Option<Vec<Value>>,
    /// The oldest held message the reader compared. A matched answer always
    /// names it; one without it cannot be trusted.
    vouched_from_message_id: Option<String>,
    resync: Option<RawResync>,
    version: Option<String>,
    held_copy: Option<String>,
    activity_token: Option<String>,
    activity: Option<Activity>,
    model: Option<NextModel>,
    service_tier: Option<String>,
    last_run: Option<LastRun>,
    sender: Option<Sender>,
    history_intake: Option<Value>,
    host: Option<Value>,
    queued_sends: Option<Vec<Value>>,
    running: Option<Value>,
    #[serde(rename = "liveIDs")]
    live_ids: Option<Vec<Value>>,
    turn_ends: Option<Value>,
    turn_said: Option<Value>,
    fallback: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawResync {
    messages: Vec<Value>,
    next_before_ordinal: Option<u64>,
    /// Where the page before this one starts when its messages have no
    /// ordinal to name: an opaque cursor from Occipital, the module that
    /// serves chats. The oldest numbered page carries it, and so does every
    /// unnumbered page until the chat's start.
    next_before_cursor: Option<String>,
}

#[derive(Deserialize)]
struct RawEmptyClaimPage {
    claim: Option<Outcome>,
    resync: Option<RawResync>,
    #[serde(flatten)]
    facts: RawPageFacts,
}

/// The answer to a page read that claimed only a version ([`empty_claim`]).
pub enum EmptyAnswer {
    /// The chat is still empty at that version. The answer carries the
    /// session's facts alone ([`Outcome::Unchanged`]).
    Unchanged(Claimed),
    /// The page the chat has now.
    Page(Page),
}

/// A page from a `transcript_page` reply's success body.
pub fn page(body: &[u8]) -> Result<Page, String> {
    let raw: RawPage =
        super::decode(body).map_err(|error| format!("a page this app cannot read: {error}"))?;
    Ok(decoded_page(raw.rows, raw.facts))
}

/// The answer to a page read that claimed only a version, which is how an
/// empty chat is read again: that the chat is still empty at that version,
/// with the session's facts, or the page it now has. The reader sends that
/// page as the rows of a `resync`, with the page's other fields beside them.
pub fn empty_claim_page(body: &[u8]) -> Result<ClaimReply<EmptyAnswer>, String> {
    let what = "an answer to the empty page claim";
    let body =
        super::decode(body).map_err(|error| format!("{what} this app cannot read: {error}"))?;
    let unreadable = |error: serde_json::Error| format!("{what} this app cannot read: {error}");
    claim::decode(body, what, |raw: Value| {
        if raw.get("unchanged") == Some(&Value::Bool(true)) {
            return claimed(serde_json::from_value(raw).map_err(unreadable)?)
                .map(EmptyAnswer::Unchanged);
        }
        let raw: RawEmptyClaimPage = serde_json::from_value(raw).map_err(unreadable)?;
        match (raw.claim, raw.resync) {
            (Some(Outcome::CursorExpired), Some(rows)) => {
                Ok(EmptyAnswer::Page(decoded_page(rows, raw.facts)))
            }
            _ => Err("the answer to the empty page claim gave no page to hold".into()),
        }
    })
}

fn decoded_page(rows: RawResync, raw: RawPageFacts) -> Page {
    let (messages, unreadable) = messages(rows.messages);
    let live_ids = identity::reply_live_ids(raw.live_ids, &messages);
    Page {
        messages,
        unreadable,
        before: Before::of(rows.next_before_ordinal, rows.next_before_cursor),
        empty_reason: raw.empty_reason,
        version: raw.version,
        held_copy: raw.held_copy,
        activity_token: raw.activity_token,
        activity: raw.activity,
        model: with_tier(raw.model, raw.service_tier),
        last_run: raw.last_run,
        sender: raw.sender,
        accepts: accepts(raw.accepts_attachments, raw.accepted_mime_types),
        history_intake: raw.history_intake.is_some(),
        host_unknown: raw.host.is_some(),
        queued: queued_sends(raw.queued_sends).unwrap_or_default(),
        running: raw.running.as_ref().and_then(Running::of),
        live_ids,
        turn_ends: ReportedEnds::decode(raw.turn_ends),
        turn_said: ReportedSaid::decode(raw.turn_said),
        fallback: fallback::round(raw.fallback.as_ref()),
    }
}

/// A claim verdict from a `transcript_watch` notice body.
pub fn notice(body: &[u8]) -> Result<Claimed, String> {
    claim_notice(body)?.verdict()
}

pub fn claim_notice(body: &[u8]) -> Result<ClaimReply<Claimed>, String> {
    let mut body: Value = serde_json::from_slice(body)
        .map_err(|error| format!("a notice this app cannot read: {error}"))?;
    // A watch sends bare notices, but its first answer can be wrapped like a page reply.
    if let Some(result) = body.get_mut("result") {
        body = result.take();
    }
    claim::decode(body, "a notice", claimed)
}

/// A claim verdict from a `transcript_page` reply.
pub fn claim_reply(body: &[u8]) -> Result<Claimed, String> {
    claim_answer(body)?.verdict()
}

pub fn claim_answer(body: &[u8]) -> Result<ClaimReply<Claimed>, String> {
    let body = super::decode(body)
        .map_err(|error| format!("an answer to a claim this app cannot read: {error}"))?;
    // Every answer to a claim carries the session's facts read for it, so
    // one without a round says none is in force.
    claim::decode(body, "an answer to a claim", |raw| {
        let mut claimed = claimed(raw)?;
        claimed.fallback.get_or_insert(None);
        Ok(claimed)
    })
}

fn claimed(raw: RawClaimed) -> Result<Claimed, String> {
    let outcome = if raw.unchanged {
        Outcome::Unchanged
    } else {
        raw.claim
            .ok_or("an answer that gives no verdict on the claim")?
    };
    if outcome == Outcome::Matched && raw.vouched_from_message_id.is_none() {
        return Err("a matched notice that vouches for no held message".into());
    }
    let (new_turns, mut unreadable) = messages(raw.new_turns.unwrap_or_default());
    let resync_before = raw.resync.as_ref().and_then(|resync| {
        Before::of(
            resync.next_before_ordinal,
            resync.next_before_cursor.clone(),
        )
    });
    let resync = raw.resync.map(|resync| {
        let (held, skipped) = messages(resync.messages);
        unreadable.extend(skipped);
        held
    });
    let facts = raw.activity.is_some() || raw.last_run.is_some() || raw.sender.is_some();
    let history_intake = raw.history_intake.is_some();
    let host_unknown = raw
        .host
        .is_some()
        .then_some(true)
        .or_else(|| facts.then_some(false));
    let queued = match raw.queued_sends {
        Some(rows) => queued_sends(Some(rows)),
        None => facts.then(Vec::new),
    };
    // An `unchanged` answer is the session's facts alone, so it always says
    // whether a call runs.
    let running = running::said(raw.running.as_ref(), facts || raw.unchanged);
    let live_ids = identity::reply_live_ids(
        raw.live_ids,
        new_turns.iter().chain(resync.iter().flatten()),
    );
    // The round comes with the session's facts too, beside the model, so a
    // notice carrying either says whether one is in force.
    let fallback = (facts || raw.model.is_some() || raw.fallback.is_some())
        .then(|| fallback::round(raw.fallback.as_ref()));
    Ok(Claimed {
        outcome,
        vouched_from_message_id: raw.vouched_from_message_id,
        new_turns,
        resync,
        resync_before,
        unreadable,
        version: raw.version,
        held_copy: raw.held_copy,
        activity_token: raw.activity_token,
        activity: raw.activity,
        model: with_tier(raw.model, raw.service_tier),
        last_run: raw.last_run,
        sender: raw.sender,
        history_intake,
        host_unknown,
        queued,
        running,
        answers: raw.answers,
        live_ids,
        turn_ends: ReportedEnds::decode(raw.turn_ends),
        turn_said: ReportedSaid::decode(raw.turn_said),
        fallback,
    })
}

/* ----------------------------------------------- following transcripts */

#[cfg(test)]
mod refusal_tests;

/// A session by its harness and id.
pub type Key = (String, String);

/// A final chat read refusal, either private or archived. The module's words
/// are for the log, not the chat pane.
#[derive(Debug)]
pub struct NotReadable {
    /// The daemon operation that was refused, by its name on the wire.
    pub op: &'static str,
    pub message: String,
    /// The archive the Fonso rests in, when that is why.
    pub archive: Option<String>,
}

impl NotReadable {
    pub const CODE: &'static str = "chat_not_readable";
    pub const WORDS: &'static str = "This chat can't be shown in the app.";

    pub fn from_code(op: &'static str, code: &str, message: &str) -> Option<Self> {
        (code == Self::CODE).then(|| Self {
            op,
            message: message.to_owned(),
            archive: None,
        })
    }
}

pub fn archived_chat_id(refusal: &subc_protocol::ErrorBody) -> Option<&str> {
    if !matches!(
        refusal.code.as_str(),
        "session_held_elsewhere" | "session_moved"
    ) {
        return None;
    }
    refusal
        .detail
        .as_ref()?
        .get("archive")?
        .as_str()
        .filter(|id| !id.is_empty())
}

pub fn archived_words(name: &str) -> String {
    format!("{name} is archived.")
}

/// Why a chat read was refused for a moment after a restart: the chat's
/// runner, or the vault behind it, had not yet loaded what opens its chats.
/// Occipital passes the runner's reason as the refusal's `detail.cause`. The
/// app keeps asking as it does for any passing refusal; this only lets it say
/// what it is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlocking {
    KeyUnavailable,
    CredentialsUnavailable,
}

impl Unlocking {
    pub fn from_refusal(refusal: &subc_protocol::ErrorBody) -> Option<Self> {
        if refusal.code != "provider_unavailable" {
            return None;
        }
        // Older readers omit detail. Other causes (including shapes this
        // app doesn't know) leave the ordinary refusal in place.
        match refusal.detail.as_ref()?.get("cause")?.as_str()? {
            "key_unavailable" => Some(Self::KeyUnavailable),
            "credentials_unavailable" => Some(Self::CredentialsUnavailable),
            _ => None,
        }
    }

    /// One sentence for both causes, the same as the phone app's: a person
    /// can do nothing different about either.
    pub fn words(self) -> &'static str {
        "This chat is still unlocking after a restart. It tries again by itself."
    }
}

/// Why a chat read failed. `NotReadable` is the one refusal that is final:
/// the chat's owner lets no app read it, so the app stops reading that chat.
/// Everything else is `Failed`, which the caller words and may ask again;
/// `F` is what that caller keeps of it, its text or a typed cause.
#[derive(Debug)]
pub enum ReadError<F = String> {
    NotReadable(NotReadable),
    Failed(F),
}

impl From<&str> for ReadError {
    fn from(words: &str) -> Self {
        Self::Failed(words.to_owned())
    }
}

/// Where a session's facts stood when a read of them went out by itself
/// ([`Transcripts::facts_mark`]), so its answer lands on that session alone
/// and can't replace newer facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactsMark {
    key: Key,
    generation: u64,
    heard: u64,
}

/// One session's transcript, as far as it has arrived.
#[derive(Default)]
pub struct Transcript {
    /// Immutable wake records by message id, known before each user row is
    /// visible. A present `None` is a confirmed or run-only plain row.
    pub wakes: HashMap<String, Option<super::wake::WakeRecord>>,
    /// Notice records from the same lookup. An absent entry was not read;
    /// a present `None` was read and has no usable record.
    pub notice_records: HashMap<String, Option<super::notices::NoticeRecord>>,
    wake_transient: HashSet<String>,
    wake_pending: std::collections::VecDeque<(Update, Option<i64>)>,
    wake_reading: Option<Vec<String>>,
    /// Oldest first. Written only in [`places`], which keeps where each one
    /// stands and what changed; a list written from elsewhere, as a test
    /// does, counts as another chat's.
    pub messages: Vec<Message>,
    places: places::Places,
    /// What changed since the chat's reader last asked
    /// ([`Self::take_changes`]).
    noted: noting::Noted,
    /// Messages held that had no wake record when they came, by id. The next
    /// update settles that they have none.
    unsettled: Vec<String>,
    turn_ends: TurnEnds,
    pub state: State,
    /// Where the page before the oldest held message starts, for reading
    /// further back; absent when nothing older exists.
    pub older: Option<Before>,
    /// An older page is being read.
    pub reading_older: bool,
    /// Why the last older page could not be read, until a page arrives.
    pub older_error: Option<String>,
    history_cut: u64,
    full_page_seen: bool,
    simple_cut: u64,
    simple_before_full: Option<Page>,
    /// The Chat tab's history from before the oldest message held, read from
    /// Occipital's Simple view ([`SimpleHistory`]).
    pub simple: SimpleHistory,
    /// The reply being written, while the display stream shows one.
    pub live: Option<Live>,
    /// Replies the display stream moved on from, to another message, before
    /// this transcript held them, oldest first, and stored replies whose
    /// calls the stream brings up to date. Each stays shown, finished,
    /// until the transcript holds it, so its words never vanish in between.
    pub finished: Vec<Live>,
    /// Frames of content that arrived before their block was announced,
    /// oldest first; each applies once its block is.
    pending: Vec<Frame>,
    /// An update was lost since the last baseline. Content waits for a
    /// block only in a message begun since then, so no fragment of a reply
    /// the loss cut short waits to be played into a later announcement.
    missing_start: bool,
    /// The display stream is open and has said what it holds.
    streaming: bool,
    /// While set, the plain feed shows no unsaved content: a view opened by
    /// an oversized baseline leaves unknown which reply was being written,
    /// until a reply is marked complete or a baseline arrives ([`plain`]).
    plain_awaits_end: bool,
    /// When the display stream was last closed because nothing showed the
    /// chat. Until the stream opens again, the replies held are what it
    /// showed then ([`LIVE_KEPT`]).
    left_at: Option<Instant>,
    /// Which stored message each reply streamed under a live id is, as far
    /// as this follow has learned ([`identity`]).
    aliases: identity::Aliases,
    /// The replies whose stored copy placed its parts unevenly, logged once.
    misplaced: HashSet<String>,
    /// How many replies the display stream has begun ([`Live::epoch`]).
    epochs: u64,
    /// Whether its recorded runner is one whose chat this app can read.
    pub readable: Readable,
    /// The session's last run, from its newest page and later watch
    /// notices.
    pub last_run: Option<LastRun>,
    retry_received_at: Option<i64>,
    /// What the session's reader lets this app do in it (stop its run, add
    /// to its turn), from its pages, watch notices and claims' answers.
    pub sender: Sender,
    /// Whether the session is in a turn, when its reader says.
    pub activity: Option<Activity>,
    /// When this app last saw the chat idle. A busy timestamp older than
    /// this observation belongs to an earlier turn, even on a page without
    /// turn ends. This is not a start time and is never saved to history.
    pub idle_observed_at: Option<i64>,
    /// The model the next message would use, when the reader says: Occipital
    /// does, on its pages and watch notices; Prefrontal does not.
    pub model: Option<NextModel>,
    /// The fallback round in force, as the session's facts last said: from
    /// the newest page, and from the answers to claims, watch notices, facts
    /// reads and details reads that carry those facts ([`fallback`]). None
    /// until they say, and again once this follow stops.
    pub fallback: Option<FallbackRound>,
    /// How many times the session's facts have arrived since the transcript
    /// was made, so a facts read that went out before newer facts arrived
    /// can tell it is stale ([`FactsMark`]).
    facts_heard: u64,
    /// The types of file a message may carry, from the newest page that
    /// said; unknown until one does.
    pub accepts: Option<Vec<String>>,
    /// The notices that rode the session's tool calls, by call key, in
    /// delivery order ([`super::notices`]).
    pub notices: HashMap<String, Vec<super::notices::Notice>>,
    /// The calls whose notices are to be read, in the order they came due:
    /// every call held, in the transcript's order, once the notices watch
    /// listens, then each call it names.
    notices_due: Vec<String>,
    /// The calls whose notices were read since the watch began listening,
    /// which are read again only when the watch names them.
    notices_read: HashSet<String>,
    /// The calls of messages that arrived in the update being applied,
    /// while the notices watch listens.
    calls_came: Vec<String>,
    /// The calls a read of notices was begun for and has not answered: it is
    /// out, or it failed.
    notices_begun: HashSet<String>,
    /// The notices watch listens, so a read now misses nothing.
    notices_listening: bool,
    /// A read of notices is out.
    reading_notices: Option<HashSet<String>>,
    /// The follow the read out now went out under, when it was asked for
    /// with [`Transcripts::begin_follow_notices`].
    notices_generation: Option<u64>,
    /// Changes whenever anything a transcript pane draws from it changes,
    /// and is never the same for two transcripts, so a pane told that some
    /// transcript changed can tell whether its own did ([`Self::revision`]).
    revision: u64,
    /// The value `revision` had at the last change of anything but a reply
    /// still coming in on the display stream ([`Self::content_revision`]).
    content_revision: u64,
    /// Identifies this follow, so late updates from an earlier follow of the
    /// same session are ignored.
    pub generation: u64,
    /// What reads the chat, until it is stopped.
    follow: Option<Box<dyn FollowTask>>,
    /// How many panes or dialogs hold the transcript ([`acquire`]). At none
    /// it is kept ([`release`]), and its task may go on reading for a while.
    users: usize,
    /// The claim to read again from: the oldest and newest message ids the
    /// reader last vouched the app holds, and its history version, from the
    /// newest page or a claim's answer. Not the messages themselves.
    held: Option<Held>,
    /// Its messages or claim changed since it was last saved to disk
    /// ([`cache`]).
    unsaved: bool,
    /// The runner is still taking in the chat's history after the chat moved
    /// onto it, so the newest page holds the newest message taken in so far,
    /// which is old, not the chat's latest. Such a page isn't saved to disk
    /// as the chat, and once the intake ends the newest page is read whole.
    pub intake: bool,
    /// The runner, which keeps the chat's run alive across its own restarts,
    /// can't tell whether the program running the chat is still alive. The
    /// run stays active but nothing new arrives until the program is found;
    /// Stop ends the run.
    pub host_unknown: bool,
    /// This app's sends the runner holds or turned away, as the reader last
    /// listed them ([`QueuedSend`]). The outbox finds here a message refused
    /// when its turn came, which never reaches the chat.
    pub queued: Vec<QueuedSend>,
    /// The newest call still running, as the follow's newest page and its
    /// later answers last said ([`running`]). None while no call is known to
    /// run, and once the follow stops: nothing keeps it up to date then.
    pub running: Option<Running>,
    /// The number [`Transcripts::releases`] had reached when the last holder
    /// let it go; none while something holds it. It orders the kept
    /// transcripts by when they were let go, and tells a release's timer
    /// whether the transcript was held again since.
    let_go: Option<u64>,
    /// Its task has the display stream and the notices watch open, and not
    /// only the watch of what is stored.
    whole: bool,
}

/// What reads one chat for the app and hands its updates to [`Transcripts`]:
/// the app's own task with its watches.
pub trait FollowTask: std::any::Any + Send + Sync {
    /// Ends the reading for good.
    fn stop(&self);
    /// Says whether anything shows the chat. Only then do its live words and
    /// its notices need a watch.
    fn show(&self, shown: bool);
}

/// Every transcript being followed, by session. Each transcript pane follows
/// one: an Alfonso's, in the session Prefrontal names as its home, or a step's
/// of a run; a session two panes follow is read once.
#[derive(Default)]
pub struct Transcripts {
    accept_notice_records: bool,
    /// Shared across chats: if the wake-record lookup is unavailable or
    /// refused, probe it at most once every ten minutes, without holding the
    /// other chats for that probe.
    wake_retry_at: Option<Instant>,
    wake_error_logged: bool,
    by: HashMap<Key, Transcript>,
    /// Kept even when the chat is hidden, trimmed or moved to another binding.
    not_readable: HashMap<Key, Option<String>>,
    /// Hands each following its own generation.
    generations: u64,
    /// Counts each time a follower lets a transcript go, which orders the
    /// transcripts nothing shows by when they were let go.
    releases: u64,
    /// The chats a page kept behind a quick session goes back to
    /// ([`Transcripts::reserve`]).
    reserved: HashSet<Key>,
}

#[cfg(any(test, feature = "test-support"))]
impl Transcripts {
    /// Applies `update` to `key`'s transcript, holding a new one when none
    /// is held, as its follow would.
    pub fn apply_test(&mut self, key: &Key, update: Update) {
        if !self.is_not_readable(key) {
            let generation = self
                .by
                .entry(key.clone())
                .or_insert_with(|| Transcript {
                    users: 1,
                    ..Transcript::default()
                })
                .generation;
            self.apply_update(key, generation, update);
        }
    }

    /// Holds `transcript` for `key`, as one follow that read it would.
    pub fn hold_for_test(&mut self, key: Key, mut transcript: Transcript) {
        transcript.content_changed();
        self.by.insert(
            key,
            Transcript {
                users: 1,
                ..transcript
            },
        );
    }
}

impl Transcripts {
    pub fn with_notice_records(accept_notice_records: bool) -> Self {
        Self {
            accept_notice_records,
            ..Self::default()
        }
    }

    pub fn accepts_notice_records(&self) -> bool {
        self.accept_notice_records
    }

    /// Whether a pane or dialog holds `key`'s transcript now, rather than it
    /// being kept after the last let it go. A kept transcript's task may
    /// still be reading.
    pub fn followed(&self, key: &Key) -> bool {
        self.by.get(key).is_some_and(|held| held.users > 0)
    }

    /// Chats still shown by at least one holder, for shared binding-watch demand.
    pub fn wanted_sessions(&self) -> Vec<Key> {
        self.by
            .iter()
            .filter(|(_, held)| held.users > 0)
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The chats nothing shows whose display stream and notices stay watched
    /// ([`WHOLE_KEPT`]).
    pub fn kept_whole(&self) -> Vec<Key> {
        self.by
            .iter()
            .filter(|(_, held)| held.users == 0 && held.whole && held.follow.is_some())
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Watch slots reserved by follows. Before showing a chat, reserve its
    /// shown cost too, so lower-priority records watches close before its
    /// display and notices streams open. Kept followers already count once.
    pub fn held_watches(&self, showing: Option<&Key>) -> usize {
        self.by
            .iter()
            .map(|(key, held)| {
                if showing == Some(key) {
                    WATCHES_SHOWN
                } else {
                    held.watches()
                }
            })
            .sum::<usize>()
            + usize::from(
                showing.is_some_and(|key| !self.by.contains_key(key) && !self.is_not_readable(key)),
            ) * WATCHES_SHOWN
    }

    /// The transcript of `key`, while something follows it or it is kept.
    pub fn of(&self, key: &Key) -> Option<&Transcript> {
        self.by.get(key)
    }

    /// Every transcript held for the session with id `session`, whatever
    /// its key's harness (the program the session runs in). An agent that
    /// moved to another runner keeps its session id, so the chat read before
    /// the move and the one read after it can both be held, one under each
    /// harness.
    pub fn of_session<'a>(&'a self, session: &'a str) -> impl Iterator<Item = &'a Transcript> + 'a {
        self.by
            .iter()
            .filter(move |((_, id), _)| id == session)
            .map(|(_, transcript)| transcript)
    }
}

/// One generation-bound lookup; a late reply cannot release another follow's rows.
pub struct WakeRequest {
    pub generation: u64,
    pub message_ids: Vec<String>,
}

impl Transcripts {
    fn wake_allowed(&self, now: Instant) -> bool {
        self.wake_retry_at.is_none_or(|at| now >= at)
    }

    /// Starts one batch for a chat. Confirmed absences and run-only failures
    /// both count as answers, so neither can change a row already drawn.
    pub fn begin_wakes(&mut self, key: &Key, now: Instant) -> Option<WakeRequest> {
        if !self.wake_allowed(now) {
            return None;
        }
        let held = self.by.get_mut(key)?;
        if held.wake_reading.is_some() || held.readable != Readable::Ready {
            return None;
        }
        let mut ids = Vec::new();
        for (update, _) in &held.wake_pending {
            for message in update.rows() {
                if message.needs_wake_read(self.accept_notice_records)
                    && !held.wakes.contains_key(&message.message_id)
                    && !ids.contains(&message.message_id)
                {
                    ids.push(message.message_id.clone());
                    if ids.len() == super::wake::BATCH {
                        break;
                    }
                }
            }
            if ids.len() == super::wake::BATCH {
                break;
            }
        }
        if ids.is_empty() {
            return None;
        }
        held.wake_reading = Some(ids.clone());
        if self.wake_retry_at.is_some() {
            self.wake_retry_at = Some(now + super::wake::RETRY_AFTER);
        }
        Some(WakeRequest {
            generation: held.generation,
            message_ids: ids,
        })
    }

    /// Lands a lookup before publishing its rows. An unavailable operation
    /// releases every chat, not just the chat that discovered the refusal.
    pub fn apply_wakes(
        &mut self,
        key: &Key,
        asked: &WakeRequest,
        result: Result<super::wake::Records, super::wake::ReadError>,
        now: Instant,
    ) -> Vec<Key> {
        let Some(held) = self.by.get_mut(key).filter(|held| {
            held.generation == asked.generation
                && held.wake_reading.as_ref() == Some(&asked.message_ids)
        }) else {
            return Vec::new();
        };
        held.wake_reading = None;
        let failed = result.is_err();
        let not_served = matches!(&result, Err(super::wake::ReadError::NotServed(_)));
        let mut records = match result {
            Ok(records) => records,
            Err(
                super::wake::ReadError::NotServed(reason) | super::wake::ReadError::Failed(reason),
            ) => {
                if !self.wake_error_logged {
                    log_line!("transcript: wake records unavailable; keeping plain rows: {reason}");
                    self.wake_error_logged = true;
                }
                super::wake::Records::default()
            }
        };
        let accept_notice_records = self.accept_notice_records;
        held.noting(|held| {
            if accept_notice_records && let Some(mut notices) = records.notices {
                let senders: HashMap<_, _> = held
                    .wake_pending
                    .iter()
                    .flat_map(|(update, _)| update.rows())
                    .filter_map(|row| {
                        let sender = if let Some(notice) = &row.marks.notice {
                            &notice.sender
                        } else if row.marks.hand_off {
                            &row.marks.sent_by.as_ref()?.module
                        } else {
                            return None;
                        };
                        Some((&row.message_id, sender))
                    })
                    .collect();
                for id in &asked.message_ids {
                    if let Some(sender) = senders.get(id) {
                        let record = notices.remove(id).filter(|record| {
                            super::notices::card_belongs_to_row(
                                super::notices::Location::Message(id),
                                sender,
                                records.messages.get(id),
                                record,
                            )
                        });
                        held.notice_records.entry(id.clone()).or_insert_with(|| {
                            held.noted.message(id);
                            record
                        });
                    }
                }
            }
            for id in &asked.message_ids {
                held.wakes.entry(id.clone()).or_insert_with(|| {
                    held.noted.message(id);
                    records.messages.remove(id)
                });
                if failed {
                    held.wake_transient.insert(id.clone());
                }
            }
        });
        let unavailable = not_served || (failed && self.wake_retry_at.is_some());
        if unavailable {
            self.wake_retry_at = Some(now + super::wake::RETRY_AFTER);
        } else if !failed {
            self.wake_retry_at = None;
        }
        if unavailable {
            let mut released = Vec::new();
            for (key, held) in &mut self.by {
                held.finish_wakes_plain(self.accept_notice_records);
                released.push(key.clone());
            }
            released
        } else {
            if failed {
                held.finish_wakes_plain(self.accept_notice_records);
            } else {
                held.drain_wakes(self.accept_notice_records);
            }
            vec![key.clone()]
        }
    }
}

impl Update {
    fn message_update(&self) -> &Self {
        match self {
            Self::ClaimHistory(history) => &history.update,
            update => update,
        }
    }

    fn rows(&self) -> &[Message] {
        match self.message_update() {
            Self::Page(page) | Self::Older(page) | Self::SimpleOlder(page) => &page.messages,
            Self::Turns(rows) | Self::Rewritten(rows) | Self::Replaced(rows, _) => rows,
            _ => &[],
        }
    }
}

impl Message {
    /// An exact read can insert parts before the selected call. Both the
    /// template and the dialog must use the same unambiguous returned part.
    pub fn keyed_tool(&self, key: &str) -> Option<&Part> {
        let mut matches = self.parts.iter().filter(
            |part| matches!(part, Part::Tool { call_key: Some(candidate), .. } if candidate == key),
        );
        let part = matches.next()?;
        matches.next().is_none().then_some(part)
    }

    fn needs_wake_read(&self, accept_notice_records: bool) -> bool {
        self.role == Role::User || (accept_notice_records && self.marks.notice.is_some())
    }
}

/// What the person said on a call, for a hand-off `message`, from the
/// notice records `records` holds by message id. A hand-off's message text
/// is framing for the agent, not the person's words, so the words come only
/// from the call module's record.
pub fn hand_off_words<'a>(
    records: &'a HashMap<String, Option<super::notices::NoticeRecord>>,
    message: &Message,
) -> Option<&'a str> {
    if !message.marks.hand_off {
        return None;
    }
    let record = records.get(&message.message_id)?.as_ref()?;
    let (_, view) = record.pin()?.strip_prefix("nv1:")?.split_once(':')?;
    let (name, version) = view.split_once(':')?;
    if name != "hand_off" || version.is_empty() || version.contains(':') {
        return None;
    }
    record
        .data
        .get("said")?
        .as_str()
        .filter(|said| !said.trim().is_empty())
}

impl Transcript {
    /// A hand-off's message text is framing for the agent, not the person's words.
    pub fn hand_off_words(&self, message: &Message) -> Option<&str> {
        hand_off_words(&self.notice_records, message)
    }

    pub fn hidden_notices(&self) -> HashSet<super::notices::Location<'_>> {
        super::notices::hidden(
            self.simple.messages.iter().chain(&self.messages),
            &self.notice_records,
            &self.notices,
        )
    }

    pub fn notice_pins(&self) -> std::collections::BTreeSet<String> {
        // Hand-offs read words directly from the record, not a notice card.
        self.messages
            .iter()
            .chain(&self.simple.messages)
            .chain(
                self.wake_pending
                    .iter()
                    .flat_map(|(update, _)| update.rows()),
            )
            .filter(|row| row.marks.notice.is_some())
            .filter_map(|row| self.notice_records.get(&row.message_id)?.as_ref())
            .chain(
                self.notices
                    .values()
                    .flatten()
                    .filter_map(|n| n.notice_record.as_ref()),
            )
            .filter_map(|record| record.pin().map(str::to_owned))
            .collect()
    }

    fn unknown_wakes(&self, update: &Update, accept_notice_records: bool) -> bool {
        update.rows().iter().any(|row| {
            row.needs_wake_read(accept_notice_records) && !self.wakes.contains_key(&row.message_id)
        })
    }

    fn stage_wakes(
        &mut self,
        update: Update,
        lookup: bool,
        accept_notice_records: bool,
        received: Option<i64>,
    ) {
        self.noting(|chat| chat.stage_update(update, lookup, accept_notice_records, received));
    }

    fn stage_update(
        &mut self,
        update: Update,
        lookup: bool,
        accept_notice_records: bool,
        received: Option<i64>,
    ) {
        let lookup = lookup || self.wake_reading.is_some();
        // Rows already shown (including a restored snapshot) are immutable,
        // even when a watch repeats them with changed prose or parts.
        // A row with no record and one not asked about read the same, so this
        // changes nothing for a reader and names nothing.
        for id in std::mem::take(&mut self.unsettled) {
            let shown = self.copy_of(&id).first();
            if shown.is_some_and(|row| row.needs_wake_read(accept_notice_records))
                && !self.wakes.contains_key(&id)
            {
                self.wakes.insert(id, None);
            }
        }
        #[cfg(test)]
        for row in &self.messages {
            assert!(
                !row.needs_wake_read(accept_notice_records)
                    || self.wakes.contains_key(&row.message_id),
                "{} is shown, and whether a record belongs to it is still open",
                row.message_id
            );
        }
        if let Update::Readable(readable) = update {
            if self.readable != readable {
                // A runner change restarts the read. Rows that were never
                // shown need not be published in between.
                self.wake_pending.clear();
                self.wake_reading = None;
                if self.readable == Readable::Ready || readable != Readable::Ready {
                    self.abandon_simple_read();
                }
            }
            self.apply(Update::Readable(readable));
            return;
        }
        let simple = match update.message_update() {
            Update::Page(_) if !self.has_full_page() => {
                self.full_page_seen = true;
                self.simple_before_full.take()
            }
            Update::Page(_) | Update::Replaced(..) => {
                self.full_page_seen = true;
                self.abandon_paging();
                for row in &self.simple.messages {
                    self.noted.message(&row.message_id);
                }
                self.noted.rows_changed = true;
                self.simple = SimpleHistory::default();
                None
            }
            Update::Rewritten(_) => {
                self.full_page_seen = true;
                // A rewrite of the full page can leave the older rows valid,
                // but an answer still on its way belongs to the old history.
                self.abandon_paging();
                None
            }
            _ => None,
        };
        self.stage_rows(update, lookup, accept_notice_records, received);
        if let Some(page) = simple {
            self.stage_rows(
                Update::SimpleOlder(page),
                lookup,
                accept_notice_records,
                None,
            );
        }
    }

    fn stage_rows(
        &mut self,
        update: Update,
        lookup: bool,
        accept_notice_records: bool,
        received: Option<i64>,
    ) {
        if self.readable == Readable::Ready {
            if !lookup {
                self.wake_pending.push_back((update, received));
                self.finish_wakes_plain(accept_notice_records);
                return;
            }
            if !self.wake_pending.is_empty() || self.unknown_wakes(&update, accept_notice_records) {
                self.wake_pending.push_back((update, received));
                return;
            }
        }
        self.apply_at(update, received);
    }

    fn has_full_page(&self) -> bool {
        self.full_page_seen
            || matches!(self.state, State::Live | State::Empty(_))
            || !self.messages.is_empty()
    }

    fn abandon_simple_read(&mut self) {
        self.simple_cut += 1;
        self.simple.reading = false;
        self.simple.error = None;
        self.simple.seeded &= self.simple.reads > 0;
        self.simple_before_full = None;
        self.wake_pending
            .retain(|(update, _)| !matches!(update, Update::SimpleOlder(_)));
    }

    fn finish_wakes_plain(&mut self, accept_notice_records: bool) {
        self.wake_reading = None;
        self.noting(|chat| {
            for (update, _) in &chat.wake_pending {
                for row in update.rows() {
                    if row.needs_wake_read(accept_notice_records)
                        && !chat.wakes.contains_key(&row.message_id)
                    {
                        chat.noted.message(&row.message_id);
                        chat.wakes.insert(row.message_id.clone(), None);
                        chat.wake_transient.insert(row.message_id.clone());
                    }
                }
            }
        });
        self.drain_wakes(accept_notice_records);
    }

    fn drain_wakes(&mut self, accept_notice_records: bool) {
        while let Some((update, _)) = self.wake_pending.front() {
            if self.unknown_wakes(update, accept_notice_records) {
                break;
            }
            let (update, received) = self.wake_pending.pop_front().unwrap();
            self.apply_at(update, received);
        }
    }
}

/// Where reading the transcript stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Nothing is being followed.
    #[default]
    Idle,
    Loading,
    /// The newest page arrived, and what follows it arrives as it is written.
    Live,
    /// The reader has no messages for the session, and why when it says.
    Empty(Option<String>),
    /// The last read failed, and why; the messages that arrived stay.
    Failed(String),
    /// The reader is retrying while the chat's credentials become available.
    Unlocking(Unlocking),
}

/// What the reader sent, for [`Transcripts::apply_update`] to apply.
pub enum Update {
    Page(Page),
    /// New messages after those held, or a held one that grew.
    Turns(Vec<Message>),
    /// Held history was rewritten from the first of these messages on:
    /// older held messages stay, the rest are replaced.
    Rewritten(Vec<Message>),
    /// Everything held is replaced by these messages, and where the page
    /// before them ends.
    Replaced(Vec<Message>, Option<Before>),
    /// A claim's change to the full history and the turn ends that go with it.
    ClaimHistory(Box<ClaimHistory>),
    /// An older page, to go before the messages held.
    Older(Page),
    /// A page of the Simple view from before the messages held, for the
    /// Chat tab ([`SimpleHistory`]).
    SimpleOlder(Page),
    /// The live ids of the messages an answer to a claim carries
    /// ([`Claimed::live_ids`]), sent just before those messages so the
    /// replies shown live under them take their stored ids at once.
    LiveIds(Vec<LiveId>),
    /// A notice from the display stream.
    Display(Display),
    /// Whether the session has a recorded runner this app can read.
    Readable(Readable),
    /// The session's last run, from a watch notice.
    Run(LastRun),
    /// What the reader lets this app do in the session, from a watch notice
    /// or a claim's answer.
    Sender(Sender),
    /// Whether the session is in a turn, from a watch notice or a claim's
    /// answer.
    Activity(Activity),
    /// The model the next message would use, from a watch notice.
    Model(NextModel),
    /// The fallback round in force, from the session's facts that a claim's
    /// answer, a watch notice or a read of the facts carried; `None` when
    /// they say no round is ([`Transcript::fallback`]).
    Fallback(Option<FallbackRound>),
    /// The claim to read again from, after a page or a claim's answer
    /// ([`Transcript::held`]); `None` when the page had no messages or no
    /// history version.
    Held(Option<Held>),
    /// The notices watch opened and listens: every call held is read again.
    NoticesListening,
    /// The notices watch says a new notice rode these calls.
    NoticesNamed(Vec<String>),
    /// The held history is incomplete. Only a new page can clear this:
    /// a watch can report completion before the replacement page arrives.
    Intake,
    /// Whether the runner has lost touch with the chat's program
    /// ([`Transcript::host_unknown`]), from a claim's answer.
    HostUnknown(bool),
    /// The sends the runner holds or turned away ([`Transcript::queued`]),
    /// from a claim's answer or a notice that carries only the list.
    Queued(Vec<QueuedSend>),
    /// The newest call still running, or that none is known to run
    /// ([`Transcript::running`]), from an answer to a read that asked.
    Running(Option<Running>),
    /// The display stream and notices watch closed because nothing shows
    /// the chat.
    Unwatched,
    NotReadable(NotReadable),
    Failed(String),
    /// The diagnostic is only for the log when the cause changes.
    Unlocking {
        cause: Unlocking,
        diagnostic: String,
    },
}

/// Whether Occipital serves a chat, from its harness or recorded runner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Readable {
    /// No runner has been recorded yet; wait for its binding.
    #[default]
    Unrecorded,
    /// Its runner is not one whose chats Occipital serves.
    Unsupported,
    /// The reader refused the chat for every app.
    NotReadable,
    /// Occipital serves this chat.
    Ready,
}

impl Readable {
    /// The empty transcript pane's sentence while its chat cannot be read:
    /// shown for Alfonso chats, steps, runs and delegated work.
    pub fn waiting(self) -> Option<&'static str> {
        match self {
            Self::Unrecorded => Some("Finding which runner holds this chat…"),
            Self::Unsupported => Some("This chat runs on a server this app can't read."),
            Self::NotReadable => Some(NotReadable::WORDS),
            Self::Ready => None,
        }
    }
}

/// The runners, as Entorhinal names them, whose sessions Occipital serves.
/// Occipital reads from and sends to each of them on the app's behalf, Pi
/// heads on `thalamus-pi` included, so the app keeps one reader.
const OCCIPITAL_RUNNERS: &[(&str, &str)] = &[
    ("thalamus-harness", "thalamus-harness"),
    ("thalamus-pi", "thalamus-harness"),
    ("broca", "broca"),
];

/// The diagnostic module for a runner Entorhinal names. Several runner
/// names can belong to the same module.
pub fn runner_module(runner: &str) -> Option<&'static str> {
    OCCIPITAL_RUNNERS
        .iter()
        .find_map(|&(name, module)| (name == runner).then_some(module))
}

/// Whether `runner`, as Entorhinal names a session's runner, is one whose
/// sessions Occipital serves.
pub fn hosted_by_runner(runner: &str) -> bool {
    runner_module(runner).is_some()
}

/// Broca hosts worker sessions that Entorhinal does not record as Alfonso
/// sessions. Occipital reads them by harness and session without a binding.
pub fn readable_for(harness: &str, runner: Option<&str>) -> Readable {
    if harness == "broca" {
        return Readable::Ready;
    }
    match runner {
        Some(runner) if hosted_by_runner(runner) => Readable::Ready,
        Some(_) => Readable::Unsupported,
        None => Readable::Unrecorded,
    }
}

/// How long a kept transcript's task goes on reading at most, after the last
/// holder let it go, so going back to its Alfonso shows it up to date without
/// reading it again. [`FOLLOWING_KEPT`] can stop it sooner.
pub const KEEP_FOLLOWING: Duration = Duration::from_secs(30 * 60);

/// How many of the chats let go last keep every watch a chat on screen has,
/// so that leaving one and coming back changes nothing in it. A person goes
/// to and fro between a few chats. Without its display stream a chat misses
/// a step that is finished and not stored yet: the stream that opens again
/// names only the reply being written, and that step comes back above it
/// once it is stored.
const WHOLE_KEPT: usize = 3;
/// How long the replies being written stay as they were after a chat is left.
/// Shown again within it, the chat has them at once, and the stream that
/// opens brings them up to date: its first notice can take a second or two,
/// and for some runners never repeats the words written before it, so
/// without them the text vanished on every visit until its step was stored.
/// After longer, their stored copies may be older than what the chat holds.
const LIVE_KEPT: Duration = Duration::from_secs(60);
/// How many kept transcripts may go on reading at once; past this, the one
/// let go longest ago stops reading and keeps its messages. [`WATCHES`] can
/// make it fewer.
const FOLLOWING_KEPT: usize = 8;
/// How many watches the app's followed transcripts may hold on Occipital. A
/// followed chat on screen holds three (transcript, display
/// stream, notices), and so do the [`WHOLE_KEPT`] let go last while there is
/// room; any other kept one holds only its transcript's.
/// Occipital answers at most 32 requests at once on a route, held watches
/// included, and a request past that waits. One such wait can stop every
/// request the app sends, to every module, for minutes, so the follows leave
/// room for reads and sends.
pub const WATCHES: usize = 24;
/// The watches one chat on screen holds.
pub const WATCHES_SHOWN: usize = 3;
/// How many transcripts are kept at all after the last holder let them go;
/// past this, the one let go longest ago is forgotten.
pub const KEPT: usize = 32;

impl Transcripts {
    /// Counts one more holder of `key`'s transcript, and starts holding it,
    /// loading while the app is `connected`, if none was kept. Returns the
    /// follow to start, with the claim it held to resume from, when no task
    /// reads it and the app is connected;
    /// `None` while its task still reads it or there is no link to read over.
    ///
    /// A kept transcript ([`Self::release`]) shows at once with the messages
    /// it holds. If its task is still reading, it goes on. If the task was
    /// stopped, a new one starts, and first reads with the claim the
    /// transcript held, so the reader sends only what changed since, or the
    /// history that replaces it.
    pub fn acquire(&mut self, key: &Key, connected: bool) -> Option<Option<Held>> {
        if self.is_not_readable(key) {
            return None;
        }
        if let Some(held) = self.by.get_mut(key) {
            held.users += 1;
            held.let_go = None;
            held.noting(|held| held.drop_old_live(Instant::now()));
            // Its task is still reading; it goes on, watching its display
            // stream and notices again.
            if let Some(follow) = &held.follow {
                follow.show(true);
                held.whole = true;
                self.trim();
                return None;
            }
            // A chat still taking in its history after a move holds only its
            // oldest messages, and a claim against them would match once the
            // rest is in, so it is read whole from its newest page instead.
            let resume = held.held.clone().filter(|_| !held.intake);
            return connected.then_some(resume);
        }
        self.by.insert(
            key.clone(),
            Transcript {
                state: if connected {
                    State::Loading
                } else {
                    State::Idle
                },
                users: 1,
                ..Transcript::default()
            },
        );
        self.trim();
        connected.then_some(None)
    }

    /// Records `follow` as what reads `key` from now on, and returns its
    /// generation: [`Self::apply_update`] drops updates that carry an earlier
    /// one.
    pub fn begin_follow(&mut self, key: &Key, follow: impl FollowTask) -> u64 {
        self.generations += 1;
        let generation = self.generations;
        if let Some(held) = self.by.get_mut(key) {
            // The new follow resumes from the message ids and history version
            // last published to the pane. Rows not yet shown will arrive again;
            // the old lookup's reply is now stale.
            held.wake_pending.clear();
            held.wake_reading = None;
            held.generation = generation;
            // Renames are learned again from what this follow reads.
            held.noting(|held| held.aliases.clear());
            held.whole = held.users > 0;
            follow.show(held.whole);
            held.follow = Some(Box::new(follow));
            // An older page an earlier task asked for may still arrive, but
            // it carries that task's generation and is dropped, so as far as
            // this task knows none is being read. The same goes for a page
            // of the Simple history; one that waited on what woke the agent
            // was let go with the rest above.
            held.reading_older = false;
            held.simple.reading = false;
            held.simple_before_full = None;
            if held.simple.reads == 0 {
                held.simple.seeded = false;
            }
        }
        generation
    }

    /// What reads `key`, for the app that handed it over.
    pub fn follow_of(&mut self, key: &Key) -> Option<&mut dyn FollowTask> {
        Some(self.by.get_mut(key)?.follow.as_mut()?.as_mut())
    }

    /// Applies `update` from the follow of `key` that has `generation`,
    /// unless a later follow replaced it.
    pub fn apply_update_at(&mut self, key: &Key, generation: u64, update: Update, received: i64) {
        self.apply_follow(key, generation, update, Some(received));
    }

    pub fn apply_update(&mut self, key: &Key, generation: u64, update: Update) {
        self.apply_follow(key, generation, update, None);
    }

    fn apply_follow(&mut self, key: &Key, generation: u64, update: Update, received: Option<i64>) {
        if let Update::NotReadable(refusal) = update {
            if self
                .by
                .get(key)
                .is_some_and(|held| held.generation == generation)
            {
                self.refuse_read(key, refusal);
            }
            return;
        }
        let lookup = self.wake_allowed(Instant::now());
        if let Some(held) = self
            .by
            .get_mut(key)
            .filter(|held| held.generation == generation)
        {
            // Facts that arrive now are newer than any facts read that went
            // out before them, even while they wait behind wake records.
            if matches!(update, Update::Page(_) | Update::Fallback(_)) {
                held.facts_heard += 1;
            }
            held.stage_wakes(update, lookup, self.accept_notice_records, received);
        }
    }

    /// Takes the session's facts from a newest page read for them alone
    /// ([`fetch_facts`]): its last run, activity and what this app may do
    /// there. Its messages are left to the follow, which reads them in
    /// order.
    pub fn apply_facts_at(&mut self, key: &Key, page: Page, received: i64) {
        self.apply_facts_received(key, page, Some(received));
    }

    pub fn apply_facts(&mut self, key: &Key, page: Page) {
        self.apply_facts_received(key, page, None);
    }

    fn apply_facts_received(&mut self, key: &Key, page: Page, received: Option<i64>) {
        let Some(held) = self.by.get_mut(key) else {
            return;
        };
        if let Some(run) = page.last_run {
            held.apply_at(Update::Run(run), received);
        }
        if let Some(activity) = page.activity {
            held.apply_at(Update::Activity(activity), received);
        }
        if let Some(sender) = page.sender {
            held.apply(Update::Sender(sender));
        }
        held.apply(Update::HostUnknown(page.host_unknown));
        held.apply(Update::Queued(page.queued));
    }

    /// Where `key`'s session facts stand as a read of them goes out by
    /// itself, beside the follow: its newest page read for its facts alone
    /// ([`fetch_facts`]) or its details ([`read_attachment_details`]).
    /// `None` while no transcript is held for it.
    pub fn facts_mark(&self, key: &Key) -> Option<FactsMark> {
        let held = self.by.get(key)?;
        Some(FactsMark {
            key: key.clone(),
            generation: held.generation,
            heard: held.facts_heard,
        })
    }

    /// Takes the fallback round a read that went out at `mark` found for its
    /// session, unless newer facts arrived since, from the follow or another
    /// such read, or a later follow replaced the one it went out under.
    /// Returns whether the round was taken.
    pub fn apply_fallback_read(&mut self, mark: &FactsMark, round: Option<FallbackRound>) -> bool {
        let lookup = self.wake_allowed(Instant::now());
        let Some(held) = self
            .by
            .get_mut(&mark.key)
            .filter(|held| held.generation == mark.generation && held.facts_heard == mark.heard)
        else {
            return false;
        };
        held.facts_heard += 1;
        // A round the transcript already shows changes nothing, unless older
        // facts still wait behind wake records and would land after it.
        if held.wake_pending.is_empty() && held.fallback == round {
            return true;
        }
        // Staged like the follow's own updates, so it lands after any facts
        // still waiting behind wake records, which are older than it.
        held.stage_wakes(
            Update::Fallback(round),
            lookup,
            self.accept_notice_records,
            None,
        );
        true
    }

    /// Whether `key`'s recorded runner is readable, while its transcript is held.
    pub fn readable_of(&self, key: &Key) -> Option<Readable> {
        if self.is_not_readable(key) {
            Some(Readable::NotReadable)
        } else {
            self.by.get(key).map(|held| held.readable)
        }
    }

    pub fn is_not_readable(&self, key: &Key) -> bool {
        self.not_readable.contains_key(key)
    }

    pub fn archive_of(&self, key: &Key) -> Option<&str> {
        self.not_readable.get(key)?.as_deref()
    }

    pub fn refusal_words(&self, key: &Key, name: &str) -> Option<String> {
        self.not_readable.get(key).map(|archive| match archive {
            Some(_) => archived_words(name),
            None => NotReadable::WORDS.into(),
        })
    }

    /// A confirmed new residence, not a timer or reconnect, lets this chat be
    /// opened again. The caller must match the archive it saw the chat enter.
    pub fn clear_archive(&mut self, key: &Key, archive: &str) -> bool {
        if self.archive_of(key) != Some(archive) {
            return false;
        }
        self.not_readable.remove(key);
        true
    }

    /// Releases the whole transcript, including any open watches and claims.
    /// If the app starts keeping a disk cache, the refusal must remove its
    /// copy as well: the owner has not allowed apps to read the chat.
    pub fn refuse_read(&mut self, key: &Key, refusal: NotReadable) {
        if !self.is_not_readable(key) {
            let code = if refusal.archive.is_some() {
                "session_held_elsewhere"
            } else {
                NotReadable::CODE
            };
            self.not_readable.insert(key.clone(), refusal.archive);
            self.forget(key);
            log_line!(
                "transcript: {}: {}: {}: {}",
                key.1,
                refusal.op,
                code,
                refusal.message
            );
        }
    }

    /// A new link may reach a reader whose answer has changed.
    pub fn new_connection(&mut self) -> HashSet<Key> {
        let mut read_again = HashSet::new();
        self.not_readable.retain(|key, archive| {
            if archive.is_some() {
                return true;
            }
            read_again.insert(key.clone());
            false
        });
        read_again
    }

    pub fn refused_keys(&self) -> impl Iterator<Item = &Key> {
        self.not_readable.keys()
    }

    /// Counts one holder of `key` less. When none is left, the transcript is
    /// kept with its messages, so going back to it shows it at once, and this
    /// returns when it was let go: its task should stop after
    /// [`KEEP_FOLLOWING`] ([`Self::stop_if_still_let_go`]). Past [`KEPT`]
    /// kept transcripts, the one let go longest ago is forgotten; past
    /// [`FOLLOWING_KEPT`] still reading, the one let go longest ago stops,
    /// and past [`WHOLE_KEPT`] it goes on without its display stream.
    /// A reserved transcript ([`Self::reserve`]) loses no message by it.
    pub fn release(&mut self, key: &Key) -> Option<u64> {
        self.releases += 1;
        let at = self.releases;
        let held = self.by.get_mut(key)?;
        held.users = held.users.saturating_sub(1);
        if held.users > 0 {
            return None;
        }
        if !self.reserved.contains(key) {
            held.cut_history();
        }
        held.let_go = Some(at);
        self.trim();
        Some(at)
    }

    /// Aborts the follows and drops the entire transcript, including its
    /// claim and read bookkeeping, before reading it from another computer.
    pub fn forget(&mut self, key: &Key) {
        self.reserved.remove(key);
        if let Some(mut transcript) = self.by.remove(key) {
            transcript.stop();
        }
    }

    /// Stops the task reading `key`'s transcript now, however many hold it,
    /// and keeps its messages: what it reads is gone, so nothing may read it
    /// again, but a pane showing it keeps the copy it has.
    pub(crate) fn stop_reading(&mut self, key: &Key) {
        if let Some(held) = self.by.get_mut(key) {
            held.stop();
            // Nothing will say what became of the reply being written.
            held.noting(|held| {
                held.live = None;
                held.finished.clear();
            });
        }
    }

    /// How many generations this store has handed its follows.
    pub(crate) fn generations(&self) -> u64 {
        self.generations
    }

    /// Hands this store's next follows generations past `count`, the count
    /// a collection of stores shares (`QuickTranscripts`), so no two
    /// follows in it share one, even of a chat forgotten and held again.
    pub(crate) fn count_generations_from(&mut self, count: u64) {
        self.generations = self.generations.max(count);
    }

    /// Tells `key`'s task that nothing shows the chat any more, so it goes on
    /// watching its transcript alone, unless something has shown it since it
    /// was let go at `at`.
    pub fn hide_if_still_let_go(&mut self, key: &Key, at: u64) {
        if let Some(held) = self.by.get_mut(key).filter(|held| held.let_go == Some(at)) {
            held.hide();
        }
    }

    /// Stops the task reading `key`'s transcript, let go at `at`, unless
    /// something has shown it since.
    pub fn stop_if_still_let_go(&mut self, key: &Key, at: u64) {
        if let Some(held) = self.by.get_mut(key).filter(|held| held.let_go == Some(at)) {
            held.stop();
        }
    }
}

impl Transcript {
    /// Stops the task reading the session, keeping the messages and the
    /// claim held, and for a while the replies being written
    /// ([`LIVE_KEPT`]).
    fn stop(&mut self) {
        if let Some(follow) = self.follow.take() {
            follow.stop();
        }
        self.unwatched();
        // A new follow is told the running call again by its first answer.
        self.running = None;
        // Nothing keeps the round up to date any more, and it may end
        // meanwhile; the next follow learns it again from the facts.
        self.fallback = None;
        self.changed();
    }

    /// How many watches its task holds.
    fn watches(&self) -> usize {
        match &self.follow {
            None => 0,
            Some(_) if self.whole || self.users > 0 => WATCHES_SHOWN,
            Some(_) => 1,
        }
    }

    /// Closes the display stream and the notices watch, and leaves the task
    /// reading what is stored.
    fn hide(&mut self) {
        if let Some(follow) = &self.follow {
            follow.show(false);
            self.whole = false;
        }
    }

    /// The display stream and the notices watch stopped. The replies the
    /// stream showed stay as they are for a while ([`LIVE_KEPT`]); when it
    /// opens again it sends whatever reply is being written then, and every
    /// call's notices are read again.
    fn unwatched(&mut self) {
        self.left_at.get_or_insert_with(Instant::now);
        self.streaming = false;
        self.notices_listening = false;
        // Whoever opens the chat again has read these words already, or
        // wants them at once: they aren't written out a second time.
        for live in self.live.iter_mut().chain(self.finished.iter_mut()) {
            for block in &mut live.blocks {
                block.before_watch = block.text.len();
            }
        }
    }

    /// Lets go of the replies shown when the chat was left, once that is
    /// longer ago than [`LIVE_KEPT`].
    fn drop_old_live(&mut self, now: Instant) {
        if self
            .left_at
            .is_some_and(|left| now.saturating_duration_since(left) > LIVE_KEPT)
        {
            self.live = None;
            self.finished.clear();
        }
    }

    /// Marks the transcript changed, for [`Self::revision`].
    fn changed(&mut self) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.revision = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Marks a change of what is stored or of the chat's state, which is a
    /// change for a pane too ([`Self::changed`]).
    fn content_changed(&mut self) {
        self.changed();
        self.content_revision = self.revision;
    }

    /// A number that changes whenever anything a pane draws from the
    /// transcript changes: its messages, the reply being written, its state
    /// or a read of older messages. Two transcripts never share one, so a
    /// transcript read anew after being let go doesn't pass for the old one.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The [`Self::revision`] at which the chat's stored content or state
    /// last changed: its messages and older reads, the records of what woke
    /// the Alfonso and of the notices that came with a call's result, and
    /// the session's and the run's state. Words arriving on the display
    /// stream move `revision` and leave this number alone, so whatever was
    /// worked out from the stored messages can be kept while a reply is
    /// being written. It is 0 until the first such change, and after that
    /// never the same for two transcripts.
    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }
}

impl Transcript {
    /// Whether the transcript holds no messages but has older history to read
    /// that nothing is reading, and no read of it has just failed. A session
    /// moved onto a runner keeps only its later messages there, so its newest
    /// page can be empty while it points further back to older history. With
    /// no list to scroll to the top of, the older page is read straight away.
    pub fn wants_older(&self) -> bool {
        self.messages.is_empty()
            && self.older.is_some()
            && !self.reading_older
            && self.older_error.is_none()
    }
}

/// A read of the page before the oldest message held, as
/// [`Transcripts::older_request`] built it.
#[derive(Clone)]
pub struct OlderRequest {
    pub before: Before,
    generation: u64,
    history_cut: u64,
}

/// The Chat tab's history from before the oldest message a chat holds: the
/// person's messages, the agent's `say` messages and asks, and the person's
/// answers, read from Occipital's Simple view (`view: "simple"`). In a busy
/// chat a page of 100 messages can hold none of these, so the Chat tab reads
/// the Simple view from its newest end and pages back without reading every
/// step. The full transcript and display stream still follow the live chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SimpleHistory {
    /// Oldest first, all older than the oldest message held.
    pub messages: Vec<Message>,
    /// Where the next read goes on from: the message the last one stopped
    /// at, which can be older than its oldest row.
    next: Option<Before>,
    /// The last read reached the chat's start.
    pub at_start: bool,
    pub reading: bool,
    /// Why the last read failed, until one goes through.
    pub error: Option<String>,
    /// How many reads went through, which grows even when a read finds
    /// nothing to show: the pane counts reads that add nothing.
    pub reads: usize,
    /// A read from the newest end succeeded, even if it found no visible row.
    pub seeded: bool,
}

/// A read of a chat's Simple history ([`SimpleHistory`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimpleRequest {
    pub before: Option<Before>,
    pub generation: u64,
    /// How often each of the two histories had been cut when this was asked:
    /// a page asked before a cut may hold rows the cut let go.
    pub history_cut: u64,
    pub simple_cut: u64,
}

impl SimpleRequest {
    pub fn is_newest(&self) -> bool {
        self.before.is_none()
    }
}

impl Transcripts {
    /// What a read of the page before the oldest message held in `key`'s
    /// transcript asks for; `None` while one is being read or nothing older
    /// exists. Changes nothing.
    pub fn older_request(&self, key: &Key) -> Option<OlderRequest> {
        let transcript = self.of(key)?;
        if transcript.readable != Readable::Ready || transcript.replacing_history() {
            return None;
        }
        let before = transcript
            .older
            .clone()
            .filter(|_| !transcript.reading_older)?;
        Some(OlderRequest {
            before,
            generation: transcript.generation,
            history_cut: transcript.history_cut,
        })
    }

    /// A chat known to speak with the message tool can start its Simple
    /// history without waiting for the full page. Only the first Simple
    /// read starts here; if it fails, paging can still use the full page.
    pub fn simple_newest_request(&self, key: &Key) -> Option<SimpleRequest> {
        let held = self.of(key)?;
        let can_read = held.readable == Readable::Ready
            || (held.readable == Readable::Unrecorded && held.state == State::Loading);
        (can_read && !held.simple.reading && held.simple.reads == 0 && held.simple.error.is_none())
            .then(|| held.simple_request_at(None))
    }

    /// What a read of `key`'s Simple history asks for: from where the last
    /// read stopped, or the oldest message held. `None` while one is being
    /// read, once the chat's start is reached, or when the chat holds every
    /// message already. After a failure it asks again from the same place,
    /// as [`Self::older_request`] does: the pane decides when to try again.
    /// Changes nothing.
    pub fn simple_request(&self, key: &Key) -> Option<SimpleRequest> {
        let transcript = self.of(key)?;
        let simple = &transcript.simple;
        if transcript.readable != Readable::Ready
            || transcript.state != State::Live
            || transcript.older.is_none()
            || simple.reading
            || simple.at_start
            || transcript.replacing_history()
        {
            return None;
        }
        // The lower of where the last read stopped and the oldest message
        // held: the Transcript tab may have read further back since.
        let held = transcript
            .messages
            .iter()
            .find_map(|message| message.ordinal)
            .map(Before::Ordinal);
        let before = match (&simple.next, held) {
            (Some(Before::Ordinal(next)), Some(Before::Ordinal(oldest))) => {
                Before::Ordinal((*next).min(oldest))
            }
            (Some(next), _) => next.clone(),
            (None, Some(oldest)) => oldest,
            (None, None) => return None,
        };
        Some(transcript.simple_request_at(Some(before)))
    }

    /// Records a read of `key`'s Simple history as under way.
    pub fn begin_simple(&mut self, key: &Key) {
        if let Some(held) = self.by.get_mut(key) {
            held.simple.reading = true;
            held.content_changed();
        }
    }

    /// Applies the Simple page `asked` read for `key`, unless the follow
    /// restarted, older rows were dropped, or the reader rewrote history.
    pub fn apply_simple(&mut self, key: &Key, asked: &SimpleRequest, result: Result<Page, String>) {
        let lookup = self.wake_allowed(Instant::now());
        let Some(transcript) = self.by.get_mut(key).filter(|held| {
            held.generation == asked.generation
                && held.history_cut == asked.history_cut
                && held.simple_cut == asked.simple_cut
        }) else {
            return;
        };
        transcript.content_changed();
        match result {
            Ok(page) => {
                if asked.is_newest() {
                    transcript.simple.seeded = true;
                    // The full page decides which copies to keep. Its rows
                    // must not wait on wake records for Simple-only rows.
                    if !transcript.has_full_page() {
                        // Until the full follow's newest page arrives, this
                        // page is the newest word on the running call. After
                        // it, the follow's own answers come in order and
                        // this read, made beside them, could undo one.
                        transcript.running.clone_from(&page.running);
                        transcript.simple_before_full = Some(page);
                        return;
                    }
                }
                transcript.stage_wakes(
                    Update::SimpleOlder(page),
                    lookup,
                    self.accept_notice_records,
                    None,
                );
            }
            Err(reason) => {
                transcript.simple.reading = false;
                transcript.simple.error = Some(reason);
            }
        }
    }

    /// Records a read of `key`'s older page as under way.
    pub fn begin_older(&mut self, key: &Key) {
        if let Some(held) = self.by.get_mut(key) {
            held.reading_older = true;
            held.content_changed();
        }
    }

    /// Applies the older page `asked` read for `key`, unless a later follow
    /// replaced the one it was read for. After a failure the messages held
    /// stay; scrolling to the top asks again.
    pub fn apply_older(&mut self, key: &Key, asked: &OlderRequest, result: Result<Page, String>) {
        let lookup = self.wake_allowed(Instant::now());
        let Some(transcript) = self.by.get_mut(key).filter(|held| {
            held.generation == asked.generation && held.history_cut == asked.history_cut
        }) else {
            return;
        };
        transcript.content_changed();
        match result {
            Ok(page) => transcript.stage_wakes(
                Update::Older(page),
                lookup,
                self.accept_notice_records,
                None,
            ),
            Err(reason) => {
                transcript.reading_older = false;
                log_line!("transcript: an older page: {reason}");
                transcript.older_error = Some(reason);
            }
        }
    }

    /// The calls whose notices a read of `key`'s chat asks about now, at
    /// most [`super::notices::BATCH`]; `None` while one is out, before the
    /// notices watch listens, or when no call is due. Read-only, so a pane
    /// may ask on every draw.
    pub fn notices_request(&self, key: &Key) -> Option<Vec<String>> {
        let held = self.by.get(key)?;
        (held.readable == Readable::Ready
            && held.notices_listening
            && held.reading_notices.is_none()
            && !held.notices_due.is_empty())
        .then(|| {
            held.notices_due
                .iter()
                .take(super::notices::BATCH)
                .cloned()
                .collect()
        })
    }

    /// Records a read of `calls`' notices in `key`'s chat as under way.
    pub fn begin_notices(&mut self, key: &Key, calls: &[String]) {
        if let Some(held) = self.by.get_mut(key) {
            held.reading_notices = Some(calls.iter().cloned().collect());
            held.notices_begun.extend(calls.iter().cloned());
            held.notices_due.retain(|due| !calls.contains(due));
        }
    }

    /// Applies a read of `calls`' notices in `key`'s chat. A call no notice
    /// rode is left out of the answer and keeps none. After a failure the
    /// calls wait for the watch to name them or listen again, so a read that
    /// keeps failing isn't repeated in a loop.
    pub fn apply_notices(
        &mut self,
        key: &Key,
        calls: &[String],
        result: Result<HashMap<String, Vec<super::notices::Notice>>, String>,
    ) {
        let Some(held) = self.by.get_mut(key) else {
            return;
        };
        let reading = held.reading_notices.take();
        match result {
            Ok(mut read) => held.noting(|held| {
                let mut changed = false;
                for call in calls {
                    if reading
                        .as_ref()
                        .is_some_and(|active| !active.contains(call))
                    {
                        continue;
                    }
                    held.notices_read.insert(call.clone());
                    held.notices_begun.remove(call);
                    match read.remove(call) {
                        Some(notices) if held.notices.get(call) != Some(&notices) => {
                            held.noted.call(call);
                            held.notices.insert(call.clone(), notices);
                            changed = true;
                        }
                        None => {
                            // An omitted call has no notices, even if an
                            // earlier answer listed some.
                            if held.notices.remove(call).is_some() {
                                held.noted.call(call);
                                changed = true;
                            }
                        }
                        Some(_) => {}
                    }
                }
                if changed {
                    held.content_changed();
                }
            }),
            Err(reason) => log_line!("notices: {}: {reason}", key.1),
        }
    }

    /// [`Self::notices_request`] and [`Self::begin_notices`] together, for a
    /// chat whose follow can be replaced while a read of its notices is
    /// out, as a quick session's chat is when its owner's link changes and
    /// comes back. The read belongs to the follow it went out under. One an
    /// earlier follow left out no longer holds back the current follow's,
    /// and the calls it asked about are due again; its answer is dropped
    /// ([`Self::apply_follow_notices`]).
    pub fn begin_follow_notices(&mut self, key: &Key) -> Option<FollowNotices> {
        let held = self.by.get_mut(key)?;
        if held.notices_generation != Some(held.generation)
            && let Some(abandoned) = held.reading_notices.take()
        {
            for call in abandoned {
                if !held.notices_read.contains(&call) && !held.notices_due.contains(&call) {
                    held.notices_due.push(call);
                }
            }
        }
        let calls = self.notices_request(key)?;
        self.begin_notices(key, &calls);
        let held = self.by.get_mut(key)?;
        held.notices_generation = Some(held.generation);
        Some(FollowNotices {
            generation: held.generation,
            calls,
        })
    }

    /// Applies the answer to `asked`, unless `key`'s chat was followed again
    /// since it went out: an earlier follow's answer neither ends the
    /// current follow's read nor replaces what that read brings. Returns
    /// whether it applied.
    pub fn apply_follow_notices(
        &mut self,
        key: &Key,
        asked: &FollowNotices,
        result: Result<HashMap<String, Vec<super::notices::Notice>>, String>,
    ) -> bool {
        let current = self.by.get(key).is_some_and(|held| {
            held.generation == asked.generation
                && held.notices_generation == Some(asked.generation)
                && held.reading_notices.is_some()
        });
        if current {
            self.apply_notices(key, &asked.calls, result);
        }
        current
    }
}

/// A read of calls' notices made for one follow of a chat
/// ([`Transcripts::begin_follow_notices`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowNotices {
    generation: u64,
    /// The calls whose notices it asks for.
    pub calls: Vec<String>,
}

/// Leaving out the paging position asks for the newest page, which asks
/// for the running call too ([`running`]).
pub fn simple_params(key: &Key, asked: &SimpleRequest) -> Value {
    let (harness, session) = key;
    let mut params = serde_json::json!({
        "harness": harness,
        "session": session,
        "limit": PAGE,
        "view": "simple",
    });
    match &asked.before {
        Some(before) => {
            let (key_name, value) = before.param();
            params[key_name] = value;
        }
        None => running::ask_for_running(&mut params),
    }
    params
}

pub fn older_params(key: &Key, before: &Before) -> Value {
    let (harness, session) = key;
    let mut params = serde_json::json!({ "harness": harness, "session": session, "limit": PAGE });
    let (key_name, value) = before.param();
    params[key_name] = value;
    ordered(params)
}

pub fn facts_params(key: &Key) -> Value {
    let (harness, session) = key;
    serde_json::json!({ "harness": harness, "session": session, "limit": 1 })
}

/// An exact message read names its ordinal, not a page size or a time window.
pub fn exact_params(key: &Key, ordinal: u64) -> Value {
    if key.0 == "broca" {
        serde_json::json!({ "messageOrdinal": ordinal, "session": key.1 })
    } else {
        serde_json::json!({ "harness": key.0, "messageOrdinal": ordinal, "session": key.1 })
    }
}

/// One exact read. A runner may still be recording the call's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMessage {
    pub message: Message,
    pub unavailable: Option<String>,
}

/// Decodes the exact reader's reply, wrapped in `result` like every
/// Occipital reply, preserving an unavailable result's reason rather than
/// treating its page row as a complete call.
pub fn exact_message(body: &[u8], message_id: &str) -> Result<ExactMessage, String> {
    let value: Value =
        serde_json::from_slice(body).map_err(|_| "The full call could not be read.")?;
    let inner = value
        .get("result")
        .ok_or("The full call could not be read.")?;
    let unavailable = inner
        .get("fullContentUnavailable")
        .and_then(Value::as_str)
        .map(str::to_string);
    if inner.get("fullContent").and_then(Value::as_bool) != Some(true) && unavailable.is_none() {
        return Err("The host did not return the full call.".into());
    }
    let message = page(body)?
        .messages
        .into_iter()
        .find(|message| message.message_id == message_id)
        .ok_or_else(|| "The host did not return this message.".to_string())?;
    Ok(ExactMessage {
        message,
        unavailable,
    })
}

impl Transcript {
    /// Whether the session is in a turn: its last run is still going or
    /// paused, or its reader says it is busy.
    pub fn busy(&self) -> bool {
        self.last_run
            .as_ref()
            .is_some_and(|run| matches!(run.state.as_str(), "active" | "paused"))
            || self.activity == Some(Activity::Busy)
    }

    /// Whether a message sent now can go into the running turn, at its next
    /// step: the session is in a turn and [`Transcript::takes_steer`]. The
    /// composer names its button by this.
    pub fn steers(&self) -> bool {
        self.takes_steer() && self.busy()
    }

    /// Whether this app may send the session a steer: its recorded runner
    /// is readable and its reader lets this app steer. A steer
    /// needs no running turn, because Occipital starts one when none runs.
    pub fn takes_steer(&self) -> bool {
        self.readable == Readable::Ready && self.sender.steers()
    }

    /// The ids of the messages this app sent that "Send now" may move into
    /// the running turn: each still queued with the runner, in a chat
    /// that takes a steer from this app and whose runner offers "Send now"
    /// (`sender.promote`).
    pub fn promotable(&self) -> Vec<String> {
        self.promotable_ids().map(str::to_owned).collect()
    }

    /// [`Transcript::promotable`] without a list of its own, for asking
    /// whether one message is among them.
    pub fn promotable_ids(&self) -> impl Iterator<Item = &str> {
        let queued: &[_] = if self.takes_steer() && self.sender.promote {
            &self.queued
        } else {
            &[]
        };
        queued
            .iter()
            .filter(|entry| entry.runner_queued())
            .map(|entry| entry.client_message_id.as_str())
    }

    /// The run Stop would end: the session's last run, while it goes on and
    /// the session grants this app the right to stop it (`sender.interrupt`,
    /// from the chat's reader). Two pauses count too. One holds a tool's
    /// result: nothing resumes it by itself. The other waits for its runner
    /// to restart: it goes on by itself, but the person may not want to wait
    /// for that. Stopping either ends the run cleanly and lets the session's
    /// waiting messages start the next turn. A pause for an account's limit
    /// offers no Stop.
    pub fn stoppable(&self) -> Option<&str> {
        let run = self.last_run.as_ref()?;
        let paused =
            run.state == "paused" && matches!(run.reason.as_deref(), Some("tool_held" | "restart"));
        (self.sender.interrupt && (run.state == "active" || paused)).then_some(run.run_id.as_str())
    }
}

// Opt in so a claim checks the copy this desktop was served, not another
// reader's copy at the same version. Older readers reject the new members.
pub const ACCEPT_HELD_COPY: bool = true;

/// What the app holds of the history, for the reader to vouch for or not:
/// the oldest and newest messages held, their history, and the copy served.
#[derive(Clone, Debug)]
pub struct Held {
    floor: String,
    pub newest: String,
    version: String,
    pub copy: Option<String>,
    pub watched_floor: Arc<retention::WatchedFloor>,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        self.floor() == other.floor()
            && self.newest == other.newest
            && self.version == other.version
            && self.copy == other.copy
    }
}

impl Eq for Held {}

impl Held {
    pub fn floor(&self) -> String {
        self.watched_floor.floor(&self.floor)
    }

    /// What `messages` claim under `version`, or `None` with nothing held.
    pub fn of(messages: &[Message], version: Option<&str>) -> Option<Self> {
        Some(Self {
            floor: messages.first()?.message_id.clone(),
            newest: messages.last()?.message_id.clone(),
            version: version?.to_string(),
            copy: None,
            watched_floor: Arc::default(),
        })
    }

    pub fn from_page(page: &Page) -> Option<Self> {
        let mut held = Self::of(&page.messages, page.version.as_deref())?;
        held.copy.clone_from(&page.held_copy);
        Some(held)
    }

    pub fn claim(&self) -> Value {
        serde_json::json!({
            "heldFloorMessageId": self.floor(),
            "heldVersion": self.version,
            "sinceMessageId": self.newest,
        })
    }

    /// What the app holds after `claimed` is applied, or `None` when it has
    /// to read the newest page again: an outcome it does not know, or a
    /// rewrite without the history to hold instead.
    fn after(&self, claimed: &Claimed) -> Option<(Self, Update)> {
        let version = claimed
            .version
            .clone()
            .unwrap_or_else(|| self.version.clone());
        // A copy name stands for exactly the rows the reader served under
        // it, and a claim that names one is checked against those rows. Once
        // an answer is applied the app may hold other rows, so it names the
        // copy this answer names, or none: a later claim that still named
        // the old copy could be answered `matched` over a row the app holds
        // out of date. The reader's watch moves its own claim the same way.
        let copy = claimed.held_copy.clone();
        let before_cut =
            |rows: &[Message]| rows.iter().any(|row| self.watched_floor.before_cut(row));
        match claimed.outcome {
            Outcome::Matched => {
                if before_cut(&claimed.new_turns) {
                    return None;
                }
                let newest = claimed
                    .new_turns
                    .last()
                    .map_or_else(|| self.newest.clone(), |m| m.message_id.clone());
                let held = Self {
                    floor: self.floor.clone(),
                    newest,
                    version,
                    copy,
                    watched_floor: self.watched_floor.clone(),
                };
                Some((held, Update::Turns(claimed.new_turns.clone())))
            }
            Outcome::Diverged => {
                // Held messages older than the rewrite stay, the floor with them.
                let resync = claimed.resync.clone()?;
                if before_cut(&resync) {
                    return None;
                }
                let newest = resync.last()?.message_id.clone();
                Some((
                    Self {
                        floor: self.floor.clone(),
                        newest,
                        version,
                        copy,
                        watched_floor: self.watched_floor.clone(),
                    },
                    Update::Rewritten(resync),
                ))
            }
            Outcome::CursorExpired | Outcome::OutsideWindow => after_empty(&version, claimed),
            // What is held stands as it was, its copy and its place in the
            // history included, when the answer is to the claim made.
            Outcome::Unchanged => {
                running::answers_claim(claimed, &self.sent_claim(), &self.version)
                    .then(|| (self.clone(), Update::Turns(Vec::new())))
            }
            Outcome::Other(_) => None,
        }
    }

    /// The claim a read or watch from this one sends, its copy included.
    fn sent_claim(&self) -> Value {
        let params = serde_json::json!({ "claim": self.claim() });
        let mut sent = with_held_copy(params, self.copy.as_deref(), ACCEPT_HELD_COPY);
        sent["claim"].take()
    }
}

/// The claim for a chat whose newest page, read at `version`, had no
/// messages: "the newest page I read was empty at this version". Occipital
/// accepts it; a reader that doesn't refuses it `invalid_claim`.
pub fn empty_claim(version: &str) -> Value {
    serde_json::json!({ "heldVersion": version })
}

/// What the app holds after `claimed`, the answer to [`empty_claim`] at
/// `version`, or to a claim the reader no longer knows: the newest page its
/// `cursor_expired` or `outside_window` sends. `None` for any other answer,
/// or a page that is still empty, which the app then reads again.
pub fn after_empty(version: &str, claimed: &Claimed) -> Option<(Held, Update)> {
    if !matches!(
        claimed.outcome,
        Outcome::CursorExpired | Outcome::OutsideWindow
    ) {
        return None;
    }
    let resync = claimed.resync.clone()?;
    let version = claimed.version.as_deref().unwrap_or(version);
    let mut held = Held::of(&resync, Some(version))?;
    held.copy.clone_from(&claimed.held_copy);
    Some((
        held,
        Update::Replaced(resync, claimed.resync_before.clone()),
    ))
}

/// What a transcript watch does after one of its notices.
#[derive(Debug, PartialEq, Eq)]
pub enum Watch {
    /// Only the list of queued sends changed; the claim has no verdict yet.
    Queued,
    /// The notice was applied, and the watch goes on.
    Kept,
    Refused(ClaimError),
    /// The notice can't be read or applied, or the chat's history is now all
    /// in: the watch is dropped and the newest page read again.
    Read,
}

/// Applies one notice of the watch opened from `held`, and moves `held` to
/// what the app holds after it.
///
/// The watch is kept after every notice that can be applied, a rewrite
/// included. The reader moves the watch's own claim to the history each
/// notice sends, so its later notices follow from it. Opening a new watch
/// after a rewrite would only make the reader check a claim and read the
/// newest page again, and Broca chats rewrite a step each time one of its
/// calls returns.
pub fn take_notice(
    held: &mut Held,
    intake: &mut bool,
    session: &str,
    bytes: &[u8],
    out: &mut Vec<Update>,
) -> Watch {
    if let Some(queued) = queued_notice(bytes) {
        out.push(Update::Queued(queued));
        return Watch::Queued;
    }
    let claimed = match claim_notice(bytes) {
        Ok(ClaimReply::Verdict(claimed)) => claimed,
        Ok(ClaimReply::Refused(error)) => return Watch::Refused(error),
        Err(reason) => {
            log_line!("transcript: {reason}");
            return Watch::Read;
        }
    };
    if let Some(line) = notice_rows(&claimed) {
        log_line!("transcript: {session}: {line}");
    }
    let Some(next) = apply_claimed(held, &claimed, out) else {
        if claimed.outcome == Outcome::Unchanged {
            log_line!(
                "transcript: {session}: a notice that nothing changed named another claim, so its newest page is read"
            );
        }
        return Watch::Read;
    };
    *held = next;
    if intake_ended(intake, &claimed) {
        log_line!("transcript: {session}: its history is all in, so its newest page is read whole");
        return Watch::Read;
    }
    Watch::Kept
}

/// A transcript watch asks for notices too when only its list of this app's
/// held or refused sends changes ([`queued_notice`]), and for the running
/// call ([`running`]).
pub fn watch_params(harness: &str, session: &str, claim: Value) -> Value {
    let mut params = serde_json::json!({ "harness": harness, "session": session, "claim": claim });
    params["acceptQueuedSends"] = true.into();
    running::ask_for_running(&mut params);
    ordered(params)
}

/// Whether this run asks Chat Views for the ordered feed
/// (`acceptOrderedFrames`): see [`ordered_feed`].
static ORDERED_FEED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether the app asks Chat Views for the ordered feed (`acceptOrderedFrames`)
/// on its page reads and watches and on the display stream. With it every
/// piece of a reply comes with its place, so nothing a person reads has to be
/// moved once the reply is saved. Without it Chat Views serves the plain tool
/// and message frames, whose calls take their places only when the step is
/// stored, and pages carry the same rows.
pub fn ordered_feed() -> bool {
    ORDERED_FEED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Asks for the plain feed from here on, for a run that only looks and
/// compares the two. Call it before the first read, because one chat's
/// requests and its decoder must agree.
pub fn ask_for_plain_feed() {
    ORDERED_FEED.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// A recorded request's `params` as this app sends them: a recording made
/// with the ordered feed asked for, without its flag while [`ordered_feed`]
/// is off.
#[cfg(test)]
fn as_asked(mut params: Value) -> Value {
    if !ordered_feed() {
        params
            .as_object_mut()
            .expect("request params are an object")
            .remove("acceptOrderedFrames");
    }
    params
}

/// `params` of a transcript page read or watch that serves the chat's
/// history. While [`ordered_feed`] is on, it asks for the ordered reply
/// (`acceptOrderedFrames`): its rows that a runner streamed under a live id
/// name that id in `liveIDs`, which joins the reply the display stream showed
/// to its stored row. Full history also asks which messages ended their runs
/// and which turns with no recorded method sent a message.
fn ordered(mut params: Value) -> Value {
    if ordered_feed() {
        params["acceptOrderedFrames"] = true.into();
    }
    params["acceptTurnEnds"] = true.into();
    params["acceptTurnSaid"] = true.into();
    params
}

pub fn claim_watch_params(
    harness: &str,
    session: &str,
    held: &Held,
    accept_held_copy: bool,
) -> Value {
    with_held_copy(
        watch_params(harness, session, held.claim()),
        held.copy.as_deref(),
        accept_held_copy,
    )
}

pub fn empty_watch_params(
    harness: &str,
    session: &str,
    version: &str,
    copy: Option<&str>,
    accept_held_copy: bool,
) -> Value {
    let mut params = serde_json::json!({ "harness": harness, "session": session, "claim": empty_claim(version) });
    running::ask_for_running(&mut params);
    with_held_copy(ordered(params), copy, accept_held_copy)
}

/// Every newest page read asks for the running call ([`running`]), with a
/// claim or without.
pub fn claim_page_params(
    harness: &str,
    session: &str,
    held: Option<&Held>,
    accept_held_copy: bool,
) -> Value {
    let mut params = serde_json::json!({ "harness": harness, "session": session, "limit": PAGE });
    if let Some(held) = held {
        params["claim"] = held.claim();
    }
    running::ask_for_running(&mut params);
    with_held_copy(
        ordered(params),
        held.and_then(|held| held.copy.as_deref()),
        accept_held_copy,
    )
}

/// Only requests that establish or check a held copy opt in. Reading one
/// message by position, refreshing session facts or paging back does not
/// establish the rows that a later claim will name.
fn with_held_copy(mut params: Value, copy: Option<&str>, accept_held_copy: bool) -> Value {
    if accept_held_copy {
        params["acceptHeldCopy"] = true.into();
        if let Some(copy) = copy {
            params["claim"]["heldCopy"] = copy.into();
        }
    }
    params
}

/// Notes in `intake` what `claimed` says of the runner taking in the chat's
/// history, and returns whether it says the intake just ended. The rest of
/// the history then sits under the same version as what is held, so the
/// newest page is read whole rather than claimed against.
pub fn intake_ended(intake: &mut bool, claimed: &Claimed) -> bool {
    std::mem::replace(intake, claimed.history_intake) && !claimed.history_intake
}

/// A log line naming the messages a watch notice brought, by count and the
/// first and last id, or `None` when it brought none. A row the chat should
/// show but doesn't can then be traced to whether a notice ever carried it.
fn notice_rows(claimed: &Claimed) -> Option<String> {
    let (how, rows) = match claimed.outcome {
        Outcome::Matched => ("new", &claimed.new_turns),
        _ => ("rewritten", claimed.resync.as_ref()?),
    };
    let (first, last) = (rows.first()?, rows.last()?);
    Some(format!(
        "a notice brought {} {how} ({}..{})",
        rows.len(),
        first.message_id,
        last.message_id
    ))
}

/// Sends the transcript what `claimed`, the reader's answer to the claim
/// `held`, says: the session's last run and model, the change to its history,
/// and the claim to read from next. Returns that next claim. `None` when the
/// answer can't be applied, or nothing receives the transcript's updates
/// any more.
pub fn apply_claimed(held: &Held, claimed: &Claimed, out: &mut Vec<Update>) -> Option<Held> {
    send_claimed(claimed, Some(held), held.after(claimed), out)
}

/// Sends the transcript the session's facts `claimed` carries, then
/// `after`, the change to its history and the claim to read from next, as
/// [`apply_claimed`] describes. An `unchanged` answer that doesn't answer
/// the claim made ([`Held::after`]) is not applied at all, and one that does
/// leaves the claim as it was.
pub fn send_claimed(
    claimed: &Claimed,
    previous: Option<&Held>,
    after: Option<(Held, Update)>,
    out: &mut Vec<Update>,
) -> Option<Held> {
    for line in &claimed.unreadable {
        log_line!("transcript: skipped a message this app cannot read, {line}");
    }
    let unchanged = claimed.outcome == Outcome::Unchanged;
    if unchanged && after.is_none() {
        return None;
    }
    send_facts(claimed, out);
    let (next, update) = after?;
    if unchanged {
        return Some(next);
    }
    // Learn the live ids before the stored messages can replace their rows.
    if !claimed.live_ids.is_empty() {
        out.push(Update::LiveIds(claimed.live_ids.clone()));
    }
    if claimed.turn_ends.is_some()
        || claimed.turn_said.is_some()
        || previous.is_some_and(|held| held.version != next.version)
    {
        let history = ClaimHistory::new(claimed, previous, next.clone(), update);
        out.push(Update::ClaimHistory(Box::new(history)));
        return Some(next);
    }
    // A matched answer with no new messages has no history to send; the run,
    // model and claim may still have changed.
    if !matches!(&update, Update::Turns(turns) if turns.is_empty()) {
        out.push(update);
    }
    out.push(Update::Held(Some(next.clone())));
    Some(next)
}

/// Sends the transcript the session's facts `claimed` carries: its last
/// run, what the app may do there, its history intake, its host, its queued
/// sends, its activity, its model, its running call and fallback, each when the
/// answer says. `None` when nothing receives the transcript's updates any
/// more.
pub fn send_facts(claimed: &Claimed, out: &mut Vec<Update>) {
    if let Some(run) = &claimed.last_run {
        out.push(Update::Run(run.clone()));
    }
    if let Some(sender) = &claimed.sender {
        out.push(Update::Sender(sender.clone()));
    }
    if claimed.history_intake {
        out.push(Update::Intake);
    }
    if let Some(lost) = claimed.host_unknown {
        out.push(Update::HostUnknown(lost));
    }
    if let Some(queued) = &claimed.queued {
        out.push(Update::Queued(queued.clone()));
    }
    if let Some(activity) = &claimed.activity {
        out.push(Update::Activity(activity.clone()));
    }
    if let Some(model) = &claimed.model {
        out.push(Update::Model(model.clone()));
    }
    if let Some(running) = &claimed.running {
        out.push(Update::Running(running.clone()));
    }
    if let Some(round) = &claimed.fallback {
        out.push(Update::Fallback(round.clone()));
    }
}

/// The messages of `rows` this app can read, oldest first, and a line for
/// each one it cannot. Readers differ in the order they send a page in
/// (Prefrontal sends the newest first, Occipital the oldest), so a page whose
/// messages are all numbered is put in order by ordinal, never by place in the
/// reply. A page of unnumbered history, which only Occipital sends and never
/// mixes with numbered messages, keeps its own order, oldest first.
fn messages(rows: Vec<Value>) -> (Vec<Message>, Vec<String>) {
    let mut read = Vec::new();
    let mut unreadable = Vec::new();
    for row in rows {
        match serde_json::from_value::<Message>(row.clone()) {
            Ok(message) => read.push(message),
            Err(error) => {
                let id = row
                    .get("messageId")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_string();
                unreadable.push(format!("{id}: {error}"));
            }
        }
    }
    if read.iter().all(|message| message.ordinal.is_some()) {
        read.sort_by_key(|message: &Message| message.ordinal);
    }
    (read, unreadable)
}

#[cfg(test)]
mod audit_tests;

#[cfg(test)]
mod hand_off_tests;

#[cfg(test)]
mod revision_tests;

#[cfg(test)]
mod attachment_limit_tests;
#[cfg(test)]
mod simple_history_tests;
#[cfg(test)]
mod step_log_tests;
#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "test-support"))]
pub mod through;
#[cfg(test)]
mod tool_display_budget_tests;
#[cfg(test)]
mod wake_tests;
