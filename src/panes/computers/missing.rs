//! The quiet lines under the list of computers about one that isn't in it:
//! the commands that bring it into the account, each with a Copy.

use alfonso_core::panes::computers::{self as rules, desktop::COPY_FEEDBACK};
use rune::{El, col, row, text};

use super::list::quiet_copy;
use super::pairing::{COPIED, command_line, copy, is_copied};
use crate::state::InWindow;
use crate::ui::scale::{S4, S6, TEXT};

/// The lines. They stand right under the list, also under one that is empty.
pub(super) fn line_of(s: &InWindow, pane: u64, add_computer: bool) -> El {
    let p = &s.palette;
    let words = |words: &'static str| text(words).font(TEXT).color(p.ink_3).min_w(0.).shrink();
    let add = [(
        "On the new computer, open Alfonso Setup or run",
        "ck setup",
        ". It shows the 12 digits.",
    )];
    let hints = if add_computer {
        &add[..]
    } else {
        &rules::MISSING[..]
    };
    let lines = hints.iter().copied().map(|(before, command, after)| {
        let place = format!("missing/{command}");
        let (label, spoken) = if is_copied(s, pane, &place) {
            (COPIED, COPIED.to_owned())
        } else {
            ("Copy", format!("Copy {command}"))
        };
        let key = format!("computers-{pane}-copy-{place}");
        let copy = quiet_copy(key, label, spoken, p, move |s, tx| {
            let lasts = Some(COPY_FEEDBACK.as_secs_f64());
            copy(s, pane, command.into(), place.clone(), lasts, tx);
        });
        let command = command_line(s, command.into(), p);
        let command = if add_computer {
            row()
                .min_w(0.)
                .center_y()
                .child(command)
                .child(words(after))
        } else {
            command
        };
        row()
            .min_w(0.)
            .center_y()
            .flex_wrap()
            .gap(S6)
            .child(words(before))
            .child(command)
            .children((!add_computer && !after.is_empty()).then(|| words(after)))
            .child(copy)
    });
    col()
        .key(format!("computers-{pane}-missing"))
        .w_full()
        .min_w(0.)
        .gap(S6)
        .children(lines)
        .py(S4)
}
