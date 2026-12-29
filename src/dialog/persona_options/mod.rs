//! The persona editor's Options tab and its Add option dialog.
//!
//! The tab ([`tab`], drawn by `list`) shows the options a base gives the
//! persona, read only, then the persona's own options, each with Edit… and,
//! when a preview says the instructions don't read it, a mark and a button
//! to the Instructions tab. Add option… and Edit… open the dialog
//! ([`Opened`], drawn by `edit`), where the author names the option, its
//! choices and its default; its main button changes the draft, never the
//! saved persona, and Cancel changes nothing. The rules of what may change
//! are core's (`alfonso_core::panes::persona_template::options`).
//!
//! Every press acts only on the opening it was drawn for: a press that
//! reaches an editor opened again since, or a dialog whose options moved
//! on since it opened, changes nothing.

mod edit;
mod list;
#[cfg(test)]
tests_in! { persona: mod save_tests; }
#[cfg(test)]
tests_in! { persona: mod tests; }

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Start;
use alfonso_core::panes::persona_editor::draft::alfonso_base;
use alfonso_core::panes::persona_template::options::{BaseOption, Form, Inherited, Options, Usage};
use alfonso_core::wire::persona_authoring::preview::Origin;
use alfonso_core::wire::persona_authoring::{Body, Choice, OptionDef};
use rune::TextEdit;

pub(super) use edit::draw;
pub(crate) use list::tab;

use super::Dialog;
use super::persona_editor::Opened as Editor;
use crate::state::{App, WindowId};

/// One choice's text fields, with the serial number that names its
/// controls: a choice keeps its keys when one before it is removed.
struct ChoiceEdits {
    serial: u64,
    title: TextEdit,
    id: TextEdit,
}

/// The Add option dialog as it is open: for which opening of the editor,
/// at which revision of its options, and the form as typed.
pub struct Opened {
    token: OpeningToken,
    /// The editor's options revision when the dialog opened. Its main
    /// button acts only while the options are still at it.
    revision: u64,
    form: Form,
    /// The form as the dialog opened.
    began: Form,
    title: TextEdit,
    id: TextEdit,
    /// The choices' fields, in the form's order.
    choices: Vec<ChoiceEdits>,
    /// The serial the next choice added takes.
    next: u64,
}

impl Opened {
    fn new(token: OpeningToken, revision: u64, form: Form) -> Self {
        let choices = form
            .choices()
            .iter()
            .zip(0..)
            .map(|(choice, serial)| ChoiceEdits {
                serial,
                title: TextEdit::new(&choice.title),
                id: TextEdit::new(&choice.id),
            })
            .collect::<Vec<_>>();
        Self {
            token,
            revision,
            title: TextEdit::new(form.title()),
            id: TextEdit::new(form.id()),
            next: choices.len() as u64,
            choices,
            began: form.clone(),
            form,
        }
    }

    /// Whether the option was changed and not yet added.
    pub(super) fn holds_changes(&self) -> bool {
        self.form != self.began
    }

    /// The place among the choices of the choice numbered `serial`.
    fn at(&self, serial: u64) -> Option<usize> {
        self.choices
            .iter()
            .position(|choice| choice.serial == serial)
    }

    /// The text field `input`.
    fn edit_mut(&mut self, input: Input) -> Option<&mut TextEdit> {
        match input {
            Input::Title => Some(&mut self.title),
            Input::Id => Some(&mut self.id),
            Input::ChoiceTitle(serial) => {
                let at = self.at(serial)?;
                Some(&mut self.choices[at].title)
            }
            Input::ChoiceId(serial) => {
                let at = self.at(serial)?;
                Some(&mut self.choices[at].id)
            }
        }
    }
}

/// One text field of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Title,
    Id,
    ChoiceTitle(u64),
    ChoiceId(u64),
}

/// The key of control `control` of opening `token`'s options.
fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-options-{}-{control}", token.0)
}

/// The key of the Add option… button.
pub(super) fn add_key(token: OpeningToken) -> String {
    key(token, "add")
}

/// The key of the Edit… button of option `id`.
fn edit_key(token: OpeningToken, id: &str) -> String {
    key(token, &format!("edit-{id}"))
}

/// The key of the Go to Instructions button under option `id`.
fn instructions_key(token: OpeningToken, id: &str) -> String {
    key(token, &format!("instructions-{id}"))
}

