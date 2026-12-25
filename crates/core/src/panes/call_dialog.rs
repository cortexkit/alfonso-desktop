//! What an opened tool call shows: its transcript facts, raw values, current
//! description and the controls shared by the call reader's three tabs.

use std::{borrow::Cow, ops::Range};

/// What stands in place of a token count for a call the host stored but the
/// model was never sent: such a call costs nothing in the model's context,
/// and "0 tokens" would read as a call that was free.
pub const NOT_SENT: &str = "Not sent to the model";
/// The same in a chat row's narrow figure column, with [`NOT_SENT`] as its
/// spoken label.
pub const NOT_SENT_SHORT: &str = "not sent";

use crate::context_parts::{self, Body, EntryBody, Param, Tokens};
use crate::model;
use crate::step_log::{self, ExactRead, Syntax};
use crate::wire::transcript::{Message, Part, Role};

pub mod cache;
pub mod hunk;
pub mod page;

/// One stored call, even on a runner that supplies no tool-call key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallId {
    pub message: String,
    pub part: usize,
}

impl CallId {
    /// Locate the call without relying on the position of a loaded chat page.
    pub fn find<'a>(&self, messages: &'a [Message]) -> Option<(&'a Message, &'a Part)> {
        let message = messages.iter().find(|m| m.message_id == self.message)?;
        let part = message.parts.get(self.part)?;
        matches!(part, Part::Tool { .. }).then_some((message, part))
    }

    /// Locate the same call in the whole message. The runner's call key can
    /// locate it even when the whole message carries extra parts.
    pub fn in_whole<'a>(&self, original: &Part, whole: &'a Message) -> Option<&'a Part> {
        if whole.message_id != self.message {
            return None;
        }
        if let Part::Tool {
            call_key: Some(key),
            ..
        } = original
        {
            return whole.keyed_tool(key);
        }
        let Part::Tool {
            tool,
            call_id,
            part_key,
            ..
        } = original
        else {
            return None;
        };
        let matches = |part: &Part| {
            matches!(part, Part::Tool { tool: candidate, call_id: id, part_key: key, .. }
                if candidate == tool && call_id == id && part_key == key)
        };
        if call_id.is_some() || part_key.is_some() {
            whole.parts.iter().find(|part| matches(part))
        } else {
            whole.parts.get(self.part).filter(|part| matches(part))
        }
    }
}

/// One-based position and neighbours in the held transcript, without wrapping.
#[derive(Debug, PartialEq, Eq)]
pub struct Position {
    pub number: usize,
    pub total: usize,
    pub before: Option<CallId>,
    pub after: Option<CallId>,
}

impl Position {
    pub fn label(&self) -> String {
        format!("{} of {}", self.number, self.total)
    }
}

/// Work folds and scroll position do not change which calls can be stepped to.
pub fn position(messages: &[Message], selected: &CallId) -> Option<Position> {
    let (calls, at) = call_order(messages, selected)?;
    Some(Position {
        number: at + 1,
        total: calls.len(),
        before: at.checked_sub(1).and_then(|i| call_at(&calls, i)),
        after: call_at(&calls, at + 1),
    })
}

type OrderedCalls<'a> = Vec<(&'a str, usize)>;

fn call_at(calls: &[(&str, usize)], at: usize) -> Option<CallId> {
    let &(message, part) = calls.get(at)?;
    Some(CallId {
        message: message.to_owned(),
        part,
    })
}

fn call_order<'a>(messages: &'a [Message], selected: &CallId) -> Option<(OrderedCalls<'a>, usize)> {
    let calls: Vec<_> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .flat_map(|m| {
            m.parts.iter().enumerate().filter_map(|(index, part)| {
                matches!(part, Part::Tool { .. }).then_some((m.message_id.as_str(), index))
            })
        })
        .collect();
    let at = calls
        .iter()
        .position(|&(message, part)| message == selected.message && part == selected.part)?;
    Some((calls, at))
}

