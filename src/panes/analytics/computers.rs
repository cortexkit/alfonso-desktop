//! The choice of computers belongs to the reports, not the window. Only
//! the keyboard focus belongs to a particular pane.

use alfonso_core::wire::analytics::computers::Computers;
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, row, text};

use super::{App, Tab};
use crate::ui::{self, scale::LABEL};

const CHOICES: [(Computers, &str); 2] = [
    (Computers::All, "All computers"),
    (Computers::This, "This computer"),
];

fn control(pane: u64, choice: Computers) -> String {
    format!("analytics-{pane}-computers-{choice:?}")
}

/// With no pane, measure the same labels and padding for the header's
/// time-zone note, without duplicating any controls or focus stops.
pub(super) fn switch(s: &App, pane: Option<u64>) -> El {
    let p = &s.palette;
    let mut group = ui::switch(p);
    if pane.is_some() {
        group = group.role("radiogroup").label("Spending figures for");
    }
    group.children(CHOICES.map(|(choice, words)| {
        let picked = choice == s.data.analytics.computers();
        let label = text(words)
            .font(LABEL)
            .color(if picked { p.ink } else { p.ink_2 })
            .nowrap()
            .a11y_hidden();
        let face = ui::switch_segment(row().child(label), picked, p);
        let Some(pane) = pane else { return face };
        face.key(control(pane, choice))
            .role("radio")
            .label(words)
            .checked(picked)
            .focusable(picked)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                choose(s, choice);
                // A click gives the keyboard to the pane, for its rows.
                // Return and Space keep it on the switch, for its arrows.
                if !tx.by_keys() {
                    ui::focus(tx, crate::holder::pane_key(pane));
                }
            })
    }))
}

fn choose(s: &mut App, choice: Computers) {
    if s.data.analytics.computers() != choice {
        s.data.analytics.set_computers(choice);
    }
}

/// Overview, Explore and Plans use the window's pane traversal. Visit
/// the selected radio once and, in Explore, the swap button after it.
pub(super) fn tab(s: &App, pane: u64, reverse: bool, tx: &mut Tx) -> bool {
    let body = crate::holder::pane_key(pane);
    let picked = control(pane, s.data.analytics.computers());
    if reverse && tx.focused() == Some(&crate::panes::damaged_doctor_key(pane)) {
        tx.scroll_into_view_in(super::scroll_key(pane), picked.clone());
        ui::focus(tx, picked);
        return true;
    }
    let swap = super::explore::swap_key(pane);
    let (from, to) = if s.data.analytics.tab == Tab::Explore
        && tx.focused() == Some(if reverse { &swap } else { &picked })
    {
        if reverse {
            (swap, picked)
        } else {
            (picked, swap)
        }
    } else if reverse {
        (picked, body)
    } else {
        (body, picked)
    };
    if tx.focused() != Some(&from) {
        return false;
    }
    if !reverse {
        tx.scroll_into_view_in(super::scroll_key(pane), to.clone());
    }
    ui::focus(tx, to);
    true
}

pub(super) fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || matches!(s.data.analytics.tab, Tab::Budgets | Tab::Scores) {
        return false;
    }
    let Some(focus) = tx.focused() else {
        return false;
    };
    if !CHOICES
        .iter()
        .any(|(choice, _)| focus == control(pane, *choice))
    {
        return false;
    }
    let choice = match &ev.key {
        Key::Left | Key::Home => Computers::All,
        Key::Right | Key::End => Computers::This,
        _ => return false,
    };
    choose(s, choice);
    ui::focus(tx, control(pane, choice));
    true
}
