//! A card for each task, in the order routing serves them: its icon, its
//! name and what it is for, who does its work, and how it gets its model.
//! The whole card is one press, which opens the task's page. On a narrow
//! page who does the work goes under the rest.

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::tasks::{self as rules, Card, Entry, Recent};
use alfonso_core::panes::settings::routing_page::tasks::{Seats, Shows};
use alfonso_core::panes::settings::routing_page::words;
use alfonso_core::wire::routing_page::ChoiceKind;
use rune::{El, Icon, col, row, text};

use super::super::{DOT_GAP, SMALL, STRONG, dot, go_to_task, part_key, tint, wrapping};
use super::{KEY_GAP_X, KEY_GAP_Y, colour, split, task_part};
use crate::icons;
use crate::palette::Palette;
use crate::panes::settings::fields;
use crate::state::App;
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, RADIUS_PANEL, S4, S6, S8, S10, S16, TEXT, pill};

/// A card's room above and below its words, and between its parts.
const PAD_Y: f32 = 14.;
const GAP: f32 = 14.;
/// The icon on its tile.
const TILE: f32 = 34.;
const TILE_RADIUS: f32 = 9.;
const GLYPH: f32 = 18.;
/// The widths of a wide card's columns: the name, how the task gets its
/// model, and the arrow at the end.
const NAME_WIDTH: f32 = 190.;
const STATE_WIDTH: f32 = 110.;
const GO_WIDTH: f32 = 14.;
/// How many lines of what a task is for a card shows. Its page has it all.
const ABOUT_LINES: usize = 2;
/// The bar of a task's recent jobs.
const BAR: f32 = 10.;
/// The room round a model's name on its chip, and the dashes round an empty
/// seat.
const CHIP_PAD_X: f32 = 9.;
const DASH: f32 = 3.;
/// The room above and below the words that say how a task gets its model.
const STATE_PAD_Y: f32 = 3.;

/// Who does the work of task `id`, after the pane's own part.
pub(super) fn shows_part(id: &str) -> String {
    format!("task-shows-{id}")
}

pub(super) fn cards(s: &App, pane: u64, cards: &[Card], narrow: bool) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(cards.iter().map(|each| card(s, pane, each, narrow)))
}

fn card(s: &App, pane: u64, card: &Card, narrow: bool) -> El {
    let p = &s.palette;
    let (shown, spoken) = shows(s, &card.shows);
    let shown = shown.key(part_key(pane, &shows_part(&card.task)));
    let tile = row()
        .size(TILE, TILE)
        .center()
        .radius(TILE_RADIUS)
        .fill(p.sheet_2)
        .child(icon(glyph(card), GLYPH, p.ink_2));
    let about = card.description.as_ref();
    let name = col()
        .min_w(0.)
        .child(
            text(card.name.clone())
                .font(STRONG)
                .color(p.ink)
                .min_w(0.)
                .truncate(),
        )
        .children(about.map(|about| wrapping(about, SMALL, p.ink_3).max_lines(ABOUT_LINES)));
    let state = card.state.map(|said| state(said, p));
    let inside = if narrow {
        col()
            .gap(GAP)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(GAP)
                    .center_y()
                    .child(tile)
                    .child(name.w(0.).grow(1.).shrink())
                    .children(state),
            )
            .child(shown.w_full())
    } else {
        row()
            .gap(GAP)
            .center_y()
            .child(tile)
            .child(name.w(NAME_WIDTH))
            .child(shown.w(0.).grow(1.).shrink())
            .child(row().w(STATE_WIDTH).justify_end().children(state))
            .child(icon(&icons::CHEVRON_RIGHT, GO_WIDTH, p.ink_3))
    };
    let said = [
        Some(&card.name),
        about,
        card.state.map(str::to_owned).as_ref(),
    ]
    .into_iter()
    .flatten()
    .chain(&spoken)
    .map(String::as_str)
    .collect::<Vec<_>>()
    .join(", ");
    let face = col()
        .role("button")
        .label(said)
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(PAD_Y)
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .border(1., p.rule)
        .hover_border(p.ink_4)
        .border_layout()
        .child(inside.w_full().min_w(0.).a11y_hidden());
    let task = card.task.clone();
    fields::activate(
        face,
        part_key(pane, &task_part(&card.task)),
        move |s: &mut App, tx| go_to_task(s, pane, &task, tx),
    )
}

/// A task's icon: its own where the app knows the task, else by how it gets
/// its model.
fn glyph(card: &Card) -> &'static Icon {
    match (card.task.as_str(), &card.choice) {
        (rules::DELEGATED, _) => &icons::PENCIL,
        (rules::LOOKUPS, _) => &icons::SEARCH,
        (_, ChoiceKind::Chat) => &icons::MESSAGE_SQUARE,
        (_, ChoiceKind::Panel) => &icons::USERS,
        (_, ChoiceKind::Order) => &icons::FILE_TEXT,
        _ => &icons::WORKFLOW,
    }
}

