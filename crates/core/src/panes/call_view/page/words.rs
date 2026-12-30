//! The words a lowered page shows where the catalog names none, and the
//! rules that decide which of a page's words show at all.

use std::ops::Range;

use serde_json::json;

use super::{OutputStream, STANDARD_ERROR};
use crate::links;
use crate::panes::call_dialog::page::{TreeValue, prop};

/// What a page's link, row or match group opens. Only these can be opened;
/// any other id, such as a memory's, keeps its words and offers nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    Ask(String),
    Artifact(String),
    Work(String),
    /// A file address needs the call's computer and root before it can open.
    File(String),
    /// The thread with another agent, by that agent's id.
    Peer(String),
    /// A shell the agent ran, by its task id.
    Shell(String),
}

impl Destination {
    /// What `id` names: a link recognized by `links::target`, `peer:` and an agent id,
    /// `shell:` and a task id, or `file:` and a raw path. Nothing is
    /// guessed from other text.
    pub fn of(id: &str) -> Option<Self> {
        if let Some(path) = id.strip_prefix("file:") {
            return (!path.is_empty()).then(|| Self::File(path.into()));
        }
        match links::target(id) {
            links::Target::Ask(id) => return Some(Self::Ask(id)),
            links::Target::Artifact(id) => return Some(Self::Artifact(id)),
            links::Target::Work(id) => return Some(Self::Work(id)),
            _ => {}
        }
        if let Some(agent) = id.strip_prefix("peer:") {
            let named = agent.strip_prefix("agent_").is_some_and(|rest| {
                !rest.is_empty()
                    && rest
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            });
            return named.then(|| Self::Peer(agent.into()));
        }
        if let Some(task) = id.strip_prefix("shell:") {
            let named = !task.is_empty() && !task.chars().any(char::is_whitespace);
            return named.then(|| Self::Shell(task.into()));
        }
        None
    }

    /// Whether the generic page control can open this destination. A
    /// file needs its own control to check the call's computer and root.
    pub fn openable(&self) -> bool {
        matches!(self, Self::Ask(_) | Self::Artifact(_) | Self::Work(_))
    }

    /// The id as the page gave it.
    pub fn id(&self) -> String {
        match self {
            Self::Ask(id) | Self::Artifact(id) | Self::Work(id) => id.clone(),
            Self::File(path) => format!("file:{path}"),
            Self::Peer(agent) => format!("peer:{agent}"),
            Self::Shell(task) => format!("shell:{task}"),
        }
    }
}

/// Whether a fact only repeats the page's title, and so is left out: its
/// value, trimmed, is exactly the title, trimmed, in the same case, and it
/// has no detail of its own. A blank or absent title repeats nothing. The
/// title is the selected dialog head's, as the dialog passes it in.
pub fn repeats_title(title: Option<&str>, value: &str, detail: Option<&str>) -> bool {
    let Some(title) = title.map(str::trim).filter(|title| !title.is_empty()) else {
        return false;
    };
    detail.is_none_or(|detail| detail.trim().is_empty()) && value.trim() == title
}

/// A number fact worded as the shared fact formatter words it: a count,
/// grouped by thousands, or a size in bytes.
pub(super) fn number_fact(label: &str, number: &str, unit: Option<&str>) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Number>(number) else {
        return "—".into();
    };
    let fact = json!({"label": label, "value": value, "unit": unit.unwrap_or("count")});
    crate::panes::command_sheet::fact_words(&fact).text
}

/// "1 line", "2 lines": a count as the dialog's other parts word one.
pub(super) fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The facts beside an output's caption: how much it printed and its exit
/// code when given, zeros kept, then "Running" while it runs.
pub(super) fn output_facts(
    lines: Option<u64>,
    bytes: Option<u64>,
    exit: Option<i64>,
    running: bool,
) -> Vec<String> {
    lines
        .map(|n| count(n, "line", "lines"))
        .into_iter()
        .chain(bytes.map(|n| count(n, "byte", "bytes")))
        .chain(exit.map(|code| format!("Exit {code}")))
        .chain(running.then(|| "Running".to_string()))
        .collect()
}

