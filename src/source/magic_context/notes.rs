//! Connect the shown Notes panes to the shared Magic Context watch and dispatch.

use std::collections::BTreeMap;

use alfonso_core::{
    magic_context::dispatch::MountedRead,
    panes::notes::{Home, after_gone},
};
use rune::Tx;
use subc_client_rs::CallError;

use super::{App, Plan, Shown, Slot, Token, decode, send};
use crate::magic_context::notes::{View, dialog, shown};
use crate::state::Which;

/// Keeps each window's own Notes views on its current page. Two windows
/// showing the same Alfonso's notes share the read, but each keeps its own
/// selection and its own range of notes in view, which decides when it
/// pages.
pub(super) fn demand(s: &mut App, wanted: &mut Vec<MountedRead>, projects: &mut Vec<String>) {
    for window in s.windows.ids() {
        let shown_here = shown(s, window);
        let covered = s.covered(window);
        for (_, home) in &shown_here {
            follow_link(s, home);
            dialog::follow(s, window, home);
        }
        let state = s.windows.get_mut(window);
        let page = &state.view.id;
        Shown::apply(&mut state.panes.notes, |held| {
            let switched = held.page != *page;
            if switched {
                held.page.clone_from(page);
                held.by_pane.clear();
            }
            let same = held.by_pane.len() == shown_here.len()
                && shown_here.iter().all(|(pane, home)| {
                    held.by_pane
                        .get(pane)
                        .is_some_and(|view| &view.home == home)
                });
            if same {
                return switched;
            }
            // The same notes over another link keep the pane's place in them.
            held.by_pane.retain(|pane, view| {
                let home = shown_here.iter().find(|(id, _)| pane == id);
                let home = home.filter(|(_, home)| view.home.same_notes(home));
                if let Some((_, home)) = home {
                    view.home.clone_from(home);
                }
                home.is_some()
            });
            for (pane, home) in &shown_here {
                held.by_pane
                    .entry(*pane)
                    .or_insert_with(|| View::new(home.clone()));
            }
            true
        });
        // Under a quick session the pane keeps its place and reads nothing.
        if covered {
            continue;
        }
        for (_, home) in shown_here {
            // Its computer has no link to read it over.
            if home.waits() {
                continue;
            }
            let read = home.mounted();
            if !wanted.contains(&read) {
                wanted.push(read);
            }
            // This computer's watch follows only the projects read here; a
            // paired computer's notes are read again as its own context
            // watch names their chat.
            if home.place.is_none() && !projects.contains(&home.project) {
                projects.push(home.project);
            }
        }
    }
}

/// Holds the notes read over a link that is gone for `home`, the same notes
/// over the link that took its place, until its own read answers.
fn follow_link(s: &mut App, home: &Home) {
    let held = &Shown::peek(&s.panes.notes).lists;
    if held.contains_key(home) {
        return;
    }
    let Some(before) = held.keys().find(|held| held.same_notes(home)).cloned() else {
        return;
    };
    // The pane shows the same rows either way.
    let held = Shown::quiet(&mut s.panes.notes);
    if let Some(list) = held.lists.remove(&before) {
        held.lists.insert(home.clone(), list);
    }
}

pub(super) fn mounted_home(s: &App, read: &MountedRead) -> Option<Home> {
    s.windows
        .ids()
        .into_iter()
        .flat_map(|window| shown(s, window))
        .map(|(_, home)| home)
        .find(|home| home.mounted() == *read)
}

pub(super) fn more(s: &mut App) {
    let pages: Vec<_> = s
        .windows
        .iter()
        .flat_map(|window| Shown::peek(&window.panes.notes).by_pane.values())
        .filter_map(|view| {
            let cursor = s
                .panes
                .notes
                .lists
                .get(&view.home)?
                .cursor_near(view.sight.end)?;
            Some((view.home.clone(), cursor.to_owned()))
        })
        .collect();
    let driver = &mut s.data.magic_context_driver;
    let mut tokens = Vec::new();
    for (home, cursor) in pages {
        let read = home.mounted();
        if driver.wanted.0.contains(&read)
            && !driver.sent.contains(&read)
            && !driver.due.contains(&read)
        {
            driver.sent.push(read);
            tokens.push(Token::Notes(home, Some(cursor)));
        }
    }
    for token in tokens {
        send(s, token);
    }
}

