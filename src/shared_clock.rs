//! The clock for the times that all windows share.
//!
//! A window's own clock ([`Tx::clock`]) starts when that window opens, so a
//! time taken on it says nothing in another window. Every window's poll looks
//! at what the app holds once for all of them: a message that waits to go
//! again, a draft to save, an answer that waits for its notes. Compared on
//! each window's own clock, such a time would be over at once in an older
//! window and far away in a newer one. So these times are kept on this clock.
//! A dialog that can move to another window keeps its times on it as well.
//! What one window alone holds and looks at, such as a hold on a button or a
//! notice, keeps that window's clock.

use std::collections::HashMap;

use rune::Tx;

use crate::state::{App, WindowId};

/// When each window's clock started, on the clock they share.
#[derive(Default)]
pub(crate) struct Starts {
    /// Noted once for a window: both clocks run at the same pace from then
    /// on, so a wake asked for with [`Now::wake`] never comes a moment too
    /// early.
    #[cfg(not(test))]
    windows: HashMap<WindowId, f64>,
    /// In a test, each window's own clock when it was last looked at.
    #[cfg(test)]
    clocks: HashMap<WindowId, f64>,
    #[cfg(test)]
    latest: f64,
}

impl Starts {
    #[cfg(not(test))]
    fn of(&mut self, window: WindowId, clock: f64) -> f64 {
        *self
            .windows
            .entry(window)
            .or_insert_with(|| crate::state::opened().elapsed().as_secs_f64() - clock)
    }

    /// A test's windows get their time from the frames it draws, one window
    /// at a time. The first look at a window notes where its clock stands.
    /// Each frame after that moves the time of all of them on.
    #[cfg(test)]
    fn of(&mut self, window: WindowId, clock: f64) -> f64 {
        let before = self.clocks.insert(window, clock);
        if self.clocks.len() == 1 {
            self.latest = clock;
        } else if let Some(before) = before {
            self.latest += clock - before;
        }
        self.latest - clock
    }
}

/// The time now, in the window whose frame this is.
#[derive(Clone, Copy)]
pub(crate) struct Now {
    started: f64,
    clock: f64,
}

impl Now {
    /// Seconds since the app started, the same in every window.
    pub(crate) fn seconds(self) -> f64 {
        self.started + self.clock
    }

    /// The time `at` on the shared clock as this window's own clock has it:
    /// what [`Tx::wake_at`] takes to have the window drawn again then. The two
    /// aren't the same, as a window's own clock counts from when that window
    /// opened: ten seconds from now is 3,610 in a window an hour old and 10
    /// in a new one.
    pub(crate) fn wake(self, at: f64) -> f64 {
        at - self.started
    }
}

/// The shared clock in the frame `tx` belongs to.
pub(crate) fn now(s: &App, tx: &Tx) -> Now {
    let clock = tx.clock();
    let window = s.windows.id_of(tx.window_key());
    let started = s.window_starts.borrow_mut().of(window, clock);
    Now { started, clock }
}

#[cfg(all(test, tests_in = "ask_dialog"))]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::Runtime;

    use super::*;
    use crate::screen_tests::window_draws::{in_window, two_windows};

    /// What the shared clock says in the window `window`, that window's own
    /// clock, and the wake it would ask for ten seconds from now.
    fn look(rt: &mut Runtime<App>, window: Option<&str>) -> (f64, f64, f64) {
        let seen = Rc::new(Cell::new((0., 0., 0.)));
        let out = seen.clone();
        let act = move |s: &mut App, tx: &mut Tx| {
            let now = now(s, tx);
            out.set((now.seconds(), tx.clock(), now.wake(now.seconds() + 10.)));
        };
        match window {
            None => rt.update(act),
            Some(key) => in_window(rt, key, act),
        }
        seen.get()
    }

    #[test]
    fn a_younger_windows_time_is_the_older_ones() {
        let (mut rt, b) = two_windows();
        rt.frame(30.);
        let (first, ..) = look(&mut rt, None);
        let (second, own, wake) = look(&mut rt, Some(&b));
        assert!(own < 10., "the second window's own clock is young: {own}");
        assert!((second - first).abs() < 1., "{first} and {second}");
        assert!((wake - own - 10.).abs() < 1e-6, "woken in ten seconds");
    }
}
