//! The Catalog side's one action for a package that isn't installed:
//! reviewing its installation, or using a memory pack for a project. The
//! button and the line under it come from core's rules
//! (`alfonso_core::panes::catalog::install`).
//!
//! Install opens the review (`review`) and asks this computer to check the
//! package. Only Install in the review saves the choice. Once Fonsos and
//! Projects' record of what's installed lists the package, the button gives
//! way to what uses it, its update and its removal. "Use for a project…"
//! opens a picker of the projects and hands the pick over to the Projects
//! place's own change of pack, which asks before anything changes. A
//! project already on the pack is marked in that picker and can't be
//! picked.

use alfonso_core::panes::catalog::install::{self as rules, Action, Press};
use alfonso_core::panes::catalog::review::{self as rules_review, Operation};
use alfonso_core::panes::catalog::{Selection, in_use, selection};
use alfonso_core::wire::cloud_catalog::browse::Package;
use rune::{El, HasPopup, Tx, col, row};

use super::super::flows::line;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::REGULAR;
use crate::ui::action::{Size, Weight};
use crate::ui::picker::{self, Lead, Words};
use crate::ui::scale::S8;

/// The button's key in pane `pane`, which the project picker hangs under.
pub(super) fn button_key(pane: u64) -> String {
    format!("catalog-{pane}-action")
}

/// The words of the project picker, as the Flows place's Alfonso picker's
/// are.
const PROJECTS: Words = Words {
    list: "Projects",
    find: "Find a project",
    none: "No project matches",
};

/// What the side offers for `package` in its present state.
pub(super) fn action(s: &App, package: &Package) -> Option<Action> {
    let held = &s.data.cloud_catalog;
    let listed = match selection(&package.name, held.installed.as_ref()) {
        Selection::Removing(_) | Selection::Unclear => return None,
        Selection::Selected(_) => true,
        Selection::Unread | Selection::Absent => false,
    };
    let mut action = rules::action(package, listed)?;
    // A project is picked from the list of projects, each marked when it
    // already uses the pack, so the button waits for that list, for every
    // project's read and for the kinds of project (which name each kind's
    // default pack) rather than open a picker that offers a project the
    // pack is already in use for.
    if action.press == Press::PickProject
        && (crate::panes::projects::projects(s).is_none()
            || !s.data.cloud_catalog.contexts.settled()
            || s.data.projects.kinds.is_none())
    {
        action.enabled = false;
    }
    Some(action)
}

/// The key of the side's Check status in pane `pane`.
pub(super) fn status_key(pane: u64) -> String {
    format!("catalog-{pane}-check-status")
}

/// The change of the approval of `package` on this computer whose outcome
/// isn't known yet, if one was sent this session.
pub(super) fn unresolved(s: &App, package: &str) -> Option<Operation> {
    s.data
        .cloud_catalog
        .reviews
        .attempts
        .unresolved(&rules_review::ReviewKey::fleet(
            crate::source::catalog_reads::reviews::HERE,
            package,
        ))
        .map(|attempt| attempt.tuple.operation)
}

/// While an approval of `package` sent this session hasn't ended, the
/// side offers Check status in place of its other actions, whatever the
/// list of what's installed says: it opens that approval's own status view
/// again, which prepares, installs and updates nothing.
pub(super) fn pending(s: &InWindow, pane: u64, package: &Package) -> Option<El> {
    let attempt =
        s.data
            .cloud_catalog
            .reviews
            .attempts
            .unresolved(&rules_review::ReviewKey::fleet(
                crate::source::catalog_reads::reviews::HERE,
                &package.name,
            ))?;
    if attempt.tuple.operation == Operation::Add
        && attempt.state == rules_review::AttemptState::Sent
    {
        return draw_action(s, pane, package, true);
    }
    let words = rules_review::Act::CheckStatus.words();
    let name = package.name.clone();
    let button = super::command(&s.palette, words, Weight::Primary, Size::Form, true)
        .on_press(move |s: &mut App, tx: &mut Tx| check_status(s, pane, &name, tx))
        .press_on_return()
        .key(status_key(pane))
        .min_w(0.)
        .shrink();
    Some(row().w_full().min_w(0.).child(button))
}

