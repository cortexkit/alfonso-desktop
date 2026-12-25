//! The files and rows of a change set an agent sent, opened in the reader.

use std::ops::Range;

use crate::unified_diff::{self, Changes, DiffLine, FileChanges, FileStatus, Hunk};

/// What the reader says when a change card did not come with its diff.
pub const NO_DIFF: &str = "These changes came without their diff, so they can\u{2019}t be shown.";

/// What the reader says when the diff holds no file it can show.
pub const NO_FILES: &str = "These changes name no file this app can read.";

/// What the reader says when the diff is not text.
pub const NOT_TEXT: &str = "These changes aren\u{2019}t text.";

/// The reader's link to the pull request, commit, or range on GitHub.
pub const OPEN_ON_GITHUB: &str = "Open on GitHub";

/// The narrowest the changes column may be and still show old and new side
/// by side; narrower, the two halves would wrap almost every line.
pub const SIDE_BY_SIDE: f32 = 900.;

/// The file list's width on the left: this share of the view, within these
/// bounds, so a narrow view keeps most of its width for the changes.
const FILES_SHARE: f32 = 0.3;
const FILES_NARROWEST: f32 = 180.;
const FILES_WIDEST: f32 = 270.;

/// The file list's width in a view `width` wide.
pub fn files_width(width: f32) -> f32 {
    (width * FILES_SHARE).clamp(FILES_NARROWEST, FILES_WIDEST)
}

/// The space between one file's frame and the next.
pub const FILE_GAP: f32 = 16.;

/// The reader's width for changes when the person hasn't chosen one: wide
/// enough, where the window is, for old and new side by side with room for
/// about 75 letters in each half.
pub const READER_WIDTH: f32 = 1500.;

/// How far an arrow key scrolls the changes.
const ARROW_STEP: f32 = 40.;

/// Whether the changes column, to the right of the file list, fits both sides.
pub fn side_by_side(width: f32) -> bool {
    width - files_width(width) >= SIDE_BY_SIDE
}

/// One row of the opened changes, by where it is in the diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A file's name and totals.
    Head(usize),
    /// Why a file shows no lines: it is binary, or it changed only its name.
    Note(usize),
    /// Where a hunk of a file starts.
    Hunk(usize, usize),
    /// A line of a hunk: in one column the hunk's line at that place; side
    /// by side, the pair at that place in the hunk’s pairs.
    Line(usize, usize, usize),
    /// The space after a file.
    Gap(usize),
}

/// Side by side, each hunk's rows as places in its lines: the old line on
/// the left, the new on the right. Kept by file, then hunk.
type Pairs = Vec<Vec<Vec<(Option<usize>, Option<usize>)>>>;

/// Which file the file list marks, and `n` and `p` move on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The file the person went to, from the list or with a key. The list
    /// may not be able to bring it to the top, as when the files after it
    /// are short, so it is kept rather than read back from the scroll.
    File(usize),
    /// The file whose rows are at the top, after the person scrolled.
    Top,
}

/// The laid-out rows and the file marked in the list. The reader supplies
/// its top row when the person is following the scroll.
pub struct Rows {
    pairs: Pairs,
    shown: Shown,
    side_by_side: bool,
    rows: Vec<Row>,
}

impl Rows {
    /// Prepares one column of rows and the pairs for a wider reader.
    pub fn new(changes: &Changes) -> Self {
        let pairs = changes
            .files
            .iter()
            .map(|file| file.hunks.iter().map(pairs_of).collect())
            .collect();
        let mut rows = Self {
            pairs,
            shown: Shown::File(0),
            side_by_side: false,
            rows: Vec::new(),
        };
        rows.lay_out(changes, false);
        rows
    }

    /// The rows in the order the reader shows them.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Whether the rows show old and new side by side.
    pub fn is_side_by_side(&self) -> bool {
        self.side_by_side
    }

    /// The old and new line's places in their hunk at a side-by-side row.
    pub fn pair(&self, file: usize, hunk: usize, row: usize) -> (Option<usize>, Option<usize>) {
        self.pairs[file][hunk][row]
    }

