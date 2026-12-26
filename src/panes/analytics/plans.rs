//! The fee table and quota plots, drawn from core's words and points.

use alfonso_core::analytics::{self as rules, PlanRow, PlanTable, QuotaPlot, spend::Series};
use rune::{Color, El, LineCap, Shape, Tx, canvas, col, el, row};

use super::{GUTTER, at, immediate_help, line, overview, read_notice, room};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{META, S4, S6, S8, S10, S12};
use crate::{
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

/// The fixed table columns after the plan name: fee, both multiples and trend.
const PLAN_WIDTHS: [f32; 4] = [110., 150., 180., 140.];
/// How far a limit's line is set in under its plan's name.
const LIMIT_INSET: f32 = 14.;
/// The plot and its percentage scale share a height.
const PLOT_H: f32 = 120.;
/// Room next to the plot for percentage labels.
const AXIS_W: f32 = 34.;

/// Draws the independent plan and quota answers, so a refusal in one cannot hide the other.
pub(super) fn body(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let held = &s.data.analytics;
    let names = alfonso_core::panes::quotas::account_names(&s.data.quotas);
    let plans = match rules::plan_table(held, s.sample(), &s.data.model_names) {
        Ok(table) => fee_table(s, pane, table),
        Err(reason) => read_notice(s, pane, &reason),
    };
    let today = at(s).date_naive();
    let note = held.plan_range_note(today);
    let plans = if note.is_some() || held.can_show_newest(today) {
        let newest = note.is_none();
        let words = if newest {
            rules::PLAN_SHOW_NEWEST
        } else {
            rules::PLAN_SHOW_WHOLE
        };
        let action = action::button(p, words, Weight::Plain, Size::Compact, true)
            .on_press(move |s: &mut App, tx: &mut Tx| change_span(s, pane, newest, tx))
            .key(format!("analytics-{pane}-plan-span"));
        if let Some(note) = note {
            col()
                .gap(S6)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .center_y()
                        .gap(S8)
                        .flex_wrap()
                        .child(line(note, 11.5, REGULAR, p.ink_3).min_w(0.).shrink().wrap())
                        .child(action),
                )
                .child(plans)
        } else {
            col().gap(S6).child(plans).child(row().child(action))
        }
    } else {
        plans
    };
    let quotas = match rules::quota_plots(held, s.sample(), &names, &s.data.machines(), s.zone()) {
        Ok(model) => {
            let grid = format!("analytics-{pane}-quota-grid");
            // The grid measures the space inside the scroll view and gutter;
            // the pane's width is only an estimate before its first layout.
            let inner = rune::memo::layout_size(&grid).map_or_else(
                || room(pane).map_or(0., |[w, _]| w - 2. * GUTTER),
                |[w, _]| w,
            );
            // Round down to a whole point so flex wrapping cannot push a
            // card onto the next line because of fractional layout widths.
            let card_w = rules::quota_card_width(inner).floor();
            col()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .center_y()
                        .gap(S8)
                        .child(line(model.title, 13., SEMIBOLD, p.ink))
                        .children(model.stale.map(|words| {
                            line(words, 11.5, REGULAR, p.ink_3)
                                .shrink()
                                .min_w(0.)
                                .wrap()
                        })),
                )
                .child(
                    row()
                        .key(grid)
                        .w_full()
                        .min_w(0.)
                        .flex_wrap()
                        .gap(rules::QUOTA_CARD_GAP)
                        .children(
                            model
                                .plots
                                .into_iter()
                                .enumerate()
                                .map(|(i, chart)| quota_card(pane, i, chart, card_w, p)),
                        ),
                )
                .children(
                    model
                        .since
                        .map(|words| line(words, 11.5, REGULAR, p.ink_3).wrap()),
                )
        }
        Err(reason) => read_notice(s, pane, &reason),
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(18.)
        .child(plans)
        .children(
            rules::quota_computers(held, &s.data.machines())
                .map(|line| overview::computers(line, p)),
        )
        .child(quotas)
}

