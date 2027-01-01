//! New Alfonso in the command list's box. The workspace and project steps
//! are the list's own rows, which core gives for what is typed
//! (`alfonso_core::panes::new_alfonso`); the last step is the hire form
//! (`crate::dialog::hire`), drawn in the list's frame. This file moves the
//! box from step to step, keeps what was typed at each one for coming
//! back, and opens the folder picker for a new project.
//!
//! Each step slides in from the side it comes from while it fades in, and
//! the box's height eases to the new step, on one short curve. The rest of
//! the app's changes land at once; Rune lands these at once too when the
//! system asks for less motion.

use alfonso_core::commands::Lead;
use alfonso_core::panes::hire::{Folders, Place};
use alfonso_core::panes::new_alfonso::{
    self as rules, Back, Keys, NewIds, Space, Spot, Step,
    picker::{self, Abilities, Lists, Pick},
};
use alfonso_core::wire::agent_details::{Failure, PersonaChoices};
use alfonso_core::wire::{outbox, projects::Pending};
use rune::{
    Beat, Curve, Easing, El, FileDialogOptions, Sequence, TextEdit, Transition, Tx, col, row, text,
};
use sentences::{Language, text as sentence};

use super::{Choice, FIELD, Opened, Pending as Picking, opened, opened_mut};
use crate::dialog::{Dialog, hire};
use crate::icons;
use crate::source::agent_dialogs::hire::{self as source, Call};
use crate::state::{App, WindowId};
use crate::ui::icon;
use crate::ui::scale::{self, CONTROL_SMALL, RADIUS_CONTROL, S6, S8, S10};

pub(crate) mod scenes;
#[cfg(test)]
pub(crate) mod tests;

/// How long a step takes to come in, and the box to reach its new height.
const STEP_SECONDS: f32 = 0.14;
/// How far a step slides in from, in points.
const STEP_SLIDE: f32 = 16.;
/// The widest a crumb grows before its name gives way, so the search or
/// the form's title beside the crumbs keeps room.
const CRUMB_WIDTH: f32 = 150.;

/// A step going on comes in from the right, fading in.
static FORWARD: [Beat; 2] = [
    Beat::new(0.).translate(STEP_SLIDE, 0.).opacity(0.),
    Beat::new(STEP_SECONDS as f64).easing(Easing::EASE_OUT),
];
/// A step gone back to comes in from the left.
static BACKWARD: [Beat; 2] = [
    Beat::new(0.).translate(-STEP_SLIDE, 0.).opacity(0.),
    Beat::new(STEP_SECONDS as f64).easing(Easing::EASE_OUT),
];

/// What a row picked in the box does: the command list's row that starts
/// the steps, or a step's own row.
#[derive(Clone)]
pub(crate) enum Picked {
    Start,
    Row(Pick),
}

/// The steps of one New Alfonso, as they pass between the command list,
/// which shows the workspace and project steps, and the hire form, which
/// is the last step.
pub(crate) struct Flow {
    pub(crate) rules: rules::Flow,
    pub(crate) opening: String,
    pub(crate) personas: rules::Personas,
    /// What the list step offers, as the registry and the fleet said when
    /// the window last looked.
    places: Lists,
    workspace_head: bool,
    /// The hire form the person left with Esc, with the step it was for,
    /// kept for coming back to that same place. A form for another place
    /// takes the words typed in it.
    kept: Option<(Step, Box<hire::Opened>)>,
    /// The private persona chosen before opening the place steps.
    saved_persona: Option<alfonso_core::wire::persona_authoring::SlotReference>,
    /// Whether the step showing came in by the person's move, which plays
    /// its entrance; a picture's steps are set up already standing.
    moved: bool,
    /// Whether the start page opened these steps: the hire then ends in Focus
    /// with the keyboard in the new Fonso's message box.
    pub(crate) from_start: bool,
}

impl Flow {
    pub(super) fn keeps_changes(&self) -> bool {
        (self.kept.as_ref()).is_some_and(|(_, form)| form.holds_changes())
    }
}

/// What the press on Hire does before the hire, a workspace or project it
/// makes or a project it moves into a workspace, with the ids of both.
#[derive(Clone)]
pub(crate) struct PlaceWrites {
    pub(crate) pending: Pending,
    pub(crate) ids: NewIds,
}

