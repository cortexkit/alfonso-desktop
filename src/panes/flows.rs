//! The Flows and Templates lists, with one virtual row per visible entry.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::model::{Agent, Model};
use alfonso_core::panes::flows::{self as rules, ListItem, NameClock, Notice, Selection, Tone};
use alfonso_core::wire::flows::{Flows, Scope, StateFilter, Tab};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, el, text,
};

use super::{Drawn, GUTTER, HEAD, LINE_HEIGHT, note, room};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S8, S12};
use crate::ui::typed;
use crate::{
    palette::Palette,
    shown::{Shown, ShownBy},
    source::Data,
    state::App,
    ui::{REGULAR, SEMIBOLD},
    views::{Component, NodeView},
};

mod controls;
mod glyphs;
pub(crate) mod restore;
mod rows;
pub(crate) mod scenes;
mod scope;
pub(super) mod templates;
#[cfg(test)]
mod tests;
pub(crate) mod there_scenes;

pub(crate) use scope::{ScopeWait, chosen_scope, pending_scope, poll_scope};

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
    restore: restore::Window,
}

#[derive(PartialEq, Eq, Clone)]
struct RemovedEnd {
    view: String,
    pane: u64,
    scope: Scope,
    cursor: Cursors,
}

/// Where the removed flows read so far end on each computer that has more of
/// them: none for this one, a paired one by its fingerprint.
type Cursors = Vec<(Option<String>, String)>;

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

/// The flows a list read for `scope` shows, of this computer and the paired
/// ones.
pub(crate) fn sources<'a>(s: &'a App, scope: &Scope) -> rules::Sources<'a> {
    s.data.flow_sources(scope, None)
}

/// The flows among which `data` holds the place's pick: those of the picked
/// flow's computer alone, so no other computer's news builds its details
/// again. With nothing picked, all of them, as a details pane on its own then
/// shows a first one.
pub(crate) fn pick_sources(data: &Data) -> rules::Sources<'_> {
    let held = &data.flows;
    let on = held
        .picked
        .is_some()
        .then_some(held.picked_on.as_deref())
        .map(|on| data.flow_sources(&held.scope, Some(on)))
        .filter(|sources| !sources.list.is_empty());
    on.unwrap_or_else(|| data.flow_sources(&held.scope, None))
}

/// The flow the details in the window `which` show, with its computer.
pub(crate) fn picked(
    s: &App,
    which: impl Which,
) -> Option<(rules::Source<'_>, &alfonso_core::wire::flows::Flow)> {
    let selection = selection(s, which);
    picked_in(&s.data, &s.model, selection)
}

/// [`picked`] from `data` and `model`, for `selection`.
pub(super) fn picked_in<'a>(
    data: &'a Data,
    model: &Model,
    selection: Selection<'_>,
) -> Option<(rules::Source<'a>, &'a alfonso_core::wire::flows::Flow)> {
    let held = &data.flows;
    if !selection.alone && held.tab == Tab::Templates {
        return None;
    }
    rules::picked_over(held, &pick_sources(data), model, selection)
}

/// Picks the flow `id` of the paired computer `computer`, or of this one, in
/// the place. An Uninstall readied for any other flow is let go of.
pub(crate) fn pick(s: &mut App, computer: Option<&str>, id: String) {
    s.data.disarm_flows();
    if let Some(computer) = computer {
        let kept = id.clone();
        s.data.change_flows(Some(computer), |held| {
            held.opened_calls.retain(|(flow, _)| *flow == kept);
        });
    }
    rules::pick_on(&mut s.data.flows, computer, id);
}

/// Where the removed flows of `scope` read so far end on each computer.
fn cursors(s: &App, scope: &Scope) -> Cursors {
    let sources = sources(s, scope).list;
    let ends = sources.into_iter().filter_map(|source| {
        let cursor = source.held.removed.get(scope)?.cursor.clone()?;
        Some((source.computer.map(str::to_owned), cursor))
    });
    ends.collect()
}

