//! The card at the top of the page while another computer uses this one's
//! identity. The words are core's (`panes::computers::identity`). Its Copy
//! only puts the command on the clipboard: the person runs it on the computer
//! they want to stop using, which may be this one or the other.

use alfonso_core::panes::computers::identity as rules;
use rune::{El, Tx};

use super::main_computer::words;
use super::pairing::{command_with_copy, copy};
use super::{cursor, sheet};
use crate::state::{App, InWindow};
use crate::ui::scale::{PLAN_INSET, QUESTION, S10, S16, TITLE};

pub(crate) mod scenes;

/// The cursor's stop on the card's Copy, and what names this showing of the
/// command for it.
const STOP: &str = "identity/copy";

pub(super) fn stop(s: &App) -> Option<&'static str> {
    rules::shows(&s.data.computers).then_some(STOP)
}

fn command_key(pane: u64) -> String {
    format!("computers-{pane}-identity-command")
}

/// The control the cursor's stop `stop` stands on, for bringing it in sight.
pub(super) fn stop_key(pane: u64, stop: &str) -> Option<String> {
    (stop == STOP).then(|| command_key(pane))
}

/// Enter on the cursor's stop `stop` copies the command. False when the card
/// has no such stop now.
pub(super) fn press_stop(s: &mut App, pane: u64, stop: &str, tx: &mut Tx) -> bool {
    if self::stop(s) != Some(stop) {
        return false;
    }
    if !tx.key_repeat() {
        copy(s, pane, rules::COMMAND.into(), STOP.into(), None, tx);
    }
    true
}

pub(super) fn draw(s: &InWindow, pane: u64) -> Option<El> {
    stop(s)?;
    let p = &s.palette;
    let reached = cursor(s, s.id(), pane) == Some(STOP);
    let command = command_with_copy(s, pane, rules::COMMAND.into(), STOP.into(), None)
        .key(command_key(pane))
        .focus_selected(reached);
    let command = if reached && crate::panes::shows_ring(s, pane) {
        command.border(1., p.picked_rule_strong).border_layout()
    } else {
        command
    };
    Some(
        sheet(false, p)
            .key(format!("computers-{pane}-identity"))
            .gap(S10)
            .px(S16)
            .py(PLAN_INSET)
            .role("group")
            .label(rules::TITLE)
            .child(words(rules::TITLE, TITLE, p.ink))
            .child(words(rules::WORDS, QUESTION, p.ink_2))
            .child(command)
            .child(words(rules::KEEPS, QUESTION, p.ink_2)),
    )
}
