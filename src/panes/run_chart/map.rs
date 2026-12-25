//! The chart's viewport and its input. Map coordinates go through core's view
//! before any element is placed; the viewport itself never moves or scales.

use alfonso_core::panes::run_map::Pick;
use alfonso_core::panes::run_tree::{CARD_H, CARD_W, GroupBox, HEAD};
use alfonso_core::panes::viewport::STEP;
use alfonso_core::wire::graph::Node;
use rune::{Cursor, Drag, Key, Mods, Phase, WheelEvent};

use super::*;
use crate::ui::zoom::{self, Zoom};

pub(super) const CHART: &str = "run-chart";

pub(super) fn draw(s: &App, opened: &Opened, runs: &Runs, graph: Option<&Graph>) -> El {
    let p = &s.palette;
    let map = col()
        .key(CHART)
        .grow(1.)
        .min_w(0.)
        .h_full()
        .clip_soft(0.)
        .fill(p.paper)
        .role("group")
        .label("Run chart")
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .cursor(if opened.drag.is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        })
        .on_drag(|s: &mut App, event, tx| drag(s, None, event, tx))
        .on_wheel(wheel)
        .on_magnify(|s: &mut App, event, tx| {
            update_view(s, tx, |view| view.pinched(event.delta, (event.x, event.y)))
        });
    if let Some(notice) = rules::unread(runs) {
        return map.center().child(words(notice, 12.5, REGULAR, p.ink_3));
    }
    let Some([w, h]) = rune::memo::layout_size(CHART).filter(|[w, h]| *w > 0. && *h > 0.) else {
        return map;
    };
    let Some(graph) = graph else { return map };
    let tree = opened.tree(graph);
    opened.room.set((w, h));
    let view = opened.view.get().unwrap_or_else(|| {
        let fitted = View::fit(tree.bounds, (w, h), true);
        let fitted = opened
            .opening_zoom
            .map_or(fitted, |by| fitted.zoomed_at_centre(by, (w, h)));
        opened.view.set(Some(fitted));
        fitted
    });
    let selected = rules::picked_index(runs, graph);
    let dragging = opened.drag.and_then(|(at, _)| at);
    let now = s.fleet_model().now;
    let float = |x, y, width, height| {
        let (x, y) = view.at((x, y));
        (x, y, width * view.k, height * view.k)
    };
    let visible = |(x, y, width, height)| x < w && y < h && x + width > 0. && y + height > 0.;
    let connected = tree.lines.iter().flat_map(|line| {
        line.windows(2).filter_map(|points| {
            let (x0, y0) = view.at(points[0]);
            let (x1, y1) = view.at(points[1]);
            let width = (x0 - x1).abs();
            let height = (y0 - y1).abs();
            let bounds = (x0.min(x1) - 0.5, y0.min(y1) - 0.5, width + 1., height + 1.);
            (width + height > 0. && visible(bounds))
                .then(|| placed(el(), bounds).fill(p.rule_2).a11y_hidden())
        })
    });
    map.children(connected)
        .children(tree.boxes.iter().filter_map(|b| {
            let bounds = float(b.x, b.y, b.w, b.h);
            (visible(bounds) || dragging == Some(b.node)).then(|| {
                group(
                    &graph.nodes[b.node],
                    b,
                    bounds,
                    view.k,
                    selected == Some(b.node),
                    (now, s.zone()),
                    p,
                )
            })
        }))
        .children(tree.cards.iter().filter_map(|c| {
            let bounds = float(c.x, c.y, CARD_W, CARD_H);
            (visible(bounds) || dragging == Some(c.node)).then(|| {
                card(
                    &graph.nodes[c.node],
                    c.node,
                    bounds,
                    view.k,
                    selected == Some(c.node),
                    (now, s.zone()),
                    p,
                )
            })
        }))
        .child(zoom::tools("run", view, "Fit the whole run", p, zoom))
}

fn placed(element: El, (x, y, w, h): (f32, f32, f32, f32)) -> El {
    element.absolute(x, y).size(w, h)
}

fn rim(selected: bool, rest: Color, p: &Palette) -> Color {
    if selected { p.picked_rule } else { rest }
}

