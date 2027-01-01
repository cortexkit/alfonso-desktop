//! The open rail's Sessions list, drawn in place of its Fonsos when the
//! window chose Sessions on the rail's list switch ([`crate::rail::head`]).
//! Each row is one quick session on one computer, newest first under a
//! heading, or grouped by folder under each folder's name; the window's
//! sort decides ([`Sort`]). Only the rows near sight are built.
//!
//! The rows come from what the app's quick-session pass last listed for
//! this window (`Data::quick_session_rails`), so drawing never asks the
//! engine. A row is pressed, or reached by the arrows and taken with Space
//! or Return, to select it; the window keeps that selection by the row's
//! computer and id, never by its place in the list.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::panes::quick_sessions::{OwnerKey, RowKey, ScopeStatus};
use alfonso_core::panes::stopped_by_error;
use alfonso_core::wire::Link;
use alfonso_core::wire::quick_sessions::Activity;
use rune::{Align, El, GrowthSpec, Key, KeyEvent, Mods, Orientation, Tx, col, el, row, text};

use super::quick_form::NO_PROJECT;
use crate::icons;
use crate::shown::{Shown, ShownBy};
use crate::source::quick_sessions::activity::{self, Input};
use crate::source::quick_sessions::chats::UNTITLED;
use crate::source::quick_sessions::rename::{self, Look};
use crate::source::quick_sessions::{Line, Rail, Sort};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{GROUP_ABOVE, GROUP_BELOW, S2, S4, S6, S8, S10, S12, S16, TEXT};
use crate::ui::{self, SEMIBOLD, icon, label};

pub(crate) mod menu;

/// The list, open or showing why it has no rows.
pub(crate) const LIST: &str = "rail-sessions";
/// The words standing in the list's place when it has no rows.
pub(crate) const NOTICE: &str = "rail-sessions-notice";
/// The start of a row's key; its computer and id follow ([`row_key`]).
pub(crate) const ROW: &str = "rail-session/";
/// The heading over the rows in their newest-first order.
pub(crate) const RECENT: &str = "RECENT SESSIONS";
/// What the list says once every computer it lists has been read in full
/// and none has a session.
pub(crate) const EMPTY: &str = "No sessions yet";
/// What the list says when this computer doesn't recognize a session read.
pub(crate) const NEEDS_UPDATE: &str =
    "Quick sessions need a newer CortexKit on this computer. Update it in Settings, under Updates.";
/// What the list says while it waits for a first read: the same words the
/// Fonso list's Fleet shows before its first answer.
pub(crate) const READING: &str = "Reading\u{2026}";
/// A row is as tall as a Fonso's row in the open rail, with the same room
/// under it.
pub(crate) const ROW_HEIGHT: f32 = 52.;
/// The size of a row's title, the same as a Fonso's name in the rail.
pub(crate) const TITLE_SIZE: f32 = 12.5;
/// The size of the words under a title and of a row's age.
const LINE_SIZE: f32 = 10.5;
/// The size of a heading's words, as the Fonso list's workspace headings.
const HEADING_SIZE: f32 = 10.;
/// The line under a title, its distance from the title and the room
/// between its folder icon and its words, as under a Fonso's name.
const UNDER_HEIGHT: f32 = 17.;
const UNDER_TITLE: f32 = 3.;
const UNDER_GAP: f32 = 3.;
/// A row's corners, and those of the bar at the rail's edge beside the
/// selected row, as a Fonso's row has them.
const ROW_RADIUS: f32 = 13.;
const BAR_RADIUS: f32 = 2.;

/// The key of the row for session `key`: its computer, then its id, so two
/// computers' sessions with one id are two rows.
pub(crate) fn row_key(key: &RowKey) -> String {
    format!("{ROW}{}/{}", key.owner.as_str(), key.id)
}

/// The key of the list's place for session `key`, which the list scrolls
/// to before the row there is built.
pub(crate) fn slot_key(key: &RowKey) -> String {
    format!("{LIST}-slot/{}/{}", key.owner.as_str(), key.id)
}

