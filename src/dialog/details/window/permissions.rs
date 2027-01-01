//! A Fonso's permissions, read from the same inventory as the Permissions
//! place. The details keep only their search and reading position.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use alfonso_core::panes::permissions::{self, Row, View, Workers, display};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text_input};

use super::{BACK, Opened, PAGE, SCROLL, cards, draw, list_key, opened, opened_mut};
use crate::dialog::one_holder::Held;
use crate::dialog::permission_review::{self, Inside};
use crate::icons;
use crate::panes::permissions::{cards as permission_cards, details as place};
use crate::source::Data;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    BODY, CONTROL_LARGE, DETAILS_ROW_PAD, RADIUS_CONTROL, S6, S8, S12, S16, S24,
};
use crate::ui::{self, icon};

const SEARCH: &str = "details-permissions-search";
const RETRY: &str = "details-permissions-retry";
const WORKERS: &str = "details-permissions-workers";

#[derive(Default)]
pub(super) struct State {
    workers: Workers,
    search: TextEdit,
    scroll: Rc<Cell<f32>>,
    pub(super) visit: usize,
    pub(super) review: Option<(Inside, String)>,
}

pub(crate) fn machine<'a>(data: &'a Data, agent: &str) -> Option<&'a str> {
    let place = data.place_of(agent)?;
    (place.status == "held_elsewhere").then_some(())?;
    data.links.holder(Some(place))?;
    place.holder_box.as_deref()
}

pub(crate) fn in_sight(s: &App, owner: WindowId) -> Option<&str> {
    let shown = opened(s, owner)?;
    on_page(shown).then(|| shown.agent())
}

fn on_page(opened: &Opened) -> bool {
    opened.window.part == Part::Permissions
        && opened.archive.is_none()
        && matches!(opened.page, alfonso_core::panes::details_dialog::Page::Rows)
}

/// A control cannot act after the details close, the page changes, or the
/// Fonso is shown from a different computer or connection.
#[derive(Clone)]
pub(crate) struct Pressed {
    opening: String,
    visit: usize,
    agent: String,
    source: ShownSource,
    workers: Workers,
    key: String,
}

impl Pressed {
    fn new(s: &App, opened: &Opened, key: String) -> Self {
        Self {
            opening: opened.opening.clone(),
            visit: opened.window.permissions.visit,
            agent: opened.agent().to_owned(),
            source: s.data.shown_source(opened.agent()),
            workers: opened.window.permissions.workers,
            key,
        }
    }

    pub(crate) fn holds(&self, s: &App, window: WindowId) -> bool {
        opened(s, window).is_some_and(|shown| {
            on_page(shown)
                && shown.opening == self.opening
                && shown.window.permissions.visit == self.visit
        }) && self.source == s.data.shown_source(&self.agent)
            && !matches!(self.source, ShownSource::Unavailable(_))
    }

    pub(crate) fn can_open(&self, s: &App, window: WindowId) -> bool {
        self.holds(s, window)
            && s.windows.get(window).menu.is_none()
            && opened(s, window).is_some_and(|held| !has_review(held))
    }

    pub(crate) fn agent(&self) -> &str {
        &self.agent
    }
    pub(crate) fn key(&self) -> &str {
        &self.key
    }
    pub(crate) fn workers(&self) -> Workers {
        self.workers
    }
}

pub(crate) fn has_review(opened: &Opened) -> bool {
    opened.window.permissions.review.is_some()
}

pub(in crate::dialog::details) fn leave_review(opened: &mut Opened) {
    opened.window.permissions.review = None;
}

pub(crate) fn review(opened: &Opened) -> Option<&Inside> {
    Some(&opened.window.permissions.review.as_ref()?.0)
}

pub(crate) fn review_mut(opened: &mut Opened) -> Option<&mut Inside> {
    Some(&mut opened.window.permissions.review.as_mut()?.0)
}

pub(super) fn shown_review(opened: &Opened) -> Option<&Inside> {
    on_page(opened).then(|| review(opened)).flatten()
}

pub(crate) fn held(opened: &Opened) -> Option<Held> {
    shown_review(opened)?.held()
}

pub(crate) fn open_review(s: &mut App, pressed: &Pressed, review: Inside, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.permissions.review = Some((review, pressed.key.clone()));
        ui::focus_when_shown(tx, BACK);
        tx.instant();
    }
}

