use std::rc::Rc;

use alfonso_core::{
    magic_context::{
        category_words, dreamer,
        memories::{ListLayout, Paged, Row as CardRow},
        panes::{Kind, change_there, unknown_memories_words},
    },
    model::Agent,
    views::Component,
};
use rune::{
    Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row,
    text_input,
};

use super::home::{self, MemoryHome};
use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CONTROL, S4, S6, S8, S12, TEXT};
use crate::{
    panes::Drawn,
    shown::Shown,
    state::{
        App, InWindow,
        magic_context::{PaneFilter, PaneLine, PaneQuery, Place},
    },
    ui::{
        MEDIUM, REGULAR, SEMIBOLD, icon,
        kit::{Choice, choice},
        label, pressable,
    },
};

/// A Memories pane's filter is kept by the page the pane is on and its id
/// there, in the window that shows it.
type FilterKey = (String, u64);

/// The room between a Memories pane's sides and its cards.
const GUTTER: f32 = 12.;
/// The room between two cards, one above the other.
const CARD_GAP: f32 = 10.;
/// A first guess at a line's height (a card's), before the list measures it.
const ROW_ESTIMATE: f32 = 96.;

/// More lines than any memory has: a card that shows its words whole.
const WHOLE_LINES: usize = 10_000;

/// What each line of a Memories pane's list is drawn from.
struct MemoryList {
    key: FilterKey,
    /// The paired computer it is read from, named with the link, or none.
    place: Option<String>,
    /// That computer's name.
    computer: Option<String>,
    query: PaneQuery,
    has_importance: bool,
    /// The memory shown whole.
    whole: Option<u64>,
}

fn pane_lines(s: &App, filter: &PaneFilter) -> Vec<PaneLine> {
    s.data
        .magic_context
        .at(filter.place.as_deref())
        .map(|held| held.pane_lines(filter))
        .unwrap_or_default()
}

fn root(pane: u64) -> String {
    format!("mc-group-memories-{pane}")
}

fn viewport(pane: u64) -> String {
    format!("mc-group-memory-rows-{pane}")
}

fn search_key(pane: u64) -> String {
    format!("mc-pane-{pane}-search")
}

fn status_key(pane: u64) -> String {
    format!("mc-pane-{pane}-memory-status")
}

fn category_key(pane: u64, category: &str) -> String {
    format!("mc-pane-{pane}-cat-{category}")
}

fn memory_key(pane: u64, id: u64) -> String {
    format!("mc-pane-{pane}-memory-{id}")
}

pub(crate) fn group_pane(
    s: &InWindow,
    pane: u64,
    component: Component,
    agent: Option<&Agent>,
) -> Drawn {
    let kind = if component == Component::Memories {
        Kind::Memories
    } else {
        Kind::Dreamer
    };
    let project = agent
        .and_then(|agent| agent.project_id.as_deref())
        .filter(|id| !id.is_empty());
    // The project as the person knows it: its name in the project list,
    // else its id.
    let name = project.map(|id| home::project_name(s, id));
    // The Fonso can live on a paired computer, which then has its memories
    // and runs its upkeep.
    let there = agent
        .map(|agent| (agent, home::of(s, agent)))
        .filter(|(_, at)| *at != MemoryHome::Here);
    let place = there.as_ref().and_then(|(_, at)| at.place());
    let computer = there.as_ref().map(|(agent, _)| home::computer(s, agent));
    let computer = computer.as_deref();
    let held = s.data.magic_context.at(place);
    let unread = agent.and_then(|agent| home::unread_words(s, agent, kind));
    let away = matches!(&there, Some((_, MemoryHome::Away { .. })));
    let said_before = |project: &str| {
        held.is_some_and(|held| match kind {
            Kind::Memories => held.project_stats.contains_key(project),
            Kind::Dreamer => held.dreamer.contains_key(project),
        })
    };
    let reading = || {
        super::memories::styled("Reading…", TEXT, s.palette.ink_3)
            .px(S12)
            .pt(S8)
    };
    let body = match (project.zip(name), kind) {
        (None, _) => label(kind.placement_words(), 12., REGULAR, s.palette.ink_3)
            .px(S12)
            .pt(S8)
            .wrap(),
        // Its computer can't be asked now, or hasn't said which chat is the
        // Fonso's. What it said before stays.
        (Some((project, _)), _) if away && !said_before(project) => {
            if unread.is_some() {
                el()
            } else {
                reading()
            }
        }
        (Some(_), _) if held.is_none() => reading(),
        (Some((project, name)), Kind::Memories) => memories(s, pane, project, name, computer),
        (Some((project, name)), Kind::Dreamer) => {
            let held = held.expect("checked above");
            dreamer(s, held, pane, project, name, computer)
        }
    };
    let failed = held
        .is_some_and(|held| held.read_failed)
        .then(|| alfonso_core::magic_context::READ_FAILED.to_owned());
    let body = if project.is_some()
        && let Some(failed) = unread.or(failed)
    {
        col().grow(1.).min_h(0.).min_w(0.).child(body).child(
            label(failed, 11., REGULAR, s.palette.ink_3)
                .px(S12)
                .py(3.)
                .min_w(0.)
                .wrap(),
        )
    } else {
        body
    };
    // Whose memories or upkeep the pane shows, so a pane in a group says
    // which project it follows. A long project name gives way before the
    // pane's own title does.
    let trailing = name.map(|name| {
        label(kind.whose(name), 11., REGULAR, s.palette.ink_3)
            .min_w(0.)
            .shrink_by(20.)
            .truncate()
    });
    Drawn {
        body,
        count: None,
        bare: false,
        trailing,
        recessed: false,
        column: None,
    }
}

