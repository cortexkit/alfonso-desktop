//! A task that follows the person's own order of models: the entries with
//! what keeps one from running, moved by their buttons, by Alt with the
//! arrow keys and by dragging, each with its thinking level, and the button
//! that adds a model.
//!
//! The whole order is one setting. While routing hasn't answered a change of
//! it, the list shows the order asked for and takes no other change.

use std::rc::Rc;

use alfonso_core::panes::settings::routing_page::draft::{By, HeldId};
use alfonso_core::panes::settings::routing_page::tasks::{Entry, Offered, Order};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{AskedChange, Change, Task};
use rune::{Color, Drag, El, Key, KeyEvent, Mods, Phase, Tx, col, el, row, text};

use super::super::asks::asks_then;
use super::super::{
    BASE, SMALL, STRONG, card, dot, heading, open_task, part_key, sub, tint, wrapping,
};
use super::control::{Live, asked, live, opens, own, refused, under};
use super::picker::{What, offered};
use super::{Room, try_again};
use crate::icons;
use crate::palette::Palette;
use crate::panes::settings::{fields, views, views_mut};
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    CONTROL_REGULAR, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, pill,
};

/// An entry's place in its circle, its thinking level's field, and the room
/// the grip keeps.
const NUMBER: f32 = 24.;
const LEVEL_WIDTH: f32 = 165.;
const GRIP_WIDTH: f32 = 16.;
/// The mark in a small button, and how strong one is that would lead past
/// the list's end.
const MARK: f32 = 14.;
const PAST_END: f32 = 0.35;
/// The line that shows where a dragged entry would land, and how strong the
/// entry itself is meanwhile.
const LANDS: f32 = 2.;
const LIFTED: f32 = 0.5;
/// How far a dragged entry has to go before it lands anywhere else.
const SLACK: f32 = 4.;

/// The button that adds a model, by its part of the page's keys.
pub(super) const ADD: &str = "order-add";

/// The parts of the entry at place `at`: its row, its thinking level, its
/// buttons and its grip.
pub(super) fn entry_part(at: usize) -> String {
    format!("order-{at}")
}
pub(super) fn level_part(at: usize) -> String {
    format!("order-{at}-level")
}
pub(super) fn move_part(at: usize, up: bool) -> String {
    format!("order-{at}-{}", if up { "up" } else { "down" })
}
pub(super) fn remove_part(at: usize) -> String {
    format!("order-{at}-remove")
}
pub(super) fn grip_part(at: usize) -> String {
    format!("order-{at}-grip")
}

/// A change of the order of `task`, only to ask about the setting itself:
/// whether it takes a press, and what is asked for on it. It is never sent.
pub(super) fn any_order(task: &str) -> Change {
    Change::TaskOrder {
        task: task.to_owned(),
        order: Vec::new(),
    }
}

/// The entry the pointer drags in one window.
pub(super) struct Dragged {
    /// The press it holds, so that whatever ends a held press ends the drag:
    /// a page read again, a save, another connection.
    held: HeldId,
    order: Rc<Order>,
    task: String,
    from: usize,
    to: usize,
    /// The middle of each entry's row as the drag began, down the window.
    middles: Vec<f32>,
}

/// One row of the list. Its place among the entries served is its place in
/// the list, except while another order is asked for.
struct Line {
    model: String,
    name: String,
    plan: Option<String>,
    level: String,
    why: Option<&'static str>,
}

impl Line {
    fn of(entry: &Entry) -> Self {
        Self {
            model: entry.model.clone(),
            name: entry.name.clone(),
            plan: entry.plan.clone(),
            level: entry.level.clone(),
            why: entry.why,
        }
    }
}