pub(crate) fn return_from_review(s: &mut App, tx: &mut Tx, sent: bool) -> bool {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return false;
    };
    let Some((_, focus)) = opened.window.permissions.review.take() else {
        return false;
    };
    ui::focus_when_shown(
        tx,
        if sent {
            list_key(Part::Permissions)
        } else {
            focus
        },
    );
    tx.instant();
    true
}

pub(super) fn count(s: &App, opened: &Opened) -> Option<usize> {
    permissions::count_for(place::held(s, opened.agent())?, opened.agent())
}

fn search(s: &InWindow, shown: &Opened) -> El {
    let p = &s.palette;
    let window = s.id();
    let edit = &shown.window.permissions.search;
    row()
        .key("details-permissions-search-box")
        .w_full()
        .min_w(0.)
        .h(CONTROL_LARGE)
        .shrink_by(0.)
        .gap(S6)
        .px(S8)
        .center_y()
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, S16, p.ink_3).a11y_hidden())
        .child(
            text_input(edit, BODY)
                .key(SEARCH)
                .label("Search permissions")
                .single_line()
                .placeholder("Search permissions", p.ink_3)
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .grow(1.)
                .min_w(0.)
                .no_focus_ring()
                .on_edit(move |s: &mut App| {
                    &mut opened_mut(s, window)
                        .expect("the field is in details")
                        .window
                        .permissions
                        .search
                })
                .on_input_change(|_: &mut App, tx| {
                    tx.scroll_to_instant(SCROLL, 0., 0.);
                })
                .on_input_key(|s: &mut App, ev, tx| {
                    if ev.mods != rune::Mods::default() {
                        return false;
                    }
                    if ev.key == Key::Escape
                        && let Some(opened) = opened_mut(s, tx.window_key())
                        && !opened.window.permissions.search.text.is_empty()
                    {
                        opened.window.permissions.search = TextEdit::default();
                        tx.scroll_to_instant(SCROLL, 0., 0.);
                        return true;
                    }
                    ev.key == Key::Enter
                }),
        )
}

fn query<'a>(s: &App, shown: &'a Opened) -> &'a str {
    if count(s, shown).is_some_and(rules::searches) {
        shown.window.permissions.search.text.trim()
    } else {
        ""
    }
}

enum Line {
    Text(String),
    Workers(permissions::WorkersSection),
    Permission(Vec<Row>),
    Removal(permissions::Notice),
    Retry,
}

impl Line {
    fn key(&self, at: usize) -> String {
        match self {
            Self::Permission(items) => row_key(&items[0]),
            Self::Workers(_) => WORKERS.to_owned(),
            Self::Retry => format!("{RETRY}-row"),
            _ => format!("details-permissions-line-{at}"),
        }
    }
}

fn row_key(row: &Row) -> String {
    format!(
        "details-permission-{}:{}-{}:{}-{}",
        row.id.module.len(),
        row.id.module,
        row.id.id.len(),
        row.id.id,
        row.index
    )
}

fn lines(s: &App, opened: &Opened, name: &str, window: WindowId) -> Vec<Line> {
    let query = query(s, opened);
    let view = place::view(s, window, opened.agent(), opened.window.permissions.workers);
    let mut list = match view {
        View::Reading => return vec![Line::Text(permissions::READING.into())],
        View::Failed(words) => return vec![Line::Text(words), Line::Retry],
        View::List(list) => *list,
    };
    let mut lines: Vec<Line> = list
        .saved
        .drain(..)
        .chain(list.missing.drain(..))
        .map(Line::Text)
        .collect();
    let query = display::Query::new(query);
    let groups = |groups: Vec<permissions::HolderGroup>, lines: &mut Vec<Line>| {
        for group in groups {
            let cards = display::groups(&group.rows)
                .map(|card| (card.len(), query.finds_card(card)))
                .collect::<Vec<_>>();
            let mut rows = group.rows.into_iter();
            for (len, visible) in cards {
                if visible {
                    lines.push(Line::Permission(rows.by_ref().take(len).collect()));
                } else {
                    rows.by_ref().take(len).for_each(drop);
                }
            }
            lines.extend(group.notices.into_iter().map(Line::Removal));
        }
    };
    groups(list.given, &mut lines);
    if let Some(mut workers) = list.workers {
        let held = std::mem::take(&mut workers.groups);
        lines.push(Line::Workers(workers));
        groups(held, &mut lines);
    }
    if list.empty.is_some() {
        lines.push(Line::Text(format!("{name} has no permissions yet.")));
    } else if query.active()
        && !list.catalog_incomplete
        && !lines
            .iter()
            .any(|line| matches!(line, Line::Permission(..) | Line::Workers(_)))
    {
        lines.push(Line::Text(permissions::NOTHING_FOUND.into()));
    }
    lines.extend(list.stale.map(|stale| Line::Text(stale.into())));
    let paired_failed = machine(&s.data, opened.agent())
        .and_then(|machine| s.data.permission_computer(machine))
        .is_some_and(|computer| computer.reach == permissions::elsewhere::Reach::Failed);
    if list.stale.is_some() || paired_failed {
        lines.push(Line::Retry);
    }
    lines
}

