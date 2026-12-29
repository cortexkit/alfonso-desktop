//! Asks the installed `ck` whether CortexKit's background service runs when
//! the window can't reach it (`ck stack status --json`), and starts it when
//! the person presses Start CortexKit (`ck stack start --json`). Each prints
//! one JSON report when it is done.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use alfonso_core::stack::{Here, Start};

use super::{Change, Data, Live, Out};
use crate::instance::Run;
use crate::shown::Shown;

#[cfg(test)]
tests_in! { source: mod tests; }

/// What the window knows of CortexKit on this computer while it has no
/// link, and of a start the person asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Read {
    pub(crate) here: Here,
    pub(crate) start: Start,
}

/// How long after `ck` was asked it is asked again, while the window still has
/// no link. The service can stop, or start, after the first answer.
const ASK_AGAIN: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Driver {
    /// Each child has its own reply channel. Replacing a read discards
    /// even an answer already in the queue, without losing a start report.
    status_report: Option<Receiver<Change>>,
    start_report: Option<Receiver<Change>>,
    /// A status read is out, or has answered, since the link was last up.
    /// Only [`Driver::read_status_again`] sends one after it.
    asked: bool,
    /// When the last one went out, on the input gate's clock.
    asked_at: Option<Instant>,
    /// Cancel stops waiting but cannot interrupt a running start.
    waiting: bool,
    /// A start's child still at work, even one nobody waits for: the
    /// service manager's call can't be interrupted, so another start waits
    /// on it rather than racing it.
    #[cfg(not(test))]
    running: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// The daemon came up; the window should try to connect now.
    pub(crate) connect_due: bool,
    #[cfg(test)]
    pub(crate) live_reads: usize,
    #[cfg(test)]
    pub(crate) live_starts: usize,
    /// A test plays a start's report itself ([`Driver::finish_start`])
    /// in place of `ck`: a start then only waits.
    #[cfg(test)]
    pub(crate) plays_starts: bool,
    /// What a test's file checks say ([`Driver::check_hint`]), since a
    /// test touches no disk; none leaves the hint as it is.
    #[cfg(test)]
    pub(crate) plays_hint: Option<Here>,
    #[cfg(test)]
    pub(crate) hint_checks: usize,
    #[cfg(test)]
    pub(crate) status_reads: usize,
}

fn live_only<T>(run: Run, start: impl FnOnce() -> T) -> Option<T> {
    run.read_live(|| run.desktop(start)).flatten()
}

impl Driver {
    fn out(report: &mut Option<Receiver<Change>>, live: Option<&Live>) -> Out {
        let (send, changes) = channel();
        *report = Some(changes);
        Out {
            send,
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        }
    }

    fn status_out(&mut self, live: Option<&Live>) -> Out {
        Self::out(&mut self.status_report, live)
    }

    fn start_out(&mut self, live: Option<&Live>) -> Out {
        Self::out(&mut self.start_report, live)
    }

    /// The link is up again: what the window knew of the service no longer
    /// holds, and the next time the link is lost it is read again. The
    /// files' hint goes too, as a link wins over it; it is checked again
    /// before the next read.
    pub(crate) fn linked(&mut self, data: &mut Data) {
        self.asked = false;
        self.asked_at = None;
        self.status_report = None;
        self.waiting = false;
        if *Shown::peek(&data.stack) != Read::default() {
            *data.stack = Read::default();
        }
        set_hint(data, Here::Unknown);
    }

    /// Checks the files that hint whether CortexKit is set up on this
    /// computer ([`alfonso_core::stack::hint`]): at startup, before the
    /// first frame, and again before each status read and when setup
    /// closes. Only the person's own live window looks at the disk; a
    /// look-only window, a sample and a test leave the hint as it is.
    pub(crate) fn check_hint(&mut self, data: &mut Data, run: Run) {
        #[cfg(not(test))]
        if let Some(hint) = run.read_live(|| run.own_window(super::ck::hint)).flatten() {
            if hint != *Shown::peek(&data.stack_hint) {
                alfonso_core::log_line!("stack: the files hint {hint:?}");
            }
            set_hint(data, hint);
            if run.is_setup() {
                let installed = super::ck::app_installed();
                if installed != *Shown::peek(&data.app_installed) {
                    *data.app_installed = installed;
                }
            }
        }
        #[cfg(test)]
        {
            let _ = run;
            self.hint_checks += 1;
            if let Some(hint) = self.plays_hint {
                set_hint(data, hint);
            }
        }
    }