/// A Memories pane's search, filter and list, for `project`, which the
/// person knows as `name`; `computer` names the paired computer it is read
/// from, if it is.
fn memories(s: &InWindow, pane: u64, project: &str, name: &str, computer: Option<&str>) -> El {
    let window = s.id();
    let view = s.magic().view;
    let key: FilterKey = (s.view().id.clone(), pane);
    let filter = view
        .pane_filters
        .get(&key)
        .filter(|filter| filter.project == project);
    let Some((filter, held)) =
        filter.and_then(|filter| Some((filter, s.data.magic_context.at(filter.place.as_deref())?)))
    else {
        return label("Reading…", 12., REGULAR, s.palette.ink_3)
            .px(S12)
            .pt(S8);
    };
    let lines = Rc::new(held.pane_lines(filter));
    let keys = lines.clone();
    let query = filter.query();
    // A card shows how much its memory matters only when some memory
    // listed has an importance, as the Memories place's cards do.
    let has_importance = held.pane_memories.get(&query).is_some_and(|pages| {
        pages
            .values()
            .flat_map(Paged::rows)
            .any(|memory| memory.importance.is_some())
    });
    let said = if held.unknown_projects.contains(project) {
        Some(unknown_memories_words(name, computer))
    } else if !held.project_stats.contains_key(project) {
        // After a failed read the line under the pane says so.
        (!held.read_failed).then(|| "Reading…".to_owned())
    } else {
        lines
            .is_empty()
            .then(|| held.pane_without_lines(&query))
            .flatten()
            .map(str::to_owned)
    };
    let note = |words| {
        label(words, 12., REGULAR, s.palette.ink_3)
            .px(GUTTER)
            .pt(S12)
            .min_w(0.)
            .wrap()
    };
    let list = MemoryList {
        key: key.clone(),
        place: filter.place.clone(),
        query,
        has_importance,
        whole: filter.whole,
        computer: computer.map(str::to_owned),
    };
    let seen = project.to_owned();
    let sight_key = key.clone();
    let count = lines.len();
    // Below the search and the switch, the list lies on the window's grey
    // ground (`paper`), edge to edge, so its white cards read as cards, as
    // in the Memories place. A pane is narrow, so they stand in one column.
    let rows = col()
        .key(viewport(pane))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .fill(s.palette.paper)
        .role("list")
        .label("Memories")
        .scroll(ScrollSpec::default())
        .children(said.map(note))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ROW_ESTIMATE,
                    move |_: &App, at| match &keys[at] {
                        PaneLine::Category(category, ..) => {
                            format!("slot-{}", category_key(pane, category)).into()
                        }
                        PaneLine::Memory(_, _, id) => {
                            format!("slot-{}", memory_key(pane, *id)).into()
                        }
                        PaneLine::Reading(category) => {
                            format!("mc-pane-{pane}-reading-{category}").into()
                        }
                        PaneLine::More(category, ..) => {
                            format!("mc-pane-{pane}-more-{category}").into()
                        }
                    },
                    move |s: &App, at| {
                        let line = memory_line(s, &list, &lines[at]);
                        // The room above each line: a kind starts further
                        // below the one before it than its cards stand
                        // apart, and the list ends with room below.
                        let top = match (&lines[at], at) {
                            (PaneLine::Category(..), 0) => 10.,
                            (PaneLine::Category(..), _) => 16.,
                            (PaneLine::Memory(..), _) => CARD_GAP,
                            (PaneLine::Reading(..) | PaneLine::More(..), _) => 8.,
                        };
                        col()
                            .w_full()
                            .min_w(0.)
                            .px(GUTTER)
                            .pt(top)
                            .pb(if at + 1 == count { GUTTER } else { 0. })
                            .child(line)
                    },
                )
                .virtual_rows_version((
                    Shown::version(&s.data.magic_context),
                    Shown::version(&s.window().magic),
                    project.to_owned(),
                    s.model.now,
                ))
                .virtual_overscan(0., 0.)
                .on_visible_rows(move |s: &mut App, range| {
                    if let Some(state) = s.windows.live_mut(window)
                        && state
                            .magic
                            .pane_filters
                            .get(&sight_key)
                            .is_some_and(|filter| filter.project == seen && filter.sight != range)
                    {
                        Shown::quiet(&mut state.magic)
                            .pane_filters
                            .get_mut(&sight_key)
                            .unwrap()
                            .sight = range;
                        s.wake_for_poll();
                    }
                    false
                }),
        );
    col()
        .key(root(pane))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .child(tools(s, key, filter))
        .child(rows)
}

