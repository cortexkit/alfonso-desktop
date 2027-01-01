//! The answers given on each computer, beside the standing permissions: the
//! tab in the pane, its list, and the question before a history is deleted.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::panes::permissions::history::{
    self as rules, Answers, Content, Face, Fact, Opened, Query, Row,
};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::{Component, Drawn, END, GUTTER, allowed_now, group_alfonso, room, scroll, step_key};
use crate::icons;
use crate::menu::{self, Item};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::answer_history::Sight;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::kit::{Choice, choice};
use crate::ui::scale::{
    BODY, CODE, LABEL, META, QUESTION, S2, S4, S6, S8, S10, S12, S16, TEXT, TITLE, TOOL_TAG,
    TOOL_TITLE,
};
use crate::ui::{self, avatar, icon};

use super::COLUMN;
use crate::ui::picker;
const ROW: f32 = 50.;
const TILE: f32 = 22.;
const RADIUS: f32 = 9.;
const ANSWERED_BY: &str = "Answered by";
const ALL_FONSOS: &str = "All Fonsos";

pub(crate) mod delete;
pub(crate) mod scenes;
mod waiting;

pub(crate) use waiting::poll_filters;

#[derive(Default)]
pub(super) struct State {
    panes: HashMap<u64, Pick>,
    /// The lists whose end is near the bottom of their pane.
    near: Rc<RefCell<HashMap<u64, Near>>>,
}

/// A list's end as it was drawn: which list, and how many answers it showed.
/// Older ones are read only while the list still ends there. Otherwise the
/// next layout says anew whether its end is near.
#[derive(Clone, PartialEq)]
struct Near {
    query: Query,
    shown: usize,
}

#[derive(Clone, Default)]
struct Pick {
    history: bool,
    answers: Answers,
    // Both tabs use the same selected Fonso. The filter also works without History.
    fonso: Option<rules::Whose>,
    open: Option<rules::Key>,
    reached: Option<rules::Key>,
    waiting: Option<waiting::Filter>,
}

fn state(s: &App, window: WindowId) -> &State {
    &s.windows.get(window).panes.permissions.history
}

fn picks<'a>(s: &'a mut App, pane: u64, tx: &Tx) -> &'a mut Pick {
    s.windows
        .get_mut(tx.window_key())
        .panes
        .permissions
        .history
        .panes
        .entry(pane)
        .or_default()
}

/// Whether the page has the tab: this computer's Approvals keeps a history.
pub(crate) fn offered(s: &App) -> bool {
    s.data.module_names.answer_history()
}

/// The list pane `pane` shows with these picks: in a Fonso's group only that
/// Fonso's answers.
fn query_of(pick: &Pick, group: Option<&str>) -> Query {
    Query {
        answered_by: pick.answers.by(),
        agent: group
            .map(str::to_owned)
            .or_else(|| pick.fonso.as_ref().map(|who| who.id.clone())),
    }
}

/// Whether the window `window` shows the tab.
pub(crate) fn shown_in(s: &App, window: WindowId) -> bool {
    s.shown_panes(window)
        .iter()
        .any(|(pane, component)| *component == Component::Permissions && active(s, window, *pane))
}

/// The lists the open windows show now, and which of them are scrolled so
/// near to their last row that older answers are wanted. A window that
/// shows the app's sample data reads nothing.
pub(crate) fn in_sight(s: &App) -> Sight {
    let mut sight = Sight::default();
    if s.sample() || !offered(s) {
        return sight;
    }
    for window in s.windows.ids() {
        let own = state(s, window);
        let root = &s.view_of(window).root;
        for (pane, component) in s.panes_in_sight(window) {
            if component != Component::Permissions || !active(s, window, pane) {
                continue;
            }
            let query = query_of(&own.panes[&pane], group_alfonso(root, pane));
            let near = own.near.borrow().get(&pane).is_some_and(|near| {
                let list = s.data.answer_history.lists.list(&query);
                near.query == query && list.is_some_and(|list| list.count() == near.shown)
            });
            if near {
                sight.older.insert(query.clone());
            }
            sight.lists.insert(query);
        }
    }
    sight
}

