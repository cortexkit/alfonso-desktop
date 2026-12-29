//! Paints the context map and its legend in the pane's measured points.

use std::sync::Arc;

use alfonso_core::context_map::Rect;
use alfonso_core::panes::context_map::{
    Hint, LEGEND_WIDTH, Legend, LegendRow, Map, TOOLBAR, Tile, ToolbarLine,
};
use rune::{
    Align, Color, Cursor, El, LineCap, ScrollSpec, Shape, TextStyle, canvas_with, col, el, row,
    text,
};

use crate::holder::pane_key;
use crate::palette::Palette;
use crate::state::App;
use crate::ui::{REGULAR, SEMIBOLD};

use super::{About, GUTTER, Mapped, map as rules};
use crate::ui::scale::{LINE_HEIGHT, S2, S4, S6, S8};

/// What the map's parts are drawn for.
pub(super) struct Around<'a> {
    pub(super) pane: u64,
    pub(super) about: Arc<About>,
    pub(super) session: Arc<Mapped>,
    /// Finishes the legend's list of rows, which scrolls.
    pub(super) legend: &'a dyn Fn(El) -> El,
    pub(super) p: &'a Palette,
}

pub(super) fn map(map: Map, around: &Around) -> El {
    let Around {
        pane, session, p, ..
    } = around;
    let (pane, p) = (*pane, *p);
    let [w, h] = map.size;
    let targets = map.navigation;
    let boxes = el()
        .key(format!("context-map-{pane}"))
        .size(w, h)
        .radius(6.)
        .clip_rounded(6.)
        .children(map.boxes.into_iter().map(|b| tile(b, &targets, around)));
    let (line, ink) = match map.toolbar {
        ToolbarLine::Fill(line) => (line, p.ink_2),
        ToolbarLine::Highlight(line) => (line, p.ink),
    };
    let toolbar = row()
        .key(format!("context-map-toolbar-{pane}"))
        .w_full()
        .h(TOOLBAR)
        .px(GUTTER)
        .gap(S8)
        .items_baseline()
        .child(
            el().grow(1.)
                .min_w(0.)
                .shrink()
                .clip_soft(0.)
                .child(words(line, 12., REGULAR, ink).w_full().min_w(0.).truncate()),
        )
        .child(switch(
            map.scope,
            pane,
            session,
            rules::State::toggle_conversation,
            p,
        ))
        .child(switch(
            map.grouping,
            pane,
            session,
            rules::State::toggle_grouping,
            p,
        ));
    col().w_full().grow(1.).min_h(0.).child(toolbar).child(
        row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .items_start()
            .gap(GUTTER)
            .px(GUTTER)
            .pb(GUTTER)
            .child(boxes)
            .children(map.legend.map(|legend| draw_legend(legend, around, h))),
    )
}

fn words(line: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(line.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(ink)
        .nowrap()
}

fn switch(
    options: rules::Switch,
    pane: u64,
    session: &Arc<Mapped>,
    toggle: fn(&mut rules::State),
    p: &Palette,
) -> El {
    row()
        .items_baseline()
        .radius(7.)
        .clip_rounded(7.)
        .border(1., p.rule)
        .border_layout()
        .children(options.map(|(label, on)| {
            let session = session.clone();
            el().key(format!("context-map-switch-{pane}-{label}"))
                .role("button")
                .label(label)
                .cursor(Cursor::Pointer)
                .px(9.)
                .py(3.)
                .fill(if on { p.sheet_3 } else { Color::TRANSPARENT })
                .child(words(
                    label,
                    11.5,
                    if on { SEMIBOLD } else { REGULAR },
                    if on { p.ink } else { p.ink_3 },
                ))
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    if !on {
                        super::maps(s, tx.window_key()).change(pane, &session, toggle);
                    }
                    crate::ui::focus(tx, pane_key(pane));
                })
        }))
}

fn tile(tile: Tile, targets: &rules::Navigation, around: &Around) -> El {
    let Around {
        pane,
        about,
        session,
        p,
        ..
    } = around;
    let (pane, p) = (*pane, *p);
    let Rect { x, y, w, h } = tile.rect;
    let index = tile.index;
    let radius = 3.0_f32.min(w / 4.).min(h / 4.);
    let [w, h] = [(w - 1.).max(0.), (h - 1.).max(0.)];
    // A quick session's box is a control of its own for the message it
    // stands for: when another message takes its place, a click begun on the
    // one doesn't end on the other.
    let quick = matches!(**about, About::Quick(..))
        .then(|| targets.target(index).map(|target| target.0.clone()));
    let id = match &quick {
        Some(Some(message)) => format!("context-map-box-{pane}-{index}-{message}"),
        _ => format!("context-map-box-{pane}-{index}"),
    };
    let hatched = p.context_hatch;
    let stamp = tile.stamped.then(|| {
        rune::memo(format!("{id}-hatch"), [w.to_bits(), h.to_bits()], || {
            // Rune says the scale of the screen the window is on as it
            // paints, so nothing of it is kept.
            canvas_with(move |[w, h], scale| hatch(w, h, scale, hatched))
                .size(w, h)
                .absolute(0., 0.)
                .inert()
                .a11y_hidden()
        })
    });
    let label = (tile.words.is_some() || tile.size.is_some()).then(|| {
        let text_line = |words: String, weight, ink| {
            text(words)
                .font(TextStyle::new(11., weight).lh(14.))
                .color(ink)
                .truncate()
        };
        col()
            .size(w, h)
            .absolute(0., 0.)
            .px(S6)
            .py(S4)
            .children(
                tile.words
                    .map(|words| text_line(words, SEMIBOLD, alpha(p.ink, 0.72))),
            )
            .children(
                tile.size
                    .map(|size| text_line(size, REGULAR, alpha(p.ink, 0.5))),
            )
    });
    let pick = tile.picked.then(|| {
        el().key(format!("{id}-picked"))
            .size(w, h)
            .absolute(0., 0.)
            .radius(radius)
            .border(2., p.picked_rule_strong)
            .border_layout()
            .inert()
    });
    let (hover_session, press_session) = (session.clone(), session.clone());
    let about = about.clone();
    el().key(id)
        .size(w, h)
        .absolute(x + 0.5, y + 0.5)
        .radius(radius)
        .clip_rounded(radius)
        .role("button")
        .label(tile.label)
        .cursor(Cursor::Pointer)
        .fill(p.context_map_kind(&tile.kind))
        .opacity(if tile.dim { 0.18 } else { 1. })
        .help(tile.tooltip)
        .on_hover_change(move |s: &mut App, over, tx| {
            super::maps(s, tx.window_key())
                .change(pane, &hover_session, |state| state.hover_box(index, over));
        })
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            match &quick {
                Some(message) => {
                    super::press_quick_box(s, pane, index, (&about, message.as_deref()), tx);
                }
                None => super::press_box(s, pane, index, &press_session, tx),
            }
            crate::ui::focus(tx, pane_key(pane));
        })
        .children(stamp)
        .children(label)
        .children(pick)
}

