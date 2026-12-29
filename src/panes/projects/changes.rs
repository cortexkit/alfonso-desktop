//! Renaming a project and moving it to another workspace from its More
//! menu, a workspace's folder from its folder menu, and the page of the
//! projects in no workspace.

use alfonso_core::wire::{
    Op, outbox,
    projects::{Pending, Write},
};
use rune::{El, FileDialogOptions, TextStyle, col, row, text_input};

use super::{
    actions::{self, picked_path, send, send_picked},
    draw::{Tone, button, feedback, heading, line, list_caption, number, project_list},
    *,
};
use crate::ui::scale::{RADIUS_CONTROL, S8, S10, S16};
use crate::{
    icons, menu,
    source::projects as source,
    ui::{MEDIUM, REGULAR},
};

pub(super) const RENAME_FIELD: &str = "projects-rename-field";
/// The control a folder picker's press is counted on, for the gate.
const CHOOSE_FOLDER: &str = "projects-menu-choose-folder";

/// Whether the window `window` shows project `id` picked.
fn shows_project(s: &App, window: WindowId, id: &str) -> bool {
    s.windows.get(window).panes.projects.cursor.as_ref() == Some(&Pick::Project(id.into()))
        && visible(s, window).is_some()
}

/// Whether the window `window` shows workspace `id` picked.
fn shows_workspace(s: &App, window: WindowId, id: &str) -> bool {
    s.windows.get(window).panes.projects.cursor.as_ref() == Some(&Pick::Workspace(id.into()))
        && visible(s, window).is_some()
}

/// The foldable list and the detail card share space. Keep the menu
/// anchored to the detail card even when its name has to give way.
pub(super) fn more_button(s: &InWindow, pane: u64, action: Action) -> El {
    let key = action.id();
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let enabled = !s.panes.projects.prompted_write_pending();
    let button =
        crate::ui::action::compact_icon(&s.palette, "More", &icons::ELLIPSIS, enabled).key(key);
    let button = if enabled {
        crate::ui::pressable(button, move |s, tx| {
            actions::activate(s, action.clone(), pane, tx)
        })
    } else {
        button
    };
    menu::trigger(button, open)
}

/// The project menu ends with removal, separate from renaming or moving it.
pub(super) fn more_menu(s: &App, pane: u64, project: &str) -> Option<menu::Opened> {
    let list = s.data.projects.registry.as_ref()?;
    let row = list.project(project)?;
    let renamed = project.to_owned();
    let mut items = vec![menu::Item::action(rules::RENAME, move |s, tx| {
        start_rename(s, pane, &renamed, tx)
    })];
    let choices = rules::move_choices(list, row);
    // A line between renaming and the moves in the menu, when there are any.
    let mut separators = if choices.is_empty() {
        Vec::new()
    } else {
        vec![1]
    };
    for choice in choices {
        let project = project.to_owned();
        items.push(menu::Item::action(choice.words, move |s, tx| {
            move_to(s, &project, &choice.workspace, tx)
        }));
    }
    separators.push(items.len());
    items.push(removal::item(
        pane,
        Pick::Project(project.into()),
        &row.name,
    ));
    Some(
        menu::Opened::new(Action::More(project.into()).id(), "Project", items)
            .separators(separators),
    )
}

pub(super) fn workspace_menu(s: &App, pane: u64, id: &str) -> Option<menu::Opened> {
    let workspace = s
        .data
        .projects
        .registry
        .as_ref()?
        .workspaces
        .as_ref()?
        .iter()
        .find(|row| row.workspace_id.as_deref() == Some(id))?;
    Some(menu::Opened::new(
        Action::WorkspaceMore(id.into()).id(),
        "Workspace",
        vec![removal::item(
            pane,
            Pick::Workspace(id.into()),
            &workspace.name,
        )],
    ))
}

fn start_rename(s: &mut App, pane: u64, project: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let name = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|list| list.project(project))
        .map(|row| row.name.clone());
    let Some(name) = name else { return };
    if s.panes.projects.prompted_write_pending() || !shows_project(s, window, project) {
        return;
    }
    let state = &mut *s.panes.projects;
    state.feedback.remove(&Target::Name(project.into()));
    state.renaming = Some(Renaming {
        window,
        pane,
        project: project.into(),
        name: TextEdit::new(name),
    });
    crate::ui::focus_when_shown(tx, RENAME_FIELD);
}

