use std::rc::Rc;

use alfonso_core::{
    magic_context::{
        ABOUT_YOU, READ_FAILED, count_words,
        memories::StatusFilter,
        place::{
            Destination, FIND_PROJECT, LeftRow, Sight, Tab, WORKSPACE, WORKSPACE_UNLISTED, YOU,
            empty_projects_words, name_matches, owner_words, to_review,
        },
        removed::{Removed, fold_words},
        simulator::amount,
        tab_key,
    },
    window_keys::step_list,
};
use rune::{
    Align, Cursor, Cx, El, GrowthSpec, HasPopup, Key, KeyEvent, Mods, ScrollSpec, Side, Tx, col,
    el, row, text, text_input,
};

use super::{TAB_LIST, chevron, dreamer, memories, removed, simulator, tab_control, tab_view, you};
use crate::{
    icons,
    shown::Shown,
    state::{App, InWindow, Which, WindowId},
    ui::{
        self, icon, pressable,
        scale::{
            BODY, CAPTION, CONTROL_LARGE, CONTROL_REGULAR, META, PAGE, RADIUS_CONTROL,
            RADIUS_PANEL, S2, S6, S8, S10, S12, S16, S24, TEXT, TITLE,
        },
    },
};

pub(crate) const CHOOSE: &str = "mc-choose-project";
const MENU: &str = "mc-project-menu";
const LIST: &str = "mc-destinations";
const FIND: &str = "mc-find-project";
const EMPTY: &str = "mc-empty-projects";
const REMOVED: &str = "mc-removed-projects";
const HEADER: f32 = 61.;
/// How many removed projects come into sight as their line is unfolded. The
/// line itself stays there with them.
const UNFOLDED: usize = 5;
/// The least room of the quiet words beside a removed project's name. They
/// say that it was removed, so a long name gives way to them.
const REMOVED_WORDS: f32 = 120.;
const ROW: f32 = CONTROL_LARGE + S2;

#[derive(Clone)]
enum Navigation {
    You(Option<u64>),
    Workspace {
        id: Option<String>,
        name: String,
        count: Option<u64>,
    },
    Project {
        id: String,
        name: String,
        count: Option<u64>,
        attention: bool,
    },
    /// How many projects are folded, and whether Magic Context doesn't know
    /// some of them.
    EmptyProjects(usize, bool),
    /// How many removed projects left something here, and whether they show
    /// under this line.
    RemovedProjects(usize, bool),
    Removed(Removed),
}

impl Navigation {
    fn key(&self) -> String {
        match self {
            Self::You(_) => "mc-you".into(),
            Self::Workspace { id: Some(id), .. } => format!("mc-workspace-{id}"),
            Self::Workspace { id: None, .. } => "mc-unplaced".into(),
            Self::Project { id, .. } => format!("mc-project-{id}"),
            Self::EmptyProjects(..) => EMPTY.into(),
            Self::RemovedProjects(..) => REMOVED.into(),
            // A project that comes back has a row of the first kind again.
            Self::Removed(project) => format!("mc-removed-{}", project.id),
        }
    }

    fn destination(&self) -> Option<Destination> {
        match self {
            Self::You(_) => Some(Destination::You),
            Self::Project { id, .. } => Some(Destination::Project(id.clone())),
            Self::Workspace { id, .. } => id.clone().map(Destination::Workspace),
            Self::Removed(project) => Some(Destination::Project(project.id.clone())),
            Self::EmptyProjects(..) | Self::RemovedProjects(..) => None,
        }
    }

    /// Whether it is a line that folds projects under it.
    fn folds(&self) -> bool {
        matches!(self, Self::EmptyProjects(..) | Self::RemovedProjects(..))
    }

    /// The heading over the projects in no workspace is only read; every
    /// other row can be chosen.
    fn choosable(&self) -> bool {
        !matches!(self, Self::Workspace { id: None, .. })
    }

    fn height(&self) -> f32 {
        match self {
            Self::You(_) => 46.,
            Self::Workspace { .. } => 37.,
            _ => ROW,
        }
    }
}

