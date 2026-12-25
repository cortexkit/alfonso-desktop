//! A provider page's change hunk, read once for every reader: the page's
//! Diff, its FileChanges and their Copy. The transcript may supply neither
//! file positions nor an old side; neither is manufactured for the reader.

use std::{collections::BTreeMap, fmt::Write as _, ops::Range};

use super::{
    PartHunk, PartPlainLine,
    page::{TreeValue, prop, string},
};
use crate::unified_diff::{self, DiffLine, Hunk};

/// A hunk and which of its two starting line numbers the page gave. The
/// hunk's own starts fall back to 1 where a start is missing, so its lines
/// can be laid out; only a supplied start may ever be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuppliedHunk {
    pub hunk: PartHunk,
    /// The old file's first line number, as the page gave it.
    pub old_start: Option<u32>,
    /// The new file's first line number, as the page gave it.
    pub new_start: Option<u32>,
}

impl SuppliedHunk {
    /// The old and new numbers shown beside the line at `index`: a side's
    /// number only where the page supplied that side's start, never the
    /// fallback the layout counted from.
    pub fn numbers(&self, index: usize) -> (Option<u32>, Option<u32>) {
        let Some(line) = self.hunk.hunk.lines.get(index) else {
            return (None, None);
        };
        let (old, new) = crate::panes::changes_view::line_numbers(line);
        (
            old.filter(|_| self.old_start.is_some()),
            new.filter(|_| self.new_start.is_some()),
        )
    }
}

/// Translate the page's structured lines to the same grouping and changed
/// words as a change in the document reader. A hunk is numbered only when
/// both of its starts are given, as the page's Diff has always drawn it.
pub fn read_hunk(value: &TreeValue) -> Option<PartHunk> {
    read_supplied(value).map(|read| read.hunk)
}

/// Like [`read_hunk`], keeping which starts the page supplied. A value that
/// is not a record with a list of lines is not a hunk.
pub fn read_supplied(value: &TreeValue) -> Option<SuppliedHunk> {
    let TreeValue::Record(fields) = value else {
        return None;
    };
    let start = |name| match prop(fields, name) {
        Some(TreeValue::Number(n)) => n.to_string().parse::<u32>().ok(),
        _ => None,
    };
    let (old, new) = (start("oldStart"), start("newStart"));
    let Some(TreeValue::List(lines)) = prop(fields, "lines") else {
        return None;
    };
    // The synthetic header is only the input shape the shared diff parser
    // accepts, not a displayed path.
    let old_start = old.unwrap_or(1);
    let new_start = new.unwrap_or(1);
    let mut starts = [old_start, new_start];
    let mut counts = [0, 0];
    let mut index = 0;
    let mut plain = Vec::new();
    let mut marks = BTreeMap::new();
    let mut run = String::new();
    let mut patch = String::from("--- a/file\n+++ b/file\n");
    for line in lines {
        let TreeValue::Record(fields) = line else {
            continue;
        };
        let text = string(fields, "text");
        let ranges = read_marks(&text, prop(fields, "marks"));
        let kind = string(fields, "kind");
        let sign = match kind.as_str() {
            "context" => ' ',
            "add" => '+',
            "delete" => '-',
            _ => {
                write_run(&mut patch, &mut run, &mut starts, &mut counts);
                plain.push(PartPlainLine {
                    before: index,
                    text,
                    marks: ranges,
                });
                continue;
            }
        };
        let mut start = 0;
        for line in text.split('\n') {
            counts[0] += u32::from(sign != '+');
            counts[1] += u32::from(sign != '-');
            let end = start + line.strip_suffix('\r').unwrap_or(line).len();
            let local: Vec<_> = ranges
                .iter()
                .filter_map(|range| {
                    let from = range.start.max(start);
                    let to = range.end.min(end);
                    (from < to).then(|| from - start..to - start)
                })
                .collect();
            if !local.is_empty() {
                marks.insert(index, local);
            }
            start += line.len() + 1;
            index += 1;
            let _ = writeln!(run, "{sign}{line}");
        }
    }
    write_run(&mut patch, &mut run, &mut starts, &mut counts);
    let lines = unified_diff::parse(&patch)
        .files
        .into_iter()
        .flat_map(|file| file.hunks)
        .flat_map(|hunk| hunk.lines)
        .collect();
    Some(SuppliedHunk {
        hunk: PartHunk {
            hunk: Hunk {
                old_start,
                new_start,
                section: None,
                lines,
            },
            numbered: old.is_some() && new.is_some(),
            title: string(fields, "title"),
            plain,
            marks,
        },
        old_start: old,
        new_start: new,
    })
}

/// Each line of `hunk` as a page's Copy and speech give it, in the order
/// drawn: two spaces before an unchanged line, `+` before an added one and
/// `-` before a deleted one, then the line exactly as given. A line of a
/// kind the page didn't name has no marker.
pub fn hunk_lines(hunk: &PartHunk) -> Vec<String> {
    let mut lines = Vec::new();
    let mut plain = hunk.plain.iter().peekable();
    for (index, line) in hunk.hunk.lines.iter().enumerate() {
        while let Some(text) = plain.next_if(|text| text.before <= index) {
            lines.push(text.text.clone());
        }
        lines.push(match line {
            DiffLine::Same { text, .. } => format!("  {text}"),
            DiffLine::Added { text, .. } => format!("+{text}"),
            DiffLine::Removed { text, .. } => format!("-{text}"),
        });
    }
    lines.extend(plain.map(|text| text.text.clone()));
    lines
}

fn write_run(patch: &mut String, run: &mut String, starts: &mut [u32; 2], counts: &mut [u32; 2]) {
    if !run.is_empty() {
        let [old, new] = *starts;
        let [old_count, new_count] = *counts;
        let _ = writeln!(patch, "@@ -{old},{old_count} +{new},{new_count} @@\n{run}");
        *starts = [old.saturating_add(old_count), new.saturating_add(new_count)];
        *counts = [0, 0];
        run.clear();
    }
}

fn read_marks(text: &str, value: Option<&TreeValue>) -> Vec<Range<usize>> {
    let Some(TreeValue::List(marks)) = value else {
        return Vec::new();
    };
    // A tool page's marks count Unicode scalar values (characters), as the
    // tool catalog defines them. The text drawing spans and the diff's
    // changed-word ranges both use UTF-8 byte offsets.
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let mut ranges: Vec<_> = marks
        .iter()
        .filter_map(|mark| {
            let TreeValue::Record(fields) = mark else {
                return None;
            };
            let index = |name| match prop(fields, name) {
                Some(TreeValue::Number(n)) => n
                    .to_string()
                    .parse::<i128>()
                    .ok()
                    .map(|n| offsets[n.clamp(0, (offsets.len() - 1) as i128) as usize]),
                _ => None,
            };
            let (start, end) = (index("start")?, index("end")?);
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
