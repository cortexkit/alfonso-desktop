//! What the app says while macOS refuses this computer's Connected Devices
//! service the local network: a line under this computer's row here, and a row
//! of Settings' Computer permissions page. Both take the sentence and the
//! button from this file; the words are core's
//! (`computer_permissions::local_network`).
//!
//! The button only opens System Settings. It writes nothing, so its press
//! doesn't go through the input gate.

use alfonso_core::computer_permissions::{OPEN_SETTINGS, local_network as words};
use alfonso_core::permission_card::LOCAL_NETWORK;
use alfonso_core::wire::computers::Inventory;
use rune::{El, Span, Tx, col, row, text};

use super::list;
use crate::palette::Palette;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S6, S8, S12, TOOL_DESCRIPTION};
use crate::ui::{SEMIBOLD, key_cap, pressable};

pub(super) mod scenes;

/// Whether there is something to say: macOS refuses the local network, as
/// Callosum last told this app of this computer.
pub(crate) fn refused(s: &App) -> bool {
    told(s).is_some()
}

/// What Callosum last told of this computer, if that is a refusal.
fn told(s: &App) -> Option<&Inventory> {
    let inventory = s.data.computers.inventory.as_ref();
    inventory.filter(|inventory| inventory.local_network_refused)
}

/// Whether the Computers page has a row to put the line under: it has none
/// for this computer until Callosum gives its pairing id.
fn has_row(s: &App) -> bool {
    told(s).is_some_and(|inventory| inventory.fingerprint.is_some())
}

/// Adds the button's key to the Computers page's keys in the status bar while
/// the page has the line: right after Enter, since keys that find no room at
/// the bar's end aren't shown. While this computer's name is being typed the
/// letters go into the field, and `keys` has no Enter then.
pub(crate) fn add_hint(s: &App, keys: &mut Vec<alfonso_core::pane_keys::Hint>) {
    if has_row(s)
        && let Some(enter) = keys.iter().position(|(key, _)| *key == "Enter")
    {
        keys.insert(enter + 1, (words::KEY, OPEN_SETTINGS));
    }
}

/// Presses the button by its letter, wherever the page's cursor is: there is
/// one such button at most.
pub(super) fn key(s: &mut App, key: &str, tx: &Tx) -> bool {
    if key != words::KEY || !has_row(s) {
        return false;
    }
    if !tx.key_repeat() {
        open(s);
    }
    true
}

fn open(s: &mut App) {
    crate::permission_card::open_without_card(LOCAL_NETWORK, s);
}

/// The key of the button under this computer's row.
pub(super) fn button_key(pane: u64) -> String {
    format!("computers-{pane}-local-network")
}

/// The line under the head of this computer's row, which stays there whether
/// the row is open or closed: among the facts of a closed row nobody would
/// see it.
pub(super) fn line(s: &App, pane: u64) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .pl(list::DETAIL_INSET)
        .pr(list::INSET)
        .pb(S12)
        .child(sentence(s))
        .child(
            row()
                .min_w(0.)
                .gap(S6)
                .center_y()
                .child(button(p, button_key(pane)))
                .child(key_cap(words::KEY, p)),
        )
}

/// The sentence in quiet words, since nothing is broken, with the program's
/// name heavier than the rest.
pub(crate) fn sentence(s: &App) -> El {
    let name = told(s).and_then(|inventory| inventory.local_network_name.as_deref());
    let words = words::sentence(name);
    let program = words::program(name);
    // The program name can also occur earlier, in the name of the service.
    let span = words
        .rfind(&format!("Turn on {program} in System Settings"))
        .map(|start| start + "Turn on ".len())
        .map(|start| Span::new(start, start + program.len()).weight(SEMIBOLD));
    text(words)
        .font(TOOL_DESCRIPTION)
        .color(s.palette.ink_3)
        .spans(span.into_iter().collect::<Vec<_>>())
        .min_w(0.)
        .wrap_anywhere()
}

/// Opens System Settings where the person turns the program on.
pub(crate) fn button(p: &Palette, key: String) -> El {
    let face = action::button(p, OPEN_SETTINGS, Weight::Plain, Size::Compact, true)
        .focus_on_press()
        .min_w(0.)
        .shrink()
        .key(key)
        // Settings has the same button for each permission.
        .label(format!("{OPEN_SETTINGS}, {}", words::LIST));
    pressable(face, |s, _| open(s))
}

/// Stands in for Callosum's word on this computer, in a scene or a test.
pub(crate) fn stand_in(s: &mut App, refused: bool) {
    s.data
        .computers
        .inventory
        .get_or_insert_with(|| Inventory {
            fingerprint: None,
            name: None,
            devices: Vec::new(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        })
        .local_network_refused = refused;
}
