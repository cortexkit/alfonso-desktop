use std::process::Stdio;

use alfonso_core::panes::own_bot::Owner;
use alfonso_core::wire::bot_setup::relay_retry;
use alfonso_core::wire::bot_setup::{Event, Line, OpenPage, Outcome, RunReader, UnknownReason};
use tokio::io::BufReader;
use tokio::process::ChildStdout;
use tokio::sync::oneshot;

use crate::source::ck;
use crate::source::doctor::line::{Line as Bounded, Lines};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Create(Owner),
    Continue(String),
    RetryNotices(String),
}

impl Mode {
    pub(super) fn args(&self, agent: &str) -> Vec<String> {
        if let Self::RetryNotices(slug) = self {
            return [
                "auth",
                "github-app",
                "relay-retry",
                "--slug",
                slug,
                "--json",
            ]
            .map(str::to_owned)
            .to_vec();
        }
        let mut args = ["auth", "github-app", "create", "--agent", agent]
            .map(str::to_owned)
            .to_vec();
        match self {
            Self::Create(Owner::Own) => {}
            Self::Create(Owner::Organization(org)) => args.extend(["--org".into(), org.clone()]),
            Self::Continue(slug) => args.extend(["--continue".into(), slug.clone()]),
            Self::RetryNotices(_) => unreachable!(),
        }
        args.push("--json".into());
        args
    }

    fn checks(&self, event: &Event) -> Result<(), UnknownReason> {
        let Self::Continue(want) = self else {
            return Ok(());
        };
        let slug = match event {
            Event::Open(OpenPage::Create { .. }) | Event::Created { .. } => {
                return Err(UnknownReason::OutOfOrder);
            }
            Event::Open(page) => page.slug(),
            Event::Installed { slug } => Some(slug.as_str()),
            Event::Done(done) => Some(done.slug.as_str()),
            Event::Refused(refused) => refused.slug.as_deref(),
        };
        if slug.is_some_and(|got| got != want) {
            return Err(UnknownReason::SlugMismatch);
        }
        Ok(())
    }
}

pub(super) enum Finished {
    Outcome(Outcome),
    NeedsUpdate,
    NotStarted,
    Notices(relay_retry::Outcome),
    Stopped,
}

/// Send browser events only from the checked stream. In particular a helper
/// that ignores `--continue` cannot open a create page or an installation of
/// a different bot. Raw stdout and stderr never go to the log or the window.
pub(super) async fn follow(
    process: &ck::Process,
    program: &str,
    mode: &Mode,
    agent: &str,
    stopped: oneshot::Receiver<()>,
    send: impl FnMut(Event),
) -> Finished {
    let mut command = ck::command(program, mode.args(agent));
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    let Ok(Some((_, Some(stdout)))) = process.spawn(&mut command) else {
        return Finished::NotStarted;
    };
    tokio::select! {
        biased;
        _ = stopped => {
            // Stopping the child need not close stdout if it passed the pipe
            // on. Wait for the process itself, not for another line from it.
            let _ = process.exit().await;
            Finished::Stopped
        }
        end = follow_output(process, mode, stdout, send) => end,
    }
}

async fn follow_output(
    process: &ck::Process,
    mode: &Mode,
    stdout: ChildStdout,
    mut send: impl FnMut(Event),
) -> Finished {
    let mut lines = Lines::new(BufReader::new(stdout));
    if let Mode::RetryNotices(slug) = mode {
        let mut reader = relay_retry::Reader::default();
        loop {
            match lines.next().await {
                Ok(Bounded::Eof) => {
                    return Finished::Notices(reader.finish(slug, process.exit().await));
                }
                Ok(Bounded::Bytes(bytes)) if reader.push(bytes) => {}
                _ => {
                    process.stop();
                    let _ = process.exit().await;
                    return Finished::Notices(relay_retry::Outcome::Unknown);
                }
            }
        }
    }
    let mut reader = RunReader::new();
    let mut empty = true;
    let problem = loop {
        match lines.next().await {
            Ok(Bounded::Eof) => break None,
            Ok(Bounded::Bytes(bytes)) => {
                empty = false;
                match reader.push(bytes) {
                    Line::Event(event) => {
                        if let Err(why) = mode.checks(&event) {
                            break Some(why);
                        }
                        if !matches!(event, Event::Done(_) | Event::Refused(_)) {
                            send(event);
                        }
                    }
                    Line::Unreadable | Line::Unknown(_) => {
                        process.stop();
                        let _ = process.exit().await;
                        return Finished::Outcome(reader.finish(None));
                    }
                }
            }
            Ok(Bounded::Oversize) | Err(_) => break Some(UnknownReason::UnreadableLine),
        }
    };
    if let Some(why) = problem {
        process.stop();
        let _ = process.exit().await;
        return Finished::Outcome(Outcome::Unknown(why));
    }
    let exit = process.exit().await;
    // An older vault doesn't know `--continue`: it says so on stderr only and
    // ends with 2, as for any unknown option, or with 1.
    if empty && matches!(exit, Some(1 | 2)) && matches!(mode, Mode::Continue(_)) {
        Finished::NeedsUpdate
    } else {
        Finished::Outcome(reader.finish(exit))
    }
}
