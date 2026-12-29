//! Keeps what asks the person something in sight. The strip in an open row
//! and the cards at the top of the place change their step under the
//! person's eyes, and the new step's button may come to stand below the
//! pane's edge, where it looks as if there were nothing more to do. So each
//! time a step changes the pane scrolls, just as far as it needs to show all
//! of it, or its main button when it is taller than the pane. This is what
//! decides when; the scrolling is [`crate::ui::sight`]'s, as on other pages.
//!
//! A new line within a step scrolls nothing, and neither does anything while
//! the person types or scrolls.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{El, Live, ScrollSource, Tx};

use crate::state::{App, WindowId};
use crate::ui::sight::{self, MARGIN};

/// How long after the person last scrolled the pane may move again, in
/// seconds.
const HAND_PAUSE: f64 = 1.;
/// How many polls a new step has to be laid out in.
const TRIES: u8 = 20;

pub(super) fn interacting(s: &App, window: WindowId, pane: u64, tx: &Tx) -> bool {
    tx.text_focused()
        || s.windows
            .get(window)
            .panes
            .computers
            .panes
            .get(&pane)
            .is_some_and(|pick| {
                pick.sight.pane.by_hand.get()
                    || pick
                        .sight
                        .by_hand
                        .get()
                        .is_some_and(|at| tx.clock() < at + HAND_PAUSE)
            })
}

/// What one pane knows of its steps in sight.
#[derive(Default)]
pub(super) struct Sight {
    /// The step last drawn at each place: the open row's strip, or a card.
    steps: RefCell<BTreeMap<String, String>>,
    due: RefCell<Option<Due>>,
    pane: Rc<Scroller>,
    /// When the person last scrolled, by the window's clock.
    by_hand: Cell<Option<f64>>,
}

/// Where the pane's own scrolling stands.
#[derive(Default)]
struct Scroller {
    height: Cell<f32>,
    offset: Cell<f32>,
    /// The person moved it since the last poll.
    by_hand: Cell<bool>,
}

/// A step that has just been drawn and may be out of sight.
struct Due {
    place: String,
    whole: String,
    main: Option<String>,
    /// Where it was drawn, once it was.
    rect: Live<[f32; 4]>,
    /// How many more polls wait for that. One that is gone before it was
    /// ever drawn is given up.
    tries: Cell<u8>,
}

/// The place of the strip in the open row.
pub(super) const ROW: &str = "row";
/// The place of the account card's steps while the person signs in. The card
/// stands below every computer and phone.
pub(super) const ACCOUNT: &str = "account";

/// Whether the steps at `place` come only because the person pressed for
/// them. Any other card comes and changes by itself.
fn asked_for(place: &str) -> bool {
    matches!(place, ROW | ACCOUNT)
}

/// One step as it is drawn.
pub(super) struct Drawn<'a> {
    /// [`ROW`], [`ACCOUNT`], or the fingerprint a card is about.
    pub(super) place: &'a str,
    /// Names the step: what it is and which buttons it has.
    pub(super) step: String,
    /// The element that holds all of it.
    pub(super) key: String,
    /// Its main button.
    pub(super) main: Option<String>,
}

