use std::iter::Peekable;
use std::ops::Range;
use std::str::Lines;

use similar::{ChangeTag, TextDiff};

/// A unified diff read into files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub files: Vec<FileChanges>,
}

/// One file's part of the diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChanges {
    /// The file's path after the change (without `b/`), or before a deletion.
    pub path: String,
    /// The path before, when the file was renamed or copied.
    pub from: Option<String>,
    /// What happened to the file as a whole.
    pub status: FileStatus,
    /// Git reported the file as binary; there are no hunks to show.
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The starting line in the old file, from 1 (0 for the absent side).
    pub old_start: u32,
    /// The starting line in the new file, from 1 (0 for the absent side).
    pub new_start: u32,
    /// The trimmed text after the second `@@`, usually the enclosing function.
    pub section: Option<String>,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    /// An unchanged line, with its number in the old and the new file.
    Same { old: u32, new: u32, text: String },
    /// `words` are byte ranges of changes against the paired line, if any:
    /// none where the two lines share too little to compare word by word.
    Removed {
        old: u32,
        text: String,
        words: Vec<Range<usize>>,
    },
    /// `words` are byte ranges of changes against the paired line, if any.
    Added {
        new: u32,
        text: String,
        words: Vec<Range<usize>>,
    },
}

/// One row of the side-by-side layout. An unchanged line is on both sides.
/// The i-th removal in a run pairs with the i-th addition immediately after
/// the run. Extra lines on either side have no partner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideRow<'a> {
    pub old: Option<&'a DiffLine>,
    pub new: Option<&'a DiffLine>,
}

pub fn side_by_side(hunk: &Hunk) -> Vec<SideRow<'_>> {
    let mut rows = Vec::new();
    let mut lines = hunk.lines.as_slice();
    while let Some(first) = lines.first() {
        if matches!(first, DiffLine::Same { .. }) {
            rows.push(SideRow {
                old: Some(first),
                new: Some(first),
            });
            lines = &lines[1..];
        } else {
            let (old_len, new_len) = change_run(lines);
            let removed = &lines[..old_len];
            let added = &lines[old_len..old_len + new_len];
            rows.extend((0..old_len.max(new_len)).map(|i| SideRow {
                old: removed.get(i),
                new: added.get(i),
            }));
            lines = &lines[old_len + new_len..];
        }
    }
    rows
}

/// Reads a unified diff, skipping text and hunks it can't read. A readable
/// file header is kept even if there are no readable hunks for it.
pub fn parse(text: &str) -> Changes {
    let mut lines = text.lines().peekable();
    let mut files = Vec::new();
    while let Some(line) = lines.next() {
        let (header, in_header) = if let Some(paths) = line.strip_prefix("diff --git ") {
            (FileHeader::from_git_paths(paths), true)
        } else if starts_patch(line, &mut lines) {
            let mut header = FileHeader::new(None, None);
            header.read(line);
            header.read(lines.next().unwrap_or_default());
            (header, false)
        } else {
            continue;
        };
        if let Some(file) = parse_file(header, in_header, &mut lines) {
            files.push(file);
        }
    }
    Changes { files }
}

type Input<'a> = Peekable<Lines<'a>>;

fn starts_patch(line: &str, rest: &mut Input<'_>) -> bool {
    line.starts_with("--- ") && rest.peek().is_some_and(|line| line.starts_with("+++ "))
}

fn parse_file(
    mut header: FileHeader,
    mut in_header: bool,
    lines: &mut Input<'_>,
) -> Option<FileChanges> {
    let mut hunks = Vec::new();
    let mut binary = false;
    while let Some(&line) = lines.peek() {
        if line.starts_with("diff --git ") {
            break;
        }
        if !in_header && line.starts_with("--- ") {
            let mut rest = lines.clone();
            rest.next();
            if starts_patch(line, &mut rest) {
                break;
            }
        }
        lines.next();
        if line.starts_with("@@") {
            in_header = false;
            if let Some(hunk) = parse_hunk(line, lines) {
                hunks.push(hunk);
            }
        } else if in_header {
            if line == "GIT binary patch" {
                binary = true;
                while lines
                    .next_if(|line| !line.starts_with("diff --git "))
                    .is_some()
                {}
                break;
            }
            if line.starts_with("Binary files ") && line.ends_with(" differ") {
                binary = true;
                break;
            }
            header.read(line);
            if line.starts_with("+++ ") {
                in_header = false;
            }
        }
    }
    header.finish(hunks, binary)
}

