use alfonso_core::panes::projects::no_folder as no_folder_words;
use alfonso_core::panes::projects::paired as paired_words;
use alfonso_core::wire::projects::Listing;
use rune::{El, TextStyle, col, row, text_input};

use crate::ui::REGULAR;

use super::{
    draw::{Tone, button, caption, feedback, heading, line, path_line},
    *,
};
use crate::state::InWindow;
use alfonso_core::panes::projects::folders::StartWith;

use crate::ui::scale::{
    CODE, CONTROL_LARGE, HEADING, META, PROJECTS_LABEL_TRACK, RADIUS_CONTROL, S2, S4, S6, S8, S10,
    S12, S16, TEXT,
};

pub(super) const WORKSPACE_NAME: &str = "projects-workspace-name";
pub(super) const PROJECT_NAME: &str = "projects-project-name";
const ADD: &str = "Add and approve";
const ADD_NOTE: &str = "Adding approves this folder for Fonsos.";
// The Project form of a workspace that is already there uses these words; the
// new workspace's first project keeps the words it had. The Folder row before a
// folder is chosen.
const CHOOSE_A_FOLDER: &str = "Choose a folder";
/// The Kind choice while the project has no kind.
const NO_KIND_SHOWN: &str = "No kind";
/// Under Kind, before a folder is chosen.
const KIND_AFTER_FOLDER: &str = "Choose a folder first.";
/// Under Kind, for a project with no folder that starts with no kind.
pub(super) const KIND_IF_ANY: &str = "Pick a kind if one fits.";
/// Beside the buttons, for a project with no folder.
pub(super) const NO_FOLDER_NOTE: &str = "You can\u{2019}t add a folder to this project later.";
const WORKSPACE_NOTE: &str = "Adding approves the project’s folder for Fonsos.";

pub(super) const LABEL_WIDTH: f32 = 64.;
// Keep notes and the no-folder choice aligned with the value column.
pub(super) const VALUE_INDENT: f32 = LABEL_WIDTH + S12;
pub(super) const FIELD_SIZE: f32 = 12.;

impl Form {
    pub(super) fn list<'a>(&self, s: &'a App) -> Option<&'a Option<Listing>> {
        s.data
            .projects
            .form_list
            .as_ref()
            .filter(|(read, _)| *read == self.read)
            .map(|(_, list)| list)
    }

    pub(super) fn ready(&self, s: &App) -> bool {
        if self.partly_added
            || self.plan.is_some()
            || self.project_name.text.trim().is_empty()
            || (self.project_folder.is_none() && !self.no_folder)
            || s.panes.projects.sending.is_some()
            || s.panes
                .projects
                .feedback
                .get(&Target::Form(self.number))
                .is_some_and(|feedback| feedback.retry.is_some())
        {
            return false;
        }
        if let Some(picked) = self.picked() {
            return super::paired::ready(s, self, picked);
        }
        let Some(Some(list)) = self.list(s) else {
            return false;
        };
        match &self.kind {
            // The workspace is checked by its id, in the form's own read and
            // again in the registry as last read, which a later read may have
            // changed: a project is never sent to a workspace gone since.
            FormKind::Project { workspace, .. } => {
                let lists = |list: &Listing| {
                    list.workspaces
                        .iter()
                        .flatten()
                        .any(|row| row.workspace_id.as_ref() == Some(workspace))
                };
                lists(list) && s.data.projects.registry.as_ref().is_none_or(lists)
            }
            FormKind::Workspace => {
                (1..=80).contains(&self.workspace_name.text.trim().chars().count())
            }
        }
    }

    /// Names the project after its folder, just picked and named `folder`,
    /// while the name is empty or still the one the last folder gave. A name
    /// the person typed stays.
    pub(super) fn name_after(&mut self, folder: &str) {
        let name = &self.project_name.text;
        if name.trim().is_empty() || self.suggested.as_deref() == Some(name.as_str()) {
            self.project_name = TextEdit::new(folder);
            self.suggested = Some(folder.to_owned());
        }
    }

    /// Where the form's outcome is said: under its controls, by the form's
    /// number, and for a paired computer by that computer too.
    pub(super) fn target(&self) -> Target {
        match self.picked() {
            Some(picked) => Target::PairedForm(picked.machine.clone(), self.number),
            None => Target::Form(self.number),
        }
    }
}