/// The menu's rows: You, then each workspace with its projects under it.
fn navigation(s: &App, which: impl Which) -> Vec<Navigation> {
    let seen = s.magic_context(which);
    let held = seen.held;
    let Some(listing) = &s.data.projects.registry else {
        return vec![Navigation::You(
            held.you
                .as_ref()
                .and_then(|stats| stats.pending_observations),
        )];
    };
    let list = seen.left_list(listing);
    list.rows(
        &Sight {
            visible: 0..list.row_count(),
            padding: 0,
        },
        held.you.as_ref(),
        &held.project_stats,
        &held.workspace_stats,
        &held.dreamer,
    )
    .map(|(_, row)| match row {
        LeftRow::You { to_review } => Navigation::You(to_review),
        LeftRow::Workspace { id, name, memories } => Navigation::Workspace {
            id: id.map(str::to_owned),
            name: name.to_owned(),
            count: memories,
        },
        LeftRow::Project {
            id,
            name,
            memories,
            attention,
        } => Navigation::Project {
            id: id.into(),
            name: name.into(),
            count: memories,
            attention,
        },
        LeftRow::EmptyProjects { count, unknown } => Navigation::EmptyProjects(count, unknown),
        LeftRow::RemovedProjects { count, open } => Navigation::RemovedProjects(count, open),
        LeftRow::Removed(project) => Navigation::Removed(project.clone()),
    })
    .collect()
}

fn highlight(s: &mut App, key: String, tx: &mut Tx) {
    let view = &mut s.windows.get_mut(tx.window_key()).magic;
    view.project_cursor = Some(key.clone());
    tx.instant();
    // A closed fold stands under the list, not in it.
    let folded =
        (key == EMPTY && !view.show_empty_projects) || (key == REMOVED && !view.shows_removed());
    if !folded {
        tx.scroll_into_view_in(LIST, format!("slot-{key}"));
    }
}

fn open(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let view = &mut s.windows.get_mut(window).magic;
    view.project_search = Default::default();
    view.folded_in_search = false;
    view.left_sight = 0..0;
    let rows = navigation(s, window);
    let seen = s.magic_context(window);
    let destination = &seen.view.destination;
    let removed = seen.removed().is_some();
    let key = rows
        .iter()
        .find(|row| row.destination().as_ref() == Some(destination))
        .or_else(|| {
            // It is under a fold that is closed.
            rows.iter().find(|row| {
                if removed {
                    matches!(row, Navigation::RemovedProjects(..))
                } else {
                    matches!(row, Navigation::EmptyProjects(..))
                }
            })
        })
        .unwrap_or(&rows[0])
        .key();
    highlight(s, key, tx);
    ui::focus_when_shown(tx, FIND);
    s.wake_for_poll();
}

pub(crate) fn dismiss_projects(s: &mut App, which: impl Which) -> bool {
    if s.windows.get(which).magic.project_cursor.is_none() {
        return false;
    }
    let view = &mut s.windows.get_mut(which).magic;
    view.project_cursor = None;
    view.left_sight = 0..0;
    s.wake_for_poll();
    true
}

fn close(s: &mut App, tx: &mut Tx, give_back: bool) {
    if dismiss_projects(s, tx.window_key()) && give_back {
        ui::focus_when_shown(tx, CHOOSE);
    }
}

