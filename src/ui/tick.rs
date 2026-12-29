//! The tick box and the round mark of the window: the only drawing of each,
//! so that a box in one list looks like a box in every other. A list that
//! takes several answers has a tick box on every row, one that takes a single
//! answer the round mark.
//!
//! These are the marks alone. The row they stand on takes the press and says
//! its role and its state to a screen reader.

use rune::{Color, El, el, row};

use crate::icons;
use crate::palette::Palette;
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CHIP, S6, S12, S16, pill};

/// The test id of every tick box and round mark, so a window test can find
/// each one and compare it with the others.
pub(crate) const TICK_BOX_ID: &str = "tick-box";
pub(crate) const ROUND_MARK_ID: &str = "round-mark";

/// The side of a box and of a round mark.
pub(crate) const MARK: f32 = S16;
/// The line round an empty box and an empty round mark.
pub(crate) const MARK_RULE: f32 = 1.5;
/// How strongly a mark shows that can't be changed now.
const CANT_CHANGE: f32 = 0.4;
/// The lock in a box that stays ticked, small enough to stand clear of its
/// edges.
const LOCK: f32 = 10.;

/// How a box stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tick {
    Off,
    On,
    /// Only some of what the row stands for is ticked.
    Part,
    /// Ticked, and the person can't untick it.
    Locked,
}

impl From<bool> for Tick {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

/// A tick box standing at `tick`. One that can't be changed now, which
/// `enabled` says, is faint.
pub(crate) fn tick_box(p: &Palette, tick: impl Into<Tick>, enabled: bool) -> El {
    tick_box_in(p, tick, enabled, p.picked_mark)
}

/// [`tick_box`] filled with `ink` while ticked: a question a Fonso asks has
/// its picks in its own colour.
pub(crate) fn tick_box_in(p: &Palette, tick: impl Into<Tick>, enabled: bool, ink: Color) -> El {
    let square = row()
        .test_id(TICK_BOX_ID)
        .size(MARK, MARK)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_CHIP);
    let square = match tick.into() {
        Tick::Off => empty(square, p),
        Tick::On => square.fill(ink).child(icon(&icons::CHECK, S12, p.sheet)),
        Tick::Part => square.fill(ink).child(icon(&icons::MINUS, S12, p.sheet)),
        Tick::Locked => square
            .fill(p.ink_4)
            .child(icon(&icons::LOCK, LOCK, p.sheet)),
    };
    faint_unless(square, enabled)
}

/// The round mark of one answer of several, filled with a dot while it is the
/// one picked.
pub(crate) fn round_mark(p: &Palette, on: bool, enabled: bool) -> El {
    round_mark_in(p, on, enabled, p.picked_mark)
}

/// [`round_mark`] filled with `ink` while it is picked.
pub(crate) fn round_mark_in(p: &Palette, on: bool, enabled: bool, ink: Color) -> El {
    let circle = row()
        .test_id(ROUND_MARK_ID)
        .size(MARK, MARK)
        .shrink_by(0.)
        .center()
        .radius(pill(MARK));
    let circle = if on {
        circle
            .fill(ink)
            .child(el().size(S6, S6).radius(pill(S6)).fill(p.sheet))
    } else {
        empty(circle, p)
    };
    faint_unless(circle, enabled)
}

fn empty(mark: El, p: &Palette) -> El {
    mark.fill(p.sheet)
        .border(MARK_RULE, p.control_rule)
        .border_layout()
}

fn faint_unless(mark: El, enabled: bool) -> El {
    let mark = mark.a11y_hidden();
    if enabled {
        mark
    } else {
        mark.opacity(CANT_CHANGE)
    }
}

/// `mark` level with the first line of the words beside it, whose lines are
/// `line` points high, on a row that starts its parts at its top.
pub(crate) fn level_with(mark: El, line: f32) -> El {
    row().h(line).shrink_by(0.).center_y().child(mark)
}
