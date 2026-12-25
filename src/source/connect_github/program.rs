//! The program of one run that connects GitHub: started, read line by line,
//! and ended when the person cancels or the app quits.

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use alfonso_core::github_relay as said;
use tokio::io::BufReader;
use tokio::runtime::Handle;

use super::{Arrived, Out, ck};
use crate::source::doctor::line::{Line as Bounded, Lines};

/// The program of a run. It can be ended from any thread and at once, which
/// the app's quit needs: nothing runs after it that could. Dropping this
/// ends it.
pub(super) struct Child(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    /// The run is to end, even if the program hasn't started yet.
    ended: bool,
    child: Option<tokio::process::Child>,
}

fn lock(held: &Mutex<Held>) -> MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Child {
    fn drop(&mut self) {
        let mut held = lock(&self.0);
        held.ended = true;
        if let Some(child) = &mut held.child {
            end(child);
        }
    }
}

/// Ends the program at once. It takes no request to end, and keeps its own
/// files whole through a kill.
fn end(child: &mut tokio::process::Child) {
    // On Windows `ck` starts the account's program as a child of its own,
    // which would go on connecting. Elsewhere `ck` becomes that program.
    #[cfg(windows)]
    if let (Some(id), Some(system)) = (child.id(), std::env::var_os("SystemRoot")) {
        use std::os::windows::process::CommandExt as _;
        let ended = std::process::Command::new(
            std::path::Path::new(&system).join(r"System32\taskkill.exe"),
        )
        .args(["/T", "/F", "/PID", &id.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // No console window of its own.
        .creation_flags(1 << 27)
        .spawn();
        if ended.is_ok() {
            return;
        }
    }
    // Fails only for a program that has ended already.
    let _ = child.start_kill();
}

/// Starts `program` with `args` as the run `number`.
pub(super) fn start(
    runtime: &Handle,
    out: Out,
    number: u64,
    program: String,
    args: Vec<String>,
) -> Child {
    let held = Arc::new(Mutex::new(Held::default()));
    let child = Child(held.clone());
    runtime.spawn(async move {
        let started = follow(&held, &out, number, &program, args).await;
        out.send(Arrived::Ended { number, started });
    });
    child
}

/// Reads the program to its end. Returns whether it ran at all.
async fn follow(
    held: &Mutex<Held>,
    out: &Out,
    number: u64,
    program: &str,
    args: Vec<String>,
) -> bool {
    let mut command = ck::command(program, args);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // On Windows this would end `ck` before what it started is found.
        .kill_on_drop(!cfg!(windows));
    let stdout = {
        let mut held = lock(held);
        if held.ended {
            return false;
        }
        match ck::spawn(&mut command) {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                held.child = Some(child);
                stdout
            }
            Err(error) => {
                alfonso_core::log_line!("connecting GitHub: ck could not start: {}", error.kind());
                return false;
            }
        }
    };
    if let Some(stdout) = stdout {
        let mut lines = Lines::new(BufReader::new(stdout));
        loop {
            match lines.next().await {
                Ok(Bounded::Bytes(bytes)) => out.send(Arrived::Line(number, said::line(bytes))),
                Ok(Bounded::Oversize) => {
                    alfonso_core::log_line!("connecting GitHub: skipped a line over 4 MiB");
                }
                Ok(Bounded::Eof) | Err(_) => break,
            }
        }
    }
    // The program stays where it can be ended while this waits for it, so
    // each look takes the lock anew.
    let status = poll_fn(|context| {
        let mut held = lock(held);
        let child = held.child.as_mut().expect("the program was started above");
        let mut wait = pin!(child.wait());
        wait.as_mut().poll(context)
    })
    .await;
    let exit = status.ok().and_then(|status| status.code());
    alfonso_core::log_line!("connecting GitHub: ck ended (exit {exit:?})");
    true
}
