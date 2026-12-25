//! The requests of the review that removes a project together with a choice
//! of its records, and their answers.
//!
//! Every read goes once, to exactly the computer it names. One about this
//! computer goes over the daemon connection the review was opened on, and
//! neither leaves nor is answered over a later one. One about a paired
//! computer goes over that computer's own link, which its machine id finds
//! in the account's pairings. A computer with no link answers with an
//! error, as one that didn't answer does: neither says there is nothing to
//! delete there.
//!
//! [`remove`] is the one write. The reads are sent by core
//! (`wire::projects::removal::reads`), which refuses every operation but
//! them, so no read path can carry it.

use std::sync::Arc;

use alfonso_core::{
    panes::projects::{
        placement::Computers,
        removal::{
            editor::{Read, SendTicket, Ticket, Write},
            served::Served,
        },
    },
    wire::{
        conn::Conn,
        projects::{
            Request,
            removal::{
                Plan,
                reads::{self, Here},
                roster,
            },
        },
    },
};
use subc_client_rs::{CallError, SubcConsumer};

use super::Link;
use crate::{shown::Shown, source::Data, state::App};

type Reply = Result<Vec<u8>, CallError>;

/// An answer, with the number of the opening it belongs to.
pub(crate) enum Event {
    /// What this computer says of itself.
    ThisComputer(u64, Reply),
    /// The project's members, for the membership read of that number.
    Members(u64, u64, Reply),
    /// The answer to one of the open review's reads.
    Read(u64, Ticket, Reply),
    /// The answer to the removal.
    Removed(u64, SendTicket, Reply),
}

/// Records what the module catalog of the daemon connection `epoch` lists.
/// No pane draws it.
pub(in crate::source) fn observe_served(data: &mut Data, epoch: u64, served: Served) {
    Shown::quiet(&mut data.projects).removal_served = Some((epoch, served));
}

/// The catalog is being read again, or the connection changed: what this
/// computer serves isn't known until the next list.
pub(in crate::source) fn forget_served(data: &mut Data) {
    Shown::quiet(&mut data.projects).removal_served = None;
}

/// What this computer serves of the review over `link`, when the catalog
/// of that very connection said so.
pub(crate) fn served(s: &App, link: &Link) -> Option<Served> {
    let (epoch, served) = Shown::peek(&s.data.projects).removal_served?;
    (epoch == link.epoch()).then_some(served)
}

/// Asks this computer for its own machine id and name.
pub(crate) fn this_computer(s: &mut App, link: &Link, opening: u64) {
    here(s, link, roster::this_computer_read(), move |reply| {
        Event::ThisComputer(opening, reply)
    });
}

/// Asks this computer for the project's members, when `plan` is of a
/// project shared between computers. Returns whether it did.
pub(crate) fn members(s: &mut App, link: &Link, opening: u64, read: u64, plan: &Plan) -> bool {
    let Ok(Some(request)) = roster::members_read(plan) else {
        return false;
    };
    here(s, link, request, move |reply| {
        Event::Members(opening, read, reply)
    });
    true
}

/// Sends one of the open review's reads. `this_computer` is the machine id
/// of the computer that serves the review.
pub(crate) fn read(s: &mut App, link: &Link, opening: u64, this_computer: &str, read: Read) {
    let Read {
        computer,
        request,
        ticket,
    } = read;
    let event = move |reply| Event::Read(opening, ticket, reply);
    if computer == this_computer {
        here(s, link, request, event);
        return;
    }
    let conn = paired(s, this_computer, &computer);
    let (Some(conn), Some(live)) = (conn, s.live.as_ref()) else {
        deliver(s, event(Err(reads::not_connected())));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = event(reads::read(&conn, &request).await);
        out.change(move |data| push(data, event));
    });
}

/// The link of the paired computer whose machine id is `machine`, by the
/// rule the Projects page names computers with: a machine id or a link two
/// pairings share reaches neither, and a name never finds a computer.
fn paired(s: &App, this_computer: &str, machine: &str) -> Option<Conn> {
    let computers = Computers::new(Some(this_computer), s.data.links.paired_entries());
    let fingerprint = computers.candidate(machine)?.fingerprint;
    let binding = Shown::peek(&s.data.computer_bindings).get(fingerprint)?;
    crate::source::computer_lists::paired_conn(&s.data, binding)
}

/// Sends the removal the person confirmed, once.
pub(crate) fn remove(s: &mut App, link: &Link, opening: u64, write: Write) {
    let Write {
        request, ticket, ..
    } = write;
    let event = move |reply| Event::Removed(opening, ticket, reply);
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.projects).calls.clone() {
        let reply = call(request);
        deliver(s, event(reply));
        return;
    }
    let (Some((consumer, epoch)), Some(live)) = (link.live(), s.live.as_ref()) else {
        deliver(s, event(Err(reads::another_connection())));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = event(send_once(&consumer, epoch, &request).await);
        out.change(move |data| push(data, event));
    });
}

/// Sends `request` over the daemon connection `epoch`, or not at all.
/// [`SubcConsumer::call`] would send it again when the daemon says the
/// first copy never reached the module; a request on a route opened for it
/// cannot leave twice, nor over a later connection.
async fn send_once(
    consumer: &SubcConsumer,
    epoch: u64,
    request: &Request,
) -> Result<Vec<u8>, CallError> {
    if consumer.current_epoch() != epoch {
        return Err(reads::another_connection());
    }
    let ((target, identity, body), options) = request.route_parts();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != epoch {
        return Err(reads::another_connection());
    }
    consumer.request(&route, body, options).await
}

/// Sends a read to this computer, and only over `link`.
fn here(
    s: &mut App,
    link: &Link,
    request: Request,
    event: impl FnOnce(Reply) -> Event + Send + 'static,
) {
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.projects).calls.clone() {
        assert!(
            reads::allowed(request.op()),
            "{:?} is no read",
            request.op()
        );
        let reply = call(request);
        deliver(s, event(reply));
        return;
    }
    let (Some((consumer, epoch)), Some(live)) = (link.live(), s.live.as_ref()) else {
        deliver(s, event(Err(reads::another_connection())));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = event(Here::new(consumer, epoch).read(&request).await);
        out.change(move |data| push(data, event));
    });
}

impl Link {
    /// The daemon connection it names, for telling a later one apart.
    pub(crate) fn epoch(&self) -> u64 {
        match self {
            Self::Live(_, epoch) => *epoch,
            #[cfg(test)]
            Self::Test(epoch) => epoch.unwrap_or(1),
        }
    }

    fn live(&self) -> Option<(Arc<SubcConsumer>, u64)> {
        match self {
            Self::Live(consumer, epoch) => Some((consumer.upgrade()?, *epoch)),
            #[cfg(test)]
            Self::Test(_) => None,
        }
    }
}

fn push(data: &mut Data, event: Event) {
    Shown::quiet(&mut data.projects)
        .events
        .push(super::Event::Review(event));
}

/// Hands over an answer known without asking anyone.
fn deliver(s: &mut App, event: Event) {
    #[cfg(test)]
    if let Some(delayed) = &mut Shown::quiet(&mut s.data.projects).delayed_removals {
        delayed.push(super::Event::Review(event));
        return;
    }
    push(&mut s.data, event);
    s.wake_for_poll();
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