struct FileHeader {
    before: Option<String>,
    after: Option<String>,
    status: FileStatus,
}

impl FileHeader {
    fn new(before: Option<String>, after: Option<String>) -> Self {
        Self {
            before,
            after,
            status: FileStatus::Modified,
        }
    }

    fn from_git_paths(paths: &str) -> Self {
        let pair = if paths.starts_with('"') {
            unquote(paths).and_then(|(old, tail)| Some((old, path(tail.strip_prefix(' ')?)?)))
        } else if let Some((old, _)) = paths.split_once(" \"b/") {
            // A quoted name gives the separator even if the old name has spaces.
            path(&paths[old.len() + 1..]).map(|new_path| (old.to_owned(), new_path))
        } else {
            // Unquoted names can contain ` b/`. Prefer a split where the two
            // paths are the same; rename, copy, and patch headers can override it.
            let mut splits = paths.match_indices(" b/");
            let first = splits.next();
            first
                .into_iter()
                .chain(splits)
                .find(|&(i, _)| paths[..i].strip_prefix("a/") == Some(&paths[i + 3..]))
                .or(first)
                .map(|(i, _)| (paths[..i].to_owned(), paths[i + 1..].to_owned()))
        };
        pair.map_or_else(
            || Self::new(None, None),
            |(old, new)| Self::new(Some(strip_prefix(old, "a/")), Some(strip_prefix(new, "b/"))),
        )
    }

    fn read(&mut self, line: &str) {
        if line.starts_with("new file mode ") {
            self.status = FileStatus::Added;
        } else if line.starts_with("deleted file mode ") {
            self.status = FileStatus::Deleted;
        } else if let Some(raw) = line.strip_prefix("--- ") {
            if let Some(old) = patch_path(raw) {
                if old == "/dev/null" {
                    self.status = FileStatus::Added;
                } else {
                    self.before = Some(strip_prefix(old, "a/"));
                }
            }
        } else if let Some(raw) = line.strip_prefix("+++ ") {
            if let Some(new) = patch_path(raw) {
                if new == "/dev/null" {
                    self.status = FileStatus::Deleted;
                } else {
                    self.after = Some(strip_prefix(new, "b/"));
                }
            }
        } else if let Some(raw) = line.strip_prefix("rename from ") {
            self.status = FileStatus::Renamed;
            self.before = path(raw).or(self.before.take());
        } else if let Some(raw) = line.strip_prefix("rename to ") {
            self.status = FileStatus::Renamed;
            self.after = path(raw).or(self.after.take());
        } else if let Some(raw) = line.strip_prefix("copy from ") {
            self.status = FileStatus::Copied;
            self.before = path(raw).or(self.before.take());
        } else if let Some(raw) = line.strip_prefix("copy to ") {
            self.status = FileStatus::Copied;
            self.after = path(raw).or(self.after.take());
        }
    }

    fn finish(self, hunks: Vec<Hunk>, binary: bool) -> Option<FileChanges> {
        let (path, from) = match self.status {
            FileStatus::Deleted => (self.before.or(self.after)?, None),
            FileStatus::Renamed | FileStatus::Copied => (self.after?, self.before),
            _ => (self.after.or(self.before)?, None),
        };
        Some(FileChanges {
            path,
            from,
            status: self.status,
            binary,
            hunks,
        })
    }
}

fn strip_prefix(mut path: String, prefix: &str) -> String {
    if path.starts_with(prefix) {
        path.drain(..prefix.len());
    }
    path
}

