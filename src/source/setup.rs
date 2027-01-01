//! Runs `ck setup --stream` from the installed `ck`, or for the setup
//! program's first install from the `ck` packed with it, and hands its lines
//! to the window, which keeps them in [`Data::setup`]. One setup runs at a
//! time. The person's answers, which only a press the input gate admitted
//! makes, go to setup's input as single lines.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use alfonso_core::panes::doctor::StartFailure;
use alfonso_core::panes::setup::open_app::Page;
use alfonso_core::panes::setup::{RestartAction, RestartWait};
#[cfg(test)]
use alfonso_core::setup::inputs::Ck;
use alfonso_core::setup::inputs::{Entry, Input, StdinLine, command, stdin_line};
use alfonso_core::setup::open_app::Way;
use alfonso_core::setup::state::{Outcome, SetupState};
use alfonso_core::setup::{self as stream, Event, Line, decode_line, join, log_note};

use super::{Change, Data, Live, Out};
use crate::instance::Run;
use crate::shown::Shown;
use crate::state::WindowId;

pub(crate) mod enrollment;
mod open_app;
#[cfg(test)]
pub(crate) use open_app::{OpenRequest, Reply};
#[cfg(not(test))]
pub(super) mod process;

/// The setup run the sheet shows.
#[derive(Debug)]
pub(crate) struct Read {
    pub(crate) state: SetupState,
    /// The Settings row it was started from, which Try again starts again.
    pub(crate) entry: Entry,
    /// Numbers the run among those this app started, so a line or an answer
    /// meant for one never reaches another.
    pub(crate) run: u64,
    pub(crate) open_app: Page,
    pub(crate) enrollment: Option<enrollment::Session>,
    terminal: Option<Stopped>,
    restart: Option<Pending>,
}

impl Read {
    fn review_pending(&self) -> bool {
        self.enrollment
            .as_ref()
            .is_some_and(enrollment::Session::review_pending)
    }

    fn new(entry: Entry, run: u64) -> Self {
        Self {
            state: SetupState::default(),
            entry,
            run,
            open_app: Page::Ready,
            enrollment: None,
            terminal: None,
            restart: None,
        }
    }

    /// Whether the process may still write: it has neither ended nor failed
    /// to start.
    pub(crate) fn running(&self) -> bool {
        self.terminal.is_none()
    }

    /// How to open the Alfonso this run placed or repaired, once it has
    /// finished; none after any other run.
    pub(crate) fn way_to_open(&self) -> Option<Way> {
        if self.entry == Entry::Alfonso {
            // Its last line names no app: that one is only for the first
            // opening after a first install.
            (self.state.outcome() == Some(Outcome::Finished)).then_some(Way::Installed)
        } else {
            self.state.installed_app().cloned().map(Way::AfterSetup)
        }
    }

    pub(crate) fn waiting_for_restart(&self) -> bool {
        self.restart.is_some()
    }

    pub(crate) fn start_failure(&self) -> Option<StartFailure<'_>> {
        self.terminal.as_ref()?.failure()
    }

    fn stop(&mut self, stopped: Stopped) -> bool {
        if let Stopped::Exit(code) = stopped {
            self.state.process_ended(code);
        }
        self.terminal = Some(stopped);
        true
    }
}

/// How a child that prints setup's lines came to its end.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stopped {
    NotFound(Vec<String>),
    CantStart(String),
    Exit(Option<i32>),
}

impl Stopped {
    pub(super) fn failure(&self) -> Option<StartFailure<'_>> {
        match self {
            Self::NotFound(paths) => Some(StartFailure::NotFound(paths)),
            Self::CantStart(path) => Some(StartFailure::CantStart(path)),
            Self::Exit(_) => None,
        }
    }
}

/// The events of one of `ck`'s streams that the same child's reader takes:
/// setup's, which an update's run prints too, and a join's.
pub(super) trait Spoken: Sized + Send + 'static {
    fn decode(bytes: &[u8]) -> SpokenLine<Self>;
    /// What the app's own log keeps of it, read from `line`.
    fn log_note(&self, line: &[u8]) -> Option<String>;
    /// Whether nothing comes after it. Only a live child's reader asks, and
    /// tests have none.
    #[cfg_attr(test, allow(dead_code))]
    fn ends(&self) -> bool;
}

/// One decoded line of a stream.
type SpokenLine<E> = alfonso_core::doctor::Line<E>;

impl Spoken for Event {
    fn decode(bytes: &[u8]) -> Line {
        decode_line(bytes)
    }

    fn log_note(&self, line: &[u8]) -> Option<String> {
        log_note(self, line)
    }

    fn ends(&self) -> bool {
        matches!(self, Self::End { .. })
    }
}