fn permission(
    s: &InWindow,
    items: &[Row],
    query: &display::Query,
    width: f32,
    pressed: &Pressed,
    tab: i32,
) -> El {
    let head = &items[0];
    let mut parts = items.iter().enumerate().map(|(offset, item)| {
        let key = row_key(item);
        let extras = if offset == 0 { items.len() - 1 } else { 0 };
        let mut line = item.presentation((offset > 0).then_some(head));
        if let Some(words) = place::unavailable(s, item)
            .filter(|words| !line.notes.iter().any(|note| note.words == *words))
        {
            line.notes.push(display::Note {
                words: words.into(),
                warning: true,
            });
        }
        let mut pressed = pressed.clone();
        pressed.key = format!("{key}-revoke");
        let control = place::revoke(s, item, &line, extras, pressed, tab);
        permission_cards::Part {
            key: format!("{key}-line"),
            line,
            control,
            help: None,
            copy: item.copy_details(s.zone()),
            reached: false,
            focusable: true,
        }
    });
    let first = parts.next().expect("a card has a head");
    permission_cards::draw(
        &s.palette,
        format!("{}-group", first.key),
        place::mark(s, head, S16),
        width,
        query,
        first,
        parts.collect(),
    )
}

fn controls(s: &App, opened: &Opened, window: WindowId) -> Vec<(String, Option<String>)> {
    let mut keys = Vec::new();
    if count(s, opened).is_some_and(rules::searches) {
        keys.push((SEARCH.into(), None));
    }
    for (at, line) in lines(s, opened, &opened.original.name, window)
        .into_iter()
        .enumerate()
    {
        let key = line.key(at);
        match line {
            Line::Permission(items) => {
                for item in items {
                    let line = row_key(&item);
                    let focus = if place::revokes(s, &item) {
                        "revoke"
                    } else {
                        "line"
                    };
                    keys.push((format!("{line}-{focus}"), Some(key.clone())));
                }
            }
            Line::Workers(_) => keys.push((key.clone(), Some(key))),
            Line::Retry => keys.push((RETRY.into(), Some(key))),
            _ => {}
        }
    }
    keys
}

pub(super) fn has_controls(s: &App, shown: &Opened, window: WindowId) -> bool {
    !controls(s, shown, window).is_empty()
}

pub(in crate::dialog::details) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window).filter(|opened| on_page(opened)) else {
        return false;
    };
    if has_review(opened) {
        return permission_review::key(s, ev, tx);
    }
    if ev.mods != rune::Mods::default()
        || !matches!(ev.key, Key::Up | Key::Down)
        || !tx.focus_within(PAGE)
    {
        return false;
    }
    let keys = controls(s, opened, window);
    if keys.is_empty() {
        return false;
    }
    let at = keys
        .iter()
        .position(|(key, _)| Some(key.as_str()) == tx.focused());
    let next = if ev.key == Key::Up {
        at.map_or(keys.len() - 1, |at| at.saturating_sub(1))
    } else {
        at.map_or(0, |at| (at + 1).min(keys.len() - 1))
    };
    let (key, line) = &keys[next];
    if let Some(line) = line {
        tx.scroll_into_view_in(SCROLL, line);
    }
    ui::focus_when_shown(tx, key);
    true
}

