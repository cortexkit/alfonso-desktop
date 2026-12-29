//! Name this computer to the account service without holding up account work.

use std::future::Future;
use std::time::{Duration, Instant};

use alfonso_core::wire::{ask_again::AskAgain, identity};
use alfonso_fed::device_host::{Failure, Outcome, RetryAfter};
use rune::{Tx, Waker};
use tokio::{runtime::Handle, sync::oneshot, task::AbortHandle};

use crate::{dialog::Dialog, instance::Run, state::App};

const MAX_ATTEMPTS: u8 = 6;
type Read = Result<identity::Identity, identity::Failure>;
type Post = Result<Outcome, Failure>;

fn allowed(run: Run, looks_only: bool, setup: bool, recognised: bool) -> bool {
    run.account(|| ()).is_some() && !run.draws_pictures() && !looks_only && !setup && recognised
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) {
    let looks_only = s.windows.iter().any(|window| window.looks_only());
    let setup = s
        .windows
        .iter()
        .any(|window| matches!(window.dialog.as_ref(), Some(Dialog::Setup(_))));
    let enabled =
        allowed(s.run(), looks_only, setup, s.data.recognised) && s.data.copy_refused.is_none();
    let connected = s.data.link.is_connected() && !s.data.health.link_dropped();
    // Nothing of this is drawn, and every wake comes by here.
    let driver = &mut crate::shown::Shown::quiet(&mut s.panes.computers).account;
    if !enabled || driver.ended.is_some() || !driver.host.for_account(driver.account_id()) {
        driver.host.suspend();
        return;
    }
    let (Some(connection), Some(runtime)) = (&driver.connection, &driver.runtime) else {
        return;
    };
    let consumer = connection
        .consumer
        .get()
        .filter(|_| connected && !connection.consumer.asking());
    let epoch = consumer.map(|consumer| consumer.current_epoch());
    let tasks = Tasks {
        handle: &connection.runtime,
        wake: &connection.out.1,
    };
    if let Some(wait) = driver.host.poll(
        Instant::now(),
        epoch,
        &tasks,
        || {
            let consumer = consumer
                .expect("an identity read needs a live link")
                .clone();
            async move { identity::read(&consumer).await }
        },
        |account, host| {
            let runtime = runtime.clone();
            let slot = connection.consumer.clone();
            async move {
                if slot.asking() || slot.get().map(|consumer| consumer.current_epoch()) != epoch {
                    return Err(Failure::Transport);
                }
                runtime.name_host(&account, &host).await
            }
        },
    ) {
        tx.wake_after(wait);
    }
}

#[derive(Default)]
pub(super) struct Registration(Option<Attempts>);

struct Attempts {
    account: String,
    count: u8,
    done: bool,
    again: AskAgain<(), Instant>,
    not_before: Option<Instant>,
    progress: Option<Progress>,
}

enum Progress {
    Reading(u64, Pending<Read>),
    Posting(Pending<Post>),
}

impl Registration {
    fn for_account(&self, account: Option<&str>) -> bool {
        self.0
            .as_ref()
            .is_some_and(|held| Some(held.account.as_str()) == account)
    }

    pub(super) fn observe(&mut self, account: Option<&str>) {
        if self.0.as_ref().map(|held| held.account.as_str()) != account {
            self.stop();
            self.0 = account.map(|account| Attempts {
                account: account.into(),
                count: 0,
                done: false,
                again: AskAgain::default(),
                not_before: None,
                progress: None,
            });
        }
    }

    pub(super) fn stop(&mut self) {
        if let Some(held) = &mut self.0 {
            held.finish("stopped");
        }
    }

    fn suspend(&mut self) {
        if let Some(held) = &mut self.0
            && held.progress.is_some()
        {
            held.finish("stopped");
        }
    }

