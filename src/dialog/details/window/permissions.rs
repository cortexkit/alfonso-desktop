//! A Fonso's permissions, read from the same inventory as the Permissions
//! place. The details keep only their search, disclosure and reading position.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use alfonso_core::panes::permissions::{self, Row, View, Workers};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text_input};

use super::{BACK, Opened, PAGE, SCROLL, cards, draw, list_key, opened, opened_mut};
use crate::dialog::one_holder::Held;
use crate::dialog::permission_review::{self, Inside};
use crate::icons;
use crate::panes::permissions::details as place;
use crate::source::Data;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    BODY, CONTROL_LARGE, DETAILS_ROW_GAP, DETAILS_ROW_PAD, RADIUS_CONTROL, S2, S6, S8, S12, S16,
    S24,
};
use crate::ui::{self, icon};

const SEARCH: &str = "details-permissions-search";
const RETRY: &str = "details-permissions-retry";
const WORKERS: &str = "details-permissions-workers";

#[derive(Default)]
pub(super) struct State {
    workers: Workers,
    search: TextEdit,
    expanded: BTreeSet<String>,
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
    Permission(Box<Row>, Group),
    Removal(permissions::Notice),
    Retry,
}

#[derive(Clone, Copy)]
struct Group {
    joined: bool,
    more: bool,
    repeats_scope: bool,
}