/// Whether this computer has no workspace yet, by a list that says so.
fn first_workspace(s: &App, form: &Form) -> bool {
    let listed = s.data.projects.registry.as_ref();
    form.picked().is_none()
        && listed
            .and_then(|listed| listed.workspaces.as_ref())
            .is_some_and(Vec::is_empty)
}

pub(super) fn draw(s: &InWindow, pane: u64, form: &Form) -> El {
    let workspace = matches!(form.kind, FormKind::Workspace);
    // A workspace and computer with a job, or an Add whose answer never
    // came, show that instead of a new form.
    if let Some(page) = super::folders::job_page(s, pane, form) {
        return page;
    }
    let frozen = s.panes.projects.sending.is_some() || form.partly_added || form.plan.is_some();
    let paired = form.picked().is_some();
    let title = match &form.kind {
        FormKind::Workspace => heading(
            s,
            "A new workspace",
            // "Project…" leads here too while there is no workspace.
            Some(if first_workspace(s, form) {
                "A project belongs to a workspace. This makes both."
            } else {
                "A workspace groups projects that belong together"
            }),
            None,
        ),
        FormKind::Project { name, .. } => project_heading(s, name),
    };
    let p = &s.palette;
    let mut fields = col().key("projects-form").w_full().min_w(0.).gap(S10);
    fields = fields.children(super::paired::field(s, pane, form));
    let start = form.new.draft.start();
    if !workspace {
        fields = fields.child(super::folders::start_field(s, pane, form));
        if start.makes_folder() {
            return col()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .child(title)
                .child(fields.child(super::folders::fields(s, pane, form)));
        }
    }
    if workspace {
        fields = fields
            .child(name_field(s, pane, form, true, frozen))
            .child(folder_field(s, pane, form, true, frozen))
            .child(line("Optional. A folder of its own lets the workspace’s head work outside any one project.", 11.5, REGULAR, p.ink_3).pl(VALUE_INDENT).min_w(0.).wrap_anywhere())
            .child(caption(s, "Its first project", None).pt(S4));
    }
    // The Project form's Start with says whether there is a folder; only
    // the new workspace's first project keeps the tick.
    if workspace || start == StartWith::ExistingFolder {
        fields = fields.child(folder_field(s, pane, form, false, frozen));
    }
    if workspace {
        fields = fields.child(super::no_folder::check(s, pane, form, !frozen));
    }
    fields = fields.child(name_field(s, pane, form, false, frozen));
    if !workspace && paired {
        // A paired computer's project gets its kind there, once it is made.
        fields = fields.child(field(
            s,
            form,
            "Kind",
            super::computers::words(paired_words::KIND_LATER, TEXT, p.ink_3)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        ));
    } else if !workspace {
        fields = fields.child(kind_field(s, pane, form, frozen));
    }
    if list_failed(s, form) {
        fields = fields.child(list_failed_row(s, pane));
    }
    let target = form.target();
    let retry = s
        .panes
        .projects
        .feedback
        .get(&target)
        .is_some_and(|feedback| feedback.retry.is_some());
    let note = match form.picked() {
        Some(picked) => super::paired::form_note(form, &picked.label),
        None => Some(
            if form.no_folder && !workspace {
                NO_FOLDER_NOTE
            } else if form.no_folder {
                no_folder_words::FORM_NOTE
            } else if workspace {
                WORKSPACE_NOTE
            } else {
                ADD_NOTE
            }
            .to_owned(),
        ),
    };
    let note = match note {
        Some(note) => line(note, 12., REGULAR, p.ink_3)
            .min_w(0.)
            .grow(1.)
            .shrink()
            .wrap_anywhere(),
        // Nothing is left to explain once a step went: the feedback under
        // the buttons says what happened.
        None => row().min_w(0.).grow(1.),
    };
    let mut foot = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        // The space over the form's buttons, by whether its workspace is new.
        .pt(if workspace { S4 } else { S10 })
        .child(note)
        .child(button(
            s,
            pane,
            "Cancel",
            Action::CancelForm,
            Tone::Plain,
            s.panes.projects.sending.is_none(),
        ));
    if !retry
        && !form.partly_added
        && form.plan.is_none()
        && !s.panes.projects.prompted_write_pending()
    {
        // A project with no folder approves nothing, unless the new
        // workspace has a folder of its own. A paired computer approves
        // nothing on a press here: Add asks it to.
        let approves = !form.no_folder || (workspace && form.workspace_folder.is_some());
        let add = if paired {
            super::paired::add_button(workspace)
        } else if approves {
            ADD
        } else {
            no_folder_words::add_button(workspace)
        };
        foot = foot.child(button(
            s,
            pane,
            add,
            Action::SubmitForm(form.review),
            Tone::Strong,
            form.ready(s),
        ));
    }
    // The buttons stand under a parent keyed by the change the form shows,
    // so a press held while that change moves lands on nothing; each
    // button keeps its own key for the keyboard.
    let reviewed = col()
        .key(format!("projects-review-{}-{}", form.number, form.review))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(foot)
        .children(feedback(s, pane, &target));
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .child(title)
        .child(fields.child(reviewed))
}

