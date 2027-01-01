//! An Alfonso's delegated work, with filters and the order in which it was launched.

use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::model::{Agent, Work};
use alfonso_core::panes::empty::Quiet;
use alfonso_core::panes::work::{self, Chip, Filter, Form, Kind, KindCell, Phase, Shown, Tone};
use rune::{
    Align, Color, Cursor, El, GrowthSpec, Icon, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx,
    col, el, row, text,
};

use super::{Drawn, detail_end, room};

mod waiting;

use crate::icons;
use crate::palette::Palette;
use crate::source::agent_reads::Page;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CARD, S2, S6, S10, S12};
use crate::ui::{REGULAR, SEMIBOLD, icon, label};
use crate::views::{Component, Node};
pub(crate) use waiting::{poll as poll_filter, reads as pending_reads};

pub(crate) mod scenes;

const GUTTER: f32 = 14.;
const END: f32 = 14.;
const STRIP_GAP: f32 = 12.;
const ROW_X: f32 = 8.;
const CARD_Y: f32 = 10.;
const FADE: f32 = 18.;
const CHIPS_H: f32 = 24.;
const KIND_W: f32 = 16.;
const STATE_W: f32 = 16.;
const AGE_W: f32 = 30.;
const MODEL_W: f32 = 170.;
const INDENT: f32 = 18.;
/// Heights a row is estimated at until it is built: one line, and what its
/// second line adds.
const ROW_HEIGHT: f32 = 34.;
const DETAIL_HEIGHT: f32 = 21.;

/// Each pane keeps its own filter and cursor, even while the strip hides the list.
/// Each window keeps its own (in its `PaneViews`), with the display scale
/// it last drew the list at.
#[derive(Default)]
pub struct State {
    selections: HashMap<u64, Selection>,
    waiting: HashMap<u64, waiting::Reading>,
    scale: Option<f32>,
}

#[derive(Clone, Copy, Default)]
struct Selection {
    filter: Filter,
    cursor: Option<usize>,
}

impl State {
    pub(super) fn page_kind(&self, pane: u64) -> Option<&'static str> {
        self.selection(pane).filter.wire()
    }

    fn selection(&self, pane: u64) -> Selection {
        self.selections.get(&pane).copied().unwrap_or_default()
    }

    fn select(&mut self, pane: u64, filter: Filter) {
        let selected = self.selections.entry(pane).or_default();
        filter.select(&mut selected.filter, &mut selected.cursor);
    }

    fn reading_in(&self, pane: u64, agent: &str) -> Option<&waiting::Reading> {
        self.waiting.get(&pane).filter(|wait| wait.for_agent(agent))
    }
}

pub(super) fn kind_icon(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Mason => &icons::HAMMER,
        Kind::Sidekick => &icons::SEARCH,
        Kind::Athena => &work_icons::LANDMARK,
        Kind::Campaign => &work_icons::MAP,
    }
}

fn phase_icon(phase: Phase) -> &'static Icon {
    match phase {
        Phase::Running => &work_icons::CIRCLE_PLAY,
        Phase::Done => &icons::CIRCLE_CHECK,
        Phase::Delivered => &icons::INBOX,
        Phase::Waiting => &icons::CLOCK,
        Phase::OnOwner | Phase::WorkerWaiting => &work_icons::HOURGLASS,
        Phase::Paused => &work_icons::CIRCLE_PAUSE,
        Phase::Failed => &icons::CIRCLE_X,
        Phase::Stopped | Phase::Skipped => &work_icons::CIRCLE_SLASH,
        Phase::Other => &work_icons::CIRCLE_ELLIPSIS,
    }
}

