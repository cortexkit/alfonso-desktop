//! A tool's compact row in the tool area: a line with its title and label
//! beside a switch, Review… or its state; under the line, always, why its
//! last change didn't go through and the row's notes; and, once the row is
//! opened, the server's name for the tool and its tags, its whole
//! description in a box that scrolls on its own, and who gave its label,
//! with Change label… and, where the line has no switch for it, Turn off.
//! Only the rows near sight are built, and only an open row builds its
//! description.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use alfonso_core::panes::connections::tools::find::{Query, description_from};
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::panes::connections::tools::{self as rules, Face, face};
use alfonso_core::wire::connections::tools::Tool;
use rune::{
    Color, Cursor, El, GrowthSpec, ScrollSpec, TextHighlight, TextStyle, Tx, col, el, row, text,
};

use super::super::super::GUTTER;
use super::super::super::flows::code;
use super::{actions, row_key, slot_key, tool_id, words};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    LABEL, RADIUS_CONTROL, S2, S4, S8, S10, S12, S24, TEXT, TOOL_GAP, TOOL_TAG, TOOL_TAG_PAD,
    TOOL_TAG_RADIUS,
};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

/// How tall a row is taken to be before the list measures it: one line.
const ROW_ESTIMATE: f32 = 44.;
/// The least height of a row's line, which holds a switch or a button.
const LINE_LEAST: f32 = 43.;
/// The column the label chips line up in, beside the titles.
const LABEL_COLUMN: f32 = 111.;
/// The least room the switch, Review… or the state's words take at the
/// line's end: as wide as Review…, so the label chips line up in a column
/// whichever control a row ends in.
const STATE_COLUMN: f32 = 72.;
/// The chevron before a title.
const CHEVRON: f32 = 15.;
/// How far an open row's details, and the label chip of a narrow row,
/// stand in from the row's start: past the chevron, under the title.
const INDENT: f32 = CHEVRON + S8;
/// The side's width, inside its gutters, under which a row puts its label
/// under its title instead of in a column beside it.
const NARROW_BELOW: f32 = 430.;
/// The most a description's box shows before it scrolls, at full width and
/// in a narrow side.
const DESCRIPTION_MOST: f32 = 162.;
const DESCRIPTION_MOST_NARROW: f32 = 108.;
/// The line height of a description and of a label chip.
const DESCRIPTION_LINE: f32 = 18.;
const CHIP_LINE: f32 = 16.;

/// A row's title, and an open row's.
const ROW_TITLE: TextStyle = TextStyle {
    weight: MEDIUM,
    line_height: DESCRIPTION_LINE,
    ..crate::ui::scale::BODY
};
const OPEN_TITLE: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..ROW_TITLE
};
const CHIP: TextStyle = TextStyle {
    line_height: CHIP_LINE,
    ..TOOL_TAG
};
const DESCRIPTION: TextStyle = TextStyle {
    line_height: DESCRIPTION_LINE,
    ..TEXT
};

/// A row as drawn, taken from the list when the area is drawn.
struct Drawn {
    tool: Tool,
    face: Face,
    /// The part of the row's keys that names its tool.
    id: String,
    /// Another row has the same title, so the name tells them apart.
    twin: bool,
    /// Where the search stands in the title.
    mark: Option<Range<usize>>,
}

/// Whether the side of pane `pane` is narrow, as last laid out.
pub(super) fn narrow(pane: u64) -> bool {
    crate::panes::room(pane).is_some_and(|[width, _]| width - 2. * GUTTER < NARROW_BELOW)
}