/// The Create section's row that starts the steps.
pub(super) fn start_choice() -> Choice {
    Choice {
        lead: alfonso_core::commands::Lead::Blank,
        label: rules::START.into(),
        detail: Some(rules::START_DETAIL.into()),
        keys: Vec::new(),
        label_gives_way: true,
        action: Picking::NewAlfonso(Picked::Start),
    }
}

/// What the registry and fleet have said about the list step.
fn places(s: &App, step: &Step) -> (Lists, bool) {
    let list = s.data.projects.registry.as_ref();
    let fleet = &s.data.fleet;
    let computers = crate::panes::projects::other_computers(s, step);
    (
        picker::facts(list, s.data.projects.failed, fleet, computers),
        picker::workspace_head(list, fleet, step),
    )
}

impl Flow {
    fn abilities(&self) -> Abilities {
        Abilities {
            can_make_project: true,
            can_make_workspace: true,
            from_folder: true,
            on_another_computer: self.saved_persona.is_none(),
            workspace_head: self.workspace_head,
            without_project: false,
        }
    }

    /// The rows the list step shows for `typed`.
    pub(super) fn sections(&self, typed: &str) -> Vec<(Option<String>, Vec<Choice>)> {
        let Some(step) = picker::step(self.rules.step()) else {
            return Vec::new();
        };
        picker::rows(
            &self.places,
            self.abilities(),
            &step,
            typed,
            Language::English,
        )
        .into_iter()
        .map(|section| {
            let title = section.title.as_ref().map(sentence);
            let entries = section
                .rows
                .into_iter()
                .map(|row| Choice {
                    lead: match row.lead {
                        picker::Lead::Workspace => Lead::Workspace,
                        picker::Lead::Project | picker::Lead::New => Lead::Blank,
                    },
                    label: sentence(&row.title),
                    detail: row.detail.as_ref().map(sentence),
                    keys: Vec::new(),
                    label_gives_way: false,
                    action: Picking::NewAlfonso(Picked::Row(row.pick)),
                })
                .collect();
            (title, entries)
        })
        .collect()
    }

    /// What stands above and, while the list is being read, in place of its rows.
    pub(super) fn above(&self) -> picker::Above {
        let step = picker::step(self.rules.step()).expect("a list shows a place step");
        picker::above(&self.places, self.abilities(), &step, Language::English)
    }
}

/// Shows the list step `flow` stands at in the window `which`, with
/// `typed` in its search.
fn show_list(s: &mut App, which: WindowId, mut flow: Box<Flow>, typed: String) {
    (flow.places, flow.workspace_head) = places(s, flow.rules.step());
    let list = Opened::steps(flow, typed);
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
}

/// The commit that changes the step: it moves on the steps' own curve,
/// though the window lands its other changes at once, and the poll looks
/// at once for the registry the step lists.
fn stepped(s: &mut App, which: WindowId, tx: &mut Tx) {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Commands(list)) => {
            if let Some(flow) = list.flow.as_mut() {
                flow.moved();
            }
        }
        Some(Dialog::Hire(form)) => form.moved_in_steps(),
        _ => {}
    }
    tx.animated();
    tx.motion_curve(Curve::tween(STEP_SECONDS, Easing::EASE_OUT));
    s.wake_for_poll();
}

/// "New Alfonso…": the list becomes the workspace step, keeping what was
/// typed in it for coming back.
fn start(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(typed) = opened(s, which).map(|list| list.edit.text.clone()) else {
        return;
    };
    begin(s, &typed, tx);
}

/// Opens New Alfonso's workspace step over the window `tx` runs in, with
/// nothing typed in its search. `typed` is what the command list it was
/// picked from held, which Esc at the step brings back; from anywhere else
/// it is empty. Any other dialog open there stays, and nothing opens over
/// it.
pub(crate) fn begin(s: &mut App, typed: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !matches!(
        s.windows.get(which).dialog.as_ref(),
        None | Some(Dialog::Commands(_))
    ) {
        return;
    }
    if hire::resume(s, tx) {
        return;
    }
    begin_steps(s, which, Flow::standing(rules::Flow::new(typed)), tx);
}

