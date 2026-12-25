//! The map of the Simulation tab: who gets the job at every difficulty, IQ
//! from left to right and EQ from bottom to top. Its colours, its hatching
//! and what a point stands for come from the map routing served; nothing is
//! worked out here. A click, a drag or an arrow key on it sets both scales.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::ops::Range;

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::simulation::{Answer, DIFFICULTY, MapView};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{Number, Simulation};
use rune::{
    Color, Cursor, Drag, El, Key, KeyEvent, LineCap, Mods, Phase, Shape, canvas_with, col, el, row,
    text,
};

use super::super::{DOT, DOT_GAP, DOT_RADIUS, SMALL, dot, part_key, tint, unpressable, wrapping};
use super::{View, change, end_drag, is_on, known, undo_drag};
use crate::palette::Palette;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CARD, S4, S8, S12};

/// The map's width over its height, and the widest it gets, so that all of
/// it fits a low window.
const RATIO: f32 = 1.45;
const WIDEST: f32 = 460.;
/// The room for the name of the scale beside it.
const SIDE: f32 = 20.;
/// The ring round the point asked about: two circles, one dark and one
/// light, so that it stands out from every colour. Each has its radius and
/// its line's width.
const RING_OUT: (f32, f32) = (10., 2.);
const RING_IN: (f32, f32) = (7.75, 2.5);
const RING_CORNERS: usize = 48;
/// The hatching where nobody gets the job: how far apart its lines stand,
/// how wide they are, and how strong the ground and the lines are.
const HATCH_PITCH: f32 = 7.;
const HATCH_LINE: f32 = 2.;
const HATCH_GROUND: f32 = 0.12;
const HATCH_INK: f32 = 0.3;

/// The part of the page's keys the map has.
pub(super) const MAP: &str = "simulation-map";

/// Cells beside and above each other with the same pick, drawn as one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Block<'a> {
    /// None where nobody gets the job.
    pub(super) model: Option<&'a str>,
    /// The cells it holds, counted from the easiest corner.
    pub(super) across: Range<usize>,
    pub(super) up: Range<usize>,
}