fn colour(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Warning => p.warn,
        Tone::Danger => p.danger,
        Tone::Secondary => p.ink_2,
        Tone::Muted => p.ink_3,
    }
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    let own = &s.window().panes.work;
    let waiting = own.reading_in(pane, &agent.id);
    let items = waiting
        .map(|wait| &wait.items[..])
        .or_else(|| work::available(s.agent_model(&agent.id).work(), !s.sample()));
    let Some(items) = items else {
        s.window().panes.detail_end.clear(pane);
        let why = s.data.details_notice(&agent.id);
        return Some(super::notice(s, pane, Component::Work, &why));
    };
    let form = work::form(room(pane));
    let selection = own.selection(pane);
    let drawn = waiting.map_or(selection, |wait| wait.previous);
    let rows = work::shown(items, drawn.filter);
    let p = &s.palette;
    let bare = form == Form::Strip;
    let body = if bare {
        s.window().panes.detail_end.clear(pane);
        row()
            .key(format!("work-strip-{pane}"))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .center_y()
            .gap(STRIP_GAP)
            .px(GUTTER)
            .child(strip_title(s, pane))
            .child(label(
                work::strip_words(items, rows.len()),
                12.5,
                REGULAR,
                p.ink_2,
            ))
    } else {
        col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .gap(S6)
            .child(chips(
                &agent.id,
                pane,
                items,
                selection.filter,
                waiting.is_some_and(|wait| wait.named),
                p,
            ))
            .child(list(s, pane, agent, &rows, drawn, form, waiting))
            .on_drawn_layout_tx(move |s: &mut App, _, tx| {
                let scale = Some(tx.scale());
                // A window that has just closed can still lay out its
                // last frame; it keeps nothing.
                let Some(window) = s.windows.live_mut(tx.window_key()) else {
                    return;
                };
                if window.panes.work.scale == scale {
                    tx.live_only();
                } else {
                    window.panes.work.scale = scale;
                }
            })
    };
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: (!bare).then(|| work::header(items)),
        bare,
        // The chips sit below the title and stay put while the list scrolls.
        trailing: None,
    })
}

fn tabs_in(node: &Node, pane: u64) -> Option<&[Component]> {
    match node {
        Node::Pane { id, tabs, .. } if *id == pane => Some(tabs),
        Node::Split { children, .. } => {
            children.iter().find_map(|child| tabs_in(&child.node, pane))
        }
        Node::Group { root, .. } => tabs_in(root, pane),
        _ => None,
    }
}

/// A bare strip still needs the holder's title or tabs to let the person switch away.
fn strip_title(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let component = Component::Work;
    let Some(tabs) = tabs_in(&s.view().root, pane).filter(|tabs| tabs.contains(&component)) else {
        return label(component.title().to_uppercase(), 10.5, SEMIBOLD, p.ink_3);
    };
    row()
        .key(format!("tabs-{pane}"))
        .role("tablist")
        .label("What this pane shows")
        .focus_group()
        .gap(S12)
        .center_y()
        .children(tabs.iter().map(|&tab| {
            let on = tab == component;
            label(
                tab.tab_title().to_uppercase(),
                10.5,
                SEMIBOLD,
                if on { p.ink } else { p.ink_3 },
            )
            .key(format!("tab-{pane}-{}", tab.tab_title().to_lowercase()))
            .role("tab")
            .label(tab.tab_title())
            .focusable(true)
            .focus_selected(on)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.show_tab(tx.window_key(), pane, tab);
            })
        }))
}

fn chips(agent: &str, pane: u64, items: &[Work], filter: Filter, named: bool, p: &Palette) -> El {
    let chip = |Chip {
                    choice,
                    kind,
                    words,
                    count,
                    label: name,
                }: Chip| {
        let on = filter == choice;
        let ink = if on { p.ink } else { p.ink_2 };
        let agent = agent.to_owned();
        let button = row()
            .key(format!("work-filter-{pane}-{}", words.to_lowercase()))
            .role("button")
            .label(name)
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(-1)
            .cursor(Cursor::Pointer)
            .gap(5.)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                waiting::choose(s, pane, &agent, choice, tx);
            })
            .children(kind.map(|kind| icon(kind_icon(kind), 12., ink)))
            .child(label(words, 11.5, REGULAR, ink))
            .children(count.map(|count| label(count, 11.5, REGULAR, ink)));
        crate::ui::filter_chip(button, on, p)
    };
    let key = format!("work-filters-{pane}");
    let group = format!("work-filter-chips-{pane}");
    let row = row()
        .key(group.clone())
        .gap(S6)
        .h(CHIPS_H)
        .children(work::chips(items).map(chip));
    let cue = named.then(|| filter_reading(&key, &group, p)).flatten();
    let fade = fade_height(&key, true);
    el().w_full()
        .h(CHIPS_H)
        .px(GUTTER)
        .child(
            crate::ui::scroll_fade(el().key(key).grow(1.).min_w(0.).h(CHIPS_H).scroll_x(), fade)
                .child(row),
        )
        .children(cue)
}

