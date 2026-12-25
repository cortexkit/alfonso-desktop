//! The search at the top of the sign-ins and keys tab, with words typed in
//! it: one search that finds some rows, and one that finds none.

use rune::TextEdit;

use super::{Preview, show};
use crate::state::App;

/// The rest scene's rows searched for "API key": only the keys' rows stay,
/// under the groups they belong to.
pub(super) fn found(s: &mut App) {
    show(s, Preview::Rest);
    s.panes.sign_ins.search = TextEdit::new("API key");
}

/// A search no row holds, which says so in place of the groups.
pub(super) fn nothing(s: &mut App) {
    show(s, Preview::Rest);
    s.panes.sign_ins.search = TextEdit::new("Voyage");
}