/// The rows of `target`'s list at `shown`, in the list's order, built only
/// near sight within the side's own scrolling, with descriptions said to
/// come from `owner`.
pub(super) fn list(
    s: &InWindow,
    pane: u64,
    target: &Target,
    owner: &str,
    tools: &[Tool],
    query: &Query,
    shown: Vec<usize>,
) -> El {
    let mut titles: HashMap<&str, usize> = HashMap::new();
    let mut names: HashMap<&str, usize> = HashMap::new();
    let copies: Vec<usize> = tools
        .iter()
        .map(|tool| {
            *titles.entry(tool.title.as_str()).or_default() += 1;
            let seen = names.entry(tool.name.as_str()).or_default();
            *seen += 1;
            *seen - 1
        })
        .collect();
    let drawn: Rc<Vec<Drawn>> = Rc::new(
        shown
            .into_iter()
            .map(|at| {
                let tool = &tools[at];
                Drawn {
                    tool: tool.clone(),
                    face: face(tool),
                    id: tool_id(target, &tool.name, copies[at]),
                    twin: titles[tool.title.as_str()] > 1,
                    mark: query.mark(&tool.title),
                }
            })
            .collect(),
    );
    let narrow = narrow(pane);
    let count = drawn.len();
    let keys = drawn.clone();
    let (window, target, owner) = (s.id(), target.clone(), owner.to_owned());
    col().w_full().min_w(0.).child(rule(&s.palette)).child(
        col()
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                ROW_ESTIMATE,
                move |_: &App, i| slot_key(pane, &keys[i].id).into(),
                move |s: &App, i| {
                    let row_ = &drawn[i];
                    let at = actions::At {
                        window,
                        pane,
                        id: &row_.id,
                        target: &target,
                    };
                    // A virtual list puts its own key on each row it
                    // builds; the row keeps its key one level down.
                    col().w_full().child(tool_row(s, &at, row_, &owner, narrow))
                },
            )
            .virtual_rows_version((
                Shown::version(&s.data.connection_tools),
                Shown::version(&s.window().panes.catalog),
                narrow,
            )),
    )
}

/// A line across the list, between rows and over the first.
pub(super) fn rule(p: &Palette) -> El {
    el().w_full().h(1.).fill(p.rule)
}

/// One tool's row: one group for assistive technology, which hears its full
/// title and name and every fact the row shows, and holds the row's
/// controls.
fn tool_row(s: &App, at: &actions::At, row_: &Drawn, owner: &str, narrow: bool) -> El {
    let (tool, face) = (&row_.tool, &row_.face);
    let open = s
        .windows
        .get(at.window)
        .panes
        .catalog
        .tools
        .open
        .contains(&tool.name);
    let p = &s.palette;
    let notes: Vec<El> = actions::notice(s, at, tool)
        .into_iter()
        .chain(
            face.notes
                .iter()
                .map(|note| words(*note, TEXT, p.ink_3).w_full().min_w(0.).wrap()),
        )
        .collect();
    // Each part that comes and goes carries a key, so opening the row or a
    // draft never hands one part's place to another.
    let part = |name: &str| actions::control_key(at.pane, at.id, name);
    col()
        .key(row_key(at.pane, at.id))
        .role("group")
        .label(spoken(tool, face, open))
        .w_full()
        .min_w(0.)
        .child(line(s, at, row_, open, narrow))
        .children((!notes.is_empty()).then(|| {
            col()
                .key(part("notes"))
                .w_full()
                .min_w(0.)
                .pl(INDENT)
                .pb(S8)
                .gap(S4)
                .children(notes)
        }))
        .children(open.then(|| details(s, at, row_, owner, narrow).key(part("details"))))
        .children(actions::draft(s, at, tool, face.offer).map(|draft| {
            col()
                .key(part("draft"))
                .w_full()
                .min_w(0.)
                .pl(INDENT)
                .pr(S4)
                .pb(S12)
                .child(draft)
        }))
        .child(rule(p).key(part("rule")))
}

