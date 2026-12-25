//! The quiet lines under the list of computers about one that isn't in it:
//! the commands that bring it into the account, each with a Copy.

use alfonso_core::panes::computers::{self as rules, desktop::COPY_FEEDBACK};
use rune::{El, col, row, text};

use super::list::quiet_copy;
use super::pairing::{COPIED, command_line, copy, is_copied};
use crate::state::InWindow;
use crate::ui::scale::{S4, S6, S8, TEXT};

/// The lines, `centred` where they stand alone in the page.
pub(super) fn line_of(s: &InWindow, pane: u64, centred: bool) -> El {
    let p = &s.palette;
    let words = |words: &'static str| text(words).font(TEXT).color(p.ink_3).min_w(0.).shrink();
    let lines = rules::MISSING.map(|(before, command, after)| {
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
        let line = row()
            .min_w(0.)
            .center_y()
            .flex_wrap()
            .gap(S6)
            .child(words(before))
            .child(command_line(s, command.into(), p))
            .children((!after.is_empty()).then(|| words(after)))
            .child(copy);
        if centred { line.justify_center() } else { line }
    });
    let block = col()
        .key(format!("computers-{pane}-missing"))
        .w_full()
        .min_w(0.)
        .gap(S6)
        .children(lines);
    if centred {
        block.items_center().py(S8)
    } else {
        block.px(S4).py(S4)
    }
}

/// `content` with `lines` in the middle of the page that is left under it.
pub(super) fn in_the_middle(pane: u64, content: El, lines: El) -> El {
    let height = crate::panes::room(pane).map_or(0., |[_, height]| {
        (height - alfonso_core::views::PANE_HEADER).max(0.)
    });
    col()
        .w_full()
        .min_w(0.)
        .min_h(height)
        .child(content)
        .child(col().w_full().grow(1.).center().child(lines))
}