pub(crate) fn begin_with_saved_persona(
    s: &mut App,
    slot: alfonso_core::wire::persona_authoring::SlotReference,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let mut flow = Flow::standing(rules::Flow::new(""));
    flow.saved_persona = Some(slot);
    begin_steps(s, which, flow, tx);
}

fn begin_steps(s: &mut App, which: WindowId, flow: Box<Flow>, tx: &mut Tx) {
    show_list(s, which, flow, String::new());
    stepped(s, which, tx);
    crate::ui::focus_when_shown(tx, FIELD);
}

/// Whether a hire into project `id` asks which workspace the project should
/// go into, because it belongs to none.
pub(crate) fn asks_workspace_for(s: &App, id: &str) -> bool {
    s.data
        .projects
        .registry
        .as_ref()
        .is_some_and(|list| rules::unplaced(list, id).is_some())
}

/// Opens New Alfonso at the question of which workspace the project `id`,
/// called `name`, goes into, over a window with no dialog. The steps before
/// it stand answered, so going back changes them.
pub(crate) fn begin_for_project(s: &mut App, id: &str, name: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let flow = Flow::standing(rules::Flow::asking_workspace(id, name));
    show_list(s, which, flow, String::new());
    stepped(s, which, tx);
    crate::ui::focus_when_shown(tx, FIELD);
}

/// Opens New Alfonso at its last step for `spot` in `space`, with `answers`
/// filled in, over a window with no dialog. The steps before it stand
/// answered, so going back changes them. Returns whether it opened.
pub(crate) fn begin_at_hire(
    s: &mut App,
    which: WindowId,
    (space, spot): (Space, Spot),
    answers: hire::Answers,
    tx: &mut Tx,
) -> bool {
    if s.windows.get(which).dialog.is_some() {
        return false;
    }
    let Some((place, writes)) = place(s, &space, &spot) else {
        return false;
    };
    let mut form = hire::Opened::in_steps(s, place, writes);
    form.fill(answers);
    let mut flow = Flow::standing(rules::Flow::at_hire(space, spot));
    flow.from_start = true;
    hire::show_in_steps(s, which, form, flow, tx);
    stepped(s, which, tx);
    true
}

pub(crate) fn poll_personas(s: &mut App, which: WindowId) {
    if opened(s, which)
        .and_then(|list| list.flow.as_ref())
        .is_some_and(|flow| flow.personas.due(false))
    {
        let flow = opened_mut(s, which).unwrap().flow.as_mut().unwrap();
        flow.personas.start();
        let opening = flow.opening.clone();
        source::send(s, which, Call::Personas, opening);
    }
}

pub(crate) fn sent(dialog: &Dialog, opening: &str) -> bool {
    matches!(dialog, Dialog::Commands(list) if list.flow.as_ref().is_some_and(|flow| flow.opening == opening))
}

pub(crate) fn save_personas(
    s: &mut App,
    which: WindowId,
    opening: &str,
    result: Result<PersonaChoices, Failure>,
) {
    if let Some(Dialog::Commands(list)) = s.dialog_in_mut(which, |dialog| sent(dialog, opening))
        && let Some(flow) = list.flow.as_mut()
    {
        flow.personas.finish(result);
    }
}

