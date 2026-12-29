//! What Magic Context's summarizer is doing for one chat, from
//! `session_data.read` section `summarizer` (`mc-app-read-samples-v33`,
//! vendored under `fixtures/mc-app-read-samples-v33`).
//!
//! The summarizer turns a chat's older messages into summaries, over several
//! model runs. It works by itself as a chat grows, and the person can ask
//! for all of the history at once with the "Summarize history" command
//! (Magic Context's `wrapup`), which Magic Context answers `scheduled` at once
//! and then carries out over minutes. The read says whether the summarizer
//! runs, waits or is paused, what is still unsummarized, and how far such a
//! run has got.
//!
//! The section is read when a pane first shows the chat, and again on each
//! `context.watch` notice that names the chat: the notice names only the
//! chat, never the section that changed, so the app reads this section again
//! on any of them.
//!
//! A word newer than this app (a state, what a wait is on, how a run ended,
//! or why it stopped) never fails the read: each has a reading of its own
//! below, so the rest of the answer still shows.

use serde::Deserialize;

use super::context::SessionRead;

/// One chat's summarizer, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summarizer {
    pub state: State,
    /// A recognized reason the summarizer is paused or waiting.
    pub cause: Option<Cause>,
    /// Messages not summarized yet. Absent for a chat Magic Context hasn't
    /// worked on since it was updated to count them; Magic Context leaves the
    /// count out rather than estimate it, so absent is not zero.
    pub unsummarized_messages: Option<u64>,
    /// The tokens of those messages, absent for the same reason.
    pub unsummarized_tokens: Option<u64>,
    /// The "Summarize history" run in progress or just ended. Absent when
    /// there is none, and for a run started before Magic Context was updated
    /// to report one; `state` is right either way.
    pub wrapup: Option<Wrapup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    NoModel { message: Option<String> },
    SpendingPlacementChanged,
}

/// Whether the summarizer works now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing runs, and nothing holds the next run back.
    Idle,
    /// A model run is summarizing now.
    Running,
    /// The next run waits on something outside Magic Context.
    Waiting {
        on: WaitOn,
        /// Until when, for a wait with a known end. A sign-in has none.
        until_ms: Option<i64>,
    },
    /// The summarizer is not trying again yet. With `until_ms`, a
    /// failed run usually has a retry scheduled for that time. A change to
    /// spending approval only sets the earliest next automatic attempt.
    /// Without a time, nothing is scheduled and
    /// summarizing goes on with the chat's next message. The read never names
    /// a time already past, but the app's clock can pass it before the next
    /// read arrives.
    Paused { until_ms: Option<i64> },
    /// A state word newer than this app. It shows nothing of its own.
    Other,
}

/// What a waiting summarizer waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOn {
    /// A model account reached its limit.
    Account,
    /// An account must be signed in again by a person.
    Person,
    /// No model can take the run now; nobody has to act.
    Capacity,
    /// A word newer than this app, or none: a plain wait.
    Other,
}

/// A "Summarize history" run: what it set out to summarize and how far it
/// has got. A failure or a wait does not end it; the summarizer's state says
/// so while the run stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrapup {
    pub started_ms: i64,
    /// The messages it set out to summarize, fixed when it was accepted.
    pub total_messages: u64,
    /// How many of those are summarized. It never goes down or past the total.
    pub done_messages: u64,
    /// The model runs that published summaries.
    pub runs_done: u64,
    /// How and when it ended, once it has. An ended run stays readable until
    /// the later of the chat's next user message and ten minutes after it ended.
    pub ended: Option<Ended>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub how: How,
    pub at_ms: i64,
}

/// How a "Summarize history" run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// It summarized up to the message it aimed for.
    Finished,
    /// It stopped short. An ending word newer than this app reads as a stop
    /// with no reason: the run has ended, and the app can't say more.
    Stopped(Option<StopReason>),
}

/// Why a "Summarize history" run stopped. A reason word newer than this app
/// reads as no reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The last message it aimed to summarize was removed or replaced.
    HistoryChanged,
    /// The chat no longer has a summarizer.
    SummarizerOff,
}

#[derive(Deserialize)]
struct Reply {
    row: Row,
}

#[derive(Deserialize)]
struct Row {
    summarizer: Raw,
}

