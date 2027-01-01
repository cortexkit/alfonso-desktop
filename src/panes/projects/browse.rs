//! The folder browser a Projects form, or a workspace's folder row, opens on
//! a paired computer: the shared folder browser (`dialog/folder_browser.rs`)
//! in a dialog of its own, over the form. It starts at that computer's
//! places, names it in its title and says what the folder is for under it.
//! It offers no other computer.
//!
//! Opening, browsing and choosing write nothing: each read goes over the
//! link and offers the browser opened on, and only while the form or row
//! that opened it still stands on the same computer, pairing and link.
//! "Choose this folder" hands back the open folder, as the computer listed
//! it whole, byte for byte; a project's name follows that folder's own
//! name as the computer gave it.

use alfonso_core::panes::details_dialog::folder_browser::Browser;
use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::projects::paired::Purpose;
#[cfg(test)]
use alfonso_core::panes::projects::paired::browse_title;
use alfonso_core::panes::projects::project_folder::check_listed;
use alfonso_core::wire::Op;
use rune::{KeyEvent, Tx};

use super::computers::Known;
use super::paired::{self, Picked};
use super::*;
use crate::dialog::folder_browser::sheet::{self, Buttons, Sheet};
use crate::dialog::folder_browser::{self as shared, Host, Move, Seen};
use crate::dialog::{Dialog, Frame};
use crate::source::agent_dialogs::details::Browsed;
use crate::source::projects::paired::{self as source, Destination};

/// The browser's Cancel, Choose this folder and Try again.
const CANCEL: &str = "projects-browse-cancel";
const CHOOSE: &str = "projects-browse-choose";
const AGAIN: &str = "projects-browse-again";

/// What a browser chooses a folder for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Locate(u64),
    /// The form numbered `form`'s workspace folder, or its project's.
    Form {
        form: u64,
        workspace: bool,
    },
    /// Another folder for the workspace `workspace`, which the computer
    /// listed with the folder `from` (`None` for none) when its Change…
    /// was pressed.
    Row {
        workspace: String,
        from: Option<String>,
    },
}

/// A folder browser open on a paired computer from the Projects place.
pub struct Opened {
    /// Numbers the browser, so a read's answer finds its own.
    number: u64,
    pane: u64,
    field: Field,
    machine: String,
    fingerprint: String,
    to: Destination,
    /// The computer's label, as the title names it.
    computer: String,
    purpose: String,
    /// Whether the form's project had no folder when the browser opened.
    no_folder: bool,
    browser: Browser,
    pub(crate) return_focus: String,
}

/// The browser as the shared folder browser finds and moves it.
enum InProjects {}

impl Host for InProjects {
    const KEY: &'static str = "projects-browse";

    fn seen(s: &App, which: WindowId) -> Option<Seen<'_>> {
        let opened = opened(s, which)?;
        Some(Seen {
            browser: &opened.browser,
            lead: None,
            roots: &[],
        })
    }

    fn current(s: &App, which: WindowId) -> bool {
        opened(s, which).is_some_and(|opened| stands(s, which, opened))
    }

    fn act(s: &mut App, which: WindowId, step: Move<'_>) -> bool {
        opened_mut(s, which).is_some_and(|opened| sheet::take(&mut opened.browser, step))
    }
}

/// Whether `dialog` is the browser numbered `number`.
fn numbered(dialog: &Dialog, number: u64) -> bool {
    matches!(dialog, Dialog::ProjectFolder(opened) if opened.number == number)
}

fn opened(s: &App, which: WindowId) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::ProjectFolder(opened)) => Some(opened),
        _ => None,
    }
}

pub(super) fn choosing_move(s: &App, which: WindowId, number: u64) -> bool {
    opened(s, which).is_some_and(|b| b.field == Field::Locate(number))
}

fn opened_mut(s: &mut App, which: WindowId) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::ProjectFolder(opened)) => Some(opened),
        _ => None,
    }
}

