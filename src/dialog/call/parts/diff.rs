//! A Diff part is a file card. The transcript may supply neither file
//! positions nor an old side; neither is manufactured for the reader.

use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc};

// The page's hunk reader lives in core, beside the page's other rules.
pub(in crate::dialog::call) use alfonso_core::panes::call_dialog::hunk::read_hunk;
use alfonso_core::{
    panes::{
        call_dialog::{
            PartHunk, PartPlainLine,
            page::{TreeValue, prop, string},
        },
        changes_view::{self as lines, LineKind, Side},
    },
    unified_diff::DiffLine,
};
use rune::{El, Span, TextStyle, col, el, rich, row, text};

use super::Props;
use crate::state::InWindow;
use crate::ui::scale::{FILE_CHANGE_NOTE, S4, S6, S8, S12};
use crate::{
    changes::HunkSyntax,
    dialog::call::{
        Opened, active_mut,
        draw::{card, code, expand_bar, words},
        file_open::RowHead,
    },
    icons,
    palette::Palette,
    panes::document::changes_view::code_cells,
    state::App,
    ui::{MEDIUM, REGULAR, icon},
};

/// The most changed lines a change card, or a page's group of changed
/// files, draws; the rest are counted beneath.
pub(in crate::dialog::call) const MAX_LINES: usize = 2_000;

#[derive(Default)]
pub(in crate::dialog::call) struct SyntaxCache(RefCell<BTreeMap<Vec<usize>, HeldSyntax>>);

struct HeldSyntax {
    name: String,
    hunks: Vec<PartHunk>,
    syntax: Rc<[HunkSyntax]>,
}

impl SyntaxCache {
    fn for_file(&self, path: &[usize], hunks: &[PartHunk]) -> Rc<[HunkSyntax]> {
        self.for_named(path, "", hunks)
    }

    /// The colours of a file's hunks, in the language its name gives. Each
    /// file is kept under its own key, so drawing it again reuses them.
    pub(in crate::dialog::call) fn for_named(
        &self,
        key: &[usize],
        name: &str,
        hunks: &[PartHunk],
    ) -> Rc<[HunkSyntax]> {
        let mut files = self.0.borrow_mut();
        if let Some(held) = files
            .get(key)
            .filter(|held| held.name == name && held.hunks == hunks)
        {
            return held.syntax.clone();
        }
        let syntax: Rc<[_]> = hunks
            .iter()
            .map(|h| HunkSyntax::new(&h.hunk, name, name))
            .collect();
        files.insert(
            key.to_owned(),
            HeldSyntax {
                name: name.to_owned(),
                hunks: hunks.to_vec(),
                syntax: syntax.clone(),
            },
        );
        syntax
    }
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    props: &Props,
    path: &[usize],
    wide: bool,
    several: bool,
    row_head: Option<RowHead<'_>>,
) -> El {
    let window = s.id();
    let scope = super::super::file_open::Scope::new(s, opened);
    let path_given = string(props, "path");
    let open = scope.as_ref().and_then(|scope| {
        let raw = if path_given.is_empty() {
            scope.single_path()?
        } else {
            &path_given
        };
        Some((scope, raw))
    });
    let Some(TreeValue::List(hunks)) = prop(props, "hunks") else {
        return el();
    };
    let hunks: Vec<_> = hunks.iter().filter_map(read_hunk).collect();
    let syntax = opened.provider_syntax.for_file(path, &hunks);
    let name = if let Some((_, raw)) = open {
        crate::chat::tools::home(raw)
    } else if several {
        crate::chat::tools::home(&path_given)
    } else {
        String::new()
    };
    file(
        s,
        &name,
        &hunks,
        &syntax,
        FileDraw {
            key: format!("{path:?}"),
            wide,
            several,
            expanded: opened.all_file,
            expand_key: "call-show-file".into(),
            expand: move |s: &mut App, _: &mut rune::Tx| {
                if let Some(opened) = active_mut(s, window) {
                    opened.all_file = true;
                }
            },
            page: None,
            open,
            row_head,
        },
    )
}

pub(in crate::dialog::call) struct FileDraw<'a, F> {
    pub key: String,
    pub wide: bool,
    pub several: bool,
    pub expanded: bool,
    pub expand_key: String,
    pub expand: F,
    /// Set for a file in a page's group of changed files.
    pub page: Option<PageFile>,
    pub open: Option<(&'a super::super::file_open::Scope<'a>, &'a str)>,
    pub row_head: Option<RowHead<'a>>,
}

