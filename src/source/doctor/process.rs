use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;

use alfonso_core::doctor::check::{GroupOutcome, Section};
use alfonso_core::doctor::inputs::{System, ck_candidates};
use tokio::io::BufReader;
use tokio::process::{ChildStdout, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::line::{Line as Bounded, Lines};
use super::{Event, Feed, GroupEvent, Line, Live, Phase, Stopped};

pub(super) struct Job {
    cancel: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl Job {
    pub(super) fn cancel(&mut self) {
        self.cancel.take();
    }
}

pub(super) fn start(live: &Live, previous: Option<Job>, mut feed: Feed, args: Vec<String>) -> Job {
    let (cancel, mut cancelled) = oneshot::channel();
    let task = live.runtime.spawn(async move {
        if let Some(mut previous) = previous {
            previous.cancel();
            let _ = previous.task.await;
        }
        if cancelled.try_recv() == Err(oneshot::error::TryRecvError::Empty) {
            check(&mut feed, &mut cancelled, args).await;
        }
    });
    Job {
        cancel: Some(cancel),
        task,
    }
}

fn candidates() -> Vec<String> {
    let system = if cfg!(target_os = "windows") {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::MacOs
    } else {
        System::Linux
    };
    let variable = if system == System::Windows {
        "LOCALAPPDATA"
    } else {
        "XDG_DATA_HOME"
    };
    ck_candidates(
        system,
        std::env::var(variable).ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

async fn check(feed: &mut Feed, cancelled: &mut oneshot::Receiver<()>, args: Vec<String>) {
    let paths = candidates();
    let found = paths.iter().enumerate().find(|(_, path)| {
        !matches!(Path::new(path).symlink_metadata(), Err(err) if err.kind() == ErrorKind::NotFound)
    });
    let Some((index, path)) = found else {
        alfonso_core::log_line!("doctor: ck not found; no check started");
        feed.stop(Stopped::NotFound(paths));
        return;
    };
    let mut command = Command::new(path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(super::CHECK_KILL_ON_DROP);
    // Windows' CREATE_NO_WINDOW: a console program started by an app with no
    // console would otherwise open one of its own.
    #[cfg(windows)]
    command.creation_flags(1 << 27);
    alfonso_core::log_line!("doctor: starting ck (candidate {})", index + 1);
    let mut child = match crate::source::ck::spawn(&mut command) {
        Ok(child) => child,
        Err(err) => {
            alfonso_core::log_line!("doctor: ck could not start: {err}");
            feed.stop(Stopped::CantStart(path.clone()));
            return;
        }
    };
    let stdout = child.stdout.take().expect("the check has piped stdout");
    let mut counts = Tally::default();
    let exit = tokio::select! {
        biased;
        _ = &mut *cancelled => None,
        () = read(stdout, feed, &mut counts) => {
            tokio::select! {
                biased;
                _ = cancelled => None,
                status = child.wait() => Some(status.ok().and_then(|status| status.code())),
            }
        }
    };
    let Tally {
        attention,
        fine,
        no_checks,
        ..
    } = counts;
    match exit {
        Some(code) => {
            alfonso_core::log_line!(
                "doctor: ck ended (exit {code:?}; {attention} attention, {fine} fine, {no_checks} no checks)"
            );
            feed.stop(Stopped::Exit(code));
        }
        None => {
            // Kill and reap this child before a later check can start.
            let _ = child.kill().await;
            let code = child.wait().await.ok().and_then(|status| status.code());
            alfonso_core::log_line!(
                "doctor: ck cancelled (exit {code:?}; {attention} attention, {fine} fine, {no_checks} no checks)"
            );
        }
    }
}

async fn read(stdout: ChildStdout, feed: &mut Feed, counts: &mut Tally) {
    let mut reader = Lines::new(BufReader::new(stdout));
    let mut skipped = false;
    while let Ok(line) = reader.next().await {
        match line {
            Bounded::Bytes(bytes) => {
                let line = feed.decode(bytes);
                counts.observe(&line);
                if !feed.line(line) {
                    return;
                }
            }
            Bounded::Oversize => {
                if !std::mem::replace(&mut skipped, true) {
                    alfonso_core::log_line!("doctor: skipped a check line over 4 MiB");
                }
            }
            Bounded::Eof => return,
        }
    }
}

#[derive(Default)]
struct Tally {
    attention: u64,
    fine: u64,
    no_checks: u64,
    ended: bool,
}

impl Tally {
    fn observe(&mut self, line: &Line) {
        if self.ended {
            return;
        }
        match line.as_ref().map(|line| &line.event) {
            Ok(Event::Group(line)) if line.phase == Phase::Check => match &line.event {
                GroupEvent::Finding(finding) => match finding.section {
                    Section::Attention => self.attention += 1,
                    Section::Fine => self.fine += 1,
                    Section::Other(_) => {}
                },
                GroupEvent::End {
                    outcome: GroupOutcome::NoChecks,
                    ..
                } => self.no_checks += 1,
                _ => {}
            },
            Ok(Event::End(event)) => {
                self.ended = true;
                if let Some(report) = &event.check {
                    self.attention = report.counts.attention;
                    self.fine = report.counts.fine;
                    self.no_checks = report.counts.no_checks;
                }
            }
            _ => {}
        }
    }
}