/// The folder browser open in the window `which`, for a picture to answer
/// its reads with recorded replies.
pub(super) fn browser_mut(s: &mut App, which: WindowId) -> Option<&mut Browser> {
    opened_mut(s, which).map(|opened| &mut opened.browser)
}

/// The paired computers the open folder browsers read, by fingerprint.
pub(super) fn fingerprints(s: &App) -> Vec<String> {
    s.windows
        .ids()
        .into_iter()
        .filter_map(|which| Some(opened(s, which)?.fingerprint.clone()))
        .collect()
}

/// Whether what the browser in the window `which` was opened on still
/// stands: the same computer, pairing and link, its folders still shared
/// in the offers it opened on, and the form or row that opened it still
/// waiting for a folder from it.
fn stands(s: &App, which: WindowId, opened: &Opened) -> bool {
    if opened.browser.lost() || s.panes.projects.sending.is_some() {
        return false;
    }
    let known = Known::new(s);
    let Some(reach) = paired::reach(s, &known, &opened.machine) else {
        return false;
    };
    let Some(binding) = reach.binding.as_ref() else {
        return false;
    };
    if reach.fingerprint != opened.fingerprint
        || binding.number != opened.to.binding.number
        || opened.to.catalog.offer(binding, Op::CoreFolderBrowse) != Offer::Shared
    {
        return false;
    }
    match &opened.field {
        Field::Locate(number) => locate::waiting(s, which, opened.pane, *number),
        Field::Form { form, .. } => {
            s.panes
                .projects
                .form_in(which, opened.pane)
                .is_some_and(|held| {
                    held.number == *form
                        && !held.settled(s)
                        && held.no_folder == opened.no_folder
                        && held.picked().is_some_and(|picked| {
                            picked.machine == opened.machine
                                && picked.fingerprint == opened.fingerprint
                                && picked.link == Some(opened.to.binding.number)
                        })
                })
        }
        Field::Row { workspace, from } => super::paired_folders::row_stands(
            s,
            which,
            opened.pane,
            &opened.machine,
            workspace,
            from.as_deref(),
        ),
    }
}

struct Opening {
    pane: u64,
    field: Field,
    picked: Picked,
    purpose: String,
    no_folder: bool,
    return_focus: String,
}

fn open(s: &mut App, opening: Opening, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(to) = source::destination(s, &opening.picked.fingerprint) else {
        return;
    };
    if to.catalog.offer(&to.binding, Op::CoreFolderBrowse) != Offer::Shared {
        return;
    }
    s.panes.projects.attempts += 1;
    let opened = Opened {
        number: s.panes.projects.attempts,
        pane: opening.pane,
        field: opening.field,
        machine: opening.picked.machine,
        fingerprint: opening.picked.fingerprint,
        to,
        computer: opening.picked.label,
        purpose: opening.purpose,
        no_folder: opening.no_folder,
        browser: Browser::default(),
        return_focus: opening.return_focus,
    };
    s.open_dialog(window, Dialog::ProjectFolder(Box::new(opened)));
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
    s.wake_for_poll();
}

/// Choose… pressed on the form open in `pane` of the window `tx` runs in,
/// whose computer is a paired one: its folder browser opens on that
/// computer's places.
pub(super) fn open_for_form(s: &mut App, pane: u64, workspace: bool, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if !paired::chooser(s, form, workspace).0 {
        return;
    }
    let Some(picked) = form.picked().cloned() else {
        return;
    };
    let named = |edit: &TextEdit| Some(edit.text.trim().to_owned()).filter(|name| !name.is_empty());
    let purpose = match (&form.kind, workspace) {
        (FormKind::Workspace, true) => {
            Purpose::NewWorkspace(named(&form.workspace_name).as_deref()).words()
        }
        (FormKind::Workspace, false) => {
            Purpose::FirstProject(named(&form.workspace_name).as_deref()).words()
        }
        (FormKind::Project { name, .. }, _) => Purpose::NewProject(Some(name)).words(),
    };
    let opening = Opening {
        pane,
        field: Field::Form {
            form: form.number,
            workspace,
        },
        picked,
        purpose,
        no_folder: form.no_folder,
        return_focus: Action::ChooseFormFolder { workspace }.id(),
    };
    open(s, opening, tx);
}