    /// Builds the rows for one column or side by side.
    fn lay_out(&mut self, changes: &Changes, side_by_side: bool) {
        self.side_by_side = side_by_side;
        self.rows.clear();
        for (f, file) in changes.files.iter().enumerate() {
            self.rows.push(Row::Head(f));
            if file.binary || file.hunks.is_empty() {
                self.rows.push(Row::Note(f));
            }
            for (h, hunk) in file.hunks.iter().enumerate() {
                self.rows.push(Row::Hunk(f, h));
                let count = if side_by_side {
                    self.pairs[f][h].len()
                } else {
                    hunk.lines.len()
                };
                self.rows.extend((0..count).map(|at| Row::Line(f, h, at)));
            }
            self.rows.push(Row::Gap(f));
        }
    }

    /// Changes the form, returning the row to scroll to when the list is reset.
    pub fn relayout(&mut self, changes: &Changes, wide: bool, top: usize) -> Option<usize> {
        let shown = self.current(top);
        self.lay_out(changes, wide);
        if shown > 0 { self.go_to(shown) } else { None }
    }

    /// The file the list marks: the one the person went to, or after they
    /// scrolled, the one at the top.
    pub fn current(&self, top: usize) -> usize {
        if let Shown::File(file) = self.shown {
            return file;
        }
        self.rows.get(top).map_or(0, |row| match *row {
            Row::Head(f) | Row::Note(f) | Row::Hunk(f, _) | Row::Line(f, _, _) | Row::Gap(f) => f,
        })
    }

    /// Marks file `file` and returns the row with its name to scroll to.
    pub fn go_to(&mut self, file: usize) -> Option<usize> {
        self.shown = Shown::File(file);
        self.rows.iter().position(|row| *row == Row::Head(file))
    }

    /// Follows the top row after the person scrolls.
    pub fn follow_top(&mut self) {
        self.shown = Shown::Top;
    }
}

/// What a key does in the opened changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// Brings a file to the top of the reader and marks it in the list.
    File(usize),
    /// Scrolls the list by this many points, down if positive.
    Scroll(f32),
}

/// The opened changes' keys: n and p move between files, Home and End go
/// to the first and last, and arrows and Page Up and Down scroll.
pub fn key(key: &str, files: usize, current: usize) -> Option<Key> {
    Some(match key {
        "n" if files > 0 => Key::File((current + 1).min(files - 1)),
        "p" => Key::File(current.saturating_sub(1)),
        "home" => Key::File(0),
        "end" if files > 0 => Key::File(files - 1),
        "down" => Key::Scroll(ARROW_STEP),
        "up" => Key::Scroll(-ARROW_STEP),
        "pagedown" => Key::Scroll(ARROW_STEP * 10.),
        "pageup" => Key::Scroll(-ARROW_STEP * 10.),
        _ => return None,
    })
}

/// A file's path and, for a rename, its old path followed by its new name.
pub fn path_line<'a>(path: &'a str, from: Option<&'a str>) -> (Option<&'a str>, &'a str) {
    (from, if from.is_some() { name_of(path) } else { path })
}

/// A path's last part, its file name.
pub fn name_of(path: &str) -> &str {
    crate::paths::name(path)
}

/// The whole path to show in the file list, cutting it at its start when
/// it does not fit so similarly named files keep their nearest folders.
pub fn file_list_path(file: &FileChanges) -> &str {
    &file.path
}

/// The screen reader's name for a file in the list.
pub fn file_button_words(file: &FileChanges) -> String {
    format!("Go to {}", file.path)
}

/// The count cells, added then removed, omitting counts the record does not give.
pub fn totals(added: Option<u64>, removed: Option<u64>) -> (Option<String>, Option<String>) {
    (
        added.map(|n| format!("+{n}")),
        removed.map(|n| format!("\u{2212}{n}")),
    )
}

