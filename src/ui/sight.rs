//! Brings into sight what asks the person something. A question opens in
//! place, under the row whose button was pressed, and near the lower edge of
//! a scrolling page all of it would come to stand below that edge: the button
//! turns grey and nothing seems to happen.

use rune::{El, Tx};

/// What stays clear between a question and the page's edges, where the page
/// fades its content out.
pub(crate) const MARGIN: f32 = 18.;

/// `page`, a scrolling element that questions open in, leaving [`MARGIN`]
/// free around whatever is brought into sight there.
pub(crate) fn scroller(page: El) -> El {
    page.scroll_margin(MARGIN)
}

/// Scrolls the element keyed `page` just as far as it takes to show all of
/// the one keyed `question` inside it, which may open with this very change.
/// Where it is in sight already, nothing moves.
pub(crate) fn show(tx: &mut Tx, page: impl Into<String>, question: impl Into<String>) {
    tx.scroll_into_view_in(page, question);
}