/// A row of the box was picked, by Return or a press.
pub(super) fn picked(s: &mut App, picked: Picked, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    match picked {
        Picked::Start => start(s, tx),
        // A workspace is made from the name typed; the row only says so.
        Picked::Row(Pick::NameWorkspace) => crate::ui::focus(tx, FIELD),
        Picked::Row(Pick::Space(space)) => {
            let Some(list) = opened_mut(s, which) else {
                return;
            };
            let Some(mut flow) = list.flow.take() else {
                return;
            };
            let typed = list.edit.text.clone();
            // The project this workspace is for is picked already.
            if matches!(flow.rules.step(), Step::WorkspaceFor { .. }) {
                list.flow = Some(flow);
                return on_to_hire(
                    s,
                    which,
                    |rules, typed| rules.enter_hire_into(space, typed),
                    tx,
                );
            }
            // Entorhinal makes a workspace only with its first project, so
            // a new workspace goes on to the project step, which makes that
            // project from a folder or with none; no picker opens by itself.
            flow.rules.enter_project(space, &typed);
            show_list(s, which, flow, String::new());
            stepped(s, which, tx);
            crate::ui::focus_when_shown(tx, FIELD);
        }
        Picked::Row(Pick::FromFolder) => from_folder(s, which, tx),
        // A project with no folder is made from the name typed; the row
        // only says so.
        Picked::Row(Pick::NameProject) => crate::ui::focus(tx, FIELD),
        Picked::Row(Pick::WithoutFolder { name }) => {
            to_hire(s, which, Spot::NewProject { name, folder: None }, tx)
        }
        Picked::Row(Pick::Project { id, name }) if asks_workspace_for(s, &id) => {
            let Some(list) = opened_mut(s, which) else {
                return;
            };
            let Some(mut flow) = list.flow.take() else {
                return;
            };
            let typed = list.edit.text.clone();
            flow.rules.enter_workspace_for(id, name, &typed);
            show_list(s, which, flow, String::new());
            stepped(s, which, tx);
            crate::ui::focus_when_shown(tx, FIELD);
        }
        Picked::Row(Pick::Project { id, name }) => {
            to_hire(s, which, Spot::Project { id, name }, tx)
        }
        Picked::Row(Pick::WorkspaceHead) => to_hire(s, which, Spot::WorkspaceHead, tx),
        Picked::Row(Pick::AnotherComputer) => {
            let Some(list) = opened(s, which) else {
                return;
            };
            let Some(flow) = list.flow.as_ref() else {
                return;
            };
            if flow.saved_persona.is_some() {
                return;
            }
            let step = flow.rules.step().clone();
            let typed = list.edit.text.clone();
            crate::panes::projects::add_on_another_computer(s, step, typed, tx);
        }
        // The desktop always asks for a project, so its picker never offers this.
        Picked::Row(Pick::NoProject(_)) => {}
    }
}

/// "New project from a folder…": the system's folder picker. Its answer
/// only fills the hire form; nothing is made until Hire. A window a script
/// drives opens no picker.
fn from_folder(s: &mut App, which: WindowId, tx: &mut Tx) {
    if s.windows.get(which).gate.looks_only() {
        return;
    }
    let Some((opening, changes)) = opened(s, which)
        .and_then(|list| list.flow.as_ref())
        .filter(|flow| matches!(flow.rules.step(), Step::Project(space) if !matches!(space, Space::Unassigned)))
        .map(|flow| (flow.opening.clone(), flow.rules.changes()))
    else {
        return;
    };
    opened_mut(s, which).unwrap().picker_problem = None;
    tx.open_folder(
        FileDialogOptions {
            title: rules::PICKER_TITLE.into(),
            ..Default::default()
        },
        // The picker answers in a later frame: what it picked goes to the
        // steps that asked, while they still stand where they stood.
        move |s: &mut App, result, tx| {
            let result = crate::panes::projects::picked_path(result);
            let still = s.windows.has(which)
                && opened(s, which)
                    .and_then(|list| list.flow.as_ref())
                    .is_some_and(|flow| flow.opening == opening && flow.rules.changes() == changes);
            if !still {
                return;
            }
            match result {
                Ok(Some(folder)) => to_hire(s, which, folder_spot(folder), tx),
                Ok(None) => {}
                Err(words) => opened_mut(s, which).unwrap().picker_problem = Some(words),
            }
        },
    );
}

/// A new project made from `folder`, named after it.
pub(crate) fn folder_spot(folder: String) -> Spot {
    let name = std::path::Path::new(&folder)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map_or_else(|| folder.clone(), str::to_owned);
    Spot::NewProject {
        name,
        folder: Some(folder),
    }
}

