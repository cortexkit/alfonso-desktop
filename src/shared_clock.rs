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
    #[cfg(not(any(test, feature = "test-support")))]
    windows: HashMap<WindowId, f64>,
    /// In a test, each window's own clock when it was last looked at.
    #[cfg(any(test, feature = "test-support"))]
    clocks: HashMap<WindowId, f64>,
    #[cfg(any(test, feature = "test-support"))]
    latest: f64,
}

impl Starts {
    #[cfg(not(any(test, feature = "test-support")))]
    fn of(&mut self, window: WindowId, clock: f64) -> f64 {
        *self
            .windows
            .entry(window)
            .or_insert_with(|| crate::state::opened().elapsed().as_secs_f64() - clock)
    }

    /// A test's windows get their time from the frames it draws, one window
    /// at a time. The first look at a window notes where its clock stands.
    /// Each frame after that moves the time of all of them on.
    #[cfg(any(test, feature = "test-support"))]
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
pub struct Now {
    started: f64,
    clock: f64,
}

impl Now {
    /// Seconds since the app started, the same in every window.
    pub fn seconds(self) -> f64 {
        self.started + self.clock
    }

    /// The time `at` on the shared clock as this window's own clock has it:
    /// what [`Tx::wake_at`] takes to have the window drawn again then. The two
    /// aren't the same, as a window's own clock counts from when that window
    /// opened: ten seconds from now is 3,610 in a window an hour old and 10
    /// in a new one.
    pub fn wake(self, at: f64) -> f64 {
        at - self.started
    }
}

/// The shared clock in the frame `tx` belongs to.
pub fn now(s: &App, tx: &Tx) -> Now {
    let clock = tx.clock();
    let window = s.windows.id_of(tx.window_key());
    let started = s.window_starts.borrow_mut().of(window, clock);
    Now { started, clock }
}

#[cfg(test)]
tests_in! { ask_dialog: mod tests; }