/// Closes the rename field open in `pane` of the window `tx` runs in,
/// unless its name is on its way, and gives the keyboard back to the More
/// button.
pub(super) fn cancel_rename(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(renaming) = s.panes.projects.renaming_in(window, pane) else {
        return false;
    };
    let target = Target::Name(renaming.project.clone());
    if s.panes.projects.sending.as_ref() == Some(&target) {
        return false;
    }
    let more = Action::More(renaming.project.clone()).id();
    let state = &mut *s.panes.projects;
    state.renaming = None;
    state.feedback.remove(&target);
    crate::ui::focus_when_shown(tx, more);
    true
}

/// The name the rename field open in `pane` of the window `window` would
/// send, with the project it renames; none while there's nothing to send.
fn rename_ready(s: &App, window: WindowId, pane: u64) -> Option<(&str, &str)> {
    let renaming = s.panes.projects.renaming_in(window, pane)?;
    let project = s
        .data
        .projects
        .registry
        .as_ref()?
        .project(&renaming.project)?;
    let name = rules::new_name(&project.name, &renaming.name.text)?;
    let target = Target::Name(renaming.project.clone());
    // A change that may have been made is tried again from its own button,
    // with the same name and the same request key.
    let waiting = s
        .panes
        .projects
        .feedback
        .get(&target)
        .is_some_and(|feedback| feedback.retry.is_some());
    (!waiting && s.panes.projects.sending.is_none()).then_some((renaming.project.as_str(), name))
}

pub(super) fn submit_rename(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((project, name)) = rename_ready(s, window, pane) else {
        return;
    };
    let Some(write) = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|list| list.project(project))
        .and_then(|row| row.rename(name, &outbox::new_id()))
    else {
        return;
    };
    let target = Target::Name(project.to_owned());
    send(s, target, Pending::one(write), tx);
}

/// What was typed changed, so "Try again" no longer sends the name shown.
fn renamed(s: &mut App) {
    let Some(renaming) = s.panes.projects.renaming.as_ref() else {
        return;
    };
    let target = Target::Name(renaming.project.clone());
    if s.panes
        .projects
        .feedback
        .get(&target)
        .is_some_and(|feedback| feedback.retry.is_some())
    {
        s.panes
            .projects
            .feedback
            .get_mut(&target)
            .expect("found the feedback")
            .retry = None;
    }
}

/// The rename field in place of a project's name, with the line under the
/// name, Cancel and Rename beside it, and what a rename keeps under them.
pub(super) fn rename_field(s: &InWindow, pane: u64, renaming: &Renaming, sub: Option<&str>) -> El {
    let p = &s.palette;
    let frozen = s.panes.projects.sending.is_some();
    let focused = s.panes.projects.scene_focus == Some(RENAME_FIELD);
    let field = text_input(
        &renaming.name,
        TextStyle::new(15., MEDIUM).lh(15. * super::super::LINE_HEIGHT),
    )
    .key(RENAME_FIELD)
    .label("Project name")
    .single_line()
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .h(36.)
    .align_y(rune::Align::Center)
    .w_full()
    .min_w(0.)
    .px(S10)
    .fill(p.sheet)
    .radius(RADIUS_CONTROL)
    .border(
        1.,
        if focused {
            p.control_ring
        } else {
            p.control_rule
        },
    )
    .border_layout()
    .focus_visible_within_ring(2., 0., p.control_ring)
    .on_edit(|s: &mut App| {
        s.editor_or_spare(|s| {
            let renaming = s.panes.projects.renaming.as_mut()?;
            Some(&mut renaming.name)
        })
    })
    .on_input_change(|s: &mut App, _| renamed(s))
    .on_input_key(move |s: &mut App, ev, tx| match ev.key {
        Key::Escape if ev.mods == Mods::default() => cancel_rename(s, pane, tx),
        Key::Tab if !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo => {
            draw::focus_next(s, pane, ev.mods.shift, tx)
        }
        Key::Enter if ev.mods == Mods::default() => {
            if !tx.key_repeat() {
                submit_rename(s, pane, tx);
            }
            true
        }
        _ => false,
    });
    let field = if focused { field.autofocus() } else { field };
    let ready = rename_ready(s, s.id(), pane).is_some();
    col()
        .key("projects-rename")
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(field)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(
                    line(sub.unwrap_or_default(), 12., REGULAR, p.ink_3)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(button(
                    s,
                    pane,
                    "Cancel",
                    Action::CancelRename,
                    Tone::Quiet,
                    !frozen,
                ))
                .child(button(
                    s,
                    pane,
                    "Rename",
                    Action::SubmitRename,
                    Tone::Strong,
                    ready,
                )),
        )
        .child(
            line(rules::RENAME_NOTE, 11.5, REGULAR, p.ink_3)
                .min_w(0.)
                .wrap(),
        )
        .children(feedback(s, pane, &Target::Name(renaming.project.clone())))
}

