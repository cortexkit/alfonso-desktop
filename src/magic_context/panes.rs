use std::rc::Rc;

use alfonso_core::{
    magic_context::{
        category_words, dreamer,
        memories::{ListLayout, Row as CardRow},
        panes::{Kind, Pane},
    },
    model::Agent,
    views::Component,
};
use rune::{
    Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row,
    text_input,
};

use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CONTROL, S4, S6, S8, S12};
use crate::{
    panes::Drawn,
    shown::Shown,
    state::{
        App, InWindow,
        magic_context::{PaneFilter, PaneLine, PaneQuery},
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
    let name = project.map(|id| {
        s.data
            .projects
            .registry
            .as_ref()
            .and_then(|listing| listing.project(id))
            .map(|project| project.name.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(id)
    });
    let body = match (project.zip(name), kind) {
        (None, _) => label(
            Pane::new(kind).placement_words().unwrap_or_default(),
            12.,
            REGULAR,
            s.palette.ink_3,
        )
        .px(S12)
        .pt(S8)
        .wrap(),
        (Some((project, _)), Kind::Memories) => memories(s, pane, project),
        (Some((project, name)), Kind::Dreamer) => dreamer(s, pane, project, name),
    };
    let body = if project.is_some() && s.data.magic_context.read_failed {
        col().grow(1.).min_h(0.).min_w(0.).child(body).child(
            label(
                alfonso_core::magic_context::READ_FAILED,
                11.,
                REGULAR,
                s.palette.ink_3,
            )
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

fn memories(s: &InWindow, pane: u64, project: &str) -> El {
    let window = s.id();
    let held = s.magic();
    let key: FilterKey = (s.view().id.clone(), pane);
    let Some(filter) = held
        .view
        .pane_filters
        .get(&key)
        .filter(|filter| filter.project == project)
    else {
        return label("Reading…", 12., REGULAR, s.palette.ink_3)
            .px(S12)
            .pt(S8);
    };
    let lines = Rc::new(held.held.pane_lines(filter));
    let keys = lines.clone();
    let query = filter.query();
    // A card shows how much its memory matters only when some memory
    // listed has an importance, as the Memories place's cards do.
    let has_importance = held.held.pane_memories.get(&query).is_some_and(|pages| {
        pages
            .values()
            .flat_map(|page| &page.memories)
            .any(|memory| memory.importance.is_some())
    });
    let stats_read = held.held.project_stats.contains_key(project);
    let note = |words| {
        label(words, 12., REGULAR, s.palette.ink_3)
            .px(GUTTER)
            .pt(S12)
    };
    let seen = project.to_owned();
    let sight_key = key.clone();
    let row_key = key.clone();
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
        .children((!stats_read).then(|| note("Reading…")))
        .children((stats_read && lines.is_empty()).then(|| note("No memories")))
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
                        PaneLine::More(category, _) => {
                            format!("mc-pane-{pane}-more-{category}").into()
                        }
                    },
                    move |s: &App, at| {
                        let line = memory_line(s, &row_key, &query, &lines[at], has_importance);
                        // The room above each line: a kind starts further
                        // below the one before it than its cards stand
                        // apart, and the list ends with room below.
                        let top = match (&lines[at], at) {
                            (PaneLine::Category(..), 0) => 10.,
                            (PaneLine::Category(..), _) => 16.,
                            (PaneLine::Memory(..), _) => CARD_GAP,
                            (PaneLine::More(..), _) => 8.,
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
fn memory_line(
    s: &App,
    key: &FilterKey,
    query: &PaneQuery,
    line: &PaneLine,
    has_importance: bool,
) -> El {
    let pane = key.1;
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
                    .child(label(count.to_string(), 12., REGULAR, s.palette.ink_4)),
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
        PaneLine::More(category, _) => {
            let count = s
                .data
                .magic_context
                .project_stats
                .get(&query.project)
                .and_then(|stats| stats.by_category.get(category));
            let words = count.map_or_else(
                || "Reading more memories…".into(),
                |count| {
                    alfonso_core::magic_context::more_in_category(
                        query.status().category_count(count),
                    )
                },
            );
            label(words, 11., REGULAR, s.palette.ink_3)
                .px(S4)
                .min_w(0.)
                .truncate()
        }
        PaneLine::Memory(category, at, id) => {
            let Some(memory) = s
                .data
                .magic_context
                .pane_memories
                .get(query)
                .and_then(|pages| pages.get(category))
                .and_then(|page| page.memories.get(*at))
            else {
                return el();
            };
            // The same card the Memories place draws, in one column.
            let model = CardRow::new(memory, ListLayout::Place);
            let project = query.project.clone();
            let id = *id;
            let control = super::memories::card_face(s, &model, has_importance, None, false)
                .key(memory_key(pane, id))
                .role("button")
                .label(model.words)
                .focusable(true)
                .cursor(Cursor::Pointer);
            pressable(control, move |s, tx| {
                super::dreamer::open_memory(s, project.clone(), id, tx)
            })
        }
    }
}

/// A Dreamer pane: the dreamer's notice and tasks for `project`, which the
/// person knows as `name`.
fn dreamer(s: &App, pane: u64, project: &str, name: &str) -> El {
    let held = &s.data.magic_context;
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
            )
            .pt(3.),
        )
    } else {
        body.child(tasks(s, pane, project, status.tasks.len()))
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

/// The `count` task rows of a Dreamer pane on `project`, one line each.
fn tasks(s: &App, pane: u64, project: &str, count: usize) -> El {
    let project = project.to_owned();
    col()
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            24.,
            move |_: &App, at| format!("mc-pane-{pane}-task-{at}").into(),
            move |s: &App, at| {
                let task = s
                    .data
                    .magic_context
                    .dreamer
                    .get(&project)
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
    let rows = s
        .data
        .magic_context
        .pane_lines(filter)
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
        super::dreamer::open_memory(s, project.to_owned(), rows[at].1, tx);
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
    let Some((_, _, project)) = s
        .magic_context_panes(tx.window_key())
        .into_iter()
        .find(|(id, kind, _)| *id == pane && *kind == Component::Memories)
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
        s.data
            .magic_context
            .pane_lines(filter)
            .into_iter()
            .filter_map(|line| match line {
                PaneLine::Category(category, ..) => Some(category_key(pane, &category)),
                PaneLine::Memory(_, _, id) => Some(memory_key(pane, id)),
                PaneLine::More(..) => None,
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
