use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;

use alfonso_core::doctor::fix::{
    ConfirmOutcome, ConfirmationEvent, FixEvent, FixResult, SkipReason,
};
use alfonso_core::doctor::inputs::{System, ck_candidates, fix_args};
use alfonso_core::doctor::{Event, Line, Mode, decode_line};
use alfonso_core::panes::doctor::fix::Offer;
use tokio::io::BufReader;
use tokio::process::Command;
use tokio::sync::watch;

use super::super::line::{Line as Bounded, Lines};
use super::{FIX_KILL_ON_DROP, Feed, Live};

#[derive(Clone, Copy, Default)]
struct Control {
    stdin_closed: bool,
    detached: bool,
}

pub(super) struct Job {
    control: watch::Sender<Control>,
}

impl Job {
    pub(super) fn close_stdin(&self) {
        self.control
            .send_if_modified(|control| !std::mem::replace(&mut control.stdin_closed, true));
    }

    pub(super) fn detach(&self) {
        self.control
            .send_if_modified(|control| !std::mem::replace(&mut control.detached, true));
    }

    pub(super) fn finished(&self) -> bool {
        self.control.is_closed()
    }
}

pub(super) fn start(live: &Live, offer: Offer, parent_window: Option<usize>, feed: Feed) -> Job {
    let (control, changed) = watch::channel(Control::default());
    live.runtime.spawn(run(offer, parent_window, feed, changed));
    Job { control }
}

fn candidates() -> Vec<String> {
    let (system, variable) = if cfg!(windows) {
        (System::Windows, "LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        (System::MacOs, "XDG_DATA_HOME")
    } else {
        (System::Linux, "XDG_DATA_HOME")
    };
    ck_candidates(
        system,
        std::env::var(variable).ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

async fn run(
    offer: Offer,
    parent_window: Option<usize>,
    mut feed: Feed,
    mut changed: watch::Receiver<Control>,
) {
    let mut tally = Tally::default();
    let code = run_child(&offer, parent_window, &mut feed, &mut changed, &mut tally).await;
    let outcomes = tally
        .results
        .iter()
        .map(|(key, word)| format!("{key}={word}"))
        .collect::<Vec<_>>()
        .join(", ");
    alfonso_core::log_line!("doctor: fix ended (exit {code:?}; {outcomes})");
    // The driver may immediately start another run once this exit arrives.
    // Release the control receiver before publishing it.
    drop(changed);
    feed.exit(code);
}

async fn run_child(
    offer: &Offer,
    parent_window: Option<usize>,
    feed: &mut Feed,
    changed: &mut watch::Receiver<Control>,
    tally: &mut Tally,
) -> Option<i32> {
    let path = candidates().into_iter().find(|path| {
        !matches!(Path::new(path).symlink_metadata(), Err(err) if err.kind() == ErrorKind::NotFound)
    })?;
    let arguments = fix_args(&[offer.finding()], offer.risky(), false, parent_window).ok()?;
    let mut command = Command::new(path);
    command
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(FIX_KILL_ON_DROP);
    #[cfg(windows)]
    command.creation_flags(1 << 27);
    // A fix the person confirmed on the computer must run to its end, so
    // nothing here ends the child: not closing the doctor's window, not
    // quitting the app. `ck` itself drops a confirmation that is still
    // waiting when its stdin closes.
    let mut child = crate::source::ck::spawn(&mut command).ok()?;
    alfonso_core::log_line!("doctor: fix started ({})", offer.finding().key);
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("stdout was piped");
    let mut lines = Lines::new(BufReader::new(stdout));
    let mut listen = true;
    let mut detached = false;
    let mut logged_detach = false;
    let mut oversized = false;
    let mut unreadable = false;
    loop {
        let item = tokio::select! {
            control = changed.changed(), if listen => {
                listen = control.is_ok();
                let control = *changed.borrow_and_update();
                if !listen || control.stdin_closed || control.detached { stdin.take(); }
                detached = !listen || control.detached;
                tally.log_detached(detached, &mut logged_detach);
                continue;
            }
            item = lines.next() => item,
        };
        match item {
            Ok(Bounded::Bytes(bytes)) => {
                let line = decode_line(Mode::Fix, bytes);
                if line.is_err() && !std::mem::replace(&mut unreadable, true) {
                    alfonso_core::log_line!("doctor: skipped an unreadable fix line");
                }
                if feed.accepts(&line) {
                    tally.observe(&line);
                    tally.log_detached(detached, &mut logged_detach);
                    if !detached {
                        feed.line(line);
                    }
                }
            }
            Ok(Bounded::Oversize) => {
                if !std::mem::replace(&mut oversized, true) {
                    alfonso_core::log_line!("doctor: skipped a fix line over 4 MiB");
                }
            }
            Ok(Bounded::Eof) | Err(_) => break,
        }
    }
    drop(stdin);
    child.wait().await.ok().and_then(|status| status.code())
}

#[derive(Default)]
struct Tally {
    approved: bool,
    results: Vec<(String, &'static str)>,
}

impl Tally {
    fn observe(&mut self, line: &Line) {
        let Ok(line) = line else { return };
        let Event::Fix {
            command_id: None,
            event,
        } = &line.event
        else {
            return;
        };
        let (key, word) = match event {
            FixEvent::Confirmation(ConfirmationEvent::Result {
                outcome: ConfirmOutcome::Approved,
            })
            | FixEvent::Started { .. } => {
                self.approved = true;
                return;
            }
            FixEvent::Result { key, outcome, .. } => (
                key,
                match outcome {
                    FixResult::Fixed => "fixed",
                    FixResult::Refused => "refused",
                    FixResult::Failed => "failed",
                    FixResult::Changed => "changed",
                    FixResult::NoResult => "no_result",
                    FixResult::Other(_) => "unknown",
                },
            ),
            FixEvent::Skipped { key, reason, .. } => (
                key,
                match reason {
                    SkipReason::Gone => "gone",
                    SkipReason::Changed => "changed",
                    SkipReason::NoFix => "no_fix",
                    SkipReason::RiskyNeedsForce => "risky_needs_force",
                    SkipReason::Other(_) => "unknown",
                },
            ),
            _ => return,
        };
        self.results.push((key.clone(), word));
    }

    fn log_detached(&self, detached: bool, logged: &mut bool) {
        if detached && self.approved && !std::mem::replace(logged, true) {
            alfonso_core::log_line!("doctor: window closed; letting the approved fix finish");
        }
    }
}
