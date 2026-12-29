//! Controls standing for the question and file rows above the conversation.

use alfonso_core::model::{Ask, Attached};
use alfonso_core::panes::ask_dialog::{
    self as rules,
    file_news::{FileNews, LooseAnswer},
    strip::Chips,
};
use rune::{Cursor, El, ScrollSpec, col, row};

use super::{Opened, newest, parts};
use crate::dialog::{Dialog, SURFACE};
use crate::state::InWindow;
use crate::ui::{REGULAR, label, pressable};

pub(super) const HEIGHT: f32 = LINE + GAP;
pub(super) const ATTACHMENTS: &str = "ask-attachments";
const CHIP_SCROLL: &str = "ask-pinned-files-scroll";
const INSET: f32 = 12.;
const GAP: f32 = 8.;
const LINE: f32 = 24.;
const EDGE: f32 = (GAP - 1.) / 2.;
const QUESTION_SIZE: f32 = 12.;

pub(super) fn has_files(ask: &Ask) -> bool {
    ask.attachments
        .iter()
        .any(|a| matches!(a.what, Attached::File { .. }))
}

struct File {
    at: usize,
    shown: rules::AttachmentRow,
    /// Notes on the file have an answer that this computer hasn't shown.
    answered: bool,
    width: f32,
}

enum Chip<'a> {
    File(File),
    Loose(&'a LooseAnswer<'a>, f32),
}

fn files<'a>(
    s: &InWindow,
    ask: &Ask,
    loose: Option<&'a LooseAnswer<'a>>,
    width: f32,
) -> Vec<Chip<'a>> {
    let mut files: Vec<_> = ask
        .attachments
        .iter()
        .enumerate()
        .filter_map(|(at, attachment)| {
            let last = crate::panes::document::last(s, &ask.id, attachment.index);
            let shown = rules::attachment_row(attachment, last, s.zone());
            let news = FileNews::of_file(ask, attachment, last, &s.data.seen_reviews);
            let answered = news.answered;
            shown.link.is_none().then(|| {
                Chip::File(File {
                    at,
                    width: parts::attachment_chip_width(&shown, answered, &s.palette).min(width),
                    shown,
                    answered,
                })
            })
        })
        .collect();
    if let Some(loose) = loose {
        files.push(Chip::Loose(
            loose,
            parts::loose_chip_width(loose).min(width),
        ));
    }
    files
}

