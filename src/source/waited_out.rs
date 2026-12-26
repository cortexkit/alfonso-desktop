//! What is only waited out at first, because it is often over in a moment: a
//! lost link to the computer a Fonso is read from, and one failed read of a
//! list that answered before. Nothing in sight changes meanwhile. This looks
//! at the clock at every poll and says when each has lasted.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alfonso_core::wire::misses::{Misses, left};
use alfonso_core::wire::reconnect::outage::KEPT_FOR;
use rune::Tx;

use super::Data;
use crate::shown::Shown;

/// The Alfonsos whose computer's link was lost a moment ago, each with when
/// that was first looked at. One stays here for [`KEPT_FOR`], as long as the
/// window waits before it says that its own connection is gone.
pub(crate) type JustLost = HashMap<String, Option<Instant>>;

impl Data {
    /// Whether the app says that `agent`'s computer has no link. While the
    /// link was lost only a moment ago nothing says so yet, but nothing can
    /// be sent either ([`Self::waiting_to_write`]).
    pub(crate) fn says_no_link(&self, agent: &str) -> bool {
        self.waiting_to_write(agent) && !self.just_lost.contains_key(agent)
    }
}

/// Ends what has lasted long enough, and wakes the window for the next end.
/// Returns whether anything shown changes by it.
pub(crate) fn poll(data: &mut Data, now: Instant, tx: &mut Tx) -> bool {
    let mut next: Option<Duration> = None;
    let mut wait = |left: Option<Duration>| {
        if let Some(left) = left {
            next = Some(next.map_or(left, |next| next.min(left)));
        }
    };
    let mut changed = false;

    if !Shown::peek(&data.just_lost).is_empty() {
        // When each was first looked at is bookkeeping: no draw reads it.
        let over: Vec<String> = Shown::quiet(&mut data.just_lost)
            .iter_mut()
            .filter_map(|(agent, since)| {
                let left = left(since, now, KEPT_FOR);
                wait(left);
                left.is_none().then(|| agent.clone())
            })
            .collect();
        if !over.is_empty() {
            data.just_lost.retain(|agent, _| !over.contains(agent));
            changed = true;
        }
    }

    if Shown::peek(&data.asks).misses.waited_out() {
        wait(Shown::quiet(&mut data.asks).misses.look(now));
        changed |= ended(&mut data.asks, |asks| asks.misses);
    }
    if Shown::peek(&data.steps).misses.waited_out() {
        wait(Shown::quiet(&mut data.steps).misses.look(now));
        changed |= ended(&mut data.steps, |steps| steps.misses);
    }
    let feeds = Shown::peek(&data.remote_steps);
    if feeds.feeds().any(|steps| steps.misses.waited_out()) {
        let mut over = false;
        for steps in Shown::quiet(&mut data.remote_steps).feeds_mut() {
            let waited = steps.misses.waited_out();
            wait(steps.misses.look(now));
            over |= waited && !steps.misses.waited_out();
        }
        if over {
            Shown::apply(&mut data.remote_steps, |_| true);
            changed = true;
        }
    }

    if let Some(next) = next {
        tx.wake_after(next);
    }
    changed
}

/// Marks `held` as changed once its failure is no longer waited out.
fn ended<T>(held: &mut Shown<T>, misses: impl Fn(&T) -> Misses) -> bool {
    let over = !misses(Shown::peek(held)).waited_out();
    if over {
        Shown::apply(held, |_| true);
    }
    over
}
