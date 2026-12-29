//! The editor's Instructions tab: the persona's instructions as one
//! template the person edits as text, with Insert value…, Insert
//! condition…, Preview… and Template inputs… around it ([`tab`], drawn by
//! `editor`), and the Insert condition dialog ([`condition`]) that wraps
//! the selected text in a condition on one of the author's options. The
//! rules of what may change, and the text Insert writes, are core's
//! (`alfonso_core::panes::persona_template::condition`).
//!
//! Every press acts only on the opening it was drawn for: a press that
//! reaches an editor opened again since, or a dialog whose instructions
//! moved on since it opened, changes nothing.

pub(in crate::dialog) mod condition;
mod editor;
#[cfg(test)]
tests_in! { persona: mod tests; }

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Start;
use alfonso_core::panes::persona_template::condition::{Instructions as Rules, persona_title};
use rune::TextEdit;

pub(in crate::dialog) use editor::caret_to;
pub(in crate::dialog) use editor::plain;
pub(crate) use editor::tab;

use super::Dialog;
use super::persona_editor::Opened as Editor;
use crate::state::{App, WindowId};

/// The instructions of one opening of the editor: what core holds of them
/// and the text field showing them.
pub(crate) struct Instructions {
    pub(in crate::dialog) rules: Rules,
    edit: TextEdit,
    /// The persona's title as the editor opened on it, for the preview's
    /// title while the draft doesn't know it.
    title: Option<String>,
}

impl Instructions {
    /// The instructions an opening on `start` begins with.
    pub(crate) fn new(start: &Start) -> Self {
        let rules = Rules::new(start);
        let edit = TextEdit::new(rules.text().unwrap_or_default());
        Self {
            rules,
            edit,
            title: persona_title(start).map(str::to_owned),
        }
    }

    /// Takes an edit's instructions from the prompt read of the version it
    /// edits, when they aren't known yet.
    pub(crate) fn load(&mut self, prompt: &str) {
        if self.rules.load(prompt) {
            self.edit = TextEdit::new(prompt);
        }
    }

    /// The text field's selection, as byte offsets into its text.
    pub(in crate::dialog) fn selection(&self) -> std::ops::Range<usize> {
        let (start, end) = self.edit.range();
        start..end
    }

    /// Takes `text` as the instructions, as the person would type it, with
    /// the bytes `selected` selected, for a scene.
    pub(in crate::dialog) fn type_for_scene(
        &mut self,
        text: &str,
        selected: std::ops::Range<usize>,
    ) {
        self.rules.set_text(text);
        self.edit = TextEdit::new(text);
        self.edit.set_selection(selected.start, selected.end);
    }
}

/// The key of control `control` of opening `token`'s Instructions tab.
fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-instructions-{}-{control}", token.0)
}

/// The key of the text field.
pub(super) fn field_key(token: OpeningToken) -> String {
    key(token, "text")
}

/// The key of the Insert condition… button.
fn condition_key(token: OpeningToken) -> String {
    key(token, "insert-condition")
}

/// The editor of opening `token` when it is the dialog open on top of
/// window `window`, as it is while its tab's controls hold the keyboard.
fn editor_on_top(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) if opened.token() == token => Some(opened),
        _ => None,
    }
}

// --- Sample ---

/// The sentence that depends on a choice in the sample.
const EXAMPLE: &str = "Include an example for each finding.";

/// Reviewer's sample instructions.
pub(crate) const REVIEWER_PROMPT: &str = "Review the proposed changes against the project guidelines.\n\
     Read the files you need. Do not edit them.\n\
     \n\
     Start with the most important finding. For each finding, name the file,\n\
     describe the effect and suggest a test. If you find no issues, say so.\n\
     \n\
     Include an example for each finding.";

/// The editor on top of the first window, or under the dialog over it,
/// for a scene.
fn scene_editor(s: &mut App) -> Option<&mut Editor> {
    let window = s.windows.get_mut(s.windows.first_id());
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&mut **opened),
            _ => None,
        })
}

/// The last sentence of the editor's instructions selected.
pub(crate) fn select_scene(s: &mut App) {
    let Some(editor) = scene_editor(s) else {
        return;
    };
    let instructions = &mut editor.instructions;
    if let Some(start) = instructions.edit.text.find(EXAMPLE) {
        instructions
            .edit
            .set_selection(start, start + EXAMPLE.len());
    }
}

/// Insert condition open over the editor on the selected last sentence, with
/// Answer length defined.
pub(crate) fn condition_scene(s: &mut App) {
    define_answer_length(s);
    select_scene(s);
    let window = s.windows.first_id();
    if let Some(token) = scene_editor(s).map(|editor| editor.token()) {
        condition::open_over(s, window, token);
    }
}

/// The last sentence wrapped in a condition on Answer length being Detailed, as
/// Insert leaves it.
pub(crate) fn inserted_scene(s: &mut App) {
    condition_scene(s);
    let window = s.windows.first_id();
    if let Some(token) = scene_editor(s).map(|editor| editor.token()) {
        condition::insert_for_scene(s, window, token);
    }
}

/// Answer length added to the editor's options.
fn define_answer_length(s: &mut App) {
    let Some(editor) = scene_editor(s) else {
        return;
    };
    let mut form = alfonso_core::panes::persona_template::options::Form::new();
    let option = super::persona_options::answer_length();
    form.set_title(&option.title);
    form.set_id(&option.id);
    for (at, value) in option.values.iter().enumerate() {
        form.set_choice_title(at, &value.title);
        form.set_choice_id(at, &value.id);
    }
    // The drawn option is new to the draft: a sample that already holds
    // it keeps the one it has.
    let _ = editor.options.apply(&form);
}