/// What the list shows in place of rows, or that it shows rows.
#[derive(Debug, PartialEq)]
pub(crate) enum Shows<'a> {
    Rows,
    /// Nothing is known yet: the loading words, or why the app's own
    /// connection is down.
    Loading(&'a str),
    /// Every listed computer was read in full and none has a session.
    Empty,
    /// This computer explicitly refused the list or watch as an unknown operation.
    NeedsUpdate,
    /// No row is known, and no computer is being read for the first time:
    /// one can't be reached, is out of date, or answered only in part.
    Blank,
}

/// What window list `rail` shows, with `link` the app's own connection.
/// The list is empty only when every computer it lists has a finished,
/// clean read with no rows: before the directory names this computer, a
/// computer that can't be reached or answered in part means sessions may
/// exist that the app can't see.
pub(crate) fn shows<'a>(rail: Option<&Rail>, link: &'a Link) -> Shows<'a> {
    let Some(rail) = rail.filter(|rail| rail.identified) else {
        return Shows::Loading(link.no_link_reason().unwrap_or(READING));
    };
    if !rail.rows.is_empty() {
        return Shows::Rows;
    }
    if !rail.owners.is_empty()
        && rail
            .owners
            .values()
            .all(|held| held.status == Some(ScopeStatus::Complete))
    {
        return Shows::Empty;
    }
    let reading = rail.owners.is_empty()
        || rail.owners.values().any(|held| {
            held.bound
                && !held.needs_update
                && matches!(held.status, None | Some(ScopeStatus::NotYetRead))
        });
    if reading {
        Shows::Loading(READING)
    } else if rail.owners.values().any(|held| held.needs_update) {
        Shows::NeedsUpdate
    } else {
        Shows::Blank
    }
}

/// One line of the list: a heading over the rows after it, or the row at
/// a place in the window's rows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Heading(String),
    Row(usize),
}

/// The list's lines for `rows`, which come newest first, in the order
/// `sort` draws them.
pub(crate) fn items(rows: &[Line], sort: Sort, order: &[RowKey]) -> Vec<Item> {
    let ranks: BTreeMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(rank, key)| (key, rank))
        .collect();
    let reorder = |mut indexes: Vec<usize>| {
        indexes.sort_by_key(|&index| ranks.get(&rows[index].key).copied().unwrap_or(index));
        indexes
    };
    match sort {
        Sort::MostRecent => std::iter::once(Item::Heading(RECENT.to_owned()))
            .chain(
                reorder((0..rows.len()).collect())
                    .into_iter()
                    .map(Item::Row),
            )
            .collect(),
        Sort::Folder => {
            let mut items = Vec::new();
            let mut none = false;
            for group in folders(rows) {
                if group.own_folder {
                    // One heading over those of every computer: no folder
                    // tells them apart.
                    if !std::mem::replace(&mut none, true) {
                        items.push(Item::Heading(NO_PROJECT.to_uppercase()));
                    }
                } else if !group.folder.is_empty() {
                    items.push(Item::Heading(base_name(group.folder).to_uppercase()));
                }
                items.extend(reorder(group.rows).into_iter().map(Item::Row));
            }
            items
        }
    }
}

/// The sessions of one computer in one folder, or those of it without a
/// project, each of which has a folder of its own.
#[derive(Debug, PartialEq)]
pub(crate) struct Group<'a> {
    pub(crate) owner: &'a OwnerKey,
    pub(crate) folder: &'a str,
    pub(crate) own_folder: bool,
    /// The computer's name on the group's newest row, which orders groups
    /// in one folder after the folder itself.
    pub(crate) label: &'a str,
    /// Places in `rows`, newest first.
    pub(crate) rows: Vec<usize>,
}

