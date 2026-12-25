//! The tasks sending one computer's calls on its current link.

use std::future::Future;

use tokio::{runtime::Handle, task::AbortHandle};

/// Running tasks of one link. Stopping them, or dropping this, aborts every
/// one; an answer a stopped task already queued is recognised as stale by
/// its ticket.
#[derive(Default)]
pub(super) struct Tasks(Vec<AbortHandle>);

impl Tasks {
    pub(super) fn spawn(
        &mut self,
        runtime: &Handle,
        task: impl Future<Output = ()> + Send + 'static,
    ) {
        self.0.retain(|task| !task.is_finished());
        self.0.push(runtime.spawn(task).abort_handle());
    }

    pub(super) fn cancel(&mut self) {
        for task in self.0.drain(..) {
            task.abort();
        }
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        self.cancel();
    }
}