/// Check status on the side of pane `pane`: opens the status view of the
/// approval of the package named `name` that hasn't ended, while there
/// still is one. Nothing is sent until the view's own Check status.
fn check_status(s: &mut App, pane: u64, name: &str, tx: &mut Tx) {
    let Some(operation) = unresolved(s, name) else {
        return;
    };
    let Some(package) = package(s, name) else {
        return;
    };
    super::review::open(s, pane, status_key(pane), &package, operation, tx);
}

/// The button and the line under it.
pub(super) fn draw(s: &InWindow, pane: u64, package: &Package) -> Option<El> {
    draw_action(s, pane, package, false)
}

fn draw_action(s: &InWindow, pane: u64, package: &Package, waiting: bool) -> Option<El> {
    let p = &s.palette;
    let action = action(s, package)?;
    let key = button_key(pane);
    let picks = action.press == Press::PickProject;
    let open = picks && picker::open_from(s, s.id(), &key);
    let name = package.name.clone();
    let press = action.press;
    let button = {
        // In a narrow side the button stops at the side's width and its
        // words give way, while its spoken label keeps them whole.
        let mut button = super::command(
            p,
            &action.button,
            Weight::Primary,
            Size::Form,
            action.enabled,
        )
        // Return presses it as Space does, as it opens the project picker.
        .press_on_return()
        .key(key)
        .min_w(0.)
        .shrink();
        // While it can't be pressed it has no press at all.
        if waiting {
            button = crate::ui::action::dim_waiting(button);
        } else if action.enabled {
            button =
                button.on_press(move |s: &mut App, tx: &mut Tx| pressed(s, pane, &name, press, tx));
        }
        if picks {
            button = button
                .has_popup(HasPopup::Listbox)
                .expanded(open)
                .controls(picker::PANEL);
        }
        row().w_full().min_w(0.).child(button)
    };
    Some(
        col().w_full().min_w(0.).gap(S8).child(button).child(
            line(action.line, 11.5, REGULAR, p.ink_3)
                .key(format!("catalog-{pane}-action-line"))
                .role("status")
                .min_w(0.)
                .wrap(),
        ),
    )
}

/// The package named `name` as the list last gave it.
fn package(s: &App, name: &str) -> Option<Package> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .cloned()
}

/// A press on the button of the package named `name`, which shows
/// `press`. The state is read again here: a press only does what the
/// button showed when it still shows it.
fn pressed(s: &mut App, pane: u64, name: &str, press: Press, tx: &mut Tx) {
    let Some(package) = package(s, name) else {
        return;
    };
    let Some(action) = action(s, &package).filter(|action| action.enabled && action.press == press)
    else {
        return;
    };
    match action.press {
        Press::Review => {
            super::review::open(s, pane, button_key(pane), &package, Operation::Add, tx)
        }
        Press::PickProject => open_projects(s, pane, &package, tx),
    }
}

/// Opens the project picker under the button: the projects by name, each
/// that already uses the pack marked and left unpicked. Picking one hands
/// the pack over to the Projects place, which sends nothing until the
/// person answers its question.
fn open_projects(s: &mut App, pane: u64, package: &Package, tx: &mut Tx) {
    if let Some(opened) = project_picker(s, pane, package) {
        picker::open(s, opened, tx);
    }
}

/// The project picker of pane `pane` for `package`, as it opens; none
/// before the list of projects has been read. A project whose memory pack
/// is already `package`, set or by its kind's default, is marked with how,
/// and can't be picked.
pub(super) fn project_picker(s: &App, pane: u64, package: &Package) -> Option<picker::Opened> {
    let projects = crate::panes::projects::projects(s)?;
    let kinds = crate::panes::projects::kinds(s);
    let contexts = &s.data.cloud_catalog.contexts;
    let rows = projects
        .iter()
        .map(|(id, name)| picker::Row {
            line: None,
            label: name.clone(),
            lead: Lead::Mark(&icons::FOLDER),
            mark: contexts
                .of(id)
                .and_then(|read| in_use::project_use(&package.name, read, kinds))
                .map(|using| using.mark()),
        })
        .collect();
    let ids: Vec<String> = projects.into_iter().map(|(id, _)| id).collect();
    let name = package.name.clone();
    Some(picker::Opened::new(
        button_key(pane),
        PROJECTS,
        rows,
        None,
        move |s, at, tx| {
            if let Some(project) = ids.get(at) {
                crate::panes::projects::hand_over(s, project.clone(), name.clone(), tx);
            }
        },
    ))
}
