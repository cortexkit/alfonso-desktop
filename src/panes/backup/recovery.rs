//! The Recovery card on the right of the Backup & Restore place, and its two
//! presses: Move to my recovery key…, which sends the move through the input
//! gate once, and Open Sign-ins & keys, which shows the vault's Recovery key
//! strip there. What the card says and offers is core's
//! (`alfonso_core::panes::backup::recovery`); the move and the overview read
//! after it are `source::backup`'s.

use alfonso_core::panes::backup::Tone;
use alfonso_core::panes::backup::recovery::{self as rules, Button as Offer, Card};
use alfonso_core::wire::backup as wire;
use rune::{El, Tx, row, text};

use super::draw;
use crate::source::backup as source;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, S8};

/// The card for what the place holds now.
pub(super) fn face(s: &App) -> Card {
    let held = &s.data.backup;
    let moving = held.recovery.as_ref();
    rules::card(
        held.overview.as_ref(),
        moving.is_some_and(|moving| moving.out),
        moving.and_then(|moving| moving.after.as_ref()),
    )
}

pub(super) fn card(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let face = face(s);
    let sending = s
        .data
        .backup
        .recovery
        .as_ref()
        .is_some_and(|moving| moving.out);
    let line = |words: String, ink| text(words).font(BODY).color(ink).w_full().min_w(0.).wrap();
    let button = face.button.map(|offer| {
        let (label, weight, id) = match offer {
            Offer::Move => (rules::MOVE, Weight::Primary, "button:recovery-move"),
            Offer::OpenSignIns => (rules::OPEN_SIGN_INS, Weight::Plain, "button:open-sign-ins"),
        };
        let enabled = !(offer == Offer::Move && sending);
        // The button only as wide as its words, as the card's pictures draw it.
        row().child(
            draw::command(
                s,
                label,
                weight,
                Size::Compact,
                enabled,
                move |s, tx| match offer {
                    Offer::Move => move_pressed(s, tx),
                    Offer::OpenSignIns => crate::panes::sign_ins::recovery::open_strip(s, tx),
                },
            )
            .key(format!("backup-{pane}-recovery"))
            .test_id(id),
        )
    });
    draw::card("recovery")
        .gap(S8)
        .child(draw::title(rules::TITLE, p))
        .child(crate::ui::refusal_text(
            &face.line,
            !s.windows.get(s.id()).gate.looks_only(),
            |words| {
                line(
                    words.to_owned(),
                    if face.warn { p.page_warning } else { p.ink_2 },
                )
            },
        ))
        .children(button)
        .children(face.note.map(|(words, tone)| {
            line(
                words,
                if tone == Tone::Danger {
                    p.danger
                } else {
                    p.ink_3
                },
            )
            .role("status")
        }))
}

/// A press of Move to my recovery key…: the move, once, if the card offers
/// it and the input gate lets the press through. engram then asks this
/// computer's check.
fn move_pressed(s: &mut App, tx: &mut Tx) {
    let sending = s
        .data
        .backup
        .recovery
        .as_ref()
        .is_some_and(|moving| moving.out);
    if sending || face(s).button != Some(Offer::Move) {
        return;
    }
    let operation = wire::recovery_move_operation();
    if !source::can_call(s) || !s.allows(super::MOVE, &operation, tx) {
        return;
    }
    source::recovery_move(s);
}