fn tools(s: &InWindow, key: FilterKey, filter: &PaneFilter) -> El {
    let p = &s.palette;
    let window = s.id();
    let pane = key.1;
    let edit_key = key.clone();
    let search = row()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(5.)
        .items_center()
        .h(CONTROL_REGULAR)
        .px(S8)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule)
        .border_layout()
        .child(icon(&crate::icons::SEARCH, 14., p.ink_3).a11y_hidden())
        .child(
            text_input(&filter.search, TextStyle::new(12., REGULAR))
                .key(search_key(pane))
                .label("Search memories")
                .placeholder("Search", p.ink_3)
                .color(p.ink)
                .single_line()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .caret(p.ink, p.text_selection)
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        let filters = &mut s.windows.get_mut(window).magic.pane_filters;
                        filters.get_mut(&edit_key).map(|filter| &mut filter.search)
                    })
                }),
        );
    let statuses = choice(
        s,
        status_key(pane),
        "Memory status",
        &[Choice::text("Live"), Choice::text("Archived")],
        usize::from(filter.archived),
        move |s, at, tx| {
            let archived = at == 1;
            let window = tx.window_key();
            if s.windows
                .get(window)
                .magic
                .pane_filters
                .get(&key)
                .is_some_and(|filter| filter.archived != archived)
            {
                let filter = s
                    .windows
                    .get_mut(window)
                    .magic
                    .pane_filters
                    .get_mut(&key)
                    .unwrap();
                filter.archived = archived;
                filter.sight = 0..1;
                s.wake_for_poll();
            }
        },
    )
    .min_w(0.)
    .shrink();
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .items_center()
        .px(S12)
        .py(5.)
        .child(search)
        .child(statuses)
}

