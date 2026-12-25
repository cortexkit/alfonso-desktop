//! What the reader shows and does when comparing two versions of a Markdown file.

use std::collections::BTreeSet;

use super::{BlockKind, Item, Line, Marked, Phrase, Row, compare, layout, lines, marked, struck};
use crate::panes::reader::NOTHING_CHANGED;

/// An action in a Markdown file's comparison bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Go to the next change, wrapping after the last one.
    Next,
    /// Go to the previous change, wrapping before the first one.
    Previous,
    /// Switch between formatted text and source lines.
    Source,
    /// Switch between the whole file and only the changes.
    Only,
}

impl Action {
    /// The action of an unmodified key in the comparison, if it has one.
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "n" => Self::Next,
            "p" => Self::Previous,
            "s" => Self::Source,
            "u" => Self::Only,
            _ => return None,
        })
    }

    /// The single-letter shortcut shown with the control.
    pub fn key(self) -> &'static str {
        match self {
            Self::Next => "n",
            Self::Previous => "p",
            Self::Source => "s",
            Self::Only => "u",
        }
    }
}

/// One of the bar's switches between two ways of showing the file.
pub struct Switch {
    /// The words of the two tabs, in display order.
    pub labels: [&'static str; 2],
    /// Whether the second tab is selected.
    pub second: bool,
    /// What pressing the other tab does.
    pub action: Action,
}

impl Switch {
    /// What pressing tab `at` does, or nothing when it is already selected.
    pub fn press(&self, at: usize) -> Option<Action> {
        (((at == 1) != self.second) && at < self.labels.len()).then_some(self.action)
    }
}

/// A button in the bar that moves the current change.
pub struct Step {
    /// The words on the button.
    pub label: &'static str,
    /// What the button does when pressed.
    pub action: Action,
}

/// The heading, place and controls above the comparison.
pub struct Bar<'a> {
    /// The name of the version the comparison starts from.
    pub heading: &'a str,
    /// The number of changes, including the place when there is more than one.
    pub counted: String,
    /// The switch between formatted text and source lines.
    pub mode: Switch,
    /// The switch between the whole file and only the changes, in formatted mode only.
    pub scope: Option<Switch>,
    /// The previous and next buttons, when there is more than one change.
    pub steps: Option<[Step; 2]>,
}

