//! Who gets the job of the Simulation tab, why, and who is next. For a task
//! that several reviewers do together it is who they are, which the page
//! itself says.

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::simulation::Answer;
use alfonso_core::panes::settings::routing_page::tasks::Seats;
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::Simulation;
use rune::{El, LiveRegion, TextStyle, col, row, text};

use super::super::super::fields;
use super::super::{BASE, DOT_GAP, LEADING, SMALL, STRONG, dot, part_key, sub, tint, wrapping};
use super::inputs::chip;
use super::map::no_model_dot;
use crate::palette::Palette;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow};
use crate::ui::SEMIBOLD;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, RADIUS_PANEL, S2, S4, S6, S8, S12};

/// The box round the answer: its room inside.
const BOX_PAD_X: f32 = 18.;
const BOX_PAD_Y: f32 = 16.;
/// The name of the model that gets the job.
const NAME_SIZE: f32 = 17.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(NAME_SIZE * LEADING);

/// The parts of the page's keys that stand here.
pub(super) const RESULT: &str = "simulation-result";
pub(super) const FAILED: &str = "simulation-failed";
pub(super) const AGAIN: &str = "simulation-again";

fn boxed(p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .px(BOX_PAD_X)
        .py(BOX_PAD_Y)
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .border(1., p.ink)
        .border_layout()
}

/// Who gets the job by the last answer, or a dash until the first one.
pub(super) fn result(s: &InWindow, pane: u64, names: &Names, reply: Option<&Simulation>) -> El {
    let p = &s.palette;
    let heading = wrapping(words::ROUTING_PICKS, SMALL, p.ink_3).a11y_hidden();
    let face = boxed(p).key(part_key(pane, RESULT)).child(heading);
    let Some(reply) = reply else {
        return face.child(wrapping(ABSENT, NAME, p.ink_3).a11y_hidden());
    };
    let answer = Answer::of(names, reply, s.fleet_model().now, s.zone());
    let mark = match &answer.model {
        Some(model) => dot(tint(s, model)),
        None => no_model_dot(p),
    };
    let why = match &answer.runs_on {
        Some(runs_on) => format!("{runs_on} {}", answer.why),
        None => answer.why.clone(),
    };
    face.child(
        row()
            .w_full()
            .min_w(0.)
            .my(S2)
            .center_y()
            .role("status")
            .label(format!("{}: {}", words::ROUTING_PICKS, answer.name))
            .live_region(LiveRegion::Polite)
            .child(mark)
            .child(
                wrapping(&answer.name, NAME, p.ink)
                    .ml(DOT_GAP)
                    .shrink()
                    .a11y_hidden(),
            ),
    )
    .child(sub(why, p))
    .children(answer.next.map(|next| {
        row()
            .w_full()
            .min_w(0.)
            .mt(S8)
            .gap(S4)
            .items_baseline()
            .child(
                text(words::NEXT_IN_LINE)
                    .font(TextStyle {
                        weight: SEMIBOLD,
                        ..BODY
                    })
                    .color(p.ink_2)
                    .nowrap(),
            )
            .child(sub(next, p).shrink())
    }))
    .children(answer.runs_out.map(|then| sub(then, p).mt(S2)))
}

/// Routing couldn't answer. What it said last stays above.
pub(super) fn failure(p: &Palette, pane: u64, can_ask: bool) -> El {
    let again = fields::command(p, words::TRY_AGAIN, Weight::Plain, Size::Form, can_ask);
    let key = part_key(pane, AGAIN);
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .flex_wrap()
        .child(
            wrapping(words::SIMULATION_FAILED, BASE, p.ink)
                .key(part_key(pane, FAILED))
                .role("status")
                .label(words::SIMULATION_FAILED),
        )
        .child(if can_ask {
            fields::activate(again, key, move |s: &mut App, tx| {
                presses::try_job_again(s, tx.window_key());
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            })
        } else {
            again.key(key)
        })
}

/// Who reviews now, with the seats nobody takes and why.
pub(super) fn reviewers(s: &InWindow, groups: &[Seats]) -> El {
    let p = &s.palette;
    let named = groups.len() > 1;
    let seats = |group: &Seats| {
        let taken = group
            .taken
            .iter()
            .map(|seat| chip(&seat.name, Some(dot(tint(s, &seat.model))), false, p).role("label"));
        let empty = (0..group.empty).map(|_| {
            chip(words::EMPTY_SEAT, None, false, p)
                .role("label")
                .fill(p.sheet_2)
        });
        row()
            .w_full()
            .min_w(0.)
            .mt(S8)
            .gaps(S6, S6)
            .flex_wrap()
            .children(taken)
            .children(empty)
    };
    let mut face = boxed(p).child(wrapping(words::REVIEWERS_NOW, SMALL, p.ink_3));
    if groups.iter().all(|group| group.wanted == 0) {
        face = face.child(wrapping(ABSENT, NAME, p.ink_3));
    }
    for group in groups {
        face = face
            .children(named.then(|| wrapping(&group.name, STRONG, p.ink).mt(S8)))
            .child(seats(group))
            .children(group.why_empty.map(|why| sub(why, p).mt(S4)));
    }
    face.child(sub(words::REVIEWERS_FIXED, p).mt(S8))
}
