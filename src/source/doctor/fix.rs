//! A fix keeps stdin open for the system prompt, never to supply approval.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use alfonso_core::doctor::fix::FixEvent;
use alfonso_core::doctor::{Event, Line};
#[cfg(any(feature = "tooling", test))]
use alfonso_core::doctor::{Mode, decode_line};
use alfonso_core::panes::doctor::fix::{Offer, Run, Session};

use super::{Change, Data, Live, Out, Shown, live_only};
use crate::instance;

#[cfg(not(test))]
mod child;
#[cfg(all(test, tests_in = "source"))]
mod tests;

const FIX_KILL_ON_DROP: bool = false;

#[derive(Debug, Default)]
pub(crate) struct Read {
    pub(crate) session: Session,
    pub(crate) active: Option<Run>,
}

impl Read {
    pub(crate) fn running(&self) -> bool {
        self.session.running(self.active.as_ref())
    }
}

struct Feed {
    out: Out,
    scene_at: Option<i64>,
    results: ResultKeys,
}

struct ResultKeys {
    held: HashSet<String>,
    warned: bool,
}

impl ResultKeys {
    fn accepts(&mut self, line: &Line, warn: impl FnOnce()) -> bool {
        // A result only belongs on a card if the window has a finding for it.
        if let Ok(line) = line
            && let Event::Fix {
                event: FixEvent::Result { key, .. } | FixEvent::Skipped { key, .. },
                ..
            } = &line.event
            && !self.held.contains(key)
        {
            if !std::mem::replace(&mut self.warned, true) {
                warn();
            }
            return false;
        }
        true
    }
}

impl Feed {
    fn accepts(&mut self, line: &Line) -> bool {
        let live = self.scene_at.is_none();
        self.results.accepts(line, || {
            if live {
                alfonso_core::log_line!(
                    "doctor: skipped a fix result for a finding the window does not hold"
                );
            }
        })
    }

    fn at(&self) -> i64 {
        self.scene_at.unwrap_or_else(crate::state::now_ms)
    }

    fn line(&self, line: Line) {
        let at = self.at();
        self.out.change(move |data| {
            Shown::apply(&mut data.doctor, |read| {
                let Some(read) = read else { return false };
                let Some(run) = read.fix.active.as_mut() else {
                    return false;
                };
                let changed = run.apply(line, at);
                if changed {
                    read.fix.session.commit(&read.state, run);
                }
                changed
            });
        });
    }

    fn exit(&self, code: Option<i32>) {
        let at = self.at();
        self.out.change(move |data| {
            Shown::apply(&mut data.doctor, |read| {
                let Some(read) = read else { return false };
                let Some(run) = read.fix.active.as_mut() else {
                    return false;
                };
                run.exit(code, at);
                read.fix.session.commit(&read.state, run);
                true
            });
        });
    }
}

#[derive(Clone, Copy)]
#[cfg(any(feature = "tooling", test))]
pub(crate) struct Recording {
    pub(crate) stdout: &'static str,
    pub(crate) code: Option<i32>,
    pub(crate) at: i64,
}

#[derive(Clone, Copy)]
#[cfg(not(any(feature = "tooling", test)))]
pub(crate) enum Recording {}

#[cfg(any(feature = "tooling", test))]
struct Replay {
    recording: Recording,
    sent: usize,
    ended: bool,
    #[cfg(test)]
    stdin_closed: bool,
    feed: Feed,
}

#[cfg(any(feature = "tooling", test))]
impl Replay {
    fn advance(&mut self, through: usize, end: bool) {
        if self.ended {
            return;
        }
        for line in self.recording.stdout.lines().take(through).skip(self.sent) {
            let line = decode_line(Mode::Fix, line.as_bytes());
            if self.feed.accepts(&line) {
                self.feed.line(line);
            }
            self.sent += 1;
        }
        if end {
            self.ended = true;
            self.feed.exit(self.recording.code);
        }
    }
}

pub(crate) struct Start {
    pub(crate) selected: Offer,
    pub(crate) parent_window: Option<usize>,
    pub(crate) recording: Option<Recording>,
}