/// What the comparison shows below its bar.
pub enum Body<'a> {
    /// Items in the formatted comparison, in display order.
    Formatted(&'a [Item]),
    /// Plain lines with changed word ranges, in display order.
    Source(&'a [Line]),
    /// Why there is no comparison to draw.
    Say(&'static str),
}

/// The kind of mark on the left of a changed block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// The newer version adds this block.
    Added,
    /// The newer version removes this block.
    Removed,
    /// The newer version edits this block.
    Changed,
}

/// The formatted text and labels of one changed block.
pub struct Change {
    /// The kind of mark on the block.
    pub kind: ChangeKind,
    /// The block's visible label, such as “Added paragraph”.
    pub tag: String,
    /// What a screen reader says about the block.
    pub said: String,
    /// Markdown with word marks, in reading order; a rewrite shows old then new.
    pub pieces: Vec<Marked>,
}

/// One row of the formatted reader, after laying out the folds.
pub enum Formatted<'a> {
    /// A piece of the newer file that hasn't changed.
    Unchanged(&'a str),
    /// A changed block and whether it is the one the person is on.
    Change(&'a Change, bool),
    /// A control hiding unchanged blocks.
    Fold(Fold),
}

/// An unopened fold in the formatted comparison.
pub struct Fold {
    /// The first row it hides; pressing the fold opens it by this index.
    pub first: usize,
    /// The label shown in the document.
    pub label: String,
    /// The action a screen reader names.
    pub spoken: String,
}

/// The destination of a step in the formatted comparison.
pub struct Reveal {
    /// The changed block's row, stable when folds change.
    pub row: usize,
    /// The position of the item that draws the row in the scrolled list.
    pub item: usize,
}

/// The place, switches and open folds for a particular pair of Markdown versions.
pub struct View {
    new: String,
    rows: Vec<Row>,
    changes: Vec<(usize, Change)>,
    lines: Option<Vec<Line>>,
    items: Vec<Item>,
    /// The heading for the version the comparison starts from.
    pub heading: String,
    /// Whether source lines show instead of the formatted file.
    pub source: bool,
    /// Whether unchanged blocks away from changes are folded away.
    pub only: bool,
    at: usize,
    opened: BTreeSet<usize>,
}

impl View {
    /// Compares the two versions, showing the whole formatted file initially.
    pub fn new(old: &str, new: &str, heading: String) -> Self {
        let rows = compare(old, new);
        let opened = BTreeSet::new();
        let items = layout(&rows, false, &opened);
        let changes = rows
            .iter()
            .enumerate()
            .filter_map(|(at, row)| change(old, new, row).map(|change| (at, change)))
            .collect();
        Self {
            new: new.to_string(),
            rows,
            changes,
            lines: lines(old, new),
            items,
            heading,
            source: false,
            only: false,
            at: 0,
            opened,
        }
    }

    /// Applies a key or a bar press, returning the item to scroll to after a formatted step.
    pub fn act(&mut self, action: Action) -> Option<Reveal> {
        match action {
            Action::Next => return self.step(1),
            Action::Previous => return self.step(-1),
            Action::Source => self.source = !self.source,
            Action::Only => {
                self.only = !self.only;
                self.opened.clear();
                self.items = layout(&self.rows, self.only, &self.opened);
            }
        }
        None
    }

    fn step(&mut self, by: isize) -> Option<Reveal> {
        let count = self.changes.len() as isize;
        if count == 0 {
            return None;
        }
        self.at = (self.at as isize + by).rem_euclid(count) as usize;
        if self.source {
            return None;
        }
        let row = self.changes[self.at].0;
        let item = self
            .items
            .iter()
            .position(|item| matches!(item, Item::Rows(rows) if rows.contains(&row)))?;
        Some(Reveal { row, item })
    }

    /// Opens the fold hiding rows starting at `first`.
    pub fn open_fold(&mut self, first: usize) {
        if self.opened.insert(first) {
            self.items = layout(&self.rows, self.only, &self.opened);
        }
    }

    /// The words and controls for the current comparison.
    pub fn bar(&self) -> Bar<'_> {
        let count = self.changes.len();
        let counted = match count {
            0 => "No changes".to_string(),
            1 => "1 change".to_string(),
            n => format!("{n} changes \u{b7} {} of {n}", self.at + 1),
        };
        Bar {
            heading: &self.heading,
            counted,
            mode: Switch {
                labels: ["Formatted", "Source"],
                second: self.source,
                action: Action::Source,
            },
            scope: (!self.source).then_some(Switch {
                labels: ["Whole file", "Only changes"],
                second: self.only,
                action: Action::Only,
            }),
            steps: (count > 1).then_some([
                Step {
                    label: "Previous change",
                    action: Action::Previous,
                },
                Step {
                    label: "Next change",
                    action: Action::Next,
                },
            ]),
        }
    }

    /// Which form of the comparison shows, including what to say without changes.
    pub fn body(&self) -> Body<'_> {
        if self.source {
            match &self.lines {
                None => Body::Say("This file is too long to compare line by line."),
                Some(lines)
                    if lines
                        .iter()
                        .all(|line| matches!(line, Line::Same { .. } | Line::Fold { .. })) =>
                {
                    Body::Say(NOTHING_CHANGED)
                }
                Some(lines) => Body::Source(lines),
            }
        } else if self.changes.is_empty() {
            Body::Say(NOTHING_CHANGED)
        } else {
            Body::Formatted(&self.items)
        }
    }

    /// The text and marks to draw for the given item of the formatted comparison.
    pub fn formatted(&self, item: &Item) -> Formatted<'_> {
        match item {
            Item::Fold { rows } => {
                let count = rows.len();
                let label = if count == 1 {
                    "1 unchanged block".to_string()
                } else {
                    format!("{count} unchanged blocks")
                };
                Formatted::Fold(Fold {
                    first: rows.start,
                    spoken: format!("Show {label}"),
                    label: format!("\u{22ef} {label}"),
                })
            }
            Item::Rows(rows) => {
                if let Ok(at) = self
                    .changes
                    .binary_search_by_key(&rows.start, |(row, _)| *row)
                {
                    return Formatted::Change(&self.changes[at].1, at == self.at);
                }
                let Row::Same { new: start } = &self.rows[rows.start] else {
                    unreachable!("a run of unchanged rows")
                };
                let Row::Same { new: end } = &self.rows[rows.end - 1] else {
                    unreachable!("a run of unchanged rows")
                };
                Formatted::Unchanged(&self.new[start.start..end.end])
            }
        }
    }
}

