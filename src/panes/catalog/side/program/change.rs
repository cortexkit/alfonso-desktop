//! The card on the page of a local server whose program changed, over
//! everything else the page says of how the server stands: the program that
//! was accepted and the one there is now, what else changed, and Accept the
//! change…. What it says is core's
//! (`alfonso_core::panes::catalog::add_server::stdio::side::change`).

use alfonso_core::panes::catalog::add_server::stdio::side::change::{
    ACCEPTED, Approval, Card, LINE, Program, RULES_END, TITLE as CARD_TITLE,
};
use alfonso_core::panes::catalog::mcp;
use rune::{El, Span, Tx, col, row, text};

use super::super::command;
use super::styled;
use crate::icons;
use crate::source::connections::add_server::stdio::side as source;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{CODE, LABEL, S2, S8, S10, S12, TEXT, TITLE, TOOL_CARD_RADIUS};

/// The rounding of a marked part, as in the app's other comparisons.
const MARK_RADIUS: f32 = 2.;

pub(crate) fn accept_key(pane: u64) -> String {
    format!("catalog-{pane}-program-accept")
}

/// The card, with `beside` after its button.
pub(super) fn draw(
    s: &InWindow,
    pane: u64,
    server: mcp::LocalServer<'_>,
    card: Card,
    beside: Option<El>,
) -> El {
    let p = &s.palette;
    let mut accept = command(
        p,
        card.accept.label,
        Weight::Primary,
        Size::Form,
        card.accept.enabled,
    );
    if let Some(approval) = source::shown(s).acceptance(server.row()) {
        let id = server.id().to_owned();
        accept = accept
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, &id, &approval, tx));
    }
    col()
        .key(format!("catalog-{pane}-program-changed"))
        .role("group")
        .label(CARD_TITLE)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S12)
        .py(S12)
        .radius(TOOL_CARD_RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S2)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(icon(&icons::SHIELD_ALERT, 14., p.warn).a11y_hidden())
                        .child(styled(CARD_TITLE, TITLE, p.ink).shrink()),
                )
                .child(styled(LINE, TEXT, p.ink_2)),
        )
        .children(card.programs.into_iter().map(|one| program(s, one)))
        .children(
            card.also
                .into_iter()
                .map(|words| styled(words, TEXT, p.ink_2)),
        )
        .children(card.said.map(|words| {
            styled(&words, TEXT, p.ink)
                .key("catalog-program-accept-said")
                .role("status")
        }))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .child(accept.key(accept_key(pane)).min_w(0.).shrink())
                .children(beside),
        )
        // Under the buttons, since it comes only once the rules are read, and
        // nothing may move away under the pointer.
        .children(card.rules_end.then(|| {
            styled(RULES_END, TEXT, p.ink_2)
                .key("catalog-program-accept-rules")
                .role("status")
        }))
}

/// One command line under its label. The parts that changed are marked as
/// the app marks changed words: of the accepted one as taken away, of the
/// one now as added.
fn program(s: &App, one: Program) -> El {
    let p = &s.palette;
    let mark = if one.label == ACCEPTED {
        p.diff_removed.1
    } else {
        p.diff_added.1
    };
    let marks: Vec<Span> = one
        .marks
        .iter()
        .map(|range| Span::new(range.start, range.end).bg(mark, MARK_RADIUS))
        .collect();
    col()
        .role("label")
        .label(format!("{}: {}", one.label, one.line))
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(text(one.label).font(LABEL).color(p.ink_3))
        .child(
            text(one.line)
                .font(CODE)
                .color(p.ink)
                .spans(marks)
                .w_full()
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// Accept the change…: the gate lets the press through once, for exactly the
/// entry the card shows.
fn press(s: &mut App, pane: u64, id: &str, drawn: &Approval, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    // A read can precede the frame that draws the card again.
    let approval = source::row(s, id).and_then(|row| source::sides(s).acceptance(&row));
    if approval.as_ref() == Some(drawn) && s.allows(&accept_key(pane), &drawn.operation, tx) {
        source::accept(s, drawn);
    }
}
