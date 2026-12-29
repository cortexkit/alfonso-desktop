//! Runs `ck hub join --stream` from the installed `ck`, which joins this
//! computer to another main computer, and hands its lines to
//! [`Data::main_computer`]. When it starts, what it is answered and what it
//! means is core's (`panes::computers::main_computer`); this file carries out
//! what core asks for. There is one run for the whole app, whichever windows
//! show it.
//!
//! The program asks before it changes anything, and a join it has begun
//! belongs to CortexKit: nothing here ends the program. Letting go of its
//! input, as the app also does when it quits, answers a question with "Not
//! now" and leaves a confirmed join at work.
//!
//! It also runs `ck hub move`, which makes another computer the main one once
//! the old one was removed from the account (`panes::computers::hub_move`).
//! That program takes no input and says everything at its end, up to 15
//! minutes later, and the app never ends it either.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use alfonso_core::panes::computers::main_computer::{Next, Note};
use alfonso_core::panes::update::cant_start;
use alfonso_core::setup::hub_move::{self, End};
use alfonso_core::setup::inputs::stdin_line;
use alfonso_core::setup::join::Event;

#[cfg(not(test))]
use super::setup::process::{self, Child};
use super::setup::{Feed, Said, Stopped};
use super::{Change, Data, Live, Out};
use crate::instance::Run;
use crate::shown::Shown;

/// What a test plays in place of `ck`. Without lines to play, the program
/// stays silent.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Script {
    /// The arguments of every start.
    pub(crate) started: Vec<Vec<String>>,
    /// Every line written on the program's input.
    pub(crate) written: Vec<String>,
    /// How often the input was closed.
    pub(crate) closed: usize,
    feed: Option<Feed<Event>>,
}

pub(crate) struct Driver {
    send: Sender<Change>,
    changes: Receiver<Change>,
    #[cfg(not(test))]
    job: Option<process::Job>,
    #[cfg(test)]
    pub(crate) script: Option<Script>,
    /// How often a program would have started with no script.
    #[cfg(test)]
    pub(crate) live_attempts: usize,
    /// A test looks at the app as it is beside a `ck` too old for this step.
    #[cfg(test)]
    pub(crate) switched_off: bool,
    /// When the driver first looked at the clock, from which core's times
    /// count. The windows' own clocks can't be compared with each other.
    origin: Option<Instant>,
    /// The note as the app's folder holds it; none before it was read.
    pub(crate) kept: Option<Option<Note>>,
}

impl Default for Driver {
    fn default() -> Self {
        let (send, changes) = channel();
        Self {
            send,
            changes,
            #[cfg(not(test))]
            job: None,
            #[cfg(test)]
            script: None,
            #[cfg(test)]
            live_attempts: 0,
            #[cfg(test)]
            switched_off: false,
            origin: None,
            kept: None,
        }
    }
}

fn heard(data: &mut Data, number: u64, said: Said<Event>) {
    Shown::apply(&mut data.main_computer, |held| match said {
        Said::Line(line) => held.heard(number, line),
        Said::Stopped(Stopped::Exit(code)) => held.process_ended(number, code),
        Said::Stopped(stopped) => stopped
            .failure()
            .is_some_and(|failure| held.cant_start(number, cant_start(failure))),
    });
}

/// Takes what became of the move `number`: its end, or why the program
/// couldn't be started.
fn moved(data: &mut Data, number: u64, came_to: Result<End, &'static str>) {
    alfonso_core::log_line!(
        "main computer: the move ended: {}",
        match &came_to {
            Ok(End::Done { .. }) => "done",
            Ok(End::GoesOn { .. }) => "it goes on by itself",
            Ok(End::Declined) => "declined",
            Ok(End::Failed { .. }) => "refused",
            Ok(End::Unknown) => "its outcome isn't known",
            Err(_) => "ck wasn't started",
        }
    );
    Shown::apply(&mut data.hub_move, |held| match came_to {
        Ok(end) => held.ended(number, end),
        Err(words) => held.not_started(number, words),
    });
}

impl Driver {
    /// Whether this app runs the program: only the person's own live window
    /// does. A window a script drives, a sample, a scene and the setup
    /// program run nothing, and then nothing is decided for them either.
    pub(crate) fn runs(&self, live: Option<&Live>, run: Run) -> bool {
        #[cfg(test)]
        if self.script.is_some() {
            return true;
        }
        let own = run.read_live(|| run.own_window(|| ())).flatten().is_some();
        own && live.is_some() && !run.is_setup()
    }

    /// `now` as core counts it.
    pub(crate) fn seconds(&mut self, now: Instant) -> f64 {
        let origin = *self.origin.get_or_insert(now);
        now.saturating_duration_since(origin).as_secs_f64()
    }