/// The line between a stream's start and its end naming what the service
/// left out, by the counts it gave. Only an explicit zero gap has no line.
pub(super) fn gap(lines: Option<u64>, bytes: Option<u64>) -> Option<String> {
    let given: Vec<_> = lines
        .map(|n| count(n, "line", "lines"))
        .into_iter()
        .chain(bytes.map(|n| count(n, "byte", "bytes")))
        .collect();
    if given.is_empty() {
        return Some("Output omitted".into());
    }
    if [lines, bytes].into_iter().flatten().all(|n| n == 0) {
        return None;
    }
    Some(format!("{} omitted", given.join(" · ")))
}

impl OutputStream {
    /// A stream with nothing to show: no text at either end and no gap.
    pub(super) fn is_empty(&self) -> bool {
        self.start.is_empty() && self.end.as_deref().is_none_or(str::is_empty) && self.gap.is_none()
    }
}

/// The streams in order, each start, gap line and end on lines of their
/// own, with the error stream under its label. A piece that ends a line
/// isn't given another newline, so every payload stays exactly as printed.
pub(super) fn streams_text(streams: &[OutputStream]) -> String {
    let mut text = String::new();
    for stream in streams {
        let pieces = stream
            .error
            .then_some(STANDARD_ERROR)
            .into_iter()
            .chain([stream.start.as_str()])
            .chain(stream.gap.as_deref())
            .chain(stream.end.as_deref());
        for piece in pieces.filter(|piece| !piece.is_empty()) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(piece);
        }
    }
    text
}

/// Which lines of a file these are: "Lines 40–42 of 65", or "Line 40",
/// without the total when it isn't given. No lines have no range.
pub(super) fn lines_label(start: u64, lines: usize, total: Option<u64>) -> Option<String> {
    let mut label = match lines {
        0 => return None,
        1 => format!("Line {start}"),
        n => format!("Lines {start}–{}", start.saturating_add(n as u64 - 1)),
    };
    if let Some(total) = total {
        label.push_str(&format!(" of {total}"));
    }
    Some(label)
}

/// The line under a search's groups, from the counts it reported alone.
pub(super) fn match_count(shown: Option<u64>, total: Option<u64>) -> Option<String> {
    Some(match (shown, total) {
        (Some(shown), Some(total)) => {
            format!("{shown} of {} shown", count(total, "match", "matches"))
        }
        (Some(shown), None) => format!("{} shown", count(shown, "match", "matches")),
        (None, Some(total)) => format!("{} found", count(total, "match", "matches")),
        (None, None) => return None,
    })
}

/// The room a post went to, under its sender.
pub fn room(title: &str) -> String {
    format!("Room: {title}")
}

/// A search line's matched spans: half-open UTF-8 byte ranges into `text`.
/// A span that isn't a record of two whole numbers, is empty or reversed,
/// runs past the text or cuts a character is dropped; overlapping spans
/// merge.
pub(super) fn spans(text: &str, value: Option<&TreeValue>) -> Vec<Range<usize>> {
    let Some(TreeValue::List(spans)) = value else {
        return Vec::new();
    };
    let offset = |fields: &[_], name| match prop(fields, name) {
        Some(TreeValue::Number(n)) => n
            .to_string()
            .parse::<usize>()
            .ok()
            .filter(|at| text.is_char_boundary(*at)),
        _ => None,
    };
    let mut ranges: Vec<_> = spans
        .iter()
        .filter_map(|span| {
            let TreeValue::Record(fields) = span else {
                return None;
            };
            let (start, end) = (offset(fields, "start")?, offset(fields, "end")?);
            (start < end).then_some(start..end)
        })
        .collect();
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut().filter(|last| range.start <= last.end) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}
