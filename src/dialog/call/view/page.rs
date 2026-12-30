//! A provider page's newer parts, drawn with the dialog's own cards. A part
//! a built view also has goes through the same painter as there; the rest
//! use the same cards, bars, lines and lists.
//!
//! Every control here acts only while the block it belongs to is still the
//! one this window shows, unchanged: a press that arrives after the window
//! stepped to another call, or after the page was evaluated again and the
//! block at that place changed, does nothing.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::Arc,
};

use alfonso_core::panes::{
    call_dialog::{CallRef, LaidOut, Piece},
    call_view::{
        Fold, Format, HintStyle, Opens, Part, PictureBudget,
        page::{
            self as lowered, Destination, FileChange, MatchGroup, NO_DETAILS, NumberedLines,
            OutputStream, PICTURE_LOADING, PagePart, PageParts, PagePictures, PageRow,
            STANDARD_ERROR,
        },
    },
};
use rune::{Cursor, El, GrowthSpec, Tx, col};

use super::{
    CODE_LINE, Controls, CopyLines, NumberedSyntax, PartSyntax, RUNNING_CODE_LINE, VIRTUAL_AT,
    WIDE_DIFF_BODY, card, draw_part, expand_bar, expanded_output, file_bar, file_line, list_row,
    literal_code, live_tail, match_marks, numbered, reading, source_line, with_copy_breaks,
};
use crate::dialog::call::{
    Opened, active_mut,
    file_open::{Group as FileGroup, Scope as FileScope},
    parts::diff::{self, FileDraw, PageFile},
};
use crate::state::{InWindow, WindowId};
use crate::ui::scale::{S4, S6, S10, S12};
use crate::{dialog::Dialog, state::App, ui::pressable};

/// A fold of a page part, by its block's path, the part's place in the
/// block and which of the part's pieces it is (an output's start or end,
/// one file of a group); a part with one fold uses 0.
pub(in crate::dialog::call) type FoldAt = (Vec<usize>, usize, usize);

/// The colours of a page's numbered lines, kept while the part they colour
/// stays the same, as a built view keeps its own.
#[derive(Default)]
pub(in crate::dialog::call) struct SyntaxCache(RefCell<BTreeMap<(Vec<usize>, usize), KeptSyntax>>);

struct KeptSyntax {
    part: PagePart,
    syntax: Rc<[Rc<NumberedSyntax>]>,
}

impl SyntaxCache {
    fn numbered(
        &self,
        path: &[usize],
        at: usize,
        part: &PagePart,
        make: impl FnOnce() -> Vec<NumberedSyntax>,
    ) -> Rc<[Rc<NumberedSyntax>]> {
        let key = (path.to_vec(), at);
        let mut held = self.0.borrow_mut();
        if let Some(held) = held.get(&key).filter(|held| held.part == *part) {
            return held.syntax.clone();
        }
        let syntax: Rc<[_]> = make().into_iter().map(Rc::new).collect();
        held.insert(
            key,
            KeptSyntax {
                part: part.clone(),
                syntax: syntax.clone(),
            },
        );
        syntax
    }
}

/// What the whole page decides for each of its blocks.
pub(in crate::dialog::call) struct PageDraw<'a> {
    pub lowered: &'a PageParts,
    pub pictures: PagePictures,
    pub width: f32,
}

impl<'a> PageDraw<'a> {
    pub(in crate::dialog::call) fn new(lowered: &'a PageParts, width: f32) -> Self {
        Self {
            pictures: lowered.pictures(),
            lowered,
            width,
        }
    }

    pub(in crate::dialog::call) fn attachments(
        &self,
        s: &InWindow,
        opened: &Opened,
    ) -> impl Iterator<Item = El> {
        self.pictures.attached.iter().map(move |&at| {
            super::picture(
                s,
                &format!("call-attachment-{at}"),
                &self.lowered.attachments[at],
                self.width,
                opened.chat.as_ref(),
                true,
                Some(PICTURE_LOADING),
            )
        })
    }

    pub(in crate::dialog::call) fn hides_block(&self, path: &[usize]) -> bool {
        let Some(at) = self
            .lowered
            .blocks
            .iter()
            .position(|block| block.path == path)
        else {
            return true;
        };
        self.lowered.blocks[at].parts.is_empty() || self.pictures.hidden.contains(&(at, 0))
    }
}

/// Which control of a block a pointer went down on: a fold of a part (an
/// output's start or end, a file of a group, a fold of words), a row that
/// opens something, or a match group's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dialog::call) enum ControlAt {
    Fold { part: usize, piece: usize },
    Row { part: usize, row: usize },
    Group { part: usize, group: usize },
}

/// The control a pointer went down on, as it was drawn then: its block's
/// content, named by the number the window gave that content, and its
/// place in the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dialog::call) struct Held {
    content: u64,
    control: ControlAt,
}

/// A block's parts as last drawn, and the number naming that content.
type DrawnBlock = (Rc<[PagePart]>, u64);

