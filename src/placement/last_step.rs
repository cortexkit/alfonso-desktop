//! What the app still does between its quit and the end of its process.
//!
//! Rune ends the process of an app that quit from inside its event loop, so
//! nothing after the loop in `main` is reached and nothing `main` holds is
//! dropped. Before that it calls one function, once the app has made its
//! saves and every window has gone. [`run`] is that function. It waits for the
//! files still being written, writes out the lines the log still queues, gives up the lock that keeps a second copy
//! of the app from opening, and then does what a press asked to follow the
//! quit. When that fails, it tells the person ([`telling`]).

pub(crate) mod telling;

use std::fs::File;
use std::future::Future;
use std::mem::ManuallyDrop;
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::Duration;

use crate::snapshot_writer::{AT_QUIT, Saves};
use alfonso_core::log::{self, Writer};
use alfonso_core::wire::recognition::{Limits, NotOpened, open_installed};
use subc_client_rs::{AppOpenReply, ConsumerError, SubcConsumer};

/// How long a quit waits for the log's queued lines, and again for a line that
/// is just starting a new file, so that a slow disk or a full pipe on standard
/// error never holds it up.
const DRAIN: Duration = Duration::from_millis(250);

/// What a press asked for that can only be done once this copy has quit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Have Subconscious open the installed copy of Alfonso.
    OpenInstalled,
}

/// What the last step needs, in memory only. The process has one of these,
/// which `main` fills; a test makes its own.
#[derive(Clone, Default)]
pub(crate) struct LastStep(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    lock: Option<File>,
    log: Option<Writer>,
    saves: Option<Saves>,
    next: Option<Next>,
}

static PROCESS: LazyLock<LastStep> = LazyLock::new(LastStep::default);

/// Rune's last call before it ends the process (`rune::fast_exit`). `main`
/// calls it too, for a run that has no window and so comes back to it. What
/// was done once is not done again.
pub(crate) fn run() {
    // Its last report belongs in the log that is written out next.
    #[cfg(feature = "tooling")]
    crate::poll_log::finish();
    crate::hang_watch::rest();
    crate::source::ck::fetched::forget();
    LastStep::of_process().finish(
        alfonso_core::wire::connect_daemon,
        Limits::AFTER_THE_QUIT,
        telling::tell,
    );
}

impl LastStep {
    pub(crate) fn of_process() -> Self {
        PROCESS.clone()
    }

    /// Keeps the single-copy lock and the log's writer until the last step.
    /// A run that never got the lock has no log file either.
    pub(crate) fn keep(&self, lock: Option<File>, log: Option<Writer>) {
        let mut held = self.0.lock().unwrap();
        held.lock = lock;
        held.log = log;
    }

    /// Has the end of the process wait for the files `saves` still writes.
    pub(crate) fn wait_for(&self, saves: Saves) {
        self.0.lock().unwrap().saves = Some(saves);
    }

    /// Has `next` done after the quit that is under way, once.
    pub(crate) fn follow_with(&self, next: Next) {
        self.0.lock().unwrap().next = Some(next);
    }

    /// What was asked to follow the quit.
    #[cfg(test)]
    pub(crate) fn next_for_test(&self) -> Option<Next> {
        self.0.lock().unwrap().next
    }

    /// The last step itself, and one sentence for `tell` when the copy that a
    /// press asked for isn't known to open. Where Subconscious took the
    /// request there is nothing to tell: its answer doesn't say that a window
    /// came up.
    pub(crate) fn finish<C>(
        &self,
        connect: impl FnOnce() -> C,
        limits: Limits,
        tell: impl FnOnce(String),
    ) where
        C: Future<Output = Result<SubcConsumer, ConsumerError>>,
    {
        if let Some(Err(not_opened)) = self.end(connect, limits) {
            tell(not_opened.sentence());
        }
    }