fn patch_path(raw: &str) -> Option<String> {
    // GNU diff follows the name with a tab and a timestamp. Git can also put a
    // tab after an unquoted name with spaces; tabs in names themselves are quoted.
    if raw.starts_with('"') {
        path(raw)
    } else {
        path(raw.split('\t').next()?)
    }
}

fn path(raw: &str) -> Option<String> {
    if raw.starts_with('"') {
        unquote(raw).map(|(name, _)| name)
    } else {
        (!raw.is_empty()).then(|| raw.to_owned())
    }
}

fn unquote(raw: &str) -> Option<(String, &str)> {
    let mut bytes = Vec::new();
    let mut chars = raw.strip_prefix('"')?.bytes();
    while let Some(byte) = chars.next() {
        bytes.push(match byte {
            b'"' => {
                let tail = raw.get(raw.len() - chars.len()..)?;
                return Some((String::from_utf8_lossy(&bytes).into_owned(), tail));
            }
            b'\\' => match chars.next()? {
                escaped @ (b'"' | b'\\') => escaped,
                b'a' => b'\x07',
                b'b' => b'\x08',
                b'f' => b'\x0c',
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'v' => b'\x0b',
                first @ b'0'..=b'3' => {
                    let second = chars.next()?;
                    let third = chars.next()?;
                    if !matches!((second, third), (b'0'..=b'7', b'0'..=b'7')) {
                        return None;
                    }
                    (first - b'0') * 64 + (second - b'0') * 8 + (third - b'0')
                }
                _ => return None,
            },
            literal => literal,
        });
    }
    None
}

const NO_NEWLINE: &str = "\\ No newline at end of file";

struct LineRange {
    next: u32,
    remaining: u32,
}

impl LineRange {
    fn parse(raw: &str) -> Option<Self> {
        let (start, count) = match raw.split_once(',') {
            Some((start, count)) => (start, count.parse::<u32>().ok()?),
            None => (raw, 1),
        };
        let next = start.parse::<u32>().ok()?;
        next.checked_add(count.saturating_sub(1))?;
        Some(Self {
            next,
            remaining: count,
        })
    }

    fn take(&mut self) -> Option<u32> {
        self.remaining = self.remaining.checked_sub(1)?;
        let number = self.next;
        self.next = number.saturating_add(1);
        Some(number)
    }
}

fn parse_hunk(header: &str, input: &mut Input<'_>) -> Option<Hunk> {
    let (ranges, section) = header.strip_prefix("@@ ")?.split_once(" @@")?;
    let mut ranges = ranges.split_ascii_whitespace();
    let mut old = LineRange::parse(ranges.next()?.strip_prefix('-')?)?;
    let mut new = LineRange::parse(ranges.next()?.strip_prefix('+')?)?;
    if ranges.next().is_some() {
        return None;
    }
    let old_start = old.next;
    let new_start = new.next;
    let section = section.trim();

    // Only commit to the body once both counts match. A truncated hunk must
    // not swallow the next file's headers while looking for more lines.
    let mut body = input.clone();
    let mut lines = Vec::new();
    while old.remaining > 0 || new.remaining > 0 {
        let line = body.next()?;
        if line == NO_NEWLINE {
            continue;
        }
        lines.push(match line.split_at_checked(1)? {
            (" ", text) => DiffLine::Same {
                old: old.take()?,
                new: new.take()?,
                text: text.to_owned(),
            },
            ("-", text) => DiffLine::Removed {
                old: old.take()?,
                text: text.to_owned(),
                words: Vec::new(),
            },
            ("+", text) => DiffLine::Added {
                new: new.take()?,
                text: text.to_owned(),
                words: Vec::new(),
            },
            _ => return None,
        });
    }
    *input = body;
    mark_words(&mut lines);
    Some(Hunk {
        old_start,
        new_start,
        section: (!section.is_empty()).then(|| section.to_owned()),
        lines,
    })
}

fn change_run(lines: &[DiffLine]) -> (usize, usize) {
    let old_len = lines
        .iter()
        .take_while(|line| matches!(line, DiffLine::Removed { .. }))
        .count();
    let new_len = lines[old_len..]
        .iter()
        .take_while(|line| matches!(line, DiffLine::Added { .. }))
        .count();
    (old_len, new_len)
}

