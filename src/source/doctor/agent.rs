//! An interactive doctor owns one child and one view of its stream.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use alfonso_core::doctor::agent::{AgentStep, NestedFixUpdate};
use alfonso_core::doctor::inputs::{AgentInput, StdinLine, agent_args, stdin_line};
use alfonso_core::doctor::{Event, Mode, decode_line};
use alfonso_core::panes::doctor::talk::{Column, Talk};
use tokio::process::Command;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::{Change, Data, Live, Out, live_only};
use crate::instance::Run;
use crate::shown::Shown;

const CLEANUP_GRACE: Duration = Duration::from_secs(10);

fn agent_command(path: &Path, args: Vec<String>) -> Command {
    let mut command = Command::new(path);
    // The closed pipe lets the doctor program remove its report files and
    // finish an approved fix, even when the app and its runtime are quitting.
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(1 << 27); // CREATE_NO_WINDOW
    command
}

fn close_input<T>(stdin: T, talk: &Talk) -> Option<Duration> {
    drop(stdin);
    (!talk.approved_fix_unfinished()).then_some(CLEANUP_GRACE)
}

async fn ready_to_start(
    previous: Option<JoinHandle<()>>,
    cancelled: &mut oneshot::Receiver<()>,
) -> bool {
    if let Some(task) = previous {
        let _ = task.await;
    }
    cancelled.try_recv() == Err(oneshot::error::TryRecvError::Empty)
}

struct Feed {
    talk: Talk,
    shown: Column,
    nested_fix_running: bool,
    out: Option<Out>,
    live: bool,
    skipped: bool,
    busy: bool,
}

impl Feed {
    fn new(out: Out, live: bool) -> Self {
        Self {
            talk: Talk::default(),
            shown: Column::default(),
            nested_fix_running: false,
            out: Some(out),
            live,
            skipped: false,
            busy: false,
        }
    }

    fn skipped(&mut self) {
        if !std::mem::replace(&mut self.skipped, true) && self.live {
            alfonso_core::log_line!("doctor talk: skipped an unreadable or oversized line");
        }
    }

    fn line(&mut self, bytes: &[u8]) -> bool {
        let mut line = decode_line(Mode::Agent, bytes);
        if let Ok(line) = &mut line {
            if let Event::Error(error) = &mut line.event
                && error.code.as_deref() == Some("busy")
            {
                // A second question can't leave while an answer is running.
                // Log an unexpected refusal, but never treat it as a new step.
                if !std::mem::replace(&mut self.busy, true) && self.live {
                    alfonso_core::log_line!("doctor talk: unexpected refusal (busy)");
                }
                error.retry = None;
            }
        } else {
            self.skipped();
        }
        let before = step_name(self.talk.step());
        let fix = self.talk.apply(line);
        self.publish(before, fix)
    }

    fn sent(&mut self, input: &AgentInput<'_>) -> bool {
        let before = step_name(self.talk.step());
        self.talk.record_sent(input) && self.publish(before, None)
    }

    fn ended(&mut self, exit: Option<i32>) {
        if self.live {
            alfonso_core::log_line!("doctor talk: ended (exit {exit:?})");
        }
        let before = step_name(self.talk.step());
        self.talk.process_ended(exit);
        self.publish(before, None);
    }

    fn publish(&mut self, before: &'static str, fix: Option<NestedFixUpdate>) -> bool {
        let after = step_name(self.talk.step());
        if before != after && self.live {
            alfonso_core::log_line!("doctor talk: {after}");
        }
        let Some(out) = &self.out else { return true };
        let column = self.talk.column();
        let column = (column != self.shown).then(|| {
            self.shown = column.clone();
            column
        });
        let running = self.talk.nested_fix_running();
        let running = (running != self.nested_fix_running).then(|| {
            self.nested_fix_running = running;
            running
        });
        if column.is_none() && running.is_none() && fix.is_none() {
            return true;
        }
        let live = self.live;
        let fix_at = fix.as_ref().and_then(|_| live.then(crate::state::now_ms));
        out.change(move |data| {
            if let Some(column) = column {
                *data.doctor_talk = Some(column);
            }
            if running.is_some() || fix.is_some() {
                Shown::apply(&mut data.doctor, |read| {
                    let Some(read) = read else { return false };
                    let session = &mut read.fix.session;
                    let changed = running.is_some_and(|running| session.set_nested_fix_running(running));
                    let at = fix_at.or(read.ended_at).unwrap_or_default();
                    let kept = match fix {
                        Some(NestedFixUpdate::Result(row)) => session.observe_nested_result(
                            &read.state, &row, at, || {
                                if live {
                                    alfonso_core::log_line!("doctor: skipped a fix result for a finding the window does not hold");
                                }
                            },
                        ),
                        Some(NestedFixUpdate::CheckAfter(groups)) => {
                            session.observe_nested_check(&read.state, groups, at)
                        }
                        None => false,
                    };
                    changed || kept
                });
            }
        })
    }
}

