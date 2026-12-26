//! Evidence for revision-based edits, kept separately from the rows shown
//! after a failed read or while a new one is on its way.

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::persona_config::Route as Connection;
use alfonso_core::wire::agent_configuration::{Configured, Hint, HintKind, Refused};

use crate::source::Data;
use crate::source::reach::WritePlace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Route {
    place: WritePlace,
    connection: Connection,
}

impl Route {
    pub(super) fn of(data: &Data, agent: &str) -> Self {
        let place = data.write_place(agent);
        let offers = place
            .fingerprint()
            .and_then(|computer| offers(data, computer));
        Self {
            place,
            connection: Connection {
                binding: data.binding_number(agent),
                transport: data.sign_ins_transport_epoch,
                offers,
            },
        }
    }

    /// The same as core counts it, for what the page sent over it.
    pub(super) fn connection(&self) -> Connection {
        self.connection
    }

    pub(super) fn computer(&self) -> Option<&str> {
        self.place.computer()
    }

    pub(super) fn ready(&self) -> bool {
        self.connection.transport != Some(0) && !matches!(self.place, WritePlace::Waiting(_))
    }

    /// Whether both are the same connections, whatever the paired computer
    /// said since of what it shares: its answer to a call sent before that
    /// still says what the call came to.
    pub(super) fn same_connection(&self, other: &Self) -> bool {
        self.place == other.place && same_connection(self.connection, other.connection)
    }

    /// The computer that holds the Fonso, also while the app has no link to
    /// it: what was read there stays its answer until another one comes.
    pub(super) fn holder(&self) -> Option<&str> {
        self.place.computer()
    }
}

/// The number of what the paired computer `computer` last said it shares
/// with this app, over its link now; none before it has said. A computer
/// that connects anew says it again under another number, even with the link
/// it had, so a read or a press from before that is told from one after it.
fn offers(data: &Data, computer: &str) -> Option<u64> {
    let link = data.computer_bindings.get(computer)?;
    let offers = &data.details_actions.offers;
    offers.catalog(computer, link)?.generation()?;
    offers.receipt(computer, link)
}

fn same_connection(a: Connection, b: Connection) -> bool {
    a.binding == b.binding && a.transport == b.transport
}

/// A read's revision plus the identity of the read that proved it. Another
/// read at the same revision cannot make an earlier press usable again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReadStamp {
    pub(crate) revision: u64,
    serial: u64,
    pub(crate) watch: Option<u64>,
    connection: Connection,
}

impl ReadStamp {
    /// A stamp for a picture, which reads nothing and sends nothing: no read
    /// is ever made over it.
    pub(crate) fn pictured() -> Self {
        Self {
            revision: 0,
            serial: 0,
            watch: None,
            connection: Connection::default(),
        }
    }

    pub(crate) fn same_connection(self, other: Self) -> bool {
        same_connection(self.connection, other.connection)
    }
}

// The watch publishes a receipt before queuing its event for the window.
// A command cannot use the old read while the event waits to be applied.
#[derive(Default)]
pub(super) struct WatchSignal(AtomicU64);

impl WatchSignal {
    pub(super) fn publish(&self) -> u64 {
        self.0.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub(super) fn current(&self, receipt: u64) -> bool {
        self.0.load(Ordering::Acquire) == receipt
    }
}

#[derive(Default)]
pub(super) struct Currency {
    pub(super) route: Option<Route>,
    pub(super) due: bool,
    pub(super) reading: Option<u64>,
    pub(super) read: Option<ReadStamp>,
    pub(super) receipt: u64,
    pub(super) watch: Option<u64>,
}

impl Currency {
    pub(super) fn due() -> Self {
        Self {
            due: true,
            ..Self::default()
        }
    }

    pub(super) fn parked(route: Option<Route>) -> Self {
        Self {
            route,
            ..Self::due()
        }
    }

    /// Makes a read due, and nothing asked before it counts: neither the
    /// last read nor one still on its way can back a change any more. Asking
    /// again before that read starts asks for the same one. Says whether a
    /// read wasn't due already.
    pub(super) fn refresh(&mut self) -> bool {
        let was = self.due;
        self.due = true;
        self.reading = None;
        self.read = None;
        !was
    }

    pub(super) fn start_read(&mut self, serial: u64) {
        self.due = false;
        self.reading = Some(serial);
    }

    pub(super) fn read_succeeded(&mut self, serial: u64, revision: Option<u64>) {
        self.read = revision.and_then(|revision| {
            let route = self.route.as_ref()?;
            Some(ReadStamp {
                revision,
                serial,
                watch: self.watch,
                connection: route.connection,
            })
        });
    }

    /// Any hint makes a read due, whatever revision it names: a skill
    /// installed, or a pinned skill reaching the prompt, wakes the watch
    /// without a new revision of the configuration. A resync starts a watch
    /// that no read already due knows of, so it always counts as a change.
    pub(super) fn hinted(&mut self, hint: &Hint) -> bool {
        self.refresh() | (hint.kind == HintKind::Resync)
    }
}

/// Both editors retire the read on a success, a revision conflict or a
/// refusal over the skills, which says that the skills the person chose from
/// are out of date but names no revision. A refusal without evidence of a
/// change leaves the read available for a retry.
pub(super) fn changed(result: &Result<Configured, Refused>) -> Option<Option<u64>> {
    match result {
        Ok(saved) => Some(Some(saved.revision)),
        Err(Refused::Changed(revision)) => Some(*revision),
        Err(Refused::SkillInventoryStale | Refused::SkillSourceUnavailable) => Some(None),
        _ => None,
    }
}