impl Spoken for join::Event {
    fn decode(bytes: &[u8]) -> join::Line {
        join::decode_line(bytes)
    }

    fn log_note(&self, line: &[u8]) -> Option<String> {
        join::log_note(self, line)
    }

    fn ends(&self) -> bool {
        matches!(self, Self::Shared(stream::Event::End { .. }))
    }
}

/// One thing a run's child said.
pub(super) enum Said<E = Event> {
    Line(SpokenLine<E>),
    Stopped(Stopped),
}

/// One run's writer: setup's, an update's or a join's. A live child and a
/// recording both hand over decoded lines in the order they read them, then
/// the exit.
pub(super) struct Feed<E = Event> {
    /// What the log calls the run.
    name: &'static str,
    out: Out,
    run: u64,
    live: bool,
    unreadable: bool,
    /// Gives what the run numbered so said to the state that keeps it.
    heard: Heard<E>,
}

enum Heard<E> {
    Plain(fn(&mut Data, u64, Said<E>)),
    Timed(fn(&mut Data, u64, Said<E>, i64)),
}

impl<E: Spoken> Feed<E> {
    pub(super) fn new(
        name: &'static str,
        out: Out,
        run: u64,
        live: bool,
        heard: fn(&mut Data, u64, Said<E>),
    ) -> Self {
        Self::listening(name, out, run, live, Heard::Plain(heard))
    }

    pub(super) fn timed(
        name: &'static str,
        out: Out,
        run: u64,
        live: bool,
        heard: fn(&mut Data, u64, Said<E>, i64),
    ) -> Self {
        Self::listening(name, out, run, live, Heard::Timed(heard))
    }

    fn listening(name: &'static str, out: Out, run: u64, live: bool, heard: Heard<E>) -> Self {
        Self {
            name,
            out,
            run,
            live,
            unreadable: false,
            heard,
        }
    }

    pub(super) fn decode(&mut self, bytes: &[u8]) -> SpokenLine<E> {
        let line = E::decode(bytes);
        if self.live
            && let Ok(line) = &line
            && let Some(note) = line.event.log_note(bytes)
        {
            alfonso_core::log_line!("{}: {note}", self.name);
        }
        if line.is_err() && self.live && !std::mem::replace(&mut self.unreadable, true) {
            alfonso_core::log_line!("{}: skipped an unreadable line", self.name);
        }
        line
    }

    pub(super) fn line(&self, line: SpokenLine<E>) -> bool {
        self.say(Said::Line(line))
    }

    pub(super) fn stop(&self, stopped: Stopped) {
        self.say(Said::Stopped(stopped));
    }

    fn say(&self, said: Said<E>) -> bool {
        let run = self.run;
        match self.heard {
            Heard::Plain(heard) => self.out.change(move |data| heard(data, run, said)),
            Heard::Timed(heard) => {
                // A live report's ages start when stdout is read, not when
                // the window next has a chance to take the report.
                let at = self
                    .live
                    .then(|| crate::state::opened().elapsed().as_millis() as i64);
                self.out
                    .change_at(move |data, now| heard(data, run, said, at.unwrap_or(now)))
            }
        }
    }
}

fn heard(data: &mut Data, run: u64, said: Said) {
    Shown::apply(&mut data.setup, |read| {
        read.as_mut()
            .filter(|read| read.run == run)
            .is_some_and(|read| match said {
                Said::Line(line) => read.state.apply(line),
                Said::Stopped(stopped) => read.stop(stopped),
            })
    });
}

/// A recorded run a scene or a test plays instead of starting `ck`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Recording {
    /// The first `lines` lines of a recorded stdout, then the exit if any.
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
}

#[cfg(any(feature = "tooling", test))]
impl Recording {
    pub(super) fn replay(self, feed: &mut Feed) {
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
        }
    }
}

/// What a recorded run keeps in place of a child: the lines the app wrote.
#[cfg(any(feature = "tooling", test))]
struct Replay {
    feed: Option<Feed>,
    #[cfg(test)]
    inputs: Vec<StdinLine>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    pub(crate) entry: Entry,
    pub(crate) parent_window: Option<usize>,
    pub(crate) recording: Option<Recording>,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    start: Start,
    owner: WindowId,
    wait: RestartWait,
}

#[derive(Default)]
pub(crate) struct Driver {
    changes: Option<Receiver<Change>>,
    runs: u64,
    opening: Option<open_app::Opening>,
    pub(crate) enrollment: enrollment::Driver,
    #[cfg(test)]
    pub(crate) open_stub: Option<std::sync::mpsc::Sender<OpenRequest>>,
    /// The system a test opens Alfonso as if on; none is this computer's.
    #[cfg(test)]
    pub(crate) plays_system: Option<alfonso_core::doctor::inputs::System>,
    #[cfg(not(test))]
    job: Option<process::Job>,
    #[cfg(any(feature = "tooling", test))]
    replay: Option<Replay>,
    #[cfg(test)]
    pub(crate) invocation: Option<Vec<String>>,
    /// Which `ck` the last start asked for.
    #[cfg(test)]
    pub(crate) invoked: Option<Ck>,
    #[cfg(test)]
    pub(crate) live_attempts: usize,
}