/// The kind a new project's form would set: the person's own pick, or else
/// the one its folder gives, or for a project with no folder, the one such
/// a project starts on. `None` for no kind, and before a folder is picked.
pub(super) fn kind<'a>(s: &App, form: &'a Form) -> Option<&'a str> {
    match &form.project_kind {
        Some(picked) => picked.as_deref(),
        None if form.no_folder => no_folder_words::starting_kind(super::kinds(s)).domain,
        None => form.git.and_then(|git| rules::folder_kind(git).domain),
    }
}

/// The new project's Kind field, and under it why the folder gave that
/// kind while the person hasn't picked another.
fn kind_field(s: &InWindow, pane: u64, form: &Form, frozen: bool) -> El {
    let p = &s.palette;
    let project = matches!(form.kind, FormKind::Project { .. });
    let words = kind(s, form).map_or_else(
        || {
            if project {
                NO_KIND_SHOWN
            } else {
                rules::NO_KIND
            }
            .into()
        },
        |domain| rules::kind_title(domain, super::kinds(s)),
    );
    let action = Action::FormKind;
    let key = action.id();
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let value = if frozen {
        line(words, 13., REGULAR, p.ink).px(S10).py(S6)
    } else {
        crate::ui::picker::button(
            s,
            key,
            &words,
            None,
            format!("Kind: {words}"),
            open,
            move |s: &mut App, tx| actions::activate(s, action.clone(), pane, tx),
        )
    };
    let reason = if form.project_kind.is_some() {
        None
    } else if form.no_folder {
        let starting = no_folder_words::starting_kind(super::kinds(s));
        Some(if project && starting.domain.is_none() {
            KIND_IF_ANY
        } else {
            starting.reason
        })
    } else if project && form.project_folder.is_none() {
        Some(KIND_AFTER_FOLDER)
    } else {
        form.git.map(|git| rules::folder_kind(git).reason)
    };
    col()
        .key("projects-form-kind")
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(field(
            s,
            form,
            "Kind",
            row().grow(1.).min_w(0.).child(value),
        ))
        .children(reason.map(|reason| {
            line(reason, 11.5, REGULAR, p.ink_3)
                .pl(track(form).1)
                .min_w(0.)
                .wrap_anywhere()
        }))
}

/// Whether the list of projects `form` was opened on couldn't be read:
/// only this computer's list is read for a form.
pub(super) fn list_failed(s: &App, form: &Form) -> bool {
    form.picked().is_none() && matches!(form.list(s), Some(None))
}

/// The line that says the list of projects couldn't be read, with Read
/// again, which reads it once more and changes nothing the form holds.
pub(super) fn list_failed_row(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            line(rules::LIST_UNREAD, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        )
        .child(button(
            s,
            pane,
            "Read again",
            Action::ReadFormAgain,
            Tone::Plain,
            true,
        ))
}