/// The whole map in as few blocks as its rows allow.
pub(super) fn blocks(map: MapView<'_>) -> Vec<Block<'_>> {
    let (wide, high) = map.size();
    let mut blocks: Vec<Block> = Vec::new();
    for up in 0..high {
        let mut from = 0;
        while from < wide {
            let model = map.at(from, up);
            let to = (from..wide)
                .find(|at| map.at(*at, up) != model)
                .unwrap_or(wide);
            let below = blocks.iter_mut().find(|block| {
                block.up.end == up && block.across == (from..to) && block.model == model
            });
            match below {
                Some(below) => below.up.end = up + 1,
                None => blocks.push(Block {
                    model,
                    across: from..to,
                    up: up..up + 1,
                }),
            }
            from = to;
        }
    }
    blocks
}

/// Where difficulty `at` stands along one scale of a map of `cells` cells,
/// from 0 to 1. A served step stands in the middle of its cell, so the ring
/// is over the pick it asks about.
fn along(at: Number, cells: usize) -> f32 {
    let (from, to) = (*DIFFICULTY.start() as f32, *DIFFICULTY.end() as f32);
    let share = ((at.get() as f32 - from) / (to - from)).clamp(0., 1.);
    let cells = cells.max(1) as f32;
    (share * (cells - 1.) + 0.5) / cells
}

/// The map `width` wide with its scales' names and its key. `reply` is the
/// answer when it is about exactly the job shown.
pub(super) fn map(
    s: &InWindow,
    pane: u64,
    width: f32,
    names: &Names,
    view: &View,
    map: MapView<'_>,
    reply: Option<&Simulation>,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let (wide, high) = map.size();
    let cells: Vec<_> = blocks(map)
        .into_iter()
        .map(|block| {
            let colour = block.model.map(|model| tint(s, model));
            (colour, block.across, block.up)
        })
        .collect();
    let at = [along(view.iq, wide), 1. - along(view.eq, high)];
    let (ground, lines) = hatch_colours(p);
    let (dark, light) = (p.ink, p.raised);
    let picture = canvas_with(move |[w, h], _| {
        let (column, line) = (w / wide as f32, h / high as f32);
        let place = |across: &Range<usize>, up: &Range<usize>| {
            [
                across.start as f32 * column,
                h - up.end as f32 * line,
                across.len() as f32 * column,
                up.len() as f32 * line,
            ]
        };
        let mut shape = Shape::new();
        // The hatching's lines end a little past their block, so the
        // blocks of one colour go over them.
        for (colour, across, up) in &cells {
            if colour.is_none() {
                shape = hatched(shape, place(across, up), ground, lines);
            }
        }
        for (colour, across, up) in &cells {
            if let Some(colour) = colour {
                shape = shape.rect(place(across, up), *colour);
            }
        }
        let middle = [at[0] * w, at[1] * h];
        let shape = ring(shape, middle, RING_OUT, dark);
        ring(shape, middle, RING_IN, light)
    })
    .absolute(0., 0.)
    .w_full()
    .h_full()
    .a11y_hidden();
    let pick = reply.map_or(ABSENT.to_owned(), |reply| {
        Answer::of(names, reply, s.fleet_model().now, s.zone()).name
    });
    let plane = plane(p, width)
        .key(part_key(pane, MAP))
        .role("slider")
        .label(words::MAP_SPOKEN)
        .a11y_value(words::map_point(view.iq, view.eq, &pick))
        .child(picture);
    let plane = if is_on(s, window) {
        controls(plane, window)
    } else {
        unpressable(plane, false)
    };
    let key = row()
        .w_full()
        .min_w(0.)
        .mt(S8)
        .pl(SIDE + S8)
        .gaps(S4, S12)
        .flex_wrap()
        .children(map.key(names).into_iter().map(|entry| {
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .child(match &entry.model {
                    Some(model) => dot(tint(s, model)),
                    None => no_model_dot(p),
                })
                .child(wrapping(entry.name, SMALL, p.ink_3).ml(DOT_GAP).shrink())
        }));
    framed(plane, p, width).child(key)
}

/// The map's room before the first answer.
pub(super) fn empty(p: &Palette, width: f32) -> El {
    framed(plane(p, width), p, width).a11y_hidden()
}

fn height(width: f32) -> f32 {
    ((width.min(WIDEST) - SIDE - S8) / RATIO).max(0.)
}

fn plane(p: &Palette, width: f32) -> El {
    el().w(0.)
        .grow(1.)
        .min_w(0.)
        .h(height(width))
        .radius(RADIUS_CARD)
        .clip_rounded(RADIUS_CARD)
        .fill(p.sheet_2)
}

/// `plane` with its two scales named beside and under it.
fn framed(plane: El, p: &Palette, width: f32) -> El {
    let name = |scale: &str| {
        text(format!("{scale} →"))
            .font(SMALL)
            .color(p.ink_3)
            .nowrap()
            .a11y_hidden()
    };
    col()
        .min_w(0.)
        .max_w(WIDEST)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(
                    row()
                        .w(SIDE)
                        .h(height(width))
                        .center()
                        .child(name(words::EQ.0).shrink_by(0.).rotate(-FRAC_PI_2)),
                )
                .child(plane),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .mt(S4)
                .pl(SIDE + S8)
                .gap(S12)
                .justify_between()
                .child(name(words::IQ.0))
                .child(wrapping(words::MAP_ABOUT, SMALL, p.ink_3).shrink()),
        )
}

/* ----------------------------------------------------------- what it takes */