pub(super) fn open_for_move(
    s: &mut App,
    pane: u64,
    number: u64,
    picked: Picked,
    project: &str,
    focus: String,
    tx: &mut Tx,
) {
    open(
        s,
        Opening {
            pane,
            field: Field::Locate(number),
            picked,
            purpose: format!("Choose the new location of {project}."),
            no_folder: false,
            return_focus: focus,
        },
        tx,
    );
}

/// "Choose a folder…" in the menu of a paired computer's folder row on a
/// workspace's page: the browser opens on that computer, for the
/// workspace whose folder there is `from` now.
pub(super) fn open_for_row(
    s: &mut App,
    pane: u64,
    picked: Picked,
    workspace: (&str, &str),
    from: Option<String>,
    tx: &mut Tx,
) {
    let (id, name) = workspace;
    let opening = Opening {
        pane,
        field: Field::Row {
            workspace: id.to_owned(),
            from,
        },
        return_focus: Action::PeerFolderMenu {
            machine: picked.machine.clone(),
            workspace: id.to_owned(),
        }
        .id(),
        picked,
        purpose: Purpose::Workspace(name).words(),
        no_folder: false,
    };
    open(s, opening, tx);
}

/// Sends each browser's due read, and closes a browser whose form, row,
/// computer, pairing, link or folder sharing no longer stands: nothing it
/// showed counts any more. True when a browser changed.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    for which in s.windows.ids() {
        let Some(opened) = opened(s, which) else {
            continue;
        };
        if !stands(s, which, opened) {
            let field = opened.field.clone();
            let focus = opened.return_focus.clone();
            s.close_dialog(which);
            if s.windows.id(tx.window_key()) == Some(which) {
                match field {
                    Field::Form { .. } => crate::ui::focus_when_shown(tx, focus),
                    Field::Row { .. } | Field::Locate(_) => crate::ui::focus_when_shown(tx, SEARCH),
                }
            }
            changed = true;
            continue;
        }
        let number = opened.number;
        let to = opened.to.clone();
        if let Some((request, read)) =
            opened_mut(s, which).and_then(|opened| opened.browser.start())
        {
            source::browse(s, number, request, read, &to);
            changed = true;
        }
    }
    changed
}

/// The answer to the read numbered `request` of the browser numbered
/// `number`: it lands only on that browser, for the read on its way, while
/// what it was opened on still stands.
pub(super) fn browsed(s: &mut App, number: u64, request: u64, answer: Browsed, tx: &mut Tx) {
    let Some(which) = s.windows.ids().into_iter().find(|&which| {
        s.dialog_in(which, |dialog| numbered(dialog, number))
            .is_some()
    }) else {
        return;
    };
    // Another dialog can stand over the browser, which then keeps the
    // keyboard.
    let on_top = opened(s, which).is_some();
    let is = |dialog: &Dialog| numbered(dialog, number);
    if !matches!(s.dialog_in(which, is), Some(Dialog::ProjectFolder(opened)) if stands(s, which, opened))
    {
        return;
    }
    let Some(Dialog::ProjectFolder(opened)) = s.dialog_in_mut(which, is) else {
        return;
    };
    let moved = match answer {
        Browsed::Places(result) => {
            opened.browser.finish_places(request, result);
            false
        }
        Browsed::Page(result) => opened.browser.finish_page(request, result) == Some(true),
    };
    if moved && on_top && s.windows.id(tx.window_key()) == Some(which) {
        shared::show_highlight::<InProjects>(s, which, tx);
    }
}

/// The browser's keys, ahead of whatever holds the keyboard in it.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    shared::key::<InProjects>(s, ev, tx)
}