/// Lines added and removed, for a screen reader: ", 45 lines added, 8
/// removed". Empty when the record gives neither.
pub fn totals_words(added: Option<u64>, removed: Option<u64>) -> String {
    match (added, removed) {
        (Some(added), Some(removed)) => format!(", {added} lines added, {removed} removed"),
        (Some(added), None) => format!(", {added} lines added"),
        (None, Some(removed)) => format!(", {removed} lines removed"),
        (None, None) => String::new(),
    }
}

/// Where a hunk starts, as git writes it, with the part of the file it is
/// in: "@@ -118 +118 @@ fn place_row(".
pub fn hunk_words(hunk: &Hunk) -> String {
    match &hunk.section {
        Some(section) => format!(
            "@@ \u{2212}{} +{} @@ {section}",
            hunk.old_start, hunk.new_start
        ),
        None => format!("@@ \u{2212}{} +{} @@", hunk.old_start, hunk.new_start),
    }
}

/// A file's lines added and removed, counted from its hunks.
pub fn counted(file: &FileChanges) -> (u64, u64) {
    file.hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .fold((0, 0), |(added, removed), line| match line {
            DiffLine::Added { .. } => (added + 1, removed),
            DiffLine::Removed { .. } => (added, removed + 1),
            DiffLine::Same { .. } => (added, removed),
        })
}

/// A hunk's side-by-side rows, as places in its lines.
fn pairs_of(hunk: &Hunk) -> Vec<(Option<usize>, Option<usize>)> {
    let place = |line: &DiffLine| {
        hunk.lines
            .iter()
            .position(|held| std::ptr::eq(held, line))
            .expect("a pair names a line of its own hunk")
    };
    unified_diff::side_by_side(hunk)
        .into_iter()
        .map(|row| (row.old.map(place), row.new.map(place)))
        .collect()
}

/// What replaces the totals for a binary file.
pub const BINARY: &str = "Binary";

/// What the file says in place of its lines when it has none to show.
pub fn note_words(file: &FileChanges) -> &'static str {
    if file.binary {
        "A binary file. Its changes aren\u{2019}t shown."
    } else {
        match file.status {
            FileStatus::Renamed => "Renamed, with nothing changed inside.",
            FileStatus::Copied => "Copied, with nothing changed inside.",
            _ => "No lines changed.",
        }
    }
}

/// Which side of a change the reader shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The file before the change.
    Old,
    /// The file after the change.
    New,
}

/// What a line's colour and sign tell the reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// A line that didn't change.
    Same,
    /// A line removed from the old file.
    Removed,
    /// A line added to the new file.
    Added,
}

/// What to draw for a line, whether in one column or side by side.
pub struct Line<'a> {
    /// Its number on the side it shows on.
    pub number: u32,
    /// The sign before its text.
    pub sign: &'static str,
    /// The text as held in the diff.
    pub text: &'a str,
    /// The byte ranges of the words that changed.
    pub words: &'a [Range<usize>],
    /// Whether it is added, removed, or unchanged.
    pub kind: LineKind,
}

/// The old and the new line number of a line shown in one column; a removed
/// line has no new number and an added line no old one.
pub fn line_numbers(line: &DiffLine) -> (Option<u32>, Option<u32>) {
    match line {
        DiffLine::Same { old, new, .. } => (Some(*old), Some(*new)),
        DiffLine::Removed { old, .. } => (Some(*old), None),
        DiffLine::Added { new, .. } => (None, Some(*new)),
    }
}

/// What to show for a line in one column, which has a line-number column for
/// each side.
pub fn whole_line(line: &DiffLine) -> Line<'_> {
    half_line(line, whole_side(line))
}

/// In one column, context and removals come from the old side, additions from the new.
pub fn whole_side(line: &DiffLine) -> Side {
    if matches!(line, DiffLine::Added { .. }) {
        Side::New
    } else {
        Side::Old
    }
}

/// The source on one side of a hunk, including unchanged context. A removed
/// line can open a multiline token only on the old side, and vice versa.
pub fn source_lines(hunk: &Hunk, side: Side) -> impl Iterator<Item = (u32, &str)> {
    hunk.lines
        .iter()
        .filter_map(move |line| match (line, side) {
            (DiffLine::Added { .. }, Side::Old) | (DiffLine::Removed { .. }, Side::New) => None,
            _ => {
                let line = half_line(line, side);
                Some((line.number, line.text))
            }
        })
}