/// The rows as they stand: the entries served, or those of the order asked
/// for. That one is made of served values too, so each is found again among
/// the entries or the choices, whole and never read.
fn lines(s: &App, names: &Names, task: &Task, order: &Order) -> Vec<Line> {
    let served = || order.entries.iter().map(Line::of).collect();
    let Some(AskedChange::Own(Change::TaskOrder { order: asked, .. })) =
        asked(s, &any_order(&task.id))
    else {
        return served();
    };
    let entries = task.order.as_ref().map_or(&[][..], |order| &order.entries);
    let line = |value: &String| {
        if let Some(at) = entries.iter().position(|entry| entry.value == *value) {
            return order.entries.get(at).map(Line::of);
        }
        let Offered::Read(choices) = offered(s, &task.id) else {
            return None;
        };
        let (model, choice) = choices.find(value)?;
        let id = format!("{}/{}", model.provider, model.model);
        Some(Line {
            name: names.model(&id),
            plan: Some(names.plan(&model.provider)),
            level: words::level(choice.variant.as_deref()),
            why: None,
            model: id,
        })
    };
    let shown: Option<Vec<Line>> = asked.iter().map(line).collect();
    shown.unwrap_or_else(served)
}

/// The card of the order.
pub(super) fn body(
    s: &InWindow,
    pane: u64,
    room: Room,
    names: &Names,
    task: &Task,
    order: Order,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let any = any_order(&task.id);
    let live = if order.locked.is_some() {
        Live::Locked
    } else {
        live(s, &any)
    };
    let lines = lines(s, names, task, &order);
    let order = Rc::new(order);
    let count = lines.len();
    let dragged = views(s, window).routing_page.task_page.dragged.as_ref();
    let dragged = dragged.filter(|dragged| dragged.task == task.id);
    let rows = lines.iter().enumerate().map(|(at, line)| {
        let of = Of {
            window,
            pane,
            task: &task.id,
            order: &order,
            live,
            at,
            count,
        };
        entry(s, room, &of, line, dragged)
    });
    let movable = order.locked.is_none() && count > 1;
    let why = order.locked.or_else(|| refused(s, &any));
    let list = (count > 0).then(|| {
        col()
            .key(part_key(pane, "order"))
            .role("list")
            .label(words::YOUR_ORDER)
            .w_full()
            .min_w(0.)
            .gap(S6)
            .children(rows)
    });
    card(p)
        .gap(S12)
        .child(
            col()
                .min_w(0.)
                .child(heading(words::YOUR_ORDER, p))
                .children(movable.then(|| sub(words::DRAG_TO_REORDER, p))),
        )
        .children(list)
        .children(why.map(|why| under(why, p)))
        .child(add(s, pane, &task.id, &order, live))
}

/// What the controls of one entry act on.
struct Of<'a> {
    window: WindowId,
    pane: u64,
    task: &'a str,
    order: &'a Rc<Order>,
    live: Live,
    at: usize,
    count: usize,
}

fn entry(s: &App, room: Room, of: &Of, line: &Line, dragged: Option<&Dragged>) -> El {
    let p = &s.palette;
    let (pane, at) = (of.pane, of.at);
    let number = row()
        .size(NUMBER, NUMBER)
        .shrink_by(0.)
        .center()
        .radius(pill(NUMBER))
        .fill(p.sheet_2)
        .child(text((at + 1).to_string()).font(SMALL).color(p.ink_2))
        .a11y_hidden();
    let about: Vec<&str> = line.plan.as_deref().into_iter().chain(line.why).collect();
    let name = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .a11y_hidden()
        .child(
            row()
                .min_w(0.)
                .gap(S6)
                .center_y()
                .child(dot(tint(s, &line.model)).shrink_by(0.))
                .child(wrapping(line.name.as_str(), STRONG, p.ink).shrink()),
        )
        .children((!about.is_empty()).then(|| {
            let ink = if line.why.is_some() {
                p.page_warning
            } else {
                p.ink_3
            };
            wrapping(about.join(" \u{b7} "), SMALL, ink)
        }));
    let level = level(s, of, line);
    let buttons = row()
        .shrink_by(0.)
        .gap(S4)
        .center_y()
        .child(move_button(p, of, line, true))
        .child(move_button(p, of, line, false))
        .child(remove_button(p, of, line));
    let top = row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(grip(p, of))
        .child(number)
        .child(name);
    let content = if room.narrow {
        col().w_full().min_w(0.).gap(S8).child(top).child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .justify_end()
                .center_y()
                .child(level)
                .child(buttons),
        )
    } else {
        top.child(level).child(buttons)
    };
    let mut spoken = vec![line.name.as_str(), line.level.as_str()];
    spoken.extend(about);
    let lifted = dragged.is_some_and(|dragged| dragged.from == at);
    let face = row()
        .key(part_key(pane, &entry_part(at)))
        .role("listitem")
        .label(format!("{}. {}", at + 1, spoken.join(", ")))
        .focusable(true)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S8)
        .radius(RADIUS_CARD)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
        .child(content.opacity(if lifted { LIFTED } else { 1. }))
        .children(dragged.and_then(|dragged| lands(dragged, at, p.picked_mark)));
    let (order, window) = (of.order.clone(), of.window);
    let task = of.task.to_owned();
    face.on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        let to = match ev.key {
            _ if ev.mods != alt => return false,
            Key::Up => at.checked_sub(1),
            Key::Down => Some(at + 1),
            _ => return false,
        };
        let change = to.and_then(|to| Some((to, order.moved(at, to)?)));
        if let Some((to, change)) = change
            && unchanged(s, window, &task, &order)
            && presses::press(s, window, &own(&change), By::Press)
        {
            follow(pane, to, tx);
        }
        true
    })
}