/// Nearest calls first, breaking ties in transcript order.
pub fn neighbours(messages: &[Message], selected: &CallId) -> Vec<CallId> {
    let Some((calls, at)) = call_order(messages, selected) else {
        return Vec::new();
    };
    (1..=2)
        .flat_map(|distance| [at.checked_sub(distance), Some(at + distance)])
        .flatten()
        .filter_map(|index| call_at(&calls, index))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    View,
    Raw,
    Tool,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::View, Self::Raw, Self::Tool];

    pub const fn label(self) -> &'static str {
        match self {
            Self::View => "View",
            Self::Raw => "Raw",
            Self::Tool => "Tool",
        }
    }
}

/// A page has to be present and drawable before it can be the first tab.
pub const fn initial_tab(drawable: bool) -> Tab {
    if drawable { Tab::View } else { Tab::Raw }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Before,
    After,
    Tab(Tab),
    Copy,
    Close,
}

/// The dialog's name when its call can't be shown: the chat it was in isn't
/// readable, so the name takes nothing from the call.
pub const NOT_SHOWN_TITLE: &str = "Tool call";

pub const HINTS: &[(&[&str], &str)] = &[
    (&["←", "→"], "Call before and after"),
    (&["1", "2", "3"], "View, Raw, Tool"),
    (&["c"], "Copy"),
];

/// The window handles modifiers and passes the dialog an unmodified key.
pub fn command(key: &str) -> Option<Command> {
    Some(match key {
        "ArrowLeft" | "Left" => Command::Before,
        "ArrowRight" | "Right" => Command::After,
        "1" => Command::Tab(Tab::View),
        "2" => Command::Tab(Tab::Raw),
        "3" => Command::Tab(Tab::Tool),
        "c" => Command::Copy,
        "Escape" => Command::Close,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The colour of a quiet, cautionary, negative or positive call outcome.
pub enum Tone {
    Muted,
    Warning,
    Danger,
    Success,
}

/// The row sometimes carries a more specific outcome, such as change totals.
/// When it doesn't, the call's own facts determine these words and their tone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub label: Cow<'static, str>,
    pub tone: Tone,
    pub running: bool,
}

pub fn outcome(part: &Part) -> Option<Outcome> {
    let Part::Tool {
        finished_at_ms,
        status,
        unanswered,
        is_error,
        ..
    } = part
    else {
        return None;
    };
    let status = status.as_deref();
    let (label, tone, running) = match (status, unanswered.as_deref(), *is_error, finished_at_ms) {
        (Some("refused" | "denied"), _, _, _) | (_, Some("denied" | "refused"), _, _) => {
            ("Refused", Tone::Danger, false)
        }
        (_, Some("interrupted"), _, _) => ("Interrupted", Tone::Danger, false),
        (Some("error" | "failed"), _, _, _) | (_, _, Some(true), _) => {
            ("Failed", Tone::Danger, false)
        }
        (_, Some(_), _, _) => ("No answer", Tone::Danger, false),
        (Some("running" | "pending"), _, _, None) => ("Running", Tone::Muted, true),
        (Some("completed"), _, _, _) | (_, _, _, Some(_)) => ("Done", Tone::Muted, false),
        _ => return None,
    };
    Some(Outcome {
        label: label.into(),
        tone,
        running,
    })
}

/// The caller supplies the exact title and subtitle its chat row uses.
/// The transcript is the authority for when the call began or ended.
#[derive(Debug)]
pub struct Header<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub author: &'a str,
    pub clock: Option<String>,
    pub duration: Option<String>,
    pub elapsed: Option<String>,
    pub outcome: Option<Outcome>,
}

pub fn header<'a>(
    title: &'a str,
    subtitle: &'a str,
    author: &'a str,
    part: &Part,
    now: u64,
    zone: crate::clock::Zone,
) -> Header<'a> {
    let mut head = Header {
        title,
        subtitle,
        author,
        clock: None,
        duration: None,
        elapsed: None,
        outcome: outcome(part),
    };
    if let Part::Tool {
        started_at_ms: Some(start),
        finished_at_ms,
        ..
    } = part
    {
        // A call's start says its day when that wasn't today: a call
        // dialog can open on a call from days back.
        head.clock = i64::try_from(*start)
            .ok()
            .zip(i64::try_from(now).ok())
            .map(|(at, now)| model::written_at(at, now, zone));
        head.duration = finished_at_ms
            .and_then(|end| end.checked_sub(*start))
            .map(duration);
        if head.outcome.as_ref().is_some_and(|outcome| outcome.running) {
            head.elapsed = now.checked_sub(*start).map(duration);
        }
    }
    head
}

