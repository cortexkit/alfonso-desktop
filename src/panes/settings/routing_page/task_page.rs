//! One task's own page, which opens on the Tasks tab: what the task is, how
//! it gets its model, and what follows from that: who gets which job where
//! routing picks ([`automatic`]), the person's own order ([`order`]), the
//! reviewers ([`panel`]), or that each chat keeps its own model. The parts
//! of a task that have settings of their own open the same way.
//!
//! What stands on it, and the exact change each choice asks for, is core's
//! ([`alfonso_core::panes::settings::routing_page::tasks`]).

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::simulation::DIFFICULTY;
use alfonso_core::panes::settings::routing_page::tasks::{
    Body, Card, DELEGATED, LOOKUPS, Offered, Order, TaskPage, follows_order,
};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{ChoiceKind, Page, Task};
use rune::{El, Tx, col, el, row, text};

use super::super::Fit;
use super::{
    CARD_GAP, LINK_PAD_X, STRONG, card, go_to_task, go_to_tasks, heading, leave_for, link,
    part_key, sub, wrapping,
};
use crate::icons;
use crate::palette::Palette;
use crate::panes::settings::fields;
use crate::source::routing_page::jobs::Job;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_PANEL, S8, S12, S16, TEXT};

mod automatic;
mod control;
mod models;
mod order;
mod panel;
mod picker;

pub(crate) use picker::{add_to_order, order_joins};
#[cfg(test)]
tests_in! { settings: mod tests; }

/// The columns of the models' names and rules, either side of their tracks,
/// and the room between two columns.
const NAME_WIDTH: f32 = 200.;
const RULE_WIDTH: f32 = 164.;
const COLUMN_GAP: f32 = 14.;
/// A page narrower than this puts a line's track under its name.
const STACK_BELOW: f32 = 620.;
/// A task's icon on its tile.
const TILE: f32 = 34.;
const TILE_RADIUS: f32 = 9.;
const GLYPH: f32 = 18.;
/// The least width a task's name and what it is for keep before the choice
/// beside them goes under them.
const NAME_LEAST: f32 = 240.;
/// The room round the words of a task's state.
const STATE_PAD_X: f32 = 10.;
const STATE_PAD_Y: f32 = 3.;
const STATE_RADIUS: f32 = 11.;
/// The mark at the end of a card that opens something.
const GO: f32 = 14.;

/// The difficulty of the job tried on a task's page that just opened.
const TRIED_FIRST: u32 = 80;

/// What one window keeps of the task's page it shows.
#[derive(Default)]
pub(super) struct View {
    /// The difficulty of the job the person tries. None before they chose
    /// one.
    difficulty: Option<u32>,
    /// Whether the models routing never picks by itself are shown.
    fold_open: bool,
    /// The list open from one of its controls.
    picker: Option<picker::Open>,
    /// The entry of the order that the pointer drags.
    dragged: Option<order::Dragged>,
}

impl View {
    /// The window leaves the task's page. The next poll ends what the
    /// pointer drags and closes the open list ([`sync`]).
    pub(super) fn leave(&mut self) {
        self.difficulty = None;
        self.fold_open = false;
    }

    /// The job of `task` the window tries, to ask routing who would get it.
    /// Only a task routing picks for asks about one, and only where the
    /// reply gives the judgment its jobs normally need.
    pub(super) fn job(&self, task: &Task) -> Option<Job> {
        let tries = task.choice.value == ChoiceKind::Automatic && task.typical_eq.is_some();
        tries.then(|| Job::Tried {
            task: task.id.clone(),
            iq: self.difficulty().into(),
        })
    }

    fn difficulty(&self) -> u32 {
        let (least, most) = (*DIFFICULTY.start(), *DIFFICULTY.end());
        self.difficulty.unwrap_or(TRIED_FIRST).clamp(least, most)
    }
}

/// Follows, at every poll, what became of the page `window` shows: a list or
/// a drag that rests on something else than what stands now ends.
pub(super) fn sync(s: &mut App, window: WindowId) {
    picker::close_outdated(s, window);
    order::end_outdated(s, window);
}

/// The key of the link back to every task, after the pane's own part.
pub(super) const ALL_TASKS: &str = "all-tasks";
/// The choice between automatic and an order, and the button to the models
/// a chat lists.
const MODE: &str = "mode";
const LISTED: &str = "listed-models";

/// The card of the part `id` of a task.
fn child_part(id: &str) -> String {
    format!("child-{id}")
}

