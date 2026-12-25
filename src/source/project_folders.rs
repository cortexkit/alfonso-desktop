//! What the Projects form sends for a new project whose folder a computer
//! makes: the reads of this computer's own vault for the GitHub accounts
//! and repositories, a job's start, its status, the notices that its status
//! changed, its cancel, and the one read of the project list once it is
//! done. Each call goes once, when the pane's poll asks for it, and its
//! answer comes back as an [`Event`] for that poll; nothing here sends a
//! start or a cancel again on its own.
//!
//! The vault is always this computer's, read over the app's own connection
//! to its daemon, whichever computer the folder is made on. A job's calls go
//! to this computer's Entorhinal over the same connection, or to the paired
//! computer the form named over that computer's link and the offers it gave
//! ([`To::Paired`]).

#[cfg(test)]
pub(crate) mod recorded;

use std::sync::Arc;

use alfonso_core::panes::projects::folders::{
    jobs::{Computer, JobRef},
    vault::{Call as VaultCall, Out as VaultOut, Ticket},
};
use alfonso_core::wire::{
    call_options,
    conn::CancelWrite,
    projects::{
        self as wire_projects, Listing,
        folder_jobs::{
            AddRefusal, AddRequest, Answer, CancelRefusal, JobStatus, Lost, Route, Started,
        },
        github::{self, Installation, Page, Read, Transport},
    },
};
use subc_client_rs::SubcConsumer;
use tokio::task::AbortHandle;

use super::{Data, Live, projects::paired::Destination};
use crate::{shown::Shown, state::App};

/// What came back for the Projects form's new folders, for its poll.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) events: Vec<Event>,
    /// A test's played-back answers, given each call as it goes.
    #[cfg(test)]
    pub(crate) calls: Option<recorded::Calls>,
    /// Every call a test's window sent, in order.
    #[cfg(test)]
    pub(crate) sent: Vec<recorded::Sent>,
}

pub(crate) enum Event {
    /// This computer's connection to its daemon dropped or came back. A
    /// vault read out over the old connection says nothing of the new one,
    /// so the GitHub choice drops what it read.
    Connection,
    /// The answer to a vault read sent with `ticket`.
    Vault { ticket: Ticket, answer: VaultAnswer },
    /// The answer to the Add sent with `key` to `computer`.
    Added {
        computer: Computer,
        key: String,
        answer: Answer<Started, AddRefusal>,
    },
    /// The answer to a status read of `job`.
    Status {
        job: JobRef,
        answer: Answer<JobStatus, String>,
    },
    /// The answer to `job`'s cancel.
    Cancelled {
        job: JobRef,
        answer: Answer<JobStatus, CancelRefusal>,
    },
    /// What happened to the watch numbered `number` on `computer`.
    Watch {
        computer: Computer,
        number: u64,
        change: WatchChange,
    },
    /// The project list read `read` for `job`, once it was done: `None`
    /// when it couldn't be read.
    Readback {
        job: JobRef,
        read: u64,
        listing: Option<Listing>,
    },
    /// The paired computer's list read as the last check numbered
    /// `number`: `None` when it couldn't be read.
    Root {
        number: u64,
        listing: Option<Listing>,
    },
}