/// One line of a Memories pane's list: a kind's heading, which folds and
/// unfolds its cards, a memory's card, or a kind's "more" line. The list
/// wraps each in the row it keys, so a control keeps its own key for Tab.
fn memory_line(s: &App, list: &MemoryList, line: &PaneLine) -> El {
    let key = &list.key;
    let pane = key.1;
    let quiet = |words: String| {
        label(words, 11., REGULAR, s.palette.ink_3)
            .px(S4)
            .min_w(0.)
            .truncate()
    };
    match line {
        PaneLine::Category(category, count, open) => {
            let title = category_words(category);
            let category = category.clone();
            let open = *open;
            let key = key.clone();
            pressable(
                row()
                    .key(category_key(pane, &category))
                    .role("button")
                    .label(&title)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(24.)
                    .min_w(0.)
                    .shrink()
                    .gap(S8)
                    .items_center()
                    .child(super::chevron(s, open))
                    .child(
                        label(title, 13., SEMIBOLD, s.palette.ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .child(label(count.words(), 12., REGULAR, s.palette.ink_3)),
                move |s, tx| {
                    if let Some(filter) = s
                        .windows
                        .get_mut(tx.window_key())
                        .magic
                        .pane_filters
                        .get_mut(&key)
                    {
                        filter.categories.insert(category.clone(), !open);
                        s.wake_for_poll();
                    }
                },
            )
        }
        PaneLine::Reading(_) => quiet("Reading…".into()),
        PaneLine::More(_, _, count) => quiet(count.more_words()),
        PaneLine::Memory(category, at, id) => {
            let Some(memory) = s
                .data
                .magic_context
                .at(list.place.as_deref())
                .and_then(|held| held.pane_memories.get(&list.query)?.get(category))
                .and_then(|page| page.rows().get(*at))
            else {
                return el();
            };
            // The same card the Memories place draws, in one column.
            let mut model = CardRow::new(memory, ListLayout::Place);
            let id = *id;
            let whole = list.whole == Some(id);
            if whole {
                model.words = &memory.content;
                model.max_lines = WHOLE_LINES;
            }
            let control = super::memories::card_face(s, &model, list.has_importance, None, whole)
                .key(memory_key(pane, id))
                .role("button")
                .label(model.words)
                .focusable(true)
                .cursor(Cursor::Pointer);
            let control = if list.place.is_some() {
                control.expanded(whole)
            } else {
                control
            };
            let (project, filter) = (list.query.project.clone(), key.clone());
            let card = pressable(control, move |s, tx| {
                open_card(s, &filter, project.clone(), id, tx)
            });
            match (whole, &list.computer) {
                (true, Some(computer)) => col()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .child(card)
                    .child(quiet(change_there(computer))),
                _ => card,
            }
        }
    }
}

/// Opens memory `id` of a pane's list: on the Memories page, or for one on a
/// paired computer, which that page doesn't show, whole in the list itself.
/// Another press folds it again.
fn open_card(s: &mut App, key: &FilterKey, project: String, id: u64, tx: &mut Tx) {
    let filters = &s.windows.get(tx.window_key()).magic.pane_filters;
    if filters.get(key).is_none_or(|filter| filter.place.is_none()) {
        super::dreamer::open_memory(s, project, id, tx);
        return;
    }
    let filters = &mut s.windows.get_mut(tx.window_key()).magic.pane_filters;
    if let Some(filter) = filters.get_mut(key) {
        filter.whole = (filter.whole != Some(id)).then_some(id);
    }
}

/// A Dreamer pane: the dreamer's notice and tasks for `project`, which the
/// person knows as `name`, as `held` has them. `computer` names the paired
/// computer it is read from, if it is.
fn dreamer(
    s: &App,
    held: &Place,
    pane: u64,
    project: &str,
    name: &str,
    computer: Option<&str>,
) -> El {
    let note = |words: String| {
        label(words, 12., REGULAR, s.palette.ink_3)
            .px(S12)
            .pt(S8)
            .min_w(0.)
            .wrap()
    };
    // Magic Context's latest answer said it keeps no dreamer for the
    // project (it has no chat there), so no status will come, and one held
    // from before is out of date.
    if held.dreamer_unknown.contains(project) {
        return note(dreamer::unknown_project_words(name));
    }
    let Some(status) = held.dreamer.get(project) else {
        // The pane says it is reading only while a read can still bring a
        // status; after a failed read the line under the pane says so.
        return if held.read_failed {
            el()
        } else {
            note("Reading…".into())
        };
    };
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S12)
        .pt(5.)
        .pb(S8)
        .gap(5.)
        .child(super::dreamer::notice(s, status));
    // With no tasks there are no rows to list: the pane says why, as the
    // Memories place's Dreamer tab does, never a blank.
    let body = if status.tasks.is_empty() {
        body.child(
            super::dreamer::idle_words(
                s,
                Some(status),
                &format!("mc-pane-{pane}-dreamer-settings"),
                computer,
            )
            .pt(3.),
        )
    } else {
        body.child(tasks(s, held, pane, project))
    };
    col()
        .key(format!("mc-group-dreamer-{pane}"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .scroll(ScrollSpec::default())
        .child(body)
}

/// The task rows of a Dreamer pane on `project`, one line each, as `held`
/// has them.
fn tasks(s: &App, held: &Place, pane: u64, project: &str) -> El {
    let status = held.dreamer.get(project).cloned();
    let count = status.as_ref().map_or(0, |status| status.tasks.len());
    col()
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            24.,
            move |_: &App, at| format!("mc-pane-{pane}-task-{at}").into(),
            move |s: &App, at| {
                let task = status
                    .as_ref()
                    .and_then(|status| dreamer::compact_tasks(status).nth(at));
                let Some(task) = task else { return el() };
                let note = task.state.words().map_or_else(
                    || super::dreamer::next_words(task.state, s.model.now),
                    str::to_owned,
                );
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .py(3.)
                    .child(
                        label(task.name, 12., MEDIUM, s.palette.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .child(
                        label(
                            note,
                            12.,
                            REGULAR,
                            if matches!(task.state, dreamer::TaskState::Failed { .. }) {
                                s.palette.danger
                            } else {
                                s.palette.ink_3
                            },
                        )
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                    )
            },
        )
        .virtual_rows_version((Shown::version(&s.data.magic_context), s.model.now))
}

pub(crate) fn group_key(
    s: &mut App,
    pane: u64,
    agent: Option<&str>,
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Up | Key::Down | Key::Enter) {
        return false;
    }
    let Some(project) = agent
        .and_then(|id| s.model.agent(id))
        .and_then(|agent| agent.project_id.as_deref())
    else {
        return false;
    };
    let key = (s.view_of(tx.window_key()).id.clone(), pane);
    let Some(filter) = s
        .windows
        .get(tx.window_key())
        .magic
        .pane_filters
        .get(&key)
        .filter(|filter| filter.project == project)
    else {
        return false;
    };
    if tx.focused() == Some(search_key(pane).as_str()) {
        return false;
    }
    let rows = pane_lines(s, filter)
        .into_iter()
        .filter_map(|line| match line {
            PaneLine::Memory(_, _, id) => Some((memory_key(pane, id), id)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let at = tx
        .focused()
        .and_then(|key| rows.iter().position(|(id, _)| id == key));
    if ev.key == Key::Enter
        && let Some(at) = at
    {
        open_card(s, &key, project.to_owned(), rows[at].1, tx);
        return true;
    }
    if ev.key == Key::Enter && tx.focus_within(&root(pane)) {
        return false;
    }
    if let Some(at) =
        alfonso_core::window_keys::magic_context_control(rows.len(), at, ev.key == Key::Up)
    {
        let key = &rows[at].0;
        tx.scroll_into_view_in(viewport(pane), format!("slot-{key}"));
        crate::ui::focus_when_shown(tx, key.clone());
        return true;
    }
    false
}

pub(super) fn group_tab(s: &App, reverse: bool, tx: &mut Tx) -> bool {
    let Some(pane) = *s.windows.get(tx.window_key()).focused_pane else {
        return false;
    };
    let Some((.., project)) = s
        .magic_context_panes(tx.window_key())
        .into_iter()
        .find(|(id, kind, ..)| *id == pane && *kind == Component::Memories)
    else {
        return false;
    };
    let key = (s.view_of(tx.window_key()).id.clone(), pane);
    let Some(filter) = s
        .windows
        .get(tx.window_key())
        .magic
        .pane_filters
        .get(&key)
        .filter(|filter| filter.project == project)
    else {
        return false;
    };
    if !tx.focus_within(&root(pane)) && tx.focused() != Some(crate::holder::pane_key(pane).as_str())
    {
        return false;
    }
    let status = status_key(pane);
    let mut keys = vec![search_key(pane), status.clone()];
    let first_row = keys.len();
    keys.extend(
        pane_lines(s, filter)
            .into_iter()
            .filter_map(|line| match line {
                PaneLine::Category(category, ..) => Some(category_key(pane, &category)),
                PaneLine::Memory(_, _, id) => Some(memory_key(pane, id)),
                PaneLine::Reading(..) | PaneLine::More(..) => None,
            }),
    );
    let at = keys.iter().position(|key| {
        tx.focused() == Some(key.as_str()) || (key == &status && tx.focus_within(&status))
    });
    if (reverse && at == Some(0)) || (!reverse && at == Some(keys.len() - 1)) {
        return false;
    }
    let Some(next) = alfonso_core::window_keys::magic_context_control(keys.len(), at, reverse)
    else {
        return false;
    };
    if next >= first_row {
        tx.scroll_into_view_in(viewport(pane), format!("slot-{}", keys[next]));
    }
    crate::ui::focus_when_shown(tx, keys[next].clone());
    true
}