/// The row's line: the title, which opens and closes the row, the label,
/// and at the end the switch, Review… or the state's words. A narrow side
/// puts the label under the title.
fn line(s: &App, at: &actions::At, row_: &Drawn, open: bool, narrow: bool) -> El {
    let p = &s.palette;
    let label = chip(row_.face.label, label_tone(row_.face.label, p))
        .key(actions::control_key(at.pane, at.id, "label"));
    let state = row()
        .min_w(STATE_COLUMN)
        .justify_end()
        .center_y()
        .child(actions::state(s, at, &row_.tool, &row_.face));
    let line = row()
        .key(actions::control_key(at.pane, at.id, "line"))
        .w_full()
        .min_w(0.)
        .min_h(LINE_LEAST)
        .pr(S4)
        .radius(RADIUS_CONTROL);
    let line = if open { line.fill(p.sheet_2) } else { line };
    if narrow {
        line.py(S8)
            .gap(S8)
            .center_y()
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .child(disclosure(s, at, row_, open))
                    .child(row().pl(INDENT).child(label)),
            )
            .child(state)
    } else {
        line.gap(S10)
            .center_y()
            .child(disclosure(s, at, row_, open).grow(1.).min_w(0.).shrink())
            .child(row().w(LABEL_COLUMN).child(label))
            .child(state)
    }
}

/// The title, after a chevron: a press, Return or Space opens or closes the
/// row. Where another row has the same title, the server's name for the
/// tool follows it. The search is marked in the title.
fn disclosure(s: &App, at: &actions::At, row_: &Drawn, open: bool) -> El {
    let p = &s.palette;
    let tool = &row_.tool;
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let marks = row_
        .mark
        .clone()
        .map(|range| TextHighlight::new(range, p.found_text));
    let title = text(tool.title.clone())
        .font(if open { OPEN_TITLE } else { ROW_TITLE })
        .color(p.ink)
        .text_highlights(marks)
        .min_w(0.)
        .wrap_anywhere()
        .a11y_hidden();
    let name = tool.name.clone();
    crate::ui::pressable(
        row()
            .key(actions::control_key(at.pane, at.id, "open"))
            .role("button")
            .label(tool.title.clone())
            .expanded(open)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(icon(chevron, CHEVRON, p.ink_3).a11y_hidden())
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .child(title)
                    .children(row_.twin.then(|| code(tool.name.clone(), p).a11y_hidden())),
            ),
        move |s: &mut App, tx: &mut Tx| super::toggle(s, &name, tx),
    )
}

/// What an open row shows under its line: the server's name for the tool
/// and its tags, its whole description, as written, under whose words it
/// is, and who gave its label beside the row's other controls.
fn details(s: &App, at: &actions::At, row_: &Drawn, owner: &str, narrow: bool) -> El {
    let p = &s.palette;
    let (tool, face) = (&row_.tool, &row_.face);
    let meta = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .center_y()
        .child(code(tool.name.clone(), p).key(actions::control_key(at.pane, at.id, "name")))
        .children(face.tags.iter().flat_map(|tag| {
            [
                words("\u{b7}", TEXT, p.faint_words()).a11y_hidden(),
                words(*tag, TEXT, p.ink_3),
            ]
        }));
    let from = description_from(owner);
    col()
        .w_full()
        .min_w(0.)
        // A narrow side gives the details its width, standing in only a
        // little from the row's start.
        .pl(if narrow { S8 } else { INDENT })
        .pr(S4)
        .pt(S8)
        .pb(GUTTER)
        .gap(S8)
        .child(meta)
        .children(face.detail_note.map(|note| {
            words(note, TEXT, p.ink_3)
                .w_full()
                .min_w(0.)
                .wrap()
                .a11y_hidden()
        }))
        .children(tool.description.as_ref().map(|description| {
            col()
                .key(actions::control_key(at.pane, at.id, "about"))
                .w_full()
                .min_w(0.)
                .pt(S4)
                .gap(S4)
                .child(words(from.clone(), LABEL, p.ink).min_w(0.).wrap_anywhere())
                .child(description_box(s, at, description, &from, narrow))
        }))
        .child(
            actions::footer(s, at, tool, face).key(actions::control_key(at.pane, at.id, "footer")),
        )
}