/// Whether `window` still shows `task` with this `order`: a key can come
/// before the list is drawn again.
fn unchanged(s: &App, window: WindowId, task: &str, order: &Order) -> bool {
    let page = s.data.routing_page.draft().page();
    let open = open_task(s, window).filter(|open| open.id == task);
    let now = page
        .zip(open)
        .and_then(|(page, open)| super::order_of(page, open, offered(s, task)));
    now.is_some_and(|now| now == *order)
}

/// The keyboard and the view stay with the entry that went to `to`.
fn follow(pane: u64, to: usize, tx: &mut Tx) {
    let key = part_key(pane, &entry_part(to));
    tx.scroll_into_view_in(crate::panes::settings::scroll(pane, "page"), key.clone());
    crate::ui::focus_when_shown(tx, key);
}

/// The line over or under the row at `at`, where the dragged entry would
/// land.
fn lands(dragged: &Dragged, at: usize, ink: Color) -> Option<El> {
    if dragged.to != at || dragged.to == dragged.from {
        return None;
    }
    let edge = Some(-(S6 + LANDS) / 2.);
    let (top, bottom) = if dragged.to > dragged.from {
        (None, edge)
    } else {
        (edge, None)
    };
    let line = el().h(LANDS).radius(pill(LANDS)).fill(ink).inert();
    Some(line.pin(Some(0.), top, Some(0.), bottom))
}

/// The entry's thinking level: a field that opens the others it can have,
/// or only its words where routing doesn't offer the entry any more.
fn level(s: &App, of: &Of, line: &Line) -> El {
    let p = &s.palette;
    let part = level_part(of.at);
    let spoken = format!("{}, {}: {}", line.name, words::THINKING_LEVEL, line.level);
    let unread = of.order.add.note.is_some();
    let entry = of.order.entries.get(of.at);
    let others = entry.is_some_and(|entry| entry.levels.len() > 1);
    let waits = of.live == Live::Waits;
    let field = row().w(LEVEL_WIDTH).min_w(0.).shrink();
    if !(others || unread || waits) {
        return field.child(
            wrapping(line.level.as_str(), BASE, p.ink_2)
                .key(part_key(of.pane, &part))
                .role("label")
                .label(spoken),
        );
    }
    let live = if unread && of.live == Live::On {
        Live::Off
    } else {
        of.live
    };
    let what = What::Level(of.at);
    field.child(opens(
        s,
        of.window,
        of.pane,
        &part,
        &line.level,
        spoken,
        live,
        what,
    ))
}