/// The editor of opening `token` when it is the dialog open on top of
/// window `window`, as it is while its tabs hold the keyboard.
fn editor_on_top(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) if opened.token() == token => Some(opened),
        _ => None,
    }
}

/// The Add option dialog of opening `token`, when it is the dialog open on
/// top of window `window`.
fn dialog_mut(s: &mut App, window: WindowId, token: OpeningToken) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut() {
        Some(Dialog::PersonaOptions(opened)) if opened.token == token => Some(&mut **opened),
        _ => None,
    }
}

/// Opens the Add option dialog over the editor of opening `token` in
/// window `window`, for a new option or, with `editing`, to change one of
/// the persona's own options, when that editor is on top and its options
/// may change. Closing the dialog gives the keyboard back to the button
/// that opened it.
fn open(s: &mut App, window: WindowId, token: OpeningToken, editing: Option<&str>) {
    let Some(editor) = editor_on_top(s, window, token) else {
        return;
    };
    let options = &editor.options;
    if !options.editable() {
        return;
    }
    let (form, back) = match editing {
        None => (Form::new(), add_key(token)),
        Some(id) => match options.get(id) {
            Some(option) => (Form::of(option), edit_key(token, id)),
            None => return,
        },
    };
    let opened = Opened::new(token, options.revision(), form);
    s.cover_with_reader(window, Dialog::PersonaOptions(Box::new(opened)), Some(back));
}

// --- Sample ---

fn choice(id: &str, title: &str) -> Choice {
    Choice {
        id: id.into(),
        message_tool: None,
        title: title.into(),
    }
}

/// Answer length, the sample option.
pub(crate) fn answer_length() -> OptionDef {
    OptionDef {
        default: "brief".into(),
        id: "length".into(),
        title: "Answer length".into(),
        values: vec![choice("brief", "Brief"), choice("detailed", "Detailed")],
    }
}

/// The form filled in with Answer length.
fn drawn_form() -> Form {
    let option = answer_length();
    let mut form = Form::new();
    form.set_title(&option.title);
    form.set_id(&option.id);
    for (at, value) in option.values.iter().enumerate() {
        form.set_choice_title(at, &value.title);
        form.set_choice_id(at, &value.id);
    }
    form
}

/// The editor on top of the first window, for a scene.
fn scene_editor(s: &mut App) -> Option<&mut Editor> {
    match s.windows.get_mut(s.windows.first_id()).dialog.as_mut() {
        Some(Dialog::PersonaEditor(opened)) => Some(&mut **opened),
        _ => None,
    }
}

/// The Add option dialog over the editor on top of the first window, filled in.
pub(crate) fn option_edit_scene(s: &mut App) {
    let window = s.windows.first_id();
    let Some(token) = scene_editor(s).map(|editor| editor.token()) else {
        return;
    };
    open(s, window, token, None);
    if let Some(dialog) = dialog_mut(s, window, token) {
        *dialog = Opened::new(token, dialog.revision, drawn_form());
    }
}

/// The editor's options with Answer length defined and a preview saying the
/// instructions don't read it.
pub(crate) fn unused_scene(s: &mut App) {
    let Some(editor) = scene_editor(s) else {
        return;
    };
    if let Ok(id) = editor.options.apply(&drawn_form()) {
        editor.options.set_usage(Some(Usage::new([], [id])));
    }
}

/// The editor's options for an edit built on Fonso base, with none of its own
/// and the base's Replies option.
pub(crate) fn inherited_scene(s: &mut App) {
    let Some(editor) = scene_editor(s) else {
        return;
    };
    let start = Start::Edit {
        slot: crate::panes::catalog::persona_scenes::reviewer(),
        title: "Reviewer".into(),
    };
    let mut options = Options::new(&start);
    options.load(&Body {
        capabilities: vec![],
        extends: Some(alfonso_base()),
        flows: vec![],
        options: vec![],
        prompt: "prompt.md".into(),
        skills: vec![],
        unshown: Default::default(),
    });
    options.set_inherited(Some(Inherited::new(
        alfonso_base(),
        vec![BaseOption {
            id: "reply_style".into(),
            title: "Replies".into(),
            choices: vec![
                "Answers while working".into(),
                "Answers at the end of the turn".into(),
            ],
            default: "Answers while working".into(),
            from: Origin::parse("@cortexkit/persona-base"),
        }],
    )));
    editor.options = options;
}