fn live_only<T>(run: Run, start: impl FnOnce() -> T) -> Option<T> {
    run.read_live(|| run.own_window(start)).flatten()
}

impl Driver {
    pub(crate) fn show_resumed(
        &mut self,
        data: &mut Data,
        owner: WindowId,
        flow: alfonso_core::add_computer::Flow,
    ) -> bool {
        if Self::reopens_current(data)
            || Shown::peek(&data.setup).as_ref().is_some_and(Read::running)
        {
            return false;
        }
        self.runs += 1;
        let mut read = Read::new(Entry::RunAgain, self.runs);
        read.stop(Stopped::Exit(Some(0)));
        read.enrollment = Some(enrollment::Session::resumed(owner, flow));
        self.changes = None;
        *data.setup = Some(read);
        true
    }

    /// Settings opens an active run without starting another one. Once
    /// setup has reported its result, a press can request the next run.
    pub(crate) fn reopens_current(data: &Data) -> bool {
        Shown::peek(&data.setup).as_ref().is_some_and(|read| {
            read.waiting_for_restart()
                || read.review_pending()
                || (read.running() && !RestartWait::can_wait(&read.state))
        })
    }

    /// Keeps the admitted start until the previous child exits. Only a run
    /// that already reported its result may hold up a new start this way.
    pub(crate) fn wait_to_start(data: &mut Data, start: Start, owner: WindowId, now: f64) -> bool {
        let before = crate::shown::write_stamp();
        Shown::apply(&mut data.setup, |read| {
            let Some(read) = read else { return false };
            if !read.running() || read.waiting_for_restart() || !RestartWait::can_wait(&read.state)
            {
                return false;
            }
            read.restart = Some(Pending {
                start,
                owner,
                wait: RestartWait::new(now),
            });
            true
        });
        crate::shown::write_stamp() != before
    }

    pub(crate) fn restart_owner(data: &Data) -> Option<WindowId> {
        Some(Shown::peek(&data.setup).as_ref()?.restart?.owner)
    }

    pub(crate) fn cancel_restart(data: &mut Data, owner: WindowId) {
        if Self::restart_owner(data) == Some(owner) {
            Self::take_restart(data);
            alfonso_core::log_line!(
                "setup: dropped a waiting start because its window or sheet closed"
            );
        }
    }

    fn take_restart(data: &mut Data) {
        Shown::apply(&mut data.setup, |read| {
            read.as_mut()
                .is_some_and(|read| read.restart.take().is_some())
        });
    }

    /// Moves a waiting start on and returns the one time to wake for it,
    /// unless the next update will come from the child's exit.
    pub(crate) fn poll_restart(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        now: f64,
    ) -> Option<f64> {
        let read = Shown::peek(&data.setup).as_ref()?;
        let mut pending = read.restart?;
        match pending.wait.poll(now, read.running()) {
            RestartAction::WaitUntil(deadline) => Some(deadline),
            RestartAction::EndPrevious => {
                if let Some(read) = Shown::quiet(&mut data.setup) {
                    read.restart = Some(pending);
                }
                #[cfg(not(test))]
                if let Some(job) = &mut self.job {
                    job.end_child();
                }
                None
            }
            RestartAction::WaitForExit => None,
            RestartAction::Start => {
                if !self.start(data, live, run, pending.start) {
                    Self::take_restart(data);
                }
                None
            }
        }
    }