/// The slanted stripes over a box that a queued stamp will drop, for a box
/// of `w` by `h` points on a display of `scale` pixels to the point.
fn hatch(w: f32, h: f32, scale: f32, ink: Color) -> Shape {
    // Stripes are 3 device pixels wide with 7 between them, measured along
    // x + y. The lines run past all sides; the box clips them and rounds
    // the corners. The shape
    // depends on nothing that changes with time, so it is made once and
    // kept, and never asks for another frame.
    let mut shape = Shape::new();
    let width = 3. * std::f32::consts::FRAC_1_SQRT_2 / scale;
    let period = (3. + 7.) / scale;
    let margin = width + 1.;
    let mut at = 0.;
    while at < w + h + width {
        shape = shape.line(
            [at + margin, -margin],
            [at - h - margin, h + margin],
            width,
            LineCap::Butt,
            ink,
        );
        at += period;
    }
    shape
}

fn draw_legend(legend: Legend, around: &Around, h: f32) -> El {
    let Around {
        pane, session, p, ..
    } = around;
    let (pane, p) = (*pane, *p);
    let rows = legend.rows.into_iter().enumerate().map(|(i, item)| {
        let LegendRow {
            kind,
            lit,
            label,
            tokens,
            stamped,
            share,
        } = item;
        let session = session.clone();
        row()
            .key(format!("context-map-legend-{pane}-{i}"))
            .w_full()
            .center_y()
            .gap(S8)
            .px(S8)
            .py(S4)
            .radius(6.)
            .fill(if lit { p.sheet_2 } else { Color::TRANSPARENT })
            .child(
                el().size(11., 11.)
                    .radius(3.)
                    .fill(p.context_map_kind(&kind)),
            )
            .child(
                words(label, 12.5, REGULAR, p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(
                row()
                    .center_y()
                    .child(words(tokens, 12.5, REGULAR, p.ink_2))
                    .children(stamped.map(|stamp| {
                        words(stamp.text, 12.5, REGULAR, p.ink_3).help(stamp.tooltip)
                    })),
            )
            .child(
                words(share, 12.5, REGULAR, p.ink_3)
                    .w(38.)
                    .align(Align::End),
            )
            .on_hover_change(move |s: &mut App, over, tx| {
                super::maps(s, tx.window_key())
                    .change(pane, &session, |state| state.hover_kind(&kind, over));
            })
    });
    let detail = match legend.hint {
        Hint::Idle(line) => col().child(words(line, 11.5, REGULAR, p.ink_3)),
        Hint::Box {
            what,
            label,
            share,
            opens,
        } => col()
            .gap(S2)
            .child(words(what, 11.5, REGULAR, p.ink_3))
            .child(
                words(label, 12.5, SEMIBOLD, p.ink)
                    .wrap()
                    .max_lines(2)
                    .truncate(),
            )
            .child(words(share, 12.5, REGULAR, p.ink_2))
            .children(opens.map(|opens| words(opens, 11.5, REGULAR, p.ink_3))),
    };
    col()
        .key(format!("context-map-legend-{pane}"))
        .size(LEGEND_WIDTH, h)
        .gap(S6)
        .child(
            row()
                .center_y()
                .px(S8)
                .child(words(
                    legend.heading.to_uppercase(),
                    10.5,
                    SEMIBOLD,
                    p.ink_3,
                ))
                .child(el().grow(1.))
                .child(words(legend.order, 11., REGULAR, p.ink_3)),
        )
        .child(
            (around.legend)(
                col()
                    .key(super::scroll_key(pane))
                    .grow(1.)
                    .shrink()
                    .min_h(0.)
                    .scroll(ScrollSpec::default()),
            )
            .children(rows),
        )
        .child(
            col()
                .key(format!("context-map-hint-{pane}"))
                .min_h(78.)
                .child(el().w_full().h(1.).fill(p.rule))
                .child(detail.pt(S8).px(S8)),
        )
}

fn alpha(colour: Color, opacity: f32) -> Color {
    Color {
        a: colour.a * opacity,
        ..colour
    }
}
