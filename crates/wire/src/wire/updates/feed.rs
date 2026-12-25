//! One subscription per desktop connection. Software reports come from the
//! watch alone: even a successful manual check can return an older snapshot.

use std::sync::Arc;

use subc_client_rs::{
    CallError, SubcConsumer, UpdatesRefresh, UpdatesStatus, UpdatesStatusReply, UpdatesSubscription,
};
use tokio::{runtime::Handle, sync::watch, task::AbortHandle};

use crate::wire::{REOPEN_AFTER, retry_wait};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Report {
    #[default]
    Unavailable,
    Opening,
    Snapshot(Arc<UpdatesStatus>),
}

/// A press requests a check; the report's `refreshing` bit says whether a
/// check is actually running, even if a different client started it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Check {
    #[default]
    Idle,
    Requesting,
    Answered(UpdatesRefresh),
    Failed,
}

/// This inbox belongs to one connection. Replacing the feed drops even
/// replies queued just before a disconnect.
pub struct Feed {
    epoch: u64,
    send: watch::Sender<(Report, Check)>,
    inbox: watch::Receiver<(Report, Check)>,
    following: AbortHandle,
    checking: Option<AbortHandle>,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.following.abort();
        if let Some(checking) = &self.checking {
            checking.abort();
        }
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
                async move { consumer.updates_watch().await }
            },
            wake,
        )
    }

    fn start_with<
        S: Subscription + Send + 'static,
        F: Future<Output = Result<S, CallError>> + Send + 'static,
    >(
        runtime: &Handle,
        epoch: u64,
        open: impl Fn() -> F + Send + Sync + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (send, mut inbox) = watch::channel((Report::Opening, Check::Idle));
        inbox.mark_changed();
        let following = runtime
            .spawn(follow(open, send.clone(), wake))
            .abort_handle();
        Self {
            epoch,
            send,
            inbox,
            following,
            checking: None,
        }
    }

    /// Two presses before the first answer take the same check. Do not keep
    /// a queued press for a later connection or replay one on a watch retry.
    pub fn request(
        &mut self,
        runtime: &Handle,
        consumer: Arc<SubcConsumer>,
        wake: impl FnOnce() + Send + 'static,
    ) {
        self.request_with(
            runtime,
            async move { consumer.updates_status(true).await },
            wake,
        );
    }

    fn request_with(
        &mut self,
        runtime: &Handle,
        read: impl Future<Output = Result<UpdatesStatusReply, CallError>> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) {
        if !self.send.send_if_modified(|(_, check)| {
            if *check == Check::Requesting {
                return false;
            }
            *check = Check::Requesting;
            true
        }) {
            return;
        }
        let send = self.send.clone();
        let checking = runtime
            .spawn(async move {
                let outcome = match read.await {
                    Ok(reply) => reply.refresh.map_or(Check::Failed, Check::Answered),
                    Err(error) => {
                        crate::log_line!("updates: couldn't request a check: {error}");
                        Check::Failed
                    }
                };
                send.send_modify(|(_, check)| *check = outcome);
                wake();
            })
            .abort_handle();
        self.checking = Some(checking);
    }

    /// Polling another window without a new report copies nothing.
    pub fn take(&mut self) -> Option<(Report, Check)> {
        self.inbox
            .has_changed()
            .ok()?
            .then(|| self.inbox.borrow_and_update().clone())
    }
}

trait Subscription {
    fn next(&mut self) -> impl Future<Output = Result<Option<UpdatesStatus>, CallError>> + Send;
}

impl Subscription for UpdatesSubscription {
    async fn next(&mut self) -> Result<Option<UpdatesStatus>, CallError> {
        UpdatesSubscription::next(self).await
    }
}

async fn follow<S: Subscription, F: Future<Output = Result<S, CallError>>>(
    open: impl Fn() -> F,
    send: watch::Sender<(Report, Check)>,
    wake: impl Fn(),
) {
    let publish = |next| {
        if send.send_if_modified(|(held, _)| {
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
        let ended = async {
            let mut subscription = open().await?;
            let mut opening = true;
            while let Some(status) = subscription.next().await? {
                // A service that repeatedly sends only the opening and ends
                // must not reset its retry delay on every new subscription.
                if !opening {
                    failures = 0;
                }
                opening = false;
                publish(Report::Snapshot(Arc::new(status)));
            }
            Ok::<_, CallError>(())
        }
        .await;
        publish(Report::Unavailable);
        failures = failures.saturating_add(1);
        if let Err(error) = &ended
            && failures == 1
        {
            crate::log_line!("updates: couldn't follow software reports: {error}");
        }
        let pause = if ended.is_ok() && failures == 1 {
            REOPEN_AFTER
        } else {
            retry_wait(failures)
        };
        tokio::time::sleep(pause).await;
    }
}

#[cfg(test)]
mod tests;
