//! The Tasks tab while no task is open: which model quality counts as a
//! difficulty of 100, what needs the person's attention, and a card for
//! each task that says who does its work and opens the task's own page.
//!
//! What stands here, and the exact change each control asks for, is core's
//! ([`Overview`]). This file and those under it draw it and pass on the
//! presses.

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::tasks::{Notice, Overview};
use alfonso_core::panes::settings::routing_page::words::{self, Names, Part};
use alfonso_core::wire::routing_page::{AskedChange, Page};
use rune::{Color, El, col, el, row};

use super::super::Fit;
use super::{
    BASE, CARD_GAP, LINK_PAD_X, STRONG, asks, go_to_task, heading, leave_for, link, part_key, tint,
    unpressable, wrapping,
};
use crate::panes::settings::fields;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{RADIUS_PANEL, S4, S10, S12, S16};

mod cards;
mod scale;
mod slider;
#[cfg(test)]
tests_in! { settings: mod tests; }

/// Pages narrower than this stack each task's card.
const STACK_BELOW: f32 = 700.;
/// The room above the heading of the tasks.
const SECTION_GAP: f32 = 20.;
/// The least width a notice's words keep before its buttons go under them.
pub(super) const NOTICE_WORDS_MIN: f32 = 240.;
/// The ground and the edge of a notice about jobs that have no model.
const STOPS_WASH: f32 = 0.08;
const STOPS_RULE: f32 = 0.35;
/// How strong the colour of the jobs that no model takes is.
const NOBODY: f32 = 0.3;
/// The least width a model's part of a bar keeps.
const PART_MIN: f32 = 2.;
/// The room between the names under a bar.
const KEY_GAP_X: f32 = 14.;
const KEY_GAP_Y: f32 = S4;

/// The link to the Simulation tab, by its part of the page's keys.
const SIMULATE: &str = "simulate";

/// What one window keeps of this tab.
#[derive(Default)]
pub(super) struct View {
    /// The drag of the scale's slider under way.
    drag: Option<slider::Dragging>,
}

impl View {
    /// The window leaves the tab. A drag under way stays noted: the slider
    /// is told that it lost the pointer once it is no longer drawn, and
    /// takes the drag back then.
    pub(super) fn leave(&mut self) {}
}

/// The key of the card of task `id`, after the pane's own part.
pub(super) fn task_part(id: &str) -> String {
    format!("task-{id}")
}

/// The keys of the two buttons of the notice at `at`: the change routing
/// offers, and the task it is about.
fn offer_part(at: usize) -> String {
    format!("notice-{at}-offer")
}

fn open_part(at: usize) -> String {
    format!("notice-{at}-open")
}

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, names: &Names, page: &Page) -> El {
    let Overview {
        scale,
        notices,
        cards,
    } = Overview::of(page, names);
    col()
        .w_full()
        .min_w(0.)
        .child(scale::card(s, pane, names, scale, fit.width).mb(CARD_GAP))
        .children(
            notices
                .iter()
                .enumerate()
                .map(|(at, each)| notice(s, pane, at, each).mb(CARD_GAP)),
        )
        .child(who_does_what(s, pane).mt(SECTION_GAP - CARD_GAP))
        .child(cards::cards(s, pane, &cards, fit.width < STACK_BELOW))
}

/// Whether the page takes `change` from the person now.
pub(super) fn takes(s: &App, change: &AskedChange) -> bool {
    !presses::advanced_in_use(&s.data) && s.data.routing_page.draft().takes(change).is_ok()
}

/// Something that deserves attention, with what can be done about it.
fn notice(s: &App, pane: u64, at: usize, notice: &Notice) -> El {
    let p = &s.palette;
    let command = |said: &str, on| fields::command(p, said, Weight::Plain, Size::Form, on);
    let (ink, wash, rule) = if notice.stops {
        let red = |strength| p.danger.alpha(strength);
        (p.danger, red(STOPS_WASH), red(STOPS_RULE))
    } else {
        (p.ask_ink, p.ask_wash, p.ask_rule)
    };
    let more = notice.said.more.as_ref();
    let said = col()
        .w(0.)
        .grow(1.)
        .shrink()
        .min_w(NOTICE_WORDS_MIN)
        .child(wrapping(&notice.said.head, STRONG, ink))
        .children(more.map(|more| wrapping(more, BASE, p.ink)));
    let offer = notice.offer.as_ref().map(|(said, change)| {
        let change = AskedChange::Suggested(change.clone());
        let part = offer_part(at);
        if takes(s, &change) {
            asks::asks(pane, &part, command(said, true), change)
        } else {
            unpressable(command(said, false), false).key(part_key(pane, &part))
        }
    });
    let open = notice.open.as_ref().map(|(said, task)| {
        let task = task.clone();
        fields::activate(
            command(said, true),
            part_key(pane, &open_part(at)),
            move |s: &mut App, tx| go_to_task(s, pane, &task, tx),
        )
    });
    row()
        .key(part_key(pane, &format!("notice-{at}")))
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .flex_wrap()
        .px(S16)
        .py(S12)
        .radius(RADIUS_PANEL)
        .fill(wash)
        .border(1., rule)
        .border_layout()
        .child(said)
        .children(offer)
        .children(open)
}

/// The heading over the cards, with the way to try a job.
fn who_does_what(s: &App, pane: u64) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .mb(S10)
        .gap(S4)
        .center_y()
        .flex_wrap()
        .child(heading(words::WHO_DOES_WHAT, p))
        .child(el().grow(1.))
        .child(
            link(
                pane,
                SIMULATE,
                words::SIMULATE_A_JOB,
                p,
                move |s: &mut App, tx| leave_for(s, pane, RoutingPlace::on(Tab::Simulation), tx),
            )
            // Its words end where the cards end; its own room hangs over.
            .mr(-LINK_PAD_X),
        )
}

/// The colour of a part of a task's jobs: its model's, or a pale red for the
/// jobs that no model takes. The part's name always stands beside it.
fn colour(s: &App, part: &Part) -> Color {
    match &part.model {
        Some(model) => tint(s, model),
        None => s.palette.danger.alpha(NOBODY),
    }
}

/// `bar` split by who would do a task's jobs, each part as wide as its share
/// of `total`. Jobs that are in no part leave the bar's ground bare. The
/// names stand under it, so a screen reader passes it by.
fn split(s: &App, bar: El, parts: &[Part], total: u64) -> El {
    let shown: u64 = parts.iter().map(|part| part.jobs).sum();
    let rest = total.saturating_sub(shown);
    bar.w_full()
        .fill(s.palette.sheet_2)
        .a11y_hidden()
        .children(parts.iter().map(|part| {
            el().w(0.)
                .grow(part.jobs as f32)
                .min_w(PART_MIN)
                .h_full()
                .fill(colour(s, part))
        }))
        .children((rest > 0).then(|| el().w(0.).grow(rest as f32)))
}
