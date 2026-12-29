//! Reads the list of projects once more when the person comes to it: the
//! place, a project's own page, or a step of New Alfonso that lists the
//! workspaces or projects comes into sight, or its window becomes active. Entorhinal
//! sends no notice when another program, such as `ck` in a terminal, changes
//! the list, so this is when the page can catch up. A list that comes back
//! the same writes nothing.

use std::time::Duration;

use super::*;
use crate::{
    dialog::Dialog, panes::commands::new_alfonso, shown::Shown, source::projects as source,
    state::WindowId,
};

/// The least time between two reads of the list that start here.
const APART: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lists {
    Page,
    Steps,
}

/// A window that shows the list, and whether the person is in it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Look {
    window: WindowId,
    lists: Lists,
    active: bool,
}

#[derive(Default)]
pub(super) struct Looks {
    seen: Vec<Look>,
    /// Each open project page and whether its window was active.
    projects: Vec<(WindowId, String, bool)>,
    project_due: bool,
    /// The person came to the list since it was last asked for.
    due: bool,
    /// A poll is set for when the list may be read again.
    timer: bool,
}

impl Looks {
    /// A read of the list began, for whatever reason.
    pub(super) fn reading(&mut self) {
        self.due = false;
        self.timer = false;
        self.project_due = false;
    }
}

fn looks(s: &App) -> Vec<Look> {
    let mut looks = Vec::new();
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        let active = *state.window_active;
        let mut add = |lists| {
            looks.push(Look {
                window,
                lists,
                active,
            });
        };
        if visible(s, window).is_some() {
            add(Lists::Page);
        }
        if new_alfonso::lists_places(state.dialog.as_ref()) {
            add(Lists::Steps);
        }
    }
    looks
}

/// Whether a form is open in a window that shows the list, or a change is on
/// its way: the list then stays as it is under what the person is doing, and
/// is read once that is over.
fn busy(s: &App) -> bool {
    let state = &s.panes.projects;
    state.sending.is_some()
        || state.locate.choosing()
        || state.looks.seen.iter().any(|look| {
            state
                .form
                .as_ref()
                .is_some_and(|form| form.window == look.window)
                || state
                    .renaming
                    .as_ref()
                    .is_some_and(|renaming| renaming.window == look.window)
                || s.windows
                    .get(look.window)
                    .dialog
                    .as_ref()
                    // The steps are the list itself, not a form over it.
                    .is_some_and(|dialog| {
                        !matches!(dialog, Dialog::Commands(_)) && dialog.is_form()
                    })
        })
}

/// Notes whether the person came to the list since the last poll, and has it
/// read again as soon as it may be. Called once a poll, before the read.
pub(super) fn poll(s: &mut App) {
    let now = looks(s);
    let projects: Vec<_> = now
        .iter()
        .filter(|look| look.lists == Lists::Page)
        .filter_map(|look| {
            page_shown(s, look.window).map(|project| (look.window, project, look.active))
        })
        .collect();
    let state = &mut Shown::quiet(&mut s.panes.projects).looks;
    state.project_due = !projects.is_empty()
        && (state.project_due
            || projects.iter().any(|(window, project, active)| {
                !state
                    .projects
                    .iter()
                    .any(|(old_window, old_project, was_active)| {
                        old_window == window && old_project == project && (*was_active || !*active)
                    })
            }));
    state.projects = projects;
    let came = now.iter().any(|look| {
        !state.seen.iter().any(|was| {
            (was.window, was.lists) == (look.window, look.lists) && (was.active || !look.active)
        })
    });
    state.due = !now.is_empty() && (state.due || came);
    state.seen = now;
    let project_due = state.project_due;
    if !(state.due || project_due) || !source::connected(s) || busy(s) {
        return;
    }
    if project_due {
        Shown::quiet(&mut s.data.projects).check_due = true;
        return;
    }
    // A list that was never read, or couldn't be, has a read of its own due.
    let held = &s.data.projects;
    if held.registry.is_none() || held.failed || held.list_pending.is_some() {
        return;
    }
    let left = held
        .list_begun
        .and_then(|begun| APART.checked_sub(crate::gate::now(s).saturating_duration_since(begun)));
    if let Some(left) = left.filter(|left| !left.is_zero()) {
        if !s.panes.projects.looks.timer
            && let Some(live) = s.live.as_ref()
        {
            live.wake_in(left);
            Shown::quiet(&mut s.panes.projects).looks.timer = true;
        }
        return;
    }
    Shown::quiet(&mut s.data.projects).outdated = true;
}