fn choose(s: &mut App, key: &str, tx: &mut Tx) {
    let window = tx.window_key();
    if s.windows.get(window).magic.project_cursor.is_none() {
        return;
    }
    // As counts arrive, empty projects move into their own group. Never
    // switch to whichever project now has the former row's position.
    let Some(entry) = navigation(s, window)
        .into_iter()
        .find(|row| row.key() == key)
    else {
        return;
    };
    if let Some(destination) = entry.destination() {
        let tab = match &entry {
            Navigation::Removed(project) => Some(project.opening_tab()),
            _ => None,
        };
        let another = s.windows.get(window).magic.destination != destination;
        s.change_magic(window, |view, pages| {
            view.select(destination, pages);
            if let Some(tab) = tab.filter(|_| another) {
                view.select_tab(tab);
            }
        });
        close(s, tx, true);
    } else if matches!(entry, Navigation::RemovedProjects(..)) {
        s.windows.get_mut(window).magic.toggle_removed();
        highlight(s, key.into(), tx);
        // The line was the list's last. What it unfolds begins under the
        // edge, so the first few come into sight with it.
        let rows = navigation(s, tx.window_key());
        let first = rows
            .iter()
            .filter(|row| matches!(row, Navigation::Removed(_)))
            .take(UNFOLDED);
        if let Some(row) = first.last() {
            tx.scroll_into_view_in(LIST, format!("slot-{}", row.key()));
        }
        s.wake_for_poll();
    } else if matches!(entry, Navigation::EmptyProjects(..)) {
        let view = &mut s.windows.get_mut(window).magic;
        view.show_empty_projects = !view.show_empty_projects;
        highlight(s, key.into(), tx);
        s.wake_for_poll();
    }
}

fn typed(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    // Whatever a search finds among the removed projects shows at once.
    s.windows.get_mut(window).magic.folded_in_search = false;
    let query = s.windows.get(window).magic.project_search.text.clone();
    let querying = !query.trim().is_empty();
    let rows = navigation(s, window);
    let next = rows.iter().find(|row| match row {
        // A workspace also stands over a project the words found. Return
        // must then open that project, not the workspace above it.
        Navigation::Workspace { id, name, .. } => id.is_some() && name_matches(name, &query),
        Navigation::You(_) => !querying,
        // What it found stands right under it.
        Navigation::RemovedProjects(_, open) => !open,
        _ => true,
    });
    // No match must not make Return change a project to You.
    s.windows.get_mut(window).magic.project_cursor =
        Some(next.map_or_else(String::new, Navigation::key));
    tx.instant();
    tx.scroll_to_instant(LIST, 0., 0.);
    s.wake_for_poll();
}

fn menu_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let window = tx.window_key();
    let view = &s.windows.get(window).magic;
    let Some(current) = &view.project_cursor else {
        return false;
    };
    if ev.key == Key::Tab && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo) {
        close(s, tx, true);
    } else if ev.mods != Mods::default() {
        return false;
    } else {
        match ev.key {
            Key::Up | Key::Down => {
                let rows: Vec<_> = navigation(s, window)
                    .into_iter()
                    .filter(Navigation::choosable)
                    .collect();
                let at = rows.iter().position(|row| row.key() == *current);
                if let Some(next) = step_list(rows.len(), at, ev.key == Key::Down) {
                    highlight(s, rows[next].key(), tx);
                }
            }
            Key::Enter if !tx.key_repeat() => choose(s, &current.clone(), tx),
            Key::Enter => (),
            Key::Escape if view.project_search.text.is_empty() => close(s, tx, true),
            Key::Escape => {
                s.windows.get_mut(window).magic.project_search.clear();
                typed(s, tx);
            }
            _ => return false,
        }
    }
    true
}

fn find_project(s: &App, window: WindowId) -> El {
    let p = &s.palette;
    let view = &s.windows.get(window).magic;
    let mut field = text_input(&view.project_search, BODY)
        .key(FIND)
        .label(FIND_PROJECT)
        .single_line()
        .placeholder(FIND_PROJECT, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .no_focus_ring()
        .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).magic.project_search)
        .on_input_change(typed)
        .on_input_key(menu_key);
    if let Some(active) = &view.project_cursor
        && !active.is_empty()
    {
        field = field.active_descendant(active.clone());
    }
    row().w_full().px(S12).pt(S12).pb(S6).child(
        row()
            .w_full()
            .min_w(0.)
            .h(CONTROL_REGULAR)
            .items_center()
            .gap(S8)
            .px(S8)
            .radius(RADIUS_CONTROL)
            .border(1., p.control_rule)
            .border_layout()
            .child(icon(&icons::SEARCH, 14., p.ink_3).a11y_hidden())
            .child(field),
    )
}

