//! One-shot registry reads and replies to the Projects pane's authorized changes.

pub(crate) mod locate;
pub(crate) mod paired;
pub(crate) mod removal_review;

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};
use std::time::Instant;

use alfonso_core::{
    panes::projects::Facts,
    wire::{
        ask_again::AskAgain,
        projects::{self as wire_projects, kinds, removal},
    },
};
use subc_client_rs::SubcConsumer;

use super::Data;
use crate::{shown::Shown, state::App};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListRead {
    Initial,
    Form(u64),
    /// After a change: what was read of each project may be wrong now, so it
    /// is let go and read again too.
    Refresh,
    /// After a read that failed, or because the list may be out of date:
    /// everything shown stays until the new answers take its place.
    Again,
    /// Checking whether the listed folders are still there doesn't make
    /// the project's other facts stale.
    Check,
}

/// A read whose failure has it asked again, each with a pause of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Owed {
    List,
    /// One project's kind, by its id.
    Domain(String),
    /// The memory pack a project uses.
    Pack(String),
    /// The pack a project with none of its own falls back to.
    Default(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Domains {
    #[default]
    Closed,
    Due,
    Waiting(u64),
    Ready(Vec<wire_projects::CatalogDefault>),
    Failed,
}

#[derive(Default)]
pub(crate) struct Held {
    pub registry: Option<wire_projects::Listing>,
    /// The latest list read failed. The last good list still supplies names,
    /// but can't establish that a project is absent.
    pub failed: bool,
    pub facts: Facts,
    pub domains: Domains,
    /// The kinds of project as Entorhinal last gave them, read with the
    /// catalog defaults whenever a Kind menu or a pack picker wants them.
    pub kinds: Option<kinds::Answer<Vec<kinds::Kind>>>,
    pub form_list: Option<(u64, Option<wire_projects::Listing>)>,
    pub list_pending: Option<ListRead>,
    /// When the list was last asked for.
    pub list_begun: Option<Instant>,
    /// When the list held was asked for, if that was over the connection the
    /// app has now. A list from an earlier connection still supplies names.
    pub taken: Option<Instant>,
    pub refresh_due: bool,
    pub check_due: bool,
    /// Something happened since the list was last asked for that it may not
    /// show, while all it does show still stands ([`outdated`]).
    pub outdated: bool,
    /// When each read that failed goes again.
    pub again: AskAgain<Owed, Instant>,
    pub facts_epoch: u64,
    pub requested_domains: BTreeSet<String>,
    pub requested_packs: BTreeSet<String>,
    pub requested_defaults: BTreeSet<String>,
    pub events: Vec<Event>,
    /// How many times the list held was replaced by a different one, for
    /// whatever follows it between two polls.
    pub lists: u64,
    /// What this computer serves of the review that also deletes a
    /// project's records, and the daemon connection whose module catalog
    /// said so. None while that isn't known.
    pub removal_served: Option<(u64, alfonso_core::panes::projects::removal::served::Served)>,
    #[cfg(test)]
    pub calls: Option<Calls>,
    /// Delay a recorded reply until another dialog covers the removal review.
    #[cfg(test)]
    pub delayed_removals: Option<Vec<Event>>,
    #[cfg(test)]
    pub delayed_refresh: Option<Vec<Event>>,
}

pub(crate) enum Event {
    MayLocate(u64, tokio::sync::oneshot::Sender<bool>),
    Located(u64, wire_projects::locate::Answer),
    RemovalPreview(u64, Result<Box<removal::Plan>, removal::Failure>),
    Removed(u64, Result<u64, removal::Failure>),
    /// An answer for the review that also deletes a project's records.
    Review(removal_review::Event),
    List(ListRead, Option<wire_projects::Listing>),
    Domain(u64, String, Option<wire_projects::Domain>),
    Pack(u64, String, Option<wire_projects::PackRead>),
    /// The pack a project with no pack of its own falls back to, read for
    /// its row.
    Default(u64, String, Option<wire_projects::PackChangePreview>),
    /// The answer to the question asked before a pack change.
    Preview(u64, String, Option<wire_projects::PackChangePreview>),
    /// The answer to the review of a kind change with that number, for that
    /// project and proposed kind, read over that connection.
    KindPreview(KindAsked, wire_projects::KindPreviewReply),
    Defaults(u64, Option<Vec<wire_projects::CatalogDefault>>),
    Kinds(u64, kinds::Answer<Vec<kinds::Kind>>),
    Written(wire_projects::Pending, Result<(), wire_projects::Failure>),
    /// How the change pressed as that attempt ended on a paired computer.
    PairedWritten(
        u64,
        wire_projects::Pending,
        Result<(), wire_projects::PairedStop>,
    ),
    /// The change pressed as that attempt asks whether its step at that
    /// place may leave now; the answer goes back on the channel.
    MaySend(u64, usize, tokio::sync::oneshot::Sender<bool>),
    /// The answer to the read with that number of the Projects folder
    /// browser with that number.
    Browsed(u64, u64, crate::source::agent_dialogs::details::Browsed),
}

pub(crate) enum Read {
    Removal(u64, removal::Target),
    List(ListRead),
    Domain(u64, String, String),
    Pack(u64, String),
    Default(u64, String),
    /// A question's number, the project, and the pack to change to; `None`
    /// asks about its domain's default.
    Preview(u64, String, Option<wire_projects::Pack>),
    /// A preview of the kind a review proposes for a project.
    KindPreview(KindAsked),
    Defaults(u64),
    Kinds(u64),
}

/// Which kind review a kind preview was read for: the review's number, the
/// project, the kind proposed (`None` for no kind) and the connection the
/// read went out over. Its answer counts only for that review, as long as
/// the same connection holds.
#[derive(Clone, PartialEq)]
pub(crate) struct KindAsked {
    pub number: u64,
    pub project: String,
    pub kind: Option<String>,
    pub link: Link,
}

/// The connection to the daemon a read went out over: a reply is held to
/// it, so one that comes back after the connection was replaced counts for
/// nothing.
#[derive(Clone)]
pub(crate) enum Link {
    Live(Weak<SubcConsumer>, u64),
    #[cfg(test)]
    Test(Option<u64>),
}

impl PartialEq for Link {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Live(a, epoch), Self::Live(b, other_epoch)) => {
                epoch == other_epoch && Weak::ptr_eq(a, b)
            }
            #[cfg(test)]
            (Self::Test(a), Self::Test(b)) => a == b,
            #[cfg(test)]
            _ => false,
        }
    }
}