/// How the task gets its model, on a soft ground.
fn state(said: &str, p: &Palette) -> El {
    row()
        .px(S10)
        .py(STATE_PAD_Y)
        .radius(pill(TEXT.line_height + 2. * STATE_PAD_Y))
        .fill(p.sheet_2)
        .child(text(said.to_owned()).font(TEXT).color(p.ink_3).nowrap())
}

/// Who does a task's work, and the same for a screen reader.
fn shows(s: &App, shows: &Shows) -> (El, Vec<String>) {
    let p = &s.palette;
    let line = |said: &str| wrapping(said, SMALL, p.ink_3);
    match shows {
        Shows::Chat => (
            line(words::CHOOSE_IN_CHAT),
            vec![words::CHOOSE_IN_CHAT.to_owned()],
        ),
        Shows::Reviewers(groups) => reviewers(s, groups),
        Shows::Order(entries) => order(s, entries),
        Shows::Recent(Recent::Unknown) => (line(ABSENT), vec![words::NOT_KNOWN.to_owned()]),
        Shows::Recent(Recent::NoJobs) => (
            line(words::NO_RECENT_JOBS),
            vec![words::NO_RECENT_JOBS.to_owned()],
        ),
        Shows::Recent(recent @ Recent::Jobs { total, parts }) => {
            let bar = row()
                .h(BAR)
                .mb(S6)
                .radius(pill(BAR))
                .clip_rounded(pill(BAR));
            let named = recent.key().into_iter().map(|part| {
                row()
                    .center_y()
                    .min_w(0.)
                    .shrink()
                    .child(dot(colour(s, part)))
                    .child(line(&part.share()).shrink().ml(DOT_GAP))
            });
            let shown = col().min_w(0.).child(split(s, bar, parts, *total)).child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gaps(KEY_GAP_Y, KEY_GAP_X)
                    .children(named),
            );
            (
                shown,
                recent.key().iter().map(|part| part.share()).collect(),
            )
        }
    }
}

/// Who sits on each group of reviewers, with a chip for every empty seat. A
/// single group needs no name.
fn reviewers(s: &App, groups: &[Seats]) -> (El, Vec<String>) {
    let p = &s.palette;
    let mut spoken = Vec::new();
    let shown = col().min_w(0.).gap(S6);
    let shown = shown.children(groups.iter().map(|group| {
        let name = (groups.len() > 1).then_some(&group.name);
        spoken.extend(name.cloned());
        spoken.extend(group.taken.iter().map(|seat| seat.name.clone()));
        spoken.extend((0..group.empty).map(|_| words::EMPTY_SEAT.to_owned()));
        chips()
            .children(name.map(|name| wrapping(name, SMALL, p.ink_3)))
            .children(
                group
                    .taken
                    .iter()
                    .map(|seat| chip(p).child(model(s, &seat.model, &seat.name, false))),
            )
            .children((0..group.empty).map(|_| {
                chip(p)
                    .border_dash(DASH, DASH)
                    .child(wrapping(words::EMPTY_SEAT, SMALL, p.ink_3))
            }))
    }));
    (shown, spoken)
}

/// The models of a task's own order, each with why it can't run now.
fn order(s: &App, entries: &[Entry]) -> (El, Vec<String>) {
    let p = &s.palette;
    let spoken = entries.iter().enumerate().flat_map(|(at, entry)| {
        let place = format!("{}. {}", at + 1, entry.name);
        [Some(place), entry.why.map(str::to_owned)]
    });
    let shown = chips().children(entries.iter().enumerate().map(|(at, entry)| {
        let off = entry.why.is_some();
        let face = if off {
            chip(p).fill(p.sheet_2)
        } else {
            chip(p)
        };
        face.child(
            text(format!("{}.", at + 1))
                .font(SMALL)
                .color(if off { p.ink_3 } else { p.ink })
                .mr(S4),
        )
        .child(model(s, &entry.model, &entry.name, off))
        .children(entry.why.map(|why| {
            text(format!("\u{b7} {why}"))
                .font(SMALL)
                .color(p.ink_3)
                .nowrap()
                .ml(S4)
        }))
    }));
    (shown, spoken.flatten().collect())
}

/// A row of chips that wraps.
fn chips() -> El {
    row().w_full().min_w(0.).gap(S6).center_y().flex_wrap()
}

fn chip(p: &Palette) -> El {
    row()
        .center_y()
        .min_w(0.)
        .shrink()
        .px(CHIP_PAD_X)
        .py(S4)
        .radius(RADIUS_CARD)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
}

/// A model on a chip, quieter when it can't run.
fn model(s: &App, id: &str, name: &str, off: bool) -> El {
    let p = &s.palette;
    row()
        .center_y()
        .min_w(0.)
        .shrink()
        .child(dot(tint(s, id)))
        .child(
            text(name.to_owned())
                .font(SMALL)
                .color(if off { p.ink_3 } else { p.ink })
                .min_w(0.)
                .shrink()
                .truncate()
                .ml(DOT_GAP),
        )
}