pub(super) fn active(s: &App, window: WindowId, pane: u64) -> bool {
    offered(s)
        && state(s, window)
            .panes
            .get(&pane)
            .is_some_and(|pick| pick.history)
}

pub(super) fn allowed_fonso(s: &App, window: WindowId, pane: u64) -> Option<&str> {
    Some(&only(s, window, pane)?.id)
}

/// The Fonso whose permissions alone pane `pane` shows because an answer led
/// there. A pane in a Fonso's group shows that Fonso's anyway.
pub(super) fn only(s: &App, window: WindowId, pane: u64) -> Option<&rules::Whose> {
    if group_alfonso(&s.view_of(window).root, pane).is_some() {
        return None;
    }
    state(s, window).panes.get(&pane)?.fonso.as_ref()
}

fn part(pane: u64, name: &str) -> String {
    format!("permission-history-{pane}-{name}")
}

fn entry_key(pane: u64, part: &str, key: &rules::Key) -> String {
    // Length-prefix the computer so separators inside either id cannot make
    // two computers' answers share a row.
    let computer = key.computer.as_deref().unwrap_or_default();
    format!(
        "permission-history-{pane}-{part}-{}:{computer}{}-{}",
        computer.len(),
        key.at_ms,
        key.entry
    )
}

fn row_key(pane: u64, key: &rules::Key) -> String {
    entry_key(pane, "row", key)
}

fn disclosure_key(pane: u64, key: &rules::Key) -> String {
    entry_key(pane, "disclose", key)
}

fn select(s: &mut App, pane: u64, history: bool, tx: &mut Tx) {
    let pick = picks(s, pane, tx);
    pick.history = history;
    if !history && pick.waiting.take().is_some() {
        pick.open = None;
        pick.reached = None;
    }
}

fn history_view(s: &App, pick: &Pick, query: &Query) -> rules::View {
    let held = &s.data.answer_history;
    rules::view(
        held.lists.list(query),
        &rules::Shown {
            query,
            narrowed: pick.fonso.is_some() || pick.answers == Answers::YourFonsos,
            open: pick.open.as_ref(),
            computers: &held.computers,
            this_device: held.this_device.as_deref(),
            fonso: &|id| s.agent(id).map(|agent| agent.name.clone()),
            now: s.fleet_model().now,
            zone: s.zone(),
        },
    )
}

pub(super) fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [_, h] = room(pane)?;
    let pick = state(s, s.id())
        .panes
        .get(&pane)
        .cloned()
        .unwrap_or_default();
    let group = group_alfonso(&s.view().root, pane);
    let query = query_of(&pick, group);
    let view = (offered(s) && pick.history).then(|| {
        pick.waiting.as_ref().map_or_else(
            || Rc::new(history_view(s, &pick, &query)),
            |filter| filter.view.clone(),
        )
    });
    let bar = offered(s).then(|| bar(s, pane, &pick));
    let mut drawn = match view {
        Some(view) => Drawn {
            body: history_list(s, pane, h, view, &pick, query),
            count: None,
            bare: false,
            trailing: None,
            recessed: true,
            column: Some(COLUMN + 2. * GUTTER),
        },
        None => allowed_now(s, pane)?,
    };
    let standalone = s.view().id == "Permissions";
    if standalone {
        drawn.count = None;
    }
    let mut heading = row()
        .w_full()
        .max_w(COLUMN + 2. * GUTTER)
        .px(GUTTER)
        .pt(S16)
        .pb(S8)
        .center_y()
        .gap(S8)
        .child(
            text("Permissions")
                .font(ui::scale::PAGE)
                .color(s.palette.ink)
                .role("heading"),
        )
        .children(
            drawn
                .count
                .take()
                .map(|n| text(n).font(BODY).color(s.palette.ink_3)),
        )
        .child(el().grow(1.));
    if group.is_none() {
        if standalone && !active(s, s.id(), pane) {
            heading = heading.flex_wrap().child(super::search::field(s, pane));
        }
        heading = heading.child(search_button(s, pane, &pick));
    }
    drawn.bare = true;
    drawn.body = col()
        .w_full()
        .h_full()
        .min_w(0.)
        .min_h(0.)
        .items_center()
        .child(heading)
        .children(bar)
        .child(drawn.body.grow(1.).shrink().min_h(0.));
    Some(drawn)
}