/// The newer blocks a window last drew, each with a number naming its
/// content. A block drawn again unchanged keeps its number and its parts;
/// changed content gets a number the window never gave before, so a
/// control drawn for the old content can be told from one drawn for the
/// new, even at the same place.
#[derive(Default)]
pub(in crate::dialog::call) struct Drawn {
    blocks: RefCell<BTreeMap<Vec<usize>, DrawnBlock>>,
    last: std::cell::Cell<u64>,
}

impl Drawn {
    fn content(&self, path: &[usize], parts: &[PagePart]) -> DrawnBlock {
        let mut blocks = self.blocks.borrow_mut();
        if let Some((kept, content)) = blocks.get(path).filter(|(kept, _)| kept[..] == *parts) {
            return (kept.clone(), *content);
        }
        let content = self.last.get() + 1;
        self.last.set(content);
        let kept: Rc<[PagePart]> = parts.into();
        blocks.insert(path.to_vec(), (kept.clone(), content));
        (kept, content)
    }

    /// Forgets the blocks drawn for a call the window no longer shows. The
    /// numbers go on counting, so none is ever given twice.
    pub(in crate::dialog::call) fn clear(&self) {
        self.blocks.borrow_mut().clear();
    }
}

/// The block a control belongs to, as the window showed it when the
/// control was drawn.
#[derive(Clone)]
struct Target {
    window: WindowId,
    call: CallRef,
    path: Rc<[usize]>,
    parts: Rc<[PagePart]>,
    content: u64,
}

impl Target {
    /// `control` as drawn now. When a pointer goes down on it, the window
    /// keeps which control and content it went down on. Rune delivers the
    /// release to whatever is drawn under the pointer then, so a release
    /// over a control redrawn for other content in the meantime can be
    /// told apart and does nothing.
    fn bind(&self, control: El, at: ControlAt) -> El {
        let (window, held) = (
            self.window,
            Held {
                content: self.content,
                control: at,
            },
        );
        control.on_pressing_change(move |s: &mut App, pressing, _| {
            if pressing && let Some(Dialog::Call(opened)) = &*s.windows.get(window).dialog {
                opened.page_press.set(Some(held));
            }
        })
    }

    /// Whether the press `tx` handles is one on `at` as drawn now. A key
    /// acts on the control focused when it is pressed; a pointer acts only
    /// on the control it went down on, unredrawn for other content.
    fn pressed(&self, s: &App, tx: &Tx, at: ControlAt) -> bool {
        if tx.press_point().is_none() {
            return true;
        }
        let Some(Dialog::Call(opened)) = &*s.windows.get(self.window).dialog else {
            return false;
        };
        opened.page_press.take()
            == Some(Held {
                content: self.content,
                control: at,
            })
    }

    /// Whether the window still shows this call's View with this block,
    /// unchanged, at the same place.
    fn shown(&self, s: &App) -> bool {
        matches!(
            &*s.windows.get(self.window).dialog,
            Some(Dialog::Call(opened)) if opened.call == self.call
                && opened
                    .shown_block(s, &self.path)
                    .is_some_and(|parts| parts[..] == self.parts[..])
        )
    }

    fn show_all(&self, s: &mut App, tx: &Tx, part: usize, piece: usize) {
        if !self.pressed(s, tx, ControlAt::Fold { part, piece }) || !self.shown(s) {
            return;
        }
        let fold = (self.path.to_vec(), part, piece);
        if let Some(opened) = active_mut(s, self.window)
            && !opened.page_folds.contains(&fold)
        {
            opened.page_folds.insert(fold);
        }
    }

    fn open(&self, s: &mut App, tx: &mut Tx, at: ControlAt, to: &Destination) {
        if !self.pressed(s, tx, at) || !self.shown(s) {
            return;
        }
        if let Some(opens) = opens(s, to) {
            super::open(s, &opens, tx);
        }
    }

    fn report_height(&self, s: &mut App, tx: &mut Tx, part: usize, height: f32) {
        let fold = (self.path.to_vec(), part, 0);
        let changed = matches!(
            &*s.windows.get(self.window).dialog,
            Some(Dialog::Call(opened)) if opened.call == self.call
                && opened.page_heights.get(&fold) != Some(&height)
        );
        if changed && let Some(opened) = active_mut(s, self.window) {
            opened.page_heights.insert(fold, height);
        } else {
            // Moving the card can report a height without changing it.
            tx.live_only();
        }
    }
}

/// What a page's destination opens while the app can open it: an ask, an
/// artifact or a work item, through the same opener and checks as a built
/// view's button. Anything else keeps its words and offers no control.
fn opens(s: &App, to: &Destination) -> Option<Opens> {
    if !to.openable() {
        return None;
    }
    let opens = match to {
        Destination::Ask(id) => Opens::Ask(id.clone()),
        Destination::Work(id) => Opens::Work(id.clone()),
        Destination::Artifact(id) => Opens::Link(id.clone()),
        Destination::Peer(_) | Destination::Shell(_) | Destination::File(_) => return None,
    };
    super::available(s, &opens).then_some(opens)
}