pub(super) fn scene(s: &mut App, revoke: bool) {
    if !s.sample() {
        return;
    }
    let window = s.windows.first_id();
    let Some(shown) = opened(s, window) else {
        return;
    };
    if !revoke {
        return;
    }
    let View::List(list) = place::view(s, window, shown.agent(), Workers::default()) else {
        return;
    };
    let item = list
        .given
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.id.id == "bot-orchard");
    let Some(item) = item else {
        return;
    };
    let key = row_key(item);
    if let Some(control) = &item.revoke {
        let pressed = Pressed::new(s, shown, format!("{key}-revoke"));
        // A linked permission opens a review without sending. The sample
        // has no connection and its input gate refuses every write.
        if item.has_dependents {
            place::press_revoke(
                s,
                (&control.grant, item.index),
                (None, None),
                &pressed,
                &mut Tx::default(),
            );
        }
    }
}

pub(super) fn content(s: &InWindow, shown: &Opened, name: &str, width: f32, tab: i32) -> El {
    let lines = Rc::new(lines(s, shown, name, s.id()));
    let keys = lines.clone();
    let rereading = s
        .data
        .permissions_retry_waiting(machine(&s.data, shown.agent()));
    let window = s.id();
    let pressed = Pressed::new(s, shown, String::new());
    let query = display::Query::new(query(s, shown));
    let scroll = shown.window.permissions.scroll.clone();
    let top = scroll.get();
    let list = col()
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            cards::ART + 2. * DETAILS_ROW_PAD + S8,
            move |_: &App, at| keys[at].key(at).into(),
            move |s: &App, at| {
                let s = InWindow::new(s, window);
                let line = &lines[at];
                let retry_row = matches!(line, Line::Retry);
                let item = match line {
                    Line::Text(words) => cards::under(&s, words.clone()),
                    Line::Removal(notice) => place::notice(&s, notice),
                    Line::Permission(items) => {
                        permission(&s, items, &query, width - 2. * S24, &pressed, tab)
                    }
                    Line::Workers(workers) => worker_control(&s, workers, tab),
                    Line::Retry => {
                        let button =
                            draw::quiet(&s, RETRY, "Try again", s.palette.ink_2, true, tab, retry)
                                .focus_on_press();
                        if rereading {
                            ui::action::dim_waiting(button)
                        } else {
                            button
                        }
                    }
                };
                col()
                    .w_full()
                    .min_w(0.)
                    .pb(S8)
                    .opacity(if rereading && !retry_row { 0.55 } else { 1. })
                    .child(item)
            },
        );
    col()
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .px(S24)
        .gap(S8)
        .children(
            count(s, shown)
                .is_some_and(rules::searches)
                .then(|| search(s, shown)),
        )
        .child(
            col()
                .key(SCROLL)
                .w_full()
                .min_w(0.)
                .min_h(0.)
                .grow(1.)
                .shrink()
                .pb(S16)
                .scroll(ScrollSpec::default())
                .on_scroll_offset(move |at| scroll.set(at.offset[1]))
                .on_mount(move |_: &mut App, tx| {
                    if top > 0. {
                        tx.scroll_to_instant(SCROLL, 0., top);
                    }
                })
                .child(list),
        )
}

fn retry(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    if let Some(machine) = machine(&s.data, opened.agent()).map(str::to_owned) {
        s.data.retry_paired_permissions(&machine);
    } else if matches!(s.data.shown_source(opened.agent()), ShownSource::Local) {
        s.data.retry_permissions_here();
    }
    s.wake_for_poll();
}

fn worker_control(s: &InWindow, workers: &permissions::WorkersSection, tab: i32) -> El {
    ui::pressable(
        row()
            .key(WORKERS)
            .w_full()
            .min_w(0.)
            .gap(S6)
            .center_y()
            .py(S8)
            .role("button")
            .label(&workers.label)
            .expanded(workers.open)
            .focusable(true)
            .tab_index(tab)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .child(
                icon(
                    if workers.open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    S12,
                    s.palette.ink_3,
                )
                .a11y_hidden(),
            )
            .child(cards::title(s, workers.heading.clone()).a11y_hidden())
            .child(cards::under(s, workers.explanation).shrink().a11y_hidden()),
        |s, tx| {
            if let Some(opened) = opened_mut(s, tx.window_key()) {
                opened.window.permissions.workers.toggle();
            }
            tx.instant();
        },
    )
}
