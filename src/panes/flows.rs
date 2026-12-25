//! The Flows and Templates lists, with one virtual row per visible entry.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::model::Agent;
use alfonso_core::panes::flows::{self as rules, ListItem, NameClock, Notice, Selection, Tone};
use alfonso_core::wire::flows::{Flows, Scope, StateFilter, Tab};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Mods, ScrollFade, ScrollSpec, TextEdit, TextStyle, Tx,
    col, el, text,
};

use super::{Drawn, GUTTER, HEAD, LINE_HEIGHT, note, room};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S8, S12};
use crate::{
    palette::Palette,
    shown::Shown,
    state::App,
    ui::{REGULAR, SEMIBOLD},
    views::{Component, NodeView},
};

mod controls;
mod glyphs;
mod rows;
pub(crate) mod scenes;
pub(super) mod templates;
#[cfg(test)]
mod tests;

const FADE: f32 = 18.;
const ROW_ESTIMATE: f32 = 78.;

/// What the person typed to narrow the flow and template lists, and where
/// the removed flows' list end was last seen. Each window keeps its own,
/// in its `PaneViews`; the tab, the state filter and the Alfonso whose flows
/// are shown are shared by every window, because the list read is.
#[derive(Default)]
pub(crate) struct State {
    pub query: TextEdit,
    pub template_query: TextEdit,
    pub search_scene: bool,
    end: Rc<RefCell<Option<RemovedEnd>>>,
}

#[derive(PartialEq, Eq, Clone)]
struct RemovedEnd {
    view: String,
    pane: u64,
    scope: Scope,
    cursor: String,
}

pub(crate) fn selection(s: &App, which: impl Which) -> Selection<'_> {
    Selection {
        query: &s.windows.get(which).panes.flows.query.text,
        clock: NameClock {
            now: s.fleet_model().now,
            zone: s.zone(),
        },
        alone: !s
            .view_of(which)
            .root
            .panes()
            .iter()
            .any(|(_, kind)| *kind == Component::Flows),
    }
}

/// Whether the window `which` last saw the end of the removed flows a list
/// read for `scope` shows, in a Flows pane still in sight, with more of
/// them to read.
pub(crate) fn removed_near(s: &App, which: impl Which, scope: &Scope) -> bool {
    let held = &s.data.flows;
    let cursor = held
        .removed
        .get(scope)
        .and_then(|pages| pages.cursor.as_deref());
    s.windows
        .get(which)
        .panes
        .flows
        .end
        .borrow()
        .as_ref()
        .is_some_and(|seen| {
            seen.view == s.view_of(which).id
                && seen.scope == *scope
                && Some(seen.cursor.as_str()) == cursor
                && s.shown_panes(which)
                    .contains(&(seen.pane, Component::Flows))
        })
}

/// The Alfonso of the group pane `pane` sits in, on the page the window
/// `which` shows, by its registry id: that pane lists the Alfonso's own
/// flows. None for a pane in no group, which lists the Flows place's, as
/// does a pane whose group holds an Alfonso this computer doesn't know: the
/// pane is drawn with no Alfonso then.
pub(crate) fn group_of(s: &App, which: impl Which, pane: u64) -> Option<&str> {
    let (_, agent) = s.view_of(which).root.pane_subject(pane)?;
    s.agent(agent).map(|agent| agent.id.as_str())
}

/// The scope a Flows pane's list is read for: the Alfonso of its group,
/// `group`, or for a pane in no group the Alfonso the place's picker holds.
fn scope_of(held: &Flows, group: Option<&str>) -> Scope {
    group.map_or_else(|| held.scope.clone(), rules::group_scope)
}

/// Whether pane `pane`, in a group, is tall enough to show its search and
/// state filter.
fn narrows(pane: u64) -> bool {
    rules::group_controls(room(pane).map(|[_, height]| height))
}

/// The list pane `pane` of the window `which` shows: for a pane in the
/// group of the Alfonso `group`, that Alfonso's flows, narrowed only while
/// the pane shows its search and state filter; for a pane in no group, the
/// Flows place's.
fn listed<'a>(
    s: &'a App,
    which: impl Which,
    pane: u64,
    group: Option<&str>,
) -> Result<rules::List, Notice<'a>> {
    let selection = selection(s, which);
    let (held, model, modules) = (&s.data.flows, &s.model, &s.data.module_names);
    match group {
        None => rules::list(held, model, modules, selection.query, selection.clock),
        Some(agent) => rules::group_list(
            held,
            agent,
            model,
            modules,
            narrows(pane).then_some(selection.query),
            selection.clock,
        ),
    }
}

