//! A project of the import whose folder isn't on this computer any more:
//! which ones they are, the words and the two buttons on its page and on its
//! card of the review, and what those do. The rules are
//! `alfonso_core::panes::import049::gone`'s.
//!
//! Neither button writes anything: another folder only changes what the next
//! press on Import sends.

use std::collections::BTreeSet;

use alfonso_core::panes::import049::chats::{Group, GroupKey};
use alfonso_core::panes::import049::gone as rules;
use alfonso_core::panes::import049::places::Choice;
use alfonso_core::panes::import049::setup::Project;
use alfonso_core::panes::import049::{ChatRef, Stage};
use alfonso_core::wire::import_run::NewAvatar;
use rune::{El, FileDialogOptions, Tx, col, row, text};

use super::{BACK, IMPORT, NEXT, Opened, go, opened, opened_mut, page_focus, source};
use crate::dialog::BODY_TAB;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{S8, TEXT};

pub(crate) fn words_key(at: usize) -> String {
    format!("import049-folder-gone-{at}")
}

pub(crate) fn choose_key(at: usize) -> String {
    format!("import049-folder-choose-{at}")
}

pub(crate) fn leave_key(at: usize) -> String {
    format!("import049-folder-leave-{at}")
}

/// Whether this computer looked for the folder of `project` and it isn't
/// there.
pub(super) fn looked_gone(s: &App, project: &Project) -> bool {
    match &project.key {
        GroupKey::Folder(path) => s.data.import049.folder_gone(path),
        GroupKey::Project(_) => false,
    }
}

/// The same, or the import that was just tried stopped over it.
pub(super) fn gone(s: &App, opened: &Opened, project: &Project) -> bool {
    looked_gone(s, project) || refused(opened, project)
}

fn refused(opened: &Opened, project: &Project) -> bool {
    let Some(launching) = &opened.launching else {
        return false;
    };
    launching
        .failure
        .as_ref()
        .is_some_and(|refusal| refusal.folder_gone(launching.launch.id_of(&project.key)))
}

/// The first project of the review whose folder is known to be gone, which
/// keeps Import off: the press would only ask the person for nothing.
pub(super) fn off_words(s: &App, opened: &Opened, groups: &[Group]) -> Option<String> {
    let project = opened
        .setup
        .projects
        .iter()
        .find(|project| looked_gone(s, project))?;
    let group = groups.iter().find(|group| group.key == project.key)?;
    Some(rules::foot(&group.name()))
}

/// The folders to look for: those of the projects still to be registered.
fn folders(opened: &Opened) -> BTreeSet<String> {
    opened
        .setup
        .projects
        .iter()
        .filter_map(|project| match &project.key {
            GroupKey::Folder(path) => Some(path.clone()),
            GroupKey::Project(_) => None,
        })
        .collect()
}

/// Looks for the projects' folders when a page that shows them comes into
/// sight, and again when its window comes forward: the person may have put
/// one back, or connected a drive. They may also have signed in to a service,
/// so a list of models that left the page without one is read again, too.
pub(super) fn look(s: &mut App, which: WindowId) {
    let active = *crate::shown::Shown::peek(&s.windows.get(which).window_active);
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let shows = matches!(sheet.stage, Stage::Project(_) | Stage::Review);
    let at = shows.then(|| (sheet.stage, active, folders(sheet)));
    if sheet.looked == at {
        return;
    }
    let came_forward = active && sheet.looked.as_ref().is_some_and(|(_, was, _)| !was);
    if came_forward && matches!(sheet.stage, Stage::Project(_)) {
        source::look_again_now(s);
    }
    let Some(sheet) = opened(s, which) else {
        return;
    };
    if let Some((stage, _, folders)) = &at
        && !folders.is_empty()
        && (active
            || sheet
                .looked
                .as_ref()
                .is_none_or(|(before, _, held)| before != stage || held != folders))
    {
        source::look_for_folders(s, folders.clone());
    }
    if let Some(sheet) = opened_mut(s, which) {
        sheet.looked = at;
    }
}

/// What stands on the page or the card of the project at `at`.
pub(super) fn draw(s: &InWindow, group: &Group, project: &Project, at: usize) -> El {
    let p = &s.palette;
    let button = |label: &str, key: String, press: fn(&mut App, &GroupKey, &mut Tx)| {
        let project = project.key.clone();
        crate::ui::action::compact(s, label, None, true, move |s, tx| press(s, &project, tx))
            .key(key)
            .label(format!("{label}, {}", group.name()))
            .tab_index(BODY_TAB)
            .press_on_return()
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            text(rules::words(group, project.alone()))
                .font(TEXT)
                .color(p.danger)
                .key(words_key(at))
                .role("status")
                .w_full()
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            row()
                .gap(S8)
                .children((!project.alone()).then(|| button(rules::CHOOSE, choose_key(at), choose)))
                .child(button(rules::LEAVE_OUT, leave_key(at), leave_out)),
        )
}

/// Choose another folder…, whose answer goes to the sheet that asked while it
/// still has that project.
fn choose(s: &mut App, project: &GroupKey, tx: &mut Tx) {
    let project = project.clone();
    pick_folder(s, tx, rules::CHOOSE, move |s, which, folder, tx| {
        chosen(s, which, &project, &folder, tx);
    });
}