/// What a page whose every block was left out shows instead: one quiet
/// line saying there are no details, with nothing to copy or press.
pub(in crate::dialog::call) fn nothing(s: &InWindow) -> El {
    reading::hint(
        &s.palette,
        "call-page-nothing",
        NO_DETAILS,
        HintStyle::Quiet,
    )
}

/// The page-wide line saying how many pictures past the limit aren't shown.
pub(in crate::dialog::call) fn pictures_not_shown(s: &InWindow, page: &PageDraw<'_>) -> Option<El> {
    (page.pictures.not_shown > 0)
        .then(|| super::pictures_not_shown(&s.palette, "call-page", page.pictures.not_shown))
}

/// One newer block of the page, at `path`, drawn from its lowered parts.
pub(in crate::dialog::call) fn block(
    s: &InWindow,
    opened: &Opened,
    page: &PageDraw<'_>,
    path: &[usize],
    parts: &[PagePart],
) -> El {
    let key = format!("call-page-{path:?}");
    let (parts_held, content) = opened.page_drawn.content(path, parts);
    let target = Target {
        window: s.id(),
        call: opened.call.clone(),
        path: path.into(),
        parts: parts_held,
        content,
    };
    let block_at = page
        .lowered
        .blocks
        .iter()
        .position(|block| block.path == path);
    let budget = PictureBudget {
        drawn: page
            .pictures
            .drawn
            .iter()
            .filter(|(at, _)| Some(*at) == block_at)
            .map(|(_, part)| *part)
            .collect(),
        ..PictureBudget::default()
    };
    let folds: BTreeSet<(usize, usize)> = opened
        .page_folds
        .iter()
        .filter(|(at, _, _)| at == path)
        .map(|(_, part, piece)| (*part, *piece))
        .collect();
    let expanded: BTreeSet<usize> = folds
        .iter()
        .filter(|(_, piece)| *piece == 0)
        .map(|(part, _)| *part)
        .collect();
    let heights: BTreeMap<usize, f32> = opened
        .page_heights
        .iter()
        .filter(|((at, _, _), _)| at == path)
        .map(|((_, part, _), height)| (*part, *height))
        .collect();
    // A running output's caption carries the live mark, as a built view's
    // followed command output does.
    let running_caption = parts
        .iter()
        .position(|part| matches!(part, PagePart::Output { running: true, .. }))
        .and_then(|at| at.checked_sub(1))
        .filter(|at| matches!(parts[*at], PagePart::Native(Part::Caption { .. })));
    let controls = Controls {
        key: &key,
        files: FileScope::new(s, opened),
        chat: opened.chat.as_ref(),
        expanded: &expanded,
        words_heights: &heights,
        block: path,
        faces: &opened.file_faces,
        syntax: &opened.syntax,
        followed_output: running_caption,
        expand: {
            let target = target.clone();
            Rc::new(move |s, tx, at| target.show_all(s, tx, at, 0))
        },
        report_height: {
            let target = target.clone();
            Rc::new(move |s, tx, at, height| target.report_height(s, tx, at, height))
        },
        picture_loading: Some(PICTURE_LOADING),
        bind: {
            let target = target.clone();
            Some(Rc::new(move |control, part| {
                target.bind(control, ControlAt::Fold { part, piece: 0 })
            }))
        },
    };
    let one = |at: usize, part: &PagePart| -> El {
        let part_key = format!("{key}-{at}");
        match part {
            PagePart::Native(native) => draw_part(
                s,
                native,
                at,
                page.width,
                &controls,
                &budget,
                &PartSyntax::Plain,
            ),
            PagePart::Output { streams, running } => output(
                s,
                opened,
                &controls,
                Place {
                    key: &part_key,
                    at,
                    target: &target,
                    folds: &folds,
                },
                streams,
                *running,
            ),
            PagePart::FileChanges(files) => changes(
                s,
                opened,
                Place {
                    key: &part_key,
                    at,
                    target: &target,
                    folds: &folds,
                },
                files,
                page.width,
            ),
            PagePart::Lines(lines) => numbered_lines(s, opened, &part_key, path, at, part, lines),
            PagePart::Matches { groups, count } => matches(
                s,
                opened,
                Place {
                    key: &part_key,
                    at,
                    target: &target,
                    folds: &folds,
                },
                part,
                groups,
                count.as_deref(),
            ),
            PagePart::Rows(rows) => {
                open_rows(s, &part_key, at, rows, &target, controls.files.as_ref())
            }
            PagePart::Parties {
                from,
                to,
                room,
                note,
            } => super::parties(
                s,
                &part_key,
                &part.speak(),
                (from, to),
                note.as_deref(),
                room.as_deref().map(lowered::room).as_deref(),
                reading::party_by_id,
            ),
            PagePart::Text { text, fold } => {
                let (report, expand) = (controls.report_height.clone(), controls.expand.clone());
                reading::words_card(
                    s,
                    &part_key,
                    reading::Words {
                        text,
                        literal: true,
                    },
                    (
                        fold.as_ref().filter(|_| !expanded.contains(&at)),
                        heights.get(&at).copied(),
                    ),
                    move |s, height, tx| report(s, tx, at, height),
                    move |s, tx| expand(s, tx, at),
                    |control| target.bind(control, ControlAt::Fold { part: at, piece: 0 }),
                )
            }
        }
    };
    let mut body = col().key(&key).w_full().min_w(0.).gap(S12);
    let mut list = parts.iter().enumerate().peekable();
    while let Some((at, part)) = list.next() {
        let mut section = one(at, part);
        // A caption and the card it heads stay together, as in a built view.
        if matches!(part, PagePart::Native(Part::Caption { .. }))
            && let Some((next_at, next)) =
                list.next_if(|(_, next)| !matches!(next, PagePart::Native(Part::Caption { .. })))
        {
            section = col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .child(section)
                .child(one(next_at, next));
        }
        body = body.child(section);
    }
    body
}