/// The width of `form`'s labels and the indent of the notes under its values:
/// the Project form of a workspace that is already there uses the wider label
/// track.
pub(super) fn track(form: &Form) -> (f32, f32) {
    match form.kind {
        FormKind::Workspace => (LABEL_WIDTH, VALUE_INDENT),
        FormKind::Project { .. } => (super::folders::LABEL, PROJECTS_LABEL_TRACK),
    }
}

fn field(s: &App, form: &Form, label: &str, value: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(line(label, FIELD_SIZE, REGULAR, s.palette.ink_3).w(track(form).0))
        .child(value)
}

/// The heading of the Project form of a workspace that is already there.
fn project_heading(s: &App, workspace: &str) -> El {
    let p = &s.palette;
    col()
        .key("projects-head")
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(
            super::computers::words("A new project", HEADING, p.ink)
                .min_w(0.)
                .truncate(),
        )
        .child(
            super::computers::words(format!("In {workspace}"), TEXT, p.ink_3)
                .min_w(0.)
                .truncate(),
        )
}

fn name_field(s: &App, pane: u64, form: &Form, workspace: bool, frozen: bool) -> El {
    let p = &s.palette;
    let edit = if workspace {
        &form.workspace_name
    } else {
        &form.project_name
    };
    let name = if workspace {
        "Workspace name"
    } else {
        "Project name"
    };
    let id = if workspace {
        WORKSPACE_NAME
    } else {
        PROJECT_NAME
    };
    let value = if frozen {
        line(&edit.text, 13., REGULAR, p.ink)
            .grow(1.)
            .min_w(0.)
            .shrink()
            .truncate()
            .px(S10)
            .py(S6)
    } else {
        let input = text_input(
            edit,
            TextStyle::new(13., REGULAR).lh(13. * super::super::LINE_HEIGHT),
        )
        .key(id)
        .label(name)
        .single_line()
        // The Project form says what goes there while it is empty.
        .placeholder(
            if workspace || !matches!(form.kind, FormKind::Project { .. }) {
                ""
            } else {
                super::folders::NAME_PLACEHOLDER
            },
            p.ink_3,
        )
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .h(34.)
        .align_y(rune::Align::Center)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .px(S10)
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(
            1.,
            if s.panes.projects.scene_focus == Some(id) {
                p.control_ring
            } else {
                p.control_rule
            },
        )
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                let form = s.panes.projects.form.as_mut()?;
                Some(if workspace {
                    &mut form.workspace_name
                } else {
                    &mut form.project_name
                })
            })
        });
        if s.panes.projects.scene_focus == Some(id) {
            input.autofocus()
        } else {
            input
        }
        .on_input_change(|s: &mut App, _| changed(s))
        .on_input_key(move |s: &mut App, ev, tx| match ev.key {
            Key::Escape if ev.mods == Mods::default() => actions::back(s, pane, tx),
            Key::Tab if !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo => {
                draw::focus_next(s, pane, ev.mods.shift, tx)
            }
            Key::Enter if ev.mods == Mods::default() => {
                if !tx.key_repeat() {
                    // Return in a field adds what the form shows now.
                    let window = s.windows.id_of(tx.window_key());
                    if let Some(review) = s
                        .panes
                        .projects
                        .form_in(window, pane)
                        .map(|form| form.review)
                    {
                        actions::activate(s, Action::SubmitForm(review), pane, tx);
                    }
                }
                true
            }
            _ => false,
        })
    };
    field(s, form, "Name", value)
}