impl Link {
    /// The connection the app has now, if it has one it can send over.
    pub(crate) fn current(s: &App) -> Option<Self> {
        let reported = s.data.sign_ins_transport_epoch;
        if reported == Some(0) {
            return None;
        }
        #[cfg(test)]
        if Shown::peek(&s.data.projects).calls.is_some() {
            return Some(Self::Test(reported));
        }
        let consumer = s.live.as_ref()?.consumer.get()?;
        let epoch = consumer.current_epoch();
        (reported.is_none() || reported == Some(epoch))
            .then(|| Self::Live(Arc::downgrade(consumer), epoch))
    }
}

impl Read {
    fn request(&self) -> wire_projects::Request {
        match self {
            Self::List(_) => wire_projects::enumerate(),
            Self::Removal(_, target) => target.preview(),
            Self::Domain(_, _, folder) => wire_projects::context(folder),
            Self::Pack(_, id) => wire_projects::get_pack(id),
            Self::Default(_, id) => wire_projects::pack_change_preview(id, None),
            Self::Preview(_, id, target) => wire_projects::pack_change_preview(id, target.as_ref()),
            Self::KindPreview(asked) => {
                wire_projects::kind_change_preview(&asked.project, asked.kind.as_deref())
            }
            Self::Defaults(_) => wire_projects::catalog_defaults(),
            Self::Kinds(_) => kinds::kinds(),
        }
    }

    fn reply(self, result: Result<Vec<u8>, subc_client_rs::CallError>) -> Event {
        fn read<T>(
            result: Result<Vec<u8>, subc_client_rs::CallError>,
            decode: impl FnOnce(&[u8]) -> serde_json::Result<T>,
        ) -> Option<T> {
            match result {
                Ok(bytes) => decode(&bytes)
                    .inspect_err(|error| alfonso_core::log_line!("projects read reply: {error}"))
                    .ok(),
                Err(error) => {
                    alfonso_core::log_line!("projects read: {error}");
                    None
                }
            }
        }
        match self {
            Self::List(reason) => Event::List(reason, read(result, wire_projects::listing)),
            Self::Removal(number, target) => {
                Event::RemovalPreview(number, removal::preview(&target, result).map(Box::new))
            }
            Self::Domain(epoch, id, _) => {
                Event::Domain(epoch, id, read(result, wire_projects::domain))
            }
            Self::Pack(epoch, id) => Event::Pack(epoch, id, read(result, wire_projects::pack)),
            Self::Default(epoch, id) => {
                Event::Default(epoch, id, read(result, wire_projects::pack_change))
            }
            Self::Preview(number, id, _) => {
                Event::Preview(number, id, read(result, wire_projects::pack_change))
            }
            Self::KindPreview(asked) => {
                let request =
                    wire_projects::kind_change_preview(&asked.project, asked.kind.as_deref());
                Event::KindPreview(asked, wire_projects::kind_preview_reply(&request, result))
            }
            Self::Defaults(epoch) => Event::Defaults(epoch, read(result, wire_projects::defaults)),
            Self::Kinds(visit) => Event::Kinds(
                visit,
                kinds::answer(
                    alfonso_core::wire::Op::ProjectKinds,
                    result,
                    kinds::kinds_reply,
                ),
            ),
        }
    }
}

