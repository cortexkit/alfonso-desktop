//! The notice above all others while the Credential Vault keeps groups of keys
//! from routing, also when plans work without them: their models are missing
//! from everything the page shows, and nothing else on it says why. Its words
//! and its button are the ones that an empty list of models has
//! ([`crate::ui::keys_withheld`]).

use alfonso_core::panes::keys_withheld as rules;
use alfonso_core::wire::routing_page::Page;
use rune::{El, col, row};

use super::tasks::NOTICE_WORDS_MIN;
use super::{STRONG, part_key, wrapping};
use crate::state::InWindow;
use crate::ui::action::Size;
use crate::ui::keys_withheld::{self, Parts, Place};
use crate::ui::scale::{RADIUS_PANEL, S8, S12, S16};

/// None while routing may see every key, and for an older routing, whose page
/// doesn't say whether keys are withheld.
pub(super) fn notice(s: &InWindow, pane: u64, page: &Page) -> Option<El> {
    if page.keys_withheld.is_empty() {
        return None;
    }
    let p = &s.palette;
    let button = part_key(pane, "allow-keys");
    let place = Place {
        key: &button,
        size: Size::Form,
        tab: None,
    };
    let Parts {
        button,
        line,
        set_up,
    } = keys_withheld::parts(s, place, &page.keys_withheld);
    let said = col()
        .w(0.)
        .grow(1.)
        .shrink()
        .min_w(NOTICE_WORDS_MIN)
        .gap(S8)
        .child(wrapping(rules::here(&page.keys_withheld), STRONG, p.ask_ink).role("status"))
        .children(line)
        .children(set_up);
    Some(
        row()
            .key(part_key(pane, "keys-withheld"))
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .flex_wrap()
            .px(S16)
            .py(S12)
            .radius(RADIUS_PANEL)
            .fill(p.ask_wash)
            .border(1., p.ask_rule)
            .border_layout()
            .child(said)
            .children(button),
    )
}