    /// Reads whether the service runs, once each time the link is lost,
    /// after checking the files' hint again. A look-only window, a sample
    /// and a test read nothing.
    pub(crate) fn read_status(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        now: Instant,
    ) {
        if std::mem::replace(&mut self.asked, true) {
            return;
        }
        self.asked_at = Some(now);
        #[cfg(not(test))]
        {
            let Some(live) = live else {
                self.asked = false;
                return;
            };
            self.check_hint(data, run);
            if !self.send_status(live, run) {
                // Nothing went out, so nothing answers; a later window may.
                self.asked = false;
            }
        }
        #[cfg(test)]
        {
            let _ = live;
            self.check_hint(data, run);
            self.status_reads += 1;
            if live_only(run, || ()).is_some() {
                self.live_reads += 1;
            }
        }
    }

    #[cfg(not(test))]
    fn send_status(&mut self, live: &Live, run: Run) -> bool {
        live_only(run, || {
            let out = self.status_out(Some(live));
            live.runtime.spawn(child::status(out));
        })
        .is_some()
    }

    /// Reads it once more when the last read is long enough ago, and returns
    /// how long until it is. What the window knows stays until the answer. A
    /// start under way says itself how it ended.
    pub(crate) fn read_status_again(
        &mut self,
        live: Option<&Live>,
        run: Run,
        now: Instant,
    ) -> Duration {
        let gone = (self.asked_at).map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        if gone < ASK_AGAIN {
            return ASK_AGAIN - gone;
        }
        self.asked_at = Some(now);
        if !self.waiting && self.status_report.is_none() {
            #[cfg(not(test))]
            if let Some(live) = live {
                self.send_status(live, run);
            }
            #[cfg(test)]
            {
                let _ = (live, run);
                self.status_reads += 1;
            }
        }
        ASK_AGAIN
    }

    /// Starts the service. Only a press the input gate admitted calls this.
    /// While a start the person stopped waiting for is still at work, the
    /// window waits for that one instead of starting another.
    pub(crate) fn start(&mut self, data: &mut Data, live: Option<&Live>, run: Run) -> bool {
        #[cfg(not(test))]
        let started = {
            let busy = self
                .running
                .as_ref()
                .is_some_and(|running| running.load(std::sync::atomic::Ordering::Acquire));
            live_only(run, || {
                let Some(live) = live else { return false };
                if !busy {
                    let out = self.start_out(Some(live));
                    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
                    self.running = Some(running.clone());
                    live.runtime.spawn(child::start(out, running));
                }
                true
            })
            .unwrap_or(false)
        };
        #[cfg(test)]
        let started = {
            let _ = live;
            live_only(run, || self.live_starts += 1).is_some() || self.plays_starts
        };
        if !started {
            return false;
        }
        self.waiting = true;
        set(data, |read| read.start = Start::Waiting);
        true
    }

    /// Stops waiting for the start under way. The start itself goes on:
    /// the service manager's call can't be interrupted.
    pub(crate) fn cancel(&mut self, data: &mut Data) {
        self.waiting = false;
        set(data, |read| {
            if read.start == Start::Waiting {
                read.start = Start::None;
            }
        });
    }

    /// The setup that stood as the whole window closed. Setup may have
    /// changed what the window read of this computer before it, so the
    /// files' hint is checked again now and the next poll reads the
    /// service again. Until that read answers, the welcome stays after a
    /// setup that stopped short. After one that finished, CortexKit is set
    /// up: the old read goes at once, so the usual frame comes back, and
    /// the window tries to connect now instead of at its next try. The
    /// setup program has no link and reads no status. A setup there that
    /// stopped short may have left files that look like a finished one, so
    /// its hint stays as it was, and its welcome offers setup again.
    /// `had_cortexkit` says that setup only added or repaired Alfonso on a
    /// computer that has CortexKit: the files then say how it stands,
    /// however that setup ended.
    pub(crate) fn after_setup(
        &mut self,
        data: &mut Data,
        run: Run,
        finished: bool,
        had_cortexkit: bool,
    ) {
        self.asked = false;
        self.status_report = None;
        if finished {
            self.connect_due = true;
            set(data, |read| read.here = Here::Unknown);
        }
        if finished || had_cortexkit || !run.is_setup() {
            self.check_hint(data, run);
        }
    }

