//! The plot and its footer. The plot's marks are elements, so each column can own a press and help text.

use super::*;
use crate::ui::scale::S6;
use alfonso_core::panes::cache::{ChartLayout, LegendMark, Scale};
use alfonso_core::panes::newest::Conversation;

const AXIS_W: f32 = 40.;
const AXIS_GAP: f32 = 8.;
const PLOT_PAD: f32 = 4.;
const HEADROOM: f32 = 10.;
const DOT_ROOM: f32 = 10.;
const REDUCED_LINE: f32 = 2.;
const FIGURES_IN: f32 = AXIS_W + AXIS_GAP + PLOT_PAD;
const TIME_H: f32 = 18.;
const CHART_GAP: f32 = 12.;
const LEGEND_LINE: f32 = 20.;
const LEGEND_GAP: f32 = 16.;

/// Measure the text in Rune's own font before using it to decide which items fit.
/// The first frame uses an estimate; the measurement read schedules another frame.
#[derive(Default)]
pub(super) struct Measures {
    nodes: Vec<El>,
}

impl Measures {
    pub(super) fn text(&mut self, pane: u64, words: &str, size: f32, weight: f32) -> f32 {
        let key = format!("cache-{pane}-measure-{}", self.nodes.len());
        let width = rune::memo::layout_size(&key)
            .map_or(words.chars().count() as f32 * size * 0.53, |size| size[0]);
        self.nodes.push(
            label(words, size, weight, Color::TRANSPARENT)
                .key(key)
                .w_fit()
                .self_start(),
        );
        width
    }

    fn draw(self) -> El {
        col()
            .absolute(0., 0.)
            .w_fit()
            .a11y_hidden()
            .opacity(0.)
            .children(self.nodes)
    }
}

fn legend(v: &View, marks: &[(LegendMark, String)]) -> El {
    row()
        .key(format!("cache-{}-legend", v.pane))
        .justify_end()
        .flex_wrap()
        .gaps(0., LEGEND_GAP)
        .children(marks.iter().map(|(mark, words)| {
            let (w, h, color) = match mark {
                LegendMark::Cached => (9., 9., v.bars.cached),
                LegendMark::Uncached => (9., 9., v.bars.new),
                LegendMark::Part => (9., 9., v.bars.part),
                LegendMark::Bust => (9., 9., v.bars.bad),
                LegendMark::Reduced => (2., 11., v.bars.reduced),
                LegendMark::Threshold => (14., 1., v.p.warn),
            };
            row()
                .h(LEGEND_LINE)
                .center_y()
                .gap(S6)
                .child(el().size(w, h).radius(2.).fill(color))
                .child(line(words, 11.5, LEGEND_LINE, REGULAR, v.p.ink_2))
        }))
}

/// A dashed line one point high across its parent, two points on and one
/// off. Rune dashes a border, not
/// a line, and draws nothing for a box without area, so this is the top edge
/// of a taller box seen through a slot one point high.
fn dashed(colour: Color) -> El {
    el().h(1.).clip_soft(0.).child(
        el().h(8.)
            .pin(Some(0.), Some(0.), Some(0.), None)
            .border(1., colour)
            .border_layout()
            .border_dash(2., 1.),
    )
}

#[derive(Clone, Copy)]
struct Bars {
    first: usize,
    each: f32,
    gap: f32,
    plot: f32,
    scale: Scale,
}

