//! The ways in to the form that adds a project or a workspace. The Add
//! buttons on the Projects place's own pages open it where they stand.
//! The rail's New menu comes from outside the place: it shows the place
//! first and, for a project, has to find the workspace the project goes
//! into, from the window's rail list and the registry as last read. When
//! those don't settle it, the person picks the workspace in New Alfonso's
//! workspace step (`crate::panes::commands::new_project`).
//!
//! Opening a form, or picking where it goes, sends nothing: only the
//! form's own Add press does.

use alfonso_core::panes::new_alfonso::{Space, Step};
use alfonso_core::panes::rail::{Choice, RailList};
use alfonso_core::wire::projects::Listing;

use super::*;

/// What the window says when no form can open because one is open already,
/// in this window or another. One form is open at a time, and opening another
/// would throw away what was typed in it.
pub(crate) const FORM_OPEN: &str = "Finish the open project or workspace form first.";

/// The workspace page whose Add project button was pressed: the pane of
/// the Projects place it stands in, and the workspace's id and name.
pub(crate) struct Destination {
    pub(crate) pane: u64,
    pub(crate) workspace: String,
    pub(crate) name: String,
}

/// Where the New menu's Project… adds a project.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ProjectTarget {
    /// The one workspace there is to add to, by its id and the name the
    /// registry gives it.
    Workspace { id: String, name: String },
    /// The registry lists no workspace at all. Entorhinal makes a workspace
    /// only together with its first project, so this is the form that
    /// makes both.
    NewWorkspace,
    /// Anything else: the person picks the workspace first.
    Ask,
}

/// Where Project… adds a project, for a window whose rail lists `list`,
/// with `registry` as last read and `failed` saying whether the latest read
/// of it failed. It goes straight to a workspace only when the rail shows
/// exactly one whole workspace the registry lists, or shows every workspace
/// while the registry lists exactly one. A project or a No project bucket
/// chosen alone doesn't pick its workspace, nor does an id the registry
/// doesn't list, so nothing is picked by accident. A registry still being
/// read, or one that answered without its workspaces, never counts as
/// having none; nor does an older list held after a read failed, which is
/// never taken as a target, even one with no workspaces.
pub(crate) fn project_target(
    list: &RailList,
    registry: Option<&Listing>,
    failed: bool,
) -> ProjectTarget {
    let Some(workspaces) = registry
        .filter(|_| !failed)
        .and_then(|registry| registry.workspaces.as_ref())
    else {
        return ProjectTarget::Ask;
    };
    if workspaces.is_empty() {
        return ProjectTarget::NewWorkspace;
    }
    let id = match list.choices.as_slice() {
        [] => match workspaces.as_slice() {
            [only] => only.workspace_id.as_deref(),
            _ => None,
        },
        [Choice::Workspace(id)] => Some(id.as_str()),
        _ => None,
    };
    id.filter(|id| !id.is_empty())
        .and_then(|id| {
            let name = workspaces
                .iter()
                .find(|workspace| workspace.workspace_id.as_deref() == Some(id))?
                .name
                .clone();
            Some(ProjectTarget::Workspace {
                id: id.to_owned(),
                name,
            })
        })
        .unwrap_or(ProjectTarget::Ask)
}

/// The name the registry as last read gives the workspace `id`; none when
/// it doesn't list a workspace by that id, or hasn't been read.
pub(crate) fn workspace_name(s: &App, id: &str) -> Option<String> {
    s.data
        .projects
        .registry
        .as_ref()?
        .workspaces
        .iter()
        .flatten()
        .find(|workspace| !id.is_empty() && workspace.workspace_id.as_deref() == Some(id))
        .map(|workspace| workspace.name.clone())
}

/// Opens the form that adds a workspace with its first project. From the
/// Add workspace button in pane `pane` it opens there, as it always has.
/// From outside the place (`None`) the window `tx` runs in shows the place
/// first.
pub(crate) fn add_workspace(s: &mut App, pane: Option<u64>, tx: &mut Tx) {
    match pane {
        Some(pane) => actions::form(s, FormKind::Workspace, pane, tx),
        None => from_outside(s, FormKind::Workspace, tx),
    }
}