pub(super) fn duration(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..10000 => format!("{:.1} s", ms as f64 / 1000.),
        10000..60000 => format!("{:.0} s", ms as f64 / 1000.),
        _ => format!("{:.0} min", ms as f64 / 60000.),
    }
}

/// The exact read replaces only values it actually supplied. Its failure
/// remains visible beside the same bounded values, not instead of them.
#[derive(Debug, PartialEq)]
pub struct Raw {
    pub input: RawValue,
    pub output: RawValue,
    pub notice: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct RawValue {
    pub value: Option<String>,
    pub bytes: Option<u64>,
    pub shortened: bool,
}

impl RawValue {
    pub fn size(&self) -> String {
        self.bytes.map_or_else(|| "Not reported".into(), byte_size)
    }
}

/// Byte counts in the call's View and Raw tabs use the same units.
pub(super) fn byte_size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else {
        format!("{:.1} KB", n as f64 / 1024.)
    }
}

/// Borrow the same tool result the raw tab would show without copying it.
pub fn result_text<'a>(
    id: &CallId,
    part: &'a Part,
    read: Option<&'a ExactRead>,
) -> Option<&'a str> {
    fn content(part: &Part) -> Option<&str> {
        match part {
            Part::Tool { content, .. } => content.as_deref(),
            _ => None,
        }
    }
    if let Some(ExactRead::Answer(Ok(exact))) = read
        && exact.unavailable.is_none()
        && let Some(result) = id.in_whole(part, &exact.message).and_then(content)
    {
        return Some(result);
    }
    content(part)
}

pub fn raw(id: &CallId, part: &Part, read: Option<&ExactRead>) -> Option<Raw> {
    let Part::Tool {
        tool,
        output_bytes,
        content: held_content,
        ..
    } = part
    else {
        return None;
    };
    let (whole, notice) = match read {
        Some(ExactRead::Reading) => (None, Some("Reading the whole call…".into())),
        Some(ExactRead::Answer(Err(error))) => (None, Some(error.clone())),
        Some(ExactRead::Answer(Ok(exact))) => {
            let whole = id.in_whole(part, &exact.message);
            let notice = match exact.unavailable.as_ref() {
                Some(_) if super::call_view::aft::is_bash(tool) => None,
                Some(reason) => Some(reason.clone()),
                None if whole.is_none() => Some("The host did not return this call.".into()),
                None => None,
            };
            (
                if exact.unavailable.is_none() {
                    whole
                } else {
                    None
                },
                notice,
            )
        }
        None => (None, None),
    };
    let input = |part: &Part| match part {
        Part::Tool {
            arguments,
            arguments_truncated,
            input,
            input_truncated_fields,
            ..
        } => {
            let object = || {
                input
                    .as_ref()
                    .map(|map| serde_json::to_string(map).expect("JSON encodes"))
            };
            let (value, shortened) = match arguments {
                Some(arguments) if !arguments_truncated => (Some(arguments.clone()), false),
                _ => match object() {
                    Some(bounded) => (Some(bounded), !input_truncated_fields.is_empty()),
                    None => (arguments.clone(), *arguments_truncated),
                },
            };
            RawValue {
                bytes: value
                    .as_ref()
                    .filter(|_| !shortened)
                    .map(|value| value.len() as u64),
                value,
                shortened,
            }
        }
        _ => unreachable!("only tool parts supply input"),
    };
    let Part::Tool {
        content,
        output_bytes: exact_bytes,
        ..
    } = whole.unwrap_or(part)
    else {
        return None;
    };
    let held = input(part);
    let input = whole
        .map(input)
        .filter(|value| value.value.is_some() && !value.shortened)
        .unwrap_or(held);
    let output = RawValue {
        value: content.as_ref().or(held_content.as_ref()).cloned(),
        bytes: exact_bytes.or(*output_bytes),
        shortened: false,
    };
    Some(Raw {
        input,
        output,
        notice,
    })
}