fn controls(plane: El, window: WindowId) -> El {
    plane
        .focusable(true)
        .focus_on_press()
        .cursor(Cursor::Crosshair)
        .on_drag(move |s: &mut App, drag: &mut Drag, _| pointer(s, window, drag))
        .on_key(move |s: &mut App, event, _| key(s, window, event))
        // A screen reader raises and lowers the IQ. The EQ has a slider.
        .on_step(move |s: &mut App, steps, _| {
            moved(s, window, |map, view| {
                for _ in 0..steps.unsigned_abs() {
                    view.iq = map.step_iq(view.iq, steps > 0);
                }
            });
        })
}

fn pointer(s: &mut App, window: WindowId, drag: &Drag) {
    if drag.phase == Phase::Up && drag.cancelled() {
        undo_drag(s, window);
        return;
    }
    let (across, up) = (drag.x / drag.w.max(1.), 1. - drag.y / drag.h.max(1.));
    moved(s, window, |map, view| {
        view.dragged_from.get_or_insert((view.iq, view.eq));
        (view.iq, view.eq) = map.point(across, up);
    });
    if drag.phase == Phase::Up {
        end_drag(s, window);
    }
}

/// The arrows go from step to step of the map.
fn key(s: &mut App, window: WindowId, event: &KeyEvent) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let step: fn(MapView, &mut View) = match event.key {
        Key::Left => |map, view| view.iq = map.step_iq(view.iq, false),
        Key::Right => |map, view| view.iq = map.step_iq(view.iq, true),
        Key::Down => |map, view| view.eq = map.step_eq(view.eq, false),
        Key::Up => |map, view| view.eq = map.step_eq(view.eq, true),
        _ => return false,
    };
    moved(s, window, step);
    true
}

/// Sets the job by the map that window `window` shows at this moment.
fn moved(s: &mut App, window: WindowId, to: impl FnOnce(MapView, &mut View)) {
    if !s.windows.has(window) {
        return;
    }
    let mut next = super::views(s, window).routing_page.simulation.clone();
    let Some(map) = known(s, window).reply.and_then(MapView::of) else {
        return;
    };
    to(map, &mut next);
    change(s, window, |view| *view = next);
}

/* -------------------------------------------------------- drawing the map */

fn ring(shape: Shape, [x, y]: [f32; 2], (radius, line): (f32, f32), colour: Color) -> Shape {
    let points: Vec<_> = (0..RING_CORNERS)
        .map(|corner| {
            let turn = corner as f32 / RING_CORNERS as f32 * TAU;
            [x + radius * turn.cos(), y + radius * turn.sin()]
        })
        .collect();
    shape.stroke_with(points, true, line, LineCap::Butt, colour)
}

/// The ground and the lines of the hatching.
fn hatch_colours(p: &Palette) -> (Color, Color) {
    (p.danger.alpha(HATCH_GROUND), p.danger.alpha(HATCH_INK))
}

/// Hatches the box at `[x, y]`, `w` by `h`. The slanted lines go on from one
/// box to the next, and each is cut at the box's sides.
fn hatched(shape: Shape, [x, y, w, h]: [f32; 4], ground: Color, ink: Color) -> Shape {
    let mut shape = shape.rect([x, y, w, h], ground);
    // Along one line, across and down add up to the same.
    let mut sum = ((x + y) / HATCH_PITCH).ceil() * HATCH_PITCH;
    while sum < x + w + y + h {
        let (left, right) = ((sum - y - h).max(x), (sum - y).min(x + w));
        if left < right {
            shape = shape.segment(
                [left, sum - left],
                [right, sum - right],
                HATCH_LINE,
                LineCap::Butt,
                ink,
            );
        }
        sum += HATCH_PITCH;
    }
    shape
}

/// The dot of the jobs no model takes: hatched as on the map.
pub(super) fn no_model_dot(p: &Palette) -> El {
    let (ground, lines) = hatch_colours(p);
    canvas_with(move |[w, h], _| hatched(Shape::new(), [0., 0., w, h], ground, lines))
        .size(DOT, DOT)
        .shrink_by(0.)
        .radius(DOT_RADIUS)
        .clip_rounded(DOT_RADIUS)
        .a11y_hidden()
}