const READING_ROOM: f32 = 58.;

fn filter_reading(view: &str, chips: &str, p: &Palette) -> Option<El> {
    let span = |key| rune::memo::layout_with(key, |rect| rect);
    let ([x, _, width, _], [left, _, occupied, _]) = span(view).zip(span(chips))?;
    // Chips use a horizontal scroller on narrow panes. Only draw over a
    // measured empty end; the cue must not cover an off-screen chip on scroll.
    (x + width - left - occupied >= READING_ROOM).then(|| {
        row()
            .absolute(width + GUTTER - READING_ROOM, 0.)
            .w(READING_ROOM)
            .h(CHIPS_H)
            .justify_end()
            .center_y()
            .a11y_hidden()
            .child(
                text("Reading…")
                    .font(crate::ui::scale::META)
                    .color(p.ink_3)
                    .nowrap(),
            )
    })
}

fn fade_height(key: &str, horizontal: bool) -> f32 {
    let limit = if horizontal { FADE * 2. } else { FADE };
    rune::memo::layout_size(key).map_or(limit, |[w, h]| {
        limit.min((if horizontal { w } else { h }) / 2.)
    })
}

fn list(
    s: &InWindow,
    pane: u64,
    agent: &Agent,
    rows: &[Shown<'_>],
    selection: Selection,
    form: Form,
    waiting: Option<&waiting::Reading>,
) -> El {
    let (name, agent) = (agent.name.as_str(), agent.id.as_str());
    let p = &s.palette;
    let scale = s.window().panes.work.scale.unwrap_or(1.);
    let kind = selection.filter.wire();
    let page = Page::Work(agent.to_owned(), kind);
    let params = (!s.sample()).then(|| s.data.detail_page(&page)).flatten();
    let older = s.data.older_work(agent, kind);
    let more_coming = params.is_some() || older.is_some_and(|older| older.reading);
    let failed = older.and_then(|older| older.failed.as_deref());
    // The row the arrows reached shows its ring only while the pane holds
    // the keyboard.
    let ring = super::ringed(s, pane, selection.cursor);
    let note = |words| {
        el().px(ROW_X)
            .py(CARD_Y)
            .child(work_text(words, 12.5, p.ink_3, scale).wrap())
    };
    let key = viewport_key(pane);
    // An empty list's look stands in the scrolling viewport, inside the
    // list's gutters and its padding at the end.
    let room = super::empty_room(pane, &key, [2. * (GUTTER - ROW_X), END]);
    let content = col()
        .w_full()
        .px(GUTTER - ROW_X)
        .pb(END)
        .children(
            work::empty_words(
                selection.filter,
                rows.is_empty() && failed.is_none(),
                more_coming,
                name,
            )
            .map(|quiet| match quiet {
                Quiet::Empty(empty) => super::empty(p, &icons::HAMMER, &empty, room, |short| {
                    note(short.to_owned())
                }),
                Quiet::Line(words) => note(words.to_owned()),
            }),
        )
        .children((!rows.is_empty()).then(|| {
            let look = (selection, ring, form, scale);
            built_rows(
                s.id(),
                pane,
                agent,
                rows,
                waiting.map(|wait| wait.items.clone()),
                look,
            )
        }))
        .children(failed.map(|reason| note(work::older_failed(reason))))
        .child(detail_end::marker());
    let fade = fade_height(&key, false);
    let viewport = crate::ui::scroll_fade(
        col()
            .key(key)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default()),
        fade,
    )
    .child(content);
    if let Some(wait) = waiting {
        viewport
            .role("group")
            .label("Work list, busy")
            .opacity(if wait.faded { 0.55 } else { 1. })
    } else {
        detail_end::watch(s, pane, viewport, page, params, END)
    }
}

/// The ids of the models that the list of `agent`'s work names, each once. All of
/// the list's rows are asked for together, so scrolling finds the names there.
pub(crate) fn model_ids(s: &App, agent: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for work in s.model.work.get(agent).into_iter().flatten() {
        if let Some(model) = &work.model
            && !ids.contains(model)
        {
            ids.push(model.clone());
        }
    }
    ids
}