/// Whether pane `pane` of the window `which` offers its removed flows: only
/// while neither words typed in its search nor its state filter narrow it.
pub(crate) fn offers_removed(s: &App, which: impl Which, pane: u64, group: Option<&str>) -> bool {
    let held = &s.data.flows;
    let query = selection(s, which).query;
    let (query, filter): (&str, StateFilter) = match group {
        None => (query, held.filter),
        Some(_) => rules::group_narrowing(held, narrows(pane).then_some(query)),
    };
    rules::shows_removed(filter, query)
}

/// Shows `flow` picked in the Flows place, in the window `tx` is for, as a
/// link from elsewhere in the app opens it: every Alfonso's flows, its
/// group open and nothing typed narrowing the list, so its row is in sight.
pub(crate) fn show(s: &mut App, flow: &alfonso_core::wire::flows::Flow, tx: &mut Tx) {
    rules::show_flow(&mut s.data.flows, flow);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.flows;
    if !own.query.text.is_empty() {
        own.query = TextEdit::new("");
    }
    s.open_view_keyed(rules::LIST_TITLE, tx);
}

fn watch_end(s: &InWindow, pane: u64, scope: &Scope, scroll: El, present: bool) -> El {
    let held = &s.data.flows;
    let cursor = present
        .then(|| held.removed.get(scope)?.cursor.clone())
        .flatten();
    let end = s.window().panes.flows.end.clone();
    let Some(cursor) = cursor else {
        return scroll;
    };
    let marker = RemovedEnd {
        view: s.view().id.clone(),
        pane,
        scope: scope.clone(),
        cursor,
    };
    let wake = s.poll_waker();
    scroll.on_scroll_offset(move |at| {
        let height = at.viewport[1];
        let near = height > 0. && at.max[1] - at.offset[1] <= height / 2.;
        let mut end = end.borrow_mut();
        if near && end.as_ref() != Some(&marker) {
            *end = Some(marker.clone());
            if let Some(wake) = &wake {
                wake();
            }
        } else if !near && end.as_ref() == Some(&marker) {
            *end = None;
        }
    })
}

/// What pane `pane` shows: for a pane in the group of `agent`, that
/// Alfonso's flows under its search and state filter, with no Alfonso
/// picker and no Templates tab; for a pane in no group, the Flows place's
/// list and every one of its controls.
pub fn pane(s: &InWindow, pane: u64, agent: Option<&Agent>) -> Option<Drawn> {
    let group = agent.map(|agent| agent.id.as_str());
    let held = &s.data.flows;
    let scope = scope_of(held, group);
    // Whether a pane in a group shows its search and state filter; none for
    // the place's list, which always does.
    let narrowing = group.map(|_| narrows(pane));
    let (body, count) = if group.is_none() && held.tab == Tab::Templates {
        (templates::list(s, pane), None)
    } else {
        match listed(s, s.id(), pane, group) {
            Err(reason) => (
                col().px(GUTTER).child(note(reason.words(), &s.palette)),
                None,
            ),
            Ok(list) => {
                let count = Some(list.count.to_string());
                let end = list
                    .items
                    .iter()
                    .any(|item| matches!(item, ListItem::RemovedEnd(_)));
                let items = Rc::new(list.items);
                let keys = items.clone();
                // An empty list's look fills the scrolling viewport inside
                // the list's gutters, its padding at the end and the space
                // under its own row, less a card's height for anything
                // listed with it, such as the removed flows' switch.
                let others = items.len().saturating_sub(1) as f32;
                let room = super::empty_room(
                    pane,
                    &list_key(pane),
                    [2. * GUTTER, 12. + 8. + others * ROW_ESTIMATE],
                );
                let listed_for = scope.clone();
                let body = viewport(pane, list_key(pane)).child(
                    col()
                        .w_full()
                        .px(GUTTER)
                        .pb(S12)
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            items.len(),
                            ROW_ESTIMATE,
                            move |_: &App, i| slot(pane, &keys[i]).into(),
                            move |s: &App, i| {
                                col().w_full().pb(S8).child(rows::draw(
                                    s,
                                    pane,
                                    &listed_for,
                                    &items[i],
                                    room,
                                ))
                            },
                        )
                        // The rows change too when the pane moves to another
                        // group's Alfonso, or grows or shrinks past the
                        // height that shows its search and state filter.
                        .virtual_rows_version((
                            Shown::version(&s.data.flows),
                            Shown::version(&s.panes.flow_details),
                            Shown::version(&s.window().panes.flows),
                            s.fleet_model().now,
                            &scope,
                            narrowing,
                        )),
                );
                (watch_end(s, pane, &scope, body, end), count)
            }
        }
    };
    let controls = match narrowing {
        None => Some(controls::draw(s, pane)),
        Some(true) => Some(controls::narrowing(s, pane)),
        Some(false) => None,
    };
    Some(Drawn {
        body: col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .children(controls)
            .child(body),
        recessed: true,
        column: None,
        count,
        bare: false,
        trailing: None,
    })
}