/// The "…" of the History tab, with what is done to a whole history.
fn more_button(s: &InWindow, pane: u64) -> El {
    let key = part(pane, "more");
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let button = action::compact_icon(&s.palette, "More", &icons::ELLIPSIS, true).key(key.clone());
    let page = s.view().id.clone();
    menu::trigger(
        ui::pressable(button, move |s, tx| {
            let delete = Item::action(rules::DELETE, move |s, tx| delete::open(s, pane, tx));
            menu::Opened::new(key.clone(), "History", vec![delete])
                .bound_to(page.clone(), Some(pane))
                .show(s, tx);
        }),
        open,
    )
}

fn bar(s: &InWindow, pane: u64, pick: &Pick) -> El {
    let on = pick.history;
    let tabs = choice(
        s,
        part(pane, "tabs"),
        "Permissions",
        &[Choice::text("Allowed now"), Choice::text("History")],
        usize::from(on),
        move |s, index, tx| {
            select(s, pane, index == 1, tx);
        },
    )
    .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        if ev.mods != Mods::default() || !matches!(ev.key, Key::Left | Key::Right) {
            return false;
        }
        if !tx.key_repeat() {
            select(s, pane, !on, tx);
        }
        true
    });
    let mut bar = row()
        .w_full()
        .min_w(0.)
        .max_w(COLUMN + 2. * GUTTER)
        .px(GUTTER)
        .pt(S6)
        .pb(S12)
        .gap(S8)
        .center_y()
        .justify_between()
        .flex_wrap()
        .child(tabs);
    if on {
        let answers = pick.answers;
        let items = move || {
            Answers::ALL
                .into_iter()
                .map(|value| {
                    Item::action(value.label(), move |s, tx| {
                        filters(s, pane, Some(value), None, tx)
                    })
                })
                .collect()
        };
        let mut controls = row()
            .min_w(0.)
            .shrink()
            .flex_wrap()
            .center_y()
            .gap(S6)
            .child(menu_button(
                s,
                pane,
                ANSWERED_BY,
                format!("{ANSWERED_BY}: {}", answers.label()),
                items,
                Answers::ALL.iter().position(|&value| value == answers),
            ));
        if !s.data.answer_history.offered.is_empty() {
            controls = controls.child(more_button(s, pane));
        }
        bar = bar.child(controls);
    }
    bar
}

fn search_button(s: &InWindow, pane: u64, pick: &Pick) -> El {
    let key = part(pane, "find-fonso");
    let open = picker::open_from(s, s.id(), &key);
    let name = pick
        .fonso
        .as_ref()
        .map_or(ALL_FONSOS, |who| who.name.as_str());
    let lead = pick
        .fonso
        .as_ref()
        .map(|who| picker::Lead::Creature(who.id.clone()))
        .unwrap_or(picker::Lead::Mark(&icons::SEARCH));
    picker::button(
        s,
        key,
        name,
        Some(lead),
        pick.fonso.as_ref().map_or_else(
            || format!("Find a Fonso: {name}"),
            |who| format!("Find a Fonso: {}", who.only()),
        ),
        open,
        move |s, tx| {
            let Some(window) = s.windows.id(tx.window_key()) else {
                return;
            };
            let opened = search(s, window, pane);
            picker::open(s, opened, tx);
        },
    )
}