/// Where a part is drawn: its key, its place in the block, the block it
/// belongs to and which of its folds are open.
struct Place<'a> {
    key: &'a str,
    at: usize,
    target: &'a Target,
    folds: &'a BTreeSet<(usize, usize)>,
}

impl Place<'_> {
    fn open(&self, piece: usize) -> bool {
        self.folds.contains(&(self.at, piece))
    }

    fn show_all(&self, piece: usize) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
        let (target, at) = (self.target.clone(), self.at);
        move |s: &mut App, tx: &mut Tx| target.show_all(s, tx, at, piece)
    }

    /// The fold `piece` of this part, bound to the content it was drawn
    /// for when a pointer goes down on it.
    fn bind(&self, piece: usize) -> impl Fn(El) -> El + 'static {
        let (target, part) = (self.target.clone(), self.at);
        move |control| target.bind(control, ControlAt::Fold { part, piece })
    }
}

/// A command's streams in the code card of a built view's output: each
/// stream's start, the line naming what the service left out, then its end,
/// with the error stream under its own caption. While the command runs, the
/// last text carries the live mark and the window keeps it in sight.
fn output(
    s: &InWindow,
    opened: &Opened,
    controls: &Controls<'_>,
    place: Place<'_>,
    streams: &[OutputStream],
    running: bool,
) -> El {
    let p = &s.palette;
    let selectable = !s.window().gate.looks_only();
    let line = if running {
        RUNNING_CODE_LINE
    } else {
        CODE_LINE
    };
    let last = streams.len().saturating_sub(1);
    // The dialog's View scroller, which keeps the live end in sight.
    let scroller = format!("call-scroll-{:?}-View", opened.call);
    let mut list = col().key(place.key).w_full().min_w(0.).gap(S12);
    for (index, stream) in streams.iter().enumerate() {
        let key = format!("{}-{index}", place.key);
        let end = stream.end.as_deref().filter(|end| !end.is_empty());
        let mut code_card = card(p, 8.).key(&key).selection_group(selectable);
        // The start, the gap the service left, then the end; the live mark
        // goes on the last text the command printed.
        let piece = |code_card: El, at: usize, text: &str, tail: bool| {
            code_card.children(stream_text(
                s,
                &format!("{key}-{at}"),
                text,
                StreamText {
                    expanded: place.open(at),
                    tail: running && index == last && tail,
                    line,
                    scroller: &scroller,
                },
                place.show_all(at),
                place.bind(at),
            ))
        };
        if !stream.start.is_empty() {
            code_card = piece(code_card, index * 2, &stream.start, end.is_none());
        }
        if let Some(gap) = &stream.gap {
            code_card = code_card.child(gap_band(p, &key, gap));
        }
        if let Some(end) = end {
            code_card = piece(code_card, index * 2 + 1, end, true);
        }
        list = list.child(if stream.error {
            let caption = Part::Caption {
                label: STANDARD_ERROR.into(),
                facts: Vec::new(),
                copies: None,
            };
            let caption_key = format!("{key}-error");
            let caption_controls = Controls {
                key: &caption_key,
                files: None,
                chat: controls.chat,
                expanded: controls.expanded,
                words_heights: controls.words_heights,
                block: controls.block,
                faces: controls.faces,
                syntax: controls.syntax,
                followed_output: None,
                expand: controls.expand.clone(),
                report_height: controls.report_height.clone(),
                picture_loading: None,
                bind: None,
            };
            col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .child(draw_part(
                    s,
                    &caption,
                    0,
                    0.,
                    &caption_controls,
                    &PictureBudget::default(),
                    &PartSyntax::Plain,
                ))
                .child(code_card)
        } else {
            code_card
        });
    }
    list
}

/// The line between a stream's start and end naming what the service left
/// out. It is drawn as a change card marks unchanged lines: there is
/// nothing to open, since the app never held those lines.
fn gap_band(p: &crate::palette::Palette, key: &str, gap: &str) -> El {
    diff::quiet_band(p, gap).key(format!("{key}-gap"))
}

struct StreamText<'a> {
    expanded: bool,
    tail: bool,
    line: f32,
    scroller: &'a str,
}

