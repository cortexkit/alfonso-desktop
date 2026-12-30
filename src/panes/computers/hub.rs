//! The cards at the top of the Computers place about the hub the computers
//! share. What they say and offer is core's (`panes::computers::hub`); this
//! file draws them and passes the pairing card's press through the input
//! gate, as the pairing strip in the hub's row does.

use alfonso_core::panes::computers::{
    Control,
    hub::{self as rules, Next},
};
use rune::{El, Tx, col, row};

use super::pairing::{command_line, open_from_card};
use super::{
    control, cursor, hub_move, identity, line, main_computer, narrow, shared_permissions, sheet,
    start_anew,
};
use crate::ui::action::Size;
use crate::ui::scale::{S6, S8, S10, S12, S16};
use crate::{
    holder::pane_key,
    palette::Palette,
    state::{App, InWindow, Which},
    ui::{REGULAR, SEMIBOLD},
};

pub(super) mod scenes;

/// The key of the pairing card's button.
pub(super) fn pair_key(pane: u64) -> String {
    format!("computers-{pane}-hub-pair")
}

fn unpaired_card(s: &App) -> Option<rules::Unpaired> {
    rules::unpaired(&s.data.computers, &s.data.computer_pairing)
}

/// The cursor's stop on the pairing card's button, while it shows one.
pub(super) fn stop(s: &App) -> Option<&'static str> {
    rules::pair_stop(unpaired_card(s).as_ref())
}

/// The cursor's stops on all the cards above the list, in their order.
pub(super) fn stops(s: &App, which: impl Which, pane: u64) -> Vec<String> {
    let identity = identity::stop(s).filter(|_| s.data.start_anew.card().is_none());
    let pair = stop(s);
    start_anew::stops(s)
        .chain(shared_permissions::stops(s))
        .chain(identity)
        .chain(pair)
        .map(str::to_owned)
        .chain(hub_move::stops(s))
        .chain(main_computer::stops(s, which, pane))
        .collect()
}

/// The cards above the list of computers: the one about a doubled identity
/// first, since nothing else works well while the two push each other off;
/// then the pairing card, or the one for a new main computer where the old
/// one is gone for good; then one for each hub that paired computers use in
/// place of this computer's. Where the app settles that itself, those are
/// [`main_computer`]'s.
pub(super) fn cards(s: &InWindow, pane: u64) -> Vec<El> {
    let conflicts = if main_computer::on(s) {
        main_computer::cards(s, pane)
    } else {
        rules::conflicts(&s.data.computers, *s.data.hub_commands)
            .into_iter()
            .map(|card| conflict(s, pane, card))
            .collect()
    };
    start_anew::draw(s, pane)
        .into_iter()
        .chain(shared_permissions::draw(s, pane))
        .chain(identity::draw(s, pane).filter(|_| s.data.start_anew.card().is_none()))
        .chain(unpaired_card(s).map(|card| unpaired(s, pane, card)))
        .chain(hub_move::draw(s, pane))
        .chain(conflicts)
        .collect()
}

fn frame(ringed: bool, p: &Palette) -> El {
    let rule = if ringed { p.picked_rule_strong } else { p.rule };
    sheet(false, p).gap(S10).px(S16).py(14.).border(1., rule)
}

fn title(words: impl Into<String>, p: &Palette) -> El {
    line(words, 13.5, SEMIBOLD, p.ink).min_w(0.).wrap_anywhere()
}

fn words(words: impl Into<String>, p: &Palette) -> El {
    line(words, 12.5, REGULAR, p.ink_2)
        .min_w(0.)
        .wrap_anywhere()
}

fn quiet(words: impl Into<String>, p: &Palette) -> El {
    line(words, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()
}

/// The card for a hub this computer isn't paired with. While the cursor is
/// on its button and the pane shows its ring, the card's edge is the ring.
fn unpaired(s: &InWindow, pane: u64, card: rules::Unpaired) -> El {
    let p = &s.palette;
    let reached = card.pair.is_some() && cursor(s, s.id(), pane) == Some(rules::PAIR_STOP);
    let ringed = crate::panes::ringed(s, pane, reached.then_some(())).is_some();
    let button = card.pair.map(|pair| {
        let look = if pair.resting {
            Control::Plain
        } else {
            Control::Primary
        };
        let button = control(pair.label, &look, Size::Form, p)
            .key(pair_key(pane))
            .focus_selected(reached);
        if pair.resting {
            button
        } else {
            button.on_press(move |s: &mut App, tx: &mut Tx| {
                press(s, pane, tx);
                crate::ui::focus(tx, pane_key(pane));
            })
        }
    });
    // Narrow, the note goes under the button, so a long name on the button
    // keeps the card's width instead of sharing it with the note. The row
    // around the button lets it take only the width its words need, and
    // give way when they need more.
    let action = if narrow(s, pane) {
        col()
            .gap(S10)
            .children(button.map(|button| row().min_w(0.).child(button)))
    } else {
        row().center_y().gap(S12).children(button)
    };
    frame(ringed, p)
        .key(format!("computers-{pane}-hub-unpaired"))
        .child(title(card.title, p))
        .child(words(card.words, p))
        .child(action.min_w(0.).child(quiet(card.note, p).shrink()))
}

/// A card for computers that use another hub: its two ways out side by
/// side, stacked when the pane is narrow, or why there are none yet.
fn conflict(s: &InWindow, pane: u64, card: rules::Conflict) -> El {
    let p = &s.palette;
    let frame = frame(false, p)
        .key(format!("computers-{pane}-hub-{}", card.hub))
        .child(title(card.title, p))
        .child(words(card.words, p));
    match card.next {
        Next::Unknown => frame,
        Next::NotYet => frame.child(words(rules::NOT_YET, p)),
        Next::Ways(ways) => {
            let ways = ways.map(|way| way_box(s, way));
            let group = if narrow(s, pane) { col() } else { row() };
            frame
                .child(group.w_full().gap(S8).children(ways))
                .child(quiet(rules::CLOSING, p))
        }
    }
}

/// One way out: which hub stays, on which computer to run what, and the
/// command whole, which wraps rather than being cut because it may be read
/// off this screen and typed on another computer.
fn way_box(s: &InWindow, way: rules::Way) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .grow(1.)
        .gap(S6)
        .px(S12)
        .py(S10)
        .radius(10.)
        .fill(p.paper)
        .child(
            line(way.head, 12.5, SEMIBOLD, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(words(way.place, p))
        .child(command_line(s, way.command, p))
}

/// A press of the pairing card's button, by pointer or by Enter on its
/// cursor stop: the pairing the hub's row offers, as from that row.
pub(super) fn press(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(card) = unpaired_card(s) else {
        return;
    };
    let Some(hub) = rules::pairable(&s.data.computers, &card.hub).cloned() else {
        return;
    };
    let control = format!("hub-pair-{}", hub.fingerprint);
    open_from_card(s, pane, &hub, &control, tx);
}
