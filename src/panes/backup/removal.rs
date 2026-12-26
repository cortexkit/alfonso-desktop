//! The row of a computer whose removal from the backup isn't finished: its
//! button on the Computers card, and what the press came to under the row.

use alfonso_core::panes::backup::{ComputerRow, WAITING_FOR_CHECK, removal as rules};
use alfonso_core::wire::backup as wire;
use rune::{El, Tx, text};

use super::draw;
use crate::source::backup as source;
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::BODY;

/// The row's button, for a computer whose removal is to be finished.
pub(super) fn button(s: &App, pane: u64, computer: &ComputerRow) -> Option<El> {
    if !computer.finish_removal {
        return None;
    }
    let id = computer.id.clone();
    Some(
        draw::command(
            s,
            rules::FINISH,
            Weight::Plain,
            Size::Compact,
            !source::finishing(s),
            move |s, tx| pressed(s, &id, tx),
        )
        .label(format!(
            "{} {}",
            rules::FINISH,
            crate::ui::computer_spoken(s, &computer.name)
        ))
        .key(format!("backup-{pane}-finish-removal-{}", computer.id))
        .test_id("button:finish-removal"),
    )
}

/// Under the row: that the press waits for the check, or why nothing changed.
pub(super) fn note(s: &App, computer: &ComputerRow) -> Option<El> {
    let p = &s.palette;
    let finishing = s
        .data
        .backup
        .removal
        .as_ref()
        .filter(|finishing| computer.finish_removal && finishing.computer == computer.id)?;
    let (words, ink) = match &finishing.said {
        _ if finishing.out => (WAITING_FOR_CHECK.to_owned(), p.ink_3),
        Some(words) => (words.clone(), p.danger),
        None => return None,
    };
    Some(
        text(words)
            .font(BODY)
            .color(ink)
            .w_full()
            .min_w(0.)
            .wrap()
            .role("status"),
    )
}

/// A press on the button of the computer `id`: once, if its row still asks for
/// it and the input gate lets the press through. engram then asks this
/// computer's check.
fn pressed(s: &mut App, id: &str, tx: &mut Tx) {
    let owed = s
        .data
        .backup
        .computers
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|computer| computer.computer == id && computer.key_change_owed);
    if !owed || source::finishing(s) || !source::can_call(s) {
        return;
    }
    let operation = wire::finish_removal_operation(id);
    if s.allows(super::FINISH_REMOVAL, &operation, tx) {
        source::finish_removal(s, id);
    }
}
