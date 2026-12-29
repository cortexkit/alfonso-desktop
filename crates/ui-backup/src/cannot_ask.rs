//! The refusals that say this computer can't ask the person to verify it's
//! them. Each has Set up… under it, as on every other page, which opens the
//! setup that lets the computer ask. What was chosen or typed stands meanwhile,
//! and once the computer can ask the refusal goes, with nothing sent again.

use alfonso_desktop::area::Step;
use alfonso_desktop::panes::stops::Stop;
use alfonso_desktop::source::backup::{self as source, Writing};
use alfonso_desktop::state::App;
use alfonso_desktop::ui::setup_offer::{self, OfferedLine};
use rune::{El, Tx};

use super::{own, own_mut};

/// Ends the key of each Set up…, which begins with the key of the control that
/// was refused.
const SET_UP: &str = "-setup-operator-prompt";

/// The page's part once this computer can ask again.
pub const CAN_ASK_AGAIN: Step = Step {
    name: "backup::cannot_ask::put_away",
    run: put_away,
};

/// The key of the Set up… under a refusal of `control`.
fn key(control: &str) -> String {
    format!("{control}{SET_UP}")
}

/// The refusal `words` of a press on `control`, drawn by `say`. Where this
/// computer `couldnt` ask the person and the service can set that up, the
/// sentence that says so on every page stands in their place, over Set up….
pub(super) fn refusal(
    s: &App,
    control: &str,
    words: &str,
    couldnt: bool,
    say: impl FnOnce(&str) -> El,
) -> El {
    let line = if couldnt {
        setup_offer::unavailable(s, words)
    } else {
        OfferedLine::unchanged(words)
    };
    setup_offer::element(s, &key(control), &line, say)
}

/// [`refusal`] for what `writing` came to; none unless it was refused.
pub(super) fn written(
    s: &App,
    control: &str,
    writing: &Writing,
    say: impl FnOnce(&str) -> El,
) -> Option<El> {
    let words = writing.failure.as_deref()?;
    Some(refusal(s, control, words, writing.cannot_ask, say))
}

/// The key of the Set up… that [`refusal`] draws, if it draws one.
pub(super) fn shown(s: &App, control: &str, couldnt: bool) -> Option<String> {
    (couldnt && setup_offer::can_offer(s)).then(|| key(control))
}

/// The stop at that Set up… under `writing`.
pub(super) fn stop(s: &App, control: &str, writing: Option<&Writing>) -> Option<Stop> {
    let couldnt = writing.is_some_and(|writing| writing.cannot_ask);
    shown(s, control, couldnt).map(Stop::new)
}

/// Puts away every such refusal of the page. A keyboard on one's Set up… goes
/// to the control that was refused, which the person may press again.
fn put_away(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = source::put_away_cannot_ask(s);
    for window in s.windows.ids() {
        let export = own(s, window).export_problem.as_ref();
        if export.is_some_and(|writing| writing.cannot_ask) {
            own_mut(s, window).export_problem = None;
            changed = true;
        }
    }
    let refused = tx.focused().and_then(|key| key.strip_suffix(SET_UP));
    if changed && let Some(control) = refused.map(str::to_owned) {
        alfonso_desktop::ui::focus(tx, control);
    }
    changed
}