/// The rename field's controls in the order Tab reaches them.
pub(super) fn rename_controls(
    s: &App,
    window: WindowId,
    pane: u64,
) -> Vec<(String, Option<Action>)> {
    let Some(renaming) = s.panes.projects.renaming_in(window, pane) else {
        return Vec::new();
    };
    let mut keys = vec![(RENAME_FIELD.to_owned(), None)];
    if s.panes.projects.sending.is_none() {
        keys.push((Action::CancelRename.id(), Some(Action::CancelRename)));
    }
    if rename_ready(s, window, pane).is_some() {
        keys.push((Action::SubmitRename.id(), Some(Action::SubmitRename)));
    }
    let target = Target::Name(renaming.project.clone());
    if draw::has_retry(s, &target) {
        keys.push((
            Action::Retry(target.clone()).id(),
            Some(Action::Retry(target)),
        ));
    }
    keys
}

fn move_to(s: &mut App, project: &str, workspace: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    // The list may have changed since the menu opened.
    let offered = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|list| Some(rules::move_choices(list, list.project(project)?)))
        .is_some_and(|choices| choices.iter().any(|choice| choice.workspace == workspace));
    if !offered || !shows_project(s, window, project) {
        return;
    }
    let Some(write) = Write::assign(project, workspace, Some(&outbox::new_id())) else {
        return;
    };
    send(s, Target::Move(project.into()), Pending::one(write), tx);
}

/// The words for a move that didn't happen, with the names of the
/// Alfonso and the workspace a name clash is about, as the place holds them.
pub(crate) fn move_refused(s: &App, failure: &alfonso_core::wire::projects::Failure) -> String {
    use alfonso_core::wire::projects::Failure;
    if let Failure::SupervisorLinks(heads) = failure {
        return rules::supervisor_move_refused(heads, |id| {
            let head = s.data.fleet.agents.get(id)?.display_name.as_str();
            let lead = (|| {
                let link = s
                    .data
                    .residences
                    .rows
                    .get(id)
                    .and_then(|row| row.reporting.reports_to.as_ref());
                let id = link
                    .map(|link| link.agent_id.as_str())
                    .or_else(|| s.agent(id)?.supervisor())?;
                let lead = s.data.fleet.agents.get(id);
                let name = lead
                    .map(|lead| lead.display_name.as_str())
                    .or_else(|| link.map(|link| link.name.as_str()))?;
                let workspace = match lead.map(|lead| &lead.workspace) {
                    Some(cortexkit_agent_identity::Presence::Present(workspace)) => {
                        Some(workspace.name.as_str())
                    }
                    _ => None,
                };
                Some((name, workspace))
            })();
            let (lead, workspace) =
                lead.map_or((None, None), |(name, workspace)| (Some(name), workspace));
            Some(rules::ReportingNames {
                head,
                lead,
                workspace,
            })
        });
    }
    let (alfonso, workspace) = match failure {
        Failure::NameConflict(clash) => (
            clash
                .agent_id
                .as_ref()
                .and_then(|id| s.data.fleet.agents.get(id.as_str()))
                .map(|agent| agent.display_name.as_str()),
            clash.workspace_id.as_deref().and_then(|id| {
                s.data
                    .projects
                    .registry
                    .as_ref()?
                    .workspaces
                    .iter()
                    .flatten()
                    .find(|workspace| workspace.workspace_id.as_deref() == Some(id))
                    .map(|workspace| workspace.name.as_str())
            }),
        ),
        _ => (None, None),
    };
    rules::move_refused(failure, alfonso, workspace).into_owned()
}

pub(super) fn first_move_head(
    s: &App,
    failure: &alfonso_core::wire::projects::Failure,
) -> Option<String> {
    let alfonso_core::wire::projects::Failure::SupervisorLinks(heads) = failure else {
        return None;
    };
    let head = heads
        .iter()
        .take(2)
        .find(|id| s.data.fleet.agents.contains_key(id.as_str()))?;
    crate::dialog::details::can_open(s, head).then(|| head.clone())
}

pub(super) fn move_details<'a>(s: &'a App, project: &str) -> Option<(&'a str, Action)> {
    let id = s
        .panes
        .projects
        .feedback
        .get(&Target::Move(project.into()))?
        .detail_agent
        .as_ref()?;
    let name = s.data.fleet.agents.get(id)?.display_name.as_str();
    crate::dialog::details::can_open(s, id).then(|| (name, Action::MoveHeadDetails(id.clone())))
}