/// What to show for a line on one side, including the number on that side.
pub fn half_line(line: &DiffLine, side: Side) -> Line<'_> {
    match line {
        DiffLine::Same { old, new, text } => Line {
            number: if side == Side::Old { *old } else { *new },
            sign: " ",
            text,
            words: &[],
            kind: LineKind::Same,
        },
        DiffLine::Removed { old, text, words } => Line {
            number: *old,
            sign: "\u{2212}",
            text,
            words,
            kind: LineKind::Removed,
        },
        DiffLine::Added { new, text, words } => Line {
            number: *new,
            sign: "+",
            text,
            words,
            kind: LineKind::Added,
        },
    }
}

/// `text` with each tab as four spaces, and `words`, byte ranges in it,
/// moved to the same characters in the result. Ranges that don't fall on
/// character boundaries are dropped rather than drawn wrong.
pub fn expand_tabs(text: &str, words: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    if !text.contains('\t') {
        let words = words
            .iter()
            .filter(|range| {
                range.start < range.end
                    && range.end <= text.len()
                    && text.is_char_boundary(range.start)
                    && text.is_char_boundary(range.end)
            })
            .cloned()
            .collect();
        return (text.to_string(), words);
    }
    let mut shown = String::with_capacity(text.len() + 12);
    // Where each byte of `text`, and its end, landed in `shown`.
    let mut at = Vec::with_capacity(text.len() + 1);
    for (i, ch) in text.char_indices() {
        while at.len() < i {
            at.push(shown.len());
        }
        at.push(shown.len());
        if ch == '\t' {
            shown.push_str("    ");
        } else {
            shown.push(ch);
        }
    }
    while at.len() <= text.len() {
        at.push(shown.len());
    }
    let words = words
        .iter()
        .filter(|range| {
            range.start < range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end)
        })
        .map(|range| at[range.start]..at[range.end])
        .collect();
    (shown, words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunk_source_contains_only_the_lines_on_that_side() {
        let changes = crate::unified_diff::parse(concat!(
            "--- a/sample.rs\n+++ b/sample.rs\n@@ -11,2 +12,3 @@\n",
            "-/* old\n+// new\n+fn extra() {}\n same\n",
        ));
        let hunk = &changes.files[0].hunks[0];
        assert_eq!(
            source_lines(hunk, Side::Old).collect::<Vec<_>>(),
            [(11, "/* old"), (12, "same")]
        );
        assert_eq!(
            source_lines(hunk, Side::New).collect::<Vec<_>>(),
            [(12, "// new"), (13, "fn extra() {}"), (14, "same")]
        );
    }

    /// The file list takes a share of the view, never so much that a narrow
    /// view has little left for the changes, nor more than its paths need.
    #[test]
    fn the_file_list_takes_a_bounded_share_of_the_view() {
        assert_eq!(files_width(500.), FILES_NARROWEST);
        assert!((files_width(700.) - 210.).abs() < 0.01);
        assert_eq!(files_width(1400.), FILES_WIDEST);
        // The reader's own width for changes leaves room for side by side.
        assert!(READER_WIDTH - files_width(READER_WIDTH) >= SIDE_BY_SIDE);
    }

    /// Tabs show as four spaces, and a changed word after a tab stays on the
    /// same characters.
    #[test]
    fn a_tab_moves_the_marks_with_it() {
        let (shown, words) = expand_tabs("\tlet x = 1;", std::slice::from_ref(&(5..6)));
        assert_eq!(shown, "    let x = 1;");
        assert_eq!(&shown[words[0].clone()], "x");
        // A mark past the line's end is dropped; the one inside it stays.
        let (shown, words) = expand_tabs("plain", &[(0..5), (3..9)]);
        assert_eq!(shown, "plain");
        assert_eq!(words.len(), 1);
        assert_eq!(words[0], 0..5);
    }
}