fn menu_row(s: &App, window: WindowId, entry: &Navigation) -> El {
    let p = &s.palette;
    let view = &s.windows.get(window).magic;
    let key = entry.key();
    let current = view.project_cursor.as_ref() == Some(&key);
    let selected = entry.destination().as_ref() == Some(&view.destination);
    let (name, image, amount, attention) = match entry {
        Navigation::Workspace { id: None, name, .. } => {
            return row().h(entry.height()).items_center().px(S8).child(
                text(name.to_uppercase())
                    .font(CAPTION)
                    .color(p.ink_3)
                    .min_w(0.)
                    .truncate(),
            );
        }
        // A workspace Magic Context can't list has no number to wait for.
        Navigation::Workspace {
            id: Some(id),
            name,
            count,
        } => (
            name.clone(),
            None,
            if s.data.magic_context.workspaces_unlisted.contains(id) {
                String::new()
            } else {
                amount(*count)
            },
            false,
        ),
        Navigation::EmptyProjects(count, unknown) => (
            empty_projects_words(*count, *unknown),
            None,
            String::new(),
            false,
        ),
        Navigation::RemovedProjects(count, _) => (fold_words(*count), None, String::new(), false),
        Navigation::Removed(project) => (
            project.title().to_owned(),
            Some(&icons::FOLDER),
            project.row_words(),
            false,
        ),
        Navigation::You(count) => (
            YOU.to_owned(),
            Some(&icons::USER),
            count.map(to_review).unwrap_or_default(),
            false,
        ),
        Navigation::Project {
            name,
            count,
            attention,
            ..
        } => (
            name.clone(),
            Some(&icons::FOLDER),
            amount(*count),
            *attention,
        ),
    };
    let personal = matches!(entry, Navigation::You(_));
    let workspace = matches!(entry, Navigation::Workspace { .. });
    let (spoken, short_id) = match entry {
        Navigation::Removed(project) => (project.spoken(), project.short_id()),
        _ => (name.clone(), None),
    };
    let mut option = row()
        .key(key.clone())
        .role("option")
        .label(spoken)
        .checked(selected)
        .focus_selected(current)
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .h(CONTROL_LARGE)
        .items_center()
        // A workspace's name starts where the heading over the projects in
        // none does. Once it is chosen its check mark stands before it, in
        // line with the marks of the other rows.
        .pl(if workspace && !selected { S8 } else { S10 })
        .pr(S10)
        .gap(S12)
        .radius(RADIUS_CONTROL)
        .fill(if selected {
            p.picked_wash
        } else if current {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(p.sheet_2);
    if let Some(icon_name) = image {
        let mark = if selected {
            icon(&icons::CHECK, 15., p.link_ink)
        } else {
            icon(icon_name, 15., p.ink_3)
        };
        option = option.child(mark.a11y_hidden());
    } else if workspace {
        option =
            option.children(selected.then(|| icon(&icons::CHECK, 15., p.link_ink).a11y_hidden()));
    } else {
        let open = match entry {
            Navigation::RemovedProjects(_, open) => *open,
            _ => view.show_empty_projects,
        };
        option = option.expanded(open).child(chevron(s, open));
    }
    let words = text(if workspace { name.to_uppercase() } else { name })
        .font(if workspace {
            CAPTION
        } else if selected {
            TITLE
        } else if image.is_none() {
            TEXT
        } else {
            BODY
        })
        .color(if image.is_none() { p.ink_3 } else { p.ink })
        .min_w(0.)
        .shrink()
        .truncate();
    option = match short_id {
        None => option.child(words.grow(1.)),
        // Several projects without a name are told apart by their ids.
        Some(id) => option.child(
            row()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .items_center()
                .gap(S8)
                .child(words)
                .child(text(id).font(META).color(p.ink_3)),
        ),
    };
    if attention {
        option = option.child(
            icon(&icons::TRIANGLE_ALERT, 14., p.warn)
                .key(format!("{key}-attention"))
                .label("Needs attention"),
        );
    }
    if !amount.is_empty() {
        option = option
            .description(&amount)
            .child(
                text(amount)
                    .font(TEXT)
                    .color(if personal { p.link_ink } else { p.ink_3 }),
            );
    }
    let option = option.on_press(move |s: &mut App, tx: &mut Tx| choose(s, &key, tx));
    if personal {
        col().w_full().pt(S6).child(option).child(
            row()
                .w_full()
                .px(S8)
                .pt(S8)
                .child(el().w_full().h(1.).fill(p.rule)),
        )
    } else {
        option
    }
}

pub(crate) fn draw_projects(s: &App, window: WindowId, cx: &Cx<App>, layer: &mut Vec<El>) {
    if s.windows.get(window).magic.project_cursor.is_none()
        || cx.layout(CHOOSE).is_none()
        || !super::source::visible(s, window)
    {
        return;
    }
    let rows = navigation(s, window);
    // Keep the folded groups in sight below a long list. One that is expanded
    // scrolls with the projects it introduces, in the same keyboard order.
    let folded = rows.iter().rev().take_while(|row| row.folds()).count();
    let visible = rows.len() - folded;
    let footer: Vec<_> = rows[visible..]
        .iter()
        .map(|row| menu_row(s, window, row))
        .collect();
    let rows = Rc::new(rows);
    let ids = rows.clone();
    let no_matches = rows.len() == 1
        && !s
            .windows
            .get(window)
            .magic
            .project_search
            .text
            .trim()
            .is_empty();
    let available = 352. - CONTROL_LARGE * folded as f32;
    let height = rows[..visible]
        .iter()
        .map(Navigation::height)
        .sum::<f32>()
        .min(available);
    let list = col()
        .key(LIST)
        .w_full()
        .h(height)
        .shrink()
        .min_h(0.)
        .px(S8)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    visible,
                    ROW,
                    move |_: &App, i| format!("slot-{}", ids[i].key()).into(),
                    move |s: &App, i| {
                        col()
                            .w_full()
                            .min_w(0.)
                            .h(rows[i].height())
                            .child(menu_row(s, window, &rows[i]))
                    },
                )
                .virtual_rows_version((
                    Shown::version(&s.data.projects),
                    Shown::version(&s.data.magic_context),
                    Shown::version(&s.windows.get(window).magic),
                ))
                .virtual_overscan(0., 0.)
                .on_visible_rows(move |s: &mut App, range| {
                    if let Some(state) = s.windows.live_mut(window)
                        && state.magic.project_cursor.is_some()
                        && state.magic.left_sight != range
                    {
                        Shown::quiet(&mut state.magic).left_sight = range;
                        s.wake_for_poll();
                    }
                    false
                }),
        );
    let p = &s.palette;
    let panel = col()
        .key(MENU)
        .w(320.)
        .min_h(0.)
        .shrink()
        .pb(S12)
        .role("dialog")
        .label("Choose a project or You")
        .anchored_fit(CHOOSE, Side::Bottom, Align::Start, 0.)
        .instant_changes()
        .preserve_focus_on_press(true)
        .on_focus_within_change(|s: &mut App, within, tx| {
            if !within {
                close(s, tx, false);
            }
        })
        .child(find_project(s, window))
        .child(
            col()
                .w_full()
                .min_h(0.)
                .shrink()
                .role("listbox")
                .label("Projects and workspaces")
                .child(list)
                .children(
                    footer
                        .into_iter()
                        .map(|option| row().w_full().px(S8).child(option)),
                ),
        )
        .children(no_matches.then(|| {
            text("No matching projects")
                .font(BODY)
                .color(p.ink_3)
                .px(S16)
                .py(S8)
        }));
    layer.push(
        rune_kit::scrim_tx("mc-project-outside", |s: &mut App, tx| close(s, tx, true))
            .preserve_focus_on_press(true)
            .cursor(Cursor::Default),
    );
    layer.push(ui::floating(panel, p, RADIUS_PANEL));
}