/// The system's folder picker, titled as the control `label` that opens it.
/// `take` gets the window that asked and the folder. A window a script drives
/// opens no picker.
pub(super) fn pick_folder(
    s: &mut App,
    tx: &mut Tx,
    label: &str,
    take: impl FnOnce(&mut App, WindowId, String, &mut Tx) + 'static,
) {
    let which = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(which).gate.looks_only() {
        return;
    }
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    opened.folder_pick_problem = None;
    let stage = opened.stage;
    tx.open_folder(
        FileDialogOptions {
            title: label.trim_end_matches('…').into(),
            ..Default::default()
        },
        move |s: &mut App, result, tx| {
            if !s.windows.has(which) {
                return;
            }
            if let Some(opened) = opened_mut(s, which).filter(|opened| opened.stage == stage) {
                match crate::panes::projects::picked_path(result) {
                    Ok(Some(folder)) => take(s, which, folder, tx),
                    Ok(None) => {}
                    Err(words) => opened.folder_pick_problem = Some(words),
                }
            }
        },
    );
}

/// Puts the chats of `project` into `folder`: into the project that has it,
/// or into a new one.
pub(super) fn chosen(s: &mut App, which: WindowId, project: &GroupKey, folder: &str, tx: &mut Tx) {
    let GroupKey::Folder(old) = project else {
        return;
    };
    let folder = folder.trim_end_matches(['/', '\\']);
    let Some(sheet) = opened_mut(s, which) else {
        return;
    };
    let Some(chat) = sheet
        .setup
        .projects
        .iter()
        .find(|one| one.key == *project)
        .and_then(|one| one.alfonsos.first())
        .map(|one| one.chat.clone())
        .filter(|_| folder != old && !folder.is_empty())
    else {
        return;
    };
    // Chats that already moved once keep pointing at where they came from.
    let places = sheet.places.get_or_insert_default();
    for from in places.send_on(old, folder) {
        sheet.choices.insert(from, Choice::Into(folder.to_owned()));
    }
    changed(sheet, project);
    replace(s, which, project, &chat);
    show(s, which, Some(&chat), tx);
}

/// Gives the page of `old`, whose chat `chat` has another folder now, to the
/// project of that folder.
fn replace(s: &mut App, which: WindowId, old: &GroupKey, chat: &ChatRef) {
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let Some(scan) = super::programs::scan(s, sheet) else {
        return;
    };
    let known = super::known(s);
    let groups = super::groups(s, sheet, &scan, &known);
    let holds = |group: &&Group| {
        group
            .chats
            .iter()
            .any(|one| alfonso_core::panes::import049::chats::key(one) == *chat)
    };
    let Some(new) = groups.iter().find(holds).map(|group| group.key.clone()) else {
        return;
    };
    let mut setup = sheet.setup.clone();
    setup.moved(old, &new, &groups);
    let make = sheet.avatar;
    let mut drawn = true;
    setup.follow(&groups, &sheet.picks, || {
        make().unwrap_or_else(|| {
            drawn = false;
            NewAvatar {
                kind: String::new(),
                genome: std::sync::Arc::from([]),
                version: None,
            }
        })
    });
    if !drawn {
        return;
    }
    if let Some(sheet) = opened_mut(s, which) {
        sheet.setup = setup;
    }
}

/// What an earlier press said of `project` no longer fits.
fn changed(sheet: &mut Opened, project: &GroupKey) {
    if let Some(launching) = &mut sheet.launching {
        let id = launching.launch.id_of(project);
        launching.failure = launching
            .failure
            .take()
            .and_then(|refusal| refusal.without(id));
    }
}

/// Leave this project out: nothing of it comes, and the others go on.
fn leave_out(s: &mut App, project: &GroupKey, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    let Some(sheet) = opened_mut(s, which) else {
        return;
    };
    let Some(left) = sheet
        .setup
        .projects
        .iter()
        .find(|one| one.key == *project)
        .cloned()
    else {
        return;
    };
    sheet.picks.leave_out(&left);
    sheet.setup.without(project);
    changed(sheet, project);
    show(s, which, None, tx);
}

/// The page to show after a change: the one of `chat`, the one that took the
/// place of a project left out, or the review.
fn show(s: &mut App, which: WindowId, chat: Option<&ChatRef>, tx: &mut Tx) {
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let projects = &sheet.setup.projects;
    if projects.is_empty() {
        return go(s, Stage::Chats, BACK, tx);
    }
    let Stage::Project(at) = sheet.stage else {
        return go(s, Stage::Review, IMPORT, tx);
    };
    let at = chat
        .and_then(|chat| {
            projects
                .iter()
                .position(|one| one.alfonsos.iter().any(|one| one.chat == *chat))
        })
        .unwrap_or(at.min(projects.len() - 1));
    let known = super::known(s);
    let focus = super::programs::scan(s, sheet).map_or_else(
        || NEXT.to_owned(),
        |scan| page_focus(&projects[at], &super::groups(s, sheet, &scan, &known)),
    );
    go(s, Stage::Project(at), &focus, tx);
}
