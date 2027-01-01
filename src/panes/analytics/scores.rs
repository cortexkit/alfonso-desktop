//! Who scored whose delivered work, with each pair's counts and spread.

use std::{borrow::Cow, rc::Rc};

use alfonso_core::{
    analytics::scores::{self, Difficulty},
    clock::Zone,
    wire::score_report::{Model, Report, Row},
};
use chrono::DateTime;
use rune::{Cursor, El, GrowthSpec, Tx, col, el, row, text};
use rune_kit::{ControlSize, RangeHandle, RangeSlider};

use super::{GUTTER, line, overview, read_notice, room};
use crate::ui::scale::{CLEAR, RANGE_SLIDER_WIDTH, S2, S4, S6, S8, S10, S12, TEXT};
use crate::{
    palette::Palette,
    state::App,
    ui::{
        REGULAR, SEMIBOLD,
        kit::{Choice, choice},
    },
};

const TABLE_INSET: f32 = 14.;
const COLUMN_GAP: f32 = 12.;
const WORKER_INSET: f32 = 14.;
const WORKER_ROOM: f32 = 100.;
const SPREAD: f32 = 200.;
pub(super) const RESULTS_GAP: f32 = 14.;

#[derive(Clone, Copy)]
struct Columns {
    count: f32,
    rejected: Option<f32>,
    low_high: bool,
    spread: bool,
}

impl Columns {
    fn fit(width: f32, report: &Report) -> Self {
        // Give unusually long counts more room without shrinking the other figures.
        let digits = |n: u64| n.checked_ilog10().unwrap_or(0) + 1;
        let largest = |get: fn(&Row) -> u64| {
            report.rows.iter().map(get).map(digits).max().unwrap_or(1) as f32 * 8.
        };
        let count = 70_f32.max(largest(|r| r.count));
        let rejected = 76_f32.max(largest(|r| r.rejected));
        let scores_and_median = WORKER_ROOM + count + 62. + 2. * COLUMN_GAP;
        let with_rejected = scores_and_median + rejected + COLUMN_GAP;
        let with_bounds = with_rejected + 2. * (52. + COLUMN_GAP);
        Self {
            count,
            rejected: (width >= with_rejected).then_some(rejected),
            low_high: width >= with_bounds,
            spread: width >= with_bounds + SPREAD + COLUMN_GAP,
        }
    }
}

pub(super) fn controls(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let held = &s.data.analytics;
    let split = held.split_score_effort;
    let effort = row()
        .center_y()
        .gap(S10)
        .child(line("Effort", 12., REGULAR, p.ink_3))
        .child(choice(
            s,
            format!("analytics-{pane}-scores-effort"),
            "Effort",
            &[Choice::text("Together"), Choice::text("Split")],
            usize::from(split),
            |s, pick, _| {
                let split = pick == 1;
                if s.data.analytics.split_score_effort != split {
                    s.data.analytics.split_score_effort = split;
                }
            },
        ));
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .flex_wrap()
        .gap(S10 + S10)
        .child(effort)
        .child(difficulty(s, pane))
}