    /// Everything but the telling. The order matters: a second copy sets this
    /// one's log aside as soon as it has the lock, and one that starts before
    /// the lock is free leaves at once.
    ///
    /// Other threads can still write to the log once the lock is free, so it
    /// is first kept to the file it has open. Nothing here writes to it then,
    /// since such a write can wait without end. What the request came to is
    /// given back, or nothing when no press asked for one.
    pub(crate) fn end<C>(
        &self,
        connect: impl FnOnce() -> C,
        limits: Limits,
    ) -> Option<Result<AppOpenReply, NotOpened>>
    where
        C: Future<Output = Result<SubcConsumer, ConsumerError>>,
    {
        let held = std::mem::take(&mut *self.0.lock().unwrap());
        let Held {
            lock,
            log,
            saves,
            next,
        } = held;
        // A window that closed after the quit began can have saved once
        // more. Before the lock is free, so that a second copy reads it.
        if let Some(saves) = saves {
            saves.wait(AT_QUIT);
            // Its queues' threads end with the process: one that a disk still
            // holds back must not hold the end back too.
            std::mem::forget(saves);
        }
        if let Some(writer) = log {
            drop_elsewhere(writer, DRAIN);
        }
        if let Some(lock) = lock {
            log::start_no_new_file(DRAIN);
            release(lock);
        }
        match next? {
            Next::OpenInstalled => {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => return Some(Err(NotOpened::NotStarted(error))),
                };
                let answer = runtime.block_on(open_installed(connect(), limits));
                // Dropped as usual, it would wait for work the time limits
                // have given up.
                runtime.shutdown_background();
                Some(answer)
            }
        }
    }
}

/// Unlocks the file rather than only closing it: a program started a moment
/// ago can still share it, and would keep the lock.
fn release(lock: File) {
    let _ = lock.unlock();
}

/// Drops `value` on a thread of its own, for a value whose drop can wait
/// without end. Gives the drop `limit` to finish and leaves it behind then.
pub(super) fn drop_elsewhere<T: Send + 'static>(value: T, limit: Duration) {
    // If the thread can't be started, the value is given up, not dropped here.
    let value = ManuallyDrop::new(value);
    let (done, dropped) = channel();
    let thread = thread::Builder::new()
        .name("last-step".into())
        .spawn(move || {
            drop(ManuallyDrop::into_inner(value));
            let _ = done.send(());
        });
    if thread.is_ok() {
        let _ = dropped.recv_timeout(limit);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender};
    use std::time::Instant;

    use super::*;

    /// Its drop waits for a word, and then gives one.
    struct Waits(Receiver<()>, Sender<()>);

    impl Drop for Waits {
        fn drop(&mut self) {
            let _ = self.0.recv();
            let _ = self.1.send(());
        }
    }

    #[test]
    fn a_drop_is_waited_for_only_as_long_as_its_limit() {
        let long = Duration::from_secs(20);
        let (go, wait) = channel();
        let (end, ended) = channel();
        let started = Instant::now();
        drop_elsewhere(Waits(wait, end.clone()), Duration::from_millis(50));
        assert!(started.elapsed() < long, "the drop held the caller up");
        assert!(ended.try_recv().is_err(), "the drop had to wait");
        go.send(()).unwrap();
        ended.recv_timeout(long).expect("the drop goes on alone");

        let (go, wait) = channel();
        go.send(()).unwrap();
        drop_elsewhere(Waits(wait, end), long);
        ended.try_recv().expect("the drop ended before the caller");
    }

    /// The process ends after this step, so what is still being written has
    /// to be on disk by then, though not at the price of never ending.
    #[test]
    fn the_end_waits_for_the_files_still_being_written() {
        let folder = std::env::temp_dir().join(format!("alfonso-last-step-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("drafts.json");
        let saves = Saves::apart();
        let step = LastStep::default();
        step.wait_for(saves.clone());
        let slow = file.clone();
        saves.queue(&file, move || {
            thread::sleep(Duration::from_millis(300));
            std::fs::write(&slow, "whole").map_err(|error| error.to_string())
        });
        let none = || std::future::pending::<Result<SubcConsumer, ConsumerError>>();
        assert!(step.end(none, Limits::AFTER_THE_QUIT).is_none());
        let held = std::fs::read_to_string(&file);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(held.unwrap(), "whole");
    }

    /// No test can run `run` or Rune's own event loop, and without any one of
    /// these lines the app quits as before and never opens the other copy.
    #[test]
    fn the_app_ends_with_the_last_step_its_windows_know() {
        let start = include_str!("../lib.rs");
        let mut from = 0;
        for line in [
            "    placement::last_step::LastStep::of_process().keep(running, log);\n",
            "    rune::fast_exit(placement::last_step::run);\n",
            "    placement::run(\n",
        ] {
            let at = start[from..].find(line).expect(line);
            from += at + line.len();
        }
        let placement = include_str!("../placement.rs");
        assert!(placement.contains("    file.last_step = last_step::LastStep::of_process();\n"));
        // Rune keeps the first function it is given.
        assert!(!include_str!("../poll_log.rs").contains("fast_exit("));
    }
}