    /// Starts setup from `entry`. Only a press the input gate admitted calls
    /// this. A scene or a test passes a recording, which plays in place of
    /// `ck`; a look-only window without one starts nothing.
    pub(crate) fn start(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        start: Start,
    ) -> bool {
        if Shown::peek(&data.setup).as_ref().is_some_and(Read::running) {
            return false;
        }
        let Start {
            entry,
            parent_window,
            recording,
        } = start;
        let (send, changes) = channel();
        let out = Out {
            send,
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        };
        let (which, argv) = command(run.is_setup(), entry, parent_window);
        self.runs += 1;
        let number = self.runs;

        #[cfg(any(feature = "tooling", test))]
        if let Some(recording) = recording {
            let mut feed = Feed::new("setup", out, number, false, heard);
            *data.setup = Some(Read::new(entry, number));
            self.changes = Some(changes);
            recording.replay(&mut feed);
            #[cfg(not(test))]
            {
                self.job = None;
            }
            self.replay = Some(Replay {
                feed: Some(feed),
                #[cfg(test)]
                inputs: Vec::new(),
            });
            #[cfg(test)]
            {
                self.invocation = Some(argv);
                self.invoked = Some(which);
            }
            #[cfg(not(test))]
            let _ = (which, argv);
            self.take(data);
            return true;
        }
        #[cfg(not(any(feature = "tooling", test)))]
        let _ = recording;

        #[cfg(not(test))]
        let started = live_only(run, || {
            let Some(live) = live else { return false };
            alfonso_core::log_line!("setup: starting ck setup ({})", entry.name());
            self.job = Some(process::start(
                live,
                Feed::new("setup", out, number, true, heard),
                which,
                argv,
                process::Child::Setup,
            ));
            #[cfg(feature = "tooling")]
            {
                self.replay = None;
            }
            self.changes = Some(changes);
            *data.setup = Some(Read::new(entry, number));
            true
        })
        .unwrap_or(false);
        #[cfg(test)]
        let started = live_only(run, || {
            let _ = (out, changes, argv);
            self.invoked = Some(which);
            self.live_attempts += 1;
            false
        })
        .unwrap_or(false);
        started
    }

    /// Writes `input` on setup's input. The caller has had the press that
    /// makes it admitted at the input gate. An answer goes only to the
    /// request setup has open, once.
    pub(crate) fn send(&mut self, data: &mut Data, input: Input<'_>) -> bool {
        let Some(read) = Shown::peek(&data.setup) else {
            return false;
        };
        if !read.running() {
            return false;
        }
        let id = match &input {
            Input::Answer { id, .. } | Input::Choices { id, .. } | Input::Words { id, .. } => {
                Some((*id).clone())
            }
            Input::Stop => None,
        };
        if let Some(id) = &id
            && read.state.open().is_none_or(|open| open.id() != id)
        {
            return false;
        }
        let Ok(line) = stdin_line(&input) else {
            alfonso_core::log_line!("setup: an answer was too long to send");
            return false;
        };
        drop(input);
        if !self.write(line) {
            return false;
        }
        if let Some(id) = id {
            Shown::apply(&mut data.setup, |read| {
                read.as_mut().is_some_and(|read| read.state.answered(&id))
            });
        }
        true
    }

    fn write(&mut self, line: StdinLine) -> bool {
        #[cfg(any(feature = "tooling", test))]
        if let Some(replay) = &mut self.replay {
            #[cfg(test)]
            replay.inputs.push(line);
            #[cfg(not(test))]
            let _ = (replay, line);
            return true;
        }
        #[cfg(not(test))]
        if let Some(job) = &self.job {
            return job.send(line);
        }
        #[cfg(test)]
        drop(line);
        false
    }

    /// Plays more of a recorded run: the lines after those already played,
    /// up to `through`, then the exit if `exit` is given.
    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn advance(
        &mut self,
        data: &mut Data,
        stdout: &'static str,
        from: usize,
        through: usize,
        exit: Option<i32>,
    ) {
        let Some(feed) = self.replay.as_mut().and_then(|replay| replay.feed.as_mut()) else {
            return;
        };
        for line in stdout.lines().take(through).skip(from) {
            let decoded = feed.decode(line.as_bytes());
            feed.line(decoded);
        }
        if let Some(exit) = exit {
            feed.stop(Stopped::Exit(Some(exit)));
        }
        self.take(data);
    }

    /// The lines a recorded run was sent, oldest first.
    #[cfg(test)]
    pub(crate) fn take_inputs(&mut self) -> Vec<StdinLine> {
        self.replay
            .as_mut()
            .map_or_else(Vec::new, |replay| std::mem::take(&mut replay.inputs))
    }

    /// Applies what the run said since the last poll.
    pub(crate) fn take(&self, data: &mut Data) -> bool {
        let before = crate::shown::write_stamp();
        if let Some(changes) = &self.changes {
            while let Ok(change) = changes.try_recv() {
                #[cfg(any(feature = "tooling", test))]
                crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
                #[cfg(not(any(feature = "tooling", test)))]
                (change.apply)(data, 0);
            }
        }
        crate::shown::write_stamp() != before
    }

    /// Forgets a run that has ended, once its sheet closes. A run still at
    /// work keeps going: closing its sheet doesn't stop setup, and opening
    /// it again from Settings shows the same run.
    pub(crate) fn forget_ended(&mut self, data: &mut Data) {
        if Shown::peek(&data.setup).as_ref().is_some_and(|read| {
            !read.running() && !read.waiting_for_restart() && !read.review_pending()
        }) {
            *data.setup = None;
            self.changes = None;
            #[cfg(any(feature = "tooling", test))]
            {
                self.replay = None;
            }
        }
    }
}