fn heading(s: &InWindow) -> El {
    let held = s.magic();
    let p = &s.palette;
    let listing = s.data.projects.registry.as_ref();
    let (name, sub, image) = match (&held.view.destination, held.removed()) {
        (_, Some(project)) => (
            project.title(),
            project.head_words(held.stats(), s.model.now, s.zone()),
            &icons::FOLDER,
        ),
        (Destination::Project(id), None) => {
            let project = listing
                .and_then(|list| list.projects.as_ref())
                .and_then(|projects| projects.iter().find(|p| p.id() == Some(id.as_str())));
            let workspace = project
                .and_then(|project| project.workspace_id.as_ref())
                .and_then(|id| {
                    listing?
                        .workspaces
                        .as_ref()?
                        .iter()
                        .find(|workspace| workspace.workspace_id.as_ref() == Some(id))
                });
            (
                project.map_or(Tab::Memories.words(), |p| p.name.as_str()),
                owner_words(workspace.map(|w| w.name.as_str()), held.stats()),
                &icons::FOLDER,
            )
        }
        (Destination::Workspace(id), None) => (
            listing
                .and_then(|list| list.workspace(id))
                .map_or(Tab::Memories.words(), |workspace| workspace.name.as_str()),
            owner_words(Some(WORKSPACE), held.stats()),
            &icons::LAYOUT_GRID,
        ),
        (Destination::You, None) => (
            YOU,
            held.stats()
                .map(|stats| {
                    count_words(StatusFilter::Live.owner_count(stats), "memory", "memories")
                })
                .unwrap_or_default(),
            &icons::USER,
        ),
    };
    let mut choose = row()
        .key(CHOOSE)
        .role("button")
        .label(format!("{name}, choose a project or You"))
        .has_popup(HasPopup::Listbox)
        .expanded(held.view.project_cursor.is_some())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .items_center()
        .h(CONTROL_LARGE + S8)
        .px(S8)
        .gap(S10)
        .min_w(92.)
        .shrink()
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_2)
        .child(icon(image, 19., p.ink).a11y_hidden())
        .child(
            text(name)
                .font(PAGE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 15., p.ink_2).a11y_hidden());
    if held.view.scene_focus && held.view.row_focus.is_none() && held.view.project_cursor.is_none()
    {
        choose = choose.autofocus();
    }
    let choose = choose.on_press(open).on_key(|s: &mut App, ev, tx| {
        if !matches!(ev.key, Key::Enter | Key::Down) || ev.mods != Mods::default() {
            return false;
        }
        if !tx.key_repeat() {
            open(s, tx);
        }
        true
    });
    let mut heading = row()
        .key("mc-heading")
        .w_full()
        .min_w(0.)
        .h(HEADER)
        .items_center()
        .pl(S16)
        .pr(S24)
        .gap(S10)
        .child(choose)
        .child(
            text(sub)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(if held.removed().is_some() {
                    REMOVED_WORDS
                } else {
                    0.
                })
                .grow(1.)
                .shrink()
                .truncate(),
        );
    if held.project().is_some() {
        let tabs = held.tabs().iter().map(|&tab| {
            let on = tab == held.view.tab;
            let control = row()
                .key(tab_key(tab))
                .role("tab")
                .label(tab.words())
                .checked(on)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w(98.)
                .h(HEADER)
                .center()
                .child(
                    text(tab.words())
                        .font(if on { TITLE } else { BODY })
                        .color(if on { p.ink } else { p.ink_3 }),
                )
                .children(on.then(|| el().absolute(S12, HEADER - S2).w(74.).h(S2).fill(p.ink)));
            pressable(control, move |s, tx| {
                let window = tx.window_key();
                if s.windows.get(window).magic.tab != tab {
                    s.windows.get_mut(window).magic.select_tab(tab);
                    s.wake_for_poll();
                }
            })
        });
        heading = heading
            .child(row().role("tablist").label("Project pages").children(tabs))
            .children(removed::deletes_all(s).then(|| removed::delete_all(s)));
    } else if held.view.destination == Destination::You {
        heading = heading.child(
            text(ABOUT_YOU)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    }
    heading
}