/// `rows`, newest first, grouped by computer and exact folder. Groups are
/// ordered by folder, then by the computer's name on the group's newest
/// row, then by the computer, each compared byte for byte, so folders
/// differing only in case or a trailing slash stay apart. The sessions
/// without a project come after those, and a group with no folder last.
pub(crate) fn folders(rows: &[Line]) -> Vec<Group<'_>> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    let mut found: BTreeMap<(&OwnerKey, &str, bool), usize> = BTreeMap::new();
    for (at, line) in rows.iter().enumerate() {
        let id = (&line.key.owner, line.folder.as_str(), line.own_folder);
        match found.get(&id) {
            Some(&group) => groups[group].rows.push(at),
            None => {
                found.insert(id, groups.len());
                groups.push(Group {
                    owner: &line.key.owner,
                    folder: &line.folder,
                    own_folder: line.own_folder,
                    label: &line.computer,
                    rows: vec![at],
                });
            }
        }
    }
    // Those in a folder, then those without a project, then those whose
    // folder isn't known.
    let last = |group: &Group<'_>| match (group.folder.is_empty(), group.own_folder) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 2,
    };
    groups.sort_by(|a, b| {
        (last(a), a.folder, a.label, a.owner.as_str()).cmp(&(
            last(b),
            b.folder,
            b.label,
            b.owner.as_str(),
        ))
    });
    groups
}

/// The last part of a folder's path, as a row and a heading show it.
fn base_name(folder: &str) -> &str {
    let trimmed = folder.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(folder)
}

/// The open rail's Sessions list for the window drawn.
pub(crate) fn list(s: &InWindow) -> El {
    #[cfg(test)]
    counts::built_list();
    let window = s.id();
    let number = s.windows.number(window);
    let rail = ShownBy::of(&s.data.quick_session_rails, &number).get(&number);
    let choice = &*s.window().quick_sessions;
    let order = Rc::new(rail.map_or_else(Vec::new, |rail| {
        activity::order(&rail.rows, &choice.activity_hold)
    }));
    let pointer_order = order.clone();
    let keyboard_order = order.clone();
    let scrolled = choice.activity_scrolled.clone();
    let frame = col()
        .key(LIST)
        .role("listbox")
        .label("Sessions")
        .orientation(Orientation::Vertical)
        .focus_group()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .pt(S4)
        .pb(S8)
        .px(S8)
        .on_scroll_offset(move |at| scrolled.set(at.offset[1] > 0.))
        .on_hover_change(move |s: &mut App, on, tx| {
            if let Some(window) = s.windows.live_mut(window)
                && activity::input(
                    &mut window.quick_sessions,
                    Input::Pointer,
                    on,
                    &pointer_order,
                )
            {
                tx.instant();
            }
        })
        .on_focus_within_change(move |s: &mut App, on, tx| {
            crate::rail::split::alfonso_keyboard(s, on, tx);
            if let Some(window) = s.windows.live_mut(window)
                && activity::input(
                    &mut window.quick_sessions,
                    Input::Keyboard,
                    on,
                    &keyboard_order,
                )
            {
                tx.instant();
            }
        });
    let words = match shows(rail, &s.data.link) {
        Shows::Rows => None,
        Shows::Loading(words) => Some(words),
        Shows::Empty => Some(EMPTY),
        Shows::NeedsUpdate => Some(NEEDS_UPDATE),
        Shows::Blank => return frame,
    };
    if let Some(words) = words {
        return frame.child(
            text(words)
                .key(NOTICE)
                .role("status")
                .font(TEXT)
                .color(s.palette.ink_3)
                .wrap()
                .align(Align::Center)
                .w_full()
                .min_w(0.)
                .px(S12)
                .py(S16),
        );
    }
    let Some(rail) = rail else {
        return frame;
    };
    let rows = rail.rows.clone();
    let items = Rc::new(items(&rows, choice.sort, &order));
    let fresh: BTreeSet<_> = rail
        .owners
        .iter()
        .filter(|(_, held)| held.bound && held.status == Some(ScopeStatus::Complete))
        .map(|(owner, _)| owner.clone())
        .collect();
    let selection = choice.selection.clone();
    let menu_row = s
        .window()
        .menu
        .as_ref()
        .and_then(|menu| menu.session_row.as_ref())
        .map(|commands| commands.row.clone());
    // The rows in the order the arrows step through them.
    let order: Rc<Vec<RowKey>> = Rc::new(
        items
            .iter()
            .filter_map(|item| match item {
                Item::Row(at) => Some(rows[*at].key.clone()),
                Item::Heading(_) => None,
            })
            .collect(),
    );
    let mut version = DefaultHasher::new();
    (
        Arc::as_ptr(&rows) as usize,
        // The rows name their computers, which a rename changes.
        s.data.computer_names_stamp(),
        s.session_failure_seen_version(),
        rename::looks_version(s),
        super::session_name::rail_version(s),
        choice.sort == Sort::Folder,
        &selection,
        s.model.now,
    )
        .hash(&mut version);
    (&order, &fresh, &menu_row).hash(&mut version);
    let keys = items.clone();
    let key_rows = rows.clone();
    let built = Drawn {
        window,
        rows,
        items: items.clone(),
        selection,
        menu_row,
        fresh,
    };
    let stack = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            items.len(),
            ROW_HEIGHT + S2,
            move |_: &App, at| match keys.get(at) {
                Some(Item::Row(row)) => Cow::Owned(slot_key(&key_rows[*row].key)),
                Some(Item::Heading(_)) => Cow::Owned(format!("{LIST}-heading-{at}")),
                None => Cow::Borrowed(""),
            },
            move |s: &App, at| built.item(&InWindow::new(s, built.window), at),
        )
        .virtual_rows_version(version.finish());
    // At the start the viewport shows whichever session now comes first.
    // Farther down, a session key holds the reading place across a reorder.
    let stack = if !choice.activity_scrolled.get() {
        stack.no_scroll_anchor()
    } else {
        stack
    };
    crate::ui::scroll_edge_fade(frame.scroll(rune::ScrollSpec::default()), 18.)
        .on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| arrows(&order, ev, tx))
        .child(stack)
}

