//! Draws the dialog that approves many held tools: the plugin or server it
//! is for, the tools in their groups in a list that scrolls on its own, and
//! what the approval means over Cancel and Approve. Only the lines near
//! sight are built.
//!
//! The server's titles, descriptions and names are drawn as written, never
//! as Markdown. A line's key is made from what the line shows, so a press
//! that went down on a row and comes up after the row changed finds nothing,
//! and no server text goes in a key.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use alfonso_core::panes::connections::tools::approve_all::{
    self as rules, Line, Place, Review, Row,
};
use alfonso_core::panes::connections::tools::find::description_from;
use alfonso_core::panes::connections::tools::label_words;
use alfonso_core::panes::rail::Mark;
use alfonso_core::wire::connections::tools::Label;
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::ScrollBar as _;

use super::{APPROVE, CANCEL, LIST, Opened};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Weight, foot_action, line_width,
};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    BODY, CODE_SMALL, CONTROL_SMALL, LABEL, META, PACKAGE_DIALOG, RADIUS_CARD, RADIUS_CHIP,
    RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16, S24, TEXT, TITLE, TOOL_LOCK, TOOL_MARK,
    TOOL_TITLE,
};
use crate::ui::{hand_if, icon};

/// How tall a line is taken to be before the list measures it.
const LINE_ESTIMATE: f32 = 52.;
/// The box a line ticks, and the tick or dash in it.
const BOX: f32 = S16;
const BOX_GLYPH: f32 = S12;
/// The line round an empty box.
const BOX_RULE: f32 = 1.5;
/// The arrow that opens a description, and the square it is pressed in.
const ARROW: f32 = S16;
const ARROW_ROOM: f32 = S24;
/// The ring round the line the keyboard reached, drawn inside the line's
/// edge so the line keeps its size.
const RING: f32 = S2;
/// How far a tool's box stands in from its group's.
const INDENT: f32 = BOX + S10;

/// A key part for `line`, made from what the line shows: a tool's name and
/// everything of it the dialog draws, or a group and the lines under it.
pub(super) fn line_id(review: &Review, line: Line) -> String {
    let mut hash = DefaultHasher::new();
    match line {
        Line::Group(label) => {
            label_words(label).hash(&mut hash);
            for row in review.rows().iter().filter(|row| row.tool.label == label) {
                shown(row, &mut hash);
            }
        }
        Line::Tool(at) => shown(&review.rows()[at], &mut hash),
    }
    format!("{:016x}", hash.finish())
}

fn shown(row: &Row, hash: &mut DefaultHasher) {
    let tool = &row.tool;
    (&tool.name, &tool.revision, &tool.title, &tool.description).hash(hash);
    label_words(tool.label).hash(hash);
}

/// The place the list keeps for a line, by which it scrolls one it has not
/// built yet into sight.
pub(super) fn slot_key(id: &str) -> String {
    format!("approve-tools-slot-{id}")
}

/// The part of a line a press ticks.
pub(super) fn line_key(id: &str) -> String {
    format!("approve-tools-line-{id}")
}

/// The arrow of a tool's line.
pub(super) fn arrow_key(id: &str) -> String {
    format!("approve-tools-arrow-{id}")
}

/// The button at the end of the heading of the group `label`.
pub(super) fn all_key(label: Label) -> &'static str {
    match label {
        Label::Read => "approve-tools-all-read",
        Label::Write => "approve-tools-all-write",
        Label::Destructive => "approve-tools-all-destructive",
        Label::Unclassified | Label::Unknown => "approve-tools-all-unclassified",
    }
}

/// A line as drawn, taken from the review when the dialog is drawn.
struct Drawn {
    id: String,
    place: Place,
    kind: Kind,
}

