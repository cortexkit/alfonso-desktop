//! A project made with no folder in the Projects place: the form's tick
//! that makes one, what its page shows where folders are listed, and the
//! names its refusals are worded with. The rules and words are core's
//! (`alfonso_core::panes::projects::no_folder`).

use alfonso_core::panes::projects::no_folder as words;
use alfonso_core::wire::projects::Failure;
use rune::{Cursor, El, Tx, col, row};

use super::{
    Action, Form, actions,
    draw::{line, list_caption},
    forms::{FIELD_SIZE, VALUE_INDENT},
};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::REGULAR;
use crate::ui::scale::S8;

const CHECK_RADIUS: f32 = 5.;

/// Choosing a folder clears the check. Checking it clears the folder.
pub(super) fn check(s: &InWindow, pane: u64, form: &Form, enabled: bool) -> El {
    let p = &s.palette;
    let square = row()
        .size(16., 16.)
        .center()
        .radius(CHECK_RADIUS)
        .a11y_hidden();
    let square = if form.no_folder {
        square
            .fill(p.picked_mark)
            .child(crate::ui::icon(&icons::CHECK, 12., p.sheet))
    } else {
        square
            .fill(p.sheet)
            .border(1.5, p.control_rule)
            .border_layout()
    };
    let control = row()
        .key(Action::FormNoFolder.id())
        .role("checkbox")
        .label(words::CHECK)
        .checked(form.no_folder)
        .focusable(enabled)
        .disabled(!enabled)
        .keyboard_focus_only()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(square)
        .child(
            line(words::CHECK, FIELD_SIZE, REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        );
    let control = if enabled {
        crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
            actions::activate(s, Action::FormNoFolder, pane, tx)
        })
    } else {
        control
    };
    // In line with the fields' values, past the labels' column.
    row()
        .key("projects-form-no-folder")
        .w_full()
        .min_w(0.)
        .pl(VALUE_INDENT)
        .child(control)
}

/// Flips the tick of the form open in `pane` of the window `tx` runs in.
/// Ticked, the form drops the folder it held and the kind that folder
/// gave; a kind the person picked stays.
pub(super) fn toggle(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if form.partly_added || form.plan.is_some() || s.panes.projects.sending.is_some() {
        return;
    }
    let form = s.panes.projects.form.as_mut().expect("checked the form");
    form.no_folder = !form.no_folder;
    if form.no_folder {
        form.project_folder = None;
        form.git = None;
    }
    super::forms::changed(s);
}

/// Where a project made with no folder lists its folders: that it has
/// none, and can't get one.
pub(super) fn page(s: &App) -> El {
    col()
        .key("projects-no-folder")
        .w_full()
        .min_w(0.)
        .child(list_caption(s, "Folder", None))
        .child(line(words::PAGE_NOTE, FIELD_SIZE, REGULAR, s.palette.ink_3).wrap_anywhere())
}

/// What a refusal of adding a project with no folder is worded with, by
/// names the app holds: the workspace the project of `id` is already in,
/// and the names of the computers a `peer_build_too_old` refusal lists.
/// Those computers are named only when every one of them is known here;
/// otherwise the words say "one of your computers".
fn refusal_names(s: &App, failure: &Failure, id: Option<&str>) -> (Option<String>, Vec<String>) {
    let workspace = id
        .and_then(|id| {
            let list = s.data.projects.registry.as_ref()?;
            let workspace = list.project(id)?.workspace_id.as_deref()?;
            list.workspaces
                .iter()
                .flatten()
                .find(|row| row.workspace_id.as_deref() == Some(workspace))
        })
        .map(|row| row.name.clone());
    let computers = match failure {
        Failure::PeerTooOld(ids) => ids
            .iter()
            .map(|id| computer_name(s, id))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    (workspace, computers)
}

/// A computer's name by the id Entorhinal gives it, which is its device
/// fingerprint as the Computers place lists it.
fn computer_name(s: &App, id: &str) -> Option<String> {
    let computers = &s.data.computers;
    if let Some(name) = computers.inventory.as_ref().and_then(|inventory| {
        inventory
            .devices
            .iter()
            .find(|device| device.fingerprint == id && device.class == "computer")?
            .name
            .clone()
    }) {
        return Some(name);
    }
    computers
        .read
        .as_ref()?
        .as_ref()
        .ok()?
        .devices
        .iter()
        .find(|device| device.fingerprint == id && device.state == "paired")
        .map(|device| device.name.clone())
}

/// The words for the refusal of the press that would add the project with
/// no folder named `name` under the id `id`, for New Alfonso's hire form;
/// `None` for a refusal worded as any other.
pub(crate) fn place_refusal(
    s: &App,
    failure: &Failure,
    name: &str,
    id: Option<&str>,
) -> Option<String> {
    let (workspace, computers) = refusal_names(s, failure, id);
    words::refusal(failure, name, workspace.as_deref(), &computers)
}

/// The same refusal as the Projects place's form words it.
pub(super) fn form_refusal(
    s: &App,
    failure: &Failure,
    name: &str,
    id: Option<&str>,
) -> Option<String> {
    let (workspace, computers) = refusal_names(s, failure, id);
    words::form_refusal(failure, name, workspace.as_deref(), &computers)
}
