//! Paints the parts of a call or notice without knowing which tool arranged them.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use alfonso_core::{
    history::Document,
    links::{self, Target, WorkLink},
    panes::document::line_offsets::LineOffsets,
    panes::{
        call_dialog::{LaidOut, Piece},
        call_view::{
            Action, CompletionMark, Fact, FileMatches, Format, Icon, MatchLine, Opens, Part,
            PictureBudget, ReadMarkdown, Row, StateKind, StoredFile, Tone, View, picture_budget,
            source_runs,
        },
    },
    step_log::Syntax,
    wire::{media, transcript::Key as ChatKey},
};
use rune::{Color, Cursor, El, GrowthSpec, Span, SurfaceFit, TextStyle, Tx, col, el, rich, row};
#[cfg(test)]
use rune_kit::syntax::SyntaxTheme;

use super::{
    copy,
    draw::{SOURCE_LINE, action, card, code, expand_bar, icon_button, rule, source_code, words},
    file_open::{Group as FileGroup, Scope as FileScope},
    parts::{
        diff::{self, FileDraw},
        file::{self, Faces},
    },
};
use crate::state::{InWindow, WindowId};
use crate::ui::scale::{S2, S4, S6, S8, S10, S12};
use crate::{
    changes::HunkSyntax,
    dialog::work::lookup,
    icons,
    palette::Palette,
    panes::LINE_HEIGHT,
    shown::Shown,
    source_syntax::SourceSyntax,
    state::App,
    ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable},
};

pub(super) mod page;
mod reading;

pub(super) const PART_GAP: f32 = S12;
const CODE_SIZE: f32 = 11.;
const CODE_LINE: f32 = CODE_SIZE * LINE_HEIGHT;
const RUNNING_CODE_LINE: f32 = 17.;
const VIRTUAL_AT: usize = 48;
const WIDE_DIFF_BODY: f32 = 860.;

/// Shows the whole of the part at an index.
pub(super) type Expand = Rc<dyn Fn(&mut App, &mut rune::Tx, usize)>;
/// Keeps the laid-out height of the folded words at an index.
pub(super) type ReportHeight = Rc<dyn Fn(&mut App, &mut rune::Tx, usize, f32)>;
/// Binds the control of the part at an index to what it was drawn for.
pub(super) type Bind = Rc<dyn Fn(El, usize) -> El>;

/// The dialog keeps the parts the reader expanded and the heights layout reported.
pub(super) struct Controls<'a> {
    pub key: &'a str,
    pub files: Option<FileScope<'a>>,
    pub chat: Option<&'a ChatKey>,
    pub expanded: &'a BTreeSet<usize>,
    pub words_heights: &'a BTreeMap<usize, f32>,
    /// The path of the page block these parts belong to. A built view's parts
    /// belong to none.
    pub block: &'a [usize],
    /// The sides and folds the reader picked on the files' cards.
    pub faces: &'a Faces,
    pub syntax: &'a SyntaxCache,
    pub followed_output: Option<usize>,
    pub expand: Expand,
    pub report_height: ReportHeight,
    /// What a picture's frame says while its thumbnail is read, if anything.
    pub picture_loading: Option<&'static str>,
    /// For a provider page: ties a fold's control to the content it was
    /// drawn for, so a pointer's press acts only on that content.
    pub bind: Option<Bind>,
}

/// The call can acquire a fuller reply while open. Replace the tokens only
/// when its source parts change, not on scroll, resize or theme changes.
#[derive(Default)]
pub(super) struct SyntaxCache(RefCell<Option<HeldSyntax>>);

struct HeldSyntax {
    sources: Vec<Option<Part>>,
    syntax: Rc<[PartSyntax]>,
}

enum PartSyntax {
    Plain,
    Source(Rc<SourceSyntax>),
    Numbered(Rc<NumberedSyntax>, Option<Box<ReadMarkdown>>),
    Matches(Rc<[NumberedSyntax]>),
    Changes(Vec<Vec<HunkSyntax>>),
}

impl SyntaxCache {
    fn prepare(&self, view: &View) -> Rc<[PartSyntax]> {
        let mut held = self.0.borrow_mut();
        let sources = || {
            view.parts.iter().map(|part| match part {
                Part::Output {
                    format: Format::Source(_),
                    ..
                }
                | Part::Lines { .. }
                | Part::LinesAt { .. }
                | Part::Matches(_)
                | Part::Changes(_) => Some(part),
                _ => None,
            })
        };
        if let Some(held) = held
            .as_ref()
            .filter(|held| sources().eq(held.sources.iter().map(Option::as_ref)))
        {
            return held.syntax.clone();
        }
        let syntax: Rc<[_]> = view.parts.iter().map(PartSyntax::new).collect();
        if syntax.iter().any(|part| !matches!(part, PartSyntax::Plain)) {
            *held = Some(HeldSyntax {
                sources: sources().map(|part| part.cloned()).collect(),
                syntax: syntax.clone(),
            });
        } else {
            *held = None;
        }
        syntax
    }
}

impl PartSyntax {
    fn new(part: &Part) -> Self {
        match part {
            Part::Output {
                text,
                format: Format::Source(path),
                ..
            } => Self::Source(Rc::new(SourceSyntax::new(path, [text.as_str()]))),
            Part::Lines { path, lines, .. } => {
                // Joining the lines and determining the excerpt's fences cost
                // a full scan, just like colouring them. Keep both together.
                let document = ReadMarkdown::of(part).map(Box::new);
                let fence = document.as_ref().and_then(|md| md.opening_fence.as_deref());
                let syntax = SourceSyntax::excerpt(path, lines.iter().map(String::as_str), fence);
                Self::Numbered(Rc::new(NumberedSyntax(vec![(0, syntax)])), document)
            }
            Part::LinesAt { path, rows, .. } => Self::Numbered(
                Rc::new(NumberedSyntax::new(path, rows, |(n, text)| {
                    (*n, text.as_str())
                })),
                None,
            ),
            Part::Matches(files) => Self::Matches(
                files
                    .iter()
                    .map(|file| {
                        NumberedSyntax::new(&file.path, &file.lines, |line| {
                            (line.number, &line.text)
                        })
                    })
                    .collect(),
            ),
            Part::Changes(files) => Self::Changes(
                files
                    .iter()
                    .map(|file| {
                        file.hunks
                            .iter()
                            .map(|h| HunkSyntax::new(&h.hunk, &file.path, &file.path))
                            .collect()
                    })
                    .collect(),
            ),
            _ => Self::Plain,
        }
    }
}

