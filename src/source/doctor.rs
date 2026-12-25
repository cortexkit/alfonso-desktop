//! A read-only check runs on the app runtime even without a daemon link.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use alfonso_core::doctor::check::{CheckState, GroupEvent, GroupStatus, Phase};
use alfonso_core::doctor::{Completion, Event, Line, Mode, Start, decode_line};
use alfonso_core::panes::doctor::StartFailure;

use super::{Change, Data, Live, Out};
use crate::instance::Run;
use crate::shown::Shown;

pub(crate) mod agent;
pub(crate) mod fix;
pub(super) mod line;
#[cfg(not(test))]
mod process;
#[cfg(all(test, tests_in = "source"))]
mod tests;

const CHECK_KILL_ON_DROP: bool = true;

#[derive(Debug, Default)]
pub(crate) struct Read {
    pub(crate) state: CheckState,
    pub(crate) ended_at: Option<i64>,
    pub(crate) fix: fix::Read,
    terminal: Option<Stopped>,
}

impl Read {
    pub(crate) fn running(&self) -> bool {
        self.terminal.is_none()
    }

    pub(crate) fn start_failure(&self) -> Option<StartFailure<'_>> {
        match self.terminal.as_ref()? {
            Stopped::NotFound(paths) => Some(StartFailure::NotFound(paths)),
            Stopped::CantStart(path) => Some(StartFailure::CantStart(path)),
            Stopped::Exit(_) => None,
        }
    }

    fn line(&mut self, line: Line, scene_at: Option<i64>) -> bool {
        let running = matches!(self.state.run.completion, Completion::Running);
        let changed = running
            && line.as_ref().is_ok_and(|line| match &line.event {
                Event::End(_) => {
                    self.ended_at = Some(scene_at.unwrap_or_else(crate::state::now_ms));
                    true
                }
                Event::Start(Start::Check(start)) => self.state.start.as_ref() != Some(start),
                Event::Group(line) if line.phase == Phase::Check => {
                    let old = self
                        .state
                        .groups
                        .groups
                        .iter()
                        .find(|group| group.id == line.group);
                    let status = match &line.event {
                        GroupEvent::Start => GroupStatus::Running,
                        GroupEvent::End { outcome, sentence } => GroupStatus::Ended {
                            outcome: outcome.clone(),
                            sentence: sentence.clone(),
                        },
                        GroupEvent::Finding(_) | GroupEvent::Summary { .. } => return true,
                    };
                    old.is_none_or(|group| group.status != status)
                }
                // Every other line is still handed to the reader below, which
                // counts unknown and unreadable ones, but changes nothing the
                // window shows now. An `error` line shows only once the run's
                // `end` arrives, and that line is the change.
                _ => false,
            });
        self.state.apply(line);
        changed
    }

    fn stop(&mut self, stopped: Stopped) -> bool {
        if let Stopped::Exit(code) = stopped {
            self.state.process_ended(code);
        }
        self.terminal = Some(stopped);
        true
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Stopped {
    NotFound(Vec<String>),
    CantStart(String),
    Exit(Option<i32>),
}

/// One run's writer. A live child and a recording both hand over these same
/// decoded lines, in the order they read them, before sending an exit code.
struct Feed {
    out: Out,
    scene_at: Option<i64>,
    skipped: bool,
}

impl Feed {
    fn new(out: Out, scene_at: Option<i64>) -> Self {
        Self {
            out,
            scene_at,
            skipped: false,
        }
    }

    fn decode(&mut self, bytes: &[u8]) -> Line {
        let line = decode_line(Mode::Check, bytes);
        if line.is_err() && !std::mem::replace(&mut self.skipped, true) && self.scene_at.is_none() {
            alfonso_core::log_line!("doctor: skipped an unreadable check line");
        }
        line
    }

    fn line(&self, line: Line) -> bool {
        let scene_at = self.scene_at;
        self.out.change(move |data| {
            Shown::apply(&mut data.doctor, |read| {
                read.as_mut().is_some_and(|read| read.line(line, scene_at))
            });
        })
    }

    fn stop(&self, stopped: Stopped) {
        self.out.change(move |data| {
            Shown::apply(&mut data.doctor, |read| {
                read.as_mut().is_some_and(|read| read.stop(stopped))
            });
        });
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Recording {
    #[cfg(any(feature = "tooling", test))]
    Stream {
        stdout: &'static str,
        lines: usize,
        exit: Option<i32>,
    },
    #[cfg(any(feature = "tooling", test))]
    NotFound(&'static [&'static str]),
    #[cfg(any(feature = "tooling", test))]
    CantStart(&'static str),
    #[cfg(test)]
    Manual,
}

#[cfg(any(feature = "tooling", test))]
impl Recording {
    fn replay(self, feed: &mut Feed) {
        match self {
            Self::Stream {
                stdout,
                lines,
                exit,
            } => {
                for line in stdout.lines().take(lines) {
                    let decoded = feed.decode(line.as_bytes());
                    if !feed.line(decoded) {
                        return;
                    }
                }
                if let Some(exit) = exit {
                    feed.stop(Stopped::Exit(Some(exit)));
                }
            }
            Self::NotFound(paths) => feed.stop(Stopped::NotFound(
                paths.iter().map(|path| (*path).into()).collect(),
            )),
            Self::CantStart(path) => feed.stop(Stopped::CantStart(path.into())),
            #[cfg(test)]
            Self::Manual => {}
        }
    }
}

struct Inbox {
    changes: Receiver<Change>,
    #[cfg(test)]
    feed: Feed,
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Invocation {
    pub(crate) args: Vec<String>,
    pub(crate) from_bytes: Option<Vec<u8>>,
}

#[cfg(test)]
impl Invocation {
    fn capture(args: Vec<String>) -> Self {
        let from_bytes = args.windows(2).find_map(|pair| {
            (pair[0] == "--from")
                .then(|| std::fs::read(&pair[1]).ok())
                .flatten()
        });
        Self { args, from_bytes }
    }
}

#[derive(Default)]
pub(crate) struct Driver {
    pub(crate) agent: agent::Driver,
    inbox: Option<Inbox>,
    pub(crate) fix: fix::Driver,
    // Keep the previous task after cancellation so a quick reopen waits
    // for its child to die before starting another check.
    #[cfg(not(test))]
    job: Option<process::Job>,
    #[cfg(test)]
    pub(crate) recording_requests: usize,
    #[cfg(test)]
    pub(crate) check_invocation: Option<Invocation>,
    #[cfg(test)]
    pub(crate) live_attempts: usize,
}

fn live_only<T>(run: Run, start: impl FnOnce() -> T) -> Option<T> {
    run.read_live(|| run.desktop(start)).flatten()
}

impl Driver {
    pub(crate) fn start(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        recording: Option<(Recording, i64)>,
        from: Option<&str>,
    ) -> bool {
        if Shown::peek(&data.doctor)
            .as_ref()
            .is_some_and(|read| read.running() || read.fix.running())
        {
            return false;
        }
        let (send, changes) = channel();
        let out = Out {
            send,
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        };
        let args = alfonso_core::doctor::inputs::check_args(from, false);

        #[cfg(any(feature = "tooling", test))]
        if let Some((recording, at)) = recording {
            let mut feed = Feed::new(out, Some(at));
            recording.replay(&mut feed);
            #[cfg(test)]
            {
                self.recording_requests += 1;
                self.check_invocation = Some(Invocation::capture(args));
            }
            self.inbox = Some(Inbox {
                changes,
                #[cfg(test)]
                feed,
            });
            self.fix.close();
            *data.doctor = Some(Read::default());
            return true;
        }
        #[cfg(not(any(feature = "tooling", test)))]
        let _ = recording;

        // The check only reads, and takes no stdin, so it needs no press
        // through the input gate. Look-only windows must use a recording.
        #[cfg(not(test))]
        let started = live_only(run, || {
            let Some(live) = live else {
                return false;
            };
            self.job = Some(process::start(
                live,
                self.job.take(),
                Feed::new(out, None),
                args,
            ));
            self.inbox = Some(Inbox { changes });
            self.fix.close();
            *data.doctor = Some(Read::default());
            true
        })
        .unwrap_or(false);
        #[cfg(test)]
        let started = live_only(run, || {
            self.live_attempts += 1;
            false
        })
        .unwrap_or(false);
        started
    }

    pub(crate) fn take(&self, data: &mut Data) -> bool {
        let before = crate::shown::write_stamp();
        // Keep results in the order the window takes them: by frame, then by
        // inbox drain order. Applying a fix to the same key from both pipes
        // requires two confirmations, and ck rechecks the digest before applying:
        // one fix reports that the problem changed.
        self.agent.take(data);
        if let Some(inbox) = &self.inbox {
            while let Ok(change) = inbox.changes.try_recv() {
                #[cfg(any(feature = "tooling", test))]
                crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
                #[cfg(not(any(feature = "tooling", test)))]
                (change.apply)(data, 0);
            }
        }
        self.fix.take(data);
        crate::shown::write_stamp() != before
    }

    pub(crate) fn close(&mut self, data: &mut Data) {
        self.agent.close(data);
        self.inbox = None;
        self.fix.close();
        #[cfg(not(test))]
        if let Some(job) = &mut self.job {
            job.cancel();
        }
        if Shown::peek(&data.doctor).is_some() {
            *data.doctor = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn recorded_line(&mut self, bytes: &[u8]) -> bool {
        let Some(inbox) = &mut self.inbox else {
            return false;
        };
        let line = inbox.feed.decode(bytes);
        inbox.feed.line(line)
    }
}
