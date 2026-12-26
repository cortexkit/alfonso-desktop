//! The controls Tab stops at inside a pane before it goes on to the next one.
//! The window takes Tab before Rune does and goes from pane to pane with it,
//! so a pane whose buttons have no key of their own lists them here, in the
//! order it draws them. A pane's rows aren't among them: the arrows go through
//! those. The status bar names Tab for the controls only while there are any
//! that it doesn't name by a key of their own.

use rune::Tx;

use crate::state::{App, InWindow};
use crate::views::Component;

/// One control Tab stops at.
pub(crate) struct Stop {
    key: String,
    /// The row that holds the control in a list that builds only the rows near
    /// sight, and the element whose scrolling lists are searched for it. The
    /// list must come to the row before the control can take the keyboard.
    row: Option<(Option<String>, String)>,
    /// The status bar names the control by a key of its own.
    own_key: bool,
}

impl Stop {
    pub(crate) fn new(key: String) -> Self {
        Self {
            key,
            row: None,
            own_key: false,
        }
    }

    /// In row `row` of a list inside the element keyed `scope`.
    pub(crate) fn in_list(key: String, scope: String, row: String) -> Self {
        Self {
            key,
            row: Some((Some(scope), row)),
            own_key: false,
        }
    }

    /// In row `row`, whose key no other list in the window uses.
    pub(crate) fn in_row(key: String, row: String) -> Self {
        Self {
            key,
            row: Some((None, row)),
            own_key: false,
        }
    }

    pub(crate) fn with_own_key(self) -> Self {
        Self {
            own_key: true,
            ..self
        }
    }
}

/// Whether Tab stops at a control of the pane `pane`, shown as `component`,
/// that the status bar names it for.
pub(crate) fn any(s: &InWindow, component: Component, pane: u64) -> bool {
    of(s, component, pane).iter().any(|stop| !stop.own_key)
}

/// Tab in `pane`, backwards when `back`: moves through its controls. False
/// past either end and when there are none, so Tab goes on to the next pane.
pub(crate) fn tab_key(s: &App, component: Component, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let mut stops = of(&InWindow::new(s, tx.window_key()), component, pane);
    // A choice of several is one stop: the keyboard is on one of its parts.
    let at = stops
        .iter()
        .position(|stop| tx.focused() == Some(stop.key.as_str()) || tx.focus_within(&stop.key));
    let next = match at {
        Some(at) if back => at.checked_sub(1),
        Some(at) => Some(at + 1),
        None => (!back).then_some(0),
    };
    let Some(next) = next.filter(|next| *next < stops.len()) else {
        return false;
    };
    let Stop { key, row, .. } = stops.swap_remove(next);
    match row {
        Some((Some(scope), row)) => tx.scroll_into_view_in(scope, row),
        Some((None, row)) => tx.scroll_into_view(row),
        None => tx.scroll_into_view(key.clone()),
    }
    crate::ui::focus_when_shown(tx, key);
    true
}

fn of(s: &InWindow, component: Component, pane: u64) -> Vec<Stop> {
    match component {
        Component::RoomList | Component::Room | Component::RoomMembers => {
            super::room_posts::shared::stops::of(s, component, pane)
        }
        Component::Backup => super::backup::stops::of(s, pane),
        Component::StatusPage => super::status_page::stops(s, pane),
        Component::Fleet => super::fleet::archive_stops(s, pane),
        _ => Vec::new(),
    }
}
