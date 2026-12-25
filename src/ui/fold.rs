//! The head of a fold: words and a chevron that open and close what stands
//! under them.

use rune::{Cursor, El, row, text};

use super::icon;
use super::scale::{S4, TITLE};
use crate::icons;
use crate::palette::Palette;

/// The head's face. The caller gives it its key and what a press does.
pub(crate) fn fold_head(p: &Palette, words: &str, open: bool) -> El {
    row()
        .role("button")
        .label(words)
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .gap(S4)
        .center_y()
        .child(
            text(words)
                .font(TITLE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                14.,
                p.ink_3,
            )
            .a11y_hidden(),
        )
}
