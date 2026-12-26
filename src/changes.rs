//! Changes to a file, drawn in one column: the file's name bar with its
//! status, how many lines were added and removed and the agent's confidence
//! and reason, then each hunk with its old and new line numbers, added and
//! removed lines in the theme's colours, and the words that changed marked
//! inside a line. Core reads the changes into hunks and lines
//! (`alfonso_core::unified_diff`); this module draws them.
//!
//! The reader draws a code change's files and what changed between two
//! stored versions of a reviewed file here; the chat's change sets can draw
//! with it too.

use alfonso_core::panes::changes_view::{self as rules, Line, Side};
use alfonso_core::panes::reader;
use alfonso_core::unified_diff::{self, DiffLine, Hunk};
use alfonso_core::wire::reviews::ChangedFile;
use rune::{Color, El, Span, TextStyle, col, el, rich, row, text};
use rune_kit::syntax::SyntaxTheme;

use crate::palette::Palette;
use crate::source_syntax::SourceSyntax;
use crate::state::App;
use crate::ui::scale::{S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD};

/// The most lines a file shows; a longer change says how many more there are.
const MAX_LINES: usize = 400;
/// The width of each line-number column.
const NUMBER: f32 = 40.;
/// The width of the column for a line's sign.
const SIGN: f32 = 14.;

/// A hunk is two separate excerpts. Unknown lines between hunks cannot
/// carry lexer state, and a token opened by a removal must stay on the old side.
pub(crate) struct HunkSyntax {
    old: SideSyntax,
    new: SideSyntax,
}

struct SideSyntax {
    numbers: Vec<u32>,
    syntax: SourceSyntax,
}

/// A pane keeps the parsed hunks and their tokens while it shows the file.
#[derive(Default)]
pub(crate) struct Cache {
    pub files: Vec<PreparedFile>,
    comparison: Option<Comparison>,
}

struct Comparison {
    old: String,
    new: String,
    file: PreparedFile,
}

pub(crate) struct PreparedFile {
    file: ChangedFile,
    hunks: Vec<Hunk>,
    syntax: Vec<HunkSyntax>,
}

impl PreparedFile {
    fn new(file: ChangedFile) -> Self {
        let hunks = hunks(&file);
        let old = file.old_path.as_deref().unwrap_or(&file.path);
        let syntax = hunks
            .iter()
            .map(|h| HunkSyntax::new(h, old, &file.path))
            .collect();
        Self {
            file,
            hunks,
            syntax,
        }
    }
}

impl Cache {
    pub(crate) fn hold_files(&mut self, files: Vec<ChangedFile>) {
        self.files.truncate(files.len());
        for (i, file) in files.into_iter().enumerate() {
            match self.files.get_mut(i) {
                Some(held)
                    if held.file.path == file.path
                        && held.file.old_path == file.old_path
                        && held.file.hunks == file.hunks =>
                {
                    held.file = file;
                }
                Some(held) => *held = PreparedFile::new(file),
                None => self.files.push(PreparedFile::new(file)),
            }
        }
    }
}

impl HunkSyntax {
    pub(crate) fn new(hunk: &Hunk, old_name: &str, new_name: &str) -> Self {
        let side = |name, side| {
            let (numbers, text): (Vec<_>, Vec<_>) = rules::source_lines(hunk, side).unzip();
            SideSyntax {
                numbers,
                syntax: SourceSyntax::new(name, text),
            }
        };
        Self {
            old: side(old_name, Side::Old),
            new: side(new_name, Side::New),
        }
    }

    pub(crate) fn spans(&self, theme: &SyntaxTheme, side: Side, line: &Line<'_>) -> Vec<Span> {
        let SideSyntax { numbers, syntax } = match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        };
        numbers
            .binary_search(&line.number)
            .ok()
            .map_or_else(Vec::new, |at| syntax.spans(theme, at, line.text.len()))
    }
}

fn line(words: impl Into<String>, size: f32, weight: f32, colour: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * 1.4))
        .color(colour)
}