/// One stream piece in a built output's fold: its first and last lines with
/// the rest behind Show all, all of it once shown, and only the lines in
/// sight built when there are many.
fn stream_text(
    s: &InWindow,
    key: &str,
    text: &str,
    StreamText {
        expanded,
        tail,
        line,
        scroller,
    }: StreamText<'_>,
    show_all: impl Fn(&mut App, &mut Tx) + Clone + 'static,
    bind: impl Fn(El) -> El,
) -> Vec<El> {
    let p = &s.palette;
    if expanded && text.lines().count() >= VIRTUAL_AT {
        let laid = LaidOut {
            text: text.to_owned(),
            colours: Vec::new(),
        };
        return vec![expanded_output(
            s.id(),
            key,
            laid,
            tail,
            line,
            Format::Literal,
            None,
        )];
    }
    let trimmed = text.trim_end_matches('\n').len();
    Fold::OUTPUT
        .pieces(text, expanded)
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(range, shown) => {
                let end = range.end >= trimmed;
                let words = if tail && end {
                    follow(live_tail(s, shown, Vec::new(), line), key, shown, scroller)
                } else {
                    literal_code(s, shown, Vec::new(), line)
                };
                col().w_full().px(S12).py(S10).child(words)
            }
            Piece::Cut(count) => bind(expand_bar(
                p,
                format!("{count} lines not shown"),
                format!("{key}-show"),
                show_all.clone(),
            )),
        })
        .collect()
}

/// The live end of a running output, keyed by what it holds: each new end
/// is a new element, which brings itself into sight in the dialog's
/// scroller as it appears. An output that has stopped has no such end, so
/// nothing is followed after it.
fn follow(tail: El, key: &str, text: &str, scroller: &str) -> El {
    let mut hash = DefaultHasher::new();
    text.hash(&mut hash);
    let end = format!("{key}-end-{:x}", hash.finish());
    let (scroller, end_key) = (scroller.to_owned(), end.clone());
    tail.key(end)
        .on_mount(move |_: &mut App, tx| tx.scroll_into_view_in(scroller.clone(), end_key.clone()))
}

/// A page's changed files, each in a built view's change card under its
/// name, folder and how it changed. Only the line numbers the page gave are
/// shown, and the group shares one bound on the lines drawn.
fn changes(
    s: &InWindow,
    opened: &Opened,
    place: Place<'_>,
    files: &[FileChange],
    width: f32,
) -> El {
    let available: Vec<usize> = files
        .iter()
        .map(|file| {
            file.hunks
                .iter()
                .map(|hunk| hunk.hunk.hunk.lines.len() + hunk.hunk.plain.len())
                .sum()
        })
        .collect();
    let mut left = diff::MAX_LINES;
    let mut drawn = Vec::new();
    for (index, lines) in available.iter().enumerate() {
        if left == 0 && index > 0 {
            break;
        }
        let limit = left.min(*lines);
        left -= limit;
        drawn.push((index, limit));
    }
    let hidden_after: usize = available[drawn.len()..].iter().sum();
    let last = drawn.len().saturating_sub(1);
    let scope = FileScope::new(s, opened);
    col()
        .key(place.key)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(drawn.into_iter().map(|(index, limit)| {
            let file = &files[index];
            let hunks: Vec<_> = file.hunks.iter().map(|hunk| hunk.hunk.clone()).collect();
            let mut syntax_key = place.target.path.to_vec();
            syntax_key.extend([place.at, index]);
            let syntax = opened
                .provider_syntax
                .for_named(&syntax_key, &file.path, &hunks);
            diff::file(
                s,
                &crate::chat::tools::home(&file.path),
                &hunks,
                &syntax,
                FileDraw {
                    key: format!("{}-{index}", place.key),
                    wide: width >= WIDE_DIFF_BODY,
                    several: true,
                    expanded: place.open(index),
                    expand_key: format!("{}-{index}-show", place.key),
                    expand: place.show_all(index),
                    open: scope.as_ref().map(|scope| (scope, file.path.as_str())),
                    row_head: None,
                    page: Some(PageFile {
                        bind: Rc::new(place.bind(index)),
                        head: file.head(),
                        sides: file
                            .hunks
                            .iter()
                            .map(|hunk| [hunk.old_start.is_some(), hunk.new_start.is_some()])
                            .collect(),
                        limit,
                        hidden_after: if index == last { hidden_after } else { 0 },
                    }),
                },
            )
        }))
}

