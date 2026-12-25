//! The table "Why" of the Simulation tab: how routing weighed each model the
//! task allows, in the order served.

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::simulation::{Reason, Reasons, Verdict};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::Simulation;
use rune::{Color, El, col, el, row};

use super::super::super::Fit;
use super::super::{
    BASE, CARD_PAD_X, DOT_GAP, SMALL, STRONG, card, dot, heading, part_key, sub, tint, wrapping,
};
use crate::icons;
use crate::palette::Palette;
use crate::state::InWindow;
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, S2, S4, S8, S10, S12};

/// The widths of the columns after the model's name: the two scales, the
/// quota, and how much of it the model uses.
const SCALE: f32 = 88.;
const QUOTA: f32 = 116.;
const USES: f32 = 150.;
/// The narrowest table with columns. On a narrower one each model's checks
/// stand under its name, each after the words of its column.
const COLUMNS: f32 = 600.;
/// The room at the sides of a row.
const ROW_PAD_X: f32 = 14.;
const ROW_LEAST: f32 = 40.;
/// The size of the mark before a check, and the bar of what a model uses.
const MARK: f32 = 13.;
const BAR: f32 = 44.;
const BAR_HEIGHT: f32 = 4.;
/// How strong the ground is under the model that gets the job.
const PICKED: f32 = 0.07;

fn row_part(at: usize) -> String {
    format!("simulation-why-{at}")
}

/// None where no model is allowed, which the answer says.
pub(super) fn table(
    s: &InWindow,
    pane: u64,
    fit: Fit,
    names: &Names,
    task: &str,
    reply: &Simulation,
) -> Option<El> {
    let p = &s.palette;
    let reasons = Reasons::of(names, task, reply);
    if reasons.rows.is_empty() {
        return None;
    }
    let columns = fit.width - 2. - 2. * CARD_PAD_X >= COLUMNS;
    let [model, iq, eq, quota, uses] = words::WHY_COLUMNS;
    let head = columns.then(|| {
        let title = |said: &str| {
            wrapping(said, SMALL, p.ink_3)
                .role("columnheader")
                .label(said)
        };
        cells(
            title(model),
            [title(iq), title(eq), title(quota), title(uses)],
        )
        .role("row")
    });
    let rows = reasons.rows.iter().enumerate().map(|(at, reason)| {
        let row = candidate(s, reason, columns)
            .key(part_key(pane, &row_part(at)))
            .role("row");
        let row = if reason.picked {
            row.fill(p.ok.alpha(PICKED))
        } else {
            row
        };
        // A line above each row but the first of a table with no titles.
        if columns || at > 0 {
            row.border_sides([1., 0., 0., 0.], p.rule).border_layout()
        } else {
            row
        }
    });
    Some(
        card(p)
            .child(heading(words::WHY, p))
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .mt(S12)
                    .radius(RADIUS_CARD)
                    .clip_rounded(RADIUS_CARD)
                    .border(1., p.rule)
                    .border_layout()
                    .role("table")
                    .label(words::WHY)
                    .children(head)
                    .children(rows),
            )
            .child(sub(reasons.about, p).mt(S10)),
    )
}

/// One row of the table with columns.
fn cells(first: El, [iq, eq, quota, uses]: [El; 4]) -> El {
    let fixed = |cell: El, width: f32| {
        row()
            .w(width)
            .shrink_by(0.)
            .min_w(0.)
            .center_y()
            .child(cell)
    };
    row()
        .w_full()
        .min_w(0.)
        .min_h(ROW_LEAST)
        .px(ROW_PAD_X)
        .py(S8)
        .gap(S10)
        .center_y()
        .child(row().w(0.).grow(1.).min_w(0.).center_y().child(first))
        .child(fixed(iq, SCALE))
        .child(fixed(eq, SCALE))
        .child(fixed(quota, QUOTA))
        .child(fixed(uses, USES))
}

/// How one model was weighed. The one that gets the job stands out.
fn candidate(s: &InWindow, reason: &Reason, columns: bool) -> El {
    let p = &s.palette;
    let name = match reason.place {
        Some(place) => format!("{place}. {}", reason.name),
        None => reason.name.clone(),
    };
    let spoken = if reason.picked {
        format!("{}: {name}", words::ROUTING_PICKS)
    } else {
        name.clone()
    };
    let style = if reason.picked { STRONG } else { BASE };
    let model = row()
        .min_w(0.)
        .shrink()
        .center_y()
        .role("cell")
        .label(spoken)
        .child(dot(tint(s, &reason.model)))
        .child(
            wrapping(name, style, p.ink)
                .ml(DOT_GAP)
                .shrink()
                .a11y_hidden(),
        );
    let [_, iq, eq, quota, uses] = words::WHY_COLUMNS;
    let checks = [
        check(iq, &reason.iq, columns, p),
        check(eq, &reason.eq, columns, p),
        check(quota, &reason.quota, columns, p),
        used(uses, reason, columns, p),
    ];
    if columns {
        return cells(model, checks);
    }
    col()
        .w_full()
        .min_w(0.)
        .px(ROW_PAD_X)
        .py(S10)
        .gap(S4)
        .child(model)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gaps(S2, S12)
                .flex_wrap()
                .children(checks),
        )
}

/// One check: whether the model passes, by a mark and in words. `of` is the
/// title of its column, which stands before it where there are no columns.
fn check(of: &str, verdict: &Verdict, columns: bool, p: &Palette) -> El {
    let (mark, ink) = match verdict.passes {
        Some(true) => (Some(&icons::CHECK), p.ok),
        Some(false) => (Some(&icons::X), p.danger),
        None => (None, p.ink_3),
    };
    let said = &verdict.words;
    let spoken = match verdict
        .passes
        .map(|passes| if passes { words::YES } else { words::NO })
    {
        Some(passes) if passes != said => format!("{of}: {passes}, {said}"),
        _ => format!("{of}: {said}"),
    };
    cell(of, spoken, columns, p)
        .children(mark.map(|mark| icon(mark, MARK, ink).a11y_hidden()))
        .child(words_in(said, ink))
}

/// How much quota the model uses, against the one that uses the most.
fn used(of: &str, reason: &Reason, columns: bool, p: &Palette) -> El {
    let share = reason.cost_share.map(|share| share.clamp(0., 1.));
    let said = share.map_or(ABSENT.to_owned(), |share| words::percent(share * 100.));
    let spoken = match reason.note {
        Some(note) => format!("{of}: {said}, {note}"),
        None => format!("{of}: {said}"),
    };
    let amount = match share {
        Some(share) => row()
            .w(BAR)
            .h(BAR_HEIGHT)
            .shrink_by(0.)
            .radius(BAR_HEIGHT / 2.)
            .clip_rounded(BAR_HEIGHT / 2.)
            .fill(p.rule_2)
            .child(el().w(BAR * share as f32).h_full().fill(p.ink_3))
            .a11y_hidden(),
        None => words_in(ABSENT, p.ink_3),
    };
    cell(of, spoken, columns, p)
        .child(amount)
        .children(reason.note.map(|note| words_in(note, p.ink).ml(S4)))
}

fn cell(of: &str, spoken: String, columns: bool, p: &Palette) -> El {
    row()
        .min_w(0.)
        .shrink()
        .gap(S4)
        .center_y()
        .role("cell")
        .label(spoken)
        .children((!columns).then(|| words_in(of, p.ink_3)))
}

fn words_in(said: &str, ink: Color) -> El {
    wrapping(said, SMALL, ink).shrink().a11y_hidden()
}
