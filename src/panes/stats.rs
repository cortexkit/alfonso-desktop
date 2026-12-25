//! Draws Stats for nerds: a table of labels and values in the code font,
//! with the labels against one edge and the values against another. The
//! three averages always show; what one of them is made of shows under them
//! where the pane has room for the whole of it.

use std::cell::RefCell;
use std::collections::HashSet;

use alfonso_core::panes::stats::{self as rules, Averages, Details, Line, View};
use alfonso_core::wire::usage_speed::Span;
use rune::{Color, El, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::{Drawn, EDGE, GUTTER, HEAD, notice, room};
use crate::palette::Palette;
use crate::source::stats_reads as source;
use crate::state::{App, InWindow};
use crate::ui::kit;
use crate::ui::scale::{CODE, CODE_SMALL, S2, S6, S8, S10, S12};
use crate::views::Component;

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// The height of one line of the table.
const LINE: f32 = 18.;
/// The room between a label and its value.
const GAP: f32 = S12;
/// The room over the table and under it.
const TOP: f32 = S2;
const END: f32 = S10;
/// The room a quiet sentence keeps from the table over it.
const ABOVE_NOTE: f32 = S6;
/// The hairline between the two parts, with the room on both its sides.
const RULE: f32 = S8 + 1. + S8;
/// The most of the pane's width a model's name takes: a longer one is cut
/// short.
const NAMES: f32 = 0.45;
const BAR: f32 = 6.;

/// What each window of the app picked in this pane.
#[derive(Default)]
pub struct Views {
    pub(crate) span: Span,
    /// The panes that drew what a window of time is made of, which the arrow
    /// keys change. A key press can't ask how large a pane is.
    detailed: RefCell<HashSet<u64>>,
}

fn width(words: &str, style: TextStyle) -> f32 {
    rune::text::measure(words, &[], style, None).0.ceil()
}

fn height(words: &str, style: TextStyle, wide: f32) -> f32 {
    let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
    rune::text::measure_with(words, &[], style, Some(wide), anywhere)
        .1
        .ceil()
}

/// Whether a pane of this size could show more than the three averages, so
/// that the status bar names the arrow keys for it. What there is to show
/// can need more room than this, but asking that here would build the status
/// bar again with every new figure.
pub(crate) fn may_show_details(pane: u64) -> bool {
    let least = HEAD + 2. * EDGE + TOP + 3. * LINE + RULE + LINE + ABOVE_NOTE + LINE + END;
    room(pane).is_some_and(|[w, h]| w >= rules::DETAILS_FROM && h >= least)
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [w, h] = room(pane)?;
    let averages = match source::view(&s.data) {
        View::Reading => return Some(notice(s, pane, Component::Stats, rules::READING)),
        View::Notice(words) => return Some(notice(s, pane, Component::Stats, words)),
        View::Averages(averages) => averages,
    };
    let span = s.window().panes.stats.span;
    let wide = w - 2. * (EDGE + GUTTER);
    let high = h - HEAD - 2. * EDGE - TOP - END;
    let details = (w >= rules::DETAILS_FROM)
        .then(|| source::details(&s.data, span))
        .flatten();
    let without = averages
        .without
        .as_ref()
        .map(|without| ABOVE_NOTE + height(&without.words, CODE_SMALL, wide))
        .filter(|needed| 3. * LINE + needed <= high);
    let left = high - 3. * LINE - without.unwrap_or(0.);
    let p = &s.palette;
    let fitted = details.and_then(|details| fit(averages, details, wide, left));
    let shows_details = fitted.is_some();
    let detailed = &s.window().panes.stats.detailed;
    if shows_details {
        detailed.borrow_mut().insert(pane);
    } else {
        detailed.borrow_mut().remove(&pane);
    }
    let labels = match &fitted {
        Some(fitted) => fitted.labels,
        None => label_width(averages, None, wide),
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pt(TOP)
        .children(averages.averages.iter().map(|average| {
            let line = entry(&average.line, labels, p);
            let Some(so_far) = &average.so_far else {
                return line;
            };
            let taken = labels + GAP + width(&average.line.value, CODE) + S8;
            if taken + width(so_far, CODE) > wide {
                // With no room for it, the pointer finds it.
                return line.help(so_far);
            }
            line.child(quiet(so_far, CODE, p).nowrap().ml(S8))
        }))
        .children(without.and(averages.without.as_ref()).map(|without| {
            let line = quiet(&without.words, CODE_SMALL, p)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .mt(ABOVE_NOTE);
            match &without.names {
                Some(names) => line.help(names),
                None => line,
            }
        }))
        .children(fitted.map(|fitted| draw_details(fitted, p)));
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare: false,
        trailing: shows_details.then(|| choice(s, pane, span)),
    })
}

/// The lower part as it fits the pane.
struct Fitted<'a> {
    details: &'a Details,
    /// How many models have a row of their own.
    models: usize,
    labels: f32,
    /// The height of each row under the models.
    rows: Vec<f32>,
    note: f32,
}