fn layout(files: &[Chip<'_>], width: f32, folded_lines: Option<usize>) -> Chips {
    let widths: Vec<_> = files
        .iter()
        .map(|file| match file {
            Chip::File(file) => file.width,
            Chip::Loose(_, width) => *width,
        })
        .collect();
    rules::strip::chips(&widths, width, GAP, folded_lines, |hidden| {
        parts::more_chip_width(&format!("+{hidden}"))
    })
}

fn room_for_lines(height: f32, question: bool) -> usize {
    // Reserve the button's space whether or not it is needed, so going to
    // the end cannot resize the strip. Keep a little room between them.
    let free = height - newest::RESERVED - 1. - if question { HEIGHT } else { 0. };
    ((free / HEIGHT).floor() as usize).max(1)
}

fn inside(width: f32) -> f32 {
    (width - 2. * INSET).max(0.)
}

/// The inset needed when opening on a named entry below the question and files.
pub(super) fn opening_inset(
    s: &InWindow,
    ask: &Ask,
    (question, loose): (bool, Option<&LooseAnswer<'_>>),
    width: f32,
    height: f32,
) -> f32 {
    let width = inside(width);
    let chips = layout(
        &files(s, ask, loose, width),
        width,
        Some(room_for_lines(height, question)),
    );
    HEIGHT * (chips.visible_lines() + usize::from(question)) as f32
}

pub(super) fn draw(
    s: &InWindow,
    ask: &Ask,
    opened: &Opened,
    viewport: &'static str,
    shared_scroll: bool,
    top_inset: f32,
    (loose, can_open): (Option<&LooseAnswer<'_>>, bool),
) -> Option<El> {
    let (top, width, height) =
        rune::memo::window_layout_with(viewport, |[_, top, width, height]| (top, width, height))?;
    let last_attachment = if loose.is_some() {
        Some(parts::LOOSE_ANSWER.to_owned())
    } else {
        ask.attachments
            .len()
            .checked_sub(1)
            .map(|at| format!("attachment-{at}"))
    };
    // Only crossing the top edge changes which sections the strip stands for.
    let above =
        |key| rune::memo::window_layout_with(key, move |[_, y, _, h]| y + h <= top) == Some(true);
    let question = shared_scroll && above("ask-prompt");
    let files =
        (has_files(ask) || loose.is_some()) && last_attachment.as_deref().is_some_and(above);
    if !question && !files {
        return None;
    }
    let expanded = opened.strip_expanded.get();
    let p = &s.palette;
    let mut strip = col()
        .key("ask-pinned-strip")
        .role("group")
        .label(rules::OUT_OF_SIGHT)
        // The conversation's clip begins this much above its first section, and
        // nothing of it may show over the strip.
        .pin(Some(0.), Some(-top_inset), Some(0.), None)
        // Over the conversation it is pinned on, and under anything opened
        // over the ask: a file's reader, a menu.
        .paint_order(1)
        .wheel_scrolls(viewport)
        .px(INSET)
        .py(EDGE)
        .gap(GAP)
        .fill(p.paper)
        .border_sides([0., 0., 1., 0.], p.ground_rule)
        .border_layout();
    if question {
        let back = row()
            .key("ask-back-to-question")
            .role("button")
            .label(rules::BACK_TO_QUESTION)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(LINE)
            .min_w(0.)
            .shrink()
            .center_y()
            .child(
                label(
                    rules::question_first_line(&ask.q),
                    QUESTION_SIZE,
                    REGULAR,
                    p.ink_2,
                )
                .min_w(0.)
                .shrink()
                .truncate(),
            );
        let expanded = opened.strip_expanded.clone();
        strip = strip.child(pressable(back, move |_, tx| {
            expanded.set(false);
            crate::ui::focus(tx, SURFACE);
            tx.scroll_to_y(viewport, 0.);
        }));
    }
    if !files {
        return Some(strip);
    }
    let width = inside(width);
    let files = self::files(s, ask, loose, width);
    let name = s
        .agent(&ask.agent)
        .map_or(&*ask.agent, |agent| &*agent.name);
    let room = room_for_lines(height, question);
    let chips = layout(&files, width, (!expanded).then_some(room));
    let visible_lines = chips.visible_lines().min(room);
    let visible_height = (HEIGHT * visible_lines as f32 - GAP).max(0.);
    let needs_scroll = chips.lines.len() > visible_lines;
    let line_count = chips.lines.len();
    let mut rows = col().w_full().gap(GAP);
    for (line, range) in chips.lines.into_iter().enumerate() {
        let mut row = row()
            .key(format!("ask-pinned-line-{line}"))
            .h(LINE)
            .min_h(LINE)
            .w_full()
            .gap(GAP)
            .center_y()
            .children(files[range].iter().map(|file| {
                let (chip, key) = match file {
                    Chip::File(file) => (
                        parts::attachment_chip(
                            file.at,
                            file.shown.clone(),
                            file.answered,
                            file.width,
                            p,
                        ),
                        format!("ask-pinned-file-{}", file.at),
                    ),
                    Chip::Loose(answer, width) => (
                        parts::loose_chip(answer, answer.words(name), can_open, *width, p),
                        parts::LOOSE_CHIP.to_owned(),
                    ),
                };
                if needs_scroll {
                    chip.on_focus_change_any(move |focused, tx| {
                        if focused {
                            tx.scroll_into_view_in(CHIP_SCROLL, key.clone());
                        }
                        tx.live_only();
                    })
                } else {
                    chip
                }
            }));
        if line + 1 == line_count && chips.hidden > 0 {
            let more = parts::more_chip(format!("+{}", chips.hidden), p)
                .key("ask-more-attachments")
                .role("button")
                .label(rules::ATTACHMENTS_CAPTION)
                .focusable(true)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .hover(p.sheet_2);
            row = row.child(pressable(more, |s, tx| {
                if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
                    opened.strip_expanded.set(true);
                    crate::ui::focus(tx, SURFACE);
                }
            }));
        }
        rows = rows.child(row);
    }
    if needs_scroll {
        rows = rows
            .key(CHIP_SCROLL)
            .h(visible_height)
            .scroll(ScrollSpec::default());
    }
    // The strip overlays the scroll viewport. Its extra rows cover more of
    // the top, but don't move the reader's offset, the rows or the composer.
    Some(strip.child(rows))
}