fn search(s: &App, window: WindowId, pane: u64) -> picker::Opened {
    let picked = state(s, window)
        .panes
        .get(&pane)
        .and_then(|p| p.fonso.as_ref())
        .map(|who| who.id.as_str());
    let mut names: HashMap<_, _> = rules::fonsos(&s.data.answer_history.lists, picked)
        .into_iter()
        .collect();
    for agent in &s.model.agents {
        names.insert(agent.id.clone(), agent.name.clone());
    }
    let mut choices: Vec<_> = names
        .into_iter()
        .map(|(id, name)| rules::Whose { id, name })
        .collect();
    choices.sort_by_key(|who| (who.name.to_lowercase(), who.id.clone()));
    let mut rows = vec![picker::Row {
        label: ALL_FONSOS.into(),
        lead: picker::Lead::Mark(&icons::USERS),
        line: None,
        mark: None,
    }];
    rows.extend(
        choices
            .iter()
            .map(|who| picker::Row::fonso(who.id.clone(), who.name.clone())),
    );
    let selected = choices
        .iter()
        .position(|who| Some(who.id.as_str()) == picked)
        .map_or(0, |i| i + 1);
    picker::Opened::new(
        part(pane, "find-fonso"),
        picker::FONSOS,
        rows,
        Some(selected),
        move |s, at, tx| {
            let who = at.checked_sub(1).and_then(|i| choices.get(i)).cloned();
            filters(s, pane, None, Some(who), tx);
        },
    )
}

fn filters(
    s: &mut App,
    pane: u64,
    answers: Option<Answers>,
    fonso: Option<Option<rules::Whose>>,
    tx: &mut Tx,
) {
    let window = s.windows.get(tx.window_key());
    let old = window
        .panes
        .permissions
        .history
        .panes
        .get(&pane)
        .cloned()
        .unwrap_or_default();
    let mut pick = Pick {
        answers: answers.unwrap_or(old.answers),
        fonso: fonso.unwrap_or_else(|| old.fonso.clone()),
        ..old.clone()
    };
    if (pick.answers, &pick.fonso) == (old.answers, &old.fonso) {
        return;
    }
    if old.fonso != pick.fonso {
        tx.scroll_to_instant(super::viewport(pane), 0., 0.);
    }
    let group = group_alfonso(&s.view_of(tx.window_key()).root, pane);
    let chosen = query_of(&pick, group);
    let drawn = old
        .waiting
        .as_ref()
        .map_or_else(|| query_of(&old, group), |wait| wait.query.clone());
    pick.waiting = if pick.history && drawn != chosen && !waiting::ready(s, &chosen) {
        old.waiting
            .clone()
            .or_else(|| waiting::Filter::new(s, &old, drawn.clone(), tx))
    } else {
        None
    };
    if pick.waiting.is_none() && drawn != chosen {
        pick.open = None;
        pick.reached = None;
        tx.scroll_to_instant(part(pane, "scroll"), 0., 0.);
    }
    *picks(s, pane, tx) = pick;
    s.wake_for_poll();
}

fn menu_button(
    s: &InWindow,
    pane: u64,
    name: &'static str,
    words: String,
    items: impl Fn() -> Vec<Item> + Clone + 'static,
    checked: Option<usize>,
) -> El {
    let p = &s.palette;
    let key = part(pane, name);
    let showing = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let page = s.view().id.clone();
    let control = ui::filter_chip(row().gap(S4).min_w(0.).shrink(), showing, p)
        .key(key.clone())
        .role("button")
        .label(words.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .max_w(230.)
        .child(
            text(words)
                .font(TEXT)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 12., p.ink_3).a11y_hidden());
    menu::trigger(
        ui::pressable(control, move |s, tx| {
            menu::Opened::new(key.clone(), name, items())
                .bound_to(page.clone(), Some(pane))
                .checked(checked)
                .highlight_checked()
                .show(s, tx);
        }),
        showing,
    )
}

