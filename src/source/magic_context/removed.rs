//! Reads what removed projects left on this computer: Magic Context's list of
//! every project it keeps something of, and the names Agents and Projects
//! keeps of the removed ones. Both are asked for when the Memories place comes
//! into sight, after a change to what a removed project left, after a project
//! was removed and over a new connection, never at an interval.

use std::{collections::BTreeSet, time::Instant};

use alfonso_core::{
    magic_context::{
        place::{Destination, Tab},
        removed::{Existing, Settled},
    },
    panes::notes::{after_gone, project_read},
    wire::projects::removed::reply as names_in,
};

use super::*;

pub(super) mod delete;

#[derive(Default)]
struct Ask {
    due: bool,
    sent: bool,
    /// Whether the log has its last failure already, so that an older
    /// version's refusal stands there once and not at every look.
    logged: bool,
}

impl Ask {
    fn goes(&mut self) -> bool {
        let goes = self.due && !self.sent;
        if goes {
            *self = Self {
                due: false,
                sent: true,
                ..*self
            };
        }
        goes
    }

    fn answered(&mut self, op: Op, failure: Option<&memories::Failure>) {
        self.sent = false;
        if let Some(failure) = failure.filter(|_| !self.logged) {
            alfonso_core::log_line!("memories: {} failed: {failure:?}", op.name());
        }
        self.logged = failure.is_some();
    }
}

#[derive(Default)]
pub(super) struct Driver {
    pub(super) delete: delete::Driver,
    /// The windows that showed the place at the last look.
    shown: Vec<WindowId>,
    projects: Ask,
    names: Ask,
    /// A review before a project is removed wants to say whether Memories
    /// lists what stays, before that page was ever open.
    for_review: bool,
    /// When Magic Context last named its projects.
    named_at: Option<Instant>,
    /// Which list of existing projects the removed ones were last worked out
    /// from: how many times it was replaced, when it was asked for, and
    /// whether a later read failed. None once an answer makes that old.
    settled: Option<(u64, Option<Instant>, bool)>,
}

impl Driver {
    pub(super) fn read_again(&mut self) {
        self.projects.due = true;
        self.names.due = true;
    }
}

/// Has Magic Context asked whether it lists its projects, once.
pub(crate) fn for_review(s: &mut App) {
    if s.data.magic_context.removed.lists().is_none() {
        let driver = &mut s.data.magic_context_driver.removed;
        driver.projects.due = true;
        driver.for_review = true;
    }
}

/// Follows the lists, and asks for what is due.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let shown = page_windows(s);
    let driver = &mut s.data.magic_context_driver.removed;
    if shown.iter().any(|window| !driver.shown.contains(window)) {
        driver.read_again();
    }
    driver.shown = shown;
    let changed = settle(s) | follow(s, tx);
    delete::poll(s, tx);
    let driver = &s.data.magic_context_driver.removed;
    if (!driver.shown.is_empty() || driver.for_review) && connected(s) {
        s.data.magic_context_driver.removed.for_review = false;
        if s.data.magic_context_driver.removed.projects.goes() {
            send(s, Token::Projects);
        }
        if s.data.magic_context_driver.removed.names.goes() {
            send(s, Token::RemovedNames);
        }
    }
    changed
}

pub(super) fn projects_answered(s: &mut App, answer: Result<Vec<u8>, CallError>) -> bool {
    let answer = decode(&memories::projects(), answer);
    let now = crate::gate::now(s);
    let driver = &mut s.data.magic_context_driver.removed;
    driver
        .projects
        .answered(Op::McProjectsList, answer.as_ref().err());
    if answer.is_ok() {
        driver.named_at = Some(now);
    }
    driver.settled = None;
    Shown::quiet(&mut s.data.magic_context)
        .removed
        .take_stored(answer);
    settle(s)
}

pub(super) fn names_answered(s: &mut App, answer: Result<Vec<u8>, CallError>) -> bool {
    let answer = answer
        .map_err(|error| memories::Failure::from_call(&error))
        .and_then(|bytes| {
            names_in(&bytes).map_err(|error| memories::Failure::Unreadable(error.to_string()))
        });
    let driver = &mut s.data.magic_context_driver.removed;
    driver
        .names
        .answered(Op::ProjectRemoved, answer.as_ref().err());
    driver.settled = None;
    Shown::quiet(&mut s.data.magic_context)
        .removed
        .take_names(answer.ok());
    settle(s)
}

/// Works out the removed projects anew when either side of the comparison
/// changed.
fn settle(s: &mut App) -> bool {
    let data = &mut s.data;
    let projects = Shown::peek(&data.projects);
    let driver = &mut data.magic_context_driver.removed;
    let against = (projects.lists, projects.taken, projects.failed);
    if driver.settled == Some(against) {
        return false;
    }
    driver.settled = Some(against);
    let existing = match (&projects.registry, projects.taken) {
        (Some(listing), Some(taken)) if !projects.failed => Existing::Read {
            listing,
            since: driver.named_at.is_some_and(|named| taken >= named),
        },
        _ => Existing::Unknown,
    };
    let mut settled = Settled::default();
    let changed = apply_place(&mut data.magic_context, |held| {
        settled = held.removed.settle(existing);
        settled.changed
    });
    if settled.read_again {
        driver.read_again();
    }
    if settled.list_again {
        crate::source::projects::outdated(data);
        s.wake_for_poll();
    }
    changed
}