enum Kind {
    Group {
        label: Label,
        mark: Mark,
        /// How many of its tools are ticked: "52 of 52".
        counted: String,
        spoken: String,
        /// The words of the button at its end, drawn and spoken.
        all: (&'static str, String),
        /// Its place among the groups, and how many there are.
        within: (usize, usize),
    },
    Tool {
        row: Row,
        spoken: String,
        open: bool,
        /// Another listed tool has the same title, so the server's name
        /// tells them apart.
        twin: bool,
        /// Its place in its group, and how many the group holds.
        within: (usize, usize),
    },
}

/// What every line is drawn with.
struct Look {
    opening: u64,
    /// The line the keyboard reached, while the list holds the keyboard.
    reached: Option<usize>,
    /// Whether the keyboard, not the pointer, moved last, so the line
    /// reached shows its ring.
    ring: bool,
    /// The approval is out: nothing can be ticked.
    waiting: bool,
    owner: String,
}

/// Draws the dialog.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let review = &opened.review;
    let ready = !opened.over && review.ready(&s.data.connection_tools.shared);
    let mut head = Head::new(s, rules::TITLE).wrap_title();
    head.subtitle_content = Some(
        row()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(
                text(opened.owner.clone())
                    .font(TEXT)
                    .color(p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(
                text(rules::HERE)
                    .font(TEXT)
                    .color(p.ink_3)
                    .nowrap()
                    .shrink_by(0.),
            ),
    );
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    foot.leading = Some(count(s, review));
    foot.actions = vec![cancel(s, review.waiting()), approve(s, opened, ready)];
    Frame {
        width: PACKAGE_DIALOG,
        label: rules::TITLE.into(),
        ground: Ground::Flat(p.sheet),
        // The keyboard starts in the list.
        focus_surface: false,
        // The head, what approving means and the foot stay; only the tools
        // scroll.
        scroll: false,
        head,
        body: col()
            .w_full()
            .min_w(0.)
            .shrink()
            .min_h(0.)
            .child(list(s, opened))
            .child(under(s, review)),
        foot,
    }
}

/// How many tools are ticked, at the foot's start. It gives way to the
/// buttons in a narrow dialog.
fn count(s: &InWindow, review: &Review) -> FootAction {
    let said = rules::selected(review.ticked(), review.rows().len());
    let width = line_width(&said, TEXT.size, TEXT.line_height, TEXT.weight);
    FootAction::fixed(
        text(said.clone())
            .key("approve-tools-count")
            .role("status")
            .label(said)
            .font(TEXT)
            .color(s.palette.ink_2)
            .min_w(0.)
            .shrink()
            .wrap(),
        width,
    )
}

/// Cancel, which closes the dialog and sends nothing. While the approval is
/// out there is nothing it could cancel; Escape and Close still close the
/// dialog.
fn cancel(s: &InWindow, waiting: bool) -> FootAction {
    foot_action(s, CANCEL, rules::CANCEL, Weight::Plain).bind(|button| {
        let button = button
            .focusable(!waiting)
            .disabled(waiting)
            .cursor(hand_if(!waiting))
            .tab_index(BODY_TAB);
        if waiting {
            button.opacity(UNPRESSABLE)
        } else {
            button
                .press_on_return()
                .on_press(crate::dialog::close_pressed)
        }
    })
}

/// How a plain button that can't be pressed is drawn.
const UNPRESSABLE: f32 = 0.55;

/// Approve, which sends the ticked tools. Its parent is keyed by what it
/// was drawn over, so a press held down while a row or a tick changed comes
/// up on nothing.
fn approve(s: &InWindow, opened: &Opened, ready: bool) -> FootAction {
    let (opening, revision) = (opened.opening, opened.review.revision());
    foot_action(
        s,
        APPROVE,
        &rules::approve_words(opened.review.ticked()),
        if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        },
    )
    .bind(|button| {
        let button = button
            .focusable(ready)
            .disabled(!ready)
            .cursor(hand_if(ready))
            .tab_index(BODY_TAB);
        if ready {
            button
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    super::press(s, opening, revision, tx);
                })
        } else {
            button
        }
    })
    .for_review(opening, revision, None, None, ready)
}

/// What stands between the list and the foot: how many tools can't be
/// approved here, why the last approval didn't go through, and what
/// approving means, or that this computer is asking now.
fn under(s: &InWindow, review: &Review) -> El {
    let p = &s.palette;
    let line = |words: String, ink: Color| text(words).font(TEXT).color(ink).min_w(0.).wrap();
    let last = if review.waiting() {
        row()
            .key("approve-tools-waiting")
            .role("status")
            .label(rules::WAITING)
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S6)
            .child(icon(&icons::LOCK, TOOL_LOCK, p.ink_2).a11y_hidden())
            .child(line(rules::WAITING.into(), p.ink).shrink().a11y_hidden())
    } else {
        row()
            .key("approve-tools-sentence")
            .w_full()
            .min_w(0.)
            .child(line(rules::SENTENCE.into(), p.ink_2).shrink())
    };
    col()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(S16)
        .py(S12)
        .gap(S8)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .children(
            rules::cannot(review.cannot())
                .map(|words| line(words, p.ink_3).key("approve-tools-cannot")),
        )
        .children(review.said().map(|words| said(s, words)))
        .child(last)
}