/// The rows, of which only those near sight are built.
fn built_rows(
    window: WindowId,
    pane: u64,
    agent: &str,
    rows: &[Shown<'_>],
    snapshot: Option<Rc<[Work]>>,
    (selection, ring, form, scale): (Selection, Option<usize>, Form, f32),
) -> El {
    // Each row's place in the read list, how deep it is nested, and whether
    // it has a second line.
    let places: Rc<[(usize, usize, bool)]> = rows
        .iter()
        .map(|row| (row.at, row.depth, work::has_second_line(row.work, form)))
        .collect();
    let keys: Rc<[String]> = rows
        .iter()
        .enumerate()
        .map(|(at, row)| row_key(pane, row.work, at))
        .collect();
    let (named, heights, agent) = (keys.clone(), places.clone(), agent.to_owned());
    col()
        .key(format!("work-rows-{pane}"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            ROW_HEIGHT,
            move |_: &App, at| named[at].clone().into(),
            move |s: &App, at| {
                let s = &InWindow::new(s, window);
                let (from, depth, _) = places[at];
                let Some(item) = snapshot
                    .as_deref()
                    .or_else(|| s.agent_model(&agent).work())
                    .and_then(|all| all.get(from))
                else {
                    return el();
                };
                let (now, names) = (s.fleet_model().now, &s.data.model_names);
                let words = work::line(item, depth, form, names, now, s.zone());
                let card = work_row(words, &item.id, depth, ring == Some(at), &s.palette, scale);
                pressed(card, pane, &agent, selection.filter, item)
            },
        )
        .virtual_rows_version(&keys)
        .virtual_row_estimates(move |_: &App, at| {
            ROW_HEIGHT + if heights[at].2 { DETAIL_HEIGHT } else { 0. }
        })
        .virtual_overscan(0.5, 0.25)
}

/// The key of a row. A piece of work keeps it as newer work comes in above,
/// so the rows in sight stay where they are. The design sample's work has no
/// ids, and its rows are named by their place `at`.
fn row_key(pane: u64, work: &Work, at: usize) -> String {
    if work.id.is_empty() {
        format!("work-{pane}-{at}")
    } else {
        format!("work-{pane}-{}-{}", work.kind, work.id)
    }
}

fn viewport_key(pane: u64) -> String {
    format!("work-list-{pane}")
}

/// The key of the row at `at` in pane `pane` of the first window.
#[cfg(test)]
pub(crate) fn row_key_at(s: &App, pane: u64, at: usize) -> String {
    use crate::views::NodeView as _;

    let root = &s.view_of(crate::state::FIRST).root;
    let (_, agent) = root.pane_subject(pane).expect("a Fonso's pane");
    let filter = s.windows.first().panes.work.selection(pane).filter;
    row_key(pane, work::shown(&s.model.work[agent], filter)[at].work, at)
}

/// The row with what a press on it opens.
fn pressed(card: El, pane: u64, agent: &str, drawn: Filter, item: &Work) -> El {
    use alfonso_core::panes::work_side::{Opening, opening};
    let Some(opening) = opening(item) else {
        return card;
    };
    let transcript = matches!(opening, Opening::Transcript(_));
    let (agent, item) = (agent.to_owned(), item.clone());
    card.focusable(transcript)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let own = &s.windows.get(tx.window_key()).panes.work;
            if own.selection(pane).filter != drawn || own.reading_in(pane, &agent).is_some() {
                return;
            }
            if transcript {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            }
            crate::dialog::work::open_item(s, &agent, &item, tx);
        })
}

/// Rounds line heights to device pixels before stacking rows.
fn work_text(words: impl Into<String>, size: f32, colour: Color, scale: f32) -> El {
    let leading = (1. + 5_f32.sqrt()) / 2.;
    let height = (size * leading * scale - 0.5).ceil() / scale;
    text(words.into())
        .font(TextStyle::new(size, REGULAR).lh(height))
        .color(colour)
}

fn kind_cell(kind: KindCell<'_>, p: &Palette, scale: f32) -> El {
    match kind {
        KindCell::Icon(kind) => row()
            .w(KIND_W)
            .center()
            .child(icon(kind_icon(kind), 13., p.ink_2)),
        KindCell::Words(words) => work_text(words, 10.5, p.ink_2, scale).nowrap(),
    }
}