fn card(
    node: &Node,
    index: usize,
    bounds: (f32, f32, f32, f32),
    k: f32,
    selected: bool,
    (now, zone): (i64, alfonso_core::clock::Zone),
    p: &Palette,
) -> El {
    let (model, why) = rules::card_lines(node);
    let status = rules::status(node, now, zone);
    let id = node.id.clone();
    let detail = |value, colour| {
        scaled_words(value, 11. * k, 14. * k, REGULAR, colour)
            .w_full()
            .min_w(0.)
            .truncate()
    };
    let card = placed(col(), bounds)
        .key(format!("step-{index}"))
        .px(10. * k)
        .py(7. * k)
        .gap(2. * k)
        .radius(9. * k)
        .fill(p.sheet)
        .border(1., rim(selected, p.rule, p))
        .border_layout()
        .opacity(if rules::never_ran(node) { 0.6 } else { 1. })
        .role("button")
        .label(rules::card_label(node, now, zone))
        .focusable(false)
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut App, event, tx| drag(s, Some(index), event, tx))
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &id, tx))
        .child(
            scaled_words(&node.label, 12.5 * k, 16. * k, SEMIBOLD, p.ink)
                .w_full()
                .min_w(0.)
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(5. * k)
                .child(dot(node.shown_state(), 7. * k, p))
                .child(
                    scaled_words(status, 11. * k, 14. * k, REGULAR, p.ink_2)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
        .children(model.map(|line| detail(line, p.ink_3)))
        .children(why.as_ref().map(|line| detail(line.clone(), p.ink_2)));
    match why {
        Some(why) => card.help(why),
        None => card,
    }
}

fn group(
    node: &Node,
    b: &GroupBox,
    bounds: (f32, f32, f32, f32),
    k: f32,
    selected: bool,
    (now, zone): (i64, alfonso_core::clock::Zone),
    p: &Palette,
) -> El {
    let meta = rules::group_meta(node, now, zone);
    let id = node.id.clone();
    let index = b.node;
    placed(col(), bounds)
        .key(format!("group-box-{index}"))
        .radius(12. * k)
        .fill(p.run_group)
        .border(1., rim(selected, p.rule_2, p))
        .border_layout()
        .child(
            row()
                .key(format!("group-{index}"))
                .w_full()
                .min_w(0.)
                .h(HEAD * k)
                .px(12. * k)
                .gap(7. * k)
                .center_y()
                .clip_soft(0.)
                .role("button")
                .label(rules::group_label(node, &meta))
                .focusable(false)
                .preserve_focus_on_press(true)
                .cursor(Cursor::Pointer)
                .on_drag(move |s: &mut App, event, tx| drag(s, Some(index), event, tx))
                .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &id, tx))
                .child(dot(node.shown_state(), 7. * k, p))
                .child(
                    words(&node.label, 12. * k, SEMIBOLD, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    words(meta, 11. * k, REGULAR, p.ink_3)
                        .w(0.)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
}

fn zoom(s: &mut App, action: Zoom, tx: &mut Tx) {
    let graph = runs(s).and_then(|r| r.read.as_ref()?.as_ref().ok());
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(view) = opened.view.get() else {
        return;
    };
    let size = opened.room.get();
    let next = match action {
        Zoom::Out => view.zoomed_at_centre(1. / STEP, size),
        Zoom::In => view.zoomed_at_centre(STEP, size),
        Zoom::Fit => {
            let Some(graph) = graph else { return };
            View::fit(opened.tree(graph).bounds, size, false)
        }
    };
    opened.view.set(Some(next));
    tx.instant();
}

fn update_view(s: &mut App, tx: &mut Tx, moved: impl FnOnce(View) -> View) -> bool {
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    let Some(view) = opened.view.get() else {
        return false;
    };
    opened.view.set(Some(moved(view)));
    tx.instant();
    true
}

fn wheel(s: &mut App, event: WheelEvent, tx: &mut Tx) -> bool {
    update_view(s, tx, |view| {
        view.scrolled(
            (event.dx, event.dy),
            event.mods.cmd || event.mods.ctrl,
            (event.x, event.y),
        )
    })
}

fn drag(s: &mut App, step: Option<usize>, event: &Drag, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    match event.phase {
        Phase::Down => {
            opened.drag = opened.view.get().map(|view| (step, view));
            crate::ui::focus(tx, CHART);
        }
        Phase::Move => {
            if let Some((_, from)) = opened.drag {
                // These deltas stay in window points even when the pressed card moves.
                opened
                    .view
                    .set(Some(from.dragged((0., 0.), (event.dx, event.dy))));
            }
        }
        Phase::Up => {
            if let Some((_, from)) = opened.drag.take()
                && event.cancelled()
            {
                opened.view.set(Some(from));
            }
        }
    }
    tx.instant();
}

pub(super) fn pick(s: &mut App, id: &str, tx: &mut Tx) {
    if let Some(read) = &mut *s.data.run_chart {
        if read.runs.step.as_deref() != Some(id) {
            read.runs.step = Some(id.into());
            if let Some(opened) = opened(s, tx.window_key()) {
                opened.side.reset_session();
            }
        }
        crate::ui::focus(tx, CHART);
        tx.instant();
    }
}

fn key_pick(s: &mut App, action: Pick, tx: &mut Tx) {
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(runs) = runs(s) else { return };
    let Some(graph) = runs.read.as_ref().and_then(|read| read.as_ref().ok()) else {
        return;
    };
    let tree = opened.tree(graph);
    let Some(at) = rules::key_pick(action, runs, graph, &tree) else {
        return;
    };
    let Some(node) = graph.nodes.get(at) else {
        return;
    };
    if let (Some(view), Some(rect)) = (opened.view.get(), tree.rect(at)) {
        opened
            .view
            .set(Some(view.revealing(rect, opened.room.get())));
    }
    let id = node.id.clone();
    pick(s, &id, tx);
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let key = &ev.key;
    if ev.mods != Mods::default()
        && !(matches!(key, Key::Text(text) if text == "+")
            && ev.mods
                == (Mods {
                    shift: true,
                    ..Mods::default()
                }))
    {
        return false;
    }
    let action = match key {
        Key::Left => Pick::Towards(-1, 0),
        Key::Right => Pick::Towards(1, 0),
        Key::Up => Pick::Towards(0, -1),
        Key::Down => Pick::Towards(0, 1),
        Key::Home => Pick::First,
        Key::End => Pick::Last,
        Key::Text(letter) => match letter.as_str() {
            "h" => Pick::Towards(-1, 0),
            "l" => Pick::Towards(1, 0),
            "k" => Pick::Towards(0, -1),
            "j" => Pick::Towards(0, 1),
            "=" | "+" | "-" | "0" => {
                let action = match letter.as_str() {
                    "-" => Zoom::Out,
                    "0" => Zoom::Fit,
                    _ => Zoom::In,
                };
                zoom(s, action, tx);
                return true;
            }
            _ => return false,
        },
        _ => return false,
    };
    key_pick(s, action, tx);
    true
}