fn folder_field(s: &InWindow, pane: u64, form: &Form, workspace: bool, frozen: bool) -> El {
    let p = &s.palette;
    let (path, no_folder) = if workspace {
        (form.workspace_folder.as_deref(), false)
    } else {
        (form.project_folder.as_deref(), form.no_folder)
    };
    let (open, why) = super::paired::chooser(s, form, workspace);
    let enabled = !frozen && open;
    let words = match path {
        Some(path) => path_line(s, path),
        None if no_folder => line(no_folder_words::NO_FOLDER, FIELD_SIZE, REGULAR, p.ink),
        None if matches!(form.kind, FormKind::Project { .. }) => {
            super::computers::words(CHOOSE_A_FOLDER, CODE, p.ink_3)
        }
        None => line("None", FIELD_SIZE, REGULAR, p.ink_3),
    };
    let chosen = field(
        s,
        form,
        "Folder",
        row()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S12)
            .center_y()
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .h(CONTROL_LARGE)
                    .px(S10)
                    .center_y()
                    .radius(RADIUS_CONTROL)
                    .fill(p.paper)
                    .child(words),
            )
            .child(
                button(
                    s,
                    pane,
                    "Choose…",
                    Action::ChooseFormFolder { workspace },
                    Tone::Plain,
                    enabled,
                )
                // The form can ask for both, with one word on both buttons.
                .label(if workspace {
                    "Choose the workspace’s folder"
                } else {
                    "Choose the project’s folder"
                }),
            ),
    );
    match why.filter(|_| !frozen) {
        Some(why) => col().w_full().min_w(0.).gap(S6).child(chosen).child(
            super::computers::words(why, META, p.ink_3)
                .pl(track(form).1)
                .min_w(0.)
                .wrap_anywhere(),
        ),
        None => chosen,
    }
}

pub(super) fn changed(s: &mut App) {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return;
    };
    let target = Target::Form(form.number);
    super::paired::touch(&mut s.panes.projects);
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

pub(super) fn controls(s: &App, form: &Form) -> Vec<(String, Option<Action>)> {
    let mut keys = Vec::new();
    let entry = |action: Action| (action.id(), Some(action));
    let target = form.target();
    let open = s.panes.projects.sending.is_none();
    let editable = open && !form.partly_added && form.plan.is_none();
    let workspace = matches!(form.kind, FormKind::Workspace);
    let paired = form.picked().is_some();
    // A paired computer's Choose… takes the keyboard only while it opens.
    let choose = |workspace: bool| super::paired::chooser(s, form, workspace).0;
    let start = form.new.draft.start();
    if !workspace {
        if super::folders::shows_job(s, form) {
            super::folders::controls(s, form, &mut keys);
            return keys;
        }
        if start.makes_folder() {
            if super::folders::editable(s, form)
                && super::paired::shows_choice(&super::computers::Known::new(s))
            {
                keys.push(entry(Action::ComputerMenu));
            }
            super::folders::controls(s, form, &mut keys);
            return keys;
        }
    }
    if editable {
        if super::paired::shows_choice(&super::computers::Known::new(s)) {
            keys.push(entry(Action::ComputerMenu));
        }
        keys.extend(super::paired::missing_workspace_action(s, form).map(entry));
        // The name fields, in the order they show: each project name comes
        // after its folder's Choose… and the tick under it.
        if workspace {
            keys.push((WORKSPACE_NAME.into(), None));
            if choose(true) {
                keys.push(entry(Action::ChooseFormFolder { workspace: true }));
            }
        }
        if !workspace && super::folders::editable(s, form) {
            keys.push(entry(Action::StartMenu));
        }
        if (workspace || start == StartWith::ExistingFolder) && choose(false) {
            keys.push(entry(Action::ChooseFormFolder { workspace: false }));
        }
        if workspace {
            keys.push(entry(Action::FormNoFolder));
        }
        keys.push((PROJECT_NAME.into(), None));
        if !workspace && !paired {
            keys.push(entry(Action::FormKind));
        }
        if list_failed(s, form) {
            keys.push(entry(Action::ReadFormAgain));
        }
    }
    if open {
        keys.push(entry(Action::CancelForm));
        if form.ready(s) {
            keys.push(entry(Action::SubmitForm(form.review)));
        }
        if s.panes
            .projects
            .feedback
            .get(&target)
            .is_some_and(|feedback| feedback.retry.is_some())
            && super::paired::retry_allowed(s, &target)
        {
            keys.push(entry(super::paired::retry_action(form, target)));
        }
    }
    keys
}