fn step_name(step: &AgentStep) -> &'static str {
    match step {
        AgentStep::Waiting => "waiting",
        AgentStep::NeedsSetup { .. } => "setup needed",
        AgentStep::SettingUp { .. } => "setting up",
        AgentStep::NeedsSignin(_) => "sign-in needed",
        AgentStep::NeedsConsent(_) => "consent needed",
        AgentStep::Ready => "ready",
        AgentStep::Answering => "answering",
        AgentStep::Ended => "ended",
    }
}

/// The same input availability check precedes both pipes. Encoding happens
/// only once and neither writer examines or formats the line as text.
fn allowed_line(feed: &Feed, input: &AgentInput<'_>) -> Option<StdinLine> {
    if !feed.talk.allows(input) {
        return None;
    }
    stdin_line(input).ok()
}

#[cfg(any(feature = "tooling", test))]
struct Recording {
    feed: Feed,
    #[cfg(test)]
    inputs: Vec<StdinLine>,
}

#[derive(Default)]
pub(crate) struct Driver {
    changes: Option<Receiver<Change>>,
    generation: u64,
    #[cfg(any(feature = "tooling", test))]
    record_next: bool,
    #[cfg(any(feature = "tooling", test))]
    recording: Option<Recording>,
    // Retain the task after a close so a quick reopen waits for its child.
    #[cfg(not(test))]
    job: Option<child::Job>,
    #[cfg(test)]
    live_attempts: usize,
    #[cfg(test)]
    pub(crate) invocation: Option<super::Invocation>,
}

impl Driver {
    pub(crate) fn restart(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        parent: Option<usize>,
        from: Option<&str>,
    ) {
        #[cfg(any(feature = "tooling", test))]
        {
            self.record_next = self.recording.is_some();
        }
        self.start(data, live, run, parent, from);
    }

    pub(crate) fn start(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        parent: Option<usize>,
        from: Option<&str>,
    ) {
        self.close(data);
        let (send, changes) = channel();
        let out = Out {
            send,
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        };
        let args = agent_args(from, parent);
        #[cfg(any(feature = "tooling", test))]
        if std::mem::take(&mut self.record_next) {
            #[cfg(test)]
            {
                self.invocation = Some(super::Invocation::capture(args));
            }
            self.recording = Some(Recording {
                feed: Feed::new(out, false),
                #[cfg(test)]
                inputs: Vec::new(),
            });
            self.open(data, changes);
            return;
        }
        #[cfg(not(test))]
        live_only(run, || {
            if let Some(live) = live {
                self.job = Some(child::start(
                    live,
                    self.job.take(),
                    Feed::new(out, true),
                    args,
                ));
                self.open(data, changes);
            }
        });
        #[cfg(test)]
        {
            live_only(run, || self.live_attempts += 1);
        }
    }

