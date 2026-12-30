//! The frame and keyboard ring of a card about this computer's own health.

use rune::El;

use super::{cursor, main_computer::words, sheet};
use crate::{
    state::InWindow,
    ui::scale::{PLAN_INSET, S10, S16, TITLE},
};

pub(super) fn stop_key(pane: u64, card: &str, stop: &str) -> Option<String> {
    let control = stop.strip_prefix(card)?.strip_prefix('/')?;
    Some(format!("computers-{pane}-{card}-{control}"))
}

pub(super) fn ring(s: &InWindow, pane: u64, card: &str, stop: &str, el: El) -> El {
    let reached = cursor(s, s.id(), pane) == Some(stop);
    let el = el
        .key(stop_key(pane, card, stop).unwrap())
        .focus_selected(reached);
    if reached && crate::panes::shows_ring(s, pane) {
        el.border(1., s.palette.picked_rule_strong).border_layout()
    } else {
        el
    }
}

pub(super) fn frame(
    s: &InWindow,
    pane: u64,
    card: &str,
    revision: u64,
    title: &str,
    body: El,
) -> El {
    let p = &s.palette;
    sheet(false, p)
        .key(format!("computers-{pane}-{card}"))
        .gap(S10)
        .px(S16)
        .py(PLAN_INSET)
        .role("group")
        .label(title)
        .child(words(title, TITLE, p.ink))
        .child(body.key(format!("{card}-{revision}")).min_w(0.))
}