/// Where the hire form for `spot` in `space` hires into, and what the
/// press on Hire must make first.
pub(crate) fn place(s: &App, space: &Space, spot: &Spot) -> Option<(Place, Option<PlaceWrites>)> {
    match (spot, space) {
        (Spot::Project { id, .. }, _) => Some((hire::project_place(s, id)?, None)),
        (Spot::WorkspaceHead, Space::Listed { id, .. }) => Some((hire::cto_place(s, id)?, None)),
        (Spot::WorkspaceHead, Space::New { .. } | Space::Unassigned) => None,
        (Spot::NewProject { .. } | Spot::Unplaced { .. }, _) => {
            let list = s.data.projects.registry.as_ref()?;
            let ids = {
                let own = alfonso_core::panes::projects::id_part(&outbox::new_id());
                rules::new_ids(list, space, spot, &own)?
            };
            let keys = (outbox::new_id(), outbox::new_id());
            let pending = rules::place_writes(
                space,
                spot,
                &ids,
                Keys {
                    project: &keys.0,
                    workspace: &keys.1,
                },
            )?;
            let place = match spot {
                // The project's one folder is the one the picker gave, which
                // the press registers under that very path; a project made
                // with no folder starts its Alfonso in a private folder of
                // its own.
                Spot::NewProject { name, folder } => {
                    let folders = match folder {
                        Some(folder) => Folders::one(folder),
                        None => Folders::Private,
                    };
                    Place::project(&ids.project, name, None, folders)
                }
                // Moving a project changes neither its folders nor its head.
                _ => hire::project_place(s, &ids.project)?,
            };
            Some((place, Some(PlaceWrites { pending, ids })))
        }
    }
}

/// The project step goes on to the hire form for `spot`.
fn to_hire(s: &mut App, which: WindowId, spot: Spot, tx: &mut Tx) {
    on_to_hire(s, which, |rules, typed| rules.enter_hire(spot, typed), tx);
}

/// A list step goes on to the hire form as `enter` moves the steps, which it
/// gives what is typed. The form is filled for the place picked: the very
/// form the person left for the same place, or a new one with the words they
/// typed for another place.
fn on_to_hire(
    s: &mut App,
    which: WindowId,
    enter: impl FnOnce(&mut rules::Flow, &str),
    tx: &mut Tx,
) {
    let Some(list) = opened_mut(s, which) else {
        return;
    };
    let typed = list.edit.text.clone();
    let Some(mut flow) = list.flow.take() else {
        return;
    };
    let before = flow.rules.clone();
    enter(&mut flow.rules, &typed);
    let step = flow.rules.step().clone();
    let form = match flow.kept.take() {
        Some((kept, form)) if kept == step => Some(form),
        left => match &step {
            Step::Hire(space, spot) => place(s, space, spot).map(|(place, writes)| {
                let mut form = hire::Opened::in_steps(s, place, writes);
                if let Some((_, left)) = left {
                    form.take_words(&left);
                }
                if let Some(slot) = &flow.saved_persona {
                    form.pick_saved_persona(slot);
                }
                form
            }),
            _ => None,
        },
    };
    let Some(form) = form else {
        // Nowhere to hire into after all: the list stays as it was.
        flow.rules = before;
        if let Some(list) = opened_mut(s, which) {
            list.flow = Some(flow);
        }
        return;
    };
    hire::show_in_steps(s, which, form, flow, tx);
    stepped(s, which, tx);
}

/// Esc, or Backspace in an empty search, at a list step: back to the step
/// before, or to the command list from the workspace step.
pub(super) fn back_from_list(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    // Back from the first step leaves the steps, and a hire form kept for
    // coming back to its place goes with them.
    let first = (opened(s, which).and_then(|list| list.flow.as_ref()))
        .is_some_and(|flow| *flow.rules.step() == Step::Workspace);
    if first && crate::dialog::discard::ask_to_leave_steps(s, tx) {
        return true;
    }
    step_back(s, tx)
}

/// Back from the first step without its kept form, which the person let go.
pub(crate) fn leave_first_step(s: &mut App, tx: &mut Tx) {
    step_back(s, tx);
}

fn step_back(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(mut flow) = opened_mut(s, which).and_then(|list| list.flow.take()) else {
        return false;
    };
    match flow.rules.back() {
        Back::ToList(typed) => {
            s.close_dialog(which);
            super::open(s, which);
            if let Some(list) = opened_mut(s, which) {
                list.edit = TextEdit::new(typed);
                list.returning = true;
                list.refresh();
            }
        }
        Back::ToStep(typed) => show_list(s, which, flow, typed),
    }
    stepped(s, which, tx);
    crate::ui::focus_when_shown(tx, FIELD);
    true
}