fn chart(v: &View, bars: Bars, show_time: bool, help: Option<u64>) -> El {
    let Bars {
        first,
        each,
        gap,
        plot,
        scale,
    } = bars;
    let p = v.p;
    let visible = &v.steps[first..];
    let room = (plot - HEADROOM).max(4.);
    let height = DOT_ROOM + plot;
    let tint = v.tint;
    let pane = v.pane;
    let columns = visible.iter().enumerate().map(|(i, step)| {
        let at = first + i;
        let mark = rules::bar_mark(v.steps, at, room, scale);
        let top_color = match mark.fare {
            Fared::Bust => v.bars.bad,
            Fared::Part => v.bars.part,
            _ => v.bars.new,
        };
        let mut bar = stacked_bar(
            mark.height,
            mark.cached_height,
            1.5,
            top_color,
            v.bars.cached,
        )
        .key(format!("cache-{pane}-bar-{}", step.number));
        if v.ring == Some(step.number) {
            // A transparent border would eat the cached fill at the narrowest zoom.
            bar = bar.border(1., tint).border_layout();
        }
        let column = col()
            .size(each, height)
            .child(row().h(DOT_ROOM).center().clip_soft(0.).children(
                (mark.fare == Fared::Bust).then(|| el().size(5., 5.).radius(2.5).fill(v.bars.bad)),
            ))
            .child(el().grow(1.).min_h(0.))
            .child(bar)
            .children(mark.reduced.map(|_| {
                let line = REDUCED_LINE.min(each);
                el().w(line)
                    .pin(Some((each - line) / 2.), Some(DOT_ROOM), None, Some(0.))
                    .fill(v.bars.reduced)
            }));
        let number = step.number;
        v.step_control(at, column, true, help == Some(number))
            .on_hover_change(move |s: &mut App, over, tx| hover_bar(s, pane, number, over, tx))
    });
    let frame = el()
        .pin(Some(0.), Some(DOT_ROOM), Some(0.), Some(0.))
        .radius(6.)
        .border(1., p.rule)
        .border_layout()
        .fill(p.sheet_2)
        .child(
            el().pin(Some(PLOT_PAD), Some(HEADROOM), Some(PLOT_PAD), Some(0.))
                .children([0.25, 0.5, 0.75].map(|share| {
                    el().h(1.)
                        .fill(p.rule)
                        .pin(Some(0.), None, Some(0.), Some(room * share))
                }))
                // Where a prompt would fill the whole window, when the bars
                // are measured against it.
                .children(matches!(scale, Scale::Window(_)).then(|| {
                    dashed(p.ink_3).key(format!("cache-{pane}-window")).pin(
                        Some(0.),
                        None,
                        Some(0.),
                        Some(room),
                    )
                })),
        );
    // Magic Context's threshold goes over the bars, so it shows which of
    // them pass it.
    let threshold = rules::threshold_at(scale, v.window.threshold).map(|share| {
        dashed(p.warn).key(format!("cache-{pane}-threshold")).pin(
            Some(PLOT_PAD),
            None,
            Some(PLOT_PAD),
            Some(room * share),
        )
    });
    let plot = el()
        .key(format!("cache-{pane}-plot"))
        .on_hover_change(move |s: &mut App, over, tx| {
            if !over {
                leave_chart(s, tx.window_key(), pane);
            }
        })
        .grow(1.)
        .min_w(0.)
        .h(height)
        .child(frame)
        .child(
            row()
                .pin(Some(PLOT_PAD), Some(0.), Some(PLOT_PAD), Some(0.))
                .items_end()
                .justify_end()
                .gap(gap)
                .clip_soft(0.)
                .children(columns),
        )
        .children(threshold)
        .on_wheel(move |s: &mut App, ev, tx| {
            // Sideways, also a wheel turned with Shift held, goes back in
            // time and forth again.
            if ev.dx.abs() > ev.dy.abs() {
                sideways(s, tx, pane, ev.dx);
                return true;
            }
            if ev.dy == 0. {
                return false;
            }
            s.windows
                .get_mut(tx.window_key())
                .panes
                .cache
                .panes
                .get_mut()
                .entry(pane)
                .or_default()
                .zoom
                .change(ev.dy > 0.);
            true
        });
    let axis = el()
        .size(AXIS_W, height)
        .children(rules::axis_labels(scale).map(|(value, share)| {
            line(value, 10.5, 12., REGULAR, p.ink_3).h(12.).pin(
                None,
                None,
                Some(0.),
                Some(room * share - 6.),
            )
        }));
    col()
        .children(show_time.then(|| {
            let [older, newer] = rules::time_range(visible, v.now);
            row()
                .h(TIME_H)
                .pl(AXIS_W + AXIS_GAP)
                .justify_between()
                .center_y()
                .child(label(older, 10.5, REGULAR, p.ink_3))
                .child(label(newer, 10.5, REGULAR, p.ink_3))
        }))
        .child(row().items_start().gap(AXIS_GAP).child(axis).child(plot))
}

/// Adds to the older ones of `steps`, the first of which is at `from`, why
/// Magic Context rebuilt the view that lost their prefix. The newest ones
/// have it already, and it isn't asked about a quick session.
fn explain(s: &InWindow, v: &View, from: usize, steps: &mut [Step]) {
    if v.subject != Subject::Alfonso {
        return;
    }
    let views: Vec<_> = (from..from + steps.len())
        .map(|at| v.ledger.older_view(at))
        .collect();
    let asked: Vec<_> = views.iter().flatten().cloned().collect();
    if asked.is_empty() {
        return;
    }
    let reasons = s.data.cache_reasons(&asked);
    for (step, view) in steps.iter_mut().zip(views) {
        if let Some(reason) = view.and_then(|view| reasons.get(&view)) {
            *step = step.clone().with_reason(Some(reason));
        }
    }
}

/// Moves the chart of pane `pane` sideways by `points`, and the table with it.
fn sideways(s: &mut App, tx: &mut Tx, pane: u64, points: f32) {
    let which = tx.window_key();
    let mut top = None;
    scrolled(s, which, pane, |sight, _, _| {
        sight.by_hand(false);
        false
    });
    let pitch = Shown::peek(&s.windows.get(which).panes.cache)
        .panes
        .borrow()
        .get(&pane)
        .map_or(1., |cache| cache.pitch);
    scrolled(s, which, pane, |sight, ledger, rows| {
        let (row, moved) = sight.sideways(ledger, rows, points, pitch);
        top = row.map(|row| table::row_key(ledger, rows, row));
        moved
    });
    if let Some(row) = top {
        tx.scroll_key_to(table::row_path(pane, &row), 0.);
    }
}