impl Line {
    fn key(&self, at: usize) -> String {
        match self {
            Self::Permission(item, ..) => row_key(item),
            Self::Workers(_) => WORKERS.to_owned(),
            Self::Retry => RETRY.to_owned(),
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
    let view = place::view(
        s,
        window,
        opened.agent(),
        opened.window.permissions.workers,
        query,
    );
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
    let groups = |groups: Vec<permissions::HolderGroup>, lines: &mut Vec<Line>| {
        for group in groups {
            let mut rows = group.rows.into_iter().peekable();
            let mut joined = false;
            let mut first_scope = String::new();
            while let Some(row) = rows.next() {
                let more = rows.peek().is_some_and(|next| next.continues(&row));
                if !joined && more {
                    first_scope.clone_from(&row.scope);
                }
                let repeats_scope = joined && row.repeats_scope_of(&first_scope);
                lines.push(Line::Permission(
                    Box::new(row),
                    Group {
                        joined,
                        more,
                        repeats_scope,
                    },
                ));
                joined = more;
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
    } else if !query.is_empty()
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
    item: &Row,
    group: Group,
    open: bool,
    pressed: Pressed,
    tab: i32,
) -> El {
    use permissions::everywhere::Standing;
    let p = &s.palette;
    let key = row_key(item);
    let title = &item.subject;
    let mut state = Vec::new();
    let standing = match &item.standing {
        Some(Standing::No) => Some(permissions::everywhere::NOT_ALLOWED),
        Some(Standing::NoLocked) => Some(permissions::everywhere::NOT_ALLOWED_LOCKED),
        Some(
            Standing::NoThere { line }
            | Standing::Stopped { line, .. }
            | Standing::Waiting { line, .. },
        ) => Some(line.as_str()),
        None => item.refusal,
    };
    for words in [
        standing,
        item.danger,
        item.status.as_deref(),
        place::unavailable(s, item),
    ]
    .into_iter()
    .flatten()
    {
        if words != title && !state.contains(&words) {
            state.push(words);
        }
    }
    let Group {
        joined,
        more,
        repeats_scope,
    } = group;
    let summary = if repeats_scope {
        ""
    } else {
        [
            &*item.scope,
            item.installed_module.as_deref().unwrap_or(""),
            &item.detail,
        ]
        .into_iter()
        .find(|words| !words.is_empty() && *words != title)
        .unwrap_or_default()
    };
    let line = std::iter::once(summary)
        .filter(|words| !words.is_empty())
        .chain(state.iter().copied())
        .collect::<Vec<_>>()
        .join(" · ");
    let spoken = [title.as_str(), line.as_str()]
        .into_iter()
        .filter(|words| !words.is_empty())
        .collect::<Vec<_>>()
        .join(". ");
    let disclose = key.clone();
    let heading = ui::pressable(
        row()
            .key(format!("{key}-show"))
            .role("button")
            .label(spoken)
            .expanded(open)
            .focusable(true)
            .tab_index(tab)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(DETAILS_ROW_GAP)
            .center_y()
            .child(if joined {
                rune::el().w(cards::ART).shrink_by(0.).a11y_hidden()
            } else {
                cards::picture(s, place::mark(s, item, S16))
            })
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .a11y_hidden()
                    .child(cards::title(s, title.clone()))
                    .children((!line.is_empty()).then(|| {
                        rune::text(line)
                            .font(crate::ui::scale::TEXT)
                            .color(p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            )
            .child(
                icon(
                    if open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    S12,
                    p.ink_3,
                )
                .a11y_hidden(),
            ),
        move |s, tx| {
            if let Some(opened) = opened_mut(s, tx.window_key()) {
                let expanded = &mut opened.window.permissions.expanded;
                if !expanded.remove(&disclose) {
                    expanded.insert(disclose.clone());
                }
            }
            tx.instant();
        },
    );
    let mut detail = Vec::new();
    let shared = match &item.shared {
        Some(permissions::SharedRow::Card(card)) => Some(card),
        _ => None,
    };
    for words in [
        Some(item.detail.as_str()),
        item.unchecked.as_deref(),
        item.only.as_deref(),
        item.problem.as_deref(),
        shared.map(|card| card.summary.as_str()),
        shared.and_then(|card| card.note),
        shared.and_then(|card| card.message),
        shared
            .filter(|card| card.incomplete)
            .map(|_| permissions::INCOMPLETE),
    ]
    .into_iter()
    .flatten()
    {
        if !words.is_empty()
            && words != title
            && words != summary
            && !state.contains(&words)
            && !detail.contains(&words)
        {
            detail.push(words);
        }
    }
    let rounded = crate::ui::scale::RADIUS_PANEL;
    let base = if joined || more {
        col()
            .w_full()
            .min_w(0.)
            .shrink_by(0.)
            .fill(p.sheet)
            .corners([
                if joined { 0. } else { rounded },
                if joined { 0. } else { rounded },
                if more { 0. } else { rounded },
                if more { 0. } else { rounded },
            ])
            .border_sides(
                [
                    if joined { 0. } else { 1. },
                    1.,
                    if more { 0. } else { 1. },
                    1.,
                ],
                p.rule,
            )
            .border_layout()
    } else {
        cards::card(s)
    };
    base.children(joined.then(|| cards::line(s)))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .px(S16)
                .py(DETAILS_ROW_PAD)
                .gap(S12)
                .center_y()
                .child(heading)
                .children(place::revoke(s, item, pressed, tab)),
        )
        .children(open.then(|| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .px(S16)
                .pb(S12)
                .children(detail.into_iter().map(|words| cards::under(s, words)))
                .children(place::computers(s, item))
        }))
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
            Line::Permission(item, ..) => {
                keys.push((format!("{key}-show"), Some(key.clone())));
                if place::revokes(s, &item) {
                    keys.push((format!("{key}-revoke"), Some(key)));
                }
            }
            Line::Workers(_) | Line::Retry => keys.push((key.clone(), Some(key))),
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
    let View::List(list) = place::view(s, window, shown.agent(), Workers::default(), "") else {
        return;
    };
    let item = list
        .given
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.id.id == if revoke { "bot-orchard" } else { "draft-mail" });
    let Some(item) = item else {
        return;
    };
    let key = row_key(item);
    if revoke {
        let Some(control) = &item.revoke else {
            return;
        };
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
    } else if let Some(shown) = opened_mut(s, window) {
        shown.window.permissions.expanded.insert(key);
    }
}

pub(super) fn content(s: &InWindow, shown: &Opened, name: &str, tab: i32) -> El {
    let lines = Rc::new(lines(s, shown, name, s.id()));
    let keys = lines.clone();
    let window = s.id();
    let pressed = Pressed::new(s, shown, String::new());
    let expanded = shown.window.permissions.expanded.clone();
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
                let key = line.key(at);
                let mut pressed = pressed.clone();
                pressed.key = format!("{key}-revoke");
                let item = match line {
                    Line::Text(words) => cards::under(&s, words.clone()),
                    Line::Removal(notice) => place::notice(&s, notice),
                    Line::Permission(item, group) => {
                        permission(&s, item, *group, expanded.contains(&key), pressed, tab)
                    }
                    Line::Workers(workers) => worker_control(&s, workers, tab),
                    Line::Retry => {
                        draw::quiet(&s, RETRY, "Try again", s.palette.ink_2, true, tab, retry)
                    }
                };
                col()
                    .w_full()
                    .min_w(0.)
                    .pb(
                        if matches!(line, Line::Permission(_, Group { more: true, .. })) {
                            0.
                        } else {
                            S8
                        },
                    )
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
        s.data.force_permission_read(false);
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