fn state_cell(id: &str, phase: Phase, state: &str, p: &Palette) -> El {
    let cell = row()
        .w(STATE_W)
        .center()
        .role("img")
        .label(state)
        .help(state)
        .child(icon(phase_icon(phase), 13., colour(work::tone(phase), p)));
    if id.is_empty() {
        cell
    } else {
        cell.key(format!("work-state-{id}"))
    }
}

fn work_row(
    words: work::Line<'_>,
    id: &str,
    depth: usize,
    reached: bool,
    p: &Palette,
    scale: f32,
) -> El {
    let depth = depth as f32 * INDENT;
    let line = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .pl(depth)
        .child(kind_cell(words.kind, p, scale))
        .child(
            work_text(words.title, 12.5, p.ink, scale)
                .grow(1.)
                .truncate(),
        )
        .children(words.detail.inline.map(|detail| {
            work_text(detail, 11., p.ink_3, scale)
                .w(MODEL_W)
                .truncate()
                .min_w(MODEL_W)
        }))
        .child(state_cell(id, words.phase, &words.state, p))
        .child(
            work_text(words.age, 11., p.in_words(colour(words.age_tone, p)), scale)
                .w(AGE_W)
                .align(Align::End)
                .nowrap(),
        );
    let card = col()
        .w_full()
        .px(ROW_X)
        .py(S6)
        .gap(S2)
        .radius(RADIUS_CARD)
        .border(
            1.,
            if reached {
                p.picked_rule
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .child(line)
        .children(words.detail.below.map(|detail| {
            work_text(detail, 11.5, p.ink_3, scale)
                .pl(depth + KIND_W + 10.)
                .wrap()
        }));
    if let Some(name) = words.open_label {
        // Keep the spoken name even when the item cannot be opened here.
        card.role("button")
            .label(name)
            .cursor(Cursor::Pointer)
            .hover_fill(p.sheet_2)
    } else {
        card
    }
}

/// Returns whether the pane took a key, including Return on a picked row
/// that opens: a consult's or campaign's chart, or a worker's transcript.
pub fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let selection = s.windows.get(tx.window_key()).panes.work.selection(pane);
    if matches!(&ev.key, Key::Text(letter) if letter == "f") {
        waiting::choose(s, pane, agent, selection.filter.next(), tx);
        return true;
    }
    if s.windows
        .get(tx.window_key())
        .panes
        .work
        .reading_in(pane, agent)
        .is_some()
    {
        return false;
    }
    let items = s
        .model
        .work
        .get(agent)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let by = match &ev.key {
        Key::Enter => {
            let Some(at) = selection.cursor else {
                return false;
            };
            let rows = work::shown(items, selection.filter);
            let Some(item) = rows.get(at).map(|row| row.work.clone()) else {
                return false;
            };
            return crate::dialog::work::open_item(s, agent, &item, tx);
        }
        Key::Down | Key::Right => 1,
        Key::Up | Key::Left => -1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) => match letter.as_str() {
            "j" | "l" => 1,
            "k" | "h" => -1,
            _ => return false,
        },
        _ => return false,
    };
    let rows = work::shown(items, selection.filter);
    if let Some(next) = work::step(selection.cursor, by, rows.len()) {
        let row = row_key(pane, rows[next].work, next);
        let work = &mut s.windows.get_mut(tx.window_key()).panes.work;
        work.selections.entry(pane).or_default().cursor = Some(next);
        tx.scroll_into_view_in(viewport_key(pane), row);
    }
    true
}

// Lucide shapes not in the generated icon table.
mod work_icons {
    use rune::Icon;

    pub static LANDMARK: Icon = Icon {
        name: "landmark",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 18v-7" /> <path d="M11.119 2.205a2 2 0 0 1 1.762 0l7.84 3.846A.5.5 0 0 1 20.5 7h-17a.5.5 0 0 1-.22-.949z" /> <path d="M14 18v-7" /> <path d="M18 18v-7" /> <path d="M3 22h18" /> <path d="M6 18v-7" /></g>"#,
    };

