//! Follows which programs wait for a permission. Subconscious takes an open
//! watch as proof that the person can see the hint, so only a run with the
//! person's own window may open one.

use std::sync::Arc;

use subc_client_rs::{
    PermissionSetupError, PermissionSetupSubscription, PermissionSetupWatchSnapshot, SubcConsumer,
};
use tokio::{runtime::Handle, sync::watch, task::AbortHandle};

use crate::wire::{REOPEN_AFTER, retry_wait};

/// The open requests, or none while the watch isn't open. A lost watch says
/// nothing about them, so it never reads as an empty list.
type Listed = Option<Arc<PermissionSetupWatchSnapshot>>;

/// The watch of one connection. Dropping it closes the watch, and leaves an
/// answer behind that was still on its way.
pub struct Feed {
    epoch: u64,
    inbox: watch::Receiver<Listed>,
    following: AbortHandle,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.following.abort();
    }
}

impl Feed {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn start(
        runtime: &Handle,
        consumer: Arc<SubcConsumer>,
        epoch: u64,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::start_with(
            runtime,
            epoch,
            move || {
                let consumer = consumer.clone();
                async move { consumer.setup_watch().await }
            },
            wake,
        )
    }

    fn start_with<
        S: Subscription + Send + 'static,
        F: Future<Output = Result<S, PermissionSetupError>> + Send + 'static,
    >(
        runtime: &Handle,
        epoch: u64,
        open: impl Fn() -> F + Send + Sync + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (send, inbox) = watch::channel(None);
        Self {
            epoch,
            inbox,
            following: runtime.spawn(follow(open, send, wake)).abort_handle(),
        }
    }

    /// What the watch said since the last time this was asked.
    pub fn take(&mut self) -> Option<Listed> {
        self.inbox
            .has_changed()
            .ok()?
            .then(|| self.inbox.borrow_and_update().clone())
    }
}

trait Subscription {
    fn next(
        &mut self,
    ) -> impl Future<Output = Result<PermissionSetupWatchSnapshot, PermissionSetupError>> + Send;
}

impl Subscription for PermissionSetupSubscription {
    async fn next(&mut self) -> Result<PermissionSetupWatchSnapshot, PermissionSetupError> {
        PermissionSetupSubscription::next(self).await
    }
}

async fn follow<S: Subscription, F: Future<Output = Result<S, PermissionSetupError>>>(
    open: impl Fn() -> F,
    send: watch::Sender<Listed>,
    wake: impl Fn(),
) {
    let publish = |next: Listed| {
        if send.send_if_modified(|held| {
            if *held == next {
                return false;
            }
            *held = next;
            true
        }) {
            wake();
        }
    };
    let mut failures = 0u32;
    loop {
        let error = match open().await {
            Err(error) => error,
            Ok(mut subscription) => {
                let mut opening = true;
                loop {
                    match subscription.next().await {
                        Err(error) => break error,
                        Ok(snapshot) => {
                            // A watch that ends each time right after its
                            // first list must not start its pause over with
                            // every new one.
                            if !opening {
                                failures = 0;
                            }
                            opening = false;
                            publish(Some(Arc::new(snapshot)));
                        }
                    }
                }
            }
        };
        publish(None);
        failures = failures.saturating_add(1);
        if failures == 1 {
            crate::log_line!("computer permissions: the watch for requests ended: {error}");
        }
        if error == PermissionSetupError::Unsupported {
            // This connection will not serve it later either.
            std::future::pending::<()>().await;
        }
        let pause = if failures == 1 {
            REOPEN_AFTER
        } else {
            retry_wait(failures)
        };
        tokio::time::sleep(pause).await;
    }
}

#[cfg(test)]
mod tests;