/// Notes the step `drawn` in pane `pane` of `window`, and returns `el`, which
/// holds it, ready to be measured.
pub(super) fn step(s: &App, window: WindowId, pane: u64, drawn: Drawn<'_>, el: El) -> El {
    let el = el.key(drawn.key.clone());
    let Some(pick) = s.windows.get(window).panes.computers.panes.get(&pane) else {
        return el;
    };
    let sight = &pick.sight;
    let was = sight
        .steps
        .borrow_mut()
        .insert(drawn.place.to_owned(), drawn.step.clone());
    if drawn.step == "waits/go-on" && s.panes.computers.resume_sight.target() == Some(drawn.place) {
        sight
            .due
            .borrow_mut()
            .take_if(|due| due.place == drawn.place);
        return el;
    }
    if was.as_ref() == Some(&drawn.step) {
        // Its element can be another one while the step waits.
        let mut due = sight.due.borrow_mut();
        return match due.as_mut().filter(|due| due.place == drawn.place) {
            Some(due) => {
                due.whole = drawn.key;
                due.main = drawn.main;
                el.drawn_rect_into(&due.rect)
            }
            None => el,
        };
    }
    // A card that comes up while the person looks at something further down
    // doesn't take them away from it.
    if !asked_for(drawn.place) && was.is_none() && sight.pane.offset.get() > 0. {
        return el;
    }
    // The row the person opened goes before a card that changed with it.
    let mut due = sight.due.borrow_mut();
    if !asked_for(drawn.place) && due.is_some() {
        return el;
    }
    let rect = Live::new([0.; 4]);
    let el = el.drawn_rect_into(&rect);
    *due = Some(Due {
        place: drawn.place.to_owned(),
        tries: Cell::new(TRIES),
        whole: drawn.key,
        main: drawn.main,
        rect,
    });
    s.wake_for_poll();
    el
}

/// Nothing stands at `place` any more: what comes there next is new to the
/// eye.
pub(super) fn gone(s: &App, window: WindowId, pane: u64, place: &str) {
    if let Some(pick) = s.windows.get(window).panes.computers.panes.get(&pane) {
        pick.sight.gone(place);
    }
}

/// The place's scroller, which notes how far it is and who moved it.
pub(super) fn follow(s: &App, window: WindowId, pane: u64, scroller: El) -> El {
    let Some(pick) = s.windows.get(window).panes.computers.panes.get(&pane) else {
        return scroller;
    };
    let at = pick.sight.pane.clone();
    let wheel = at.clone();
    sight::scroller(scroller)
        .on_wheel(move |_: &mut App, event, _| {
            // A wheel turn at the end of the page still means the person is
            // scrolling, even if the offset callback has no change to report.
            if event.dy != 0. {
                wheel.by_hand.set(true);
            }
            false
        })
        .on_scroll_offset(move |position| {
            at.offset.set(position.offset[1]);
            at.height.set(position.viewport[1]);
            if matches!(
                position.source,
                ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
            ) {
                at.by_hand.set(true);
            }
        })
}

impl Sight {
    /// The row closed: opened again, its step is new to the eye.
    pub(super) fn close_row(&self) {
        self.steps.borrow_mut().remove(ROW);
        *self.due.borrow_mut() = None;
    }

    fn gone(&self, place: &str) {
        self.steps.borrow_mut().remove(place);
        self.due.borrow_mut().take_if(|due| due.place == place);
    }
}

/// Scrolls the panes `panes` of the window to the steps that changed.
pub(super) fn poll(s: &App, window: WindowId, panes: &[u64], tx: &mut Tx) {
    let now = tx.clock();
    for &pane in panes {
        let Some(pick) = s.windows.get(window).panes.computers.panes.get(&pane) else {
            continue;
        };
        let sight = &pick.sight;
        if sight.pane.by_hand.replace(false) {
            sight.by_hand.set(Some(now));
        }
        let mut waiting = sight.due.borrow_mut();
        let Some(due) = waiting.as_ref() else {
            continue;
        };
        // Except in a field of the step itself, which takes the keyboard as
        // it comes.
        if tx.text_focused() && !tx.focus_within(&due.whole) {
            *waiting = None;
            continue;
        }
        if let Some(until) = sight.by_hand.get().map(|at| at + HAND_PAUSE)
            && now < until
        {
            tx.wake_at(until);
            continue;
        }
        let height = due.rect.get()[3];
        let room = sight.pane.height.get();
        if height == 0. || room == 0. {
            match due.tries.get().checked_sub(1) {
                Some(left) => {
                    due.tries.set(left);
                    s.wake_for_poll();
                }
                None => *waiting = None,
            }
            continue;
        }
        let fits = height + 2. * MARGIN <= room;
        let target = due.main.as_ref().filter(|_| !fits).unwrap_or(&due.whole);
        sight::show(tx, format!("computers-{pane}"), target.clone());
        *waiting = None;
    }
}