fn list_key(pane: u64) -> String {
    format!("flows-{pane}")
}

fn slot(pane: u64, item: &ListItem) -> String {
    format!("flows-slot-{pane}-{}", item.key())
}

/// Forgets where every window last saw the removed flows' list end: the
/// shared list it belonged to has changed.
fn clear_end(s: &mut App) {
    for window in s.windows.iter() {
        *window.panes.flows.end.borrow_mut() = None;
    }
}

/// Switches the removed flows a list read for `scope` shows open or shut.
fn toggle_removed(s: &mut App, scope: &Scope) {
    let held = &mut *s.data.flows;
    held.show_removed = !held.show_removed;
    if held.show_removed
        && let Some(pages) = held.removed.get_mut(scope)
    {
        pages.error = None;
    }
    clear_end(s);
}

pub(super) fn code(words: impl Into<String>, p: &Palette) -> El {
    text(words.into())
        .font(TextStyle::new(11., REGULAR).lh(15.).mono())
        .color(p.ink_3)
        .min_w(0.)
        .wrap_anywhere()
}

pub(super) fn viewport(pane: u64, key: String) -> El {
    let fade = room(pane).map_or(FADE, |[_, h]| FADE.min((h - HEAD).max(0.) / 2.));
    col()
        .key(key)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(fade).linear().full_at(0.5))
}

pub(super) fn line(words: impl Into<String>, size: f32, weight: f32, colour: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(colour)
}

pub(super) fn caption(words: &str, p: &Palette) -> El {
    line(words.to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
}

pub(super) fn dot(tone: Tone, muted: Color, size: f32, p: &Palette) -> El {
    let fill = match tone {
        Tone::Muted => muted,
        Tone::Running => p.ok,
        Tone::Failed => p.danger,
        Tone::Approval => p.ink,
        Tone::Warning => p.warn,
    };
    el().size(size, size).radius(size / 2.).fill(fill)
}

pub(super) fn step_key(key: &Key) -> Option<isize> {
    Some(match key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "k" | "h") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        _ => return None,
    })
}

/// A key pressed in pane `pane`, which sits in the group of `agent` or in
/// no group. A pane in a group has no Templates tab and no Alfonso picker,
/// so their letters do nothing there, and `/` reaches its search only while
/// the pane is tall enough to show it.
pub fn key(s: &mut App, pane: u64, agent: Option<&str>, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    // As it is drawn: an Alfonso this computer doesn't know draws the
    // place's list.
    let group = agent.filter(|agent| s.agent(agent).is_some());
    let place = group.is_none();
    let held = &s.data.flows;
    let scope = scope_of(held, group);
    let flows_tab = !place || held.tab == Tab::Flows;
    match &ev.key {
        Key::Text(key) if key == "/" && (place || narrows(pane)) => {
            crate::ui::focus(tx, controls::search_key(pane))
        }
        Key::Text(key) if key == "t" && place => {
            let tab = if held.tab == Tab::Flows {
                Tab::Templates
            } else {
                Tab::Flows
            };
            controls::pick_tab(s, pane, tab, tx);
        }
        Key::Text(key) if key == "a" && place && flows_tab => controls::open_scope(s, pane, tx),
        Key::Text(key)
            if key == "e"
                && flows_tab
                && offers_removed(s, tx.window_key(), pane, group)
                && held
                    .lists
                    .get(&scope)
                    .and_then(|list| list.as_ref().ok())
                    .and_then(|list| list.removed_count)
                    .is_some_and(|count| count > 0) =>
        {
            toggle_removed(s, &scope);
            tx.scroll_into_view_in(
                list_key(pane),
                slot(
                    pane,
                    &ListItem::Removed {
                        count: 0,
                        open: false,
                    },
                ),
            );
        }
        _ => {
            let Some(by) = step_key(&ev.key) else {
                return false;
            };
            if !flows_tab {
                templates::step(s, pane, by, tx);
            } else if let Ok(list) = listed(s, tx.window_key(), pane, group) {
                let rows = list
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        ListItem::Flow(card) => Some((item, card)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if let Some(i) = step_index(
                    rows.len(),
                    rows.iter().position(|(_, card)| card.picked),
                    by,
                ) {
                    let (item, card) = rows[i];
                    let (id, slot) = (card.id.clone(), slot(pane, item));
                    super::sign_ins::flow_row_selected(s, &id, tx);
                    rules::pick(&mut s.data.flows, id);
                    tx.scroll_into_view_in(list_key(pane), slot);
                }
            }
        }
    }
    true
}

fn step_index(len: usize, current: Option<usize>, by: isize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match (current, by) {
        (_, isize::MIN) => 0,
        (_, isize::MAX) | (None, -1) => last,
        (None, _) => 0,
        (Some(at), by) => at.saturating_add_signed(by).min(last),
    })
}