    pub static MAP: Icon = Icon {
        name: "map",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.106 5.553a2 2 0 0 0 1.788 0l3.659-1.83A1 1 0 0 1 21 4.619v12.764a1 1 0 0 1-.553.894l-4.553 2.277a2 2 0 0 1-1.788 0l-4.212-2.106a2 2 0 0 0-1.788 0l-3.659 1.83A1 1 0 0 1 3 19.381V6.618a1 1 0 0 1 .553-.894l4.553-2.277a2 2 0 0 1 1.788 0z" /> <path d="M15 5.764v15" /> <path d="M9 3.236v15" /></g>"#,
    };

    pub static CIRCLE_PLAY: Icon = Icon {
        name: "circle-play",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 9.003a1 1 0 0 1 1.517-.859l4.997 2.997a1 1 0 0 1 0 1.718l-4.997 2.997A1 1 0 0 1 9 14.996z" /> <circle cx="12" cy="12" r="10" /></g>"#,
    };

    pub static HOURGLASS: Icon = Icon {
        name: "hourglass",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 22h14" /> <path d="M5 2h14" /> <path d="M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22" /> <path d="M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2" /></g>"#,
    };

    pub static CIRCLE_PAUSE: Icon = Icon {
        name: "circle-pause",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10" /> <line x1="10" x2="10" y1="15" y2="9" /> <line x1="14" x2="14" y1="15" y2="9" /></g>"#,
    };

    pub static CIRCLE_SLASH: Icon = Icon {
        name: "circle-slash",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10" /> <line x1="9" x2="15" y1="15" y2="9" /></g>"#,
    };

    pub static CIRCLE_ELLIPSIS: Icon = Icon {
        name: "circle-ellipsis",
        view: 24.0,
        body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10" /> <path d="M17 12h.01" /> <path d="M12 12h.01" /> <path d="M7 12h.01" /></g>"#,
    };
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::palette::Theme;
    use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

    const FIRST: &str = "Comment review: pickup sketch";
    const FIRST_MASON: &str = "cake photo file size report";
    const FIRST_DETAIL: &str = "Sonnet 4.x · Reading five files";