fn mark_words(mut lines: &mut [DiffLine]) {
    while let Some(first) = lines.first() {
        if matches!(first, DiffLine::Same { .. }) {
            lines = &mut lines[1..];
        } else {
            let (old_len, new_len) = change_run(lines);
            let (removed, tail) = lines.split_at_mut(old_len);
            let (added, rest) = tail.split_at_mut(new_len);
            for (old, new) in removed.iter_mut().zip(added) {
                mark_pair(old, new);
            }
            lines = rest;
        }
    }
}

fn mark_pair(old: &mut DiffLine, new: &mut DiffLine) {
    let (
        DiffLine::Removed {
            text: old_text,
            words: old_words,
            ..
        },
        DiffLine::Added {
            text: new_text,
            words: new_words,
            ..
        },
    ) = (old, new)
    else {
        return;
    };
    // Diff the chosen pair as two single-line slices (even if one is empty).
    // A diff of the entire run could align lines differently from the view.
    let old_line = [old_text.as_str()];
    let new_line = [new_text.as_str()];
    let diff = TextDiff::from_slices(&old_line, &new_line);
    for op in diff.ops() {
        for change in diff.iter_inline_changes(op) {
            let words = match change.tag() {
                ChangeTag::Delete => &mut *old_words,
                ChangeTag::Insert => &mut *new_words,
                ChangeTag::Equal => continue,
            };
            let mut offset = 0;
            for (emphasized, value) in change.iter_strings_lossy() {
                let end = offset + value.len();
                if emphasized && offset < end {
                    words.push(offset..end);
                }
                offset = end;
            }
        }
    }
    // Two lines that share too little have no marks: all of both changed, and
    // the colour behind a removed or an added line says that already.
    trim_marks((old_text, old_words), (new_text, new_words));
}