struct NumberedSyntax(Vec<(usize, SourceSyntax)>);

impl NumberedSyntax {
    fn new<T>(path: &str, rows: &[T], line: impl Fn(&T) -> (u64, &str)) -> Self {
        Self(
            source_runs(rows.iter().map(|row| line(row).0))
                .into_iter()
                .map(|run| {
                    (
                        run.start,
                        SourceSyntax::new(path, rows[run].iter().map(|row| line(row).1)),
                    )
                })
                .collect(),
        )
    }

    fn spans(&self, s: &App, row: usize, len: usize) -> Vec<Span> {
        let end = self.0.partition_point(|(start, _)| *start <= row);
        let Some((start, syntax)) = end.checked_sub(1).map(|index| &self.0[index]) else {
            return Vec::new();
        };
        syntax.spans(&crate::palette::syntax_theme(&s.kit), row - start, len)
    }
}

/// Draw inside the embedding dialog's scroller so expanded code uses its viewport.
pub(super) fn draw(s: &InWindow, view: &View, width: f32, controls: Controls<'_>) -> El {
    let p = &s.palette;
    let following = controls.followed_output.is_some();
    let mut body = col()
        .key(controls.key)
        .w_full()
        .min_w(0.)
        .gap(if following { 0. } else { PART_GAP });
    let mut action = view
        .action
        .as_ref()
        .filter(|action| available(s, &action.opens))
        .map(|action| action_button(s, controls.key, action));
    let pictures = picture_budget(view);
    let mut parts = view
        .parts
        .iter()
        .enumerate()
        .filter(|(at, _)| !pictures.hidden.contains(at))
        .peekable();
    let syntax = controls.syntax.prepare(view);
    if !matches!(parts.peek(), Some((_, Part::Facts(_) | Part::Table { .. })))
        && let Some(button) = action.take()
    {
        body = body.child(with_action(el(), button));
    }
    while let Some((at, part)) = parts.next() {
        let mut section = draw_part(s, part, at, width, &controls, &pictures, &syntax[at]);
        if let Some(button) = action.take() {
            section = with_action(section, button);
        }
        if matches!(part, Part::Caption { .. })
            && let Some((next_at, next)) =
                parts.next_if(|(_, next)| !matches!(next, Part::Caption { .. }))
        {
            section = col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .child(section)
                .child(draw_part(
                    s,
                    next,
                    next_at,
                    width,
                    &controls,
                    &pictures,
                    &syntax[next_at],
                ));
        }
        if following && at > 0 {
            let gap = if controls.followed_output == Some(at) || matches!(part, Part::State { .. })
            {
                16.
            } else if matches!(part, Part::Facts(_)) {
                6.
            } else {
                12.
            };
            section = section.mt(gap);
        }
        body = body.child(section);
    }
    if pictures.not_shown > 0 {
        body = body.child(pictures_not_shown(p, controls.key, pictures.not_shown));
    }
    body
}

/// The quiet line under a view or page saying how many pictures past the
/// reading limit are represented by their details alone.
pub(super) fn pictures_not_shown(p: &Palette, key: &str, count: usize) -> El {
    reading::hint(
        p,
        &format!("{key}-pictures-not-shown"),
        &format!(
            "{count} {} not shown.",
            if count == 1 { "picture" } else { "pictures" }
        ),
        alfonso_core::panes::call_view::HintStyle::Quiet,
    )
}

fn with_action(facts: El, action: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(facts.w(0.).grow(1.).min_w(0.).shrink())
        .child(action)
}

fn available(s: &App, opens: &Opens) -> bool {
    match opens {
        Opens::Work(id) => match links::work_link(Some(&s.model), id) {
            WorkLink::Open { item, .. } => crate::dialog::work::can_open_item_over(item),
            WorkLink::Missing => true,
            WorkLink::Unavailable(_) => false,
        },
        Opens::Ask(id) => crate::panes::ask_dialog::can_open_from_view(s, id),
        Opens::Link(href) => match links::target(href) {
            Target::Work(id) => available(s, &Opens::Work(id)),
            Target::Ask(id) => available(s, &Opens::Ask(id)),
            Target::Other => false,
            _ => true,
        },
    }
}

fn open(s: &mut App, opens: &Opens, tx: &mut Tx) {
    match opens {
        Opens::Work(id) => {
            let origin = match &*s.windows.get(tx.window_key()).dialog {
                Some(crate::dialog::Dialog::Call(opened)) => opened
                    .agent
                    .clone()
                    .or_else(|| lookup::session_agent(s, opened.chat.as_ref()).map(str::to_owned)),
                _ => None,
            };
            lookup::open(
                s,
                origin.as_deref(),
                lookup::Target::Item(id),
                lookup::Place::Call,
                tx,
            );
        }
        Opens::Ask(id) => {
            crate::panes::ask_dialog::open_from_view_over(s, id, tx);
        }
        Opens::Link(href) => match links::target(href) {
            Target::Work(id) => open(s, &Opens::Work(id), tx),
            Target::Ask(id) => open(s, &Opens::Ask(id), tx),
            _ => super::open_link(s, href, tx),
        },
    }
}