/// Why the last approval didn't go through, or may not have.
fn said(s: &InWindow, words: &'static str) -> El {
    let p = &s.palette;
    row()
        .key("approve-tools-said")
        .role("status")
        .label(words)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .px(S10)
        .py(S8)
        .radius(RADIUS_CARD)
        .fill(p.warn.alpha(0.08))
        .child(icon(&icons::SHIELD_ALERT, TOOL_MARK, p.warn).a11y_hidden())
        .child(
            text(words)
                .font(TEXT)
                .color(p.ink)
                .grow(1.)
                .min_w(0.)
                .wrap()
                .a11y_hidden(),
        )
}

/// The review's lines as drawn now.
fn lines(review: &Review) -> Vec<Drawn> {
    let mut titles = std::collections::HashMap::<&str, usize>::new();
    for row in review.rows() {
        *titles.entry(row.tool.title.as_str()).or_default() += 1;
    }
    let groups = review.groups();
    let mut group = (0, 0);
    review
        .lines()
        .into_iter()
        .map(|line| Drawn {
            id: line_id(review, line),
            place: review.place(line),
            kind: match line {
                Line::Group(label) => {
                    group = (0, review.count(label));
                    let at = groups.iter().position(|other| *other == label);
                    Kind::Group {
                        label,
                        mark: review.mark(label),
                        counted: rules::of(review.ticked_in(label), group.1),
                        spoken: review.group_spoken(label),
                        all: (review.all_words(label), review.all_spoken(label)),
                        within: (at.map_or(1, |at| at + 1), groups.len()),
                    }
                }
                Line::Tool(at) => {
                    let row = &review.rows()[at];
                    group.0 += 1;
                    Kind::Tool {
                        spoken: review.spoken(row),
                        open: review.is_open(&row.tool.name),
                        twin: titles[row.tool.title.as_str()] > 1,
                        within: group,
                        row: row.clone(),
                    }
                }
            },
        })
        .collect()
}

/// The groups and their tools, one stop for the keyboard: the arrows walk
/// its lines, and a screen reader hears the line they reach.
fn list(s: &InWindow, opened: &Opened) -> El {
    let review = &opened.review;
    let drawn = Rc::new(lines(review));
    let look = Rc::new(Look {
        opening: opened.opening,
        reached: opened
            .list_keys
            .then(|| review.at(&review.lines()))
            .flatten(),
        ring: !*s.window().pointer_led,
        waiting: review.waiting(),
        owner: opened.owner.clone(),
    });
    let mut version = DefaultHasher::new();
    (opened.opening, review.revision(), look.reached, look.ring).hash(&mut version);
    look.waiting.hash(&mut version);
    for line in drawn.iter() {
        if let Kind::Tool { open: true, .. } = line.kind {
            line.id.hash(&mut version);
        }
    }
    let reached = look.reached.map(|at| line_key(&drawn[at].id));
    let headings: Vec<usize> = drawn
        .iter()
        .enumerate()
        .filter(|(_, line)| matches!(line.kind, Kind::Group { .. }))
        .map(|(at, _)| at)
        .collect();
    let (count, keys, rows) = (drawn.len(), drawn.clone(), drawn);
    let list = col()
        .key(LIST)
        .role("tree")
        .label(rules::LIST)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .on_key(super::list_key)
        .on_focus_change(super::list_focus)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(S8)
                .pb(S8)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    LINE_ESTIMATE,
                    move |_: &App, at| Cow::Owned(slot_key(&keys[at].id)),
                    move |s: &App, at| line(s, &rows[at], at + 1 == count, &look, at),
                )
                .virtual_rows_version(version.finish())
                // The heading of the tools in sight stays over them until
                // the next group's pushes it away.
                .virtual_sticky_headers(headings)
                .reveal_selected(true)
                .virtual_selected_row(opened.first_sight.as_deref()),
        )
        .scroll_bar(&s.kit);
    match reached {
        Some(key) => list.active_descendant(key),
        None => list,
    }
}

