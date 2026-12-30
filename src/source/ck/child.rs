use std::future::{Future, poll_fn};
use std::io;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// A helper the app owns. Dropping this ends it synchronously, including
/// when the runtime hasn't started it yet or won't get another turn on quit.
#[derive(Default)]
pub(in crate::source) struct Running(Arc<Process>);

impl Running {
    pub(in crate::source) fn process(&self) -> Arc<Process> {
        self.0.clone()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.stop();
    }
}

#[derive(Default)]
pub(in crate::source) struct Process(Mutex<Held>);

#[derive(Default)]
struct Held {
    stopped: bool,
    child: Option<Child>,
}

type Pipes = (Option<ChildStdin>, Option<ChildStdout>);

impl Process {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in crate::source) fn spawn(&self, command: &mut Command) -> io::Result<Option<Pipes>> {
        let mut held = self.held();
        if held.stopped {
            return Ok(None);
        }
        let mut child = super::spawn(command.kill_on_drop(true))?;
        let pipes = (child.stdin.take(), child.stdout.take());
        held.child = Some(child);
        Ok(Some(pipes))
    }

    pub(in crate::source) fn stop(&self) {
        let mut held = self.held();
        held.stopped = true;
        if let Some(child) = &mut held.child {
            let _ = child.start_kill();
        }
    }

    pub(in crate::source) async fn exit(&self) -> Option<i32> {
        poll_fn(|context| {
            // Release the lock between polls so quitting can always kill it.
            let mut held = self.held();
            let child = held.child.as_mut().expect("the program was started");
            pin!(child.wait()).poll(context)
        })
        .await
        .ok()
        .and_then(|status| status.code())
    }
}