    fn open(&mut self, data: &mut Data, changes: Receiver<Change>) {
        self.generation = self.generation.wrapping_add(1);
        self.changes = Some(changes);
        *data.doctor_talk = Some(Column::default());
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

    pub(super) fn close(&mut self, data: &mut Data) {
        self.changes = None;
        #[cfg(any(feature = "tooling", test))]
        {
            self.recording = None;
        }
        #[cfg(not(test))]
        if let Some(job) = &mut self.job {
            job.cancel();
        }
        if Shown::peek(&data.doctor_talk).is_some() {
            *data.doctor_talk = None;
        }
        Shown::apply(&mut data.doctor, |read| {
            read.as_mut()
                .is_some_and(|read| read.fix.session.set_nested_fix_running(false))
        });
    }

    pub(crate) fn identity(&self) -> String {
        format!("talk-{}", self.generation)
    }

    pub(crate) fn send(&mut self, input: AgentInput<'_>) -> bool {
        #[cfg(any(feature = "tooling", test))]
        if let Some(recording) = &mut self.recording {
            let Some(line) = allowed_line(&recording.feed, &input) else {
                return false;
            };
            #[cfg(test)]
            recording.inputs.push(line);
            #[cfg(not(test))]
            drop(line);
            return recording.feed.sent(&input);
        }
        #[cfg(not(test))]
        if let Some(job) = &self.job {
            return job.send(input);
        }
        false
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn record_next(&mut self) {
        self.record_next = true;
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn recorded_line(&mut self, bytes: &[u8]) -> bool {
        self.recording.as_mut().is_some_and(|rec| {
            if bytes.len() > super::line::LIMIT {
                rec.feed.skipped();
                true
            } else {
                rec.feed.line(bytes)
            }
        })
    }

    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn historical_input(&mut self, input: &AgentInput<'_>) -> bool {
        self.recording
            .as_mut()
            .is_some_and(|rec| rec.feed.sent(input))
    }

    #[cfg(test)]
    pub(crate) fn take_recorded_inputs(&mut self) -> Vec<StdinLine> {
        self.recording
            .as_mut()
            .map_or_else(Vec::new, |rec| std::mem::take(&mut rec.inputs))
    }
}

pub(crate) fn parent_window(_s: &crate::state::App) -> Option<usize> {
    #[cfg(windows)]
    {
        use rune::raw_window_handle::RawWindowHandle;
        _s.window_place
            .native_window()?
            .with_raw_handle(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as usize),
                _ => None,
            })
            .ok()
            .flatten()
    }
    #[cfg(not(windows))]
    None
}

#[cfg(not(test))]
mod child {
    use std::io::ErrorKind;
    use std::path::Path;
    use std::pin::Pin;
    use std::time::Duration;

    use alfonso_core::doctor::inputs::{ApiKey, System, ck_candidates};
    use tokio::io::{AsyncBufRead, AsyncWriteExt, BufReader};
    use tokio::process::{Child, ChildStdin};
    use tokio::sync::mpsc;
    use tokio::time::Sleep;

    use super::super::line::{Line, Lines};
    use super::{
        AgentInput, Feed, JoinHandle, Live, agent_command, allowed_line, close_input, oneshot,
        ready_to_start,
    };

    pub(super) struct Job {
        cancel: Option<oneshot::Sender<()>>,
        inputs: mpsc::Sender<Input>,
        task: JoinHandle<()>,
    }

    impl Job {
        pub(super) fn cancel(&mut self) {
            self.cancel.take();
        }

        pub(super) fn send(&self, input: AgentInput<'_>) -> bool {
            self.cancel.is_some() && self.inputs.try_send(input.into()).is_ok()
        }
    }

    struct Input {
        arg: String,
        kind: Kind,
    }

    enum Kind {
        Setup,
        Key(ApiKey),
        Consent(bool),
        Ask,
        Stop,
    }

    impl From<AgentInput<'_>> for Input {
        fn from(input: AgentInput<'_>) -> Self {
            let (arg, kind) = match input {
                AgentInput::Setup => ("", Kind::Setup),
                AgentInput::ApiKey { provider, key } => (provider, Kind::Key(key)),
                AgentInput::Consent { accept } => ("", Kind::Consent(accept)),
                AgentInput::Ask { text } => (text, Kind::Ask),
                AgentInput::Stop => ("", Kind::Stop),
            };
            Self {
                arg: arg.to_owned(),
                kind,
            }
        }
    }