    fn poll<R, P>(
        &mut self,
        now: Instant,
        epoch: Option<u64>,
        tasks: &Tasks<'_>,
        read: impl FnOnce() -> R,
        post: impl FnOnce(String, String) -> P,
    ) -> Option<Duration>
    where
        R: Future<Output = Read> + Send + 'static,
        P: Future<Output = Post> + Send + 'static,
    {
        let held = self.0.as_mut().filter(|held| !held.done)?;
        match held.progress.as_mut() {
            Some(Progress::Reading(link, task)) => {
                let result = if Some(*link) == epoch {
                    task.answer(Err(identity::Failure::Unreachable))?
                } else {
                    // The next link might lead to a different computer.
                    Err(identity::Failure::Unreachable)
                };
                match result {
                    Ok(identity) => {
                        held.progress = Some(Progress::Posting(
                            tasks.start(post(held.account.clone(), identity.x25519_pubkey_hex)),
                        ));
                        return None;
                    }
                    Err(identity::Failure::NotReady | identity::Failure::Unreachable) => {
                        held.retry(now, None);
                    }
                    Err(identity::Failure::Refused | identity::Failure::InvalidReply) => {
                        held.finish("identity unavailable");
                    }
                }
            }
            Some(Progress::Posting(task)) => match task.answer(Err(Failure::Transport))? {
                Ok(Outcome::Stored) => held.finish("stored"),
                Ok(Outcome::HostNotFound) => held.finish("host not found"),
                Ok(Outcome::NotSupported) => held.finish("route unavailable"),
                Ok(Outcome::HostAlreadySet) => held.finish("another host already set"),
                Ok(Outcome::HostNotAllowed) => held.finish("host not allowed"),
                Err(Failure::Expired | Failure::Transport | Failure::Server) => {
                    held.retry(now, None)
                }
                Err(Failure::RateLimited(after)) => held.retry(
                    now,
                    after.and_then(|after| wait_for(after, chrono::Utc::now())),
                ),
                Err(Failure::Revoked) => held.finish("credential revoked"),
                Err(Failure::NoCredential) => held.finish("no credential"),
                Err(Failure::SelfHost) => held.finish("app is not its own host"),
                Err(Failure::InvalidHost | Failure::UnexpectedReply) => {
                    held.finish("statement refused")
                }
            },
            None => {}
        }
        if held.done {
            return None;
        }
        let epoch = epoch?;
        let due = held.again.pause_ends(&()).max(held.not_before);
        if let Some(due) = due.filter(|due| *due > now) {
            return Some(due.duration_since(now));
        }
        held.count += 1;
        held.again.begin(&());
        held.progress = Some(Progress::Reading(epoch, tasks.start(read())));
        None
    }
}

impl Attempts {
    fn finish(&mut self, reason: &str) {
        if !self.done && self.count != 0 {
            alfonso_core::log_line!("account host statement: {reason}");
        }
        self.done = true;
        self.progress = None;
    }

    fn retry(&mut self, now: Instant, after: Option<Duration>) {
        self.progress = None;
        if self.count >= MAX_ATTEMPTS {
            self.finish("retries exhausted");
            return;
        }
        self.again.failed((), now);
        self.not_before = after.and_then(|after| now.checked_add(after));
        if after.is_some() && self.not_before.is_none() {
            self.finish("retry wait out of range");
        }
    }
}

fn wait_for(after: RetryAfter, wall: chrono::DateTime<chrono::Utc>) -> Option<Duration> {
    match after {
        RetryAfter::Delay(delay) => Some(delay),
        RetryAfter::Date(date) => chrono::DateTime::parse_from_rfc2822(&date)
            .ok()
            .map(|date| (date.to_utc() - wall).to_std().unwrap_or_default()),
    }
}

struct Tasks<'a> {
    handle: &'a Handle,
    wake: &'a Waker,
}

struct Pending<T> {
    answer: oneshot::Receiver<T>,
    task: AbortHandle,
}

impl Tasks<'_> {
    fn start<T: Send + 'static>(
        &self,
        call: impl Future<Output = T> + Send + 'static,
    ) -> Pending<T> {
        let (send, answer) = oneshot::channel();
        let wake = self.wake.clone();
        let task = self.handle.spawn(async move {
            let _ = send.send(call.await);
            wake();
        });
        Pending {
            answer,
            task: task.abort_handle(),
        }
    }
}

impl<T> Pending<T> {
    fn answer(&mut self, stopped: T) -> Option<T> {
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(oneshot::error::TryRecvError::Empty) => None,
            Err(oneshot::error::TryRecvError::Closed) => Some(stopped),
        }
    }
}

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
tests_in! { source: mod tests; }
