//! A task several reviewers do together: for each group how many there are,
//! who sits in it and why a seat is empty, and then the models with their
//! rules.

use alfonso_core::panes::settings::routing_page::tasks::{Panel, Seat, Seats};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{AskedChange, Change, Task};
use rune::{El, col, row};

use super::super::{
    CARD_GAP, DOT_GAP, SMALL, STRONG, card, dot, heading, part_key, sub, tint, wrapping,
};
use super::Room;
use super::control::{asked, live, opens, refused, under};
use super::models::{self, Shows};
use super::picker::What;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CARD, S4, S8, S12};

/// The field with the number of reviewers, and a seat's least width before
/// it goes under the one before it.
const NUMBER_WIDTH: f32 = 76.;
const SEAT_LEAST: f32 = 190.;
/// The dashes round an empty seat.
const DASH: f32 = 3.;

/// The number of reviewers in the group at place `at`, by its part of the
/// page's keys.
pub(super) fn reviewers_part(at: usize) -> String {
    format!("reviewers-{at}")
}

pub(super) fn body(
    s: &InWindow,
    pane: u64,
    room: Room,
    names: &Names,
    task: &Task,
    panel: Panel,
) -> El {
    let p = &s.palette;
    let groups = match &panel.groups {
        Some(groups) => groups
            .iter()
            .enumerate()
            .map(|(at, each)| group(s, pane, at, each))
            .collect(),
        None => vec![wrapping(words::NOT_KNOWN, SMALL, p.ink_3)],
    };
    let shows = Shows {
        window: s.id(),
        pane,
        room,
        name: names.task(&task.id),
        tracks: false,
        at: None,
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(CARD_GAP)
        .child(
            card(p)
                .gap(S12)
                .child(
                    col()
                        .min_w(0.)
                        .child(heading(words::PANEL, p))
                        .child(sub(panel.about, p)),
                )
                .children(groups),
        )
        .child(
            card(p)
                .child(heading(words::ALLOWED_MODELS, p))
                .child(models::list(s, &shows, panel.models)),
        )
}

/// One group: its name, how many reviewers it has, and its seats.
fn group(s: &InWindow, pane: u64, at: usize, group: &Seats) -> El {
    let p = &s.palette;
    // Any number the group doesn't have asks about the same setting.
    let limits = group.limits.map(|(least, most)| least..=most);
    let other = limits.and_then(|mut limits| limits.find_map(|wanted| group.wants(wanted)));
    let wanted = match other.as_ref().and_then(|change| asked(s, change)) {
        Some(AskedChange::Own(Change::PanelSeats { wanted, .. })) => *wanted,
        _ => group.wanted,
    };
    let said = wanted.to_string();
    let spoken = format!("{}, {}: {said}", group.name, words::REVIEWERS);
    let part = reviewers_part(at);
    let number = match &other {
        Some(change) => row().w(NUMBER_WIDTH).child(opens(
            s,
            s.id(),
            pane,
            &part,
            &said,
            spoken,
            live(s, change),
            What::Reviewers(at),
        )),
        // Locked, or with no other number to have.
        None => wrapping(said, STRONG, p.ink_2)
            .key(part_key(pane, &part))
            .role("label")
            .label(spoken),
    };
    let why = group
        .locked
        .or_else(|| other.as_ref().and_then(|change| refused(s, change)));
    let taken = group.taken.iter().enumerate();
    let seats = taken.map(|(at, seat)| taken_seat(s, at, seat));
    let common = group.common_empty_reason();
    let seat_reason = group.why_empty.filter(|_| common.is_none());
    let empty = (group.taken.len()..group.taken.len() + group.empty)
        .map(|at| empty_seat(s, at, seat_reason));
    col()
        .key(part_key(pane, &format!("group-{at}")))
        .role("group")
        .label(group.name.as_str())
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gaps(S4, S8)
                .center_y()
                .flex_wrap()
                .child(
                    wrapping(group.name.as_str(), STRONG, p.ink)
                        .grow(1.)
                        .shrink(),
                )
                .child(wrapping(words::REVIEWERS, SMALL, p.ink_3).a11y_hidden())
                .child(number),
        )
        .children(why.map(|why| under(why, p)))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_stretch()
                .flex_wrap()
                .children(seats)
                .children(empty),
        )
        .children(common.map(|why| wrapping(why, SMALL, p.ink_3)))
}

fn seat(s: &App, at: usize) -> El {
    let p = &s.palette;
    col()
        .w(0.)
        .grow(1.)
        .min_w(SEAT_LEAST)
        .px(S12)
        .py(S8)
        .gap(S4)
        .radius(RADIUS_CARD)
        .border(1., p.rule)
        .border_layout()
        .child(wrapping(words::reviewer(at + 1), SMALL, p.ink_3))
}

fn taken_seat(s: &App, at: usize, taken: &Seat) -> El {
    let p = &s.palette;
    let about: Vec<&str> = taken
        .plan
        .as_deref()
        .into_iter()
        .chain([taken.level.as_str()])
        .collect();
    seat(s, at)
        .child(
            row()
                .min_w(0.)
                .gap(DOT_GAP)
                .center_y()
                .child(dot(tint(s, &taken.model)).shrink_by(0.))
                .child(wrapping(taken.name.as_str(), STRONG, p.ink).shrink()),
        )
        .child(wrapping(about.join(" \u{b7} "), SMALL, p.ink_3))
}

fn empty_seat(s: &App, at: usize, why: Option<&'static str>) -> El {
    let p = &s.palette;
    seat(s, at)
        .border_dash(DASH, DASH)
        .child(wrapping(words::EMPTY, STRONG, p.ink_3))
        .children(why.map(|why| wrapping(why, SMALL, p.ink_3)))
}
