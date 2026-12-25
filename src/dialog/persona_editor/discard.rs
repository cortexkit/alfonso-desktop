//! The question that covers a changed persona editor without rebuilding its
//! text fields, or sending or saving anything.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::discard::words;
use rune::Tx;

use crate::dialog::{Dialog, Foot, Frame, Weight, close_now, form_button, question_frame};
use crate::state::{App, WindowId};

pub(super) const KEEP: &str = "persona-discard-keep";
pub(super) const DISCARD: &str = "persona-discard-discard";

pub struct Question {
    opening: OpeningToken,
    title: &'static str,
    detail: &'static str,
}

impl Question {
    pub(in crate::dialog) fn draw(&self, s: &App) -> Frame {
        let mut foot = Foot::new([]);
        foot.cancel = true;
        foot.actions = vec![
            form_button(s, KEEP, "Keep editing", Weight::Plain, close_now)
                .bind(|button| button.autofocus()),
            form_button(s, DISCARD, "Discard", Weight::Danger, discard),
        ];
        question_frame(s, self.title, self.detail, foot, false)
    }
}

/// A read may still fill a copy's source, but that is not a change the
/// person made. A save or publish step keeps its existing close behaviour.
pub(in crate::dialog) fn ask(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let focus = tx.focused().map(str::to_owned);
    if !show(s, window, focus) {
        return false;
    }
    tx.instant();
    true
}

pub(super) fn show(s: &mut App, window: WindowId, focus: Option<String>) -> bool {
    let Some(Dialog::PersonaEditor(editor)) = s.windows.get(window).dialog.as_ref() else {
        return false;
    };
    let computer = &editor.entry.computer;
    let owner = &s.data.persona_list.owner;
    let saving = !owner.is_free(computer) && owner.unresolved(computer).is_none();
    if saving
        || !editor.baseline.differs(
            &editor.draft,
            &editor.lists,
            &editor.options,
            &editor.instructions.rules,
        )
    {
        return false;
    }
    let (title, detail) = words(&editor.entry.start);
    let question = Question {
        opening: editor.token(),
        title,
        detail,
    };
    s.cover_with_reader(window, Dialog::PersonaDiscard(question), focus);
    true
}

fn discard(s: &mut App, tx: &mut Tx) {
    let window = s.windows.get(tx.window_key());
    if let Some(Dialog::PersonaDiscard(question)) = window.dialog.as_ref()
        && let Some((Dialog::PersonaEditor(editor), _)) = window.covered_dialogs.last()
        && editor.token() == question.opening
    {
        s.close_dialog(tx.window_key());
        close_now(s, tx);
    }
}