/// A vault read's answer, by the read it answers.
pub(crate) enum VaultAnswer {
    Accounts(Read<Vec<Installation>>),
    Repositories(Read<Page>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WatchChange {
    Opened,
    Notice,
    /// It ended, or couldn't be opened; `clean` when the computer ended it
    /// as it should.
    Ended {
        clean: bool,
    },
}

/// Where a job's calls go.
#[derive(Clone)]
pub(crate) enum To {
    /// This computer's Entorhinal, over the app's own connection.
    Here,
    /// The paired computer a form named, over the link and offers the
    /// person saw.
    Paired(Destination),
}

fn push(data: &mut Data, event: Event) {
    Shown::quiet(&mut data.project_folders).events.push(event);
}

/// Hands `event` to the poll at once, for a call that never left.
fn now(s: &mut App, event: Event) {
    push(&mut s.data, event);
    s.wake_for_poll();
}

/// The connection to this computer's daemon, while there is one.
fn consumer(live: &Live) -> Option<Arc<SubcConsumer>> {
    live.consumer.get().cloned()
}

/// Whether a call to this computer's daemon can leave now.
pub(crate) fn connected(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.project_folders).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

/// This computer's connection to its daemon changed.
pub(crate) fn connection_changed(data: &mut Data) {
    push(data, Event::Connection);
}

/// Reads the vault as `out` says, once.
pub(crate) fn vault(s: &mut App, out: VaultOut) {
    #[cfg(test)]
    if recorded::sent(s, recorded::Sent::Vault(out.clone())) {
        return;
    }
    let VaultOut { ticket, call } = out;
    let failed = |call: &VaultCall| match call {
        VaultCall::Accounts => VaultAnswer::Accounts(Read::Transport(Transport::Failed)),
        VaultCall::Repositories { .. } => {
            VaultAnswer::Repositories(Read::Transport(Transport::Failed))
        }
    };
    let Some((live, consumer)) = s
        .live
        .as_ref()
        .and_then(|live| Some((live, consumer(live)?)))
    else {
        let answer = failed(&call);
        now(s, Event::Vault { ticket, answer });
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = match call {
            VaultCall::Accounts => {
                VaultAnswer::Accounts(github::read_installations(&consumer).await)
            }
            VaultCall::Repositories {
                installation_id,
                cursor,
            } => VaultAnswer::Repositories(
                github::read_repositories(&consumer, installation_id, cursor.as_deref()).await,
            ),
        };
        out.change(move |data| push(data, Event::Vault { ticket, answer }));
    });
}

/// Sends the Add `request`, keyed `key`, to `computer` over `to`, once.
pub(crate) fn add(s: &mut App, to: To, computer: Computer, key: String, request: AddRequest) {
    #[cfg(test)]
    if recorded::sent(
        s,
        recorded::Sent::Add {
            computer: computer.clone(),
            key: key.clone(),
            request: request.clone(),
        },
    ) {
        return;
    }
    let not_sent = |computer, key| Event::Added {
        computer,
        key,
        answer: Answer::Lost(Lost::NotSent),
    };
    let Some(live) = s.live.as_ref() else {
        now(s, not_sent(computer, key));
        return;
    };
    let consumer = consumer(live);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let cancel = CancelWrite::default();
        let answer = match route(&to, &consumer) {
            Some(route) => route.add(&request, &cancel).await,
            None => Answer::Lost(Lost::NotSent),
        };
        out.change(move |data| {
            push(
                data,
                Event::Added {
                    computer,
                    key,
                    answer,
                },
            )
        });
    });
}

/// The route a job's call takes: `None` for this computer while it has no
/// connection to its daemon, when the call can't leave.
fn route<'a>(to: &'a To, consumer: &'a Option<Arc<SubcConsumer>>) -> Option<Route<'a>> {
    Some(match to {
        To::Here => Route::Here(consumer.as_deref()?),
        To::Paired(to) => Route::Paired {
            catalog: &to.catalog,
            binding: &to.binding,
        },
    })
}

/// Reads `job`'s status over `to`, once.
pub(crate) fn status(s: &mut App, to: To, job: JobRef) {
    #[cfg(test)]
    if recorded::sent(s, recorded::Sent::Status(job.clone())) {
        return;
    }
    let lost = |job| Event::Status {
        job,
        answer: Answer::Lost(Lost::NotSent),
    };
    let Some(live) = s.live.as_ref() else {
        now(s, lost(job));
        return;
    };
    let consumer = consumer(live);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = match route(&to, &consumer) {
            Some(route) => route.job(&job.job_id).await,
            None => Answer::Lost(Lost::NotSent),
        };
        out.change(move |data| push(data, Event::Status { job, answer }));
    });
}

/// Asks once over `to` to stop `job`.
pub(crate) fn cancel(s: &mut App, to: To, job: JobRef) {
    #[cfg(test)]
    if recorded::sent(s, recorded::Sent::Cancel(job.clone())) {
        return;
    }
    let lost = |job| Event::Cancelled {
        job,
        answer: Answer::Lost(Lost::NotSent),
    };
    let Some(live) = s.live.as_ref() else {
        now(s, lost(job));
        return;
    };
    let consumer = consumer(live);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let cancel = CancelWrite::default();
        let answer = match route(&to, &consumer) {
            Some(route) => route.cancel(&job.job_id, &cancel).await,
            None => Answer::Lost(Lost::NotSent),
        };
        out.change(move |data| push(data, Event::Cancelled { job, answer }));
    });
}