/// Numbered lines of one file in a built view's source card, under the
/// file's name and folder and which lines they are.
fn numbered_lines(
    s: &InWindow,
    opened: &Opened,
    key: &str,
    path: &[usize],
    at: usize,
    part: &PagePart,
    lines: &NumberedLines,
) -> El {
    let p = &s.palette;
    let syntax = opened.page_syntax.numbered(path, at, part, || {
        vec![NumberedSyntax::new(
            &lines.path,
            &lines.rows,
            |(n, text)| (*n, text.as_str()),
        )]
    });
    let open = FileScope::new(s, opened).and_then(|scope| {
        scope.group(
            s,
            key,
            &lines.path,
            lines
                .rows
                .iter()
                .map(|(n, text)| (Some(*n), Some(text.as_str()))),
        )
    });
    let bar = if lines.path.is_empty() {
        file_bar(
            p,
            lines.label.as_deref().unwrap_or_default(),
            None,
            None,
            None,
        )
    } else {
        let (folder, name) = alfonso_core::paths::split(&lines.path);
        let folder = folder.unwrap_or_default();
        file_bar(p, name, Some(folder), lines.label.as_deref(), open.as_ref())
    };
    numbered(
        s,
        key,
        bar,
        lines
            .rows
            .iter()
            .map(|(number, text)| (*number, text.as_str())),
        lines
            .rows
            .iter()
            .map(|(number, _)| *number)
            .max()
            .unwrap_or(0),
        None,
        syntax[0].clone(),
        open,
    )
}

/// Search results in a built view's match cards, one for each group, then
/// the count the search reported. A group that names something the app can
/// open opens it from its head.
fn matches(
    s: &InWindow,
    opened: &Opened,
    place: Place<'_>,
    part: &PagePart,
    groups: &[MatchGroup],
    count: Option<&str>,
) -> El {
    let p = &s.palette;
    let scope = FileScope::new(s, opened);
    let syntax = opened
        .page_syntax
        .numbered(&place.target.path, place.at, part, || {
            groups
                .iter()
                .map(|group| {
                    // A line without a number stands alone, so no token
                    // runs on into it from its neighbour.
                    NumberedSyntax::new(&group.title, &group.lines, |line| {
                        (line.number.unwrap_or(u64::MAX), line.text.as_str())
                    })
                })
                .collect()
        });
    let cards = col().key(place.key).w_full().min_w(0.).gap(S10);
    let at = place.at;
    let group_card = move |s: &InWindow,
                           key: &str,
                           index,
                           group: &MatchGroup,
                           syntax: Rc<NumberedSyntax>,
                           target: &Target,
                           scope: Option<&FileScope<'_>>| {
        match_group(
            s,
            &format!("{key}-group-{index}"),
            (
                group,
                ControlAt::Group {
                    part: at,
                    group: index,
                },
            ),
            syntax,
            target,
            scope,
        )
    };
    let cards = if groups.len() < VIRTUAL_AT {
        cards.children(groups.iter().enumerate().map(|(index, group)| {
            group_card(
                s,
                place.key,
                index,
                group,
                syntax[index].clone(),
                place.target,
                scope.as_ref(),
            )
        }))
    } else {
        let mut hash = DefaultHasher::new();
        place.key.hash(&mut hash);
        for group in groups {
            group.hash(&mut hash);
            if let Some(Destination::File(path)) = &group.open {
                scope
                    .as_ref()
                    .and_then(|scope| scope.path(path))
                    .hash(&mut hash);
            }
        }
        let groups: Arc<[MatchGroup]> = Arc::from(groups);
        let window = s.id();
        let key = place.key.to_owned();
        let row_key = key.clone();
        let target = place.target.clone();
        cards
            .growth(GrowthSpec::default())
            .virtual_rows(
                groups.len(),
                72.,
                move |_: &App, index| Cow::Owned(format!("{row_key}-group-{index}")),
                move |s: &App, index| {
                    let scope = FileScope::active(s, window);
                    group_card(
                        &InWindow::new(s, window),
                        &key,
                        index,
                        &groups[index],
                        syntax[index].clone(),
                        &target,
                        scope.as_ref(),
                    )
                },
            )
            .virtual_rows_version(hash.finish())
            .virtual_overscan(0., 0.)
    };
    col().w_full().min_w(0.).gap(S10).child(cards).children(
        count.map(|count| {
            reading::hint(p, &format!("{}-count", place.key), count, HintStyle::Quiet)
        }),
    )
}