/// A bounded text preview has an interior break, so it retains results and
/// errors that are usually printed last. Two spare lines don't warrant a bar.
pub fn kept(text: &str, head: usize, tail: usize) -> Vec<Piece<'_>> {
    let trimmed = text.trim_end_matches('\n');
    let mut starts = trimmed
        .match_indices('\n')
        .map(|(index, _)| index + 1)
        .collect::<Vec<_>>();
    starts.insert(0, 0);
    let count = starts.len();
    if count <= head + tail + 2 {
        return vec![Piece::Text(0..text.len(), text)];
    }
    let mut pieces = Vec::new();
    if head > 0 {
        let end = starts[head] - 1;
        pieces.push(Piece::Text(0..end, &text[..end]));
    }
    pieces.push(Piece::Cut(count - head - tail));
    if tail > 0 {
        let start = starts[count - tail];
        pieces.push(Piece::Text(
            start..trimmed.len(),
            &text[start..trimmed.len()],
        ));
    }
    pieces
}

#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(Range<usize>, &'a str),
    Cut(usize),
}

/// A section of a file change with line numbers only where both starts were
/// reported. Unclassified text is kept without inventing a change sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartHunk {
    pub hunk: crate::unified_diff::Hunk,
    pub numbered: bool,
    pub title: String,
    pub plain: Vec<PartPlainLine>,
    /// Explicit marks on diff lines, by index in `hunk.lines`, as UTF-8 byte ranges.
    pub marks: std::collections::BTreeMap<usize, Vec<std::ops::Range<usize>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartPlainLine {
    /// Number of diff lines that precede this plain line.
    pub before: usize,
    pub text: String,
    pub marks: Vec<std::ops::Range<usize>>,
}

/// The text displayed can be indented, but Copy takes the call's exact bytes.
pub struct LaidOut {
    pub text: String,
    pub colours: Vec<(Range<usize>, Syntax)>,
}

impl LaidOut {
    pub fn new(value: &str) -> Self {
        let (text, json) = step_log::laid_out(value);
        let colours = if json {
            step_log::syntax(&text)
        } else {
            Vec::new()
        };
        Self { text, colours }
    }

    pub fn pieces(&self, expanded: bool) -> Vec<Piece<'_>> {
        if expanded {
            vec![Piece::Text(0..self.text.len(), &self.text)]
        } else {
            kept(&self.text, 16, 7)
        }
    }
}

pub const CURRENT_TOOL: &str =
    "This is the tool as it is now. It may not be the tool as it was when the call ran.";
pub const TOOL_NOT_LISTED: &str = "This tool is not in the session’s tools now.";

/// The tool as listed in the current session plan, worded by the same
/// parameter reader as the request-context window.
pub struct ToolInfo<'a> {
    pub provider: Option<&'a str>,
    pub description: Option<&'a str>,
    pub params: &'a [Param],
    pub tokens: Option<Tokens>,
}

pub fn tool<'a>(plan: &'a context_parts::Part, name: &str) -> Option<ToolInfo<'a>> {
    let Body::Entries(entries) = &plan.body else {
        return None;
    };
    let listed = entries.iter().find(|entry| entry.name == name)?;
    let EntryBody::Tool(tool) = &listed.body else {
        return None;
    };
    Some(ToolInfo {
        provider: tool.provider.as_deref(),
        description: (!tool.description.is_empty()).then_some(tool.description.as_str()),
        params: &tool.params,
        tokens: listed.tokens,
    })
}

#[cfg(test)]
mod tests;
