//! What a Catalog installation's result asks once it is saved: the rows of
//! the services whose saved sign-in may lack the plugin's permissions, drawn
//! as the review's Connect section draws a row, each with the part that adds
//! them ([`super::super::add_permission`]). Core decides which rows there
//! are (`alfonso_core::panes::catalog::review::after_install`).

use alfonso_core::connect::{self, End, Need, Row};
use alfonso_core::panes::catalog::review::Opened;
use alfonso_core::panes::catalog::review::after_install::{self as rules, Step};
use rune::El;

use super::super::add_permission::{self, Button, Part};
use super::{Look, button_key, noted_section};
use crate::dialog::Dialog;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};

/// What the window's dialog, an installation's saved result, says for
/// `need`'s row. None in any other dialog.
pub(super) fn step(s: &App, window: WindowId, need: &Need) -> Option<Step> {
    match &*s.windows.get(window).dialog {
        Some(Dialog::CatalogReview(opened)) => {
            rules::step(&opened.dialog, need, &s.panes.sign_ins.vault)
        }
        _ => None,
    }
}

/// The part at `row`, its controls at `tab` in the dialog's Tab order.
pub(super) fn part(s: &InWindow, row: &Row, step: &Step, tab: i32) -> Part {
    let need = row.need.clone();
    add_permission::part(
        s,
        &step.ask,
        Button {
            key: button_key(&need),
            weight: Weight::Plain,
            size: Size::Compact,
            tab: Some(tab),
        },
        move |s: &App, window| self::step(s, window, &need).map(|step| step.ask),
    )
}

/// The rows of `dialog`'s installation, with whether each still waits for the
/// person. Empty until the vault answered for them.
fn asked(s: &App, dialog: &Opened) -> Vec<(Need, bool)> {
    let needs = rules::needs(dialog);
    if needs.is_empty() {
        return Vec::new();
    }
    let state = &s.panes.sign_ins;
    connect::section(&needs, &state.connect.describe, &state.vault)
        .rows
        .into_iter()
        // A service the vault calls not connected has a first sign-in to
        // offer, which the review had already.
        .filter(|row| matches!(row.end, End::Connected | End::Waiting))
        .filter_map(|row| {
            let step = rules::step(dialog, &row.need, &state.vault)?;
            Some((row.need, !step.phase.is_done()))
        })
        .collect()
}

/// Whether the result still waits for the person, so leaving it is Not now
/// rather than Done.
pub(crate) fn waits(s: &App, dialog: &Opened) -> bool {
    asked(s, dialog).iter().any(|(_, waits)| *waits)
}

/// The rows under `dialog`'s saved installation. None where the installation
/// is all there is.
pub(crate) fn section(s: &InWindow, dialog: &Opened, tab: i32) -> Option<El> {
    let needs: Vec<Need> = asked(s, dialog).into_iter().map(|(need, _)| need).collect();
    (!needs.is_empty()).then(|| noted_section(s, &needs, tab, Look::Review, false))
}
