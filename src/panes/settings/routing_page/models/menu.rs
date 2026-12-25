//! The menu a press on a cell opens: the rules the model, or the plan's
//! models, can have for the task, each with what it does. A pick asks
//! routing for the change and closes the menu.

use alfonso_core::panes::settings::routing_page::models::{Menu, Shape, Table};
use alfonso_core::panes::settings::routing_page::tasks::{Choice, is_chat};
use alfonso_core::panes::settings::routing_page::words::Names;
use alfonso_core::wire::routing_page::{AskedChange, Change, RuleState};
use rune::{Align, Cursor, El, Key, KeyEvent, Mods, Side, Tx, col, el, row};

use super::super::super::{scroll, views, views_mut};
use super::super::asks::asks;
use super::super::{BASE, SMALL, STRONG, part_key, wrapping};
use super::cell;
use super::rows::{At, RowId, Rows};
use crate::icons;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CONTROL, RADIUS_PANEL, S2, S4, S6, S8, S10};

const WIDTH: f32 = 290.;
/// The room a rule's shape takes before its words.
const SHAPE_SLOT: f32 = 20.;
const TICK: f32 = 14.;

pub(super) fn key(pane: u64) -> String {
    part_key(pane, "models-menu")
}

/// The key of the menu's row that asks for `state`, after the pane's part.
pub(super) fn choice_part(state: RuleState) -> &'static str {
    match state {
        RuleState::Automatic => "models-menu-automatic",
        RuleState::Named => "models-menu-named",
        RuleState::Never => "models-menu-never",
        RuleState::Inherit => "models-menu-inherit",
    }
}

/// Opens the menu under the cell at `at`.
pub(super) fn open(s: &mut App, at: &At, tx: &Tx) {
    presses::pressed(s, tx.window_key());
    let own = &mut views_mut(s, tx.window_key()).routing_page.models;
    own.at = Some(at.clone());
    own.by_keys = tx.by_keys();
    own.menu = Some(at.clone());
}

/// Closes the menu. The keyboard goes back to its cell.
fn close(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    if !s.windows.has(window) || views(s, window).routing_page.models.menu.is_none() {
        return;
    }
    let own = &mut views_mut(s, window).routing_page.models;
    if let Some(at) = own.menu.take() {
        tx.instant();
        crate::ui::focus(tx, at.key(pane));
    }
}

/// What the open menu offers now. None once its cell offers nothing: the
/// model has gone or is locked, the task follows an order it is in, or every
/// control is off.
fn offered(s: &App, window: WindowId, rows: &Rows, off: bool) -> Option<(At, Menu, bool)> {
    let at = views(s, window).routing_page.models.menu.clone()?;
    let RowId::Of(target) = &at.row else {
        return None;
    };
    let draft = s.data.routing_page.draft();
    let waits = draft.pending(&cell::control(target, &at.task)).is_some();
    if off || waits || !rows.has(&at) {
        return None;
    }
    let names = Names::of(&rows.page);
    let table = Table::of(&rows.page, &names, "", &Default::default());
    let menu = table.menu(target, &at.task)?;
    let chat = names.task_row(&at.task).is_some_and(is_chat);
    Some((at, menu, chat))
}

/// The open menu, if there is one. It stands beside the table, not in it,
/// so that the table's edges don't cut it off, and stays within the page.
pub(super) fn draw(s: &InWindow, pane: u64, rows: &Rows, off: bool) -> Option<El> {
    views(s, s.id()).routing_page.models.menu.as_ref()?;
    let Some((at, menu, chat)) = offered(s, s.id(), rows, off) else {
        // Drawing changes nothing, so the menu ends as soon as this stands.
        let gone = el().absolute(0., 0.).size(0., 0.).a11y_hidden();
        let gone = gone.key(part_key(pane, "models-menu-gone"));
        return Some(gone.on_mount(move |s: &mut App, tx| close(s, pane, tx)));
    };
    let p = &s.palette;
    let anchor = at.key(pane);
    let head = col()
        .w_full()
        .min_w(0.)
        .px(S10)
        .pt(S6)
        .pb(S8)
        .a11y_hidden()
        .child(wrapping(&menu.title, STRONG, p.ink))
        .child(wrapping(&menu.task, SMALL, p.ink_3));
    let picks = menu.rule.choices.iter().any(|choice| choice.chosen);
    let choices = menu
        .rule
        .choices
        .iter()
        .enumerate()
        .filter_map(|(i, each)| {
            let first = if picks { each.chosen } else { i == 0 };
            choice(s, pane, chat, each, first)
        });
    let panel = col()
        .key(key(pane))
        .role("menu")
        .label(format!("{}, {}", menu.title, menu.task))
        .w(WIDTH)
        .padding(S6)
        .focus_group()
        .instant_changes()
        .child(head)
        .children(choices)
        // The row that has the keyboard hears Return after this and asks.
        .on_key_preview(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Enter && ev.mods == Mods::default() && !tx.key_repeat() {
                close(s, pane, tx);
            }
            false
        })
        .modal_tx(true, move |s: &mut App, tx: &mut Tx| close(s, pane, tx))
        .anchored_fit(anchor, Side::Bottom, Align::Center, S4)
        .anchored_in(scroll(pane, "page"));
    Some(crate::ui::floating(panel, p, RADIUS_PANEL))
}

/// One rule of the menu. `first` has the keyboard as the menu opens.
fn choice(s: &InWindow, pane: u64, chat: bool, choice: &Choice, first: bool) -> Option<El> {
    let Change::Rule { state, .. } = &choice.change else {
        return None;
    };
    let p = &s.palette;
    let mark = match state {
        RuleState::Inherit => icon(&icons::ARROW_RIGHT, TICK, p.ink_3).a11y_hidden(),
        state => {
            let shape = cell::asked(*state, chat);
            let quiet = shape == Shape::Never;
            cell::shape(shape, if quiet { p.ink_3 } else { p.ink }, p)
        }
    };
    let about = choice.about.clone();
    let visual = row()
        .w_full()
        .min_w(0.)
        .px(S10)
        .py(S6)
        .gap(S8)
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_2)
        .focus_highlight(p.sheet_2)
        .child(
            row()
                .w(SHAPE_SLOT)
                .h(SHAPE_SLOT)
                .shrink_by(0.)
                .center()
                .child(mark),
        )
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .a11y_hidden()
                .child(wrapping(&choice.words, BASE, p.ink))
                .children(about.as_ref().map(|about| wrapping(about, SMALL, p.ink_3))),
        )
        .children(
            choice
                .chosen
                .then(|| icon(&icons::CHECK, TICK, p.ink_2).a11y_hidden()),
        );
    let part = choice_part(*state);
    let mut item = rune_kit::headless::MenuItem::new(part, choice.words.as_str());
    if let Some(about) = about {
        item = item.description(about);
    }
    if *state != RuleState::Inherit {
        item = item.radio(choice.chosen);
    }
    let mut face = item
        .visual(visual)
        .build_menu_item(part_key(pane, part), false)
        // The system's own menus keep the arrow over their rows.
        .cursor(Cursor::Default);
    if first {
        face = face.autofocus();
    }
    let asked = AskedChange::Own(choice.change.clone());
    Some(
        asks(pane, part, face, asked).chain_on_press(move |s: &mut App, tx: &mut Tx| {
            close(s, pane, tx);
        }),
    )
}
