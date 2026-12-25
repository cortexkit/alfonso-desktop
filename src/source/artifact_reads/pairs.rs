//! The one pair of watches the Artifacts place holds on this computer, and
//! the handoff from one pair to the next.
//!
//! A pair is closed by a signal that drops both its subscriptions the moment
//! its task next runs, rather than when each watch next checks its lease,
//! up to seconds later. The next pair subscribes only once every pair
//! before it has finished, so however quickly what is in sight changes,
//! this computer never has two pairs subscribed, and nothing a closed pair
//! did still runs. Each watch keeps its own reopening and backing off while
//! its pair is open, and its lease, which lets it close by itself when the
//! window stops renewing it.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use alfonso_core::wire::artifacts::PlaceWatch;
use alfonso_core::wire::renew_snapshot;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;

#[cfg(all(test, tests_in = "source"))]
mod tests;

/// What an open pair runs: its two watches, until they end by themselves.
pub(super) type Body = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What runs once a pair is closed and its watches are dropped.
pub(super) type Stopped = Box<dyn FnOnce() + Send>;

/// What a pair is opened with.
pub(super) struct Opening {
    /// Which pair it is, counting from one.
    pub(super) number: u64,
    /// The lease both its watches keep while the window renews it.
    pub(super) wanted: Arc<AtomicI64>,
}

/// The pair of watches held for the place, if any.
#[derive(Default)]
pub(super) struct Pairs {
    held: Option<Pair>,
    /// The task of the last pair closed while no pair was opened after it.
    /// The next pair waits for it to finish before it subscribes.
    closing: Option<JoinHandle<()>>,
    /// The number of the open pair, zero while none is, so that what a
    /// closed pair sent on its way can be told apart when it lands.
    current: Arc<AtomicU64>,
    last: u64,
}

struct Pair {
    watch: PlaceWatch,
    wanted: Arc<AtomicI64>,
    close: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Pairs {
    /// The number of the open pair, as it changes.
    pub(super) fn current(&self) -> Arc<AtomicU64> {
        self.current.clone()
    }

    /// Holds the pair `wanted` calls for. The pair held is renewed while it
    /// is the one wanted and still runs. Otherwise it is closed, and the
    /// pair wanted is opened as `open` makes it: its body and what runs
    /// once it is closed. The new pair subscribes only after the pairs
    /// before it have finished.
    pub(super) fn follow(
        &mut self,
        runtime: &Handle,
        wanted: PlaceWatch,
        open: impl FnOnce(&PlaceWatch, &Opening) -> (Body, Stopped),
    ) {
        if let Some(pair) = &self.held
            && pair.watch == wanted
            && !pair.task.is_finished()
        {
            renew_snapshot(&pair.wanted);
            return;
        }
        self.close();
        self.last += 1;
        let opening = Opening {
            number: self.last,
            wanted: Arc::new(AtomicI64::default()),
        };
        renew_snapshot(&opening.wanted);
        let (body, stopped) = open(&wanted, &opening);
        let (close, closed) = watch::channel(false);
        let task = runtime.spawn(run(self.closing.take(), closed, body, stopped));
        self.current.store(opening.number, Ordering::Relaxed);
        self.held = Some(Pair {
            watch: wanted,
            wanted: opening.wanted,
            close,
            task,
        });
    }

    /// Closes the pair held, if any: its task drops both its watches when
    /// it next runs.
    pub(super) fn close(&mut self) {
        let Some(pair) = self.held.take() else {
            return;
        };
        pair.wanted.store(0, Ordering::Relaxed);
        pair.close.send_replace(true);
        self.current.store(0, Ordering::Relaxed);
        // Its task waited for the one closed before it, so it finishes after
        // that one has.
        self.closing = Some(pair.task);
    }
}

/// One pair's task: once the pair before it has finished, its watches run
/// until they end by themselves, or until the pair is closed, which drops
/// them and then runs `stopped`. Dropping what holds the pairs, as the
/// window closing does, closes it too.
async fn run(
    previous: Option<JoinHandle<()>>,
    mut closed: watch::Receiver<bool>,
    body: Body,
    stopped: Stopped,
) {
    if let Some(previous) = previous {
        let _ = previous.await;
    }
    tokio::select! {
        biased;
        _ = closed.wait_for(|closed| *closed) => stopped(),
        () = body => {}
    }
}