/// What a page says of one of its changed files that a change card alone
/// doesn't: how the file changed as a whole, which line numbers each hunk
/// was given, and how many of the group's lines are left for it.
pub(in crate::dialog::call) struct PageFile {
    /// The words beside the name, such as "Moved from src/old.rs".
    pub head: Option<String>,
    /// For each hunk, whether its old and its new numbers were given; only
    /// a given side is numbered.
    pub sides: Vec<[bool; 2]>,
    /// The most lines this file may draw.
    pub limit: usize,
    /// The lines of later files in the group that aren't drawn at all.
    pub hidden_after: usize,
    /// Ties the file's Show all to the content it was drawn for, so a
    /// pointer's press acts only on that content.
    pub bind: Rc<dyn Fn(El) -> El>,
}

pub(in crate::dialog::call) fn file(
    s: &InWindow,
    name: &str,
    hunks: &[PartHunk],
    syntax: &[HunkSyntax],
    FileDraw {
        key,
        wide,
        several,
        expanded,
        expand_key,
        expand,
        page,
        open,
        row_head,
    }: FileDraw<'_, impl Fn(&mut App, &mut rune::Tx) + Clone + 'static>,
) -> El {
    let p = &s.palette;
    let selectable = !s.windows.get(s.id()).gate.looks_only();
    let new_file = !hunks.is_empty()
        && hunks.iter().all(|h| {
            h.numbered
                && h.hunk.old_start == 0
                && h.hunk
                    .lines
                    .iter()
                    .all(|line| matches!(line, DiffLine::Added { .. }))
        });
    let mut ground = card(p, 8.).key(format!("call-changes-{key}"));
    let (folder, name) = alfonso_core::paths::split(name);
    let folder = folder.unwrap_or_default();
    let limit = if new_file && !expanded {
        26
    } else {
        page.as_ref().map_or(MAX_LINES, |page| page.limit)
    };
    let sides_at = |index: usize, entry: &PartHunk| {
        page.as_ref()
            .and_then(|page| page.sides.get(index).copied())
            .unwrap_or([entry.numbered; 2])
    };
    let open = open.and_then(|(scope, raw)| {
        scope.group(
            s,
            &format!("call-diff-{key}"),
            raw,
            hunks
                .iter()
                .enumerate()
                .flat_map(|(index, entry)| {
                    let sides = sides_at(index, entry);
                    entry.hunk.lines.iter().map(move |line| {
                        let (old, new) = lines::line_numbers(line);
                        let n = new
                            .filter(|_| sides[1])
                            .or_else(|| old.filter(|_| sides[0]));
                        let source = match line {
                            DiffLine::Same { text, .. }
                            | DiffLine::Added { text, .. }
                            | DiffLine::Removed { text, .. } => text.as_str(),
                        };
                        (n.map(u64::from), Some(source))
                    })
                })
                .take(limit),
        )
    });
    let open = open.map(|open| open.head_at(row_head.and_then(|head| head.line)));
    let named_head = (several || page.is_some() || open.is_some()) && !name.is_empty();
    // A page names how each file changed; a card alone says only that a
    // file is new, when its lines show it.
    let badge = match &page {
        Some(page) => page.head.clone(),
        None => new_file.then(|| "New file".to_owned()),
    };
    let any_lines = hunks
        .iter()
        .any(|h| !h.hunk.lines.is_empty() || !h.plain.is_empty());
    if named_head || badge.is_some() {
        let added = hunks
            .iter()
            .flat_map(|h| &h.hunk.lines)
            .filter(|line| matches!(line, DiffLine::Added { .. }))
            .count();
        let removed = hunks
            .iter()
            .flat_map(|h| &h.hunk.lines)
            .filter(|line| matches!(line, DiffLine::Removed { .. }))
            .count();
        let mut bar = row()
            .key(format!("call-change-head-{key}"))
            .w_full()
            .min_w(0.)
            .h(36.)
            .px(S12)
            .gap(S8)
            .center_y()
            .fill(p.sheet_2)
            .border_sides([0., 0., 1., 0.], p.rule)
            .border_layout();
        if named_head {
            bar = bar
                .child(icon(&icons::FILE, 14., p.ink_3))
                .child(
                    words(name, 13., 18., MEDIUM, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    words(folder, 12., 16., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                );
        }
        if let Some(badge) = badge {
            bar = bar.child(
                row()
                    .min_w(0.)
                    .shrink()
                    .px(S6)
                    .radius(5.)
                    .fill(p.sheet_3)
                    .child(
                        words(badge, 11., 14., MEDIUM, p.ink_2)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            );
        }
        let count = named_head && (page.is_none() || any_lines);
        if count || open.is_some() {
            bar = bar.child(el().grow(1.));
        }
        if let Some(open) = &open {
            bar = bar.child(open.button(p));
        }
        if let Some(about) = row_head.and_then(|head| head.about) {
            bar = bar.child(
                text(about.to_owned())
                    .font(FILE_CHANGE_NOTE)
                    .color(p.ink_3)
                    .selectable(true)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            );
        }
        if count {
            bar = bar
                .child(code(format!("+{added}"), 11., 16., REGULAR, p.ok))
                .child(code(format!("−{removed}"), 11., 16., REGULAR, p.danger));
        }
        if let Some(open) = &open {
            bar = open.head(bar, p);
        }
        ground = ground.child(bar);
    }
    let mut body = col().w_full().min_w(0.).py(S4);
    let mut previous = None;
    let mut kept = 0;
    let available = hunks
        .iter()
        .map(|h| h.hunk.lines.len() + h.plain.len())
        .sum::<usize>();
    let theme = crate::palette::syntax_theme(&s.kit);
    let mut row_base = 0;
    'hunks: for (hunk_index, (entry, syntax)) in hunks.iter().zip(syntax).enumerate() {
        let hunk = &entry.hunk;
        if kept >= limit {
            break;
        }
        // Only a side whose start was given is numbered. A card's own Diff
        // numbers both sides or neither.
        let sides = sides_at(hunk_index, entry);
        let numbered = sides == [true, true];
        let skipped = previous.map_or(0, |end| hunk.old_start.saturating_sub(end));
        if numbered && skipped > 0 {
            let unit = if skipped == 1 { "line" } else { "lines" };
            body = body.child(quiet_band(p, format!("{skipped} unchanged {unit}")));
        }
        previous = numbered.then(|| {
            hunk.old_start.saturating_add(
                hunk.lines
                    .iter()
                    .filter(|line| !matches!(line, DiffLine::Added { .. }))
                    .count() as u32,
            )
        });
        if !entry.title.is_empty() {
            body = body.child(
                band(p).child(
                    words(&entry.title, 11., 14., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
            );
        }
        let diff_cell = |index, side, numbers: &[Option<u32>]| {
            let line = &hunk.lines[index];
            let mut text = lines::half_line(line, side);
            let mut spans = syntax.spans(&theme, side, &text);
            if new_file {
                text.kind = LineKind::Same;
                text.sign = " ";
            }
            if let Some(marks) = entry.marks.get(&index) {
                if text.kind == LineKind::Same {
                    let colour = if new_file {
                        p.diff_added.1
                    } else {
                        p.found_text
                    };
                    spans.extend(
                        marks
                            .iter()
                            .map(|mark| Span::new(mark.start, mark.end).bg(colour, 0.)),
                    );
                } else {
                    text.words = marks;
                }
            }
            let cell = code_cells(numbers, text, p, spans, selectable);
            if new_file {
                cell
            } else {
                cell.label(spoken(line))
            }
        };
        let mut start = 0;
        for plain in entry.plain.iter().map(Some).chain(std::iter::once(None)) {
            let end = plain.map_or(hunk.lines.len(), |line| line.before.min(hunk.lines.len()));
            if wide && !new_file {
                for (old, new) in wide_pairs(&hunk.lines, start..end) {
                    let count =
                        usize::from(old.is_some()) + usize::from(new.is_some() && new != old);
                    if kept + count > limit {
                        break 'hunks;
                    }
                    kept += count;
                    let half = |side, index: Option<usize>| {
                        let cell = index.map_or_else(
                            || el().fill(p.sheet_2),
                            |index| {
                                let number =
                                    [Some(lines::half_line(&hunk.lines[index], side).number)];
                                let given = match side {
                                    Side::Old => sides[0],
                                    Side::New => sides[1],
                                };
                                let cell =
                                    diff_cell(index, side, if given { &number } else { &[] });
                                if side == Side::Old && old == new {
                                    cell
                                } else {
                                    super::super::view::file_line(
                                        cell,
                                        open.as_ref(),
                                        row_base + index,
                                        p,
                                    )
                                }
                            },
                        );
                        cell.w(0.).grow(1.).shrink().min_w(0.)
                    };
                    body = body.child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .key(format!(
                                "call-diff-pair-{key}-{hunk_index}-{}",
                                old.or(new).unwrap_or(start)
                            ))
                            .child(half(Side::Old, old))
                            .child(el().w(1.).fill(p.rule))
                            .child(half(Side::New, new)),
                    );
                }
            } else {
                for (offset, line) in hunk.lines[start..end].iter().enumerate() {
                    if kept == limit {
                        break 'hunks;
                    }
                    let (old, new) = lines::line_numbers(line);
                    let pair = [old, new];
                    let added = [new];
                    let removed = [old];
                    let numbers: &[_] = if new_file {
                        &added
                    } else {
                        match sides {
                            [true, true] => &pair,
                            [false, true] => &added,
                            [true, false] => &removed,
                            [false, false] => &[],
                        }
                    };
                    let cell = diff_cell(start + offset, lines::whole_side(line), numbers);
                    body = body.child(super::super::view::file_line(
                        cell,
                        open.as_ref(),
                        row_base + start + offset,
                        p,
                    ));
                    kept += 1;
                }
            }
            if let Some(plain) = plain {
                if kept == limit {
                    break 'hunks;
                }
                body = body.child(plain_cell(p, plain));
                kept += 1;
            }
            start = end;
        }
        row_base += hunk.lines.len();
    }
    if page.is_none() || any_lines {
        ground = ground.child(body);
    }
    let hidden = available.saturating_sub(kept) + page.as_ref().map_or(0, |page| page.hidden_after);
    if hidden > 0 {
        ground = if new_file && !expanded {
            let bar = expand_bar(p, format!("{hidden} more lines"), expand_key, expand);
            ground.child(match &page {
                Some(page) => (page.bind)(bar),
                None => bar,
            })
        } else {
            ground.child(words(
                format!("{hidden} more lines not shown"),
                12.,
                16.,
                REGULAR,
                p.ink_3,
            ))
        };
    }
    ground
}

/// A quiet band across a card saying which lines aren't drawn there, with
/// nothing to press: they can't be shown from here.
pub(in crate::dialog::call) fn quiet_band(p: &Palette, text: impl Into<String>) -> El {
    band(p)
        .child(icon(&icons::ELLIPSIS, 12., p.ink_4))
        .child(words(text.into(), 11., 14., REGULAR, p.ink_3))
}

fn band(p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .h(24.)
        .center_y()
        .px(S12)
        .gap(S8)
        .fill(p.sheet_2)
        .border_sides([1., 0., 1., 0.], p.rule)
        .border_layout()
}

fn plain_cell(p: &Palette, line: &PartPlainLine) -> El {
    let text = if line.marks.is_empty() {
        code(&line.text, 11., 18., REGULAR, p.ink_2)
    } else {
        let spans = line
            .marks
            .iter()
            .map(|mark| Span::new(mark.start, mark.end).bg(p.found_text, 0.))
            .collect();
        rich(&line.text, spans)
            .font(TextStyle::new(11., REGULAR).mono().lh(18.))
            .color(p.ink_2)
            .selectable(true)
    };
    col().w_full().px(S8).child(text.wrap().wrap_anywhere())
}

fn wide_pairs(lines: &[DiffLine], run: Range<usize>) -> Vec<(Option<usize>, Option<usize>)> {
    let mut at = run.start;
    let mut pairs = Vec::new();
    while at < run.end {
        if matches!(lines[at], DiffLine::Same { .. }) {
            pairs.push((Some(at), Some(at)));
            at += 1;
        } else {
            // Pair removals with additions in the same run. A plain row ends
            // the run so it can occupy the full card width before the next pair.
            let removed = lines[at..run.end]
                .iter()
                .take_while(|line| matches!(line, DiffLine::Removed { .. }))
                .count();
            let added = lines[at + removed..run.end]
                .iter()
                .take_while(|line| matches!(line, DiffLine::Added { .. }))
                .count();
            pairs.extend((0..removed.max(added)).map(|i| {
                (
                    (i < removed).then_some(at + i),
                    (i < added).then_some(at + removed + i),
                )
            }));
            at += removed + added;
        }
    }
    pairs
}

fn spoken(line: &DiffLine) -> String {
    match line {
        DiffLine::Same { text, .. } => text.clone(),
        DiffLine::Removed { text, .. } => format!("Deleted: {text}"),
        DiffLine::Added { text, .. } => format!("Added: {text}"),
    }
}