fn history_list(
    s: &InWindow,
    pane: u64,
    h: f32,
    view: Rc<rules::View>,
    pick: &Pick,
    query: Query,
) -> El {
    let p = &s.palette;
    let shown = match &view.content {
        Content::Rows(rows) => rows.len(),
        _ => 0,
    };
    let this_list_read = pick.waiting.as_ref().map_or_else(
        || waiting::local_answered(s, &query),
        |filter| filter.local_answered,
    );
    let unpaired = this_list_read
        .then(|| super::unpaired::line(s, pane, super::rules::unpaired::Entries::Answers))
        .flatten();
    let retried = query.clone();
    let content = match &view.content {
        Content::Rows(_) => list(s, pane, view.clone(), pick.reached.as_ref()),
        Content::Reading => skeleton(p),
        Content::Empty => empty_line(p, rules::EMPTY),
        Content::NoMatches => empty_line(p, rules::NO_MATCHES).child(ui::pressable(
            action::button(p, "Show all", Weight::Plain, Size::Compact, true),
            move |s, tx| {
                if !waiting::blocks(s, pane, tx) {
                    filters(s, pane, Some(Answers::Everybody), Some(None), tx);
                }
            },
        )),
        Content::Failed(reason) => empty_line(p, reason).child(ui::pressable(
            action::button(p, "Try again", Weight::Plain, Size::Compact, true)
                .key(part(pane, "retry")),
            move |s, _| {
                Shown::apply(&mut s.data.answer_history, |held| {
                    held.lists.retry(&retried)
                });
                s.wake_for_poll();
            },
        )),
    };
    let notices = view.notices.iter().map(|line| quiet(p, line).pb(S8));
    let viewport = scroll(part(pane, "scroll"), h).child(
        col()
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .pb(END)
            .items_center()
            .growth(GrowthSpec::default())
            .children(notices)
            .children(unpaired)
            .child(content)
            .children(view.reading_older.then(|| quiet(p, rules::OLDER).pt(S12)))
            .children(view.cut.then(|| quiet(p, rules::CUT).pt(S12))),
    );
    if let Some(wait) = &pick.waiting {
        viewport
            .role("group")
            .label("Answer history, busy")
            .opacity(wait.opacity())
    } else {
        note_end(s, pane, viewport, Near { query, shown })
    }
}

/// Has `viewport` note when the end of its list is within a screen of its
/// bottom. A draw only reads the app, so the poll asks for older answers.
fn note_end(s: &InWindow, pane: u64, viewport: El, end: Near) -> El {
    let ends = state(s, s.id()).near.clone();
    let wake = s.poll_waker();
    viewport.on_scroll_offset(move |at| {
        let height = at.viewport[1];
        let near = height > 0. && at.max[1] - at.offset[1] <= height + END;
        let mut ends = ends.borrow_mut();
        if !near {
            ends.remove(&pane);
        } else if ends.get(&pane) != Some(&end) {
            ends.insert(pane, end.clone());
            drop(ends);
            if let Some(wake) = &wake {
                wake();
            }
        }
    })
}

fn quiet(p: &Palette, line: &str) -> El {
    text(line)
        .font(TEXT)
        .color(p.ink_3)
        .w_full()
        .max_w(COLUMN)
        .min_w(0.)
        .wrap_anywhere()
}

fn empty_line(p: &Palette, line: &str) -> El {
    col()
        .w_full()
        .max_w(COLUMN)
        .min_w(0.)
        .items_center()
        .pt(S16)
        .gap(S8)
        .child(icon(&icons::CLOCK, TILE, p.ink_3).a11y_hidden())
        .child(
            text(line)
                .font(BODY)
                .color(p.ink_2)
                .min_w(0.)
                .wrap_anywhere()
                .align(rune::Align::Center),
        )
}

fn skeleton(p: &Palette) -> El {
    col()
        .w_full()
        .max_w(COLUMN)
        .min_w(0.)
        .radius(RADIUS)
        .role("status")
        .label("Reading answers…")
        .children((0..4).map(|at| {
            row()
                .w_full()
                .h(ROW)
                .min_w(0.)
                .center_y()
                .gap(S10)
                .px(S12)
                .fill(p.sheet)
                .border_sides([if at == 0 { 1. } else { 0. }, 1., 1., 1.], p.rule)
                .border_layout()
                .child(el().size(TILE, TILE).radius(TILE / 2.).fill(p.sheet_3))
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .gap(S6)
                        .child(
                            el().w(153. + 19. * at as f32)
                                .max_w(260.)
                                .h(S8)
                                .radius(S4)
                                .fill(p.sheet_3),
                        )
                        .child(el().w(95.).h(S6).radius(S4).fill(p.sheet_2)),
                )
                .a11y_hidden()
        }))
}