/// One line of the list, the `at`th: a group's heading or a tool.
fn line(s: &App, drawn: &Drawn, last: bool, look: &Look, at: usize) -> El {
    let reached = look.reached == Some(at);
    match &drawn.kind {
        Kind::Group { .. } => heading(s, drawn, look, reached),
        Kind::Tool { .. } => tool(s, drawn, look, reached, last),
    }
}

/// A group's heading: its box, its label, how many of its tools are ticked,
/// and the button that ticks or unticks them all. It stays at the top of the
/// list while its tools scroll under it, on the list's own ground so none
/// shows through.
fn heading(s: &App, drawn: &Drawn, look: &Look, reached: bool) -> El {
    let Kind::Group {
        label,
        mark,
        counted,
        spoken,
        all,
        within,
    } = &drawn.kind
    else {
        return el();
    };
    let p = &s.palette;
    let tick = ticks(s, drawn, look, *mark, spoken.clone())
        .level(1)
        .position_in_set(within.0, within.1)
        .py(S6)
        .child(
            text(label_words(*label))
                .font(TITLE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            text(counted.clone())
                .font(META)
                .color(p.ink_3)
                .nowrap()
                .a11y_hidden(),
        );
    col()
        .w_full()
        .min_w(0.)
        .py(S4)
        .fill(p.sheet)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .sticky_top(0.)
        .child(
            framed(s, look, reached)
                .center_y()
                .pr(S4)
                .child(tick)
                .child(select_all(s, drawn, look, *label, all)),
        )
}

/// The button at the end of a group's heading. Its parent is keyed by what
/// the group shows, so a press held on it while one of its tools changed
/// comes up on nothing; its own key stays, so it keeps the keyboard.
fn select_all(
    s: &App,
    drawn: &Drawn,
    look: &Look,
    label: Label,
    (words, spoken): &(&'static str, String),
) -> El {
    let p = &s.palette;
    let enabled = !look.waiting;
    let button = row()
        .key(all_key(label))
        .role("button")
        .label(spoken.clone())
        .focusable(enabled)
        // Tab reaches it by the list's own order (`super::tab`).
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .disabled(!enabled)
        .cursor(hand_if(enabled))
        .h(CONTROL_SMALL)
        .px(S8)
        .center()
        .shrink_by(0.)
        .radius(RADIUS_CONTROL)
        .child(
            text(*words)
                .font(LABEL)
                .color(p.link_ink)
                .nowrap()
                .a11y_hidden(),
        );
    let button = if enabled {
        let (opening, place) = (look.opening, drawn.place.clone());
        button
            .hover_fill(p.sheet_3)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| super::tick_all(s, opening, &place, tx))
    } else {
        button.opacity(UNPRESSABLE)
    };
    row()
        .key(format!("approve-tools-all-of-{}", drawn.id))
        .shrink_by(0.)
        .child(button)
}

/// The box round a line, filled under the pointer and ringed while the
/// keyboard is on it. The ring's room is always kept, so nothing moves when
/// it shows.
fn framed(s: &App, look: &Look, reached: bool) -> El {
    let p = &s.palette;
    let frame = row()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CONTROL)
        .fill(if reached && look.ring {
            p.sheet_2
        } else {
            Color::TRANSPARENT
        })
        .border(
            RING,
            if reached && look.ring {
                p.control_ring
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout();
    if look.waiting {
        frame
    } else {
        frame.hover_fill(p.sheet_2)
    }
}

/// The part of a line a press ticks, with its box: nothing while the
/// approval is out.
fn ticks(s: &App, drawn: &Drawn, look: &Look, mark: Mark, spoken: String) -> El {
    let (opening, place) = (look.opening, drawn.place.clone());
    let tick = row()
        .key(line_key(&drawn.id))
        .role("treeitem")
        .label(spoken)
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .disabled(look.waiting)
        .cursor(hand_if(!look.waiting))
        .grow(1.)
        .min_w(0.)
        .shrink()
        .px(S6)
        .gap(S10)
        .center_y()
        .child(tick_box(s, mark, look.waiting));
    let tick = match mark {
        Mark::On => tick.checked(true),
        Mark::Part => tick.checked_mixed(),
        Mark::Off => tick.checked(false),
    };
    if look.waiting {
        tick
    } else {
        tick.on_press(move |s: &mut App, tx: &mut Tx| super::tick(s, opening, &place, tx))
    }
}

/// The box a line ticks: empty, ticked, or with a dash while only some of a
/// group's tools are ticked.
fn tick_box(s: &App, mark: Mark, waiting: bool) -> El {
    let p = &s.palette;
    let square = row()
        .size(BOX, BOX)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_CHIP)
        .a11y_hidden();
    let square = match mark {
        Mark::Off => square.border(BOX_RULE, p.control_rule).border_layout(),
        Mark::On => square
            .fill(p.picked_mark)
            .child(icon(&icons::CHECK, BOX_GLYPH, p.sheet)),
        Mark::Part => square
            .fill(p.picked_mark)
            .child(icon(&icons::MINUS, BOX_GLYPH, p.sheet)),
    };
    if waiting {
        square.opacity(UNPRESSABLE)
    } else {
        square
    }
}

/// A tool's line: its box, the server's title over the first line of its
/// description, why it is held, and the arrow that opens the whole
/// description and the server's name for the tool under it.
/// `last` is the list's last line: any other group's last tool keeps room
/// below it, before the next heading.
fn tool(s: &App, drawn: &Drawn, look: &Look, reached: bool, last: bool) -> El {
    let Kind::Tool {
        row: shown,
        spoken,
        open,
        twin,
        within,
    } = &drawn.kind
    else {
        return el();
    };
    let p = &s.palette;
    let tool = &shown.tool;
    let mark = if shown.ticked { Mark::On } else { Mark::Off };
    let words = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S2)
        .a11y_hidden()
        .child(
            text(tool.title.clone())
                .font(TOOL_TITLE)
                .color(p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        // An open tool shows its name among its details.
        .children((*twin && !open).then(|| code(s, tool.name.clone())))
        .children(shown.first_line().filter(|_| !open).map(|line| {
            text(line.to_owned())
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    let tick = ticks(s, drawn, look, mark, spoken.clone())
        .level(2)
        .position_in_set(within.0, within.1)
        .expanded(*open)
        .py(S6)
        .child(words)
        .child(why(s, shown));
    let (opening, name) = (look.opening, tool.name.clone());
    let arrow = row()
        .key(arrow_key(&drawn.id))
        .role("button")
        .label(format!("{} {}", rules::DETAILS_OF, tool.title))
        .expanded(*open)
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .size(ARROW_ROOM, ARROW_ROOM)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_CHIP)
        .hover_fill(p.sheet_3)
        .child(
            icon(
                if *open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                ARROW,
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| super::show(s, opening, &name, tx));
    col()
        .w_full()
        .min_w(0.)
        .pl(INDENT)
        // The first tool's fill keeps clear of the line under the heading.
        .pt(if within.0 == 1 { S4 } else { 0. })
        .pb(if within.0 == within.1 && !last {
            S8
        } else {
            0.
        })
        .child(
            framed(s, look, reached)
                .center_y()
                .pr(S4)
                .child(tick)
                .child(arrow),
        )
        .children(open.then(|| details(s, shown, &look.owner)))
}

/// Why the tool is held, at the end of its line: in the warning tone once
/// it changed while the dialog was open.
fn why(s: &App, shown: &Row) -> El {
    let p = &s.palette;
    text(shown.why())
        .font(LABEL)
        .color(if shown.changed {
            p.page_warning
        } else {
            p.ink_3
        })
        .nowrap()
        .shrink_by(0.)
        .a11y_hidden()
}

/// What an open tool shows under its line: the server's name for it and its
/// whole description, under whose words they are.
fn details(s: &App, shown: &Row, owner: &str) -> El {
    let p = &s.palette;
    let tool = &shown.tool;
    let from = description_from(owner);
    col()
        .w_full()
        .min_w(0.)
        .pl(S8 + BOX + S10)
        .pr(S12)
        .pt(S2)
        .pb(S12)
        .gap(S8)
        .child(code(s, tool.name.clone()))
        .children(tool.description.as_ref().map(|description| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(
                    text(from)
                        .font(LABEL)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .px(S12)
                        .py(S10)
                        .radius(RADIUS_CONTROL)
                        .fill(p.sheet_2)
                        .child(
                            text(description.clone())
                                .font(BODY)
                                .color(p.ink)
                                .w_full()
                                .min_w(0.)
                                .wrap_anywhere(),
                        ),
                )
        }))
}

/// The server's name for a tool.
fn code(s: &App, name: String) -> El {
    text(name)
        .font(CODE_SMALL)
        .color(s.palette.ink_3)
        .min_w(0.)
        .wrap_anywhere()
}
