//! The rows and opened parts of a session's step log, without a window.

use crate::clock::Zone;
use std::{collections::HashMap, ops::Range, sync::Arc};

use alfonso_chat::list::messages::Messages;
use cortexkit_usage_steps::feed_host_for_harness;
use serde_json::Value;

pub use alfonso_chat::files::chat_file_name;

use crate::model::{clock_seconds, number, tokens, written_at_seconds};
use crate::step_speed;
use crate::wire::steps::{Count, Fared, Health, Step, approx_short, approx_words};
use crate::wire::transcript::{
    ExactMessage, Key, Message, Part, Readable, Role, StepReply, step_reply,
};

const PREVIEW_LINES: usize = 12;

/// The exact message read to send, with the identity to check in its reply.
pub struct ExactRequest {
    pub key: Key,
    pub ordinal: u64,
    pub message_id: String,
}

#[derive(Clone)]
pub enum ExactRead {
    Reading,
    Answer(Result<Arc<ExactMessage>, String>),
}

impl ExactRead {
    pub fn answered(answer: Result<ExactMessage, String>) -> Self {
        Self::Answer(answer.map(Arc::new))
    }

    pub fn disconnected() -> Self {
        Self::Answer(Err(
            "The full call could not be read while disconnected.".into()
        ))
    }

    pub fn stopped() -> Self {
        Self::Answer(Err("The full call read stopped.".into()))
    }
}

/// How many bytes of whole messages are kept, by their size on the wire. A
/// message can have the whole output of its calls.
const WHOLE_BYTES: usize = 32 * 1024 * 1024;

/// So many of the newest reads stay whatever their size. Steps that are open at
/// the same time would otherwise push each other out and be read without end.
const WHOLE_LEAST: usize = 8;

/// Shared across panes, but never written to the disk chat cache.
#[derive(Default)]
pub struct ExactReads {
    by: HashMap<(Key, String), Kept>,
    /// The number of the last read that was set.
    last: u64,
}

struct Kept {
    read: ExactRead,
    bytes: usize,
    /// Reads set later have higher numbers.
    number: u64,
}

impl ExactReads {
    /// The read of message `id` of `key`'s chat on its own, with every part
    /// complete rather than shortened as a page serves it, when one was made.
    pub fn of(&self, key: &Key, id: &str) -> Option<&ExactRead> {
        let kept = self.by.get(&(key.clone(), id.to_string()))?;
        Some(&kept.read)
    }

    /// Whether an opened step needs a full read, and what to ask for. A step
    /// that is still being written has no number yet, and is asked for by it
    /// once it is stored.
    pub fn request(
        &self,
        key: &Key,
        message: &Message,
        readable: Option<Readable>,
    ) -> Option<ExactRequest> {
        if !has_tools(message)
            || readable != Some(Readable::Ready)
            || !wants_read(self.of(key, &message.message_id))
        {
            return None;
        }
        Some(ExactRequest {
            key: key.clone(),
            ordinal: message.ordinal?,
            message_id: message.message_id.clone(),
        })
    }

    pub fn set(&mut self, key: Key, id: String, read: ExactRead) {
        self.put((key, id), read, 0);
    }

    /// The answer to a read of message `id`, with how many bytes it has. When
    /// all of them together take too much, the ones read longest ago go.
    pub fn land(&mut self, key: Key, id: String, answer: Result<(ExactMessage, usize), String>) {
        let bytes = answer.as_ref().map_or(0, |(_, bytes)| *bytes);
        let answer = answer.map(|(message, _)| message);
        self.put((key, id), ExactRead::answered(answer), bytes);
        let mut all: Vec<(u64, usize)> = self
            .by
            .values()
            .map(|kept| (kept.number, kept.bytes))
            .collect();
        all.sort_unstable_by(|a, b| b.cmp(a));
        let mut taken = 0;
        let too_many = all.into_iter().enumerate().find(|(at, (_, bytes))| {
            taken += bytes;
            *at >= WHOLE_LEAST && taken > WHOLE_BYTES
        });
        if let Some((_, (newest_gone, _))) = too_many {
            let stays =
                |kept: &Kept| kept.number > newest_gone || matches!(kept.read, ExactRead::Reading);
            self.by.retain(|_, kept| stays(kept));
        }
    }

    fn put(&mut self, of: (Key, String), read: ExactRead, bytes: usize) {
        self.last += 1;
        let number = self.last;
        let kept = Kept {
            read,
            bytes,
            number,
        };
        self.by.insert(of, kept);
    }

    pub fn forget(&mut self, key: &Key) {
        self.by.retain(|(held, _), _| held != key);
    }

    /// The reads of `key`'s messages under way were stopped, and are asked
    /// for again. Those that answered stay.
    pub fn drop_unanswered(&mut self, key: &Key) {
        self.by
            .retain(|(held, _), kept| held != key || !matches!(kept.read, ExactRead::Reading));
    }

    pub fn holds(&self, key: &Key) -> bool {
        self.by.keys().any(|(held, _)| held == key)
    }
}

fn has_tools(message: &Message) -> bool {
    message
        .parts
        .iter()
        .any(|part| matches!(part, Part::Tool { .. }))
}

/// Whether opening a row should read its message whole, given what is held
/// for it. A whole call is kept while there is room for it and the app holds the
/// chat. A failed read, or a call
/// whose result the runner hadn't recorded yet, is read again the next time
/// its row opens, so a call that was still running shows its result once
/// done. A read already under way isn't sent twice.
fn wants_read(held: Option<&ExactRead>) -> bool {
    match held {
        None | Some(ExactRead::Answer(Err(_))) => true,
        Some(ExactRead::Answer(Ok(read))) => read.unavailable.is_some(),
        Some(ExactRead::Reading) => false,
    }
}

/// The messages that are steps, with where each sits in the chat. A tool
/// result is left out: Pi stores each one as a message of its own with no
/// parts, while its call and output are already on the assistant message
/// before it, so it would only be an empty row.
pub fn steps_of(messages: &[Message]) -> impl Iterator<Item = (usize, &Message)> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role != Role::Tool)
}

pub const NO_SESSION: &str = "This work has no session to read.";
pub const READING_CHAT: &str = "Reading the chat…";

/// What stands in a dialog for a step that its chat doesn't have any more.
pub const STEP_GONE: &str = "This step isn\u{2019}t available.";

/// The words in the place of a log without steps. `why` says why the chat
/// can't be read, when it can't, and `read` whether its end was read. A log
/// that has steps shows them, also when a later read failed.
pub fn empty_line(why: Option<String>, read: bool) -> String {
    why.unwrap_or_else(|| match read {
        true => "No messages in this chat.".into(),
        false => READING_CHAT.into(),
    })
}

/// The host's message id can differ from the opaque step reference, as on
/// Pi. Prefer it, but keep reference lookups for older rows and hosts that
/// give no message id. Both lookups include the chat's harness and session:
/// a message id is not unique across chats.
pub fn joined<'a>(
    rows: impl IntoIterator<Item = &'a Arc<Step>>,
    key: &Key,
) -> HashMap<(Key, String), &'a Arc<Step>> {
    let mut by_step: HashMap<(Key, String), &Arc<Step>> = HashMap::new();
    let mut by_message: HashMap<(Key, String), &Arc<Step>> = HashMap::new();
    // Both OpenCode formats use the same host name in recorded rows.
    let harness = feed_host_for_harness(&key.0).unwrap_or(&key.0);
    for row in rows.into_iter().filter(|row| {
        feed_host_for_harness(row.harness()).unwrap_or(row.harness()) == harness
            && row.session() == key.1
            && (row.reported_usage()
                || row.service_tiers().applied.is_some()
                || row.service_tiers().served.is_some())
    }) {
        for (index, id) in [
            (&mut by_step, Some(row.step_ref())),
            (&mut by_message, row.message_id()),
        ] {
            let Some(id) = id else { continue };
            let kept = index.entry((key.clone(), id.to_owned())).or_insert(row);
            // A recorded row replaces a runner announcement, even if the
            // announcement arrives later under another harness name. Copies
            // with the same message id supply one count, never a sum.
            if !kept.recorded || row.recorded {
                *kept = row;
            }
        }
    }
    // Message matches win over reference matches, whichever arrived first.
    by_step.extend(by_message);
    by_step
}

/// Each step's usage row of one chat, by the chat and the step, as [`joined`]
/// finds them, holding the rows themselves.
pub type Counts = HashMap<(Key, String), Arc<Step>>;