fn split(s: &InWindow) -> El {
    let held = s.magic();
    if held.view.tab == Tab::Notes {
        return columns(s, removed::list(s), removed::detail(s));
    }
    let list = if held.view.destination == Destination::You {
        you::draw(s)
    } else {
        memories::list(s, true)
    };
    let detail = if held.view.open_id().is_some() {
        memories::detail(s)
    } else {
        col().min_w(0.).grow(1.).h_full().center().child(
            text("Choose a memory to read or edit it.")
                .font(BODY)
                .color(s.palette.ink_3),
        )
    };
    columns(s, list, detail)
}

/// The list at the left and what is opened from it beside it.
fn columns(s: &InWindow, list: El, detail: El) -> El {
    row()
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .child(
            col()
                .key("mc-previews")
                .w_frac(0.405)
                .max_w(434.)
                .min_w(0.)
                .min_h(0.)
                .h_full()
                .fill(s.palette.recessed)
                .child(list),
        )
        .child(el().w(1.).h_full().fill(s.palette.rule))
        .child(detail)
}

pub(super) fn draw(s: &InWindow) -> El {
    let held = s.magic();
    let body = match held.view.tab {
        Tab::Memories if held.workspace_unlisted() => col().w_full().grow(1.).center().child(
            text(WORKSPACE_UNLISTED)
                .font(TEXT)
                .color(s.palette.ink_3)
                .px(S24)
                .wrap(),
        ),
        Tab::Memories | Tab::Notes => split(s),
        Tab::Simulator => simulator::draw(s),
        Tab::Dreamer => tab_view(s),
    };
    col()
        .w_full()
        .h_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .fill(s.palette.sheet)
        .child(heading(s))
        .children(removed::delete_notice(s))
        .child(el().w_full().h(1.).fill(s.palette.rule))
        .child(body)
        .children(
            held.held
                .read_failed
                .then(|| text(READ_FAILED).font(TEXT).color(s.palette.ink_3).px(S24)),
        )
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).magic.tab != Tab::Memories && tab_control(s, ev, tx) {
        return true;
    }
    if ev.mods == Mods::default() && ev.key == Key::Enter {
        ui::focus_when_shown(tx, CHOOSE);
        return true;
    }
    false
}