/// Esc in the hire form opened from the steps: back to the step before it.
/// The form is kept as the person left it, for coming back to the same
/// place.
pub(crate) fn back_from_hire(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let leaves = match s.windows.get(which).dialog.as_ref() {
        Some(Dialog::Hire(form)) => form.can_leave_steps(),
        _ => false,
    };
    if !leaves {
        return false;
    }
    let Some(Dialog::Hire(mut form)) = s.windows.get_mut(which).dialog.take() else {
        unreachable!("checked the hire form")
    };
    let Some(mut flow) = form.leave_steps() else {
        unreachable!("checked the form leaves the steps")
    };
    let step = flow.rules.step().clone();
    let Back::ToStep(typed) = flow.rules.back() else {
        unreachable!("the hire form is never the first step")
    };
    flow.kept = Some((step, form));
    show_list(s, which, flow, typed);
    stepped(s, which, tx);
    crate::ui::focus_when_shown(tx, FIELD);
    true
}

/// Brings the list step in the window `which` up to what the registry and
/// the fleet say now, or the New menu's question of which workspace a new
/// project goes into, which lists the same workspaces. Returns whether its
/// rows changed.
pub(crate) fn sync(s: &mut App, which: WindowId) -> bool {
    if super::new_project::sync(s, which) {
        return true;
    }
    let Some(flow) = opened(s, which).and_then(|list| list.flow.as_ref()) else {
        return false;
    };
    let (now, workspace_head) = places(s, flow.rules.step());
    if now == flow.places && workspace_head == flow.workspace_head {
        return false;
    }
    let list = opened_mut(s, which).expect("the open list");
    let flow = list.flow.as_mut().expect("the steps");
    flow.places = now;
    flow.workspace_head = workspace_head;
    // The keyboard stays on the row it was on, found by what the row picks.
    // When that has gone it is on no row, so that Return picks nothing the
    // person didn't choose.
    let had_rows = !list.picks.is_empty();
    let kept = list.selected.and_then(|at| pick_at(list, at)).cloned();
    list.refresh();
    if had_rows {
        list.selected = kept
            .and_then(|kept| (0..list.picks.len()).find(|&at| pick_at(list, at) == Some(&kept)));
    }
    true
}

/// What the step's row at `at`, counted among its rows, picks.
fn pick_at(list: &Opened, at: usize) -> Option<&Pick> {
    match &list.lines.get(*list.picks.get(at)?)?.content {
        super::Content::Option { row, .. } => match &row.action {
            Picking::NewAlfonso(Picked::Row(pick)) => Some(pick),
            _ => None,
        },
        super::Content::Heading(_) => None,
    }
}

/// Whether `dialog` is a step that lists the workspaces or their projects.
pub(crate) fn lists_places(dialog: Option<&Dialog>) -> bool {
    matches!(dialog, Some(Dialog::Commands(list)) if list.flow.is_some())
}

/// Whether a window shows the steps, or the New menu's question of which
/// workspace a new project goes into, whose rows the registry gives, or the
/// start page, whose choices go into the workspaces it lists.
pub(crate) fn wants_registry(s: &App) -> bool {
    crate::panes::start::in_sight(s)
        || s.windows.ids().into_iter().any(|window| {
            let dialog = s.windows.get(window).dialog.as_ref();
            in_steps(dialog) || super::new_project::asks(dialog)
        })
}

/// A New Fonso picker needs the same computer names and offers as the
/// Projects form before it can show a way to that form.
pub(crate) fn wants_project_computers(s: &App) -> bool {
    s.windows.ids().into_iter().any(|which| {
        opened(s, which)
            .and_then(|list| list.flow.as_ref())
            .is_some_and(|flow| matches!(flow.rules.step(), Step::Workspace | Step::Project(_)))
    })
}

/// Whether `dialog` is one of the steps: the list or the hire form, whose
/// box changes its height and content on the steps' curve.
pub(crate) fn in_steps(dialog: Option<&Dialog>) -> bool {
    match dialog {
        Some(Dialog::Commands(list)) => list.flow.is_some() || list.returning,
        Some(Dialog::Hire(form)) => form.steps().is_some(),
        _ => false,
    }
}