    #[test]
    fn work_model_wait_uses_the_current_reason_in_the_state_cell() {
        for (cause, expected) in [
            (None, "Waits for a model."),
            (Some("another_value"), "Waits for a model."),
            (
                Some("paid_choice"),
                "Waits for your decision about a pay-per-use key.",
            ),
            (
                Some("concurrency_full"),
                "Waits because its model already runs as many tasks as its account allows.",
            ),
            (
                Some("routing_outage"),
                "Waits because AI Model Routing isn’t answering.",
            ),
        ] {
            let mut rt = window_of((1024., 700.));
            rt.update(|s, _| scenes::waiting_for_model(s, cause));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                if rt
                    .elements()
                    .iter()
                    .any(|e| !e.exiting && e.role == "img" && e.label.as_deref() == Some(expected))
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "did not see {expected}"
                );
                rt.frame(0.);
            }
        }
    }

    #[test]
    fn work_cells_draw_their_phase_icon_and_tone() {
        let p = Palette::of(&Theme::DEFAULT_LIGHT);
        for (phase, name) in [
            (Phase::Running, "circle-play"),
            (Phase::Done, "circle-check"),
            (Phase::Delivered, "inbox"),
            (Phase::Waiting, "clock"),
            (Phase::OnOwner, "hourglass"),
            (Phase::WorkerWaiting, "hourglass"),
            (Phase::Paused, "circle-pause"),
            (Phase::Failed, "circle-x"),
            (Phase::Stopped, "circle-slash"),
            (Phase::Other, "circle-ellipsis"),
        ] {
            assert_eq!(phase_icon(phase).name, name);
        }
        assert_eq!(colour(Tone::Warning, &p), p.warn);
        assert_eq!(colour(Tone::Danger, &p), p.danger);
        assert_eq!(colour(Tone::Secondary, &p), p.ink_2);
        assert_eq!(colour(Tone::Muted, &p), p.ink_3);
    }

    fn work_window(size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Work));
        settle(&mut rt, 2);
        rt
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    }

    #[test]
    fn work_window_can_choose_a_filter_before_the_read_answers() {
        let mut rt = work_window((520., 900.));
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            s.model.work.remove(&*s.windows.first().focus);
        });
        settle(&mut rt, 2);
        let sheet = rect_of(&rt, "pane-2").unwrap();
        click(&mut rt, sheet);
        press(&mut rt, Key::Text("f".into()));
        let chosen = rt.state.windows.first().panes.work.selection(2);
        assert_eq!(chosen.filter, Filter::Only(Kind::Mason));
        assert_eq!(chosen.cursor, None);
    }

    /// A model is asked for by the id its row came with, and stands there by
    /// the catalog's name once that is known.
    #[test]
    fn work_window_names_the_model_of_each_row() {
        use alfonso_core::wire::model_names::ModelName;

        const ID: &str = "openai/gpt-6.1-sol";
        let mut rt = work_window((520., 900.));
        rt.update(|s, _| {
            let rows = s.model.work.get_mut(&*s.windows.first().focus).unwrap();
            rows[0].model = Some(ID.into());
            rows[0].note = None;
        });
        settle(&mut rt, 2);
        assert!(top_of(&rt, "GPT-6.1 Sol").is_some());
        assert!(top_of(&rt, ID).is_none());
        let window = rt.state.windows.first_id();
        let wanted = crate::source::model_name_reads::wanted(&rt.state, window);
        assert_eq!(wanted.iter().filter(|id| *id == ID).count(), 1);

        rt.update(|s, _| {
            let held = ModelName {
                name: "GPT-6.1 Sol Preview".into(),
                provider: Some("openai".into()),
                variant: None,
            };
            s.data.model_names.insert(ID.into(), Some(held));
        });
        settle(&mut rt, 2);
        assert!(top_of(&rt, "GPT-6.1 Sol Preview").is_some());
    }

    #[test]
    fn work_window_filters_by_chip_and_key_and_restarts_the_cursor() {
        let mut rt = work_window((520., 900.));
        assert!(top_of(&rt, FIRST).is_some());
        assert!(top_of(&rt, FIRST_MASON).is_some());
        let masons = labelled(&rt, "Masons").unwrap();
        click(&mut rt, masons);
        assert!(top_of(&rt, FIRST).is_none());
        assert!(top_of(&rt, FIRST_MASON).is_some());

        press(&mut rt, Key::End);
        assert_eq!(
            rt.state.windows.first().panes.work.selection(2).cursor,
            Some(3)
        );
        press(&mut rt, Key::Text("f".into()));
        assert!(top_of(&rt, FIRST).is_some());
        assert!(top_of(&rt, FIRST_MASON).is_none());
        assert!(top_of(&rt, "1 running").is_some());
        assert_eq!(
            rt.state.windows.first().panes.work.selection(2).cursor,
            None
        );

        press(&mut rt, Key::Up);
        assert_eq!(
            rt.state.windows.first().panes.work.selection(2).cursor,
            Some(4)
        );
        press(&mut rt, Key::Home);
        assert_eq!(
            rt.state.windows.first().panes.work.selection(2).cursor,
            Some(0)
        );
    }

    #[test]
    fn work_window_draws_the_strip_card_and_full_list_from_measured_room() {
        let short = work_window((760., 170.));
        assert!(rect_of(&short, "pane-2").unwrap()[3] < 92.);
        assert!(rect_of(&short, "work-strip-2").is_some());
        assert!(top_of(&short, "1 running of 9").is_some());
        assert!(rect_of(&short, "work-filters-2").is_none());
        assert!(top_of(&short, FIRST).is_none());

        for (size, full) in [((340., 420.), false), ((520., 900.), true)] {
            let tall = work_window(size);
            assert!(rect_of(&tall, "work-strip-2").is_none());
            assert!(rect_of(&tall, "work-filters-2").is_some());
            assert!(top_of(&tall, "1 running").is_some());
            assert!(top_of(&tall, "Sidekick").is_none(), "a kind is an icon");
            assert!(top_of(&tall, FIRST).unwrap() < top_of(&tall, FIRST_MASON).unwrap());
            assert_eq!(top_of(&tall, FIRST_DETAIL).is_some(), full);
            let first = rect_of(&tall, "work-2-0").unwrap();
            let second = rect_of(&tall, "work-2-1").unwrap();
            assert_eq!(second[1] - first[1], if full { 55. } else { 34. });
        }
    }
}