pub(super) fn answer(
    s: &mut App,
    home: Home,
    cursor: Option<&str>,
    answer: Result<Vec<u8>, CallError>,
    tx: &mut Tx,
) -> bool {
    let driver = &mut s.data.magic_context_driver;
    let mounted = home.mounted();
    driver.sent.retain(|sent| sent != &mounted);
    if !driver.wanted.0.contains(&mounted) {
        return false;
    }
    let reply = decode(&home.read(cursor.map(str::to_owned)), answer);
    if let Err(failure) = &reply
        && !failure.session_moved()
        && !failure.project_unknown()
    {
        // The pane shows one plain line for every failure; the log keeps what
        // Magic Context answered, so a refused read can be traced.
        alfonso_core::log_line!(
            "notes: {}: the read failed: {failure:?}",
            home.session.session
        );
    }
    let mut list = s.panes.notes.lists.get(&home).cloned().unwrap_or_default();
    list.answer(cursor, reply);
    let mut settled = false;
    if list.whole() {
        // A change left open to a note that is gone keeps no other waiting.
        for window in s.windows.iter_mut() {
            Shown::apply(&mut window.magic, |view| {
                let went = view
                    .commands
                    .values_mut()
                    .map(|dispatch| {
                        dispatch.forget_gone_notes(&home.session, |id| {
                            list.rows().iter().any(|note| note.id == id)
                        })
                    })
                    .fold(false, |any, went| any | went);
                settled |= went;
                went
            });
        }
    }
    let before = s.panes.notes.lists.get(&home);
    if before == Some(&list) {
        return settled;
    }
    // The note an open dialog shows is gone, as after its Dismiss or Delete:
    // the dialog goes on to the note that took its place, in every window
    // that shows it.
    let gone: Vec<_> = s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| {
            let opened = dialog::shown(s, window).filter(|opened| opened.home == home)?;
            let at = list.gone(before?, opened.id)?;
            Some((window, after_gone(list.rows(), at)))
        })
        .collect();
    for window in s.windows.iter_mut() {
        Shown::apply(&mut window.panes.notes, |held| {
            let mut changed = false;
            for view in held.by_pane.values_mut().filter(|view| view.home == home) {
                if let Some(id) = view.selection.picked
                    && !list.rows().iter().any(|note| note.id == id)
                {
                    view.selection.picked = None;
                    changed = true;
                }
            }
            changed
        });
    }
    s.panes.notes.lists.insert(home, list);
    // The window whose frame took the read moves its keyboard with its
    // dialog; another window has no keys of its own here to move.
    let here = s.windows.id(tx.window_key());
    for (window, next) in gone {
        if Some(window) == here {
            dialog::gone(s, next, tx);
        } else {
            dialog::gone_elsewhere(s, window, next);
        }
    }
    true
}

pub(super) fn plans(s: &App, which: impl Which, plans: &mut BTreeMap<Slot, Plan>) {
    for (pane, home) in shown(s, which) {
        if let Some(plan) = plan_for(s, which, pane, &home) {
            plans.insert(Slot::Note(pane), plan);
        }
    }
}

pub(super) fn plan(s: &App, which: impl Which, pane: u64) -> Option<Plan> {
    let (_, home) = shown(s, which)
        .into_iter()
        .find(|(shown, _)| *shown == pane)?;
    plan_for(s, which, pane, &home)
}

/// A note's commands are offered while its dialog is the one on top of the
/// window `which`, for the note the dialog shows.
fn plan_for(s: &App, which: impl Which, pane: u64, home: &Home) -> Option<Plan> {
    let window = s.windows.get(which);
    Shown::peek(&window.panes.notes)
        .for_pane(&window.view.id, pane)
        .filter(|view| &view.home == home)?;
    let opened =
        dialog::shown(s, which).filter(|opened| opened.pane == pane && &opened.home == home)?;
    let (target, previews) = home.actions(opened.id)?;
    Some((target, previews.into()))
}