pub(super) fn change_span(s: &mut App, pane: u64, newest: bool, tx: &mut Tx) {
    let today = at(s).date_naive();
    if newest {
        s.data.analytics.show_newest(today);
    } else {
        s.data.analytics.show_whole();
    }
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Draws the plan fee table with the same column widths for headings and figures.
fn fee_table(s: &App, pane: u64, model: PlanTable) -> El {
    let p = &s.palette;
    let [plan, fee, multiple, quota, trend] = model.columns;
    let header = row()
        .center_y()
        .gap(S12)
        .pb(S6)
        // The fixed columns can squeeze the first almost flat; the heading
        // then breaks by character.
        .child(
            line(plan, 11., REGULAR, p.ink_3)
                .grow(1.)
                .min_w(1.)
                .wrap_anywhere(),
        )
        .children(
            [fee, multiple, quota, trend]
                .into_iter()
                .zip(PLAN_WIDTHS)
                .map(|(word, width)| line(word, 11., REGULAR, p.ink_3).w(width)),
        );
    overview::surface(p)
        .w_full()
        .min_w(0.)
        .padding(14.)
        .gap(S4)
        .child(
            row()
                .justify_between()
                .pb(S8)
                .child(line(model.title, 13., SEMIBOLD, p.ink))
                .child(line(model.period, 11., REGULAR, p.ink_3)),
        )
        .children(
            model
                .scope_note
                .map(|words| rune::text(words).font(META).color(p.ink_2).wrap()),
        )
        .child(col().child(header).child(rule(p)))
        .children({
            // A rule closes each plan, under its last line: a plan and its
            // limits read as one block.
            let ends: Vec<bool> = (0..model.rows.len())
                .map(|i| model.rows.get(i + 1).is_none_or(|next| !next.limit))
                .collect();
            model
                .rows
                .into_iter()
                .zip(ends)
                .enumerate()
                .map(|(i, (plan, ends))| {
                    col()
                        .child(plan_row(s, pane, i, plan))
                        .children(ends.then(|| rule(p)))
                })
                .collect::<Vec<_>>()
        })
        .child(line(model.explanation, 11., REGULAR, p.ink_3).pt(S6).wrap())
}

/// Gives each plan its fee, multiples, explanation on hover and daily trend.
/// A plan with several limits is a line with its name and fee, then a line
/// set in under it for each limit, with that limit's figures.
fn plan_row(s: &App, pane: u64, index: usize, model: PlanRow) -> El {
    let p = &s.palette;
    let [fee_w, multiple_w, quota_w, trend_w] = PLAN_WIDTHS;
    let title = if model.limit {
        line(model.title, 12.5, REGULAR, p.ink_2).pl(LIMIT_INSET)
    } else {
        line(model.title, 12.5, SEMIBOLD, p.ink)
    };
    let title = title.grow(1.).truncate();
    // A limit that counts some of its models names them all on hover.
    let title = match model.title_whole {
        Some(words) => immediate_help(
            title,
            s,
            format!("analytics-{pane}-plan-models-{index}"),
            words,
        ),
        None => title,
    };
    // A limit's line sits closer to its plan than one plan to the next.
    let (above, below) = match (model.limit, model.figures) {
        (true, _) => (2., 6.),
        (false, false) => (8., 4.),
        (false, true) => (8., 8.),
    };
    if !model.figures {
        // The plan's own line when its limits follow: its name and fee.
        return row()
            .key(format!("analytics-{pane}-plan-{index}"))
            .role("row")
            .label(model.label)
            .center_y()
            .gap(S12)
            .pt(above)
            .pb(below)
            .child(title)
            .child(line(model.fee, 12.5, REGULAR, p.ink).w(fee_w))
            .child(el().w(multiple_w))
            .child(el().w(quota_w))
            .child(el().size(trend_w, 22.));
    }
    let quota = row().w(quota_w).child(
        line(
            model.quota_multiple,
            12.,
            REGULAR,
            if model.quota_known { p.ink } else { p.ink_3 },
        )
        .w_full()
        .truncate(),
    );
    let quota = match model.tooltip {
        Some(words) => immediate_help(
            quota,
            s,
            format!("analytics-{pane}-plan-quota-{index}"),
            words,
        ),
        None => quota,
    };
    let mut trend = Shape::new();
    for run in model.trend {
        trend = stroke(
            trend,
            run.into_iter().map(|(x, y)| [x * trend_w, y * 22.]),
            1.25,
            p.ink_3,
        );
    }
    row()
        .key(format!("analytics-{pane}-plan-{index}"))
        .role("row")
        .label(model.label)
        .center_y()
        .gap(S12)
        .pt(above)
        .pb(below)
        .child(title)
        .child(line(model.fee, 12.5, REGULAR, p.ink).w(fee_w))
        .child(
            row()
                .w(multiple_w)
                .center_y()
                .gap(S6)
                .child(line(model.fee_multiple, 12.5, SEMIBOLD, p.ink))
                .children(
                    model
                        .mark
                        .map(|words| overview::small_mark(words, 5., 4., p)),
                ),
        )
        .child(quota)
        .child(canvas(trend).size(trend_w, 22.))
}

/// The quota card's title, scale, time axis and legend surround the reading curves.
fn quota_card(pane: u64, index: usize, chart: QuotaPlot, width: f32, p: &Palette) -> El {
    let key = format!("analytics-{pane}-quota-plot-{index}");
    let plot_w = rune::memo::layout_size(&key).map_or(0., |[w, _]| w);
    let plot = quota_curves(&chart, plot_w, p);
    let legend_item = |(i, line_model): (_, rules::QuotaPlotLine)| {
        row()
            .w(0.)
            .min_w(0.)
            .grow(1.)
            .gap(5.)
            .center_y()
            .child(
                el().size(8., 8.)
                    .radius(2.)
                    .fill(p.analytics_series(Series::Named(i))),
            )
            .child(
                line(line_model.account, 11., REGULAR, p.ink_2)
                    .shrink()
                    .min_w(0.)
                    .wrap(),
            )
            .children(
                line_model
                    .last
                    .map(|last| line(last, 11., REGULAR, p.ink_3)),
            )
    };
    let mut legend = col().gap(3.);
    let mut accounts = chart.lines.into_iter().enumerate().map(legend_item);
    while let Some(first) = accounts.next() {
        legend = legend.child(
            row()
                .gap(S10)
                .child(first)
                .child(accounts.next().unwrap_or_else(|| el().w(0.).grow(1.))),
        );
    }
    let scale = col()
        .w(AXIS_W)
        .h(PLOT_H)
        .pr(S6)
        .justify_between()
        .items_end()
        .children(chart.scale.map(|words| line(words, 10., REGULAR, p.ink_3)));
    overview::surface(p)
        .key(format!("analytics-{pane}-quota-chart-{index}"))
        .role("group")
        .label(chart.label)
        .w(width)
        .padding(S12)
        .gap(S8)
        .child(
            row()
                .justify_between()
                .gap(S8)
                .child(
                    line(chart.title, 12.5, SEMIBOLD, p.ink)
                        .shrink()
                        .min_w(0.)
                        .truncate(),
                )
                .child(line(chart.accounts, 11., REGULAR, p.ink_3)),
        )
        .child(
            row()
                .h(PLOT_H)
                .child(scale)
                .child(el().key(key).grow(1.).min_w(0.).h_full().child(plot)),
        )
        .child(
            row()
                .pl(AXIS_W)
                .justify_between()
                .children(chart.axis.map(|words| line(words, 10., REGULAR, p.ink_3))),
        )
        .child(legend)
}

/// Draws grid lines first, then resets and each unbroken run of readings.
fn quota_curves(chart: &QuotaPlot, width: f32, p: &Palette) -> El {
    let mut picture = Shape::new();
    if width > 0. {
        for share in chart.grid {
            let y = PLOT_H * (1. - share);
            picture = stroke(picture, [[0., y], [width, y]], 1., p.rule);
        }
        for &(index, share) in &chart.resets {
            let colour = p.analytics_series(Series::Named(index)).alpha(0.7);
            let x = width * share;
            for y in (0..PLOT_H as usize).step_by(6).map(|y| y as f32) {
                picture = stroke(picture, [[x, y], [x, (y + 3.).min(PLOT_H)]], 1., colour);
            }
        }
        for (i, reading) in chart.lines.iter().enumerate() {
            let colour = p.analytics_series(Series::Named(i));
            for run in &reading.runs {
                let points = run.iter().map(|&(x, y)| [width * x, PLOT_H * (1. - y)]);
                // One isolated reading still occupies a short mark, not a line to another bucket.
                if let [point] = run.as_slice() {
                    let x = width * point.0;
                    let y = PLOT_H * (1. - point.1);
                    picture = stroke(picture, [[x, y], [x + 2., y]], 1.5, colour);
                } else {
                    picture = stroke(picture, points, 1.5, colour);
                }
            }
        }
    }
    canvas(picture).absolute(0., 0.).size(width, PLOT_H)
}

/// Adds one continuous Rune stroke, leaving separate runs disconnected.
fn stroke(
    shape: Shape,
    points: impl IntoIterator<Item = [f32; 2]>,
    width: f32,
    colour: Color,
) -> Shape {
    shape.stroke_with(
        points.into_iter().collect::<Vec<_>>(),
        false,
        width,
        LineCap::Butt,
        colour,
    )
}

/// Draws the rule under a table heading or plan row.
fn rule(p: &Palette) -> El {
    el().w_full().h(1.).fill(p.rule)
}