/// The width of the labels' column.
fn label_width(averages: &Averages, details: Option<&Details>, wide: f32) -> f32 {
    let averages = averages.averages.iter().map(|average| &average.line);
    let lower = details.into_iter().flat_map(|details| {
        details
            .models
            .iter()
            .map(|model| &model.line)
            .chain(&details.rows)
    });
    let widest = |lines: &mut dyn Iterator<Item = &Line>| {
        lines
            .map(|line| width(&line.label, CODE))
            .fold(0., f32::max)
    };
    let own = widest(&mut averages.into_iter());
    widest(&mut lower.into_iter()).min(wide * NAMES).max(own)
}

fn fit<'a>(averages: &Averages, details: &'a Details, wide: f32, high: f32) -> Option<Fitted<'a>> {
    let labels = label_width(averages, Some(details), wide);
    let rows: Vec<f32> = details
        .rows
        .iter()
        .map(|row| height(&row.value, CODE, wide - labels - GAP).max(LINE))
        .collect();
    let note = height(rules::COUNTED_WHEN, CODE_SMALL, wide);
    let free = high - RULE - rows.iter().sum::<f32>() - ABOVE_NOTE - note;
    if free < 0. {
        return None;
    }
    let models = rules::models_that_fit(details.count, (free / LINE) as usize)?;
    Some(Fitted {
        details,
        models,
        labels,
        rows,
        note,
    })
}

fn draw_details(fitted: Fitted<'_>, p: &Palette) -> El {
    let Fitted {
        details,
        models,
        labels,
        rows,
        note,
    } = fitted;
    let more = details.more(models);
    let values = details.models[..models]
        .iter()
        .map(|model| width(&model.line.value, CODE))
        .fold(0., f32::max);
    col()
        .w_full()
        .min_w(0.)
        .child(el().w_full().h(1.).my(S8).fill(p.rule))
        .children(details.models[..models].iter().map(|model| {
            let bar = el().grow(1.).min_w(0.).ml(GAP).child(
                el().w_frac(f32::from(model.hundredths) / 100.)
                    .min_w(1.)
                    .h(BAR)
                    .radius(1.)
                    .fill(p.picked_mark),
            );
            aligned(&model.line, labels, p)
                .h(LINE)
                .center_y()
                .child(value(&model.line.value, p).nowrap().w(values))
                .child(bar)
        }))
        .children(more.as_ref().map(|line| entry(line, labels, p)))
        .children(details.rows.iter().zip(rows).map(|(line, high)| {
            aligned(line, labels, p).h(high).items_start().child(
                value(&line.value, p)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            )
        }))
        .child(
            quiet(rules::COUNTED_WHEN, CODE_SMALL, p)
                .w_full()
                .min_w(0.)
                .h(note)
                .wrap_anywhere()
                .mt(ABOVE_NOTE),
        )
}

/// A row with its label against the values' edge, spoken as one.
fn aligned(line: &Line, labels: f32, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .role("label")
        .label(&line.spoken)
        .child(
            row().w(labels).mr(GAP).justify_end().child(
                quiet(&line.label, CODE, p)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            ),
        )
}

/// A row whose value takes one line.
fn entry(line: &Line, labels: f32, p: &Palette) -> El {
    aligned(line, labels, p)
        .h(LINE)
        .center_y()
        .child(value(&line.value, p).nowrap())
}

fn value(words: &str, p: &Palette) -> El {
    styled(words, CODE, p.ink).a11y_hidden()
}

fn quiet(words: &str, style: TextStyle, p: &Palette) -> El {
    styled(words, style, p.ink_3)
}

fn styled(words: &str, style: TextStyle, ink: Color) -> El {
    text(words.to_owned()).font(style).color(ink)
}

/// The key of the choice of a window of time in pane `pane`'s header.
pub(super) fn choice_key(pane: u64) -> String {
    format!("stats-span-{pane}")
}

fn choice(s: &InWindow, pane: u64, span: Span) -> El {
    let items = Span::ALL.map(|span| kit::Choice::text(rules::span_choice(span)));
    kit::choice(
        s,
        choice_key(pane),
        rules::SPAN_CHOICE,
        &items,
        Span::ALL.iter().position(|it| *it == span),
        move |s, at, tx| {
            pick(s, Span::ALL[at], tx);
            if tx.press_point().is_some() {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            }
        },
    )
}

fn pick(s: &mut App, span: Span, tx: &Tx) {
    if s.windows.get(tx.window_key()).panes.stats.span != span {
        s.windows.get_mut(tx.window_key()).panes.stats.span = span;
    }
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let by = match ev.key {
        Key::Left => -1,
        Key::Right => 1,
        _ => return false,
    };
    let own = &s.windows.get(tx.window_key()).panes.stats;
    if ev.mods != Mods::default() || !own.detailed.borrow().contains(&pane) {
        return false;
    }
    let span = own.span;
    pick(s, rules::step(span, by), tx);
    true
}
