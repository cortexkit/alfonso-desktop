//! The editor a text field's edit handler hands Rune once the field has
//! gone.
//!
//! Rune keeps asking a field's edit handler for its editor after the press
//! that took the field away: as the keyboard leaves the field it finishes
//! what an input method was composing there and tells the editor it has
//! lost the keyboard. By then the dialog or pane that held the editor may
//! have closed, or let the editor go, and the handler's lookup finds
//! nothing. A handler asks [`App::editor_or_spare`] instead of expecting
//! its editor to be there, so the app goes on writing into a throwaway
//! editor that nothing reads.

use rune::TextEdit;

use super::App;

impl App {
    /// The editor `find` looks up for a text field's edit handler, or, when
    /// `find` finds none because the field has gone, an empty throwaway
    /// editor that nothing reads.
    pub(crate) fn editor_or_spare(
        &mut self,
        find: impl Fn(&mut App) -> Option<&mut TextEdit>,
    ) -> &mut TextEdit {
        // Looked up twice: handing back the first lookup's editor on one
        // branch would keep the whole app borrowed on the other, which the
        // borrow checker refuses.
        if find(self).is_some() {
            return find(self).expect("the editor found a moment ago is still held");
        }
        // Emptied on each use, so nothing one gone field left in it (a
        // composition, a selection) reaches the next.
        self.spare_editor = TextEdit::default();
        &mut self.spare_editor
    }
}