    /// Carries out what core asked for, in order.
    pub(crate) fn carry_out(&mut self, live: Option<&Live>, next: Vec<Next>) {
        for next in next {
            match &next {
                Next::Start { number, args } => self.start(live, *number, args.clone()),
                Next::Answer { .. } | Next::Stop => self.write(&next),
                Next::Close => self.close(),
            }
        }
    }

    fn out(&self, live: Option<&Live>) -> Out {
        Out {
            send: self.send.clone(),
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        }
    }

    /// Runs the move `number`, which makes the computer `fingerprint` the
    /// main one, once.
    pub(crate) fn start_move(&mut self, live: Option<&Live>, number: u64, fingerprint: &str) {
        let args = hub_move::args(fingerprint);
        #[cfg(test)]
        {
            let _ = (live, number);
            match &mut self.script {
                Some(script) => script.started.push(args),
                None => self.live_attempts += 1,
            }
        }
        #[cfg(not(test))]
        if let Some(live) = live {
            use super::ck::{self, NotRun};
            use alfonso_core::panes::doctor::StartFailure;
            alfonso_core::log_line!("main computer: starting ck hub move, move {number}");
            let out = self.out(Some(live));
            live.runtime.spawn(async move {
                let came_to = match ck::answer_with_reason(args).await {
                    Ok(said) => Ok(hub_move::end(said.code, &said.stdout, &said.stderr)),
                    Err(NotRun::NotFound(paths)) => Err(cant_start(StartFailure::NotFound(&paths))),
                    Err(NotRun::CantStart(path)) => Err(cant_start(StartFailure::CantStart(&path))),
                };
                out.change(move |data| moved(data, number, came_to));
            });
        }
    }

    fn start(&mut self, live: Option<&Live>, number: u64, args: Vec<String>) {
        let out = self.out(live);
        #[cfg(test)]
        {
            if let Some(script) = &mut self.script {
                script.started.push(args);
                script.feed = Some(Feed::new("main computer", out, number, false, heard));
            } else {
                self.live_attempts += 1;
            }
        }
        #[cfg(not(test))]
        if let Some(live) = live {
            use alfonso_core::setup::inputs::Ck;
            alfonso_core::log_line!("main computer: starting ck hub join, run {number}");
            let feed = Feed::new("main computer", out, number, true, heard);
            // The run before it loses its input with its job.
            self.job = Some(process::start(
                live,
                feed,
                Ck::Installed,
                args,
                Child::JoinsComputer,
            ));
        }
    }

    fn write(&mut self, next: &Next) {
        let Some(Ok(line)) = next.input().map(|input| stdin_line(&input)) else {
            return;
        };
        #[cfg(test)]
        if let Some(script) = &mut self.script {
            let line = std::str::from_utf8(line.as_bytes()).expect("a line of text");
            script.written.push(line.trim_end().to_owned());
        }
        #[cfg(not(test))]
        if let Some(job) = &self.job
            && !job.send(line)
        {
            alfonso_core::log_line!("main computer: an answer found no program");
        }
    }

    fn close(&mut self) {
        #[cfg(test)]
        if let Some(script) = &mut self.script {
            script.closed += 1;
        }
        #[cfg(not(test))]
        {
            self.job = None;
        }
    }

    /// Applies what the program said since the last poll.
    pub(crate) fn take(&mut self, data: &mut Data) -> bool {
        let before = crate::shown::write_stamp();
        while let Ok(change) = self.changes.try_recv() {
            #[cfg(any(feature = "tooling", test))]
            crate::poll_log::arrival(change.producer, || (change.apply)(data, 0));
            #[cfg(not(any(feature = "tooling", test)))]
            (change.apply)(data, 0);
        }
        crate::shown::write_stamp() != before
    }

    /// Plays the end of the move `number`.
    #[cfg(test)]
    pub(crate) fn play_move(&mut self, number: u64, exit: i32, stdout: &str, stderr: &str) {
        let end = hub_move::end(Some(exit), stdout.as_bytes(), stderr.as_bytes());
        self.out(None)
            .change(move |data| moved(data, number, Ok(end)));
    }

    /// Plays the lines `from` to `through` of `stdout`, then the exit if
    /// there is one.
    #[cfg(test)]
    pub(crate) fn play(&mut self, stdout: &str, from: usize, through: usize, exit: Option<i32>) {
        let Some(feed) = self.script.as_mut().and_then(|script| script.feed.as_mut()) else {
            panic!("no program to play");
        };
        for line in stdout.lines().take(through).skip(from) {
            let line = feed.decode(line.as_bytes());
            feed.line(line);
        }
        if let Some(exit) = exit {
            feed.stop(Stopped::Exit(Some(exit)));
        }
    }
}
