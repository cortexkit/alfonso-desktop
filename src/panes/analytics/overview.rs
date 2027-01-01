//! The Overview's figures and reports on the recessed Analytics sheet.

use alfonso_core::analytics::{Notice, Place, Shortcut, Tab, spend};
use rune::{Color, Cursor, El, LineCap, Shape, canvas, col, el, row};

use super::{change, computer_note, figure_note, figure_notes, immediate_help, line, target_key};
use crate::ui::scale::{META, S2, S4, S6, S8, S10, S12, S24};
use crate::{
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

const CARD_GAP: f32 = 12.;
const PLOT_H: f32 = 200.;
const AXIS_W: f32 = 48.;
/// The type size of the lines under a card's figure.
const UNDER_FIGURE: f32 = 11.;

pub(super) fn computers(note: alfonso_core::analytics::coverage::Line, p: &Palette) -> El {
    let ink = if note.warning {
        p.page_warning
    } else {
        p.ink_2
    };
    rune::text(&note.words)
        .font(META)
        .color(ink)
        .min_w(0.)
        .wrap()
        .role("label")
        .label(note.words)
}

/// Draws the Overview cards and chart from the report for the page in view.
pub(super) fn body(
    s: &App,
    pane: u64,
    model: spend::Overview<'_>,
    hovered: Option<usize>,
    ring: bool,
    p: &Palette,
) -> El {
    let cards = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .items_stretch()
        .gap(S10)
        .children(model.cards.into_iter().map(|card| metric(pane, card, p)));
    let lists = model
        .lists
        .into_iter()
        .map(|list| ranked_list(s, pane, list, ring, p))
        .chain([changes(s, pane, model.changes, ring, p)]);
    let notes = figure_notes(
        model
            .computers
            .into_iter()
            .chain(model.shared_credit)
            .map(|note| computer_note(note, p))
            .chain(
                model
                    .valuation_notes
                    .into_iter()
                    .chain(model.coverage)
                    .map(|words| figure_note(words, p.ink_3)),
            )
            .chain(model.comparison_note.map(|note| computer_note(note, p)))
            .chain(model.grain_note.map(|words| figure_note(words, p.ink_3))),
    );
    col()
        .w_full()
        .min_w(0.)
        .gap(CARD_GAP)
        .children(model.stale.map(|words| figure_note(words, p.page_warning)))
        .children(
            model
                .comparison_stale
                .map(|words| figure_note(words, p.page_warning)),
        )
        .child(cards)
        .child(chart(s, pane, model.chart, hovered, ring, p))
        .child(two_columns(lists))
        .children(notes)
}

/// The shared card surface on the recessed Analytics sheet.
pub(super) fn surface(p: &Palette) -> El {
    col()
        .radius(10.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

fn tone(tone: spend::Tone, p: &Palette) -> Color {
    match tone {
        spend::Tone::Quiet => p.ink_3,
        spend::Tone::Neutral => p.ink_2,
        spend::Tone::Good => p.ok,
        spend::Tone::Warning => p.danger,
    }
}

fn metric(pane: u64, model: spend::MetricCard, p: &Palette) -> El {
    let spend::MetricCard {
        metric,
        selected,
        value,
        valued,
        bound,
        until,
        label,
        comparison,
    } = model;
    let title = metric.label();
    col()
        .key(format!("analytics-{pane}-metric-{title}"))
        .role("button")
        .label(label)
        .focusable(false)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .w(180.)
        .min_w(180.)
        .grow(1.)
        .gap(S4)
        .padding(S12)
        .radius(10.)
        .fill(p.sheet)
        .border(1., if selected { p.ink_2 } else { p.rule })
        .border_layout()
        .child(
            row()
                .gap(S6)
                .center_y()
                .child(line(title, 11.5, REGULAR, p.ink_2))
                .children(bound.map(|words| small_mark(words, 5., 4., p))),
        )
        .child(if valued {
            line(value, 20., SEMIBOLD, p.ink)
        } else {
            // The words for a figure with no value yet stand where the figure
            // would, at the card's left, in the height a figure takes.
            row()
                .h(28.)
                .center_y()
                .child(line(value, 14., REGULAR, p.ink_3))
        })
        .children(until.map(|words| line(words, UNDER_FIGURE, REGULAR, p.ink_3)))
        .children(
            comparison.map(|(words, style)| line(words, UNDER_FIGURE, REGULAR, tone(style, p))),
        )
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            s.data.analytics.metric = metric;
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
}

/// Draws an outlined mark beside a figure or a control caption.
pub(super) fn small_mark(words: &str, padding: f32, radius: f32, p: &Palette) -> El {
    row()
        .px(padding)
        .radius(radius)
        .border(1., p.rule_2)
        .border_layout()
        .child(line(words, 10., REGULAR, p.ink_3))
}

fn two_columns(items: impl IntoIterator<Item = El>) -> El {
    let mut items = items.into_iter();
    let mut rows = col().w_full().min_w(0.).gap(CARD_GAP);
    while let Some(left) = items.next() {
        let right = items.next().unwrap_or_else(el);
        rows = rows.child(
            row()
                .w_full()
                .min_w(0.)
                .items_stretch()
                .gap(CARD_GAP)
                .child(col().w(0.).min_w(0.).grow(1.).child(left))
                .child(col().w(0.).min_w(0.).grow(1.).child(right)),
        );
    }
    rows
}

/// In Explore the first press picks the figure for Show runs, so its wash
/// stays visible even when the keyboard ring is hidden. Overview rows still
/// open immediately.
pub(super) fn pickable(
    item: El,
    pane: u64,
    label: String,
    pick: Option<spend::Pick>,
    ring: bool,
    p: &Palette,
) -> El {
    let Some(spend::Pick { target, selected }) = pick else {
        return item.role("label").label(label);
    };
    let explore = matches!(target.place, Place::Cell { .. } | Place::Column(_));
    let description = if explore && !selected {
        "Pick this figure. Press again to look closer."
    } else {
        "Look closer at this figure."
    };
    let ringed = selected && ring;
    let item = item
        .key(target_key(pane, &target))
        .role("button")
        .label(label)
        .description(description)
        .focusable(false)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .radius(5.)
        .border(1., if ringed { p.ink_3 } else { Color::TRANSPARENT })
        .border_layout()
        .hover_fill(p.sheet_3);
    let item = if ringed || (explore && selected) {
        item.fill(p.sheet_3)
    } else {
        item
    };
    item.on_press(move |s: &mut App, tx: &mut rune::Tx| {
        if !s.data.analytics.can_act_on_content() {
            return;
        }
        if explore {
            let held = &mut s.data.analytics;
            if held.tab != Tab::Explore || (held.picked.as_ref() == Some(&target)) != selected {
                return;
            }
            if selected {
                held.open_picked();
            } else {
                held.pick(target.clone());
            }
        } else {
            s.data.analytics.open(&target);
        }
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    })
}

fn card_heading(title: &str, detail: impl Into<String>, p: &Palette) -> El {
    row()
        .min_w(0.)
        .items_baseline()
        .justify_between()
        .gap(S8)
        .child(line(title, 13., SEMIBOLD, p.ink))
        .child(
            line(detail, 11., REGULAR, p.ink_3)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
}

fn list_notice(reason: &Notice<'_>, p: &Palette) -> El {
    line(reason.words(), 12.5, REGULAR, p.ink_3).pt(S24).wrap()
}

/// A known Fonso's avatar for a standalone analytics name. An id absent
/// from the fleet adds no mark and leaves the name on its own. The page has
/// nothing else of the Fonso, so it isn't built again at each of its steps.
pub(super) fn agent_face(s: &App, agent: Option<&str>, key: String) -> Option<El> {
    let (agent, mood) = s.face(agent?)?;
    let source = s.fleet_model().source;
    Some(
        crate::ui::avatar_for(s, agent, mood, source, 16.)
            .key(key)
            .a11y_hidden(),
    )
}

fn ranked_list(s: &App, pane: u64, model: spend::RankedList<'_>, ring: bool, p: &Palette) -> El {
    let grouping = model.grouping;
    let contents = match model.body {
        Err(reason) => list_notice(&reason, p),
        Ok(body) => col()
            .min_w(0.)
            .gap(S8)
            .children(body.rows.into_iter().map(|item| {
                let track = el().w_full().h(3.).radius(2.).fill(p.sheet_3).child(
                    el().w_frac(item.share)
                        .h_full()
                        .radius(2.)
                        .fill(p.analytics_series(item.series)),
                );
                let face = agent_face(
                    s,
                    item.agent.as_deref(),
                    format!(
                        "analytics-{pane}-ranked-avatar-{grouping:?}-{}",
                        item.agent.as_deref().unwrap_or("none")
                    ),
                );
                let content = col()
                    .min_w(0.)
                    .px(S4)
                    .py(S2)
                    .gap(3.)
                    .child(
                        row()
                            .min_w(0.)
                            .gap(S8)
                            .center_y()
                            .child(
                                row()
                                    .min_w(0.)
                                    .grow(1.)
                                    .shrink()
                                    .gap(S6)
                                    .center_y()
                                    .children(face)
                                    .child(
                                        line(item.name, 12., REGULAR, p.ink)
                                            .grow(1.)
                                            .shrink()
                                            .min_w(0.)
                                            .truncate(),
                                    ),
                            )
                            .child(line(item.value, 12., REGULAR, p.ink))
                            .child(row().w(34.).justify_end().child(line(
                                item.share_words,
                                11.,
                                REGULAR,
                                p.ink_3,
                            ))),
                    )
                    .child(track);
                pickable(content, pane, item.label, item.pick, ring, p)
            }))
            .children(body.more.map(|more| {
                row()
                    .key(format!("analytics-{pane}-more-{grouping:?}"))
                    .role("link")
                    .label(&more.words)
                    .focusable(false)
                    .cursor(Cursor::Pointer)
                    .px(S4)
                    .child(line(more.words, 11., REGULAR, p.analytics_more))
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                        if !s.data.analytics.can_act_on_content() {
                            return;
                        }
                        spend::More::open(more.dimensions, &mut s.data.analytics);
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                    })
            })),
    };
    surface(p)
        .w_full()
        .min_w(0.)
        .grow(1.)
        .padding(14.)
        .gap(S10)
        .child(card_heading(model.title, model.metric, p))
        .children(model.computers.map(|line| computers(line, p)))
        .child(contents)
}

fn changes(s: &App, pane: u64, model: spend::Changes<'_>, ring: bool, p: &Palette) -> El {
    let contents = match model.body {
        Err(reason) => list_notice(&reason, p),
        Ok(items) => col()
            .min_w(0.)
            .gap(S4)
            .children(items.into_iter().map(|item| {
                let face = agent_face(
                    s,
                    item.agent.as_deref(),
                    format!(
                        "analytics-{pane}-changes-avatar-{}",
                        item.agent.as_deref().unwrap_or("none")
                    ),
                );
                let content = row()
                    .min_w(0.)
                    .gap(S8)
                    .px(S4)
                    .py(3.)
                    .child(
                        row()
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .gap(S6)
                            .center_y()
                            .children(face)
                            .child(
                                line(item.name, 12., REGULAR, p.ink)
                                    .grow(1.)
                                    .shrink()
                                    .min_w(0.)
                                    .truncate(),
                            ),
                    )
                    .child(line(item.from_to, 11., REGULAR, p.ink_3))
                    .child(line(item.value, 12., SEMIBOLD, tone(item.tone, p)));
                pickable(content, pane, item.label, item.pick, ring, p)
            })),
    };
    surface(p)
        .w_full()
        .min_w(0.)
        .grow(1.)
        .padding(14.)
        .gap(S10)
        .child(card_heading(model.title, model.detail, p))
        .children(model.previous_computers.map(|line| computers(line, p)))
        .child(contents)
}

fn chart(
    s: &App,
    pane: u64,
    model: spend::Chart,
    hovered: Option<usize>,
    ring: bool,
    p: &Palette,
) -> El {
    let model_key = format!("analytics-{pane}-plot");
    let width = rune::memo::layout_size(&model_key).map_or(0., |[w, _]| w);
    let comparison = previous_line(&model.previous, width, p);
    let model_slots = model.slots;
    let plot = col()
        .grow(1.)
        .min_w(0.)
        .key(model_key)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .h(PLOT_H - 1.)
                .children(model_slots.iter().enumerate().map(|(i, slot)| {
                    let column = col().w(0.).grow(1.).h_full().min_w(0.).justify_end().px(S2);
                    if let Some(bar) = &slot.bar {
                        let column = column
                            .key(format!("analytics-{pane}-bar-{i}"))
                            .role("image")
                            .label(&bar.label)
                            .on_hover_change(move |s: &mut App, over, _| {
                                let slot = &mut s.panes.analytics.hovered_bar;
                                if over {
                                    *slot = Some((pane, i));
                                } else if *slot == Some((pane, i)) {
                                    *slot = None;
                                }
                            });
                        // Hold help open on pointer entry. Ordinary help would
                        // schedule a wake for the system's hover delay.
                        let column = if hovered == Some(i) {
                            column.help(&bar.tooltip).help_open(true)
                        } else {
                            column
                        };
                        column.child(
                            col()
                                .w_full()
                                .h_frac(bar.height)
                                .clip_corners([3., 3., 0., 0.])
                                .children(bar.segments.iter().map(|(series, height)| {
                                    el().w_full()
                                        .h_frac(*height)
                                        .fill(p.analytics_series(*series))
                                })),
                        )
                    } else {
                        column
                    }
                }))
                .children(comparison),
        )
        .child(el().w_full().h(1.).fill(p.rule));
    let scale = col()
        .w(AXIS_W)
        .h(PLOT_H)
        .pr(S6)
        .justify_between()
        .items_end()
        .children(model.scale.into_iter().enumerate().map(|(index, words)| {
            line(words, 10., REGULAR, p.ink_3)
                .nowrap()
                .key(format!("analytics-{pane}-scale-{index}"))
        }));
    let axis = row()
        .w_full()
        .min_w(0.)
        .pl(AXIS_W)
        .children(model_slots.into_iter().map(|slot| {
            row()
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .center()
                .child(line(slot.axis, 10., REGULAR, p.ink_3))
        }));
    let legend = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .pl(AXIS_W)
        .children(model.legend.into_iter().map(|item| {
            let entry = row()
                .gap(5.)
                .px(3.)
                .mr(8.)
                .center_y()
                .child(
                    el().size(8., 8.)
                        .radius(2.)
                        .fill(p.analytics_series(item.series)),
                )
                .child(line(&item.name, 11., REGULAR, p.ink_2));
            pickable(entry, pane, item.name, item.pick, ring, p)
        }))
        .children(
            model
                .previous_legend
                .map(|words| line(words, 11., REGULAR, p.ink_3)),
        );
    let header = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .child(line(model.title, 13., SEMIBOLD, p.ink))
        .child(line(model.split_prefix, 12., REGULAR, p.ink_3))
        .child(stepper(pane, "split", model.split, Shortcut::Split, p))
        .child(el().grow(1.).min_w(0.))
        .child(comparison_control(s, pane, model.compare, p));
    surface(p)
        .w_full()
        .min_w(0.)
        .padding(14.)
        .gap(S10)
        .child(header)
        .child(row().w_full().min_w(0.).h(PLOT_H).child(scale).child(plot))
        .child(axis)
        .child(legend)
}

/// Draws the outlined value and its key for a control that steps to the next choice.
pub(super) fn stepper(
    pane: u64,
    id: &str,
    model: spend::Stepper,
    shortcut: Shortcut,
    p: &Palette,
) -> El {
    let control = row()
        .key(format!("analytics-{pane}-{id}"))
        .role("button")
        .label(model.label)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .center_y()
        .h(26.)
        .gap(S6)
        .px(S8);
    crate::ui::field(control, p)
        .hover_fill(p.sheet_2)
        .child(line(model.value, 12., SEMIBOLD, p.ink))
        .child(small_mark(model.key, 4., 3., p))
        .on_press(move |s: &mut App, tx: &mut rune::Tx| change(s, pane, tx, shortcut))
}

fn comparison_control(s: &App, pane: u64, model: spend::CompareSwitch, p: &Palette) -> El {
    let knob = row()
        .w(26.)
        .h(15.)
        .padding(S2)
        .radius(8.)
        .fill(if model.on { p.ink_2 } else { p.rule_2 })
        .child(el().size(11., 11.).radius(6.).fill(p.sheet));
    let knob = if model.on { knob.justify_end() } else { knob };
    let key = format!("analytics-{pane}-compare");
    let label = match model.why_not {
        Some(why) => format!("{}. {why}", model.words),
        None => model.words.into(),
    };
    let control = row()
        .role("switch")
        .label(label)
        .focusable(false)
        .focus_selected(model.on)
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(7.)
        .child(knob)
        .child(line(model.words, 12., REGULAR, p.ink_2))
        .child(small_mark(model.key, 4., 3., p))
        .on_press(move |s: &mut App, tx: &mut rune::Tx| change(s, pane, tx, Shortcut::Compare));
    match model.why_not {
        Some(why) => immediate_help(control, s, key, why.into()),
        None => control.key(key),
    }
}

fn previous_line(points: &[(f32, f32)], width: f32, p: &Palette) -> Option<El> {
    if width <= 0. || points.len() < 2 {
        return None;
    }
    let mut shape = Shape::new();
    for pair in points.windows(2) {
        let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
        let (x, y) = (x0 * width, y0 * (PLOT_H - 1.));
        let (dx, dy) = (x1 * width - x, y1 * (PLOT_H - 1.) - y);
        let length = dx.hypot(dy);
        let mut t = 0.;
        // Dashes have the same lengths in points at every window size.
        while t < length {
            let u = (t + 4.).min(length);
            shape = shape.stroke_with(
                [
                    [x + dx * t / length, y + dy * t / length],
                    [x + dx * u / length, y + dy * u / length],
                ],
                false,
                1.25,
                LineCap::Butt,
                p.ink_3,
            );
            t += 7.;
        }
    }
    Some(canvas(shape).absolute(0., 0.).size(width, PLOT_H - 1.))
}