/// The connection to this computer's daemon is a new one: whatever wants the
/// list reads it again, and a read that failed goes without its pause.
pub(super) fn link_changed(data: &mut Data) {
    let held = Shown::quiet(&mut data.projects);
    held.outdated = true;
    held.taken = None;
    held.again.all_at_once();
}

/// The list held may lack what is there now, though nothing it shows is known
/// to be wrong: whatever needs it reads it once more.
pub(super) fn outdated(data: &mut Data) {
    Shown::quiet(&mut data.projects).outdated = true;
}

/// The read of `owed` failed: it goes again after a pause that grows, while
/// something in sight still needs it.
pub(crate) fn failed(s: &mut App, owed: Owed) {
    let now = crate::gate::now(s);
    let again = &mut Shown::quiet(&mut s.data.projects).again;
    again.failed(owed.clone(), now);
    let ends = again.pause_ends(&owed);
    if let Some(at) = ends
        && let Some(live) = s.live.as_ref()
    {
        live.wake_in(at.saturating_duration_since(now));
    }
}

pub(crate) fn connected(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.projects).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

pub(crate) fn read(s: &mut App, read: Read) {
    let request = read.request();
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.projects).calls.clone() {
        let reply = read.reply(call(request));
        let held = Shown::quiet(&mut s.data.projects);
        if matches!(reply, Event::RemovalPreview(..))
            && let Some(delayed) = &mut held.delayed_removals
        {
            delayed.push(reply);
            return;
        }
        if matches!(reply, Event::List(ListRead::Refresh | ListRead::Check, _))
            && let Some(delayed) = &mut held.delayed_refresh
        {
            delayed.push(reply);
            return;
        }
        held.events.push(reply);
        s.wake_for_poll();
        return;
    }
    let live = s.live.as_ref().expect("checked the projects connection");
    let consumer = live
        .consumer
        .get()
        .expect("checked the projects consumer")
        .clone();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = read.reply(request.call(&consumer).await);
        out.change(move |data| Shown::quiet(&mut data.projects).events.push(reply));
    });
}

/// A removal is a single write. Whatever its outcome, never retry it on
/// reconnect. A fresh enumeration can show whether the registration remains.
pub(crate) fn remove(
    s: &mut App,
    number: u64,
    plan: removal::Plan,
    request: wire_projects::Request,
) {
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.projects).calls.clone() {
        let result = plan.receipt(call(request));
        let held = Shown::quiet(&mut s.data.projects);
        let reply = Event::Removed(number, result);
        if let Some(delayed) = &mut held.delayed_removals {
            delayed.push(reply);
            return;
        }
        held.events.push(reply);
        s.wake_for_poll();
        return;
    }
    let live = s.live.as_ref().expect("checked the projects connection");
    let consumer = live
        .consumer
        .get()
        .expect("checked the projects consumer")
        .clone();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = plan.receipt(request.call(&consumer).await);
        out.change(move |data| {
            Shown::quiet(&mut data.projects)
                .events
                .push(Event::Removed(number, result))
        });
    });
}

pub(crate) fn send(s: &mut App, mut pending: wire_projects::Pending) {
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.projects).calls.clone() {
        use std::{
            future::{Future, ready},
            task::{Context, Poll, Waker},
        };
        let result = {
            let mut future = std::pin::pin!(pending.send_with(|r| ready(call(r))));
            let Poll::Ready(result) = future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            else {
                panic!("the recorded calls are ready immediately")
            };
            result
        };
        Shown::quiet(&mut s.data.projects)
            .events
            .push(Event::Written(pending, result));
        s.wake_for_poll();
        return;
    }
    let live = s.live.as_ref().expect("checked the projects connection");
    let consumer = live
        .consumer
        .get()
        .expect("checked the projects consumer")
        .clone();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = pending.send(&consumer).await;
        out.change(move |data| {
            Shown::quiet(&mut data.projects)
                .events
                .push(Event::Written(pending, result))
        });
    });
}

#[cfg(test)]
pub(crate) type Calls = std::sync::Arc<
    dyn Fn(wire_projects::Request) -> Result<Vec<u8>, subc_client_rs::CallError> + Send + Sync,
>;