fn action_button(s: &App, key: &str, action: &Action) -> El {
    let target = action.opens.clone();
    let p = &s.palette;
    pressable(
        row()
            .key(format!("{key}-action"))
            .h(29.)
            .min_w(0.)
            .shrink()
            .px(9.)
            .gap(7.)
            .center_y()
            .role("button")
            .label(&action.label)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .radius(7.)
            .border(1., p.rule_2)
            .border_layout()
            .fill(p.sheet)
            .hover(p.sheet_3)
            .child(icon(&icons::EXTERNAL_LINK, 12., p.ink_2))
            .child(
                words(&action.label, 12., 16., MEDIUM, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        move |s, tx| open(s, &target, tx),
    )
}

fn draw_part(
    s: &InWindow,
    part: &Part,
    at: usize,
    width: f32,
    controls: &Controls<'_>,
    pictures: &PictureBudget,
    syntax: &PartSyntax,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let key = format!("{}-{at}", controls.key);
    let expanded = controls.expanded.contains(&at);
    let expand = controls.expand.clone();
    match part {
        Part::Caption {
            label,
            facts,
            copies,
        } => {
            let button = copies.as_ref().map(|_| {
                let text = part.copy_text();
                icon_button(
                    format!("{key}-copy"),
                    &icons::COPY,
                    &format!("Copy the {}", label.to_lowercase()),
                    s.windows.get(window).gate.looks_only(),
                    p,
                    move |s, tx| copy(s, text.clone(), tx),
                )
            });
            let running = controls.followed_output == Some(at);
            row()
                .key(key)
                .role("heading")
                .label(part.speak())
                .w_full()
                .min_w(0.)
                .h(24.)
                .gap(S8)
                .center_y()
                .child(
                    words(label.to_uppercase(), 10.5, 14., SEMIBOLD, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(caption_facts(facts, running, p))
                .child(el().grow(1.))
                .children(button)
        }
        Part::Output { text, fold, format } => {
            let running = controls
                .followed_output
                .is_some_and(|caption| caption + 1 == at);
            let source = if let PartSyntax::Source(source) = syntax {
                Some(source)
            } else {
                None
            };
            let line = if source.is_some() {
                SOURCE_LINE
            } else if controls.followed_output.is_some() {
                RUNNING_CODE_LINE
            } else {
                CODE_LINE
            };
            let laid = match format {
                Format::Json => LaidOut::new(text),
                Format::Literal | Format::Source(_) => LaidOut {
                    text: text.clone(),
                    colours: Vec::new(),
                },
            };
            let mut code_card = card(p, 8.)
                .key(&key)
                .selection_group(!s.windows.get(window).gate.looks_only());
            if expanded && laid.text.lines().count() >= VIRTUAL_AT {
                return code_card.child(expanded_output(
                    s.id(),
                    &key,
                    laid,
                    running,
                    line,
                    *format,
                    source.cloned(),
                ));
            }
            for piece in fold.pieces(&laid.text, expanded) {
                code_card = code_card.child(match piece {
                    Piece::Text(range, text) => {
                        let last = range.end >= laid.text.trim_end_matches('\n').len();
                        col().w_full().px(S12).py(S10).child(output_text(
                            s,
                            text,
                            range,
                            &laid.colours,
                            source.map(Rc::as_ref),
                            running && last,
                            line,
                        ))
                    }
                    Piece::Cut(count) => {
                        let expand = expand.clone();
                        expand_bar(
                            p,
                            format!("{count} lines not shown"),
                            format!("{key}-show"),
                            move |s, tx| expand(s, tx, at),
                        )
                    }
                });
            }
            code_card
        }
        Part::Facts(facts) => row()
            .key(&key)
            .role("group")
            .label(part.speak())
            .w_full()
            .min_w(0.)
            .shrink()
            .gap(S12)
            .center_y()
            .children(
                facts
                    .iter()
                    .enumerate()
                    .map(|(index, fact)| fact_row(s, &key, index, fact)),
            ),
        Part::Outcome(outcome) => words(
            &*outcome.label,
            12.,
            16.,
            MEDIUM,
            p.in_words(ink(outcome.tone, p)),
        )
        .key(key)
        .min_w(0.)
        .wrap_anywhere(),
        Part::Table { rows, refusal } => reading::table(p, &key, rows, refusal.as_ref()),
        Part::State {
            kind,
            words: label,
            beside,
        } => {
            let glyph = match kind {
                StateKind::Running => Some(&icons::CIRCLE_DASHED),
                StateKind::Failed => Some(&icons::INFO),
                StateKind::Ended(mark) | StateKind::Accepted(mark) => Some(match mark {
                    CompletionMark::Check => &icons::CIRCLE_CHECK,
                    CompletionMark::Package => &icons::PACKAGE_CHECK,
                }),
                StateKind::Info => None,
            };
            let colour = ink(kind.tone(), p);
            // An accepted state is green in its mark only. Its words read
            // like those of any job that ended, so a line of green text
            // never competes with the view's own content.
            let word_colour = match kind {
                StateKind::Accepted(_) => ink(Tone::Muted, p),
                _ => p.in_words(colour),
            };
            row()
                .key(key)
                .role("group")
                .label(part.speak())
                .w_full()
                .min_w(0.)
                .shrink()
                .items_start()
                .px(S12)
                .py(if controls.followed_output.is_some() {
                    S8
                } else {
                    7.
                })
                .gap(if controls.followed_output.is_some() {
                    S6
                } else {
                    S8
                })
                .radius(8.)
                .fill(p.sheet_3)
                .children(glyph.map(|glyph| icon(glyph, 14., colour)))
                .child(
                    words(label, 12., 16., REGULAR, word_colour)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .wrap()
                        .wrap_anywhere(),
                )
                .children(beside.as_ref().map(|text| {
                    code(text, 11., 16., REGULAR, p.ink_3)
                        .max_w(width * 0.4)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
        }
        Part::Hint { text, style } => reading::hint(p, &key, text, *style),
        Part::Lines {
            path,
            first,
            lines,
            more,
            ..
        } => {
            let PartSyntax::Numbered(syntax, document) = syntax else {
                unreachable!()
            };
            let source = || {
                let last = first.saturating_add(lines.len().saturating_sub(1) as u64);
                let rows = lines
                    .iter()
                    .enumerate()
                    .map(|(index, line)| (first.saturating_add(index as u64), line.as_str()));
                let file = controls.files.as_ref().and_then(|files| {
                    files.group(
                        s,
                        &key,
                        path,
                        rows.clone().map(|(n, text)| (Some(n), Some(text))),
                    )
                });
                numbered(
                    s,
                    &key,
                    file_bar(
                        p,
                        &format!("Lines {first} to {last}"),
                        None,
                        None,
                        file.as_ref(),
                    ),
                    rows,
                    last,
                    more.as_deref(),
                    syntax.clone(),
                    file,
                )
            };
            let Some(document) = document else {
                return source();
            };
            let place: Vec<_> = controls.block.iter().copied().chain([at]).collect();
            file::read(
                s,
                (&key, &place, controls.faces),
                document,
                more.as_deref(),
                source,
            )
        }
        Part::LinesAt {
            path,
            label,
            rows,
            more,
        } => {
            let PartSyntax::Numbered(syntax, _) = syntax else {
                unreachable!()
            };
            let file = controls.files.as_ref().and_then(|files| {
                let symbol = files.symbols_only();
                files.group(
                    s,
                    &key,
                    path,
                    rows.iter()
                        .map(|(n, text)| (Some(*n), (!symbol).then_some(text.as_str()))),
                )
            });
            numbered(
                s,
                &key,
                file_bar(p, label, None, None, file.as_ref()),
                rows.iter().map(|(number, line)| (*number, line.as_str())),
                rows.iter().map(|(number, _)| *number).max().unwrap_or(0),
                more.as_deref(),
                syntax.clone(),
                file,
            )
        }
        Part::Matches(files) => {
            let PartSyntax::Matches(syntax) = syntax else {
                unreachable!()
            };
            matches(s, &key, files, syntax.clone(), controls.files.as_ref())
        }
        Part::SourceMatches(sources) => reading::sources(s, &key, sources),
        Part::Changes(changes) => {
            let PartSyntax::Changes(syntax) = syntax else {
                unreachable!()
            };
            col()
                .key(&key)
                .w_full()
                .min_w(0.)
                .gap(S10)
                .children(changes.iter().enumerate().map(|(file, change)| {
                    let expand = expand.clone();
                    diff::file(
                        s,
                        &change.path,
                        &change.hunks,
                        &syntax[file],
                        FileDraw {
                            key: format!("{key}-{file}"),
                            wide: width >= WIDE_DIFF_BODY,
                            several: changes.len() > 1,
                            expanded,
                            expand_key: format!("{key}-{file}-show"),
                            expand: move |s: &mut App, tx: &mut rune::Tx| expand(s, tx, at),
                            page: None,
                            row_head: None,
                            open: controls
                                .files
                                .as_ref()
                                .map(|scope| (scope, change.path.as_str())),
                        },
                    )
                }))
        }
        Part::Picture(file) | Part::AttachedPicture(file) => picture(
            s,
            &key,
            file,
            width,
            controls.chat,
            pictures.drawn.contains(&at),
            controls.picture_loading,
        ),
        Part::Words { text, fold } => {
            let report = controls.report_height.clone();
            let bind = controls.bind.clone();
            reading::words_card(
                s,
                &key,
                reading::Words {
                    text,
                    literal: false,
                },
                (
                    fold.as_ref().filter(|_| !expanded),
                    controls.words_heights.get(&at).copied(),
                ),
                move |s, height, tx| report(s, tx, at, height),
                move |s, tx| expand(s, tx, at),
                move |control| match bind {
                    Some(bind) => bind(control, at),
                    None => control,
                },
            )
        }
        Part::Parties { from, to, note } => parties(
            s,
            &key,
            &part.speak(),
            (from, to),
            note.as_deref(),
            None,
            reading::party,
        ),
        Part::Rows(rows) => row_list(s, &key, rows),
    }
}

/// Who wrote to whom, then the delivery note at the line's end and the room
/// a post went to beneath it. `party` draws each one.
fn parties(
    s: &InWindow,
    key: &str,
    label: &str,
    (from, to): (&str, &[String]),
    note: Option<&str>,
    room: Option<&str>,
    party: fn(&App, &str) -> El,
) -> El {
    let p = &s.palette;
    let line = row()
        .key(key)
        .role("group")
        .label(label)
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(party(s, from))
        .child(icon(&icons::ARROW_RIGHT, 12., p.ink_4))
        .children(to.iter().map(|name| party(s, name)))
        .child(el().grow(1.))
        .children(note.map(|note| {
            words(note, 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    let Some(room) = room else {
        return line;
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(line)
        .child(reading::hint(
            p,
            &format!("{key}-room"),
            room,
            alfonso_core::panes::call_view::HintStyle::Quiet,
        ))
}

fn caption_facts(facts: &[String], running: bool, p: &Palette) -> Option<El> {
    let fact = |text: String| {
        words(text, 12., 16., REGULAR, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    if running && let Some((status, before)) = facts.split_last() {
        let mut line = row().min_w(0.).shrink().gap(S6).center_y();
        if !before.is_empty() {
            line = line.child(fact(before.join(" · "))).child(fact("·".into()));
        }
        return Some(
            line.child(icon(&icons::CIRCLE_DASHED, 12., p.ink_4))
                .child(fact(status.clone())),
        );
    }
    (!facts.is_empty()).then(|| fact(facts.join(" · ")))
}

fn fact_row(s: &InWindow, key: &str, index: usize, fact: &Fact) -> El {
    let window = s.id();
    let p = &s.palette;
    row()
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .children(fact.icon.map(|mark| icon(glyph(mark), 14., p.ink_4)))
        .child(
            words(fact.words(), 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(fact.copies.as_ref().map(|text| {
            let text = text.clone();
            let label = fact.label.as_deref().unwrap_or("value");
            icon_button(
                format!("{key}-fact-{index}-copy"),
                &icons::COPY,
                &format!("Copy the {}", label.to_lowercase()),
                s.windows.get(window).gate.looks_only(),
                p,
                move |s, tx| copy(s, text.clone(), tx),
            )
        }))
}

pub(super) fn glyph(mark: Icon) -> &'static rune::Icon {
    match mark {
        Icon::Command => &icons::SQUARE_TERMINAL,
        Icon::Folder => &icons::FOLDER,
        Icon::Server => &icons::CPU,
        Icon::Timer => &icons::TIMER,
        Icon::File => &icons::FILE_TEXT,
        Icon::Image => &icons::IMAGE,
        Icon::Search => &icons::SEARCH,
        Icon::Change => &icons::FILE_DIFF,
        Icon::Message => &icons::MESSAGE_SQUARE,
        Icon::Room => &icons::HASH,
        Icon::Work => &icons::TELESCOPE,
        Icon::Rows => &icons::LIST_TREE,
        Icon::Archive => &icons::BOOK_OPEN,
        Icon::Control => &icons::MONITOR,
    }
}

fn ink(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Muted => p.ink_3,
        Tone::Warning => p.warn,
        Tone::Danger => p.danger,
        Tone::Success => p.ok,
    }
}

fn code_text(s: &InWindow, value: &str, spans: Vec<Span>) -> El {
    literal_code(s, value, spans, CODE_LINE)
}

pub(super) fn shell_output(s: &InWindow, key: &str, text: &str) -> El {
    if text.lines().count() >= VIRTUAL_AT {
        let laid = LaidOut {
            text: text.into(),
            colours: Vec::new(),
        };
        expanded_output(s.id(), key, laid, false, CODE_LINE, Format::Literal, None)
    } else {
        code_text(s, text, Vec::new())
    }
}

fn literal_code(s: &InWindow, value: &str, spans: Vec<Span>, line: f32) -> El {
    let window = s.id();
    rich(value.to_owned(), spans)
        .font(TextStyle::new(CODE_SIZE, REGULAR).mono().lh(line))
        .color(s.palette.ink)
        .w_full()
        .min_w(0.)
        .min_h(line)
        .wrap()
        .wrap_anywhere()
        .selectable(!s.windows.get(window).gate.looks_only())
}

fn live_tail(s: &InWindow, value: &str, mut spans: Vec<Span>, line: f32) -> El {
    // The marker is drawn, not part of the text in the Copy button.
    let marked = format!("{value}▌");
    spans.push(Span::new(value.len(), marked.len()).color(s.palette.faint_words()));
    literal_code(s, &marked, spans, line)
}

fn colours(p: &Palette, syntax: &[(Range<usize>, Syntax)], range: &Range<usize>) -> Vec<Span> {
    let first = syntax.partition_point(|(token, _)| token.end <= range.start);
    syntax[first..]
        .iter()
        .take_while(|(token, _)| token.start < range.end)
        .map(|(token, kind)| {
            Span::new(
                token.start.max(range.start) - range.start,
                token.end.min(range.end) - range.start,
            )
            .color(match kind {
                Syntax::Key => p.ink,
                Syntax::String => p.ok,
                Syntax::Number => p.ink,
                Syntax::Boolean => p.page_warning,
            })
        })
        .collect()
}

fn version(data: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    data.hash(&mut hash);
    hash.finish()
}

fn output_text(
    s: &InWindow,
    text: &str,
    range: Range<usize>,
    tokens: &[(Range<usize>, Syntax)],
    source: Option<&SourceSyntax>,
    tail: bool,
    height: f32,
) -> El {
    if let Some(source) = source {
        let spans = source.spans_at(&crate::palette::syntax_theme(&s.kit), range);
        return source_code(s, text, spans);
    }
    let spans = colours(&s.palette, tokens, &range);
    if tail {
        live_tail(s, text, spans, height)
    } else {
        literal_code(s, text, spans, height)
    }
}

struct CopyLines {
    text: String,
    offsets: LineOffsets,
}

impl CopyLines {
    fn joined<'a>(lines: impl IntoIterator<Item = &'a str>) -> Rc<Self> {
        let (text, offsets) = LineOffsets::joined(lines);
        Rc::new(Self { text, offsets })
    }

    fn on_virtual(self: Rc<Self>, list: El, revision: u64) -> El {
        list.virtual_document_copy(revision, move |range| {
            let place = |end: &rune::VirtualDocumentEndpoint| {
                let row = end.row_index();
                let line = self.offsets.line(&self.text, row)?;
                // A running command can draw a caret after its last character.
                Some((row, end.byte_offset().min(line.len())))
            };
            self.offsets
                .copied(&self.text, place(range.start())?, place(range.end())?)
        })
    }
}

/// In a mounted list Rune joins the selected texts, skipping empty ones.
/// Ask the next text for those missing breaks without changing what is drawn.
fn with_copy_breaks<T>(
    lines: impl Iterator<Item = T>,
    is_empty: impl Fn(&T) -> bool,
) -> impl Iterator<Item = (T, u8)> {
    lines.scan(1_u8, move |breaks, line| {
        let before = *breaks;
        *breaks = if is_empty(&line) {
            before.saturating_add(1)
        } else {
            1
        };
        Some((line, before))
    })
}

/// `window` draws it: Rune builds its rows later, handing each the app.
fn expanded_output(
    window: WindowId,
    key: &str,
    laid: LaidOut,
    running: bool,
    height: f32,
    format: Format,
    source: Option<Rc<SourceSyntax>>,
) -> El {
    let name = format!("{key}-line");
    let version = version((&laid.text, running, format));
    let offsets = LineOffsets::new(&laid.text);
    let count = offsets.len() - usize::from(laid.text.is_empty() || laid.text.ends_with('\n'));
    let lines = Rc::new(CopyLines {
        text: laid.text,
        offsets,
    });
    let copied = lines.clone();
    let list = col()
        .key(format!("{key}-lines"))
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            height,
            move |_: &App, index| Cow::Owned(format!("{name}-{index}")),
            move |s: &App, index| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                let bytes = lines.offsets.line(&lines.text, index).expect("drawn line");
                let from = bytes.start;
                let line = lines.text[bytes].trim_end_matches('\r');
                output_text(
                    s,
                    line,
                    from..from + line.len(),
                    &laid.colours,
                    source.as_deref(),
                    running && index + 1 == count,
                    height,
                )
            },
        )
        .virtual_rows_version(version)
        .virtual_overscan(0., 0.);
    copied.on_virtual(list, version)
}

/// A card of numbered source lines under `bar`, building only the lines in
/// sight when there are many.
#[allow(clippy::too_many_arguments)]
fn numbered<'a>(
    s: &InWindow,
    key: &str,
    bar: El,
    rows: impl ExactSizeIterator<Item = (u64, &'a str)>,
    widest: u64,
    more: Option<&str>,
    syntax: Rc<NumberedSyntax>,
    open: Option<FileGroup>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let gutter = (widest.to_string().len() as f32 * 7.).max(34.);
    let open = open.map(|open| open.virtual_lines(rows.len() >= VIRTUAL_AT));
    let file = card(p, 8.)
        .key(key)
        .selection_group(!s.windows.get(window).gate.looks_only())
        .child(bar);
    let body = col().w_full().min_w(0.).py(S4);
    let body = if rows.len() >= VIRTUAL_AT {
        let rows: Arc<[(u64, String)]> = rows.map(|(n, text)| (n, text.into())).collect();
        let version = (
            version((key, &*rows)),
            open.as_ref().map(FileGroup::version),
        );
        let key = key.to_owned();
        body.key(format!("{key}-lines"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                CODE_LINE,
                move |_: &App, index| Cow::Owned(format!("{key}-line-{index}")),
                move |s: &App, index| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    let (number, text) = &rows[index];
                    let line = source_line(
                        s,
                        Some(*number),
                        text,
                        syntax.spans(s, index, text.len()),
                        gutter,
                        1,
                    );
                    file_line(line, open.as_ref(), index, &s.palette)
                },
            )
            .virtual_rows_version(version)
            .virtual_overscan(0., 0.)
    } else {
        body.children(rows.enumerate().map(|(index, (number, text))| {
            let line = source_line(
                s,
                Some(number),
                text,
                syntax.spans(s, index, text.len()),
                gutter,
                1,
            );
            file_line(line, open.as_ref(), index, p)
        }))
    };
    file.child(body)
        .children(more.map(|text| note_bar(p, text)))
}

/// What stands below the lines of a file that may not be the whole file.
pub(super) fn note_bar(p: &Palette, note: &str) -> El {
    file_bar(p, note, None, None, None)
}

/// A line of source beside its number; a line given without one keeps the
/// gutter empty, so it lines up with its numbered neighbours.
fn source_line(
    s: &InWindow,
    number: Option<u64>,
    value: &str,
    spans: Vec<Span>,
    gutter: f32,
    before: u8,
) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .pl(11.)
        .pr(S12)
        .gap(S12)
        .child(
            code(
                number.map_or_else(String::new, |number| number.to_string()),
                CODE_SIZE,
                CODE_LINE,
                REGULAR,
                p.faint_words(),
            )
            .w(gutter)
            .nowrap()
            .copy_breaks(before, 0),
        )
        .child(
            code_text(s, value, spans)
                .copy_breaks(if number.is_none() { before } else { 1 }, 0)
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .shrink(),
        )
}

fn file_bar(
    p: &Palette,
    name: &str,
    folder: Option<&str>,
    count: Option<&str>,
    file: Option<&FileGroup>,
) -> El {
    let bar = row()
        .w_full()
        .min_w(0.)
        .shrink()
        .h(33.)
        .px(S12)
        .gap(S8)
        .center_y()
        .fill(p.sheet_2)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .children(folder.map(|_| icon(&icons::FILE, 14., p.ink_3)))
        .child(
            words(name, 12., 16., MEDIUM, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(folder.map(|folder| {
            words(folder, 11., 15., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
        .children((count.is_some() || file.is_some()).then(|| el().grow(1.)))
        .children(file.map(|file| file.button(p)))
        .children(count.map(|count| words(count, 11., 15., REGULAR, p.ink_3).ml(8.).nowrap()));
    match file {
        Some(file) => file.head(bar, p),
        None => bar,
    }
}

pub(in crate::dialog::call) fn file_line(
    line: El,
    file: Option<&FileGroup>,
    index: usize,
    p: &Palette,
) -> El {
    match file {
        Some(file) => file.line(line, index, p),
        None => line,
    }
}

/// A tool page's written file has its own source text rather than a diff.
pub(in crate::dialog::call) fn written_file(
    s: &InWindow,
    key: &str,
    path: &str,
    text: &str,
    scope: &FileScope<'_>,
    head: Option<super::file_open::RowHead<'_>>,
) -> Option<El> {
    let rows: Vec<_> = text
        .lines()
        .enumerate()
        .map(|(index, text)| (index as u64 + 1, text))
        .collect();
    shown_file(s, key, path, rows, scope, head, None)
}

pub(in crate::dialog::call) fn shown_file(
    s: &InWindow,
    key: &str,
    path: &str,
    rows: Vec<(u64, &str)>,
    scope: &FileScope<'_>,
    head: Option<super::file_open::RowHead<'_>>,
    more: Option<&str>,
) -> Option<El> {
    let file = scope
        .group(
            s,
            key,
            path,
            rows.iter().map(|(line, text)| (Some(*line), Some(*text))),
        )?
        .head_at(head.and_then(|head| head.line));
    let (folder, name) = alfonso_core::paths::split(path);
    let count = rows.len();
    let count = format!("{count} {}", if count == 1 { "line" } else { "lines" });
    let about = head.and_then(|head| head.about).unwrap_or(&count);
    let bar = file_bar(
        &s.palette,
        name,
        Some(folder.unwrap_or_default()),
        Some(about),
        Some(&file),
    );
    let syntax = Rc::new(NumberedSyntax::new(path, &rows, |(number, text)| {
        (*number, *text)
    }));
    let widest = rows.iter().map(|(number, _)| *number).max().unwrap_or(0);
    Some(numbered(
        s,
        key,
        bar,
        rows.into_iter(),
        widest,
        more,
        syntax,
        Some(file),
    ))
}

fn matches(
    s: &InWindow,
    key: &str,
    files: &[FileMatches],
    syntax: Rc<[NumberedSyntax]>,
    scope: Option<&FileScope<'_>>,
) -> El {
    let window = s.id();
    let list = col().key(key).w_full().min_w(0.).gap(S10);
    if files.len() < VIRTUAL_AT {
        return list.children(
            files.iter().enumerate().map(|(i, file)| {
                match_file(s, &format!("{key}-file-{i}"), file, &syntax, i, scope)
            }),
        );
    }
    let version = version(
        files
            .iter()
            .map(|file| {
                (
                    file_version(file),
                    scope.and_then(|scope| scope.path(&file.path)),
                )
            })
            .collect::<Vec<_>>(),
    );
    let files: Arc<[FileMatches]> = Arc::from(files);
    let base = key.to_owned();
    let row_key = base.clone();
    list.growth(GrowthSpec::default())
        .virtual_rows(
            files.len(),
            72.,
            move |_: &App, i| Cow::Owned(format!("{row_key}-file-{i}")),
            move |s: &App, i| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                let scope = FileScope::active(s, window);
                match_file(
                    s,
                    &format!("{base}-file-{i}"),
                    &files[i],
                    &syntax,
                    i,
                    scope.as_ref(),
                )
            },
        )
        .virtual_rows_version(version)
        .virtual_overscan(0., 0.)
}

fn file_version(file: &FileMatches) -> u64 {
    let mut hash = DefaultHasher::new();
    file.path.hash(&mut hash);
    for line in &file.lines {
        (&line.text, line.number, &line.spans).hash(&mut hash);
    }
    hash.finish()
}

fn match_file(
    s: &InWindow,
    key: &str,
    file: &FileMatches,
    syntax: &Rc<[NumberedSyntax]>,
    file_at: usize,
    scope: Option<&FileScope<'_>>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let (folder, name) = alfonso_core::paths::split(&file.path);
    let folder = folder.unwrap_or_default();
    let count = file.lines.len();
    let total = format!("{count} {}", if count == 1 { "line" } else { "lines" });
    let open = scope
        .and_then(|scope| {
            let grep = scope.whole_matches(&file.path);
            scope.group(
                s,
                key,
                &file.path,
                file.lines.iter().map(|line| {
                    (
                        Some(line.number),
                        grep.as_ref()
                            .and_then(|grep| grep.complete(Some(line.number), &line.text, false)),
                    )
                }),
            )
        })
        .map(|open| open.virtual_lines(count >= VIRTUAL_AT));
    let bar = file_bar(p, name, Some(folder), Some(&total), open.as_ref());
    let list = col().w_full().min_w(0.).py(S4);
    let list = if count < VIRTUAL_AT {
        list.children(file.lines.iter().enumerate().map(|(i, line)| {
            file_line(
                match_line(s, line, syntax[file_at].spans(s, i, line.text.len())),
                open.as_ref(),
                i,
                p,
            )
        }))
    } else {
        let version = (file_version(file), open.as_ref().map(FileGroup::version));
        let lines: Arc<[MatchLine]> = Arc::from(file.lines.as_slice());
        let name = key.to_owned();
        let syntax = syntax.clone();
        list.key(format!("{key}-lines"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                CODE_LINE,
                move |_: &App, i| Cow::Owned(format!("{name}-line-{i}")),
                move |s: &App, i| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    let line = match_line(
                        s,
                        &lines[i],
                        syntax[file_at].spans(s, i, lines[i].text.len()),
                    );
                    file_line(line, open.as_ref(), i, &s.palette)
                },
            )
            .virtual_rows_version(version)
            .virtual_overscan(0., 0.)
    };
    card(p, 8.)
        .selection_group(!s.windows.get(window).gate.looks_only())
        .child(bar)
        .child(list)
}

fn match_line(s: &InWindow, line: &MatchLine, spans: Vec<Span>) -> El {
    let spans = match_marks(&line.text, &line.spans, spans, s.palette.ask_wash);
    source_line(s, Some(line.number), &line.text, spans, 34., 1)
}

fn match_marks(text: &str, marks: &[Range<usize>], mut spans: Vec<Span>, mark: Color) -> Vec<Span> {
    // A match marks the ground, without replacing the token's ink.
    spans.extend(
        marks
            .iter()
            .filter(|span| span.start < span.end && text.get((*span).clone()).is_some())
            .map(|span| Span::new(span.start, span.end).bg(mark, 0.)),
    );
    spans
}

fn picture(
    s: &InWindow,
    key: &str,
    file: &StoredFile,
    width: f32,
    chat: Option<&ChatKey>,
    drawn: bool,
    loading: Option<&'static str>,
) -> El {
    let p = &s.palette;
    if !drawn {
        return picture_card(p, key, file, None);
    }
    if file.bytes.is_none()
        && let Some(digest) = file.sha256.as_deref()
    {
        let body = referenced_picture(s, key, file, width, chat, digest, loading);
        return picture_card(p, key, file, Some(body));
    }
    // Pictures whose bytes arrived with the view keep their existing drawing.
    // A transcript reference instead uses the fixed-size frame above.
    let picture = file
        .bytes
        .clone()
        .and_then(|bytes| s.creatures.picture(bytes));
    let sized = |w: u32, h: u32| {
        let factor = ((width - 24.).max(0.) / w.max(1) as f32)
            .min(560. / h.max(1) as f32)
            .min(1.);
        el().size(factor * w as f32, factor * h as f32)
    };
    let picture_body = match picture {
        // Its header gives the size before it has decoded, so what stands
        // below it is in its place from the first draw.
        Some(image) if !s.picture_decodes.ready_in(&image, s.id()) => file
            .bytes
            .as_deref()
            .and_then(alfonso_core::attachments::pixel_size)
            .map_or_else(|| el().size(0., 0.), |(w, h)| sized(w, h)),
        Some(image) if let Some([w, h]) = image.size() => sized(w, h)
            .role("img")
            .label(&file.name)
            .pixels_fit(image.pixels(), SurfaceFit::Fit),
        Some(image)
            if let Some(cannot) = crate::pictures::cannot_show(
                &s.picture_decodes,
                &image,
                file.bytes.as_deref(),
                "the call view",
                true,
                p,
            ) =>
        {
            cannot
        }
        _ => words("The picture is not held here.", 12., 16., REGULAR, p.ink_3).wrap(),
    };
    picture_card(p, key, file, Some(picture_body))
}

fn picture_card(p: &Palette, key: &str, file: &StoredFile, body: Option<El>) -> El {
    card(p, 8.)
        .key(key)
        .gap(S10)
        .padding(S12)
        .children(
            file.detail
                .as_ref()
                .map(|description| words(description, 12., 16., REGULAR, p.ink_3).wrap()),
        )
        .children(body.map(|body| row().w_full().center().child(body)))
}

fn referenced_picture(
    s: &App,
    key: &str,
    file: &StoredFile,
    width: f32,
    chat: Option<&ChatKey>,
    digest: &str,
    loading: Option<&'static str>,
) -> El {
    let p = &s.palette;
    let failed = match s.data.chat_thumbs.get(digest) {
        Some(media::Held::Refused(reason)) => Some(media::Failed::Refused(reason.clone())),
        Some(media::Held::Failed(_, reason)) => Some(media::Failed::Retry(reason.clone())),
        _ => None,
    };
    if let Some(failed) = failed {
        let (reason, retry) = alfonso_core::panes::document::image_failure(&failed);
        let mut body = col().w_full().min_w(0.).gap(S6).child(
            words(reason, 12., 16., REGULAR, p.ink_3)
                .wrap()
                .wrap_anywhere(),
        );
        if retry {
            let digest = digest.to_owned();
            body = body.child(row().child(action(
                format!("{key}-retry"),
                "Try again",
                p,
                move |s, _| super::retry_picture(s, digest.clone()),
            )));
        }
        return body;
    }

    let [frame_w, frame_h] = reference_frame(file, width);
    let image = Shown::peek(&s.chat_files).stored_picture(digest);
    let mut frame = row()
        .key(format!("{key}-image"))
        .size(frame_w, frame_h)
        .center()
        .role("img")
        .label(&file.name)
        .fill(p.sheet_2);
    let mut ready = false;
    if let Some(image) = image {
        if s.picture_decodes.ready(image)
            && let Some([w, h]) = image.size()
        {
            ready = true;
            let factor = (frame_w / w.max(1) as f32)
                .min(frame_h / h.max(1) as f32)
                .min(1.);
            frame = frame.child(
                el().role("img")
                    .label(&file.name)
                    .size(factor * w as f32, factor * h as f32)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        } else if let Some(cannot) =
            crate::pictures::cannot_show(&s.picture_decodes, image, None, "the call view", true, p)
        {
            return frame.child(cannot);
        }
    }
    if !ready {
        return frame.children(loading.map(|words| {
            reading::hint(
                p,
                &format!("{key}-loading"),
                words,
                alfonso_core::panes::call_view::HintStyle::Quiet,
            )
        }));
    }
    let Some(chat) = chat.cloned() else {
        return frame;
    };
    let document = Document::ChatFile {
        chat,
        sha256: digest.to_owned(),
        name: file.name.clone(),
        mime: None,
    };
    pressable(
        frame
            .role("button")
            .label(format!("{}, Open", file.name))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer),
        move |s, tx| crate::panes::document::open(s, document.clone(), Some(tx)),
    )
}

/// Reserve the reference's own aspect ratio. An unknown size keeps a 4:3 box
/// after the thumbnail arrives, with the thumbnail fitted inside it.
fn reference_frame(file: &StoredFile, width: f32) -> [f32; 2] {
    let available = (width - 24.).max(0.);
    let known = file
        .width
        .zip(file.height)
        .filter(|(width, height)| *width > 0 && *height > 0);
    if let Some((w, h)) = known {
        let factor = (available / w as f32).min(420. / h as f32).min(1.);
        return [factor * w as f32, factor * h as f32];
    }
    let height = (available * 3. / 4.).min(420.);
    [height * 4. / 3., height]
}

fn row_list(s: &App, key: &str, rows: &[Row]) -> El {
    let p = &s.palette;
    let list = card(p, 8.).key(key);
    if rows.len() < VIRTUAL_AT {
        return list.children(
            rows.iter()
                .enumerate()
                .map(|(index, entry)| list_row(p, index, entry)),
        );
    }
    let mut hash = DefaultHasher::new();
    for entry in rows {
        (
            &entry.label,
            &entry.detail,
            entry.state.as_ref().map(|(tone, text)| (*tone as u8, text)),
        )
            .hash(&mut hash);
    }
    let rows: Arc<[Row]> = Arc::from(rows);
    let key = key.to_owned();
    list.growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            44.,
            move |_: &App, i| Cow::Owned(format!("{key}-row-{i}")),
            move |s: &App, i| list_row(&s.palette, i, &rows[i]),
        )
        .virtual_rows_version(hash.finish())
        .virtual_overscan(0., 0.)
}

fn list_row(p: &Palette, index: usize, entry: &Row) -> El {
    let mut label = col().w(0.).grow(1.).min_w(0.).shrink().gap(S2).child(
        words(&entry.label, 13., 18., MEDIUM, p.ink)
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    if let Some(detail) = &entry.detail {
        label = label.child(
            words(detail, 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    }
    let element = row()
        .w_full()
        .min_w(0.)
        .shrink()
        .px(S12)
        .py(S8)
        .gap(S12)
        .center_y()
        .child(label)
        .children(entry.state.as_ref().map(|(tone, status)| {
            words(status, 12., 16., MEDIUM, p.in_words(ink(*tone, p)))
                .min_w(0.)
                .shrink()
                .max_w(160.)
                .truncate()
        }));
    col()
        .w_full()
        .children((index > 0).then(|| rule(p)))
        .child(element)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::syntax::Syntax;

    #[test]
    fn a_call_search_match_marks_keywords_strings_and_comments_without_erasing_ink() {
        let kit = rune_kit::Kit::neutral(true);
        let theme = SyntaxTheme::from_kit(&kit);
        let mark = kit.c.success.icon;
        for (text, token) in [
            ("return 1;", Syntax::Keyword),
            ("let x = \"return\";", Syntax::String),
            ("// return nothing", Syntax::Comment),
        ] {
            let start = text.find("return").unwrap();
            let end = start + "return".len();
            let line = MatchLine {
                number: 1,
                text: text.into(),
                spans: std::iter::once(start..end).collect(),
            };
            let syntax = SourceSyntax::new("station.rs", [text]);
            let spans = match_marks(
                &line.text,
                &line.spans,
                syntax.spans(&theme, 0, text.len()),
                mark,
            );
            let (background, inks) = spans.split_last().unwrap();
            assert_eq!(*background, Span::new(start, end).bg(mark, 0.));
            assert!(
                inks.iter().any(|span| span.start <= start as u32
                    && span.end >= end as u32
                    && span.color == Some(theme.color(token))),
                "{text}"
            );
        }
    }
}
