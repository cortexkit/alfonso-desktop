use alfonso_core::panes::computers::called;
use alfonso_core::panes::permissions::unpaired::Entries;
use rune::{Cursor, El, row, text};

use crate::panes::computers::{desktop::pairable_in_account, open_list};
use crate::state::App;
use crate::ui::{
    pressable,
    scale::{S6, S8, TEXT},
};

#[cfg(test)]
tests_in! { panes: mod tests; }

const OPEN: &str = "Open Computers";

pub(super) fn has_computers(s: &App) -> bool {
    !pairable_in_account(s).is_empty()
}

pub(super) fn line(s: &App, pane: u64, entries: Entries) -> Option<El> {
    let names: Vec<_> = pairable_in_account(s)
        .iter()
        .map(|computer| called(&s.data.computers, &computer.fingerprint))
        .collect();
    let sentence = entries.missing(&names)?;
    let p = &s.palette;
    Some(
        row()
            .w_full()
            .max_w(super::COLUMN)
            .min_w(0.)
            .gap(S6)
            .pb(S8)
            .flex_wrap()
            .child(
                text(sentence)
                    .font(TEXT)
                    .color(p.ink_3)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(pressable(
                text(OPEN)
                    .key(format!("permission-unpaired-computers-{pane}"))
                    .font(TEXT)
                    .color(p.ink_2)
                    .role("link")
                    .label(OPEN)
                    .focusable(true)
                    .focus_on_press()
                    .cursor(Cursor::Pointer)
                    .hover_fill(p.sheet_2),
                open_list,
            )),
    )
}