/// Keeps each window on something that exists. A project that was removed or
/// came back while its page is open has other tabs now, and one that has
/// nothing left here gives way to the first project of the menu.
fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let seen = Seen {
            held: &s.data.magic_context,
            view: view_of(s, window),
        };
        let Some(project) = seen.project() else {
            continue;
        };
        if seen.held.removed.left_nothing(project)
            && !seen
                .held
                .leftovers
                .get(project)
                .is_some_and(|page| page.busy)
        {
            let first = s
                .data
                .projects
                .registry
                .as_ref()
                .and_then(|listing| seen.first_project(listing))
                .map_or(Destination::You, |id| Destination::Project(id.to_owned()));
            s.change_magic(window, |view, pages| view.select(first, pages));
            // What had the keyboard went with the page.
            if s.windows.id(tx.window_key()) == Some(window) && visible(s, window) {
                crate::ui::focus_when_shown(tx, crate::magic_context::CHOOSE_PROJECT);
            }
            changed = true;
        } else if !seen.tabs().contains(&seen.view.tab) {
            let tab = seen
                .removed()
                .map_or(Tab::Memories, |removed| removed.opening_tab());
            s.windows.get_mut(window).magic.select_tab(tab);
            changed = true;
        }
    }
    changed
}

/// A run changed something of `project`: what a removed one has left is
/// counted again.
pub(super) fn changed(s: &mut App, project: &str) {
    if s.data.magic_context.removed.get(project).is_some() {
        s.data.magic_context_driver.removed.read_again();
        s.wake_for_poll();
    }
}

pub(super) fn notes_read(project: &str) -> MountedRead {
    let owner = Destination::Project(project.into()).owner();
    mounted(owner, &project_read(project, None))
}

/// Reads on in each list of notes that a window has scrolled near its end.
pub(super) fn more_notes(s: &mut App) {
    let mut due = Vec::new();
    for window in page_windows(s) {
        let seen = Seen {
            held: &s.data.magic_context,
            view: view_of(s, window),
        };
        if seen.view.tab != Tab::Notes {
            continue;
        }
        let (Some(project), Some(list)) = (seen.project(), seen.notes()) else {
            continue;
        };
        let first = notes_read(project);
        // One read of a list at a time: a page and a reading from the top
        // would each say where the list goes on.
        let sent = &s.data.magic_context_driver.sent;
        if sent.iter().any(|read| same_list(read, &first)) {
            continue;
        }
        if let Some(cursor) = list.cursor_near(seen.view.notes.sight.end) {
            let owner = seen.view.destination.owner();
            let next = mounted(owner, &project_read(project, Some(cursor.to_owned())));
            add_new(&mut due, [next]);
        }
    }
    for read in due {
        start(s, read, PageStep::More);
    }
}

fn same_list(read: &MountedRead, first: &MountedRead) -> bool {
    read.op == first.op
        && read.owner == first.owner
        && read.session == first.session
        && read.place == first.place
}

/// Takes a page of a removed project's notes. A note that is open in a window
/// and gone from the list gives way to the one that took its place.
pub(super) fn notes_answered(
    s: &mut App,
    read: &MountedRead,
    answer: Result<Vec<u8>, CallError>,
    tx: &mut Tx,
) -> bool {
    let Some(project) = read.owner.as_ref().and_then(|owner| owner.owner.as_deref()) else {
        return false;
    };
    let cursor = read.params["cursor"].as_str();
    let before = s
        .data
        .magic_context
        .project_notes
        .get(project)
        .cloned()
        .unwrap_or_default();
    // The list was read from its top since this page was asked for.
    if cursor.is_some() && before.cursor_near(usize::MAX) != cursor {
        return false;
    }
    let reply = decode(&project_read(project, None), answer);
    if let Err(failure) = &reply {
        log_failed(s.data.magic_context.read_failed, read, failure);
    }
    let failed = reply
        .as_ref()
        .is_err_and(|failure| !failure.project_unknown());
    let mut list = before.clone();
    list.answer(cursor, reply);
    let here = s.windows.id(tx.window_key());
    for window in s.windows.ids() {
        let mut moved = None;
        change_view(&mut s.windows, window, |view| {
            if view.project() != Some(project) {
                return false;
            }
            let mut changed = false;
            if list.whole() {
                let has = |id| list.rows().iter().any(|note| note.id == id);
                for dispatch in view.commands.values_mut() {
                    changed |= dispatch.forget_gone_project_notes(project, has);
                }
            }
            if let Some(at) = view.notes.open.and_then(|id| list.gone(&before, id)) {
                view.notes.open = after_gone(list.rows(), at);
                view.notes.reached = view.notes.open;
                moved = Some(view.notes.open);
                changed = true;
            }
            changed
        });
        if let Some(next) = moved
            && here == Some(window)
        {
            crate::magic_context::project_note_gone(next, tx);
        }
    }
    apply_place(&mut s.data.magic_context, |held| {
        let failure = std::mem::replace(&mut held.read_failed, failed) != failed;
        if held.project_notes.get(project) == Some(&list) {
            return failure;
        }
        held.project_notes.insert(project.to_owned(), list);
        true
    })
}
