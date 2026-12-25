//! A list's note, drawn by the production dialog: the line Agents and
//! Projects adds under the question of a plugin's list of Fonsos.

use super::*;
use crate::panes::catalog::review_scenes::{self as scenes, Look};

#[test]
fn a_lists_note_is_drawn_under_its_question() {
    for size in WIDTHS {
        let rt = showing(size, |s| scenes::recorded(s, Look::PluginPicksNote));
        assert!(
            in_dialog(&rt, "Give more Fonsos access to Linear?"),
            "{size:?}: {:?}",
            lines(&rt)
        );
        let note = control(&rt, "catalog-fonso-note").expect("the note is drawn");
        assert_eq!(
            note.text.as_deref(),
            Some("Fonsos that already use it keep their access."),
            "{size:?}"
        );
        // Directly under the question, above the search field.
        let question = top_of(&rt, "Give more Fonsos access to Linear?").unwrap();
        let search = rect_of(&rt, "catalog-filter-fonsos").expect("the search field");
        let under = rect_of(&rt, "catalog-fonso-note").unwrap();
        assert!(question < under[1] && under[1] < search[1], "{size:?}");
    }
}