pub(super) fn full(s: &InWindow, v: View, cache: &mut PaneState, w: f32, h: f32) -> El {
    let width = (w - 2. * GUTTER).max(0.);
    let plot_width = rune::memo::layout_size(&format!("cache-{}-plot", v.pane))
        .map_or(width - AXIS_W - AXIS_GAP, |size| size[0]);
    let ledger = v.ledger;
    let across = plot_width - 2. * PLOT_PAD;
    let (hidden, each, gap) = cache.zoom.fit(ledger.len(), across, 2.);
    cache.sight.room = cache.zoom.room(across, 2.);
    cache.pitch = each + gap;
    // Read so that scrolling the table draws this pane again.
    let _ = *cache.moves;
    cache.folds.follow_pick(ledger, v.picked);
    let rows = Rows::new(ledger, &cache.folds.opened);
    if *cache.rows != rows {
        cache.rows = Rc::new(rows);
    }
    let shown = cache.sight.chart_of(ledger, ledger.len() - hidden);
    let from = shown.start.saturating_sub(1);
    let first = shown.start - from;
    let mut steps = ledger.steps(from..shown.end);
    explain(s, &v, from, &mut steps);
    let v = View { steps: &steps, ..v };
    let moved_back = cache.sight.chart_moved_back();
    let noun = v.subject.noun();
    let range = rules::range_words(&steps[first..], moved_back, noun, v.zone);
    let figures = rules::totals(&steps[first..]).figures(range);
    let scale = Scale::of(&v.steps[first..], v.window.tokens);
    let marks = rules::legend_labels(v.steps, first, scale, v.window.threshold);
    let mut measures = Measures::default();
    let mut measure = |words: &str, size, weight| measures.text(v.pane, words, size, weight);
    // The footer keeps its height whichever steps are in sight, so that the
    // table under it stands still while the chart moves.
    let widths: Vec<f32> = rules::legend_reserve(scale, v.window.threshold)
        .iter()
        .map(|words| 20. + measure(words, 11.5, REGULAR))
        .collect();
    let figures_width = measure("≈100.0%", HIT_SIZE, SEMIBOLD)
        + measure("0000", HIT_SIZE, SEMIBOLD)
        + measure(Figures::MEASURE_LABELS, 11.5, REGULAR)
        + measure(&rules::widest_range(shown.len(), noun), 11.5, REGULAR)
        + 2. * 4.
        + 2. * 16.;
    let plan = rules::footer_plan(
        width,
        &widths,
        FIGURES_IN + figures_width,
        FIGURES_IN,
        LEGEND_GAP,
        FIGURES_H,
        LEGEND_LINE,
    );
    let layout = ChartLayout::new(
        h - HEAD - END,
        plan.height,
        FIGURES_H,
        TIME_H,
        DOT_ROOM + CHART_GAP,
        table::MIN_HEIGHT,
    );
    cache.has_table = layout.table;
    if !layout.table {
        cache.sight.no_table();
    }
    let figures = totals_line(figures, true, width - FIGURES_IN, v.p);
    let footer = col()
        .h(CHART_GAP + layout.footer)
        .w_full()
        .pt(CHART_GAP)
        .pl(FIGURES_IN)
        .child(
            row()
                .justify_between()
                .center_y()
                .gap(LEGEND_GAP)
                .child(figures.min_w(0.).shrink())
                .children((layout.legend && plan.beside).then(|| legend(&v, &marks))),
        )
        .children((layout.legend && !plan.beside).then(|| legend(&v, &marks)));
    let bars = Bars {
        first,
        each,
        gap,
        plot: layout.plot,
        scale,
    };
    let table = layout.table.then(|| {
        table::draw(s, &v, width, cache, &mut measures).key(format!("cache-{}-table", v.pane))
    });
    let newest = cache.sight.moved_back().then(|| {
        let (pane, key) = (v.pane, v.key.to_owned());
        crate::panes::newest::draw(
            v.p,
            format!("cache-newest-{pane}"),
            table::list_key(pane, v.key),
            (Conversation::Requests, 0.),
            move |s, tx| {
                let own = &mut s.windows.get_mut(tx.window_key()).panes.cache;
                to_newest(own, pane, &key, tx);
            },
        )
    });
    // Over the table's end, as over a chat's, or over the chart alone.
    let (over_chart, over_table) = if layout.table {
        (None, newest)
    } else {
        (newest, None)
    };
    if cache.wants_older() {
        s.wake_for_poll();
    }
    col()
        .key(format!("cache-{}-full", v.pane))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(GUTTER)
        .pb(END)
        .child(
            col()
                .h(layout.block)
                .child(chart(&v, bars, layout.time, cache.help.bar()).children(over_chart))
                .child(footer),
        )
        .children(table.map(|table| table.children(over_table)))
        .child(measures.draw().key(format!("cache-{}-measures", v.pane)))
}
