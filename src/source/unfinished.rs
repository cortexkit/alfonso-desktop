//! Asks the installed `ck` what a setup left undone on this computer
//! (`ck stack status --json`, its `unfinished` member): when a window comes to
//! Settings' Setup page, when a setup this app ran has ended, and when Setup
//! closes. `ck` starts programs of the modules for it, so nothing asks on a
//! timer, and one read runs at a time. A computer whose `ck` can't say keeps
//! what was shown last.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use alfonso_core::stack::Unfinished;

use super::{Change, Data, Out};
use crate::shown::Shown;
use crate::state::{App, WindowId};

#[derive(Default)]
pub(crate) struct Driver {
    /// The answer on its way.
    report: Option<Receiver<Change>>,
    due: bool,
    answered: bool,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) replay_answered: Option<bool>,
    /// The windows that showed the Setup page at the last poll.
    seen: Vec<WindowId>,
    /// The number of the ended setup run that was there at the last poll.
    ended: Option<u64>,
    /// A test counts the reads in place of `ck` and answers them itself
    /// ([`Driver::plays`]).
    #[cfg(test)]
    pub(crate) reads: Option<usize>,
    #[cfg(test)]
    answers: Option<Out>,
}

impl Driver {
    pub(crate) fn opening_answered(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(answered) = self.replay_answered {
            return answered;
        }
        self.answered || self.report.is_none()
    }

    /// Something may have changed what is left undone.
    pub(crate) fn again(&mut self) {
        self.due = true;
    }

    /// Answers the read a test waits on, as `ck`'s answer would come.
    #[cfg(test)]
    pub(crate) fn plays(&mut self, rows: Option<Vec<Unfinished>>) {
        let out = self.answers.take().expect("a read waits for its answer");
        assert!(out.change(move |data| answered(data, rows)));
    }

    /// Takes the answer that has come, if any.
    fn take(&mut self, data: &mut Data) {
        let Some(report) = &self.report else { return };
        match report.try_recv() {
            Ok(change) => {
                self.report = None;
                self.answered = true;
                #[cfg(any(feature = "tooling", test))]
                crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
                #[cfg(not(any(feature = "tooling", test)))]
                (change.apply)(data, 0);
            }
            Err(TryRecvError::Disconnected) => {
                self.report = None;
                self.answered = true;
            }
            Err(TryRecvError::Empty) => {}
        }
    }
}

/// Keeps what `ck` listed. When it couldn't say, what was shown stays.
fn answered(data: &mut Data, rows: Option<Vec<Unfinished>>) {
    if let Some(rows) = rows
        && *Shown::peek(&data.unfinished) != rows
    {
        *data.unfinished = rows;
    }
}

/// Takes an answer and starts the read that is due. While a setup this app
/// started is at work, `ck` can't say, and its end asks.
pub(crate) fn poll(s: &mut App) -> bool {
    let before = crate::shown::write_stamp();
    s.unfinished.take(&mut s.data);
    let seen: Vec<WindowId> = s
        .windows
        .ids()
        .into_iter()
        .filter(|window| crate::panes::settings::setup_in_sight(s, *window))
        .collect();
    let (working, ended) = match Shown::peek(&s.data.setup).as_ref() {
        Some(read) if read.running() => (true, None),
        Some(read) => (false, Some(read.run)),
        None => (false, None),
    };
    let driver = &mut s.unfinished;
    driver.due |= seen.iter().any(|window| !driver.seen.contains(window))
        || ended.is_some() && ended != driver.ended;
    driver.seen = seen;
    driver.ended = ended;
    if working {
        driver.due = false;
    } else if driver.due && driver.report.is_none() {
        driver.due = false;
        start(s);
    }
    crate::shown::write_stamp() != before
}

/// Starts `ck` for the person's own live window. A window drawn for a
/// picture or driven by a script asks nothing.
#[cfg(not(test))]
fn start(s: &mut App) {
    let run = s.run();
    let live = Shown::peek(&s.live).as_ref();
    let report = run
        .read_live(|| run.own_window(|| live.map(ask)))
        .flatten()
        .flatten();
    s.unfinished.report = report;
}

#[cfg(test)]
fn start(s: &mut App) {
    let driver = &mut s.unfinished;
    if let Some(reads) = &mut driver.reads {
        *reads += 1;
        let (send, changes) = channel();
        driver.report = Some(changes);
        driver.answers = Some(Out {
            send,
            waker: std::sync::Arc::new(|| {}),
        });
    }
}

#[cfg(not(test))]
fn ask(live: &super::Live) -> Receiver<Change> {
    /// `ck` answers within two seconds of its own accord. One that hangs
    /// must not keep a later read from starting.
    const WAIT: std::time::Duration = std::time::Duration::from_secs(30);
    let (send, changes) = channel();
    let out = Out {
        send,
        waker: live.poll_waker(),
    };
    live.runtime.spawn(async move {
        use alfonso_core::stack::{decode_status, status_args};
        let rows = match tokio::time::timeout(WAIT, super::ck::answer(status_args(), true)).await {
            Ok(Ok((_, stdout))) => decode_status(&stdout).and_then(|status| status.unfinished),
            _ => None,
        };
        alfonso_core::log_line!(
            "setup: what is left undone: {}",
            rows.as_ref()
                .map_or_else(|| "not known".to_owned(), |rows| rows.len().to_string())
        );
        out.change(move |data| answered(data, rows));
    });
    changes
}