/// Opens the form that adds a project. From a workspace page's Add project
/// button (`Some`) it opens there for that workspace, as it always has.
/// From outside the place (`None`) the workspace comes from
/// [`project_target`] for the window `tx` runs in, and when that doesn't
/// settle it the person is asked to pick one.
pub(crate) fn add_project(s: &mut App, to: Option<Destination>, tx: &mut Tx) {
    if let Some(Destination {
        pane,
        workspace,
        name,
    }) = to
    {
        actions::form(s, FormKind::Project { workspace, name }, pane, tx);
        return;
    }
    if form_open(s, tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let rail = &*s.windows.get(window).rail_list;
    match project_target(
        rail,
        s.data.projects.registry.as_ref(),
        s.data.projects.failed,
    ) {
        ProjectTarget::Workspace { id, name } => from_outside(
            s,
            FormKind::Project {
                workspace: id,
                name,
            },
            tx,
        ),
        ProjectTarget::NewWorkspace => from_outside(s, FormKind::Workspace, tx),
        ProjectTarget::Ask => crate::panes::commands::new_project::open(s, window),
    }
}

/// Opens the form that adds a project to the workspace `id`, picked from
/// outside the place, when the registry as last read still lists that id.
/// The name shown is the one it lists now: a workspace renamed since it was
/// picked keeps its id, and the project goes there.
pub(crate) fn add_project_to(s: &mut App, id: &str, tx: &mut Tx) {
    if let Some(name) = workspace_name(s, id) {
        let workspace = id.to_owned();
        from_outside(s, FormKind::Project { workspace, name }, tx);
    }
}

/// Shows the place in the window `tx` runs in and opens the form `kind`
/// there, unless a form is open already. A write under way holds the form
/// back as the place's own buttons are held back.
fn from_outside(s: &mut App, kind: FormKind, tx: &mut Tx) {
    show_form(s, kind, None, tx);
}

fn show_form(s: &mut App, kind: FormKind, draft: Option<PairedDraft>, tx: &mut Tx) {
    if form_open(s, tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    s.press_leaving_view(rules::TITLE, tx);
    s.open_view_keyed(rules::TITLE, tx);
    if let Some(pane) = visible(s, window) {
        actions::form_with_draft(s, kind, pane, draft, tx);
    }
}

pub(super) struct PairedDraft {
    pub(super) picked: Option<paired::Picked>,
    pub(super) workspace_name: String,
    pub(super) project_name: String,
}

/// Whether leaving this New Fonso step would need to make the workspace too.
fn makes_workspace(step: &Step) -> Option<bool> {
    match step {
        Step::Workspace => Some(true),
        Step::Project(space) => Some(!matches!(space, Space::Listed { .. })),
        Step::WorkspaceFor { .. } | Step::Hire(..) => None,
    }
}

pub(crate) fn other_computers(s: &App, step: &Step) -> Vec<String> {
    makes_workspace(step)
        .into_iter()
        .flat_map(|workspace| paired::available(s, workspace))
        .map(|computer| computer.label)
        .collect()
}

/// Leaves the command list for the form it described, using the Computer
/// choice as it stands at the press rather than a computer from an old row.
pub(crate) fn add_on_another_computer(s: &mut App, step: Step, typed: String, tx: &mut Tx) {
    let Some(workspace) = makes_workspace(&step) else {
        return;
    };
    let mut computers = paired::available(s, workspace);
    if computers.is_empty() {
        return;
    }
    let mut draft = PairedDraft {
        picked: if computers.len() == 1 {
            computers.pop()
        } else {
            None
        },
        workspace_name: String::new(),
        project_name: String::new(),
    };
    let kind = match step {
        Step::Project(Space::Listed { id, name }) => {
            draft.project_name = typed;
            FormKind::Project {
                workspace: id,
                name,
            }
        }
        Step::Project(space) => {
            if let Space::New { name } = space {
                draft.workspace_name = name;
            }
            draft.project_name = typed;
            FormKind::Workspace
        }
        _ => {
            draft.workspace_name = typed;
            FormKind::Workspace
        }
    };
    s.close_dialog(tx.window_key());
    show_form(s, kind, Some(draft), tx);
}

/// Whether a form is open already, anywhere; the window `tx` runs in then
/// says why no other opens, and the open one keeps what was typed in it.
pub(super) fn form_open(s: &mut App, tx: &mut Tx) -> bool {
    if s.panes.projects.form.is_none() {
        return false;
    }
    crate::pages::notify(s, FORM_OPEN.into(), tx);
    true
}
