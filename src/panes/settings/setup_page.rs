//! Settings' Setup page: running CortexKit's setup again on this computer,
//! choosing the parts it runs, and what an earlier setup left undone. Each
//! button opens the setup sheet; starting setup is a press the input gate
//! admits.

use alfonso_core::panes::settings::{
    COMPUTER_ADDED, FINISH_SETUP, SETUP_CAPTION, SETUP_ENTRIES, SETUP_ROWS, UNFINISHED,
    finish_entry,
};
use alfonso_core::setup::inputs::Entry;
use alfonso_core::stack::Unfinished;
use rune::{El, col, row};

use super::toolbar::styled;
use super::{Edge, frame, line};
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S2, S4, S8, S10, S16, S24, UPDATES_SECTION};
use crate::ui::{MEDIUM, REGULAR};

/// The button under what an earlier setup left undone.
pub(crate) const FINISH: &str = "settings-setup-finish";
pub(crate) const CONTINUE_ADDED: &str = "settings-setup-continue-added";

/// The key of the button that starts setup from `entry`.
pub(crate) fn button_key(entry: Entry) -> &'static str {
    match entry {
        Entry::Choose => "settings-setup-choose",
        // Only Alfonso Setup installs Alfonso itself, so no row here does.
        Entry::RunAgain | Entry::Alfonso => "settings-setup-run-again",
        Entry::OperatorPrompt => "settings-setup-operator-prompt",
    }
}

pub(super) fn page(s: &InWindow, pane: u64, width: f32) -> El {
    let p = &s.palette;
    let (across, down) = super::row_room(pane);
    let rows = SETUP_ROWS.iter().zip(SETUP_ENTRIES).enumerate().map(
        |(i, ((name, about, button), entry))| {
            let words = words(s, name, about).shrink().grow(1.);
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
                content.w_full().min_w(0.).px(across).py(down),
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
        .children(unfinished(s, (across, down), width))
        .child(col().w_full().min_w(0.).pt(S24).children(rows))
}

/// A row's name, and what it says about it.
fn words(s: &InWindow, name: &str, about: &str) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .gap(S2)
        .child(line(name, 14., MEDIUM, p.ink).min_w(0.).wrap_anywhere())
        .child(line(about, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere())
}

fn finish(s: &App) -> Option<Entry> {
    finish_entry(&s.data.unfinished, crate::ui::setup_offer::can_offer(s))
}

/// What an earlier setup left undone, while there is anything, with the way
/// back into setup when setup takes any of it up. With nothing to list the
/// page says nothing: `ck` may not have been able to say. A row has `across`
/// and `down` around its words, as every row of Settings.
fn unfinished(s: &InWindow, (across, down): (f32, f32), width: f32) -> Option<El> {
    let p = &s.palette;
    let rows: &[Unfinished] = &s.data.unfinished;
    let action = finish(s).map(|entry| {
        let (key, label) = if entry == Entry::OperatorPrompt {
            (button_key(entry), "Set up “Verify it’s you”…")
        } else {
            (FINISH, FINISH_SETUP)
        };
        row().w_full().child(crate::ui::pressable(
            super::fields::command(p, label, Weight::Plain, Size::Compact, true).key(key),
            move |s, tx| {
                // Never turn a press on the single check into a full install.
                if finish(s) == Some(entry) && !tx.key_repeat() {
                    crate::dialog::setup::start(s, entry, key, tx);
                }
            },
        ))
    });
    (!rows.is_empty()).then(|| {
        col()
            .w_full()
            .min_w(0.)
            .pt(S24)
            .gap(S8)
            .child(
                styled(UNFINISHED, UPDATES_SECTION, p.ink)
                    .role("heading")
                    .label(UNFINISHED)
                    .min_w(0.),
            )
            .child(
                col()
                    .role("list")
                    .label(UNFINISHED)
                    .w_full()
                    .min_w(0.)
                    .children(rows.iter().enumerate().map(|(at, row)| {
                        let words = words(s, &row.name, &row.text)
                            .role("listitem")
                            .label(format!("{}. {}", row.name, row.text));
                        let content = if row.component == COMPUTER_ADDED {
                            let button = crate::ui::pressable(
                                super::fields::command(
                                    p,
                                    crate::dialog::setup::CONTINUE_ADDED,
                                    Weight::Plain,
                                    Size::Compact,
                                    true,
                                )
                                .key(format!("{CONTINUE_ADDED}-{at}")),
                                |s, tx| {
                                    if s.data
                                        .unfinished
                                        .iter()
                                        .any(|row| row.component == COMPUTER_ADDED)
                                    {
                                        crate::dialog::setup::open_added_computer(s, tx);
                                    }
                                },
                            );
                            if width < 500. {
                                col().gap(S10).child(words).child(button)
                            } else {
                                rune::row()
                                    .center_y()
                                    .gap(S16)
                                    .child(words.grow(1.).shrink())
                                    .child(button)
                            }
                        } else {
                            words
                        };
                        frame(
                            content.w_full().px(across).py(down),
                            Edge::at(at, rows.len()),
                            p,
                        )
                    })),
            )
            .children(action)
    })
}