/// Opens `computer`'s folder-job notices over `to`, as the watch numbered
/// `number`. Dropping the task it returns, by its handle, closes the watch.
pub(crate) fn watch(s: &mut App, to: To, computer: Computer, number: u64) -> Option<AbortHandle> {
    #[cfg(test)]
    if recorded::sent(
        s,
        recorded::Sent::Watch {
            computer: computer.clone(),
            number,
        },
    ) {
        return None;
    }
    let ended = |computer, number| Event::Watch {
        computer,
        number,
        change: WatchChange::Ended { clean: false },
    };
    let Some(live) = s.live.as_ref() else {
        now(s, ended(computer, number));
        return None;
    };
    let consumer = consumer(live);
    let out = live.out.clone();
    let task = live.runtime.spawn(async move {
        let change = |change| {
            let computer = computer.clone();
            move |data: &mut Data| {
                push(
                    data,
                    Event::Watch {
                        computer,
                        number,
                        change,
                    },
                )
            }
        };
        let opened = match route(&to, &consumer) {
            Some(route) => route.watch().await.ok(),
            None => None,
        };
        let Some(mut watch) = opened else {
            out.change(change(WatchChange::Ended { clean: false }));
            return;
        };
        out.change(change(WatchChange::Opened));
        loop {
            let next = match watch.next().await {
                Ok(Some(_)) => WatchChange::Notice,
                Ok(None) => WatchChange::Ended { clean: true },
                Err(_) => WatchChange::Ended { clean: false },
            };
            out.change(change(next));
            if next != WatchChange::Notice {
                return;
            }
        }
    });
    Some(task.abort_handle())
}

/// Reads the project list of `job`'s computer once, as read `read`, so the
/// project the job added can be found by its id.
pub(crate) fn readback(s: &mut App, to: To, job: JobRef, read: u64) {
    #[cfg(test)]
    if recorded::sent(s, recorded::Sent::Readback(job.clone(), read)) {
        return;
    }
    read_list(s, to, move |listing| Event::Readback { job, read, listing });
}

/// Reads the paired computer `to` names afresh, once, as the last check
/// numbered `number` before a workspace folder a new project's form asked
/// for is set there: only an explicit null in this read lets it go.
pub(crate) fn root_read(s: &mut App, to: Destination, number: u64) {
    read_list(s, To::Paired(to), move |listing| Event::Root {
        number,
        listing,
    });
}

/// Reads the project list over `to` once; `then` makes the event its
/// listing comes back in, `None` when it couldn't be read.
fn read_list(s: &mut App, to: To, then: impl FnOnce(Option<Listing>) -> Event + Send + 'static) {
    let Some(live) = s.live.as_ref() else {
        now(s, then(None));
        return;
    };
    let request = wire_projects::enumerate();
    let out = live.out.clone();
    let decode = |result: Result<Vec<u8>, subc_client_rs::CallError>| match result {
        Ok(bytes) => wire_projects::listing(&bytes)
            .inspect_err(|error| alfonso_core::log_line!("project folders: the list read: {error}"))
            .ok(),
        Err(error) => {
            alfonso_core::log_line!("project folders: the list couldn't be read: {error}");
            None
        }
    };
    match to {
        To::Here => {
            let Some(consumer) = consumer(live) else {
                now(s, then(None));
                return;
            };
            live.runtime.spawn(async move {
                let listing = decode(request.call(&consumer).await);
                out.change(move |data| push(data, then(listing)));
            });
        }
        To::Paired(to) => {
            let Some(conn) = super::computer_lists::paired_conn(&s.data, &to.binding) else {
                now(s, then(None));
                return;
            };
            let live = s.live.as_ref().expect("checked the connection");
            live.runtime.spawn(async move {
                let result = conn
                    .call_details(
                        &to.binding,
                        &to.catalog,
                        request.op(),
                        request.params(),
                        call_options(),
                    )
                    .await;
                let listing = decode(result);
                out.change(move |data| push(data, then(listing)));
            });
        }
    }
}
