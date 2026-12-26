//! The quiet block under a list whose ticks give lasting permissions: the
//! sentences the main button signs and the computers they count on, as a
//! card and a package's review both show it. A screen reader hears it again
//! when it changes, since the main button waits for it.

use alfonso_core::panes::lasting::{Block, Line, NOT_PREPARED, PREPARING, Signs, TRY_AGAIN};
use rune::{El, Icon, LiveRegion, Tx, col, row};

use super::{BODY, INSET, RADIUS, words};
use crate::icons;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::faces::{SIDE, faces};
use crate::ui::icon;
use crate::ui::scale::{S6, S10};

pub(in crate::panes) const SIGNS: &str = "permission-signs";
pub(in crate::panes) const AGAIN: &str = "permission-signs-again";

const SIGN: f32 = 16.;
/// How much of the last words shows while new ones are being prepared.
const DIMMED: f32 = 0.5;

/// The block, or nothing while no tick signs anything. `tab` is the place
/// of the lists above it in the Tab order; `again` tries once more.
pub(in crate::panes) fn draw(
    s: &App,
    signs: &Signs,
    tab: i32,
    again: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> Option<El> {
    let p = &s.palette;
    let shell = || {
        row()
            .key(SIGNS)
            .role("status")
            .live_region(LiveRegion::Polite)
            .w_full()
            .min_w(0.)
            .gap(S10)
            .px(INSET)
            .py(S10)
            .radius(RADIUS)
            .fill(p.neutral_wash)
    };
    let line = |mark: El, line: &str| {
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S10)
            .child(mark)
            .child(words(s, line, BODY, p.ink_2).grow(1.).shrink())
    };
    let sign = |glyph: &'static Icon| {
        row()
            .size(SIDE, SIDE)
            .shrink_by(0.)
            .center()
            .a11y_hidden()
            .child(icon(glyph, SIGN, p.ink_3))
    };
    let lines = |dimmed: bool| {
        col()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .gap(S6)
            .opacity(if dimmed { DIMMED } else { 1. })
    };
    Some(match signs.block()? {
        Block::Said {
            lines: said,
            dimmed,
        } => shell().child(lines(dimmed).children(said.iter().map(|said| {
            let mark = match said {
                Line::Permission { who, .. } => who.as_ref().and_then(|who| faces(s, who)),
                Line::Computers(_) => Some(sign(&icons::MONITOR)),
                Line::Note(_) => Some(sign(&icons::INFO)),
            };
            line(
                mark.unwrap_or_else(|| sign(&icons::SHIELD_CHECK)),
                said.words(),
            )
        }))),
        Block::Preparing => {
            shell().child(lines(true).child(line(sign(&icons::SHIELD_CHECK), PREPARING)))
        }
        Block::Refused(why) => shell()
            .center_y()
            .child(icon(&icons::CIRCLE_ALERT, SIGN, p.warn).a11y_hidden())
            .child(words(s, why, BODY, p.ink).grow(1.).shrink()),
        Block::Failed => shell()
            .center_y()
            .child(icon(&icons::CIRCLE_ALERT, SIGN, p.warn).a11y_hidden())
            .child(words(s, NOT_PREPARED, BODY, p.ink).grow(1.))
            .child(crate::ui::pressable(
                action::button(p, TRY_AGAIN, Weight::Plain, Size::Compact, true)
                    .key(AGAIN)
                    .tab_index(tab),
                again,
            )),
    })
}
