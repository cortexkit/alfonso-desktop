//! The row of a computer whose removal from the backup isn't finished: its
//! button on the Computers card, and what the press came to under the row.

use alfonso_core::panes::backup::{ComputerRow, WAITING_FOR_CHECK, removal as rules};
use alfonso_core::wire::backup as wire;
use rune::{El, Tx, text};

use super::{cannot_ask, draw, setup};
use alfonso_desktop::panes::stops::Stop;
use alfonso_desktop::source::backup as source;
use alfonso_desktop::state::App;
use alfonso_desktop::ui::action::{Size, Weight};
use alfonso_desktop::ui::scale::BODY;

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
            alfonso_desktop::ui::computer_spoken(s, &computer.name)
        ))
        .key(control(pane, computer))
        .test_id("button:finish-removal"),
    )
}

/// The key of the row's button.
fn control(pane: u64, computer: &ComputerRow) -> String {
    format!("backup-{pane}-finish-removal-{}", computer.id)
}

/// The press on this row's button, once there was one.
fn finishing<'a>(s: &'a App, computer: &ComputerRow) -> Option<&'a source::Finishing> {
    let finishing = s.data.backup.removal.as_ref()?;
    (computer.finish_removal && finishing.computer == computer.id).then_some(finishing)
}

/// Under the row: that the press waits for the check, or why nothing changed.
pub(super) fn note(s: &App, pane: u64, computer: &ComputerRow) -> Option<El> {
    let p = &s.palette;
    let finishing = finishing(s, computer)?;
    let (words, ink) = match finishing.said.as_deref() {
        _ if finishing.out => (WAITING_FOR_CHECK, p.ink_3),
        Some(words) => (words, p.danger),
        None => return None,
    };
    let couldnt = finishing.cannot_ask;
    let control = control(pane, computer);
    Some(cannot_ask::refusal(s, &control, words, couldnt, |words| {
        text(words.to_owned())
            .font(BODY)
            .color(ink)
            .w_full()
            .min_w(0.)
            .wrap()
            .role("status")
    }))
}

/// Tab's stops in the Computers card: the button of each row that has one, and
/// the Set up… under it.
pub(super) fn stops(s: &App, pane: u64) -> Vec<Stop> {
    let rows = setup::computer_rows(s);
    let rows = rows.iter().filter(|(row, _)| row.finish_removal);
    let keys = rows.flat_map(|(row, _)| {
        let control = control(pane, row);
        let couldnt = finishing(s, row).is_some_and(|finishing| finishing.cannot_ask);
        let set_up = cannot_ask::shown(s, &control, couldnt);
        [(!source::finishing(s)).then_some(control), set_up]
    });
    keys.flatten().map(Stop::new).collect()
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