#[derive(Default)]
pub(crate) struct Driver {
    changes: Option<Receiver<Change>>,
    #[cfg(not(test))]
    job: Option<child::Job>,
    #[cfg(any(feature = "tooling", test))]
    replay: Option<Replay>,
    #[cfg(test)]
    pub(crate) recordings: Vec<Offer>,
    #[cfg(test)]
    pub(crate) closed_stdin: usize,
    #[cfg(test)]
    pub(crate) live_attempts: usize,
}

impl Driver {
    /// `selected` is the offer the gate just admitted, including its class and
    /// exact digest. The command never asks for evidence or approves a prompt.
    pub(crate) fn start(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        invocation: instance::Run,
        start: Start,
    ) -> bool {
        let Some(read) = Shown::peek(&data.doctor) else {
            return false;
        };
        if read.running() || read.fix.running() {
            return false;
        }
        let headings = read
            .state
            .start
            .as_ref()
            .map(|start| start.groups.clone())
            .unwrap_or_default();
        let (send, changes) = channel();
        let out = Out {
            send,
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        };
        let Start {
            selected,
            parent_window,
            recording,
        } = start;
        let results = ResultKeys {
            held: read
                .fix
                .session
                .known_finding_keys(&read.state)
                .map(str::to_owned)
                .collect(),
            warned: false,
        };
        let run = Run::new(selected.clone(), headings);
        #[cfg(any(feature = "tooling", test))]
        if let Some(recording) = recording {
            self.close();
            self.replay = Some(Replay {
                recording,
                sent: 0,
                ended: false,
                #[cfg(test)]
                stdin_closed: false,
                feed: Feed {
                    out,
                    scene_at: Some(recording.at),
                    results,
                },
            });
            self.changes = Some(changes);
            data.doctor.as_mut().unwrap().fix.active = Some(run);
            #[cfg(test)]
            self.recordings.push(selected);
            return true;
        }
        #[cfg(not(any(feature = "tooling", test)))]
        let _ = recording;

        live_only(invocation, || {
            #[cfg(not(test))]
            {
                let Some(live) = live else { return false };
                if self.job.as_ref().is_some_and(|job| !job.finished()) {
                    return false;
                }
                self.close();
                self.job = Some(child::start(
                    live,
                    selected,
                    parent_window,
                    Feed {
                        out,
                        scene_at: None,
                        results,
                    },
                ));
                self.changes = Some(changes);
                data.doctor.as_mut().unwrap().fix.active = Some(run);
                true
            }
            #[cfg(test)]
            {
                let _ = (parent_window, out, changes, run, selected, results);
                self.live_attempts += 1;
                false
            }
        })
        .unwrap_or(false)
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn advance(&mut self, through: usize, end: bool) {
        if let Some(replay) = self.replay.as_mut() {
            replay.advance(through, end);
        }
    }

    pub(super) fn take(&self, data: &mut Data) {
        if let Some(changes) = &self.changes {
            while let Ok(change) = changes.try_recv() {
                #[cfg(any(feature = "tooling", test))]
                crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
                #[cfg(not(any(feature = "tooling", test)))]
                (change.apply)(data, 0);
            }
        }
    }

    pub(crate) fn cancel(&mut self, data: &mut Data) -> bool {
        if !Shown::peek(&data.doctor)
            .as_ref()
            .and_then(|read| read.fix.active.as_ref())
            .is_some_and(Run::can_cancel)
        {
            return false;
        }
        self.close_stdin();
        data.doctor
            .as_mut()
            .unwrap()
            .fix
            .active
            .as_mut()
            .unwrap()
            .cancel_requested = true;
        true
    }

    fn close_stdin(&mut self) {
        #[cfg(not(test))]
        if let Some(job) = &mut self.job {
            job.close_stdin();
        }
        #[cfg(test)]
        if let Some(replay) = &mut self.replay
            && !replay.ended
            && !std::mem::replace(&mut replay.stdin_closed, true)
        {
            self.closed_stdin += 1;
        }
    }

    pub(super) fn close(&mut self) {
        if self.changes.take().is_some() {
            self.close_stdin();
            #[cfg(not(test))]
            if let Some(job) = &mut self.job {
                job.detach();
            }
        }
    }
}