fn match_group(
    s: &InWindow,
    key: &str,
    (group, at): (&MatchGroup, ControlAt),
    syntax: Rc<NumberedSyntax>,
    target: &Target,
    scope: Option<&FileScope<'_>>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let count = group.lines.len();
    let total = format!("{count} {}", if count == 1 { "line" } else { "lines" });
    let open = scope.and_then(|scope| {
        let Some(Destination::File(path)) = &group.open else {
            return None;
        };
        let grep = scope.whole_matches(path);
        scope.group(
            s,
            key,
            path,
            group.lines.iter().map(|line| {
                (
                    line.number,
                    grep.as_ref()
                        .and_then(|grep| grep.complete(line.number, &line.text, line.cut)),
                )
            }),
        )
    });
    let open = open.map(|open| open.virtual_lines(count >= VIRTUAL_AT));
    let (name, folder) = if open.is_some() && group.subtitle.is_none() {
        let (folder, name) = alfonso_core::paths::split(&group.title);
        (name, folder.or(Some("")))
    } else {
        (group.title.as_str(), group.subtitle.as_deref())
    };
    let mut bar = file_bar(p, name, folder, Some(&total), open.as_ref());
    if let Some(to) = group.open.as_ref().filter(|to| opens(s, to).is_some()) {
        let open = (target.clone(), to.clone());
        bar = target.bind(
            pressable(
                bar.key(format!("{key}-open"))
                    .role("link")
                    .label(format!("{}, Open", group.title))
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(Cursor::Pointer)
                    .hover(p.sheet_3),
                move |s, tx| open.0.open(s, tx, at, &open.1),
            ),
            at,
        );
    }
    let list = col().key(format!("{key}-lines")).w_full().min_w(0.).py(S4);
    let blank = |line: &&lowered::FoundLine| line.number.is_none() && line.text.is_empty();
    let list = if count < VIRTUAL_AT {
        list.children(with_copy_breaks(group.lines.iter(), blank).enumerate().map(
            |(index, (line, before))| {
                let line = found_line(s, line, syntax.spans(s, index, line.text.len()), before);
                file_line(line, open.as_ref(), index, p)
            },
        ))
    } else {
        let mut hash = DefaultHasher::new();
        for line in &group.lines {
            (&line.text, line.number, &line.spans).hash(&mut hash);
        }
        let version = hash.finish();
        let open_version = open.as_ref().map(FileGroup::version);
        let lines: Arc<[_]> = Arc::from(group.lines.as_slice());
        let name = key.to_owned();
        let copied = lines
            .iter()
            .all(|line| line.number.is_none())
            .then(|| CopyLines::joined(lines.iter().map(|line| line.text.as_str())));
        let breaks: Vec<_> = with_copy_breaks(lines.iter(), blank)
            .map(|(_, before)| before)
            .collect();
        let list = list
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                CODE_LINE,
                move |_: &App, index| Cow::Owned(format!("{name}-line-{index}")),
                move |s: &App, index| {
                    // The list builds these lines later, as they come into
                    // sight; the window is captured so each reads this
                    // window's own state.
                    let s = &InWindow::new(s, window);
                    let line = &lines[index];
                    let line = found_line(
                        s,
                        line,
                        syntax.spans(s, index, line.text.len()),
                        breaks[index],
                    );
                    file_line(line, open.as_ref(), index, &s.palette)
                },
            )
            .virtual_rows_version((version, open_version))
            .virtual_overscan(0., 0.);
        if let Some(copied) = copied {
            copied.on_virtual(list, version)
        } else {
            list
        }
    };
    card(p, 8.)
        .key(key)
        .selection_group(!s.window().gate.looks_only())
        .child(bar)
        .child(list)
}

fn found_line(s: &InWindow, line: &lowered::FoundLine, spans: Vec<rune::Span>, before: u8) -> El {
    let spans = match_marks(&line.text, &line.spans, spans, s.palette.ask_wash);
    source_line(s, line.number, &line.text, spans, 34., before)
}

/// A built view's list, in which a row naming something the app can open
/// opens it when pressed.
fn open_rows(
    s: &InWindow,
    key: &str,
    part: usize,
    rows: &[PageRow],
    target: &Target,
    scope: Option<&FileScope<'_>>,
) -> El {
    if rows.iter().all(|row| row.line.is_none()) {
        return row_controls(s, key, part, 0, rows, target);
    }
    if let Some(scope) = scope {
        let paths: Vec<_> = rows
            .iter()
            .map(|row| match &row.open {
                Some(Destination::File(path)) => Some(path.as_str()),
                _ => None,
            })
            .collect();
        if paths.iter().any(Option::is_some) {
            let mut list = col().w_full().min_w(0.).gap(S10).key(key);
            let mut at = 0;
            while at < rows.len() {
                let path = paths[at];
                let through = if scope.zoom_symbols() && rows[at].line.is_some() {
                    at + 1
                } else {
                    at + paths[at..]
                        .iter()
                        .take_while(|candidate| **candidate == path)
                        .count()
                };
                if let Some(path) = path {
                    let group = format!("{key}-file-{at}");
                    let slice = &rows[at..through];
                    let open =
                        scope.group(s, &group, path, slice.iter().map(|row| (row.line, None)));
                    if let Some(open) = open {
                        let header_only =
                            slice.len() == 1 && (slice[0].line.is_none() || scope.zoom_symbols());
                        if header_only {
                            let (folder, name) = alfonso_core::paths::split(path);
                            let (name, folder) = if scope.zoom_symbols() && slice[0].line.is_some()
                            {
                                (slice[0].row.label.as_str(), None)
                            } else {
                                (name, Some(folder.unwrap_or_default()))
                            };
                            let count = slice[0].row.detail.as_deref().or_else(|| {
                                slice[0].row.state.as_ref().map(|(_, words)| words.as_str())
                            });
                            list = list.child(card(&s.palette, 8.).child(file_bar(
                                &s.palette,
                                name,
                                folder,
                                count,
                                Some(&open),
                            )));
                        } else {
                            list = list.child(file_rows(s, &group, path, slice, open));
                        }
                        at = through;
                        continue;
                    }
                }
                list = list.child(row_controls(s, key, part, at, &rows[at..through], target));
                at = through;
            }
            return list;
        }
    }
    row_controls(s, key, part, 0, rows, target)
}