/// Whether the window `which` last saw the end of the removed flows a list
/// read for `scope` shows, in a Flows pane still in sight, with more of
/// them to read.
pub(crate) fn removed_near(s: &App, which: impl Which, scope: &Scope) -> bool {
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
                && seen.cursor == cursors(s, scope)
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
    let sources = sources(s, &scope_of(held, group));
    match group {
        None => {
            let (query, clock) = (selection.query, selection.clock);
            rules::list_over(held, &sources, model, modules, query, clock)
        }
        Some(agent) => rules::group_list_over(
            held,
            &sources,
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

/// Shows `flow` of the paired computer `computer`, or of this one, picked in
/// the Flows place, in the window `tx` is for, as a link from elsewhere in
/// the app opens it: every Alfonso's flows, its group open and nothing typed
/// narrowing the list, so its row is in sight.
pub(crate) fn show(
    s: &mut App,
    computer: Option<&str>,
    flow: &alfonso_core::wire::flows::Flow,
    tx: &mut Tx,
) {
    scope::cancel(s);
    s.data.disarm_flows();
    rules::show_flow_on(&mut s.data.flows, computer, flow);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.flows;
    if !own.query.text.is_empty() {
        own.query = TextEdit::new("");
    }
    s.open_view_keyed(rules::SAVED_PLACE_ID, tx);
}

fn watch_end(s: &InWindow, pane: u64, scope: &Scope, scroll: El, present: bool) -> El {
    let end = s.window().panes.flows.end.clone();
    let cursor = if present {
        cursors(s, scope)
    } else {
        Vec::new()
    };
    if cursor.is_empty() {
        return scroll;
    }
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
    let sources = sources(s, &scope);
    let damaged: Vec<_> = sources
        .list
        .iter()
        .filter_map(|source| source.held.overview_damage.get(&scope))
        .collect();
    let templates = group.is_none() && held.tab == Tab::Templates;
    let waiting = s
        .panes
        .flow_scope
        .as_ref()
        .filter(|_| group.is_none() && !templates);
    let has_values = if templates {
        held.templates.as_ref().is_some_and(Result::is_ok)
    } else {
        sources
            .list
            .iter()
            .any(|source| source.held.lists.get(&scope).is_some_and(Result::is_ok))
    };
    let notices = || {
        damaged
            .iter()
            .map(|damage| super::damaged_notice(s, pane, "Automations", damage, has_values))
    };
    // Whether a pane in a group shows its search and state filter; none for
    // the place's list, which always does.
    let narrowing = group.map(|_| narrows(pane));
    let cards = || {
        if templates || group.is_some() || s.view().id != rules::SAVED_PLACE_ID {
            Vec::new()
        } else {
            restore::cards(s, pane, &sources, &scope)
        }
    };
    let (body, count) = if !damaged.is_empty() && !has_values {
        (
            viewport(pane, list_key(pane))
                .child(col().w_full().children(cards()).children(notices())),
            None,
        )
    } else if templates {
        let body = templates::list(s, pane);
        if damaged.is_empty() {
            (body, None)
        } else {
            (
                col().grow(1.).min_h(0.).children(notices()).child(body),
                None,
            )
        }
    } else {
        match listed(s, s.id(), pane, group) {
            Err(reason) => {
                let cards = cards();
                let note = col().px(GUTTER).child(note(reason.words(), &s.palette));
                let body = if cards.is_empty() {
                    note
                } else {
                    viewport(pane, list_key(pane)).child(col().w_full().children(cards).child(note))
                };
                (body, None)
            }
            Ok(list) => {
                let count = Some(list.count.to_string());
                let end = list
                    .items
                    .iter()
                    .any(|item| matches!(item, ListItem::RemovedEnd(_)));
                let groups = list
                    .items
                    .iter()
                    .any(|item| matches!(item, ListItem::Group(_)));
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
                let rows = col()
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
                                groups,
                                room,
                            ))
                        },
                    )
                    // The rows change too when the pane moves to another
                    // group's Alfonso, or grows or shrinks past the
                    // height that shows its search and state filter.
                    .virtual_rows_version((
                        Shown::version(&s.data.flows),
                        ShownBy::version(&s.data.flows_there),
                        Shown::version(&s.data.flow_computers),
                        Shown::version(&s.panes.flow_details),
                        Shown::version(&s.window().panes.flows),
                        s.fleet_model().now,
                        &scope,
                        narrowing,
                    ));
                let cards = cards();
                let content = if damaged.is_empty() && cards.is_empty() {
                    rows
                } else {
                    col()
                        .w_full()
                        .min_w(0.)
                        .children(cards)
                        .children(notices())
                        .child(rows)
                };
                let mut body = viewport(pane, list_key(pane)).child(content);
                if let Some(waiting) = waiting {
                    body = body
                        .role("group")
                        .label("Automations, busy")
                        .opacity(waiting.opacity());
                } else {
                    body = watch_end(s, pane, &scope, body, end);
                }
                (body, count)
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

pub(super) fn local_damage(s: &App, which: impl Which, pane: u64) -> bool {
    let scope = scope_of(&s.data.flows, group_of(s, which, pane));
    sources(s, &scope).list.iter().any(|source| {
        source
            .held
            .overview_damage
            .get(&scope)
            .is_some_and(alfonso_core::wire::DamagedRead::is_local)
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
    if held.show_removed {
        let failed = sources(s, scope).list.into_iter().filter(|source| {
            let pages = source.held.removed.get(scope);
            pages.is_some_and(|pages| pages.error.is_some())
        });
        let failed: Vec<Option<String>> = failed
            .map(|source| source.computer.map(str::to_owned))
            .collect();
        for computer in failed {
            s.data.change_flows(computer.as_deref(), |held| {
                if let Some(pages) = held.removed.get_mut(scope) {
                    pages.error = None;
                }
            });
        }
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
    crate::ui::scroll_fade(
        col()
            .key(key)
            .w_full()
            .grow(1.)
            .shrink()
            .min_h(0.)
            .scroll(ScrollSpec::default()),
        fade,
    )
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
    let slash = typed::sign(ev) == Some("/");
    if ev.mods != Mods::default() && !slash {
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
        _ if slash && (place || narrows(pane)) => crate::ui::focus(tx, controls::search_key(pane)),
        Key::Text(key) if key == "t" && place => {
            let tab = if held.tab == Tab::Flows {
                Tab::Templates
            } else {
                Tab::Flows
            };
            controls::pick_tab(s, pane, tab, tx);
        }
        Key::Text(key) if key == "a" && place && flows_tab => controls::open_scope(s, pane, tx),
        _ if place && flow_scope_blocks(s, tx.window_key(), pane) => return false,
        Key::Text(key)
            if key == "e"
                && flows_tab
                && offers_removed(s, tx.window_key(), pane, group)
                && sources(s, &scope).list.iter().any(|source| {
                    let list = source.held.lists.get(&scope);
                    list.and_then(|list| list.as_ref().ok())
                        .and_then(|list| list.removed_count)
                        .is_some_and(|count| count > 0)
                }) =>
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
                    let computer = card.computer.clone();
                    if computer.is_none() {
                        super::sign_ins::flow_row_selected(s, &id, tx);
                    }
                    pick(s, computer.as_deref(), id);
                    tx.scroll_into_view_in(list_key(pane), slot);
                }
            }
        }
    }
    true
}

fn flow_scope_blocks(s: &App, which: impl Which, pane: u64) -> bool {
    s.panes.flow_scope.is_some() && group_of(s, which, pane).is_none()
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