/// [`joined`] with rows of its own, for an app to keep between draws. The
/// join reads every row the feed holds for the session, so an app whose view
/// is built again on every change in its window keeps the result until the
/// feed changes ([`crate::wire::steps::Steps::revision`]).
pub fn joined_kept<'a>(rows: impl IntoIterator<Item = &'a Arc<Step>>, key: &Key) -> Counts {
    joined(rows, key)
        .into_iter()
        .map(|(step, row)| (step, row.clone()))
        .collect()
}

/// A step's one line: the start of what it holds, as written, and who sent
/// it when that isn't the Alfonso: "You", or the module whose notice it is.
#[derive(Debug, PartialEq)]
struct Summary {
    text: String,
    reasoning: bool,
    from: Option<String>,
}

/// The tone of the step's line, independent of a theme.
pub enum Tone {
    Normal,
    Failed,
    Quiet,
}

/// A row's words and compact figures. Its opened body is only built on demand.
pub struct Line {
    pub text: String,
    pub reasoning: Option<&'static str>,
    pub from: Option<String>,
    pub label: String,
    /// The time of day alone, for a row under its day's line ([`day_line`]).
    pub time: String,
    pub tone: Tone,
    pub opens: bool,
    pub speed: Option<String>,
    pub figures: Option<CompactFigures>,
    reply: Option<StepReply>,
    /// When the step was written, when known.
    at: Option<i64>,
}

impl Line {
    /// When the step was written, for one step shown on its own (the step
    /// dialog's head, the card beside a hovered row), where no day line
    /// names its day: the time alone today, with its day before that
    /// ([`written_at_seconds`]).
    pub fn dated(&self, now: i64, zone: Zone) -> String {
        self.at
            .map_or_else(|| "—".into(), |at| written_at_seconds(at, now, zone))
    }
}

/// The line naming a day over the step at `at` of `messages`, in the words
/// a room uses for its days ("Today", "Yesterday", a weekday, a date). A
/// step's row shows its time alone, so the line stands over each step
/// written on another day than the step above it, and over the first step
/// when that wasn't written today: a log of today alone reads as before. A
/// step of unknown time has no line, and the step above is the nearest one
/// whose time is known.
pub fn day_line(messages: &[Message], at: usize, now: i64, zone: Zone) -> Option<String> {
    use crate::panes::room::{day, day_of};
    let this = messages.get(at)?.created_at_ms?;
    let on = day_of(this, zone)?;
    let above = messages[..at]
        .iter()
        .rev()
        .filter(|message| message.role != Role::Tool)
        .find_map(|message| message.created_at_ms)
        .unwrap_or(now);
    (day_of(above, zone) != Some(on)).then(|| day(this, now, zone))
}

pub fn line(
    messages: &[Message],
    at: usize,
    in_turn: bool,
    counts: Option<&Step>,
    zone: Zone,
) -> Option<Line> {
    let message = messages.get(at)?;
    let Summary {
        mut text,
        reasoning,
        from,
    } = summary(message);
    let reply = step_reply(messages, at, in_turn, sentences::Language::English);
    let (tone, opens) = match &reply {
        // A reply that never came has no calls or counts to open into.
        Some(StepReply::Failed(words)) => {
            text.clone_from(words);
            (Tone::Failed, false)
        }
        Some(StepReply::RunnerWritten { summary, .. }) => {
            text.clone_from(summary);
            (Tone::Quiet, true)
        }
        None => (Tone::Normal, true),
    };
    let label = match &from {
        Some(from) => format!("{from} · {text}"),
        None => text.clone(),
    };
    Some(Line {
        text,
        reasoning: reasoning.then_some("Reasoning"),
        from,
        label,
        time: message
            .created_at_ms
            .map(|at| clock_seconds(at, zone))
            .unwrap_or_else(|| "—".into()),
        tone,
        opens,
        speed: counts.and_then(|row| step_speed::compact(row.service_tiers())),
        figures: counts
            .filter(|row| row.reported_usage())
            .map(compact_figures),
        reply,
        at: message.created_at_ms,
    })
}

/// [`line`] for a step of a run's transcript opened from Analytics' Runs,
/// whose list names who sent every step. Where the line names nobody, the
/// system's instructions read as from "System" and the model's own reply
/// as from "Model"; the person, a module and a notice's sender keep the
/// names [`line`] gives them. Every other step log names neither.
pub fn run_line(
    messages: &[Message],
    at: usize,
    in_turn: bool,
    counts: Option<&Step>,
    zone: Zone,
) -> Option<Line> {
    let mut line = line(messages, at, in_turn, counts, zone)?;
    let from = match &messages[at].role {
        _ if line.from.is_some() => None,
        Role::Other(role) if role == "system" => Some("System"),
        Role::Assistant => Some("Model"),
        _ => None,
    };
    if let Some(from) = from {
        line.label = format!("{from} \u{b7} {}", line.label);
        line.from = Some(from.into());
    }
    Some(line)
}

fn words(text: &str) -> String {
    text.split_whitespace()
        .take(18)
        .collect::<Vec<_>>()
        .join(" ")
}