fn file_rows(s: &InWindow, key: &str, path: &str, rows: &[PageRow], open: FileGroup) -> El {
    let p = &s.palette;
    let open = open.virtual_lines(rows.len() >= VIRTUAL_AT);
    let (folder, name) = alfonso_core::paths::split(path);
    let bar = file_bar(p, name, Some(folder.unwrap_or_default()), None, Some(&open));
    let draw_row = |s: &InWindow, open: &FileGroup, index: usize, row: &PageRow| {
        let drawn = list_row(&s.palette, index, &row.row);
        open.line(drawn, index, &s.palette)
    };
    let list = col().w_full().min_w(0.).key(format!("{key}-lines"));
    let list = if rows.len() < VIRTUAL_AT {
        list.children(
            rows.iter()
                .enumerate()
                .map(|(index, row)| draw_row(s, &open, index, row)),
        )
    } else {
        let rows: Arc<[PageRow]> = Arc::from(rows);
        let (key, window, version) = (key.to_owned(), s.id(), open.version());
        list.growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                44.,
                move |_: &App, index| Cow::Owned(format!("{key}-line-{index}")),
                move |s: &App, index| {
                    draw_row(&InWindow::new(s, window), &open, index, &rows[index])
                },
            )
            .virtual_rows_version(version)
            .virtual_overscan(0., 0.)
    };
    card(p, 8.).w_full().min_w(0.).child(bar).child(list)
}

fn row_controls(
    s: &InWindow,
    key: &str,
    part: usize,
    first: usize,
    rows: &[PageRow],
    target: &Target,
) -> El {
    let p = &s.palette;
    let list = card(p, 8.).key(if first == 0 {
        key.to_owned()
    } else {
        format!("{key}-rows-{first}")
    });
    if rows.len() < VIRTUAL_AT {
        return list.children(
            rows.iter()
                .enumerate()
                .map(|(index, entry)| open_row(s, (key, part), first + index, entry, target)),
        );
    }
    let mut hash = DefaultHasher::new();
    let scope = FileScope::active(s, s.id());
    // Rows kept from before the block's content changed would hold presses
    // for the old content, so new content builds them again.
    target.content.hash(&mut hash);
    for entry in rows {
        (
            &entry.row.label,
            &entry.row.detail,
            entry
                .row
                .state
                .as_ref()
                .map(|(tone, text)| (*tone as u8, text)),
            entry.open.as_ref().map(Destination::id),
            match &entry.open {
                Some(Destination::File(path)) => scope.as_ref().and_then(|scope| scope.path(path)),
                _ => None,
            },
        )
            .hash(&mut hash);
    }
    let rows: Arc<[PageRow]> = Arc::from(rows);
    let (window, key, target) = (s.id(), key.to_owned(), target.clone());
    let row_key = key.clone();
    list.growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            44.,
            move |_: &App, index| Cow::Owned(format!("{row_key}-row-{}", first + index)),
            move |s: &App, index| {
                // The list builds these rows later, as they come into sight;
                // the window is captured so each reads this window's own
                // state and binds a press to this window's call.
                let s = &InWindow::new(s, window);
                open_row(s, (&key, part), first + index, &rows[index], &target)
            },
        )
        .virtual_rows_version(hash.finish())
        .virtual_overscan(0., 0.)
}

fn open_row(
    s: &App,
    (key, part): (&str, usize),
    index: usize,
    entry: &PageRow,
    target: &Target,
) -> El {
    let p = &s.palette;
    if let Some(Destination::File(path)) = &entry.open
        && entry.line.is_none()
        && let Some(scope) = FileScope::active(s, target.window)
    {
        let window = InWindow::new(s, target.window);
        let key = format!("{key}-row-{index}");
        if let Some(open) = scope.group(&window, &key, path, std::iter::empty()) {
            let (folder, name) = alfonso_core::paths::split(path);
            let count = entry
                .row
                .detail
                .as_deref()
                .or_else(|| entry.row.state.as_ref().map(|(_, words)| words.as_str()));
            return col().key(key).w_full().min_w(0.).child(file_bar(
                p,
                name,
                Some(folder.unwrap_or_default()),
                count,
                Some(&open),
            ));
        }
    }
    let drawn = list_row(p, index, &entry.row);
    let Some(to) = entry.open.as_ref().filter(|to| opens(s, to).is_some()) else {
        return drawn;
    };
    let at = ControlAt::Row { part, row: index };
    let open = (target.clone(), to.clone());
    target.bind(
        pressable(
            drawn
                .key(format!("{key}-row-{index}"))
                .role("link")
                .label(format!("{}, Open", entry.row.label))
                .focusable(true)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .hover(p.sheet_2),
            move |s, tx| open.0.open(s, tx, at, &open.1),
        ),
        at,
    )
}
