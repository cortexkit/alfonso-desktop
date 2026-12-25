//! Settings' Setup page: running CortexKit's setup again on this computer,
//! and choosing the parts it runs. Each row opens the setup sheet; starting
//! setup is a press the input gate admits.

use alfonso_core::panes::settings::{SETUP_CAPTION, SETUP_ENTRIES, SETUP_ROWS};
use alfonso_core::setup::inputs::Entry;
use rune::{El, col, row};

use super::{Edge, frame, line};
use crate::state::InWindow;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S2, S4, S10, S12, S16, S24};
use crate::ui::{MEDIUM, REGULAR};

/// The key of the button that starts setup from `entry`.
pub(crate) fn button_key(entry: Entry) -> &'static str {
    match entry {
        Entry::Choose => "settings-setup-choose",
        // Only Alfonso Setup installs Alfonso itself, so no row here does.
        Entry::RunAgain | Entry::Alfonso => "settings-setup-run-again",
    }
}

pub(super) fn page(s: &InWindow, _pane: u64, width: f32) -> El {
    let p = &s.palette;
    let rows = SETUP_ROWS.iter().zip(SETUP_ENTRIES).enumerate().map(
        |(i, ((name, about, button), entry))| {
            let words = col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S2)
                .child(line(*name, 14., MEDIUM, p.ink).min_w(0.).wrap_anywhere())
                .child(line(*about, 12., REGULAR, p.ink_3).min_w(0.).wrap());
            let key = button_key(entry);
            let control = crate::ui::pressable(
                super::fields::command(p, button, Weight::Plain, Size::Compact, true).key(key),
                move |s, tx| crate::dialog::setup::start(s, entry, key, tx),
            );
            let content = if width < 500. {
                col().gap(S10).child(words).child(control)
            } else {
                row().center_y().gap(S16).child(words).child(control)
            };
            frame(
                content.w_full().min_w(0.).px(S12).py(S12),
                Edge::at(i, SETUP_ROWS.len()),
                p,
            )
        },
    );
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            line(SETUP_CAPTION, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(col().w_full().min_w(0.).pt(S24).children(rows))
}
