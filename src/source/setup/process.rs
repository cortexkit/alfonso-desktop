//! The live child that prints one of `ck`'s streams, `ck setup --stream`, an
//! update's `ck upgrade` or a join's `ck hub join --stream`: its stdout read
//! line by line into the window, and for setup and a join the app's lines
//! written to its input as they come.

use alfonso_core::setup::inputs::Ck;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use super::super::ck;
use super::super::doctor::line::{Line as Bounded, Lines};
use super::{Feed, Live, Spoken, StdinLine, Stopped};

/// Whose the child's work is, which decides what the app may do to it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::source) enum Child {
    /// Setup works in this very process. It takes the person's answers on
    /// its input, and a new start may end it once it reported its result.
    Setup,
    /// Starts an update. The update runs in a process of its own that
    /// belongs to nobody, and this one only prints what that one writes. But
    /// until the person has confirmed it is also the one that asks them, so
    /// the app never ends it, not even as it quits.
    StartsUpdate,
    /// Only prints an update's lines again. It is the app's own reader, and
    /// goes with the app.
    FollowsUpdate,
    /// Joins this computer to another main computer. It takes the person's
    /// answers on its input, and the join it has begun belongs to CortexKit,
    /// so the app never ends it.
    JoinsComputer,
}

impl Child {
    fn takes_answers(self) -> bool {
        matches!(self, Self::Setup | Self::JoinsComputer)
    }
}

pub(in crate::source) struct Job {
    inputs: mpsc::UnboundedSender<StdinLine>,
    end: Option<oneshot::Sender<()>>,
}

impl Job {
    pub(in crate::source) fn send(&self, line: StdinLine) -> bool {
        self.inputs.send(line).is_ok()
    }

    pub(super) fn end_child(&mut self) {
        if let Some(end) = self.end.take() {
            let _ = end.send(());
        }
    }
}

/// Starts the child. Dropping the [`Job`] gives up the only ways to reach
/// it, its input and the request to end it, and does nothing else: an update
/// drops it at once.
pub(in crate::source) fn start<E: Spoken>(
    live: &Live,
    mut feed: Feed<E>,
    which: Ck,
    args: Vec<String>,
    kind: Child,
) -> Job {
    let (inputs, requested) = mpsc::unbounded_channel();
    let (end, end_requested) = oneshot::channel();
    live.runtime.spawn(async move {
        run(&mut feed, requested, end_requested, which, args, kind).await;
    });
    Job {
        inputs,
        end: Some(end),
    }
}

async fn run<E: Spoken>(
    feed: &mut Feed<E>,
    mut requested: mpsc::UnboundedReceiver<StdinLine>,
    end_requested: oneshot::Receiver<()>,
    which: Ck,
    args: Vec<String>,
    kind: Child,
) {
    let name = feed.name;
    let path = match ck::find_the(which) {
        Ok(path) => path,
        Err(paths) => {
            alfonso_core::log_line!("{name}: {which:?} ck not found; nothing started");
            feed.stop(Stopped::NotFound(paths));
            return;
        }
    };
    let mut command = ck::command(&path, args);
    command
        .stdin(if kind.takes_answers() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        // Closing the sheet or quitting the app must not interrupt a change
        // setup has begun. Closing stdin lets setup leave any question still
        // to come.
        .kill_on_drop(kind == Child::FollowsUpdate);
    let mut child = match ck::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => {
            alfonso_core::log_line!("{name}: ck could not start: {error}");
            feed.stop(Stopped::CantStart(path));
            return;
        }
    };
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("the child's stdout is piped");
    let mut lines = Lines::new(BufReader::new(stdout));
    let mut oversized = false;
    let mut listening = true;
    loop {
        tokio::select! {
            input = requested.recv(), if listening => match input {
                Some(line) => {
                    let wrote = match stdin.as_mut() {
                        Some(pipe) => pipe.write_all(line.as_bytes()).await.is_ok(),
                        None => false,
                    };
                    // The line is wiped as it drops; only its fate is logged.
                    drop(line);
                    if !wrote {
                        alfonso_core::log_line!("{name}: an answer could not be written");
                        stdin = None;
                    }
                }
                None => {
                    listening = false;
                    stdin = None;
                }
            },
            item = lines.next() => match item {
                Ok(Bounded::Bytes(bytes)) => {
                    let line = feed.decode(bytes);
                    let ended = line.as_ref().is_ok_and(|line| line.event.ends());
                    feed.line(line);
                    if ended {
                        break;
                    }
                }
                Ok(Bounded::Oversize) => {
                    if !std::mem::replace(&mut oversized, true) {
                        alfonso_core::log_line!("{name}: skipped a line over 4 MiB");
                    }
                }
                Ok(Bounded::Eof) | Err(_) => break,
            },
        }
    }
    drop(stdin);
    // The stream's result is final even if a wrapper still has stdout open.
    // Wait on the child itself so its exit wakes the window in that case too.
    drop(lines);
    let status = tokio::select! {
        biased;
        status = child.wait() => status,
        Ok(()) = end_requested => {
            match child.start_kill() {
                Ok(()) => alfonso_core::log_line!("setup: ended the previous ck setup child after waiting to start again"),
                Err(error) => alfonso_core::log_line!("setup: could not end the previous ck setup child: {error}"),
            }
            child.wait().await
        }
    };
    let code = status.ok().and_then(|status| status.code());
    alfonso_core::log_line!("{name}: ck ended (exit {code:?})");
    feed.stop(Stopped::Exit(code));
}