/// Takes the spaces off both ends of every mark, so that indentation is never
/// marked, and leaves out a mark of spaces alone. Where spaces are all that
/// changed between the two lines, they are what the marks show.
fn trim_marks(old: (&str, &mut Vec<Range<usize>>), new: (&str, &mut Vec<Range<usize>>)) {
    let words = |text: &str, mark: &Range<usize>| {
        let marked = &text[mark.clone()];
        let start = mark.start + marked.len() - marked.trim_start().len();
        start..start + marked.trim().len()
    };
    let mut sides = [old, new];
    let in_words = sides
        .iter()
        .any(|(text, marks)| marks.iter().any(|mark| !words(text, mark).is_empty()));
    if !in_words {
        return;
    }
    for (text, marks) in &mut sides {
        for mark in marks.iter_mut() {
            *mark = words(text, mark);
        }
        marks.retain(|mark| !mark.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODIFIED: &str = include_str!("../../../fixtures/unified-diff/modified.diff");
    const STATUSES: &str = include_str!("../../../fixtures/unified-diff/statuses.diff");
    const UNTERMINATED: &str = include_str!("../../../fixtures/unified-diff/no-newline.diff");
    const PLAIN: &str = include_str!("../../../fixtures/unified-diff/plain.diff");

    #[test]
    fn reads_two_hunks_after_the_commit_header() {
        let diff = parse(MODIFIED);
        let [file] = diff.files.as_slice() else {
            panic!("expected one file: {diff:?}")
        };
        assert_eq!(file.path, "src/options.rs");
        assert_eq!(file.status, FileStatus::Modified);
        let [first, second] = file.hunks.as_slice() else {
            panic!("expected two hunks")
        };
        assert_eq!(
            (first.old_start, first.new_start, first.section.as_deref()),
            (4, 4, Some("fn options() {"))
        );
        assert_eq!(
            (
                second.old_start,
                second.new_start,
                second.section.as_deref()
            ),
            (21, 22, Some("fn description() {"))
        );

        let sequence = |hunk: &Hunk| {
            hunk.lines
                .iter()
                .map(|line| match line {
                    DiffLine::Same { old, new, .. } => (Some(*old), Some(*new)),
                    DiffLine::Removed { old, .. } => (Some(*old), None),
                    DiffLine::Added { new, .. } => (None, Some(*new)),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sequence(first),
            [
                (Some(4), Some(4)),
                (Some(5), None),
                (Some(6), None),
                (None, Some(5)),
                (None, Some(6)),
                (None, Some(7)),
                (Some(7), Some(8)),
            ]
        );
        assert_eq!(
            sequence(second),
            [(Some(21), Some(22)), (Some(22), None), (None, Some(23))]
        );
        assert_eq!(
            first.lines[0],
            DiffLine::Same {
                old: 4,
                new: 4,
                text: "before".to_owned()
            }
        );
    }

    #[test]
    fn marks_the_changed_words_only_on_paired_lines() {
        let diff = parse(MODIFIED);
        let lines = &diff.files[0].hunks[0].lines;
        let DiffLine::Removed {
            text: old,
            words: old_words,
            ..
        } = &lines[1]
        else {
            panic!("expected a removed line");
        };
        let DiffLine::Added {
            text: new,
            words: new_words,
            ..
        } = &lines[3]
        else {
            panic!("expected an added line");
        };
        assert_eq!(old_words.as_slice(), std::slice::from_ref(&(13..16)));
        assert_eq!(new_words.as_slice(), std::slice::from_ref(&(13..18)));
        assert_eq!(&old[old_words[0].clone()], "red");
        assert_eq!(&new[new_words[0].clone()], "green");
        assert_eq!(
            lines[5],
            DiffLine::Added {
                new: 7,
                text: "extra explanation".to_owned(),
                words: vec![],
            }
        );
    }

    /// The text of each mark in the removed and the added line of a pair.
    fn marks(old: &str, new: &str) -> [Vec<String>; 2] {
        let diff = parse(&format!("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-{old}\n+{new}\n"));
        let lines = &diff.files[0].hunks[0].lines;
        [0, 1].map(|at| match &lines[at] {
            DiffLine::Removed { text, words, .. } | DiffLine::Added { text, words, .. } => words
                .iter()
                .map(|mark| text[mark.clone()].to_owned())
                .collect(),
            DiffLine::Same { .. } => panic!("a changed line"),
        })
    }

    #[test]
    fn lines_that_share_too_little_have_no_marks() {
        let none: [Vec<String>; 2] = Default::default();
        assert_eq!(
            marks(
                "        return cache.lookup(key);",
                "    log::warn!(\"nothing was found\");"
            ),
            none
        );
        assert_eq!(marks("", "    let total = 3;"), none);
    }

    #[test]
    fn a_mark_covers_words_and_never_the_spaces_at_its_ends() {
        assert_eq!(
            marks(
                "    let shown = picked(list, 3);",
                "        let shown = picked(list, 4);"
            ),
            [vec!["3);"], vec!["4);"]],
            "the deeper indentation isn't marked beside a changed word"
        );
        for side in marks(
            "one two three four five",
            "one two and a half three four five",
        ) {
            for mark in side {
                assert_eq!(mark, mark.trim());
                assert!(!mark.is_empty());
            }
        }
        // Where only the spaces changed, they are marked.
        let [old, new] = marks("  let total = 3;", "      let total = 3;");
        let marked = [old, new].concat();
        assert!(!marked.is_empty());
        assert!(
            marked.iter().all(|mark| mark.trim().is_empty()),
            "{marked:?}"
        );
    }

    #[test]
    fn aligns_unequal_runs_by_position() {
        let diff = parse(MODIFIED);
        let hunk = &diff.files[0].hunks[0];
        let row = |old: Option<usize>, new: Option<usize>| SideRow {
            old: old.map(|i| &hunk.lines[i]),
            new: new.map(|i| &hunk.lines[i]),
        };
        assert_eq!(
            side_by_side(hunk),
            [
                row(Some(0), Some(0)),
                row(Some(1), Some(3)),
                row(Some(2), Some(4)),
                row(None, Some(5)),
                row(Some(6), Some(6)),
            ]
        );
    }

    #[test]
    fn reads_file_statuses_and_binary_markers() {
        let diff = parse(STATUSES);
        let summary: Vec<_> = diff
            .files
            .iter()
            .map(|file| {
                (
                    file.path.as_str(),
                    file.from.as_deref(),
                    &file.status,
                    file.binary,
                    file.hunks.len(),
                )
            })
            .collect();
        use FileStatus::*;
        assert_eq!(
            summary,
            [
                ("new.txt", None, &Added, false, 1),
                ("removed.txt", None, &Deleted, false, 1),
                ("new name.txt", Some("old name.txt"), &Renamed, false, 0),
                (
                    "after b/name.txt",
                    Some("before b/name.txt"),
                    &Renamed,
                    false,
                    1
                ),
                ("b/template.txt", Some("a/template.txt"), &Copied, false, 0),
                ("assets/old b/logo.bin", None, &Modified, true, 0),
                ("patch.bin", None, &Modified, true, 0),
                ("run script", None, &Modified, false, 0),
            ]
        );
        let added = &diff.files[0].hunks[0];
        let deleted = &diff.files[1].hunks[0];
        assert_eq!((added.old_start, added.new_start), (0, 1));
        assert_eq!((deleted.old_start, deleted.new_start), (1, 0));
        assert_eq!(
            added.lines[1],
            DiffLine::Added {
                new: 2,
                text: "second".to_owned(),
                words: vec![]
            }
        );
        assert_eq!(
            deleted.lines[1],
            DiffLine::Removed {
                old: 2,
                text: "second".to_owned(),
                words: vec![]
            }
        );
    }

    #[test]
    fn decodes_quoted_utf8_paths_and_escaped_characters() {
        let diff = parse(
            r#"diff --git "a/caf\303\251 room\tline\nquote\"\\.txt" "b/caf\303\251 room\tline\nquote\"\\.txt"
old mode 100644
new mode 100755"#,
        );
        let [file] = diff.files.as_slice() else {
            panic!("expected one quoted file")
        };
        assert_eq!(file.path, "café room\tline\nquote\"\\.txt");
        assert_eq!(file.status, FileStatus::Modified);
    }

    #[test]
    fn defaults_omitted_counts_and_skips_no_newline_markers() {
        let diff = parse(&UNTERMINATED.replace('\n', "\r\n"));
        let [hunk] = diff.files[0].hunks.as_slice() else {
            panic!("expected one hunk")
        };
        assert_eq!(
            (hunk.old_start, hunk.new_start, &hunk.section),
            (8, 9, &None)
        );
        let [
            DiffLine::Removed {
                old, text: before, ..
            },
            DiffLine::Added {
                new, text: after, ..
            },
        ] = hunk.lines.as_slice()
        else {
            panic!("expected a removed and an added line: {:?}", hunk.lines);
        };
        assert_eq!(
            (*old, before.as_str(), *new, after.as_str()),
            (8, "end old", 9, "end new")
        );
    }

    #[test]
    fn reads_plain_file_headers_and_recovers_from_truncated_hunks() {
        let diff = parse(PLAIN);
        let [truncated, complete] = diff.files.as_slice() else {
            panic!("expected two plain files: {diff:?}")
        };
        assert_eq!(truncated.path, "new file.txt");
        assert!(truncated.hunks.is_empty());
        assert_eq!(complete.path, "another.txt");
        let [hunk] = complete.hunks.as_slice() else {
            panic!("expected one complete hunk")
        };
        let [
            DiffLine::Removed {
                old: 1,
                text: before,
                ..
            },
            DiffLine::Added {
                new: 1,
                text: after,
                ..
            },
        ] = hunk.lines.as_slice()
        else {
            panic!("expected two numbered lines: {:?}", hunk.lines);
        };
        assert_eq!(
            (before.as_str(), after.as_str()),
            ("-- old text", "++ new text")
        );
    }
}