fn mono(size: f32) -> TextStyle {
    TextStyle::new(size, REGULAR).mono().lh(size * 1.45)
}

/// The hunks of `file`, read by core. A file's hunks come without the
/// header lines a unified diff starts with, so the header core reads them
/// under is supplied here.
fn hunks(file: &ChangedFile) -> Vec<Hunk> {
    if file.hunks.is_empty() {
        return Vec::new();
    }
    let name = if file.path.is_empty() {
        "file"
    } else {
        &file.path
    };
    let diff = format!("--- a/{name}\n+++ b/{name}\n{}", file.hunks);
    unified_diff::parse(&diff)
        .files
        .into_iter()
        .next()
        .map(|file| file.hunks)
        .unwrap_or_default()
}

/// One file of a change, `key` naming it among the window's parts.
pub(crate) fn changed_file(key: &str, prepared: &PreparedFile, s: &App) -> El {
    let PreparedFile {
        file,
        hunks,
        syntax,
    } = prepared;
    let p = &s.palette;
    let theme = crate::palette::syntax_theme(&s.kit);
    let (added, removed) = hunks.iter().flat_map(|hunk| &hunk.lines).fold(
        (0, 0),
        |(added, removed), line| match line {
            DiffLine::Added { .. } => (added + 1, removed),
            DiffLine::Removed { .. } => (added, removed + 1),
            DiffLine::Same { .. } => (added, removed),
        },
    );
    let tone = match file.confidence.as_str() {
        "low" => p.danger,
        "medium" => p.page_warning,
        _ => p.ink_3,
    };
    let path = match &file.old_path {
        Some(old) => format!("{old} \u{2192} {}", file.path),
        None => file.path.clone(),
    };
    let bar = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .children(
            (!file.status.is_empty())
                .then(|| line(file.status.clone(), 11., REGULAR, p.ink_3).nowrap()),
        )
        .child(
            line(path, 12.5, REGULAR, p.ink)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .children((!hunks.is_empty()).then(|| {
            row()
                .gap(S4)
                .child(line(format!("+{added}"), 11., SEMIBOLD, p.ok).nowrap())
                .child(line(format!("\u{2212}{removed}"), 11., SEMIBOLD, p.danger).nowrap())
        }))
        .children((!file.confidence.is_empty()).then(|| {
            line(
                format!("{} confidence", file.confidence),
                11.,
                REGULAR,
                tone,
            )
            .nowrap()
        }));
    let shown: usize = hunks.iter().map(|hunk| hunk.lines.len() + 1).sum();
    let hidden = shown.saturating_sub(MAX_LINES);
    let mut budget = MAX_LINES;
    let mut lines = col().w_full().min_w(0.).py(S4).radius(6.).fill(p.sheet);
    for (h, (hunk, syntax)) in hunks.iter().zip(syntax).enumerate() {
        if budget == 0 {
            break;
        }
        budget -= 1;
        lines = lines.child(hunk_line(hunk, p).key(format!("{key}-hunk-{h}")));
        for (at, diff_line) in hunk.lines.iter().enumerate() {
            if budget == 0 {
                break;
            }
            budget -= 1;
            let spans = syntax.spans(
                &theme,
                rules::whole_side(diff_line),
                &rules::whole_line(diff_line),
            );
            lines =
                lines.child(whole(diff_line, p, spans, true).key(format!("{key}-line-{h}-{at}")));
        }
    }
    col()
        .key(key.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S4)
        .px(S10)
        .py(7.)
        .radius(8.)
        .fill(p.sheet_2)
        .child(bar)
        .children(
            file.reason
                .clone()
                .map(|reason| line(reason, 11.5, REGULAR, p.ink_3).min_w(0.).wrap()),
        )
        .children((!hunks.is_empty()).then_some(lines))
        .children((hidden > 0).then(|| {
            line(
                format!("{hidden} more lines not shown"),
                11.5,
                REGULAR,
                p.ink_3,
            )
        }))
}

/// What changed from `old` to `new`, two stored versions of the file at
/// `path`, or that nothing did.
pub(crate) fn text_changes(
    key: &str,
    (old, new): (String, String),
    path: &str,
    s: &App,
    cache: &mut Cache,
) -> El {
    if !cache
        .comparison
        .as_ref()
        .is_some_and(|held| held.file.file.path == path && held.old == old && held.new == new)
    {
        let file = PreparedFile::new(ChangedFile {
            path: path.to_owned(),
            old_path: None,
            status: String::new(),
            confidence: String::new(),
            reason: None,
            hunks: reader::changes(&old, &new),
        });
        cache.comparison = Some(Comparison { old, new, file });
    }
    let file = &cache
        .comparison
        .as_ref()
        .expect("comparison was prepared")
        .file;
    if file.file.hunks.is_empty() {
        line(reader::NOTHING_CHANGED, 12.5, REGULAR, s.palette.ink_2).key(key.to_owned())
    } else {
        changed_file(key, file, s)
    }
}

/// Where a hunk starts, as git writes it, with the part of the file it is
/// in.
fn hunk_line(hunk: &Hunk, p: &Palette) -> El {
    let words = match &hunk.section {
        Some(section) => format!(
            "@@ \u{2212}{} +{} @@ {section}",
            hunk.old_start, hunk.new_start
        ),
        None => format!("@@ \u{2212}{} +{} @@", hunk.old_start, hunk.new_start),
    };
    el().w_full().px(S8).fill(p.sheet_2).child(
        text(words)
            .font(mono(11.))
            .color(p.ink_3)
            .min_w(0.)
            .truncate(),
    )
}

/// A line in the one column: its old and new numbers when `numbers`, its
/// sign, and its text with the changed words marked.
pub(crate) fn whole(diff_line: &DiffLine, p: &Palette, mut spans: Vec<Span>, numbers: bool) -> El {
    let (old, new, sign, words, ranges, tint, mark) = match diff_line {
        DiffLine::Same { old, new, text } => (
            Some(*old),
            Some(*new),
            " ",
            text,
            &[][..],
            None,
            Color::TRANSPARENT,
        ),
        DiffLine::Removed { old, text, words } => (
            Some(*old),
            None,
            "\u{2212}",
            text,
            words.as_slice(),
            Some(p.diff_removed.0),
            p.diff_removed.1,
        ),
        DiffLine::Added { new, text, words } => (
            None,
            Some(*new),
            "+",
            text,
            words.as_slice(),
            Some(p.diff_added.0),
            p.diff_added.1,
        ),
    };
    let number = |n: Option<u32>| {
        row().w(NUMBER).pr(S6).justify_end().children(n.map(|n| {
            text(n.to_string())
                .font(mono(11.5))
                .color(p.faint_words())
                .nowrap()
        }))
    };
    // A range that doesn't fall on a character boundary is left unmarked
    // rather than marked wrong; an empty line keeps its height.
    spans.extend(
        ranges
            .iter()
            .filter(|range| {
                range.start < range.end
                    && range.end <= words.len()
                    && words.is_char_boundary(range.start)
                    && words.is_char_boundary(range.end)
            })
            .map(|range| Span::new(range.start, range.end).bg(mark, 2.)),
    );
    let shown = if words.is_empty() {
        " ".to_owned()
    } else {
        words.clone()
    };
    let row = row().w_full().min_w(0.).items_start();
    let row = if numbers {
        row.child(number(old)).child(number(new))
    } else {
        row
    };
    let row = row
        .child(
            el().w(SIGN)
                .child(text(sign).font(mono(11.5)).color(p.ink_3).nowrap()),
        )
        .child(
            rich(shown, spans)
                .font(mono(11.5))
                .color(p.ink)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .pr(S8)
                .wrap_anywhere(),
        );
    match tint {
        Some(tint) => row.fill(tint),
        None => row,
    }
}