/// What every line of one list is built from, kept by the list for the
/// lines Rune builds as they come near sight.
struct Drawn {
    window: WindowId,
    rows: Arc<Vec<Line>>,
    items: Rc<Vec<Item>>,
    selection: Option<RowKey>,
    menu_row: Option<RowKey>,
    /// The computers whose list was read whole and is still followed. Only
    /// their sessions are known to be working.
    fresh: BTreeSet<OwnerKey>,
}

impl Drawn {
    fn item(&self, s: &InWindow, at: usize) -> El {
        match self.items.get(at) {
            Some(Item::Heading(words)) => {
                // Keep a session, not a heading, at the viewport edge.
                heading(s, words, at == 0).no_scroll_anchor()
            }
            Some(Item::Row(row)) => {
                let line = &self.rows[*row];
                session(
                    s,
                    line,
                    self.selection.as_ref() == Some(&line.key),
                    self.fresh.contains(&line.key.owner),
                    self.menu_row.as_ref() == Some(&line.key),
                )
            }
            None => el(),
        }
    }
}

/// A heading over the rows after it, in the style of the Fonso list's
/// workspace headings. The first stands close under the rail's header.
fn heading(s: &InWindow, words: &str, first: bool) -> El {
    row()
        .w_full()
        .pt(if first { S2 } else { GROUP_ABOVE })
        .pb(GROUP_BELOW)
        .pl(S6)
        .min_w(0.)
        .child(
            label(words.to_owned(), HEADING_SIZE, SEMIBOLD, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// The words under an untitled session's row: its folder's name and when it
/// started, after its computer's name when it runs on a paired one. The
/// computer the app runs on goes without saying.
fn under_untitled(s: &InWindow, line: &Line) -> String {
    let started = i64::try_from(line.created_at_ms).unwrap_or(i64::MAX);
    let computer = (!line.here).then(|| {
        crate::source::quick_sessions::forms::owner_called(s, &line.key.owner, &line.computer)
    });
    let folder = (!line.folder.is_empty()).then(|| base_name(&line.folder).to_owned());
    computer
        .into_iter()
        .chain(folder)
        .chain([alfonso_core::model::clock(started, s.zone())])
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// One session's row: its title and age, and under them its folder, or,
/// with no title, [`under_untitled`]. A session without a project has No
/// project there, with no folder's icon. The selected row has the sheet
/// behind it and a bar in the accent at the rail's edge.
fn session(s: &InWindow, line: &Line, on: bool, fresh: bool, menu_open: bool) -> El {
    #[cfg(test)]
    counts::built_row();
    let p = &s.palette;
    // Untitled rows share their title, so what is under it is spoken, too.
    let (title, under, spoken) = match &line.title {
        Some(title) => (
            title.clone(),
            if line.own_folder {
                NO_PROJECT.to_owned()
            } else {
                base_name(&line.folder).to_owned()
            },
            title.clone(),
        ),
        None if line.own_folder => (
            UNTITLED.to_owned(),
            NO_PROJECT.to_owned(),
            format!("{UNTITLED}, {NO_PROJECT}"),
        ),
        None => {
            let under = under_untitled(s, line);
            let spoken = format!("{UNTITLED}, {}", ui::computer_spoken(s, &under));
            (UNTITLED.to_owned(), under, spoken)
        }
    };
    let age_from = line.last_activity_at_ms.unwrap_or(line.created_at_ms);
    let look = rename::look(s, &line.key);
    let (title, title_ink) = match look {
        Some(Look::Saving(name)) => (name.clone(), p.ink_3),
        _ => (title, p.ink),
    };
    let age = alfonso_core::model::ago(s.model.now, i64::try_from(age_from).unwrap_or(i64::MAX));
    let working = fresh && line.activity == Some(Activity::Working);
    let stopped = s.session_stopped_by_error(&line.key, line.last_turn_failed.as_ref(), working);
    let age = label(age, LINE_SIZE, ui::REGULAR, p.ink_3);
    // The text still sizes its slot when covered by the ring, without painting
    // or being spoken. The slot is never narrower than the ring.
    let trailing = row()
        .min_w(LINE_SIZE)
        .shrink_by(0.)
        .child(row().grow(1.0))
        .child(if working {
            age.opacity(0.).a11y_hidden()
        } else {
            age
        })
        .children(working.then(|| {
            row()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .center_y()
                .child(row().grow(1.))
                .child(
                    crate::chat::draw::working_ring(s, LINE_SIZE)
                        .key("working-ring")
                        .a11y_hidden(),
                )
        }));
    let key = line.key.clone();
    let enter = line.key.clone();
    let menu_key = line.key.clone();
    // The bar is always there, clear unless the row is selected, and it is
    // the row's last child, so the row holds the same parts in the same
    // order whatever its state, as a Fonso's row does.
    let bar = el()
        .absolute(-9., 12.)
        .w(3.)
        .h(ROW_HEIGHT - 24.)
        .radius(BAR_RADIUS)
        .fill(if on {
            p.picked_mark
        } else {
            rune::Color::TRANSPARENT
        });
    let weight = if on { SEMIBOLD } else { ui::REGULAR };
    let field =
        super::session_name::field(s, &line.key, true, rune::TextStyle::new(TITLE_SIZE, weight));
    let first = row()
        .gap(S6)
        .min_w(0.)
        .center_y()
        .child(
            field
                .unwrap_or_else(|| label(title, TITLE_SIZE, weight, title_ink).truncate())
                .min_w(0.)
                .grow(1.)
                .shrink(),
        )
        .child(trailing);
    let second = row()
        .mt(UNDER_TITLE)
        .h(UNDER_HEIGHT)
        .gap(UNDER_GAP)
        .min_w(0.)
        .shrink()
        .center_y();
    let second = if let Some(reason) = look.and_then(Look::failure) {
        second.child(
            label(reason, LINE_SIZE, ui::REGULAR, p.danger)
                .min_w(0.)
                .shrink()
                .truncate()
                .help(reason),
        )
    } else if let Some(mark) = stopped {
        second.child(
            label(stopped_by_error::WORDS, LINE_SIZE, ui::REGULAR, p.danger)
                .key("stopped-by-error")
                .min_w(0.)
                .shrink()
                .truncate()
                .help(format!("{}\n{under}", mark.help())),
        )
    } else {
        second
            .children((!line.own_folder).then(|| icon(&icons::FOLDER, 10., p.ink_3)))
            .child(ui::computer_name(s, &under, |part| {
                label(part, LINE_SIZE, ui::REGULAR, p.ink_3)
            }))
    };
    // The row has the folder's name; its whole path is shown when the pointer
    // rests on it. A folder made for the session alone has an id for a name.
    let path = (!line.own_folder && !line.folder.is_empty()).then(|| line.folder.clone());
    let cell = row()
        .key(row_key(&line.key))
        .role("option")
        .label(if working {
            format!("{spoken}, working")
        } else if stopped.is_some() {
            format!("{spoken}, {}", stopped_by_error::WORDS)
        } else {
            spoken
        })
        .focusable(true)
        .focus_selected(on)
        // A press that the engine refuses leaves the keyboard where it was;
        // one it takes moves the keyboard to the row itself.
        .preserve_focus_on_press(true)
        .center_y()
        // The border is always there, clear unless selected.
        .border(1., if on { p.rule } else { rune::Color::TRANSPARENT })
        .border_layout()
        .fill(if menu_open {
            p.rail_pressed()
        } else if on {
            p.sheet
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(if menu_open {
            p.rail_pressed()
        } else if on {
            p.sheet
        } else {
            p.sheet_2
        })
        .w_full()
        .h(ROW_HEIGHT)
        .px(S6)
        .gap(S10)
        .radius(ROW_RADIUS)
        .child(icon(
            &icons::MESSAGE_SQUARE,
            17.,
            if on { p.picked_mark } else { p.ink_2 },
        ))
        .child(col().grow(1.).shrink().min_w(0.).child(first).child(second))
        .child(bar)
        .on_press(move |s: &mut App, tx: &mut Tx| activate(s, &key, tx))
        .on_secondary_press(move |s: &mut App, point, tx| {
            menu::show(s, &menu_key, [point.x, point.y], tx);
        })
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            // Return selects, as Space and a press do. A held key selects once.
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                activate(s, &enter, tx);
            }
            true
        });
    let cell = crate::menu::trigger(cell, menu_open);
    let cell = match path {
        Some(path) => cell.help(path),
        None => cell,
    };
    // Each row keeps the room under it inside its own line, so the list's
    // lines measure what they draw.
    col().w_full().pb(S2).child(cell)
}

/// Selects session `key` in the window the press or key came from, and
/// gives its row the keyboard. Where its computer is ready for quick-session
/// interactions, the window shows the session's chat too. A row the engine
/// no longer has changes nothing.
fn activate(s: &mut App, key: &RowKey, tx: &mut Tx) {
    let which = tx.window_key().map(str::to_owned);
    if crate::source::quick_sessions::select(s, which.as_deref(), key) {
        s.cover_page(tx, |s, window| {
            crate::source::quick_sessions::area::open_chat(s, window, key)
        });
        tx.instant();
        crate::ui::focus(tx, row_key(key));
    }
}

/// The arrows on a row: Up and Down to the row above or below, Home and End
/// to the first and the last, each brought into sight. Headings are passed
/// over. `rows` are the rows in the order drawn.
fn arrows(rows: &[RowKey], ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(at) = tx
        .focused()
        .and_then(|focused| rows.iter().position(|row| row_key(row) == focused))
    else {
        return false;
    };
    let to = match ev.key {
        Key::Up => at.checked_sub(1),
        Key::Down => (at + 1 < rows.len()).then_some(at + 1),
        Key::Home => Some(0),
        Key::End => Some(rows.len() - 1),
        _ => return false,
    };
    if let Some(to) = to {
        give_keyboard(&rows[to], tx);
    }
    true
}

/// Brings the row of session `key` into sight and gives it the keyboard.
pub(super) fn give_keyboard(key: &RowKey, tx: &mut Tx) {
    tx.scroll_into_view_in(LIST, slot_key(key));
    crate::ui::focus_when_shown(tx, row_key(key));
}

/// The first row of window `which`'s list as the window draws it, if the list
/// shows rows.
pub(super) fn first_row(s: &App, which: impl Which) -> Option<RowKey> {
    let rail = rail_rows(s, which)?;
    let choice = Shown::peek(&s.windows.get(which).quick_sessions);
    let order = activity::order(&rail.rows, &choice.activity_hold);
    items(&rail.rows, choice.sort, &order)
        .into_iter()
        .find_map(|item| match item {
            Item::Row(at) => Some(rail.rows[at].key.clone()),
            Item::Heading(_) => None,
        })
}

fn listed(s: &App, which: impl Which) -> Option<&Rail> {
    let window = s.windows.get(which);
    if !*Shown::peek(&window.rail_open) || !Shown::peek(&window.quick_sessions).sessions {
        return None;
    }
    rail_rows(s, which)
}

fn rail_rows(s: &App, which: impl Which) -> Option<&Rail> {
    let rail = ShownBy::peek(&s.data.quick_session_rails).get(&s.windows.number(which))?;
    if shows(Some(rail), &s.data.link) != Shows::Rows {
        return None;
    }
    Some(rail)
}

pub(crate) fn is_listed(s: &App, which: impl Which, row: &RowKey) -> bool {
    listed(s, which).is_some_and(|rail| rail.rows.iter().any(|line| &line.key == row))
}

pub(crate) fn rows_in_order(s: &App, which: impl Which) -> Vec<RowKey> {
    let Some(rail) = listed(s, which) else {
        return Vec::new();
    };
    let choice = Shown::peek(&s.windows.get(which).quick_sessions);
    let order = activity::order(&rail.rows, &choice.activity_hold);
    items(&rail.rows, choice.sort, &order)
        .into_iter()
        .filter_map(|item| match item {
            Item::Row(at) => Some(rail.rows[at].key.clone()),
            Item::Heading(_) => None,
        })
        .collect()
}

/// Brings back the keyboard after a list confirmation whose row went away.
pub(crate) fn focus_after_delete(s: &App, which: WindowId, next: Option<&RowKey>, tx: &mut Tx) {
    if let Some(row) = next.filter(|row| is_listed(s, which, row)) {
        give_keyboard(row, tx);
    } else if let Some(row) = first_row(s, which) {
        give_keyboard(&row, tx);
    } else {
        crate::ui::focus_when_shown(tx, super::head::SESSIONS);
    }
}

/// How many times the list and its rows were built, for tests that check
/// a steady window builds nothing again and a long list builds only the
/// rows near sight. A debug build also builds a kept part of the window once
/// more to compare it with what was kept and throws that away; Rune records
/// reads only for a build it keeps, so only those are counted.
#[cfg(test)]
pub(crate) mod counts {
    use std::cell::Cell;

    thread_local! {
        static LISTS: Cell<usize> = const { Cell::new(0) };
        static ROWS: Cell<usize> = const { Cell::new(0) };
    }

    fn kept() -> bool {
        let recording = rune::tracked::pause();
        rune::tracked::resume(recording);
        recording > 0
    }

    pub(super) fn built_list() {
        if kept() {
            LISTS.set(LISTS.get() + 1);
        }
    }

    pub(super) fn built_row() {
        if kept() {
            ROWS.set(ROWS.get() + 1);
        }
    }

    /// The lists and rows built on this thread so far.
    pub(crate) fn built() -> (usize, usize) {
        (LISTS.get(), ROWS.get())
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