/// A small button that is only a mark.
fn small(glyph: &'static rune::Icon, said: String, p: &Palette) -> El {
    row()
        .role("button")
        .label(said)
        .size(CONTROL_REGULAR, CONTROL_REGULAR)
        .center()
        .radius(RADIUS_CONTROL)
        .border(1., p.rule)
        .border_layout()
        .child(icon(glyph, MARK, p.ink_2).a11y_hidden())
}

/// `face` as the button at `part` that asks for `change`. After it was
/// taken, the keyboard goes to the row at `then`.
fn button(p: &Palette, of: &Of, part: &str, face: El, change: Option<Change>, then: usize) -> El {
    let Some(change) = change.filter(|_| of.live == Live::On) else {
        let key = part_key(of.pane, part);
        return if of.live == Live::On {
            // Only this button leads nowhere.
            Live::Locked.shut(face).opacity(PAST_END).key(key)
        } else {
            of.live.shut(face).key(key)
        };
    };
    let pane = of.pane;
    let face = face
        .focusable(true)
        .focus_on_press()
        .cursor(rune::Cursor::Pointer)
        .hover_fill(p.sheet_2);
    asks_then(pane, part, face, own(&change), move |_, tx| {
        follow(pane, then, tx);
    })
}

fn move_button(p: &Palette, of: &Of, line: &Line, up: bool) -> El {
    let (glyph, said, to) = if up {
        let to = of.at.checked_sub(1);
        (&icons::CHEVRON_UP, words::move_up(&line.name), to)
    } else {
        let to = Some(of.at + 1);
        (&icons::CHEVRON_DOWN, words::move_down(&line.name), to)
    };
    let change = to.and_then(|to| of.order.moved(of.at, to));
    let then = to.unwrap_or_default();
    button(
        p,
        of,
        &move_part(of.at, up),
        small(glyph, said, p),
        change,
        then,
    )
}

/// Takes the entry out. The keyboard goes to the one that takes its place,
/// or to the last one.
fn remove_button(p: &Palette, of: &Of, line: &Line) -> El {
    let then = of.at.min(of.count.saturating_sub(2));
    let face = small(&icons::X, words::remove(&line.name), p);
    let change = of.order.removed(of.at);
    button(p, of, &remove_part(of.at), face, change, then)
}

/// What the pointer drags an entry by. The keyboard and a screen reader
/// have the row's keys and buttons for it.
fn grip(p: &Palette, of: &Of) -> El {
    let on = of.live == Live::On && of.count > 1;
    let face = row()
        .key(part_key(of.pane, &grip_part(of.at)))
        .w(GRIP_WIDTH)
        .shrink_by(0.)
        .py(S4)
        .center()
        .a11y_hidden()
        .child(
            text("⠿")
                .font(BASE)
                .color(if on { p.ink_3 } else { p.faint_words() }),
        );
    if !on {
        return face;
    }
    let (pane, at, count) = (of.pane, of.at, of.count);
    let (order, task) = (of.order.clone(), of.task.to_owned());
    face.cursor(rune::Cursor::Grab)
        .on_drag(move |s: &mut App, drag: &mut Drag, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            match drag.phase {
                Phase::Down => {
                    end_drag(s, window);
                    lift(s, window, pane, &task, &order, at, count, tx);
                }
                Phase::Move => carry(s, window, drag.dy),
                Phase::Up => {
                    if !drag.cancelled() {
                        carry(s, window, drag.dy);
                    }
                    drop_at(s, window, pane, drag.cancelled(), tx);
                }
            }
        })
}

fn dragged(s: &App, window: WindowId) -> Option<&Dragged> {
    let has = s.windows.has(window);
    has.then(|| views(s, window).routing_page.task_page.dragged.as_ref())?
}

fn dragged_mut(s: &mut App, window: WindowId) -> &mut Option<Dragged> {
    &mut views_mut(s, window).routing_page.task_page.dragged
}