/// The menu of a workspace's folder: the system's folder picker, and no
/// folder for a workspace that may have one.
pub(super) fn folder_menu(s: &App, pane: u64, workspace: &str) -> menu::Opened {
    let picked = workspace.to_owned();
    let mut items = vec![menu::Item::action(rules::CHOOSE_FOLDER, move |s, tx| {
        choose_folder(s, pane, &picked, tx)
    })];
    let none = s
        .data
        .projects
        .registry
        .as_ref()
        .and_then(|list| {
            list.workspaces
                .iter()
                .flatten()
                .find(|row| row.workspace_id.as_deref() == Some(workspace))
        })
        .is_some_and(|row| row.root == Some(None));
    let mut descriptions = Vec::new();
    if !none {
        let cleared = workspace.to_owned();
        descriptions.push((items.len(), rules::NO_FOLDER_NOTE.to_owned()));
        items.push(menu::Item::action(rules::NO_FOLDER, move |s, tx| {
            no_folder(s, &cleared, tx)
        }));
    }
    menu::Opened::new(Action::FolderMenu(workspace.into()).id(), "Folder", items)
        .descriptions(descriptions)
}

/// "Choose a folder…": the system's folder picker, whose answer, a frame or
/// more later, is sent at once as the workspace's folder. The press that
/// opens the picker authorizes that one change, which only this picker's
/// answer can make; a window a script drives opens no picker.
fn choose_folder(s: &mut App, pane: u64, workspace: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.panes.projects.prompted_write_pending()
        || s.windows.get(window).gate.looks_only()
        || !source::connected(s)
        || !shows_workspace(s, window, workspace)
    {
        return;
    }
    let Some(token) = s.allows_pick(
        CHOOSE_FOLDER,
        Op::ProjectSetWorkspaceRoot.name(),
        workspace,
        tx,
    ) else {
        return;
    };
    let visit = s.panes.projects.visit;
    let workspace = workspace.to_owned();
    let target = Target::WorkspaceFolder(workspace.clone());
    super::actions::clear_folder_picker_problem(s, &target);
    tx.open_folder(
        FileDialogOptions {
            title: "Choose a workspace folder".into(),
            ..Default::default()
        },
        move |s: &mut App, result, _| {
            let result = picked_path(result);
            // The window's gate held what the press authorized; a window
            // that has closed took it along, and sends nothing.
            if !s.windows.has(window) {
                return;
            }
            let path = if s.panes.projects.visit == visit
                && shows_workspace(s, window, &workspace)
                && visible(s, window) == Some(pane)
            {
                match result {
                    Ok(path) => path,
                    Err(words) => {
                        super::actions::folder_picker_problem(s, target.clone(), words);
                        None
                    }
                }
            } else {
                None
            };
            let Some(path) = path else {
                s.windows.get_mut(window).gate.cancel_pick(token);
                return;
            };
            let write = Write::workspace_root(&workspace, Some(&path), Some(&outbox::new_id()));
            if send_picked(s, window, token, target, Pending::one(write)) {
                s.panes.projects.folder_sent = Some((workspace, Some(path)));
            }
        },
    );
}

/// "Use no folder": the workspace keeps its projects and nothing on disk
/// changes, so it asks nothing more.
fn no_folder(s: &mut App, workspace: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !shows_workspace(s, window, workspace) {
        return;
    }
    let write = Write::workspace_root(workspace, None, None);
    let target = Target::WorkspaceFolder(workspace.into());
    if send(s, target, Pending::one(write), tx) {
        s.panes.projects.folder_sent = Some((workspace.into(), None));
    }
}

/// The page of the projects in no workspace: how to put one in a
/// workspace, then the projects.
pub(super) fn unplaced(s: &InWindow, pane: u64, group: &GroupRows<'_>) -> El {
    let p = &s.palette;
    let sub = group.count.map(|n| number(n, "project", "projects"));
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .child(heading(s, group.group.name(), sub.as_deref(), None))
        .child(
            line(rules::UNPLACED_NOTE, 12., REGULAR, p.ink_2)
                .min_w(0.)
                .wrap(),
        )
        .children(group.count.map(|_| {
            col()
                .key("projects-projects")
                .w_full()
                .min_w(0.)
                .child(list_caption(s, "Projects", group.count))
                .child(project_list(s, pane, group))
        }))
}