fn summary(message: &Message) -> Summary {
    // The sentences a host puts around a message the person sent while the
    // agent worked don't make that message a notice: its line names the
    // person and starts with their words. The opened step still shows the
    // host's sentences, as the model read them.
    let injected = message.parts.iter().find_map(Part::chat_notice_text);
    let text = message
        .parts
        .iter()
        .filter_map(|p| {
            if let Part::Text(t) = p {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let notice = message
        .marks
        .notice
        .as_ref()
        .map(|n| n.sender.as_str())
        .or_else(|| message.marks.sent_by.as_ref().map(|s| s.module.as_str()));
    // A notice is a step's input like the person's words, and its line
    // starts with its words as the model read them, not a title made of them.
    if notice.is_some() || injected.is_some() {
        return Summary {
            text: words(injected.unwrap_or(&text)),
            reasoning: false,
            from: Some(
                notice
                    .map(crate::wire::notices::sender_words)
                    .unwrap_or_else(|| "Notice".into()),
            ),
        };
    }
    let user = message.role == Role::User && message.marks.speaks_for.is_none();
    let tools = tool_names(message);
    let files = message
        .parts
        .iter()
        .filter(|p| matches!(p, Part::File { .. }))
        .count();
    let text = if user && text.trim().is_empty() && files > 0 {
        format!("message with {files} files")
    } else if !user && !tools.is_empty() {
        tools
    } else {
        words(&text)
    };
    Summary {
        text,
        reasoning: message
            .parts
            .iter()
            .any(|p| matches!(p, Part::Reasoning { .. })),
        from: user.then(|| "You".into()),
    }
}

/// The step's calls by tool name, in the order the model made them, with a
/// name called more than once counted: `bash(×3), edit, ctx_reduce`. A
/// line holds names only; what each call was given is in the step's details.
fn tool_names(message: &Message) -> String {
    let mut names: Vec<(&str, usize)> = Vec::new();
    for part in &message.parts {
        let Part::Tool { tool, .. } = part else {
            continue;
        };
        match names.iter_mut().find(|(name, _)| name == tool) {
            Some((_, count)) => *count += 1,
            None => names.push((tool, 1)),
        }
    }
    names
        .into_iter()
        .map(|(name, count)| match count {
            1 => name.to_string(),
            n => format!("{name}(×{n})"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A call's input or output laid out to read: indented when it is JSON, else
/// as written. Only the spacing between JSON's parts changes; nothing is
/// picked out of it or reworded, since the step log shows exactly what the
/// model sent and was given. The chat is where a call is drawn for reading.
pub fn laid_out(raw: &str) -> (String, bool) {
    match serde_json::from_str::<Value>(raw) {
        Ok(value) => (
            serde_json::to_string_pretty(&value).expect("JSON encodes"),
            true,
        ),
        Err(_) => (raw.to_string(), false),
    }
}

#[derive(Debug, PartialEq)]
pub struct Output {
    pub text: String,
    pub json: bool,
    pub lines: usize,
    pub more: Option<String>,
}
/// Format and cap a preview, or show the entire block when expanded.
pub fn output(raw: &str, expanded: bool, size: Option<u64>) -> Output {
    let (formatted, json) = laid_out(raw);
    let lines = formatted.lines().count();
    let more = (lines > PREVIEW_LINES && !expanded).then(|| {
        format!(
            "Show all {lines} lines · {}",
            crate::sizes::size(size.unwrap_or(raw.len() as u64))
        )
    });
    let text = if more.is_some() {
        formatted
            .lines()
            .take(PREVIEW_LINES)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        formatted
    };
    Output {
        text,
        json,
        lines,
        more,
    }
}

fn cache_fare(row: &Step) -> Fared {
    let health = row.health;
    let share = row
        .cache_read()
        .filter(|_| row.prompt > 0 && !matches!(health, Health::ColdStart | Health::Unknown))
        .map(|read| read as f64 / row.prompt as f64);
    Fared::of(matches!(health, Health::Bust | Health::FullBust), share)
}

fn verdict_words(fare: Fared) -> &'static str {
    match fare {
        Fared::Hit => "Stable",
        Fared::Part => "Partial",
        Fared::Bust => "Bust",
        Fared::Unjudged => "Cannot be judged",
    }
}

fn cache_words(health: Health, fare: Fared) -> String {
    let verdict = verdict_words(fare);
    // A step whose verdict is unknown can't be judged either: say it once.
    if verdict == health.label() {
        verdict.into()
    } else {
        format!("{verdict} · {}", health.label())
    }
}

fn share(n: Option<u64>, total: u64) -> String {
    let Some(n) = n.filter(|_| total > 0) else {
        return "—".into();
    };
    crate::model::cache_percent(n as f64 / total as f64)
}

fn count(n: Option<u64>) -> String {
    n.map_or_else(|| "—".into(), |n| number(n as f64))
}

fn finish(reason: Option<&str>) -> String {
    use crate::panes::work::Phase;
    match reason {
        Some("tool_use" | "tool_calls" | "tool-calls") => "Finished with tool calls".into(),
        Some("stop" | "end_turn") => "Finished".into(),
        Some("length" | "max_tokens") => "Stopped at the output limit".into(),
        Some(other) => match Phase::of(other) {
            Phase::Done => "Finished".into(),
            Phase::Failed => "Failed".into(),
            Phase::Stopped => "Stopped".into(),
            _ => other.into(),
        },
        None => "Finish reason not reported".into(),
    }
}

/// The tokens and cache read that fit on a closed row.
pub struct CompactFigures {
    pub tokens: String,
    pub tokens_label: String,
    pub cache_tip: String,
    pub fare: Fared,
}

fn compact_figures(row: &Step) -> CompactFigures {
    let fare = cache_fare(row);
    let sent = tokens(row.prompt as f64);
    let sent_estimated = row.estimated(Count::Prompt);
    let got = row
        .output()
        .map_or_else(|| "—".into(), |n| tokens(n as f64));
    let got_estimated = row.estimated(Count::Output);
    // The share read is built on the cache read and the prompt both.
    let read_estimated =
        row.cache_read().is_some() && (sent_estimated || row.estimated(Count::CacheRead));
    CompactFigures {
        // The arrows are tokens sent to the model and tokens it wrote back;
        // a screen reader says so in words.
        tokens: format!(
            "↑ {}  ↓ {}",
            approx_short(sent_estimated, sent.clone()),
            approx_short(got_estimated, got.clone())
        ),
        tokens_label: format!(
            "{} in, {} out",
            approx_words(sent_estimated, sent),
            approx_words(got_estimated, got)
        ),
        cache_tip: format!(
            "Cache {}: {} read from cache",
            verdict_words(fare).to_lowercase(),
            approx_words(read_estimated, share(row.cache_read(), row.prompt))
        ),
        fare,
    }
}

/// A table row, keeping a missing quantity distinct from a reported zero.
pub struct Figure {
    pub label: &'static str,
    pub value: Option<u64>,
    pub count: String,
    pub note: String,
}

/// The figures shown before the parts of an opened step.
pub struct Metrics {
    pub model: String,
    pub finish: String,
    /// Fractions of the prompt, in order: read, written, not cached.
    pub bar: [Option<f32>; 3],
    pub table: Vec<Figure>,
    pub fare: Fared,
    pub cache_label: &'static str,
    pub cache: String,
    /// What the estimated counts were estimated from, one sentence for the
    /// input and one for the output: none when every count is unmarked.
    pub estimates: Vec<&'static str>,
}

const INPUT_ESTIMATED: &str = "Input estimated from the request that was sent.";
const OUTPUT_ESTIMATED: &str = "Output estimated from what streamed before the reply stopped.";

fn metrics(row: &Step) -> Metrics {
    let prompt_estimated = row.estimated(Count::Prompt);
    let mut table = Vec::new();
    let mut push = |label, value, estimated, note| {
        table.push(Figure {
            label,
            value,
            count: approx_words(estimated, count(value)),
            note,
        });
    };
    push(
        "Prompt total",
        Some(row.prompt),
        prompt_estimated,
        String::new(),
    );
    // A part of the prompt, with its share of it. A missing part's dash
    // isn't said twice, and a share built on an estimate is left out.
    let mut part = |label, value: Option<u64>, of: Count| {
        let estimated = row.estimated(of);
        let note = if value.is_none() || estimated || prompt_estimated {
            String::new()
        } else {
            share(value, row.prompt)
        };
        push(label, value, estimated, note);
    };
    part("Read from cache", row.cache_read(), Count::CacheRead);
    part("Written to cache", row.cache_write(), Count::CacheWrite);
    if row.cache_write_5m().is_some() || row.cache_write_1h().is_some() {
        part("    5 minutes", row.cache_write_5m(), Count::CacheWrite5m);
        part("    1 hour", row.cache_write_1h(), Count::CacheWrite1h);
    }
    part("Not cached", row.input(), Count::Input);
    push(
        "Output",
        row.output(),
        row.estimated(Count::Output),
        row.reasoning().map_or_else(
            || "reasoning not reported".into(),
            |n| {
                let n = approx_words(row.estimated(Count::Reasoning), number(n as f64));
                format!("reasoning {n}")
            },
        ),
    );
    let marked = |counts: &[Count]| counts.iter().any(|count| row.estimated(*count));
    let estimates = [
        (
            marked(&[Count::Prompt, Count::CacheWrite5m, Count::CacheWrite1h]),
            INPUT_ESTIMATED,
        ),
        (marked(&[Count::Output, Count::Reasoning]), OUTPUT_ESTIMATED),
    ]
    .into_iter()
    .filter_map(|(marked, sentence)| marked.then_some(sentence))
    .collect();
    let fare = cache_fare(row);
    Metrics {
        model: format!(
            "{} · {}",
            row.provider().unwrap_or("—"),
            row.model().unwrap_or("—")
        ),
        finish: finish(row.finish()),
        bar: [row.cache_read(), row.cache_write(), row.input()].map(|n| {
            n.filter(|_| row.prompt > 0)
                .map(|n| (n as f32 / row.prompt as f32).min(1.))
        }),
        table,
        fare,
        cache_label: "Cache",
        cache: cache_words(row.health, fare),
        estimates,
    }
}

/// A file carried by a message or returned by a call, ready to name and draw.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownFile {
    pub name: String,
    pub mime: Option<String>,
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ShownFile {
    pub fn is_image(&self) -> bool {
        self.mime
            .as_deref()
            .is_some_and(|m| m.starts_with("image/"))
    }
}

pub enum OpenedStep {
    RunnerWritten(String),
    Message(Box<MessageDetails>),
}

pub struct MessageDetails {
    pub id: String,
    pub ordinal: String,
    pub counts: Option<DetailCounts>,
    pub speed: Option<step_speed::Fact>,
    /// A status line and, when the host supplied one, its reason.
    pub status: Option<(String, Option<String>)>,
    pub parts: Vec<ShownPart>,
    pub files: Vec<ShownFile>,
}

pub enum DetailCounts {
    Reported(Metrics),
    Missing(&'static str),
}

pub struct ShownPart {
    /// The position in the message, including parts drawn as attachments.
    pub index: usize,
    pub card: PartCard,
}

pub enum PartCard {
    Text {
        title: &'static str,
        body: Output,
        lines: Option<Vec<String>>,
    },
    Quiet {
        title: &'static str,
        text: String,
    },
    Call(Box<Call>),
}

pub struct Call {
    pub tool: String,
    /// The id the model gave the call.
    call_id: Option<Box<str>>,
    /// How long it took, or a dash.
    pub took: String,
    pub size: String,
    /// When it began, in Unix milliseconds, while it runs ([`follow_calls`]).
    pub running_since: Option<i64>,
    /// What the command in the background is called that it is about
    /// ([`follow_calls`]).
    pub about: Option<String>,
    pub input_label: &'static str,
    pub arguments_note: Option<&'static str>,
    pub input: Result<(String, bool), &'static str>,
    pub output: Option<(&'static str, Output)>,
    /// What stands in the output's place where only the copy of the call
    /// that the chat holds is shown and leaves it out ([`held_details`]).
    pub output_unloaded: Option<(&'static str, &'static str)>,
    pub failed: bool,
    pub files: Vec<ShownFile>,
}

/// How long a call took: to the hundredth below a minute, and above it in the
/// words that count while it runs.
fn took_words(ms: u64) -> String {
    if ms < 60_000 {
        return format!("{:.2} s", ms as f64 / 1000.);
    }
    alfonso_chat::rows::fold::lasted(
        i64::try_from(ms).unwrap_or(i64::MAX),
        sentences::Language::English,
    )
}

impl Call {
    /// How long it took and how much came back.
    pub fn figures(&self) -> String {
        format!("{} · {}", self.took, self.size)
    }
}

/// Says on the cards of step `id` which of its calls still run, and which
/// commands they are about, as the chat's list has them in `messages`. The
/// step itself, which can be a copy read earlier, knows neither.
pub fn follow_calls(opened: &mut OpenedStep, messages: &Messages, id: &str) {
    let OpenedStep::Message(step) = opened else {
        return;
    };
    let cards = step.parts.iter_mut();
    let mut cards: Vec<&mut Call> = cards
        .filter_map(|part| match &mut part.card {
            PartCard::Call(call) => Some(&mut **call),
            _ => None,
        })
        .collect();
    if cards.is_empty() {
        return;
    }
    for call in messages
        .calls()
        .filter(|call| call.message.message_id == id)
    {
        let Part::Tool {
            tool,
            call_id: Some(call_id),
            arguments,
            started_at_ms,
            ..
        } = call.part
        else {
            continue;
        };
        let mut same = cards.iter_mut();
        let Some(card) = same.find(|card| card.call_id.as_ref() == Some(call_id)) else {
            continue;
        };
        let began = started_at_ms.and_then(|at| i64::try_from(at).ok());
        card.running_since = began.filter(|_| call.runs);
        let about = messages.command_of(tool, arguments.as_deref().unwrap_or_default());
        card.about = about.map(str::to_owned);
    }
}

fn exact_status(read: Option<&ExactRead>) -> Option<(String, Option<String>)> {
    match read {
        Some(ExactRead::Reading) => Some(("Reading the full call…".into(), None)),
        Some(ExactRead::Answer(Err(reason))) => Some((reason.clone(), None)),
        Some(ExactRead::Answer(Ok(answer))) if answer.unavailable.is_some() => Some((
            "The full call isn’t available yet.".into(),
            answer.unavailable.clone(),
        )),
        _ => None,
    }
}

/// What an opened step shows. Use the whole read when the host has it, else
/// use the page's copy. The step log shows every step whole, in order and
/// verbatim as written: it never summarizes a step or invents a title for it.
/// Its line may name tools and counts, but opening it shows exactly what the
/// model was sent and what it wrote. Each preview can be opened whole.
pub fn details(
    page: &Message,
    line: &Line,
    counts: Option<&Step>,
    exact: Option<&ExactRead>,
    expanded: impl Fn(usize) -> bool,
) -> Option<OpenedStep> {
    match &line.reply {
        Some(StepReply::Failed(_)) => return None,
        Some(StepReply::RunnerWritten { detail, .. }) => {
            return Some(OpenedStep::RunnerWritten(detail.clone()));
        }
        None => {}
    }
    let message = match exact {
        Some(ExactRead::Answer(Ok(answer))) if answer.unavailable.is_none() => &answer.message,
        _ => page,
    };
    let status = if has_tools(message) {
        exact_status(exact)
    } else {
        None
    };
    // The person's words and a notice are what a step was given, so only the
    // Alfonso's own messages have counts to miss.
    let speed = counts.and_then(|row| step_speed::fact(row.service_tiers()));
    let counts = match counts.filter(|row| row.reported_usage()) {
        Some(row) => Some(DetailCounts::Reported(metrics(row))),
        None if page.role == Role::Assistant => {
            Some(DetailCounts::Missing("No token counts for this step."))
        }
        None => None,
    };
    let mut parts = Vec::new();
    let mut files = Vec::new();
    for (index, part) in message.parts.iter().enumerate() {
        // Message attachments draw together below the cards, in their own
        // order. Files returned by a call stay with that call's output.
        if let Part::File {
            name,
            mime,
            bytes,
            sha256,
            width,
            height,
            ..
        } = part
        {
            files.push(ShownFile {
                name: name.clone().unwrap_or_else(|| {
                    chat_file_name(mime.as_deref(), sentences::Language::English)
                }),
                mime: mime.clone(),
                bytes: *bytes,
                sha256: sha256.clone(),
                width: *width,
                height: *height,
            });
        } else if let Some(card) = shown_part(part, expanded(index)) {
            parts.push(ShownPart { index, card });
        }
    }
    Some(OpenedStep::Message(Box::new(MessageDetails {
        id: page.message_id.clone(),
        ordinal: page
            .ordinal
            .map_or_else(|| "message —".into(), |n| format!("message {n}")),
        counts,
        speed,
        status,
        parts,
        files,
    })))
}

/// The label over what a call gave back.
const OUTPUT: &str = "Output";

/// Said where a step is shown from the chat's own copy alone, in place of
/// what that copy leaves out.
pub const OUTPUT_NOT_LOADED: &str = "The output isn\u{2019}t loaded here.";
pub const COUNTS_NOT_LOADED: &str = "Token counts aren\u{2019}t loaded here.";

/// [`details`] of a step of a quick session. The app reads no token counts for
/// one, so they are said to be not loaded, as they may well exist. `exact` is the
/// read of the message on its own, once it was asked for. Until then the same is
/// said of each output that the chat's copy leaves out.
pub fn held_details(
    page: &Message,
    line: &Line,
    exact: Option<&ExactRead>,
    expanded: impl Fn(usize) -> bool,
) -> Option<OpenedStep> {
    let mut opened = details(page, line, None, exact, expanded)?;
    if let OpenedStep::Message(message) = &mut opened {
        if let Some(DetailCounts::Missing(words)) = &mut message.counts {
            *words = COUNTS_NOT_LOADED;
        }
        // While it is read, and once it was, the read says how it stands.
        if exact.is_some() {
            return Some(opened);
        }
        for shown in &mut message.parts {
            if let PartCard::Call(call) = &mut shown.card
                && leaves_output_out(&page.parts[shown.index])
            {
                call.output_unloaded = Some((OUTPUT, OUTPUT_NOT_LOADED));
            }
        }
    }
    Some(opened)
}

/// Whether `part` is a call that ended with an answer this copy doesn't
/// carry. An output known to be empty is not missing; one of a size nobody
/// gave may be.
fn leaves_output_out(part: &Part) -> bool {
    let Part::Tool {
        content,
        output_bytes,
        status,
        is_error,
        finished_at_ms,
        unanswered,
        ..
    } = part
    else {
        return false;
    };
    let ended = finished_at_ms.is_some()
        || is_error.is_some()
        || matches!(status.as_deref(), Some("completed" | "error"));
    content.is_none() && unanswered.is_none() && ended && *output_bytes != Some(0)
}

fn shown_part(part: &Part, expanded: bool) -> Option<PartCard> {
    let quiet = |title, text| PartCard::Quiet { title, text };
    let text = |title, raw, lines| PartCard::Text {
        title,
        body: output(raw, expanded, None),
        lines,
    };
    Some(match part {
        Part::Tool {
            tool,
            call_id,
            arguments,
            content,
            media,
            arguments_truncated,
            output_bytes,
            started_at_ms,
            finished_at_ms,
            is_error,
            status,
            ..
        } => {
            let took = started_at_ms
                .zip(*finished_at_ms)
                .and_then(|(start, end)| end.checked_sub(start))
                .map_or_else(|| "—".into(), took_words);
            let size = output_bytes.map_or_else(|| "—".into(), crate::sizes::size);
            PartCard::Call(Box::new(Call {
                tool: tool.clone(),
                call_id: call_id.clone(),
                took,
                size,
                running_since: None,
                about: None,
                input_label: "Input",
                arguments_note: arguments_truncated.then_some("Arguments were cut short"),
                input: arguments
                    .as_deref()
                    .map(laid_out)
                    .ok_or("Arguments not reported"),
                output: content
                    .as_deref()
                    .map(|raw| (OUTPUT, output(raw, expanded, *output_bytes))),
                output_unloaded: None,
                failed: *is_error == Some(true) || status.as_deref() == Some("error"),
                // The files the call returned beside its text, such as a screenshot.
                files: media
                    .iter()
                    .map(|file| ShownFile {
                        name: chat_file_name(file.mime.as_deref(), sentences::Language::English),
                        mime: file.mime.clone(),
                        bytes: file.bytes,
                        sha256: file.sha256.clone(),
                        width: file.width,
                        height: file.height,
                    })
                    .collect(),
            }))
        }
        Part::File { .. } => return None,
        Part::Reasoning { text: raw, .. } if raw.trim().is_empty() => {
            quiet("Reasoning", "The provider didn’t give its text.".into())
        }
        Part::Reasoning { text: raw, .. } => text("Reasoning", raw, None),
        Part::Text(raw) | Part::Injected { text: raw, .. } => text("Text", raw, None),
        Part::ClosingOnly => return None,
        // The host kept only which note it was, not its words.
        Part::HostNote(note) => quiet("Host note", note.words(sentences::Language::English)),
        // What the agent said with `say`: its text as written, then what it
        // answers and carries, each on a line of its own.
        Part::Message(said) => {
            let mut lines = Vec::new();
            if let Some(reply) = &said.reply_to {
                lines.push(match &reply.quote {
                    Some(quote) => format!(
                        "Answers {}, quoting \u{201c}{quote}\u{201d}",
                        reply.message_id
                    ),
                    None => format!("Answers {}", reply.message_id),
                });
            }
            for media in &said.media {
                let named = [&media.name, &media.title, &media.url, &media.artifact]
                    .into_iter()
                    .flatten()
                    .next()
                    .cloned()
                    .unwrap_or_default();
                lines.push(format!("{}: {named}", media.kind));
            }
            if let Some(level) = &said.level {
                lines.push(format!("Level: {level}"));
            }
            text("Message", &said.text, Some(lines))
        }
        Part::Unreadable => quiet("Unreadable", "Its stored data couldn’t be read.".into()),
        Part::Other(kind) => quiet(
            "Not shown",
            format!("A part of type “{kind}”, which this app doesn’t show yet."),
        ),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Syntax {
    Key,
    String,
    Number,
    Boolean,
}

/// The colours of JSON text: its keys, strings, numbers and words.
pub fn syntax(text: &str) -> Vec<(Range<usize>, Syntax)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' => i = (i + 2).min(bytes.len()),
                    b'"' => {
                        i += 1;
                        break;
                    }
                    _ => i += 1,
                }
            }
            let next = bytes[i..].iter().find(|b| !b.is_ascii_whitespace());
            spans.push((
                start..i,
                if next == Some(&b':') {
                    Syntax::Key
                } else {
                    Syntax::String
                },
            ));
        } else if bytes[i] == b'-' || bytes[i].is_ascii_digit() {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || b".eE+-".contains(&bytes[i])) {
                i += 1;
            }
            spans.push((start..i, Syntax::Number));
        } else if bytes[i].is_ascii_alphabetic() {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            spans.push((start..i, Syntax::Boolean));
        } else {
            i += 1;
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use cortexkit_usage_steps::{StepRow, StepSource};
    use serde_json::json;

    fn message(role: &str, parts: Value) -> Message {
        serde_json::from_value(json!({"messageId":"msg_one", "ordinal":1, "role":role, "parts":parts, "createdAtMs":1000})).unwrap()
    }

    #[test]
    fn a_runs_steps_name_the_system_and_the_model_and_keep_every_other_sender() {
        let text = json!([{"type": "text", "text": "Check each fact."}]);
        let mut module = message("user", text.clone());
        module.marks.sent_by = Some(crate::wire::transcript::SentBy {
            module: "magic-context".into(),
        });
        let messages = [
            message("system", text.clone()),
            module,
            message("assistant", text.clone()),
            message("user", text.clone()),
        ];
        type LineOf = fn(&[Message], usize, bool, Option<&Step>, Zone) -> Option<Line>;
        let senders = |line: LineOf| {
            (0..messages.len())
                .map(|at| line(&messages, at, false, None, Zone::Utc).unwrap().from)
                .collect::<Vec<_>>()
        };
        let module = crate::wire::notices::sender_words("magic-context");
        assert_eq!(
            senders(run_line),
            [
                Some("System".to_owned()),
                Some(module.clone()),
                Some("Model".to_owned()),
                Some("You".to_owned())
            ]
        );
        // Every other step log names neither the system nor the model.
        assert_eq!(
            senders(line),
            [None, Some(module), None, Some("You".to_owned())]
        );
        let shown = run_line(&messages, 0, false, None, Zone::Utc).unwrap();
        assert_eq!(shown.label, "System \u{b7} Check each fact.");
    }

    /// A step shown from the chat's own copy alone says what that copy leaves
    /// out isn't loaded: the output of a call that ended and may have one,
    /// and the counts of a step the session wrote. A call still running, one
    /// that ended without an answer and one known to have given nothing back
    /// have no output to load.
    #[test]
    fn a_held_step_marks_what_the_chats_copy_leaves_out_as_not_loaded() {
        let call = |fields: Value| {
            let mut call = json!({"type": "tool", "tool": "bash", "arguments": "{}"});
            call.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            call
        };
        let page = message(
            "assistant",
            json!([
                call(json!({"status": "completed", "outputBytes": 21})),
                call(json!({"isError": false})),
                call(json!({"startedAtMs": 1, "finishedAtMs": 3, "outputBytes": 0})),
                call(json!({"startedAtMs": 1})),
                call(json!({"finishedAtMs": 3, "unanswered": "interrupted"})),
            ]),
        );
        let line = line(std::slice::from_ref(&page), 0, false, None, Zone::Utc).unwrap();
        let Some(OpenedStep::Message(held)) = held_details(&page, &line, None, |_| false) else {
            panic!()
        };
        let marks: Vec<_> = held
            .parts
            .iter()
            .map(|shown| match &shown.card {
                PartCard::Call(call) => call.output_unloaded.map(|(_, words)| words),
                _ => panic!(),
            })
            .collect();
        let unloaded = Some(OUTPUT_NOT_LOADED);
        assert_eq!(marks, [unloaded, unloaded, None, None, None]);
        assert!(held.status.is_none(), "nothing is being read for it");
        assert!(
            matches!(held.counts, Some(DetailCounts::Missing(words)) if words == COUNTS_NOT_LOADED)
        );
        // Once the calls are asked for, the read says how it stands.
        let asked = held_details(&page, &line, Some(&ExactRead::Reading), |_| false);
        let Some(OpenedStep::Message(asked)) = asked else {
            panic!()
        };
        assert!(asked.status.is_some());
        assert!(asked.parts.iter().all(|shown| match &shown.card {
            PartCard::Call(call) => call.output_unloaded.is_none(),
            _ => panic!(),
        }));
        // The ordinary dialog asks for both, and marks neither.
        let Some(OpenedStep::Message(asked)) = details(&page, &line, None, None, |_| false) else {
            panic!()
        };
        assert!(asked.parts.iter().all(|shown| matches!(&shown.card,
            PartCard::Call(call) if call.output_unloaded.is_none())));
        assert!(
            matches!(asked.counts, Some(DetailCounts::Missing(words)) if words != COUNTS_NOT_LOADED)
        );
        // What the person wrote has no counts to load.
        let written = message("user", json!([{"type": "text", "text": "Go on."}]));
        let line = super::line(std::slice::from_ref(&written), 0, false, None, Zone::Utc).unwrap();
        let Some(OpenedStep::Message(held)) = held_details(&written, &line, None, |_| false) else {
            panic!()
        };
        assert!(held.counts.is_none());
    }

    /// Pi serves each tool result as a message of its own with no parts, as
    /// recorded on a live Pi chat; its call is on the assistant message before.
    #[test]
    fn step_log_leaves_out_tool_result_messages_and_keeps_chat_positions() {
        let call = message(
            "assistant",
            json!([{"type":"tool", "tool":"bash", "callId":"c1", "arguments":"{}", "partIndex":0, "partKey":"0"}]),
        );
        let result = message("tool", json!([]));
        let reply = message(
            "assistant",
            json!([{"type":"text", "text":"Done.", "partIndex":0, "partKey":"0"}]),
        );
        let person = message(
            "user",
            json!([{"type":"text", "text":"Thanks", "partIndex":0, "partKey":"0"}]),
        );
        let chat = [call, result.clone(), result, reply, person];
        let rows: Vec<usize> = steps_of(&chat).map(|(at, _)| at).collect();
        assert_eq!(rows, [0, 3, 4]);
    }

    /// A step's row shows its time alone, so a line names each day the log
    /// runs over: over the first step of a day other than the step's above,
    /// and over the log's first step only when that isn't today's.
    #[test]
    fn a_day_line_stands_over_each_new_day_and_a_lone_step_says_its_day() {
        let zone = Zone::Utc;
        let at = |y, m, d, h| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, 26, 5)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let now = at(2026, 12, 4, 18);
        let written = |ms: Option<i64>, role: &str| {
            let mut step = message(
                role,
                json!([{"type":"text", "text":"Hi", "partIndex":0, "partKey":"0"}]),
            );
            step.created_at_ms = ms;
            step
        };
        let chat = [
            written(Some(at(2025, 11, 12, 9)), "user"),
            written(Some(at(2025, 11, 12, 10)), "assistant"),
            // A tool result is no step, so its day starts no line.
            written(Some(at(2026, 11, 13, 9)), "tool"),
            written(None, "assistant"),
            written(Some(at(2026, 12, 3, 9)), "assistant"),
            written(Some(at(2026, 12, 4, 9)), "user"),
            written(Some(at(2026, 12, 4, 10)), "assistant"),
        ];
        let lines: Vec<_> = steps_of(&chat)
            .map(|(index, _)| day_line(&chat, index, now, zone))
            .collect();
        assert_eq!(
            lines,
            [
                Some("12 Nov 2025".into()),
                None,
                None,
                Some("Yesterday".into()),
                Some("Today".into()),
                None,
            ]
        );
        assert_eq!(
            day_line(&chat[5..], 0, now, zone),
            None,
            "a log of today alone has no line"
        );
        let step = |index| line(&chat, index, false, None, zone).unwrap();
        assert_eq!(step(0).time, "09:26:05");
        assert_eq!(step(0).dated(now, zone), "12 Nov 2025 09:26:05");
        assert_eq!(step(4).dated(now, zone), "3 Dec 09:26:05");
        assert_eq!(step(6).dated(now, zone), "10:26:05");
        assert_eq!(step(3).dated(now, zone), "—");
    }

    /// Pi stores a reply whose stream came back empty as an assistant
    /// message with nothing in it; the log names it as a failed reply. The
    /// newest such message is a reply still being written while the chat is
    /// in its turn.
    #[test]
    fn an_empty_reply_reads_as_failed_once_written() {
        let call = message(
            "assistant",
            json!([{"type":"tool", "tool":"bash", "callId":"c1", "arguments":"{}", "partIndex":0, "partKey":"0"}]),
        );
        let result = message("tool", json!([]));
        let empty = message("assistant", json!([]));
        let notice = message(
            "user",
            json!([{"type":"injected", "text":"<system-reminder>\nInbox: 1 notice.", "partIndex":0, "partKey":"0"}]),
        );
        let chat = [call, result, empty.clone(), notice];
        let failed = Some(StepReply::Failed("Failed, no reply".into()));
        assert_eq!(
            step_reply(&chat, 2, true, sentences::Language::English),
            failed,
            "a later message shows it ended"
        );
        assert_eq!(
            step_reply(&chat, 0, false, sentences::Language::English),
            None,
            "a reply with a call"
        );
        assert_eq!(
            step_reply(&chat, 1, false, sentences::Language::English),
            None,
            "a tool result is not a reply"
        );
        let newest = [chat[0].clone(), empty];
        assert_eq!(
            step_reply(&newest, 1, true, sentences::Language::English),
            None,
            "still being written"
        );
        assert_eq!(
            step_reply(&newest, 1, false, sentences::Language::English),
            failed,
            "the turn ended with it"
        );
    }

    /// A recorded OpenCode 1 failure carries the error its host stored.
    /// The log gives that reason even when the failed reply is the newest
    /// message of a turn.
    #[test]
    fn a_reply_its_host_marked_failed_says_why() {
        let recorded: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/phone-reader/opencode-failed-assistant.json"
        ))
        .unwrap();
        let served = serde_json::to_vec(&json!({ "result": recorded })).unwrap();
        let page = crate::wire::transcript::page_messages(&served);
        let at = page
            .iter()
            .position(|m| m.message_id == "failed-assistant-4")
            .unwrap();
        let newest = [page[at].clone()];
        assert_eq!(
            step_reply(&newest, 0, true, sentences::Language::English),
            Some(StepReply::Failed(
                "Failed: The model\u{2019}s provider needs signing in again.".into(),
            ))
        );
    }

    #[test]
    fn step_log_summarises_reasoning_tools_people_and_notices() {
        let agent = message(
            "assistant",
            json!([
                {"type":"reasoning", "text":""},
                {"type":"tool", "tool":"read", "arguments":{"path":"src/panes/transcript.rs"}},
                {"type":"tool", "tool":"bash", "arguments":{"command":"cargo check"}}
            ]),
        );
        // A step's line names its calls' tools and nothing they were given.
        assert_eq!(
            summary(&agent),
            Summary {
                text: "read, bash".into(),
                reasoning: true,
                from: None
            }
        );
        // A tool called again is counted at its first place, not repeated.
        let mut more = agent.clone();
        for tool in ["bash", "status", "bash"] {
            more.parts
                .push(serde_json::from_value(json!({"type":"tool", "tool":tool})).unwrap());
        }
        assert_eq!(summary(&more).text, "read, bash(×3), status");
        let person = message(
            "user",
            json!([{"type":"text", "text":"Please check the tests\nand fix the bug"}]),
        );
        assert_eq!(
            summary(&person),
            Summary {
                text: "Please check the tests and fix the bug".into(),
                reasoning: false,
                from: Some("You".into())
            }
        );
        let files = message(
            "user",
            json!([{"type":"file", "filename":"a.png"},{"type":"file", "filename":"b.png"}]),
        );
        assert_eq!(summary(&files).text, "message with 2 files");
        let mut peer = person.clone();
        peer.marks.speaks_for = Some(crate::wire::transcript::SpeaksFor {
            agent_id: "another-agent".into(),
        });
        assert!(
            summary(&peer).from.is_none(),
            "another Fonso's words are not the person's own"
        );
        let mut notice = message(
            "user",
            json!([{"type":"injected", "text":"<system-reminder>\nContext reduced\nMore details"}]),
        );
        notice.marks.notice = Some(crate::wire::transcript::NoticeMark {
            sender: "magic-context".into(),
            delivered_as: None,
        });
        assert_eq!(
            summary(&notice),
            Summary {
                text: "<system-reminder> Context reduced More details".into(),
                reasoning: false,
                from: Some("Context and Memory Manager".into())
            }
        );
        let reply = message(
            "assistant",
            json!([{"type":"text", "text":"The tests now pass."}]),
        );
        assert_eq!(summary(&reply).text, "The tests now pass.");
        // A recorded page of messages sent to a Claude Code agent while it
        // worked: the host's sentences sit before and after the person's words.
        let framed = crate::wire::transcript::page_messages(include_bytes!(
            "../../../fixtures/phone-reader-host-frames-v2/01-newest-page.json"
        ));
        assert_eq!(
            summary(&framed[0]),
            Summary {
                text: "please also check the logs".into(),
                reasoning: false,
                from: Some("You".into())
            }
        );
        assert_eq!(
            summary(&framed[7]),
            Summary {
                text: "Try the blue dial. Leave the brass latch open.".into(),
                reasoning: false,
                from: Some("You".into()),
            }
        );
    }

    #[test]
    fn step_log_joins_only_session_and_message_identity() {
        let mut reply: cortexkit_usage_steps::ReadReply = serde_json::from_str(include_str!(
            "../../../fixtures/usage-steps-v1/reply-page.json"
        ))
        .unwrap();
        reply.rows.truncate(2);
        let key: Key = ("opencode2".into(), "ses_chat".into());
        assert!(reply.rows.iter().all(|row| row.message_id.is_none()));
        reply.rows[0].session = "ses_chat".into();
        reply.rows[0].step_ref = "msg_one".into();
        reply.rows[0].input = Some(4);
        reply.rows[0].cache_read = Some(458_768);
        reply.rows[0].cache_write = Some(2_611);
        reply.rows[0].output = Some(799);
        reply.rows[0].prompt = 461_383;
        reply.rows[1].session = "ses_chat".into();
        reply.rows[1].harness = "opencode".into();
        reply.rows[1].step_ref = "attempt_0123".into();
        let rows: Vec<_> = reply.rows.into_iter().map(Step::test_row).collect();
        let matching = joined(&rows, &key);
        let counts = matching.get(&(key.clone(), "msg_one".into())).unwrap();
        assert_eq!(
            (
                counts.input(),
                counts.cache_read(),
                counts.cache_write(),
                counts.output(),
                counts.prompt
            ),
            (Some(4), Some(458_768), Some(2_611), Some(799), 461_383)
        );
        assert!(
            !matching.contains_key(&(key.clone(), "msg_worker".into())),
            "an attempt id is not a message id"
        );
        assert!(joined(&rows, &(key.0.clone(), "different_session".into())).is_empty());
        assert!(joined(&rows, &("pi".into(), key.1.clone())).is_empty());
        assert_eq!(matching.len(), 2);
    }

    fn usage_row(harness: &str, session: &str, step: &str, message: Option<&str>) -> StepRow {
        serde_json::from_value(json!({
            "cursor":"c1", "harness":harness, "session":session,
            "step_ref":step, "message_id":message, "source":"file",
            "occurred_at_ms":1_794_339_624_594u64, "prompt":321, "output":54,
            "verdict":"unknown", "prompt_dropped":false
        }))
        .unwrap()
    }

    #[test]
    fn step_log_prefers_message_ids_and_recorded_copies() {
        let key: Key = ("opencode2".into(), "ses_chat".into());
        for recorded_first in [true, false] {
            let mut rows = Vec::new();
            let recorded = usage_row("opencode", &key.1, "recorded-step", Some("msg_one"));
            let mut runner = usage_row("opencode2", &key.1, "recorded-step", None);
            runner.source = StepSource::Runner;
            runner.prompt = 999;
            for row in if recorded_first {
                [recorded, runner]
            } else {
                [runner, recorded]
            } {
                rows.push(Step::test_row(row));
            }
            let matching = joined(&rows, &key);
            assert_eq!(matching[&(key.clone(), "recorded-step".into())].prompt, 321);

            let duplicate = usage_row("opencode2", &key.1, "another-step", Some("msg_one"));
            rows.push(Step::test_row(duplicate));
            let mut fallback = usage_row("opencode", &key.1, "msg_one", None);
            fallback.prompt = 777;
            rows.push(Step::test_row(fallback));
            let matching = joined(&rows, &key);
            let counts = matching[&(key.clone(), "msg_one".into())];
            assert_eq!((counts.prompt, counts.output()), (321, Some(54)));
            assert_eq!(counts.message_id(), Some("msg_one"));
        }
    }

    /// The step log shows a call's input and output as the model sent and got
    /// them. JSON is laid out with indents, and nothing else changes: no
    /// argument is picked out, reworded or turned into a diff, as the chat's
    /// own drawing of a call may do.
    #[test]
    fn a_calls_input_and_output_are_shown_as_the_model_sent_and_got_them() {
        let (bash, json) =
            laid_out(r#"{"command":"cargo check\nprintf done","background":true,"timeout":3000}"#);
        assert!(json);
        assert_eq!(
            bash,
            "{\n  \"command\": \"cargo check\\nprintf done\",\n  \"background\": true,\n  \"timeout\": 3000\n}"
        );
        assert_eq!(
            laid_out(r#"{"path":"src/main.rs"}"#).0,
            "{\n  \"path\": \"src/main.rs\"\n}"
        );
        let (edit, _) = laid_out(r#"{"path":"a.rs","oldString":"before","newString":"after"}"#);
        assert!(edit.contains("\"oldString\": \"before\""), "{edit}");
        assert!(!edit.contains("- before"), "an edit was turned into a diff");
        // Input that isn't JSON, as a free-form patch, is shown as written.
        let patch = "*** Begin Patch\n*** Update File: a.rs\n-before\n+after\n*** End Patch";
        assert_eq!(laid_out(patch), (patch.to_string(), false));
        let out = output(r#"{"okay":true,"n":4,"path":"a.rs"}"#, false, None);
        assert!(out.json);
        assert!(out.text.contains("\n  \"okay\": true"));
        let kinds: Vec<_> = syntax(&out.text)
            .into_iter()
            .map(|(_, kind)| kind)
            .collect();
        for kind in [Syntax::Key, Syntax::String, Syntax::Number, Syntax::Boolean] {
            assert!(kinds.contains(&kind));
        }
        assert_eq!(output("plain text", false, None).text, "plain text");
    }

    #[test]
    fn step_log_output_caps_twelve_lines_and_expands_all_thirty() {
        let text = (1..=30)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let preview = output(&text, false, Some(4900));
        assert_eq!(preview.text.lines().count(), 12);
        assert_eq!(preview.text.lines().last(), Some("line 12"));
        assert_eq!(preview.more.as_deref(), Some("Show all 30 lines · 5 KB"));
        let full = output(&text, true, Some(4900));
        assert_eq!(full.text.lines().count(), 30);
        assert_eq!(full.text, text);
        assert_eq!(full.more, None);
    }

    macro_rules! exact_sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../fixtures/phone-reader-exact-reads-v1/",
                $name,
                ".json"
            ))
        };
    }

    #[test]
    fn a_failed_or_unfinished_read_is_read_again_and_a_whole_one_is_kept() {
        let read = |unavailable: Option<&str>| {
            ExactRead::Answer(Ok(Arc::new(ExactMessage {
                message: message("assistant", serde_json::json!([])),
                unavailable: unavailable.map(str::to_string),
            })))
        };
        assert!(wants_read(None));
        assert!(wants_read(Some(&ExactRead::Answer(Err("gone".into())))));
        assert!(
            wants_read(Some(&read(Some("not yet recorded")))),
            "a call still running is read again once its row reopens"
        );
        assert!(!wants_read(Some(&read(None))), "a whole call is kept");
        assert!(!wants_read(Some(&ExactRead::Reading)));
    }

    #[test]
    fn step_log_unavailable_status_has_a_quiet_sentence_and_reason() {
        let read = crate::wire::transcript::exact_message(
            exact_sample!("07-broca-no-output-yet"),
            "m5",
            sentences::Language::English,
        )
        .unwrap();
        let state = ExactRead::Answer(Ok(Arc::new(read)));
        assert_eq!(
            exact_status(Some(&state)),
            Some((
                "The full call isn’t available yet.".into(),
                Some("matching tool result not retained or not yet recorded for bash".into())
            ))
        );
        assert_eq!(exact_status(None), None);
        assert_eq!(
            exact_status(Some(&ExactRead::Reading)).unwrap().0,
            "Reading the full call…"
        );
    }

    #[test]
    fn step_log_metrics_preserve_absence_and_tiny_shares() {
        assert_eq!(count(None), "—");
        assert_eq!(count(Some(0)), "0");
        assert_eq!(count(Some(461_383)), "461,383");
        assert_eq!(share(Some(4), 461_383), "0.1%");
        assert_eq!(share(Some(458_768), 461_383), "99.4%");
        assert_eq!(share(None, 461_383), "—");
        assert_eq!(finish(Some("tool-calls")), "Finished with tool calls");
        assert_eq!(finish(Some("new_reason")), "new_reason");
        assert_eq!(clock_seconds(1000, crate::clock::Zone::Local).len(), 8);
        let mut row = usage_row("pi", "chat", "step", None);
        row.input = Some(0);
        row.cache_read = Some(321);
        row.cache_write_1h = Some(0);
        let figures = metrics(&Step::test_row(row));
        assert_eq!(figures.bar, [Some(1.), None, Some(0.)]);
        assert_eq!(
            figures
                .table
                .iter()
                .map(|row| (row.label, row.value, row.count.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Prompt total", Some(321), "321"),
                ("Read from cache", Some(321), "321"),
                ("Written to cache", None, "—"),
                ("    5 minutes", None, "—"),
                ("    1 hour", Some(0), "0"),
                ("Not cached", Some(0), "0"),
                ("Output", Some(54), "54"),
            ]
        );
    }

    /// Spending Tracker's pinned stopped steps, closed and opened: a step
    /// its provider reported, one whose output was estimated, and a crash
    /// whose input was estimated and whose output was never counted.
    #[test]
    fn estimated_counts_read_as_about_and_say_what_they_were_estimated_from() {
        let steps: Vec<_> = crate::wire::steps::estimated_sample()
            .rows
            .into_iter()
            .map(Step::test_row)
            .collect();
        let closed: Vec<_> = steps.iter().map(|step| compact_figures(step)).collect();
        let closed_words = |f: fn(&CompactFigures) -> &String| {
            closed
                .iter()
                .map(|figures| f(figures).as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            closed_words(|f| &f.tokens),
            ["↑ 84  ↓ 12", "↑ 84  ↓ ≈12", "↑ ≈64  ↓ —"]
        );
        assert_eq!(
            closed_words(|f| &f.tokens_label),
            ["84 in, 12 out", "84 in, about 12 out", "about 64 in, — out"]
        );
        assert_eq!(
            closed_words(|f| &f.cache_tip),
            ["Cache cannot be judged: — read from cache"; 3]
        );

        let opened: Vec<_> = steps.iter().map(|step| metrics(step)).collect();
        let table = |at: usize| {
            opened[at]
                .table
                .iter()
                .map(|row| (row.label, row.count.as_str(), row.note.as_str()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            table(0),
            [
                ("Prompt total", "84", ""),
                ("Read from cache", "—", ""),
                ("Written to cache", "—", ""),
                ("Not cached", "84", "100.0%"),
                ("Output", "12", "reasoning 0"),
            ]
        );
        assert_eq!(
            table(1)[3..],
            [
                ("Not cached", "84", "100.0%"),
                ("Output", "about 12", "reasoning not reported"),
            ]
        );
        assert_eq!(
            table(2),
            [
                ("Prompt total", "about 64", ""),
                ("Read from cache", "—", ""),
                ("Written to cache", "—", ""),
                ("Not cached", "about 64", ""),
                ("Output", "—", "reasoning not reported"),
            ]
        );
        let said = |at: usize| {
            let m = &opened[at];
            (m.finish.as_str(), m.cache.as_str(), m.estimates.clone())
        };
        assert_eq!(said(0), ("Stopped", "Cannot be judged", vec![]));
        assert_eq!(
            said(1),
            ("Stopped", "Cannot be judged", vec![OUTPUT_ESTIMATED])
        );
        assert_eq!(
            said(2),
            ("Stopped", "Cannot be judged", vec![INPUT_ESTIMATED])
        );
        assert_eq!(
            OUTPUT_ESTIMATED,
            "Output estimated from what streamed before the reply stopped."
        );
        assert_eq!(
            INPUT_ESTIMATED,
            "Input estimated from the request that was sent."
        );
    }

    /// A share of an estimated prompt is left out of an opened step and
    /// said as "about" in the closed row's tip, and a step with both sides
    /// estimated says where each came from, input first as in its table.
    #[test]
    fn shares_of_an_estimate_are_approximate_and_both_sides_are_explained() {
        let mut row = crate::wire::steps::estimated_sample().rows.remove(2);
        row.cache_read = Some(936);
        row.prompt = 1_000;
        row.verdict = cortexkit_usage_steps::Verdict::Stable;
        row.output = Some(7);
        row.reasoning = Some(3);
        row.estimated = ["input", "output", "reasoning"].map(str::to_owned).to_vec();
        let step = Step::test_row(row.clone());
        let opened = metrics(&step);
        let figures: Vec<_> = opened
            .table
            .iter()
            .map(|row| (row.count.as_str(), row.note.as_str()))
            .collect();
        assert_eq!(
            figures,
            [
                ("about 1,000", ""),
                ("936", ""),
                ("—", ""),
                ("about 64", ""),
                ("about 7", "reasoning about 3"),
            ]
        );
        assert_eq!(opened.estimates, [INPUT_ESTIMATED, OUTPUT_ESTIMATED]);
        assert_eq!(opened.cache, "Stable · Prefix intact");
        let closed = compact_figures(&step);
        assert_eq!(closed.tokens, "↑ ≈1k  ↓ ≈7");
        assert_eq!(
            closed.cache_tip,
            "Cache stable: about 93.6% read from cache"
        );

        // The same counts reported keep every share.
        row.estimated.clear();
        let reported = metrics(&Step::test_row(row));
        let notes: Vec<_> = reported.table.iter().map(|row| row.note.as_str()).collect();
        assert_eq!(notes, ["", "93.6%", "", "6.4%", "reasoning 3"]);
        assert!(reported.estimates.is_empty());
    }

    #[test]
    fn step_log_opens_the_whole_read_in_part_order() {
        let page = message(
            "assistant",
            json!([
                {"type":"reasoning", "text":""},
                {"type":"text", "text":"shortened on the page"},
                {"type":"file", "mime":"application/pdf"},
                {"type":"tool", "tool":"read", "arguments":"{}"}
            ]),
        );
        let line = line(
            std::slice::from_ref(&page),
            0,
            false,
            None,
            crate::clock::Zone::Local,
        )
        .unwrap();
        assert_eq!(line.text, "read");
        let mut whole = page.clone();
        let original = "A line.\n   With its spaces and *punctuation* intact.\n";
        whole.parts[1] = Part::Text(original.into());
        let exact = ExactRead::answered(Ok(ExactMessage {
            message: whole,
            unavailable: None,
        }));
        let Some(OpenedStep::Message(body)) = details(&page, &line, None, Some(&exact), |_| false)
        else {
            panic!("the step should open into its parts");
        };
        assert_eq!(
            body.parts.iter().map(|part| part.index).collect::<Vec<_>>(),
            [0, 1, 3]
        );
        assert!(matches!(
            &body.parts[0].card,
            PartCard::Quiet {
                title: "Reasoning",
                ..
            }
        ));
        assert!(
            matches!(&body.parts[1].card, PartCard::Text { title: "Text", body, .. } if body.text == original)
        );
        assert!(matches!(&body.parts[2].card, PartCard::Call(call) if call.tool == "read"));
        assert_eq!(body.files[0].name, "PDF");
        assert_eq!(body.id, page.message_id);
        assert_eq!(body.status, None);
    }

    #[test]
    fn whole_messages_read_longest_ago_go_when_they_take_too_much() {
        let key: Key = ("broca".into(), "chat".into());
        let whole = || ExactMessage {
            message: message("assistant", json!([{"type":"tool", "tool":"read"}])),
            unavailable: None,
        };
        let mut reads = ExactReads::default();
        reads.set(key.clone(), "out".into(), ExactRead::Reading);
        for at in 0..WHOLE_LEAST {
            reads.land(
                key.clone(),
                format!("large {at}"),
                Ok((whole(), WHOLE_BYTES)),
            );
        }
        let held = |reads: &ExactReads, id: &str| reads.of(&key, id).is_some();
        assert!(held(&reads, "large 0"), "steps open together all stay");
        reads.land(key.clone(), "one more".into(), Ok((whole(), 10)));
        assert!(!held(&reads, "large 0"));
        assert!(held(&reads, "large 1") && held(&reads, "one more"));
        assert!(held(&reads, "out"), "it is still on its way");

        // Many small ones have room beside each other.
        let mut reads = ExactReads::default();
        for at in 0..100 {
            reads.land(key.clone(), format!("small {at}"), Ok((whole(), 50_000)));
        }
        assert!((0..100).all(|at| held(&reads, &format!("small {at}"))));
    }

    #[test]
    fn step_log_plans_a_read_only_for_a_readable_numbered_call() {
        let key = ("broca".into(), "chat".into());
        let mut page = message("assistant", json!([{"type":"tool", "tool":"read"}]));
        let mut reads = ExactReads::default();
        assert!(reads.request(&key, &page, None).is_none());
        let request = reads.request(&key, &page, Some(Readable::Ready)).unwrap();
        assert_eq!(request.key, key);
        assert_eq!(request.ordinal, 1);
        assert_eq!(request.message_id, page.message_id);
        reads.set(key.clone(), page.message_id.clone(), ExactRead::Reading);
        assert!(reads.request(&key, &page, Some(Readable::Ready)).is_none());
        reads.set(key.clone(), page.message_id.clone(), ExactRead::stopped());
        assert!(reads.request(&key, &page, Some(Readable::Ready)).is_some());
        page.ordinal = None;
        assert!(
            reads.request(&key, &page, Some(Readable::Ready)).is_none(),
            "a step that isn't stored yet has nothing to be asked for by"
        );
        page.parts.clear();
        assert!(reads.request(&key, &page, Some(Readable::Ready)).is_none());
    }
}