/// The pointer takes the entry at `from`. The press held is for a move that
/// is never made: where the entry goes is known only at its end.
#[allow(clippy::too_many_arguments)]
fn lift(
    s: &mut App,
    window: WindowId,
    pane: u64,
    task: &str,
    order: &Rc<Order>,
    from: usize,
    count: usize,
    tx: &mut Tx,
) {
    let beside = if from == 0 { 1 } else { from - 1 };
    let Some(change) = order.moved(from, beside) else {
        return;
    };
    let Some(held) = presses::hold(s, window, &own(&change)) else {
        return;
    };
    *dragged_mut(s, window) = Some(Dragged {
        held,
        order: order.clone(),
        task: task.to_owned(),
        from,
        to: from,
        middles: vec![0.; count],
    });
    for at in 0..count {
        let row = part_key(pane, &entry_part(at));
        tx.read_layout(row, move |s: &mut App, rect, _| {
            if let Some([_, y, _, h]) = rect
                && dragged(s, window).is_some_and(|dragged| dragged.held == held)
                && let Some(dragged) = dragged_mut(s, window)
            {
                dragged.middles[at] = y + h / 2.;
            }
        });
    }
}

/// The dragged entry stands `by` further down than where it was taken. It
/// lands after every other entry whose middle its own has passed.
fn carry(s: &mut App, window: WindowId, by: f32) {
    let Some(now) = dragged(s, window) else {
        return;
    };
    let to = if by.abs() < SLACK {
        now.from
    } else {
        let at = now.middles[now.from] + by;
        let others = now.middles.iter().enumerate();
        others
            .filter(|(each, middle)| *each != now.from && **middle < at)
            .count()
    };
    if to != now.to
        && let Some(dragged) = dragged_mut(s, window)
    {
        dragged.to = to;
    }
}

/// The pointer let the entry go. It moves only if the press it held was
/// still held: the order is then the one it was taken from.
fn drop_at(s: &mut App, window: WindowId, pane: u64, cancelled: bool, tx: &mut Tx) {
    let Some(dragged) = end_drag(s, window) else {
        return;
    };
    let change = dragged.order.moved(dragged.from, dragged.to);
    if let Some(change) = change.filter(|_| !cancelled)
        && presses::press(s, window, &own(&change), By::Press)
    {
        follow(pane, dragged.to, tx);
    }
}

/// Ends the drag in `window`. Returns it when nothing had ended the press it
/// held.
fn end_drag(s: &mut App, window: WindowId) -> Option<Dragged> {
    dragged(s, window)?;
    let ended = dragged_mut(s, window).take()?;
    presses::let_go(s, window, ended.held).then_some(ended)
}

/// Ends a drag in `window` whose task the window no longer shows.
pub(super) fn end_outdated(s: &mut App, window: WindowId) {
    let Some(dragged) = dragged(s, window) else {
        return;
    };
    if open_task(s, window).is_none_or(|open| open.id != dragged.task) {
        end_drag(s, window);
    }
}

/// The button that adds a model, with why it is off, and how routing uses
/// the order.
fn add(s: &InWindow, pane: u64, task: &str, order: &Order, live: Live) -> El {
    let p = &s.palette;
    let window = s.id();
    let key = part_key(pane, ADD);
    let on = order.add.is_on() && live == Live::On;
    let face = fields::add_action(words::ADD_A_MODEL, p);
    let face = crate::ui::picker::trigger(face, super::picker::is_open(s, window, &key));
    let button = if on {
        let anchor = key.clone();
        fields::activate(face, key, move |s, tx| {
            super::picker::open(s, &anchor, &What::Add, tx);
        })
    } else {
        // With every model in the order already, or none read, only this
        // button is off.
        let live = if live == Live::On { Live::Off } else { live };
        live.shut(face).key(key)
    };
    let task = task.to_owned();
    let again = order.add.again.then(|| {
        try_again(p, pane, "order-again", move |s, tx| {
            presses::read_choices_again(s, tx.window_key(), &task);
        })
    });
    let note = order.add.note.map(|note| under(note, p));
    row()
        .w_full()
        .min_w(0.)
        .gaps(S2, S12)
        .center_y()
        .flex_wrap()
        .child(button)
        .children(note)
        .children(again)
        .child(wrapping(words::ORDER_ABOUT, SMALL, p.ink_3).shrink())
}