fn history_rows(view: &rules::View) -> &[Row] {
    match &view.content {
        Content::Rows(rows) => rows,
        _ => &[],
    }
}

fn list(s: &InWindow, pane: u64, view: Rc<rules::View>, reached: Option<&rules::Key>) -> El {
    let ring = super::super::ringed(s, pane, reached).cloned();
    let selected = super::super::selected(s, pane, reached).cloned();
    let keys = view.clone();
    let for_keyboard = view.clone();
    let len = history_rows(&view).len();
    let window = s.id();
    let mut list = col()
        .key(part(pane, "list"))
        .role("list")
        .label("Answer history")
        .focusable(true)
        .w_full()
        .min_w(0.)
        .max_w(COLUMN)
        .growth(GrowthSpec::default());
    if let Some(key) = &selected {
        list = list.active_descendant(disclosure_key(pane, key));
    }
    list.on_key(move |s, ev, tx| key(s, pane, history_rows(&for_keyboard), ev, tx))
        .virtual_rows(
            len,
            ROW,
            move |_: &App, at| row_key(pane, &history_rows(&keys)[at].key).into(),
            move |s, at| {
                let rows = history_rows(&view);
                let entry = &rows[at];
                let last = rows.get(at + 1).is_none_or(|next| next.day.is_some());
                let mut item = col()
                    .w_full()
                    .min_w(0.)
                    .role("listitem")
                    .label(spoken(entry))
                    .a11y_selected(selected.as_ref() == Some(&entry.key));
                if let Some(day) = &entry.day {
                    item = item.child(
                        text(day)
                            .font(TOOL_TAG)
                            .color(s.palette.ink_3)
                            .role("heading")
                            .label(day)
                            .pt(if at == 0 { S4 } else { S16 })
                            .pb(S6),
                    );
                }
                item.child(answer_row(
                    &InWindow::new(s, window),
                    pane,
                    entry,
                    last,
                    ring.as_ref() == Some(&entry.key),
                ))
            },
        )
        .virtual_overscan(0., 0.)
}

fn toggle(s: &mut App, pane: u64, key: rules::Key, tx: &mut Tx) {
    let pick = picks(s, pane, tx);
    if pick.waiting.is_some() {
        return;
    }
    pick.open = (pick.open.as_ref() != Some(&key)).then(|| key.clone());
    pick.reached = Some(key);
}

fn key(s: &mut App, pane: u64, rows: &[Row], ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || waiting::blocks(s, pane, tx) {
        return false;
    }
    if ev.key == Key::Escape {
        if picks(s, pane, tx).open.take().is_some() {
            ui::focus(tx, part(pane, "list"));
            return true;
        }
        return false;
    }
    if tx.focused() != Some(part(pane, "list").as_str()) {
        return false;
    }
    let pick = picks(s, pane, tx);
    let at = pick
        .reached
        .as_ref()
        .and_then(|key| rows.iter().position(|row| row.key == *key));
    if let Some(by) = step_key(&ev.key).filter(|_| !matches!(ev.key, Key::Text(_))) {
        if let Some(last) = rows.len().checked_sub(1) {
            let next = match (at, by) {
                (_, isize::MIN) | (None, 1) => 0,
                (_, isize::MAX) | (None, _) => last,
                (Some(at), by) => at.saturating_add_signed(by).min(last),
            };
            let key = rows[next].key.clone();
            tx.scroll_into_view_in(part(pane, "scroll"), row_key(pane, &key));
            pick.reached = Some(key);
        }
        return true;
    }
    if let (Key::Enter, Some(at)) = (&ev.key, at) {
        if !tx.key_repeat() {
            toggle(s, pane, rows[at].key.clone(), tx);
        }
        return true;
    }
    false
}

