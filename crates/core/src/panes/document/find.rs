//! Find-in-document rules shared by the standalone and attached readers.

use std::{ops::Range, sync::Arc};

use super::Hint;

/// The body being shown by the reader, before any page or comparison takes its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Markdown,
    Source,
    Other,
}

impl Body {
    pub fn searchable(self, page: bool, comparing: bool) -> bool {
        !page && !comparing && matches!(self, Self::Markdown | Self::Source)
    }
}

pub const FIELD_LABEL: &str = "Find in document";
pub const PREVIOUS_LABEL: &str = "Previous match";
pub const NEXT_LABEL: &str = "Next match";
pub const CLOSE_LABEL: &str = "Close find";
pub const MARK_LIMIT: usize = 2_000;

/// Room left for the title when the find field and file commands share the head.
pub const TITLE_MIN_WIDTH: f32 = 120.;
/// The field should fit text and a match count without squeezing either.
pub const FIELD_MIN_WIDTH: f32 = 180.;

/// Whether the title and field can both stay in the head. `fixed` is the width
/// the head's other parts take: the file's icon tile at its left, the file
/// commands, the find bar's own buttons, and the padding and gaps between.
pub fn beside_title(width: f32, fixed: f32) -> bool {
    width >= fixed + TITLE_MIN_WIDTH + FIELD_MIN_WIDTH
}

const FIND_KEY: &str = if cfg!(target_os = "macos") {
    "⌘F"
} else {
    "Ctrl+F"
};

/// The find shortcuts available for the current body and focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hints {
    Unavailable,
    Reader,
    Field,
}

impl Hints {
    pub(crate) fn find(self) -> Option<Hint> {
        (self == Self::Reader).then_some((&[FIND_KEY], "Find"))
    }

    pub(crate) fn field(self) -> Option<Vec<Hint>> {
        (self == Self::Field)
            .then(|| vec![(&["Return"][..], "Next"), (&["Shift+Return"], "Previous")])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter(char),
    Return,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    Step(Step),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
}

/// `primary` is the platform's Cmd/Ctrl, without another non-Shift modifier.
/// The caller rejects all other modifier combinations before asking for a command.
pub fn key(key: Key, primary: bool, shift: bool, hints: Hints, open: bool) -> Option<Command> {
    if hints == Hints::Unavailable {
        return None;
    }
    let step = if shift { Step::Previous } else { Step::Next };
    match (key, primary) {
        (Key::Letter('f' | 'F'), true) if !shift => Some(Command::Open),
        (Key::Letter('g' | 'G'), true) if open => Some(Command::Step(step)),
        (Key::Return, false) if hints == Hints::Field => Some(Command::Step(step)),
        (Key::Escape, false) if hints == Hints::Field && !shift => Some(Command::Close),
        _ => None,
    }
}

/// Ordered matches shared by the count, the stepping keys and the marks.
#[derive(Clone, Debug, Default)]
pub struct Matches {
    offsets: Arc<[usize]>,
    current: Option<usize>,
}

impl Matches {
    /// Each offset is the first source byte of a match, in document order.
    pub fn replace(&mut self, offsets: impl IntoIterator<Item = usize>) {
        let was = self.current.map(|at| self.offsets[at]);
        self.offsets = offsets.into_iter().collect();
        debug_assert!(self.offsets.is_sorted());
        self.current = (!self.offsets.is_empty()).then(|| {
            was.map_or(0, |was| {
                let at = self.offsets.partition_point(|&offset| offset < was);
                if at == self.offsets.len() { 0 } else { at }
            })
        });
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn step(&mut self, step: Step) {
        if let Some(at) = self.current {
            self.current = Some(match step {
                Step::Next if at + 1 == self.offsets.len() => 0,
                Step::Next => at + 1,
                Step::Previous if at == 0 => self.offsets.len() - 1,
                Step::Previous => at - 1,
            });
        }
    }

    /// Match indices that get a mark, without limiting the total or what Next can reach.
    pub fn marked(&self) -> Range<usize> {
        if self.offsets.len() <= MARK_LIMIT {
            0..self.offsets.len()
        } else {
            let at = self
                .current
                .expect("a nonempty set of matches has a current match");
            at..at + 1
        }
    }

    pub fn count_words(&self, empty_query: bool) -> Option<String> {
        if empty_query {
            None
        } else if let Some(at) = self.current {
            Some(format!("{} of {}", at + 1, self.offsets.len()))
        } else {
            Some("No matches".to_owned())
        }
    }
}

/// A match in Source, with UTF-8 byte positions for both painting and stepping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceMatch {
    pub line: usize,
    pub bytes: Range<usize>,
    pub offset: usize,
}

pub fn source_matches(source: &str, query: &str) -> Vec<SourceMatch> {
    if query.is_empty() || query.contains('\n') {
        return Vec::new();
    }
    let needle: String = query.chars().flat_map(fold).collect();
    let mut folded = String::new();
    let mut positions = Vec::new();
    let mut line_start = 0;
    let mut matches = Vec::new();
    for (line, raw) in source.split_inclusive('\n').enumerate() {
        let text = raw.strip_suffix('\n').unwrap_or(raw).trim_end_matches('\r');
        folded.clear();
        positions.clear();
        if text.is_ascii() {
            folded.extend(
                text.bytes()
                    .map(|byte| char::from(byte.to_ascii_lowercase())),
            );
        } else {
            for (at, c) in text.char_indices() {
                positions.push(Some(at));
                folded.extend(fold(c));
                positions.resize(folded.len(), None);
            }
            positions.push(Some(text.len()));
        }
        let original = |at| {
            if positions.is_empty() {
                Some(at)
            } else {
                positions[at]
            }
        };
        let mut from = 0;
        while let Some(found) = folded[from..].find(&needle) {
            let start = from + found;
            let end = start + needle.len();
            if let (Some(a), Some(b)) = (original(start), original(end)) {
                matches.push(SourceMatch {
                    line,
                    bytes: a..b,
                    offset: line_start + a,
                });
                from = end;
            } else {
                // Lowercasing can expand a letter; don't match only part of it.
                from = start + folded[start..].chars().next().unwrap().len_utf8();
            }
        }
        line_start += raw.len();
    }
    matches
}

fn fold(c: char) -> std::char::ToLowercase {
    (if c == 'ς' { 'σ' } else { c }).to_lowercase()
}

#[cfg(test)]
mod tests;
