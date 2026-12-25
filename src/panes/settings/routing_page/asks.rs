//! A control of the four tabs whose press asks routing for a change, such as
//! a segment, a switch or a menu's row. [`asks`] joins the pointer, the
//! keyboard and a screen reader to the page's draft
//! ([`crate::source::routing_page::presses`]), so that every tab does it the
//! same way. A slider has a drag of its own there.

use std::rc::Rc;

use alfonso_core::panes::settings::routing_page::draft::{By, HeldId};
use alfonso_core::wire::routing_page::AskedChange;
use rune::{Drag, El, Key, Mods, Phase, Tx};

use super::super::{views, views_mut};
use super::part_key;
use crate::source::routing_page::presses;
use crate::state::{App, WindowId};

/// `face`, whose press asks for `change`. `part` names it among the page's
/// keys, and must name the same control in every draw.
///
/// The pointer asks when it comes up on the control it went down on, if that
/// control still asks for the same change by then. It asks for nothing when
/// it comes up beside it, on Escape, and when the window loses it. Return,
/// Space and a screen reader ask at once. A press that isn't taken, because
/// the page's controls are off or the window only looks, does nothing. The
/// caller draws a control that is off without this.
pub(super) fn asks(pane: u64, part: &str, face: El, change: AskedChange) -> El {
    asks_then(pane, part, face, change, |_, _| {})
}

/// [`asks`] for a control that moves or goes away with what it asks for.
/// `then` runs only after a press was taken, and gives the keyboard its next
/// place.
pub(super) fn asks_then(
    pane: u64,
    part: &str,
    face: El,
    change: AskedChange,
    then: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let key = part_key(pane, part);
    let (change, then) = (Rc::new(change), Rc::new(then));
    let (dragged, released) = (change.clone(), then.clone());
    let (pressed, after) = (change.clone(), then.clone());
    let focused = key.clone();
    face.key(key)
        .on_drag(move |s: &mut App, drag: &mut Drag, tx| {
            if pointer(s, drag, &dragged, tx) {
                released(s, tx);
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // The pointer's press was taken as it came up, above.
            if tx.press_point().is_none() && at_once(s, &pressed, tx) {
                after(s, tx);
            }
        })
        .on_key(move |s: &mut App, event, tx| {
            let ours = tx.focused() == Some(&focused)
                && event.key == Key::Enter
                && event.mods == Mods::default();
            if ours && at_once(s, &change, tx) {
                then(s, tx);
            }
            ours
        })
}

/// Whether the press was taken, as for [`pointer`].
fn at_once(s: &mut App, change: &AskedChange, tx: &Tx) -> bool {
    !tx.key_repeat() && presses::press(s, tx.window_key(), change, By::Press)
}

fn pointer(s: &mut App, drag: &Drag, change: &AskedChange, tx: &Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    match drag.phase {
        Phase::Down => {
            let_go(s, window);
            let held = presses::hold(s, window, change);
            keep(s, window, held);
        }
        Phase::Move => {}
        Phase::Up => {
            let inside = (0. ..=drag.w).contains(&drag.x) && (0. ..=drag.h).contains(&drag.y);
            if drag.cancelled() || !inside {
                let_go(s, window);
            } else if let Some(held) = taken(s, window) {
                return presses::release(s, window, held, change);
            }
        }
    }
    false
}

/// Notes the press under way in `window`. A window has one pointer, so it
/// has one press at most.
fn keep(s: &mut App, window: WindowId, held: Option<HeldId>) {
    if s.windows.has(window) && views(s, window).routing_page.held != held {
        views_mut(s, window).routing_page.held = held;
    }
}

fn taken(s: &mut App, window: WindowId) -> Option<HeldId> {
    let held = s
        .windows
        .has(window)
        .then(|| views(s, window).routing_page.held)
        .flatten();
    keep(s, window, None);
    held
}

/// Ends the press under way in `window` without asking for anything.
fn let_go(s: &mut App, window: WindowId) {
    if let Some(held) = taken(s, window) {
        presses::let_go(s, window, held);
    }
}