pub(super) fn next_control(s: &App, reverse: bool, tx: &mut Tx) {
    let s = &InWindow::new(s, tx.window_key());
    let held = s.magic();
    let mut controls = vec![(CHOOSE.into(), None)];
    controls.extend(held.tabs().iter().copied().map(|tab| (tab_key(tab), None)));
    if removed::deletes_all(s) {
        controls.push((removed::DELETE_EVERYTHING.into(), None));
    }
    if held.view.destination == Destination::You {
        you::controls(s, &mut controls);
    }
    match held.view.tab {
        Tab::Memories if held.workspace_unlisted() => {}
        Tab::Memories => memories::controls(s, &mut controls),
        Tab::Simulator => simulator::controls(s, &mut controls),
        Tab::Dreamer => dreamer::controls(s, &mut controls),
        Tab::Notes => removed::controls(s, &mut controls),
    }
    let at = controls.iter().position(|(id, _)| {
        tx.focused() == Some(id.as_str())
            || (id == memories::STATUS && tx.focus_within(memories::STATUS))
    });
    if let Some(next) =
        alfonso_core::window_keys::magic_context_control(controls.len(), at, reverse)
    {
        let (key, viewport) = &controls[next];
        if *viewport == Some(memories::LIST) {
            memories::reveal(tx, key.clone());
        } else if let Some(viewport) = viewport {
            let scroll_key = match *viewport {
                simulator::LIST => format!("slot-{key}"),
                removed::LIST => removed::slot_key(key),
                dreamer::TASK_LIST => dreamer::task_slot(key),
                you::LIST => key
                    .rsplit_once('-')
                    .map_or_else(|| key.clone(), |(_, id)| format!("slot-mc-noticed-{id}")),
                TAB_LIST => format!(
                    "slot-{}",
                    key.strip_prefix("mc-undo-run-")
                        .map(|id| format!("mc-run-{id}"))
                        .or_else(|| key
                            .strip_prefix("mc-run-details-")
                            .map(|at| format!("mc-run-reason-{at}")))
                        .unwrap_or_else(|| key.clone())
                ),
                _ => key.clone(),
            };
            tx.scroll_into_view_in(*viewport, scroll_key);
        }
        crate::ui::focus_when_shown(tx, key.clone());
    }
}