/// The picture at the start of a row: who asked, or whom or what it was
/// about.
fn face(s: &InWindow, face: &Face) -> El {
    let p = &s.palette;
    let mark = |glyph| icon(glyph, TILE, p.ink_3);
    let fonso = |id: &String| match s.agent(id) {
        Some(agent) => avatar(s, agent, TILE),
        // It is gone, or lives on a computer this app can't see.
        None => mark(&icons::USER),
    };
    match face {
        Face::Fonsos { ids, more: 0 } if ids.len() == 1 => fonso(&ids[0]),
        Face::Fonsos { ids, more } => row()
            .shrink_by(0.)
            .center_y()
            .gap(S2)
            .children(ids.iter().map(fonso))
            .children((*more > 0).then(|| {
                text(format!("+ {more}"))
                    .font(META)
                    .color(p.ink_3)
                    .nowrap()
                    .pl(S2)
            })),
        Face::QuickSession => mark(&icons::MESSAGE_SQUARE),
        Face::Service(name) => crate::panes::catalog::mark::package(s, name, TILE)
            .unwrap_or_else(|| mark(&icons::PLUG)),
        Face::Deleted => mark(&icons::CLOCK),
        Face::Nobody => mark(&icons::USER),
    }
}

/// An answer as its row and its button name it.
fn spoken(entry: &Row) -> String {
    let subject = subject(entry);
    let words: Vec<&str> = parts(entry, &subject)
        .into_iter()
        .filter(|words| !words.is_empty())
        .collect();
    let spoken = format!("{}, {}, {}", entry.summary, entry.time, words.join(" · "));
    if entry.about.is_empty() {
        spoken
    } else {
        format!("{spoken}, about {}", entry.about.join(", "))
    }
}

/// Whom the answer is about, with the job it was given for.
fn subject(entry: &Row) -> String {
    match &entry.job {
        Some(job) => format!("{} · {job}", entry.subject),
        None => entry.subject.clone(),
    }
}

/// The words of an answer's second line. An empty one is a part it doesn't have.
fn parts<'a>(entry: &'a Row, subject: &'a str) -> [&'a str; 4] {
    [
        subject,
        &entry.answer,
        &entry.who,
        entry.computer.as_deref().unwrap_or_default(),
    ]
}

fn answer_row(s: &InWindow, pane: u64, entry: &Row, last: bool, ring: bool) -> El {
    let p = &s.palette;
    let first = entry.day.is_some();
    let top = if first { RADIUS } else { 0. };
    let bottom = if last { RADIUS } else { 0. };
    let open = entry.opened.is_some();
    let subject = subject(entry);
    let quiet = |words: &str| text(words).font(META).color(p.ink_3).truncate();
    // Long names give way before the answer and the computer. A choice
    // supplied by a newer service can still be cut short if its own wording
    // is long, and so can a computer's name.
    let kept = |words: &str, style: TextStyle, most: f32| {
        let (width, _) = rune::text::measure(words, &[], style, None);
        width.ceil().min(most)
    };
    let given = |words: &str| (!words.is_empty()).then(|| quiet(words).min_w(0.).shrink());
    let answer = (!entry.answer.is_empty()).then(|| {
        text(&entry.answer)
            .key(entry_key(pane, "answer", &entry.key))
            .font(LABEL)
            .color(p.ink)
            .min_w(kept(&entry.answer, LABEL, 120.))
            .truncate()
    });
    let computer = entry.computer.as_deref().map(|words| {
        let least = kept(words, META, 80.);
        quiet(words).min_w(least).shrink()
    });
    let parts = [given(&subject), answer, given(&entry.who), computer];
    let mut line = row().min_w(0.).shrink().center_y().gap(S4);
    for (at, part) in parts.into_iter().flatten().enumerate() {
        if at > 0 {
            line = line.child(text("·").font(META).color(p.ink_3).nowrap());
        }
        line = line.child(part);
    }
    let control = row()
        .w_full()
        .h(ROW)
        .min_w(0.)
        .center_y()
        .gap(S10)
        .px(S12)
        .corners([
            top,
            top,
            if open { 0. } else { bottom },
            if open { 0. } else { bottom },
        ])
        .key(disclosure_key(pane, &entry.key))
        .role("button")
        .label(spoken(entry))
        .expanded(open)
        .focusable(true)
        .tab_index(-1)
        .cursor(Cursor::Pointer)
        .fill(if ring { p.neutral_wash } else { p.sheet })
        .hover_fill(p.sheet_2)
        .child(face(s, &entry.face).a11y_hidden())
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .a11y_hidden()
                .child(
                    text(&entry.summary)
                        .font(LABEL)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(line),
        )
        .child(text(&entry.time).font(META).color(p.ink_3).a11y_hidden())
        .child(
            icon(
                if open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                },
                12.,
                p.ink_3,
            )
            .a11y_hidden(),
        );
    let key = entry.key.clone();
    let control = ui::pressable(control, move |s, tx| {
        toggle(s, pane, key.clone(), tx);
        ui::focus(tx, part(pane, "list"));
    });
    col()
        .w_full()
        .min_w(0.)
        .corners([top, top, bottom, bottom])
        .fill(p.sheet)
        .border_sides([if first { 1. } else { 0. }, 1., 1., 1.], p.rule)
        .border_layout()
        .child(control)
        .children(entry.opened.as_ref().map(|opened| details(p, pane, opened)))
}