/// The room a page has.
#[derive(Clone, Copy)]
struct Room {
    /// Whether what stands side by side on a wide page goes one under the
    /// other.
    narrow: bool,
}

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, names: &Names, task: &Task) -> El {
    let p = &s.palette;
    let room = Room {
        narrow: fit.width < STACK_BELOW,
    };
    let served = s.data.routing_page.draft().page();
    let offered = picker::offered(s, &task.id);
    let shown = served.and_then(|page| TaskPage::of(page, names, &task.id, offered));
    let Some(shown) = shown else {
        return el();
    };
    let head = head(s, pane, &shown);
    let parts = parts(p, pane, &shown.parts);
    let body = match shown.body {
        Body::Automatic(automatic) => Some(automatic::body(s, pane, room, names, task, automatic)),
        Body::Order(order) => Some(order::body(s, pane, room, names, task, order)),
        Body::Panel(panel) => Some(panel::body(s, pane, room, names, task, panel)),
        Body::Chat => Some(chat(p, pane)),
        Body::Unknown => None,
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(CARD_GAP)
        .child(
            // Its words start where the cards start; its own room hangs over.
            row().ml(-LINK_PAD_X).child(link(
                pane,
                ALL_TASKS,
                words::ALL_TASKS,
                p,
                move |s, tx| {
                    go_to_tasks(s, pane, tx);
                },
            )),
        )
        .child(head)
        .children(body)
        .children(parts)
}

/// The order of `task` on `page`, where the task follows one.
fn order_of(page: &Page, task: &Task, offered: Offered) -> Option<Order> {
    let names = Names::of(page);
    follows_order(task).then_some(())?;
    match TaskPage::of(page, &names, &task.id, offered)?.body {
        Body::Order(order) => Some(order),
        _ => None,
    }
}

/// The task's icon, by the task where the page knows it, else by how it
/// gets its model.
fn tile(p: &Palette, task: &str, choice: &ChoiceKind) -> El {
    let glyph = match (task, choice) {
        (DELEGATED, _) => &icons::PENCIL,
        (LOOKUPS, _) => &icons::SEARCH,
        (_, ChoiceKind::Chat) => &icons::MESSAGE_SQUARE,
        (_, ChoiceKind::Panel) => &icons::USERS,
        (_, ChoiceKind::Order) => &icons::FILE_TEXT,
        (_, ChoiceKind::Automatic | ChoiceKind::Unknown(_)) => &icons::WORKFLOW,
    };
    row()
        .size(TILE, TILE)
        .shrink_by(0.)
        .center()
        .radius(TILE_RADIUS)
        .fill(p.sheet_2)
        .child(icon(glyph, GLYPH, p.ink_2))
        .a11y_hidden()
}

/// What the task is, with how it gets its model beside it.
fn head(s: &InWindow, pane: u64, shown: &TaskPage) -> El {
    let p = &s.palette;
    let mode = shown
        .mode
        .as_ref()
        .map(|mode| control::segments(s, pane, MODE, words::HOW_CHOSEN, mode));
    row()
        .w_full()
        .min_w(0.)
        .gaps(S8, S16)
        .center_y()
        .flex_wrap()
        .child(
            row()
                .w(0.)
                .grow(1.)
                .shrink()
                .min_w(NAME_LEAST)
                .gap(S12)
                .center_y()
                .child(tile(p, &shown.task, &shown.choice))
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .child(heading(&shown.name, p))
                        .children(shown.description.as_ref().map(|about| sub(about, p))),
                ),
        )
        .children(mode)
}

/// Fonso chats: nothing is chosen here.
fn chat(p: &Palette, pane: u64) -> El {
    let models = fields::activate(
        fields::command(p, words::CHOOSE_LISTED, Weight::Plain, Size::Form, true),
        part_key(pane, LISTED),
        move |s: &mut App, tx: &mut Tx| {
            leave_for(s, pane, RoutingPlace::on(Tab::Models), tx);
        },
    );
    card(p)
        .gap(S12)
        .child(
            col()
                .min_w(0.)
                .child(heading(words::CHAT, p))
                .child(sub(words::CHAT_ABOUT, p)),
        )
        .child(row().min_w(0.).child(models))
}

/// The parts of the task, each a card that opens its own page.
fn parts(p: &Palette, pane: u64, parts: &[Card]) -> Option<El> {
    if parts.is_empty() {
        return None;
    }
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(heading(words::PARTS_OF_TASK, p))
            .children(parts.iter().map(|part| part_card(p, pane, part))),
    )
}

fn part_card(p: &Palette, pane: u64, part: &Card) -> El {
    let state = part.state.map(|said| {
        row()
            .shrink_by(0.)
            .px(STATE_PAD_X)
            .py(STATE_PAD_Y)
            .radius(STATE_RADIUS)
            .fill(p.sheet_2)
            .child(text(said).font(TEXT).color(p.ink_3).nowrap())
    });
    let spoken: Vec<&str> = [Some(part.name.as_str()), part.state]
        .into_iter()
        .flatten()
        .collect();
    let id = part.task.clone();
    let face = row()
        .role("link")
        .label(spoken.join(", "))
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(S12)
        .center_y()
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .hover_fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .child(tile(p, &part.task, &part.choice))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .a11y_hidden()
                .child(wrapping(part.name.as_str(), STRONG, p.ink))
                .children(part.description.as_ref().map(|about| sub(about, p))),
        )
        .children(state.map(El::a11y_hidden))
        .child(icon(&icons::CHEVRON_RIGHT, GO, p.ink_3).a11y_hidden());
    fields::activate(
        face,
        part_key(pane, &child_part(&part.task)),
        move |s, tx| go_to_task(s, pane, &id, tx),
    )
}

/// Try again, for what `part` names. The control goes with its press, so
/// the pane takes the keyboard.
fn try_again(
    p: &Palette,
    pane: u64,
    part: &str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    fields::activate(
        fields::command(p, words::TRY_AGAIN, Weight::Plain, Size::Compact, true),
        part_key(pane, part),
        move |s, tx| {
            press(s, tx);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        },
    )
}