    impl Kind {
        fn input(self, arg: &str) -> AgentInput<'_> {
            match self {
                Self::Setup => AgentInput::Setup,
                Self::Key(key) => AgentInput::ApiKey { provider: arg, key },
                Self::Consent(accept) => AgentInput::Consent { accept },
                Self::Ask => AgentInput::Ask { text: arg },
                Self::Stop => AgentInput::Stop,
            }
        }
    }

    pub(super) fn start(
        live: &Live,
        previous: Option<Job>,
        mut feed: Feed,
        args: Vec<String>,
    ) -> Job {
        let (cancel, mut cancelled) = oneshot::channel();
        let (inputs, mut requested) = mpsc::channel(4);
        let task = live.runtime.spawn(async move {
            let previous = previous.map(|mut previous| {
                previous.cancel();
                previous.task
            });
            if ready_to_start(previous, &mut cancelled).await {
                talk(&mut feed, &mut cancelled, &mut requested, args).await;
            }
        });
        Job {
            cancel: Some(cancel),
            inputs,
            task,
        }
    }

    fn spawn(args: Vec<String>) -> Option<Child> {
        let (system, variable) = if cfg!(windows) {
            (System::Windows, "LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            (System::MacOs, "XDG_DATA_HOME")
        } else {
            (System::Linux, "XDG_DATA_HOME")
        };
        let paths = ck_candidates(
            system,
            std::env::var(variable).ok().as_deref(),
            std::env::var("HOME").ok().as_deref(),
        );
        let path = paths.iter().find(|path| {
            !matches!(Path::new(path).symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
        })?;
        crate::source::ck::spawn(&mut agent_command(Path::new(path), args)).ok()
    }

    async fn talk(
        feed: &mut Feed,
        cancelled: &mut oneshot::Receiver<()>,
        inputs: &mut mpsc::Receiver<Input>,
        args: Vec<String>,
    ) {
        let Some(mut child) = spawn(args) else {
            feed.ended(None);
            return;
        };
        alfonso_core::log_line!("doctor talk: started");
        let mut stdin = child.stdin.take().expect("talk stdin is piped");
        let stdout = child.stdout.take().expect("talk stdout is piped");
        let mut read = Lines::new(BufReader::new(stdout));
        let detached = loop {
            tokio::select! {
                biased;
                _ = &mut *cancelled => break true,
                input = inputs.recv() => {
                    let Some(input) = input else { break true };
                    let wrote = tokio::select! {
                        biased;
                        _ = &mut *cancelled => break true,
                        wrote = write(feed, input, &mut stdin) => wrote,
                    };
                    match wrote {
                        Ok(true) => (),
                        Ok(false) => break true,
                        Err(()) => break false,
                    }
                }
                frame = read.next() => match frame {
                    Ok(Line::Bytes(bytes)) => {
                        if !feed.line(bytes) { break true }
                    }
                    Ok(Line::Oversize) => feed.skipped(),
                    Ok(Line::Eof) | Err(_) => break false,
                }
            }
        };
        if detached {
            feed.out = None;
        }
        let grace = close_input(stdin, &feed.talk);
        inputs.close();
        while inputs.try_recv().is_ok() {}
        let exit = reap(&mut child, &mut read, feed, grace).await;
        feed.ended(exit.ok().and_then(|status| status.code()));
    }

    fn leave_fix_to_finish() {
        alfonso_core::log_line!("doctor talk: leaving the approved fix to finish");
    }

    async fn reap(
        child: &mut Child,
        read: &mut Lines<impl AsyncBufRead + Unpin>,
        feed: &mut Feed,
        grace: Option<Duration>,
    ) -> std::io::Result<std::process::ExitStatus> {
        let mut deadline = grace.map(|duration| Box::pin(tokio::time::sleep(duration)));
        if deadline.is_none() {
            leave_fix_to_finish();
        }
        let mut reading = true;
        loop {
            tokio::select! {
                status = child.wait() => return status,
                frame = read.next(), if reading => match frame {
                    // A confirmation may have raced the close. Continue to
                    // read it even after the window stops taking updates.
                    Ok(Line::Bytes(bytes)) => { feed.line(bytes); }
                    Ok(Line::Oversize) => feed.skipped(),
                    Ok(Line::Eof) | Err(_) => reading = false,
                },
                () = elapsed(&mut deadline) => {
                    if feed.talk.approved_fix_unfinished() {
                        deadline = None;
                        leave_fix_to_finish();
                    } else {
                        let _ = child.kill().await;
                        return child.wait().await;
                    }
                }
            }
        }
    }

    async fn elapsed(deadline: &mut Option<Pin<Box<Sleep>>>) {
        match deadline {
            Some(deadline) => deadline.as_mut().await,
            None => std::future::pending().await,
        }
    }

    async fn write(feed: &mut Feed, owned: Input, to: &mut ChildStdin) -> Result<bool, ()> {
        let input = owned.kind.input(&owned.arg);
        let Some(line) = allowed_line(feed, &input) else {
            return Ok(true);
        };
        to.write_all(line.as_bytes()).await.map_err(|_| ())?;
        Ok(feed.sent(&input))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::wire::Link;
    use tokio::io::BufReader;

    const QUESTION: &str =
        include_str!("../../../fixtures/ck-doctor-stream-v1/agent/question.stdout.jsonl");
    const SETUP: &str =
        include_str!("../../../fixtures/ck-doctor-stream-v1/agent/setup.stdout.jsonl");

    fn test_run() -> Run {
        Run::classify(false, false, false, true, false)
    }

    fn recording() -> (Driver, Data) {
        let (mut driver, mut data) = (Driver::default(), Data::new(Link::Connecting));
        driver.record_next();
        driver.start(&mut data, None, test_run(), None, None);
        (driver, data)
    }

    #[test]
    fn doctor_talk_recording_delivers_order_and_captures_only_available_inputs() {
        use alfonso_core::panes::doctor::talk::{Button, Card, Entry, SendState};

        let (mut driver, mut data) = recording();
        let mut lines = QUESTION.lines();
        let read = |driver: &mut Driver, data: &mut Data, line: &str| {
            assert!(driver.recorded_line(line.as_bytes()));
            driver.take(data);
        };
        assert!(!driver.send(AgentInput::Setup));
        read(&mut driver, &mut data, lines.next().unwrap());
        assert!(data.doctor_talk.as_ref().unwrap().entries.is_empty());
        read(&mut driver, &mut data, lines.next().unwrap());
        assert!(matches!(
            data.doctor_talk.as_ref().unwrap().card(),
            Some(Card::Consent { .. })
        ));
        assert!(driver.send(AgentInput::Consent { accept: true }));
        read(&mut driver, &mut data, lines.next().unwrap());
        assert!(driver.send(AgentInput::Ask {
            text: "First question"
        }));
        assert!(!driver.send(AgentInput::Ask {
            text: "A refused question"
        }));
        read(&mut driver, &mut data, lines.next().unwrap());
        let column = data.doctor_talk.as_ref().unwrap();
        assert_eq!(
            &column.entries[0],
            &Entry::Question("First question".into())
        );
        assert!(
            matches!(&column.entries[1], Entry::Text { markdown, writing: true } if markdown == "The local check is complete.")
        );
        assert_eq!(
            column.composer("Next").button,
            Button::Stop {
                next: SendState::Held
            }
        );
        assert!(driver.send(AgentInput::Stop));
        let inputs = driver.take_recorded_inputs();
        driver.recording.as_mut().unwrap().feed.ended(None);
        driver.take(&mut data);
        assert!(matches!(
            data.doctor_talk.as_ref().unwrap().card(),
            Some(Card::Ended { declined: false })
        ));
        assert!(
            inputs.iter().map(StdinLine::as_bytes).eq([
                br#"{"accept":true,"type":"consent"}"#.as_slice(),
                br#"{"text":"First question","type":"ask"}"#.as_slice(),
                br#"{"type":"stop"}"#.as_slice(),
            ]
            .into_iter()
            .map(|line| [line, b"\n"].concat())
            .collect::<Vec<_>>()
            .iter()
            .map(Vec::as_slice))
        );
    }

    #[test]
    fn doctor_talk_close_forgets_the_inbox_and_reopen_has_no_history() {
        let (mut driver, mut data) = recording();
        let identity = driver.identity();
        let mut lines = SETUP.lines();
        assert!(driver.recorded_line(lines.next().unwrap().as_bytes()));
        assert!(driver.recorded_line(lines.next().unwrap().as_bytes()));
        assert!(driver.send(AgentInput::Setup));
        driver.close(&mut data);
        driver.take(&mut data);
        assert!(data.doctor_talk.is_none());
        assert!(!driver.recorded_line(lines.next().unwrap().as_bytes()));
        assert!(driver.take_recorded_inputs().is_empty());

        driver.record_next();
        driver.start(&mut data, None, test_run(), None, None);
        assert_ne!(driver.identity(), identity);
        assert_eq!(data.doctor_talk.as_ref(), Some(&Column::default()));
        assert!(!driver.send(AgentInput::Setup));
    }

    #[test]
    fn doctor_talk_no_process_entry_for_look_only_sample_or_test() {
        for run in [
            Run::classify(true, false, false, false, false),
            Run::classify(false, true, false, false, false),
            Run::classify(false, false, true, false, false),
            test_run(),
        ] {
            let (mut driver, mut data) = (Driver::default(), Data::new(Link::Connecting));
            driver.start(&mut data, None, run, None, None);
            assert_eq!(driver.live_attempts, 0);
            assert!(data.doctor_talk.is_none());
        }
    }

    fn replay_to(through: usize) -> (Driver, Data) {
        let (mut driver, data) = recording();
        for (i, line) in QUESTION.lines().take(through).enumerate() {
            assert!(driver.recorded_line(line.as_bytes()));
            let input = match i {
                1 => AgentInput::Consent { accept: true },
                2 => AgentInput::Ask {
                    text: "What does the check say?",
                },
                _ => continue,
            };
            assert!(driver.historical_input(&input));
        }
        (driver, data)
    }

    struct Pipe<'a>(&'a std::cell::Cell<usize>);

    impl Drop for Pipe<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn doctor_talk_command_leaves_the_child_to_close_on_eof() {
        let command = agent_command(Path::new("unused"), agent_args(None, None));
        assert!(
            !command.get_kill_on_drop(),
            "dropping the runtime must not kill ck"
        );
    }

    #[test]
    fn doctor_talk_close_closes_stdin_once_and_arms_a_ten_second_last_resort() {
        // A regular command and an unanswered confirmation are both safe to
        // time out: neither authorises a fix.
        for through in [6, 10] {
            let (driver, _data) = replay_to(through);
            let talk = &driver.recording.as_ref().unwrap().feed.talk;
            let closes = std::cell::Cell::new(0);
            let late_kill = close_input(Pipe(&closes), talk);
            assert_eq!(closes.get(), 1);
            assert_eq!(late_kill, Some(Duration::from_secs(10)));
        }
    }

    #[test]
    fn doctor_talk_close_never_arms_a_kill_for_an_unfinished_approved_fix() {
        let (driver, _data) = replay_to(11);
        let talk = &driver.recording.as_ref().unwrap().feed.talk;
        let closes = std::cell::Cell::new(0);
        let late_kill = close_input(Pipe(&closes), talk);
        assert_eq!(closes.get(), 1);
        assert!(
            late_kill.is_none(),
            "closing armed a kill while an approved fix still owned the child"
        );
    }

    #[tokio::test]
    async fn doctor_talk_restart_waits_for_an_approved_fix_child_to_exit() {
        use std::future::{Future, poll_fn};
        use std::task::Poll;

        let (driver, _data) = replay_to(11);
        let talk = &driver.recording.as_ref().unwrap().feed.talk;
        let closes = std::cell::Cell::new(0);
        assert!(close_input(Pipe(&closes), talk).is_none());
        let (send_exit, exit) = oneshot::channel();
        let previous = tokio::spawn(async { exit.await.unwrap() });
        let (_keep_open, mut cancel) = oneshot::channel::<()>();
        let mut restart = std::pin::pin!(ready_to_start(Some(previous), &mut cancel));
        assert!(poll_fn(|cx| Poll::Ready(restart.as_mut().poll(cx).is_pending())).await);
        send_exit.send(()).unwrap();
        assert!(restart.await);
    }

    #[tokio::test]
    async fn doctor_talk_drops_oversize_lines_and_resumes_after_the_newline() {
        use super::super::line::{LIMIT, Line, Lines};

        let mut bytes = vec![b' '; LIMIT + 1];
        bytes.extend_from_slice(b"\nnext\nlast");
        let mut reader = Lines::new(BufReader::with_capacity(128, bytes.as_slice()));
        assert!(matches!(reader.next().await.unwrap(), Line::Oversize));
        assert!(matches!(reader.next().await.unwrap(), Line::Bytes(b"next")));
        assert!(matches!(reader.next().await.unwrap(), Line::Bytes(b"last")));
        assert!(matches!(reader.next().await.unwrap(), Line::Eof));
    }
}