/// The description in a box that scrolls on its own past a few lines: by
/// the wheel over it, and by the arrows, Home and End once it holds the
/// keyboard, which it takes from Tab and never from a click. A description
/// longer than the box shows is given the box's whole height to scroll in,
/// as measured at the side's width when last laid out; a shorter one takes
/// only its own.
fn description_box(s: &App, at: &actions::At, description: &str, from: &str, narrow: bool) -> El {
    let p = &s.palette;
    let key = actions::control_key(at.pane, at.id, "description");
    let most = if narrow {
        DESCRIPTION_MOST_NARROW
    } else {
        DESCRIPTION_MOST
    };
    let indent = if narrow { S8 } else { INDENT };
    // The room the words wrap in: the side inside its gutters, less the
    // details' indent and the box's own padding, and a little more, so a
    // description near the limit counts as long.
    let long = crate::panes::room(at.pane).is_some_and(|[side, _]| {
        let room = side - 2. * GUTTER - indent - S4 - 2. * S12 - S24;
        room > 0.
            && rune::text::measure(description, &[], DESCRIPTION, Some(room)).1 + 2. * S10 > most
    });
    let viewport = col()
        .key(key.clone())
        .role("group")
        .label(from.to_owned())
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet_2)
        .scroll(ScrollSpec::default())
        .child(
            // Kept at its whole height inside the box, so the box scrolls
            // over it instead of squeezing it.
            col()
                .w_full()
                .min_w(0.)
                .shrink_by(0.)
                .px(S12)
                .py(S10)
                .child(
                    text(description.to_owned())
                        .font(DESCRIPTION)
                        .color(p.ink)
                        .w_full()
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        );
    let viewport = if long {
        viewport.h(most)
    } else {
        viewport.max_h(most)
    };
    crate::ui::scrolled_by_keys(viewport, key, DESCRIPTION_LINE).keyboard_focus_only()
}

/// What assistive technology says for a row: the tool's title and name,
/// its state, label and who gave it, its tags, its description and the
/// row's notes.
fn spoken(tool: &Tool, face: &Face, open: bool) -> String {
    let mut said = format!(
        "{} ({}). {}. {}, {}.",
        tool.title, tool.name, face.status, face.label, face.source
    );
    if !face.tags.is_empty() {
        sentence(&mut said, &face.tags.join(", "));
    }
    if let Some(description) = &tool.description {
        sentence(&mut said, description);
    }
    for note in &face.notes {
        sentence(&mut said, note);
    }
    if let Some(note) = face.detail_note.filter(|_| open) {
        sentence(&mut said, note);
    }
    said
}

/// Adds `more` to `said` as a sentence of its own.
fn sentence(said: &mut String, more: &str) {
    let more = more.trim();
    if more.is_empty() {
        return;
    }
    said.push(' ');
    said.push_str(more);
    if !more.ends_with(['.', '!', '?']) {
        said.push('.');
    }
}

/// The ink and fill of a state's chip.
pub(super) fn status_tone(status: &str, p: &Palette) -> (Color, Color) {
    match status {
        rules::ON => (p.ok, p.ok.alpha(0.08)),
        rules::NEEDS_APPROVAL => (p.page_warning, p.warn.alpha(0.08)),
        rules::BLOCKED => (p.danger, p.danger.alpha(0.10)),
        rules::OFF => (p.ink_3, p.ink_3.alpha(0.08)),
        _ => (p.ink_2, p.neutral_wash),
    }
}

/// The ink and fill of a label's chip.
fn label_tone(label: &str, p: &Palette) -> (Color, Color) {
    match label {
        rules::READ_ONLY => (p.info, p.info.alpha(0.08)),
        rules::DESTRUCTIVE => (p.danger, p.danger.alpha(0.08)),
        _ => (p.ink_2, p.neutral_wash),
    }
}

/// A word of this app's beside a row's facts, in a small filled box.
pub(super) fn chip(said: &str, (ink, fill): (Color, Color)) -> El {
    row()
        .px(TOOL_GAP)
        .py(TOOL_TAG_PAD)
        .center_y()
        .radius(TOOL_TAG_RADIUS)
        .fill(fill)
        .child(words(said, CHIP, ink))
}