/// "Choose this folder": the open folder the computer listed whole goes to
/// the form's field, or to the workspace row's review, exactly as the
/// computer gave its path. A project's name follows the folder's own name
/// while it is empty or still reads as the last folder's.
fn choose(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, which).filter(|opened| stands(s, which, opened)) else {
        return;
    };
    let Some(listed) = opened.browser.complete() else {
        return;
    };
    if check_listed(&listed.path).is_err() {
        let parent = listed
            .parents
            .iter()
            .rposition(|folder| check_listed(&folder.path).is_ok());
        if let Some(opened) = opened_mut(s, which)
            && opened.browser.open_crumb(parent)
        {
            s.wake_for_poll();
            tx.instant();
        }
        return;
    }
    let path = listed.path.clone();
    let name = listed.name.clone();
    let field = opened.field.clone();
    let pane = opened.pane;
    let machine = opened.machine.clone();
    let focus = opened.return_focus.clone();
    let catalog = opened.to.catalog.clone();
    match field {
        Field::Locate(number) => {
            s.close_dialog(which);
            locate::picked(s, which, pane, number, Ok(Some(path)), tx);
        }
        Field::Form { workspace, .. } => {
            let Some(form) = s.panes.projects.form.as_mut() else {
                return;
            };
            form.chosen_on = Some(catalog);
            if workspace {
                form.workspace_folder = Some(path);
            } else {
                form.name_after(&name);
                form.project_folder = Some(path);
                // A project with a folder isn't one without.
                form.no_folder = false;
            }
            super::paired::touch(&mut s.panes.projects);
            s.close_dialog(which);
            crate::ui::focus_when_shown(
                tx,
                if workspace {
                    focus
                } else {
                    forms::PROJECT_NAME.into()
                },
            );
        }
        Field::Row { workspace, from } => {
            s.close_dialog(which);
            let proposed = super::paired_folders::Proposed {
                machine,
                workspace,
                from,
                to: Some(path),
                on: catalog,
            };
            super::paired_folders::review(s, which, pane, proposed, tx);
        }
    }
    tx.instant();
}

/// Cancel, Escape or the close button: the browser closes and the keyboard
/// goes back to the Choose… it was opened from.
fn cancel(s: &mut App, tx: &mut Tx) {
    crate::dialog::close(s, tx);
}

/// Try again under a read that failed: the view's read goes once more.
fn retry(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !opened(s, which).is_some_and(|opened| stands(s, which, opened)) {
        return;
    }
    if let Some(opened) = opened_mut(s, which)
        && opened.browser.retry()
    {
        s.wake_for_poll();
        tx.instant();
    }
}

/// The browser as a dialog: its title naming the computer, what the folder
/// is for under it, the shared browser, and Cancel and Choose this folder.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let sheet = Sheet {
        browser: &opened.browser,
        computer: &opened.computer,
        purpose: opened.purpose.clone(),
        current: stands(s, s.id(), opened),
        refusal: opened
            .browser
            .complete()
            .and_then(|folder| check_listed(&folder.path).err()),
    };
    let buttons = Buttons {
        cancel: (CANCEL, cancel),
        choose: (CHOOSE, choose),
        again: (AGAIN, retry),
    };
    sheet::frame::<InProjects>(s, sheet, buttons)
}

/// The browser open in `which`, for a test: its title's computer, its
/// purpose and the path it would choose.
#[cfg(test)]
pub(crate) fn shown(s: &App, which: WindowId) -> Option<(String, String, Option<String>)> {
    let opened = opened(s, which)?;
    Some((
        browse_title(&opened.computer),
        opened.purpose.clone(),
        opened.browser.complete().map(|listed| listed.path.clone()),
    ))
}

/// The browser's Choose this folder, pressed in the window `tx` runs in,
/// for a test.
#[cfg(test)]
pub(crate) fn choose_for_test(s: &mut App, tx: &mut Tx) {
    choose(s, tx);
}

/// A press on the row at `path` in the browser the window `which` shows,
/// as a pointer gives it, for a test.
#[cfg(test)]
pub(crate) fn press_row_for_test(s: &mut App, which: WindowId, path: &str) -> bool {
    opened(s, which).is_some_and(|opened| stands(s, which, opened))
        && InProjects::act(s, which, Move::Press(path))
}