pub(super) fn body(s: &App, pane: u64, now: DateTime<Zone>) -> El {
    let p = &s.palette;
    let held = crate::shown::Shown::peek(&s.data.analytics);
    let split = held.drawn_selection().split_score_effort;
    let view = held.score_view(now);
    let content = match view.table {
        Ok(report) => table(s, pane, report, split),
        Err(reason) => read_notice(s, pane, &reason),
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .children(view.stale.map(|reason| {
            text(format!(
                "Showing the last read. The latest failed: {reason}"
            ))
            .font(TEXT)
            .color(p.ink_3)
            .min_w(0.)
            .wrap()
        }))
        .child(content)
        .children(
            scores::difficulty_note(view.excluded_for_difficulty)
                .map(|note| super::figure_note(note, p.ink_3)),
        )
}

fn difficulty_key(pane: u64) -> String {
    format!("analytics-{pane}-scores-iq")
}

fn difficulty_handle_keys(pane: u64) -> [String; 2] {
    let key = difficulty_key(pane);
    [format!("{key}-low"), format!("{key}-high")]
}

pub(super) fn difficulty_has_focus(pane: u64, tx: &Tx) -> bool {
    tx.focused().is_some_and(|current| {
        difficulty_handle_keys(pane)
            .iter()
            .any(|key| key == current)
    })
}

/// Visits the handles before handing Tab back to the window's pane traversal.
pub(super) fn focus_next(pane: u64, reverse: bool, tx: &mut Tx) -> bool {
    let [low, high] = difficulty_handle_keys(pane);
    let order = [crate::holder::pane_key(pane), low, high];
    let Some(at) = tx
        .focused()
        .and_then(|current| order.iter().position(|key| key == current))
    else {
        return false;
    };
    let next = if reverse {
        at.checked_sub(1).and_then(|i| order.get(i))
    } else {
        order.get(at + 1)
    };
    let Some(next) = next else {
        return false;
    };
    if next != &order[0] {
        tx.scroll_into_view_in(super::scroll_key(pane), next.clone());
    }
    crate::ui::focus(tx, next.clone());
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct DifficultyPreview {
    pane: u64,
    from: Difficulty,
    to: Difficulty,
}

fn difficulty(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let committed = s.data.analytics.score_difficulty();
    let shown = s
        .panes
        .analytics
        .difficulty_preview
        .filter(|preview| preview.pane == pane && preview.from == committed)
        .map_or(committed, |preview| preview.to);
    let [low, high] = shown.bounds();
    let words = if shown.narrowed() {
        format!("{low}–{high}")
    } else {
        "Any".into()
    };
    let slider = RangeSlider::new(difficulty_key(pane), low.into(), high.into())
        .range(0. ..=100.)
        .step(5.)
        .label("Difficulty")
        .hide_label()
        .low_label("Lowest difficulty")
        .high_label("Highest difficulty")
        .low_value_text(low.to_string())
        .high_value_text(high.to_string())
        .control_size(ControlSize::Small)
        .width(RANGE_SLIDER_WIDTH)
        .fill()
        .on_change(move |s: &mut App, handle, value, done| {
            change_difficulty(s, pane, handle, value, done)
        })
        .on_cancel(move |s: &mut App| clear_difficulty_preview(s, pane))
        .build(&s.kit)
        // Both halves of the track take drags. Rune's press cursor only covers press handlers.
        .cursor(Cursor::Pointer);
    row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(CLEAR + S2)
        .child(text("Difficulty").font(TEXT).color(p.ink_3))
        .child(el().w(RANGE_SLIDER_WIDTH).min_w(0.).shrink().child(slider))
        .child(text(words).font(TEXT).color(p.ink_2))
}

fn clear_difficulty_preview(s: &mut App, pane: u64) {
    if s.panes
        .analytics
        .difficulty_preview
        .is_some_and(|preview| preview.pane == pane)
    {
        s.panes.analytics.difficulty_preview = None;
    }
}

fn change_difficulty(s: &mut App, pane: u64, handle: RangeHandle, value: f32, done: bool) {
    let from = s.data.analytics.score_difficulty();
    let [mut low, mut high] = from.bounds();
    match handle {
        RangeHandle::Low => low = value as u8,
        RangeHandle::High => high = value as u8,
    }
    let to = Difficulty::new(low, high).unwrap_or(from);
    if done {
        clear_difficulty_preview(s, pane);
        if from != to {
            s.data.analytics.set_score_difficulty(to);
        }
    } else {
        // Only committed bounds belong to Analytics reads and saved choices.
        let preview = (from != to).then_some(DifficultyPreview { pane, from, to });
        if s.panes.analytics.difficulty_preview != preview {
            s.panes.analytics.difficulty_preview = preview;
        }
    }
}

fn table(s: &App, pane: u64, report: &Report, split: bool) -> El {
    let p = &s.palette;
    let key = format!("analytics-{pane}-scores-table");
    let width = rune::memo::layout_size(&key).map_or_else(
        || room(pane).map_or(0., |[w, _]| w - 2. * GUTTER),
        |[w, _]| w,
    );
    let cols = Columns::fit(width - 2. * (TABLE_INSET + 1.), report);
    let heading = |words, w| line(words, 11., REGULAR, p.ink_3).w(w);
    let header = row()
        .center_y()
        .min_w(0.)
        .shrink()
        .gap(COLUMN_GAP)
        .pb(S6)
        .child(
            line("Worker’s model", 11., REGULAR, p.ink_3)
                .grow(1.)
                .min_w(1.)
                .truncate(),
        )
        .child(heading("Scores", cols.count))
        .children(cols.rejected.map(|w| heading("Rejected", w)))
        .children(cols.low_high.then(|| heading("Low", 52.)))
        .child(heading("Median", 62.))
        .children(cols.low_high.then(|| heading("High", 52.)))
        .children(cols.spread.then(|| {
            row()
                .w(SPREAD)
                .justify_between()
                .child(line("0", 11., REGULAR, p.ink_3))
                .child(line("50", 11., REGULAR, p.ink_3))
                .child(line("100", 11., REGULAR, p.ink_3))
        }));
    let table = overview::surface(p)
        .key(key)
        .w_full()
        .min_w(0.)
        .padding(TABLE_INSET)
        .gap(S4)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .justify_between()
                .pb(S8)
                .child(
                    line("Who scored whom", 13., SEMIBOLD, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(line(
                    count_words(report.scored_total),
                    11.,
                    REGULAR,
                    p.ink_3,
                )),
        )
        .child(col().child(header).child(rule(p)));
    let mut lines = Vec::new();
    for group in scores::groups(report) {
        lines.push(TableLine::Scorer(group.scorer.clone(), group.count));
        lines.extend(group.rows.into_iter().map(|r| TableLine::Worker(r.clone())));
        lines.push(TableLine::Rule);
    }
    let table = mount(table, s, pane, lines, cols, split);
    let unknown = report.unknown_scorer_count;
    table.child(
        col()
            .pt(S8)
            .gap(3.)
            .child(
                line(
                    "A rejected delivery scores 0 to 49 by rule, so rejects pull the low end down.",
                    11.,
                    REGULAR,
                    p.ink_3,
                )
                .wrap(),
            )
            .children((unknown > 0).then(|| {
                let count = if unknown == 1 {
                    "1 score was".to_owned()
                } else {
                    format!("{unknown} scores were")
                };
                line(
                    format!(
                        "{count} given before scorers were recorded and can’t be traced to a model."
                    ),
                    11.,
                    REGULAR,
                    p.ink_3,
                )
                .wrap()
            })),
    )
}

enum TableLine {
    Scorer(Model, u64),
    Worker(Row),
    Rule,
}

fn mount(table: El, s: &App, pane: u64, lines: Vec<TableLine>, cols: Columns, split: bool) -> El {
    let draw = move |s: &App, item: &TableLine| match item {
        TableLine::Scorer(model, count) => scorer(s, model, *count, split),
        TableLine::Worker(r) => worker(s, r, cols, split),
        TableLine::Rule => rule(&s.palette).mt(6.),
    };
    if lines.len() <= 24 {
        return table.children(lines.iter().map(|item| draw(s, item)));
    }
    let lines: Rc<[TableLine]> = lines.into();
    let count = lines.len();
    table.child(
        col()
            .key(format!("analytics-{pane}-score-rows"))
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                34.,
                move |_: &App, index| Cow::Owned(format!("analytics-{pane}-score-row-{index}")),
                move |s: &App, index| {
                    // The table's gaps still separate rows inside the virtual list.
                    col()
                        .w_full()
                        .pb(if index + 1 == count { 0. } else { S4 })
                        .child(draw(s, &lines[index]))
                },
            )
            .virtual_overscan(0.5, 0.25),
    )
}

fn scorer(s: &App, model: &Model, count: u64, split: bool) -> El {
    let p = &s.palette;
    let name = scores::model_name(model, split, &s.data.model_names);
    row()
        .min_w(0.)
        .shrink()
        .pt(S10)
        .pb(S4)
        .gap(S8)
        .center_y()
        .child(
            line(format!("Scored by {name}"), 12.5, SEMIBOLD, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(line(count_words(count), 11.5, REGULAR, p.ink_3))
}

fn count_words(count: u64) -> String {
    if count == 1 {
        "1 score".into()
    } else {
        format!("{count} scores")
    }
}

fn worker(s: &App, r: &Row, cols: Columns, split: bool) -> El {
    let p = &s.palette;
    let name = scores::model_name(&r.worker, split, &s.data.model_names);
    let figure = |n: u32| line(n.to_string(), 12.5, REGULAR, p.ink).w(52.);
    row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(COLUMN_GAP)
        .py(5.)
        .child(
            line(name, 12.5, REGULAR, p.ink_2)
                .pl(WORKER_INSET)
                .grow(1.)
                .min_w(1.)
                .truncate(),
        )
        .child(line(r.count.to_string(), 12.5, REGULAR, p.ink).w(cols.count))
        .children(cols.rejected.map(|w| {
            let (words, ink) = if r.rejected == 0 {
                ("—".into(), p.faint_words())
            } else {
                (r.rejected.to_string(), p.ink)
            };
            line(words, 12.5, REGULAR, ink).w(w)
        }))
        .children(cols.low_high.then(|| figure(r.min)))
        .child(
            line(
                if r.median.fract() == 0. {
                    format!("{:.0}", r.median)
                } else {
                    format!("{:.1}", r.median)
                },
                12.5,
                SEMIBOLD,
                p.ink,
            )
            .w(62.),
        )
        .children(cols.low_high.then(|| figure(r.max)))
        .children(cols.spread.then(|| spread(r, p)))
}

/// A bar from the lowest to highest score, with a dot at the median.
fn spread(r: &Row, p: &Palette) -> El {
    let x = |v: f32| (v / 100.).clamp(0., 1.) * SPREAD;
    let (lo, hi, mid) = (x(r.min as f32), x(r.max as f32), x(r.median));
    el().w(SPREAD)
        .h(14.)
        .child(el().absolute(0., 6.5).size(SPREAD, 1.).fill(p.rule))
        .child(
            el().absolute(lo, 4.)
                .size((hi - lo).max(2.), 6.)
                .radius(3.)
                .fill(p.ink_4),
        )
        .child(
            el().absolute(mid - 4., 3.)
                .size(8., 8.)
                .radius(4.)
                .fill(p.ink),
        )
}

fn rule(p: &Palette) -> El {
    el().w_full().h(1.).fill(p.rule)
}