    /// Applies what the reads and starts said since the last poll.
    pub(crate) fn take(&mut self, data: &mut Data) -> bool {
        let before = crate::shown::write_stamp();
        for report in [&mut self.status_report, &mut self.start_report] {
            let Some(change) = report.as_ref().and_then(|inbox| inbox.try_recv().ok()) else {
                continue;
            };
            *report = None;
            #[cfg(any(feature = "tooling", test))]
            crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
            #[cfg(not(any(feature = "tooling", test)))]
            (change.apply)(data, 0);
        }
        if let Some(started) = data.stack_started.take() {
            self.finish_start(data, started);
        }
        crate::shown::write_stamp() != before
    }

    /// A start's report came. Only the start the window waits for changes
    /// what it shows.
    pub(crate) fn finish_start(&mut self, data: &mut Data, started: alfonso_core::stack::Started) {
        use alfonso_core::stack::Started;
        if !std::mem::take(&mut self.waiting) {
            return;
        }
        match started {
            Started::Yes => {
                // The service runs; the window connects as soon as it can,
                // and the notice says so until it does.
                self.connect_due = true;
                self.status_report = None;
                set(data, |read| {
                    read.here = Here::Running;
                    read.start = Start::None;
                });
            }
            // A refused start and a failed one both say it didn't start,
            // and offer the doctor and Try again.
            Started::Refused | Started::Failed => {
                set(data, |read| read.start = Start::after(started));
            }
        }
    }
}

/// Writes `change` into the window's copy only when it differs, so the
/// notice is built again only when what it shows changed.
fn set(data: &mut Data, change: impl FnOnce(&mut Read)) {
    let mut next = *Shown::peek(&data.stack);
    change(&mut next);
    if next != *Shown::peek(&data.stack) {
        *data.stack = next;
    }
}

/// Writes the files' hint only when it differs, as [`set`] does.
fn set_hint(data: &mut Data, hint: Here) {
    if hint != *Shown::peek(&data.stack_hint) {
        *data.stack_hint = hint;
    }
}

/// A status read answered: what it said replaces the files' hint, even an
/// answer that says nothing the app can go on.
pub(crate) fn status_answered(data: &mut Data, here: Here) {
    set(data, |read| read.here = here);
    set_hint(data, Here::Unknown);
}

#[cfg(not(test))]
mod child {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use alfonso_core::stack::{self, Here, Started};

    use super::super::ck;
    use super::{Out, status_answered};

    /// Runs `ck` with `args`. None when `ck` isn't installed; the exit code
    /// and stdout otherwise, both empty when it couldn't be started. A start
    /// the service manager has begun must finish, so nothing here ends it.
    async fn run(args: Vec<String>) -> Result<(Option<i32>, Vec<u8>), ()> {
        match ck::answer(args, false).await {
            Ok(answer) => Ok(answer),
            Err(ck::NotRun::NotFound(_)) => Err(()),
            Err(ck::NotRun::CantStart(_)) => Ok((None, Vec::new())),
        }
    }

    /// Only whether the service runs matters here, so `ck` is first asked not
    /// to look for more. One too old for that prints no report, and is asked
    /// as it always was.
    pub(super) async fn status(out: Out) {
        let mut status = Ok(None);
        for args in [stack::quick_status_args(), stack::status_args()] {
            status = run(args)
                .await
                .map(|(_, stdout)| stack::decode_status(&stdout));
            if !matches!(status, Ok(None)) {
                break;
            }
        }
        let here = match status {
            Err(()) => Here::NotInstalled,
            Ok(status) => status.map_or(Here::Unknown, |status| Here::of_status(&status)),
        };
        alfonso_core::log_line!("stack: status read ({here:?})");
        out.change(move |data| status_answered(data, here));
    }

    pub(super) async fn start(out: Out, running: Arc<AtomicBool>) {
        let started = match run(stack::start_args()).await {
            Err(()) => Started::Failed,
            Ok((code, stdout)) => stack::start_ended(&stdout, code),
        };
        running.store(false, Ordering::Release);
        alfonso_core::log_line!("stack: start ended ({started:?})");
        out.change(move |data| data.stack_started = Some(started));
    }
}