fn detail_text(value: &str, style: TextStyle, color: rune::Color) -> El {
    text(value)
        .font(style)
        .color(color)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

fn facts<'a>(p: &'a Palette, facts: &'a [Fact]) -> impl Iterator<Item = El> + 'a {
    facts.iter().map(|fact| {
        if fact.argument_lines {
            detail_pair(
                p,
                &fact.label,
                col().min_w(0.).children(
                    fact.value
                        .split('\n')
                        .map(|line| detail_text(line, CODE, p.ink)),
                ),
            )
        } else {
            pair(p, &fact.label, &fact.value, fact.code)
        }
    })
}

fn pair(p: &Palette, name: &str, value: &str, code: bool) -> El {
    detail_pair(
        p,
        name,
        detail_text(value, if code { CODE } else { QUESTION }, p.ink),
    )
}

fn detail_pair(p: &Palette, name: &str, value: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S12)
        .child(detail_text(name, QUESTION, p.ink_3).w(116.).min_w(62.))
        .child(value.grow(1.))
}

fn details(p: &Palette, pane: u64, opened: &Opened) -> El {
    let style = BODY;
    let caption = |words: &'static str| text(words).font(TITLE).color(p.ink);
    let mut body = col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S16)
        .py(S12)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout();
    if !opened.prompt.is_empty() {
        body = body.child(detail_text(&opened.prompt, style, p.ink));
    }
    body = body
        .children(facts(p, &opened.facts))
        .children(facts(p, &opened.details));
    if !opened.refused.is_empty() {
        body = body
            .child(caption("Not allowed").pt(S4))
            .children(facts(p, &opened.refused));
    }
    body = body
        .child(caption(opened.caption).pt(S4))
        .child(detail_text(&opened.answer, TOOL_TITLE, p.ink))
        .child(detail_text(&opened.when, style, p.ink_3))
        .children(
            opened
                .picked
                .as_ref()
                .map(|picked| pair(p, "Selected", picked, false)),
        )
        .children(
            opened
                .verified
                .then(|| pair(p, "Verify it’s you", "Confirmed", false)),
        )
        .children(
            opened
                .shortened
                .then(|| detail_text("Shortened when it was saved.", style, p.ink_3)),
        );
    if let Some(whose) = &opened.permissions {
        let fonso = whose.clone();
        body = body.child(
            row().child(ui::pressable(
                action::button(p, &whose.button(), Weight::Plain, Size::Compact, true)
                    .key(part(pane, "allowed")),
                move |s, tx| {
                    if waiting::blocks(s, pane, tx) {
                        return;
                    }
                    filters(s, pane, None, Some(Some(fonso.clone())), tx);
                    select(s, pane, false, tx);
                    ui::focus(tx, crate::holder::pane_key(pane));
                },
            )),
        );
    }
    body
}

#[cfg(test)]
tests_in! { panes: mod tests; }