/// What a fold over unchanged source lines says; it has no press action.
pub fn source_fold(lines: usize) -> String {
    if lines == 1 {
        "\u{22ef} 1 unchanged line".to_string()
    } else {
        format!("\u{22ef} {lines} unchanged lines")
    }
}

fn change(old: &str, new: &str, row: &Row) -> Option<Change> {
    let (kind, tag, said, pieces) = match row {
        Row::Same { .. } => return None,
        Row::Added { new: range, kind } => {
            let source = &new[range.clone()];
            let tag = tag("Added", *kind);
            let said = format!("{tag}: {}", source.trim());
            (ChangeKind::Added, tag, said, vec![unmarked(source)])
        }
        Row::Removed { old: range, kind } => {
            let source = &old[range.clone()];
            let tag = tag("Removed", *kind);
            let said = format!("{tag}: {}", source.trim());
            (ChangeKind::Removed, tag, said, vec![struck(source, *kind)])
        }
        Row::Changed {
            kind,
            phrases: Some(phrases),
            ..
        } => {
            let tag = tag("Changed", *kind);
            let said = format!("{tag}. {}", spoken(phrases));
            (ChangeKind::Changed, tag, said, vec![marked(phrases)])
        }
        Row::Changed {
            old: was,
            new: now,
            kind,
            phrases: None,
        } => {
            let (was, now) = (&old[was.clone()], &new[now.clone()]);
            let tag = tag("Changed", *kind);
            let said = format!("{tag}. Was: {} Now: {}", was.trim(), now.trim());
            let mut added = unmarked(now);
            added.added.push(0..now.len());
            (
                ChangeKind::Changed,
                tag,
                said,
                vec![struck(was, *kind), added],
            )
        }
    };
    Some(Change {
        kind,
        tag,
        said,
        pieces,
    })
}

fn unmarked(source: &str) -> Marked {
    Marked {
        source: source.to_string(),
        removed: Vec::new(),
        added: Vec::new(),
    }
}

/// What a change is, as its tag and a screen reader name it: “Changed
/// paragraph”, “Added list item”.
fn tag(what: &str, kind: BlockKind) -> String {
    let block = match kind {
        BlockKind::Heading => "heading",
        BlockKind::Paragraph => "paragraph",
        BlockKind::ListItem => "list item",
        BlockKind::Code => "code block",
        BlockKind::Table => "table",
        BlockKind::Quote => "quote",
        BlockKind::Other => "block",
    };
    format!("{what} {block}")
}

/// A changed block's phrases as a screen reader says them.
fn spoken(phrases: &[Phrase]) -> String {
    phrases
        .iter()
        .filter_map(|phrase| match phrase {
            Phrase::Same(_) => None,
            Phrase::Replaced { removed, added } => {
                Some(match (removed.is_empty(), added.is_empty()) {
                    (false, false) => {
                        format!("Replaced \u{201c}{removed}\u{201d} with \u{201c}{added}\u{201d}.")
                    }
                    (false, true) => format!("Removed \u{201c}{removed}\u{201d}."),
                    (true, false) => format!("Added \u{201c}{added}\u{201d}."),
                    (true, true) => String::new(),
                })
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