/// The section as Magic Context sends it. Every member that may be left out
/// is an `Option`, read as absent; none falls back to a made-up value.
#[derive(Deserialize)]
struct Raw {
    state: String,
    /// Sent only with `waiting`.
    on: Option<String>,
    /// Sent with a pause Magic Context will end by itself, and with a wait
    /// whose end is known.
    until_ms: Option<i64>,
    /// Optional context must not make the rest of the summarizer unreadable.
    cause: Option<serde_json::Value>,
    /// See [`Summarizer::unsummarized_messages`].
    unsummarized_messages: Option<u64>,
    unsummarized_tokens: Option<u64>,
    /// Kept as it came, so a run this app can't read is dropped alone
    /// rather than failing the whole read.
    wrapup: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawWrapup {
    started_ms: i64,
    total_messages: u64,
    done_messages: u64,
    runs_done: u64,
    /// Sent once the run has ended, with `ended_ms`.
    ended: Option<String>,
    ended_ms: Option<i64>,
    /// Sent only with `stopped`.
    reason: Option<String>,
    // `through_message_id`, sent with `finished`, names the last message the
    // run summarized. Nothing here shows it, so it is not read.
}

/// The summarizer in a `session_data.read` reply for section `summarizer`,
/// as taken out of its `{"result": …}` wrapping.
pub fn summarizer(body: &[u8]) -> Result<Summarizer, String> {
    let raw = serde_json::from_slice::<Reply>(body)
        .map_err(|error| format!("a summarizer this app cannot read: {error}"))?
        .row
        .summarizer;
    let state = match raw.state.as_str() {
        "idle" => State::Idle,
        "running" => State::Running,
        "waiting" => State::Waiting {
            on: match raw.on.as_deref() {
                Some("account") => WaitOn::Account,
                Some("person") => WaitOn::Person,
                Some("capacity") => WaitOn::Capacity,
                _ => WaitOn::Other,
            },
            until_ms: raw.until_ms,
        },
        "paused" => State::Paused {
            until_ms: raw.until_ms,
        },
        _ => State::Other,
    };
    Ok(Summarizer {
        state,
        cause: raw.cause.and_then(cause),
        unsummarized_messages: raw.unsummarized_messages,
        unsummarized_tokens: raw.unsummarized_tokens,
        wrapup: raw.wrapup.and_then(|value| match wrapup(value) {
            Ok(wrapup) => Some(wrapup),
            Err(reason) => {
                crate::log_line!("summarizer: {reason}");
                None
            }
        }),
    })
}

/// Whether `line` is one line for the person, as Magic Context promises.
fn is_line(line: &str) -> bool {
    !line.trim().is_empty()
        && line.chars().count() <= 300
        && !line.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// The sentence for the person in the `cause` of a summarizer row, whatever its
/// code: why the next summary waits.
pub(super) fn why(row: &serde_json::Value) -> Option<&str> {
    let line = row.get("cause")?.get("message")?.as_str()?;
    is_line(line).then_some(line)
}

fn cause(value: serde_json::Value) -> Option<Cause> {
    #[derive(Deserialize)]
    struct RawCause {
        code: String,
        message: Option<String>,
    }

    if !value.is_object() {
        return None;
    }
    let raw: RawCause = serde_json::from_value(value).ok()?;
    match raw.code.as_str() {
        "no_model" => Some(Cause::NoModel {
            message: raw.message.filter(|line| is_line(line)),
        }),
        "spending_placement_changed" => Some(Cause::SpendingPlacementChanged),
        _ => None,
    }
}

fn wrapup(value: serde_json::Value) -> Result<Wrapup, String> {
    let raw: RawWrapup = serde_json::from_value(value)
        .map_err(|error| format!("a Summarize history run this app cannot read: {error}"))?;
    let ended = match (raw.ended.as_deref(), raw.ended_ms) {
        (None, _) => None,
        (Some(how), Some(at_ms)) => Some(Ended {
            how: match how {
                "finished" => How::Finished,
                "stopped" => How::Stopped(match raw.reason.as_deref() {
                    Some("history_changed") => Some(StopReason::HistoryChanged),
                    Some("summarizer_off") => Some(StopReason::SummarizerOff),
                    _ => None,
                }),
                _ => How::Stopped(None),
            },
            at_ms,
        }),
        (Some(how), None) => {
            return Err(format!("a run that ended ({how}) without saying when"));
        }
    };
    Ok(Wrapup {
        started_ms: raw.started_ms,
        total_messages: raw.total_messages,
        done_messages: raw.done_messages,
        runs_done: raw.runs_done,
        ended,
    })
}

/// The summarizer of each chat a pane shows.
pub type Summarizers = SessionRead<Summarizer>;

#[cfg(test)]
mod tests;