/// The crumbs of the steps so far, as small chips with › between them.
pub(crate) fn crumbs(s: &App, crumbs: &[String]) -> El {
    let p = &s.palette;
    row()
        .key("new-alfonso-crumbs")
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .children(crumbs.iter().enumerate().map(|(at, crumb)| {
            row()
                .min_w(0.)
                .shrink()
                .gap(S6)
                .center_y()
                .children((at > 0).then(|| separator(s)))
                .child(
                    row()
                        .h(CONTROL_SMALL)
                        .px(S8)
                        .min_w(0.)
                        .max_w(CRUMB_WIDTH)
                        .shrink()
                        .center_y()
                        .radius(RADIUS_CONTROL)
                        .fill(p.sheet_2)
                        .child(
                            text(crumb)
                                .font(scale::LABEL)
                                .color(p.ink_2)
                                .nowrap()
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        ),
                )
        }))
}

/// The › between two crumbs, and between the crumbs and the form's title.
fn separator(s: &App) -> El {
    text("\u{203a}")
        .font(scale::BODY)
        .color(s.palette.faint_words())
        .nowrap()
        .a11y_hidden()
}

/// The hire form's head in the box: the steps' crumbs, then the form's
/// title.
pub(crate) fn hire_head(s: &App, flow: &Flow, title: &str) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(icon(&icons::USER_PLUS, 16., p.ink_3))
        .child(crumbs(s, &flow.rules.crumbs()))
        .child(separator(s))
        .child(
            text(title)
                .font(scale::HEADING)
                .color(p.ink)
                .nowrap()
                .role("heading")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// A step's content, named for the step so it comes in afresh each time
/// the step changes: from the right going on, from the left going back.
/// What it replaces leaves at once.
pub(crate) fn step(flow: &Flow, body: El) -> El {
    let content = col()
        .key(format!("new-alfonso-step-{}", flow.rules.changes()))
        .w_full()
        .min_h(0.)
        .shrink()
        .transition(Transition::none())
        .child(body);
    if !flow.moved {
        return content;
    }
    let beats: &'static [Beat] = if flow.rules.went_back() {
        &BACKWARD
    } else {
        &FORWARD
    };
    content.sequence(Sequence::new(beats))
}

/// The command list's content when Esc brought it back from the steps: it
/// comes in from the left, as any step gone back to does.
pub(crate) fn returned(body: El) -> El {
    col()
        .key("new-alfonso-step-list")
        .w_full()
        .min_h(0.)
        .shrink()
        .transition(Transition::none())
        .sequence(Sequence::new(&BACKWARD))
        .child(body)
}

impl Flow {
    /// The step showing came in by the person's move to it, which plays
    /// its entrance.
    pub(crate) fn moved(&mut self) {
        self.moved = true;
    }

    /// The step showing stands at once, for a picture.
    pub(crate) fn stand(&mut self) {
        self.moved = false;
    }

    /// The steps as a picture shows them: standing at `rules`, with no
    /// entrance playing.
    pub(crate) fn standing(rules: rules::Flow) -> Box<Self> {
        Box::new(Self {
            rules,
            opening: outbox::new_id(),
            personas: rules::Personas::default(),
            places: Lists::default(),
            workspace_head: false,
            kept: None,
            saved_persona: None,
            moved: false,
            from_start: false,
        })
    }
}

/// Shows the list step `flow` stands at in the first window, for a
/// picture, with `typed` in its search.
pub(crate) fn scene_list(s: &mut App, flow: Box<Flow>, typed: &str) {
    let window = s.windows.first_id();
    show_list(s, window, flow, typed.into());
}

/// The hire form for the step `flow` stands at, for a picture; none when
/// the place isn't one the app can hire into.
pub(crate) fn scene_form(s: &App, flow: &Flow) -> Option<Box<hire::Opened>> {
    let Step::Hire(space, spot) = flow.rules.step() else {
        return None;
    };
    let (place, writes) = place(s, space, spot)?;
    Some(hire::Opened::in_steps(s, place, writes))
}
