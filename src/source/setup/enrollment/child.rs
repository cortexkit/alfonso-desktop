use std::process::Stdio;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};

use alfonso_core::add_computer::Program;
use alfonso_core::add_computer::lines::{Zeroize, Zeroizing};
use alfonso_core::setup::inputs::Ck;
use tokio::io::AsyncReadExt;
use tokio::process::ChildStdin;

use crate::source::ck;
use crate::source::doctor::line::LIMIT;

use super::Live;

pub(super) enum Said {
    Line(Zeroizing<Vec<u8>>),
    Ended(Option<i32>),
}

#[derive(Default)]
struct Input {
    pipe: Option<ChildStdin>,
    closed: bool,
}

pub(super) struct Job {
    input: Arc<Mutex<Input>>,
    arrived: Receiver<Said>,
}

impl Job {
    pub(super) fn start(live: &Live, program: Program) -> Self {
        let (send, arrived) = mpsc::channel();
        let input = Arc::new(Mutex::new(Input::default()));
        let held = input.clone();
        let wake = live.poll_waker();
        live.runtime.spawn(async move {
            let exit = follow(&held, &send, &wake, program).await;
            if send.send(Said::Ended(exit)).is_ok() {
                wake();
            }
        });
        Self { input, arrived }
    }

    /// Dropping stdin here, rather than asking the runtime to drop it later,
    /// sends EOF even when the last window is taking the runtime with it.
    pub(super) fn close_input(&mut self) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input.closed = true;
        input.pipe = None;
    }

    pub(super) fn take(&self) -> Option<Said> {
        match self.arrived.try_recv() {
            Ok(message) => Some(message),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Said::Ended(None)),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.close_input();
    }
}

async fn follow(
    input: &Mutex<Input>,
    out: &Sender<Said>,
    wake: &rune::Waker,
    program: Program,
) -> Option<i32> {
    // The Setup stream has already checked that the installed parts run.
    // The copy of ck packed with the installer need not know these commands.
    let path = ck::find_the(Ck::Installed).ok()?;
    let mut command = ck::command(
        &path,
        program.args().iter().map(|arg| (*arg).into()).collect(),
    );
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = {
        let mut input = input.lock().unwrap_or_else(|e| e.into_inner());
        if input.closed {
            return None;
        }
        let mut child = ck::spawn(&mut command).ok()?;
        input.pipe = child.stdin.take();
        child
    };

    if let Some(mut stdout) = child.stdout.take() {
        let mut chunk = Zeroizing::new([0u8; 4096]);
        // Reserve once: growing the allocation could abandon a copy of a
        // partial line containing a token before the allocation is wiped.
        let mut line = Zeroizing::new(Vec::with_capacity(LIMIT));
        let mut discarding = false;
        while let Ok(size) = stdout.read(chunk.as_mut_slice()).await {
            if size == 0 {
                break;
            }
            for part in chunk[..size].split_inclusive(|&byte| byte == b'\n') {
                let newline = part.last() == Some(&b'\n');
                let part = &part[..part.len() - usize::from(newline)];
                if !discarding && line.len() + part.len() <= LIMIT {
                    line.extend_from_slice(part);
                } else {
                    discarding = true;
                }
                if newline {
                    if !discarding {
                        deliver(input, out, wake, &line);
                    }
                    line.as_mut_slice().zeroize();
                    line.clear();
                    discarding = false;
                }
            }
            chunk[..size].zeroize();
        }
        if !discarding && !line.is_empty() {
            deliver(input, out, wake, &line);
        }
    }
    let status = child.wait().await.ok();
    input.lock().unwrap_or_else(|e| e.into_inner()).pipe = None;
    status.and_then(|status| status.code())
}

fn deliver(input: &Mutex<Input>, out: &Sender<Said>, wake: &rune::Waker, line: &[u8]) {
    let input = input.lock().unwrap_or_else(|e| e.into_inner());
    let sent = !input.closed && out.send(Said::Line(Zeroizing::new(line.to_vec()))).is_ok();
    drop(input);
    if sent {
        wake();
    }
}
