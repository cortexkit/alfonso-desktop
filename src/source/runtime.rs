//! The runtime this connection's calls run on.

use std::future::Future;
use std::ops::Deref;
use std::pin::Pin;

use tokio::task::JoinHandle;

/// Tokio's runtime with a [`spawn`](Self::spawn) that boxes the task. Tokio's
/// own is compiled again for every future it is given, and for both of its
/// schedulers each time. The app starts several hundred different ones, and
/// those copies were a seventh of all the code the compiler made for it.
/// Boxed, they share one copy for each type of result, for one more
/// allocation a task.
pub(super) struct Runtime(tokio::runtime::Runtime);

impl Runtime {
    pub(super) fn new(runtime: tokio::runtime::Runtime) -> Self {
        Self(runtime)
    }

    pub(super) fn spawn<T: Send + 'static>(
        &self,
        task: impl Future<Output = T> + Send + 'static,
    ) -> JoinHandle<T> {
        let task: Pin<Box<dyn Future<Output = T> + Send>> = Box::pin(task);
        self.0.spawn(task)
    }
}

impl Deref for Runtime {
    type Target = tokio::runtime::Runtime;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
