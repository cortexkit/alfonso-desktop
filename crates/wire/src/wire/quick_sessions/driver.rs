//! Runs the quick-session engine's reads over each computer's link. The app
//! hands in the links it has verified, the computers whose persona choices
//! some window shows, and the events its tasks report; the driver decides
//! which links the engine may use, sends the subscriptions, list pages and
//! persona reads the engine offers, and delivers each answer back on its
//! original ticket or watch epoch.
//!
//! The driver keeps no timer and never sends anything on its own: work
//! starts only inside [`Driver::reconcile`] and [`Driver::handle`], which
//! borrow the engine for the length of the call. Waits that depend on time
//! (a subscription's deadline for its first notice, the pause before
//! subscribing again after an end) are measured on the clock the app passes
//! in, and [`Driver::next_due`] says when the app must call again. Each task
//! holds its own link and the app's event sink, never the driver, and
//! dropping the driver stops every task.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use subc_client_rs::CallError;
use tokio::{runtime::Handle, time::Instant};

use crate::{
    quick_sessions::{
        Generation, ListDemand, OwnerKey, PageTicket, ReadTicket, Sessions, SubscribeDemand,
        WatchId,
    },
    wire::{
        call_options,
        conn::{Conn, not_offered_code},
        quick_sessions::decode_notice,
    },
};

mod backoff;
mod bindings;
mod epoch;
mod personas;
mod tasks;

#[cfg(test)]
mod tests;

use backoff::Backoff;
use bindings::Verdict;
use epoch::{End, Epoch};
use tasks::Tasks;

/// Queues an [`Event`] onto the app's change channel. It must not call back
/// into the driver: the app hands the event to [`Driver::handle`] later.
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// The link the app has verified for one computer, under the app's own
/// strictly increasing sequence number for that computer.
#[derive(Clone)]
pub struct Binding {
    /// The computer's ID from the directory.
    pub owner: OwnerKey,
    /// The app's sequence number for this link. A higher number replaces the
    /// link; a number the driver has already seen is never accepted again
    /// for a different link.
    pub generation: u64,
    /// The exact link to that computer.
    pub conn: Conn,
}

/// What one [`Driver::reconcile`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reconciled {
    /// Computers whose supplied link was refused. They stay disconnected
    /// until a single link with a higher sequence number than any seen.
    pub rejected: Vec<OwnerKey>,
    /// Whether anything a window shows may have changed.
    pub changed: bool,
}

/// How far one computer's persona choices have been read on its current link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonaStatus {
    /// No read has started on the current link.
    NotRequested,
    /// A read is on its way, or another follows the one that answered.
    Reading,
    /// The latest read applied its choices.
    Ready,
    /// The latest read failed; any earlier choices stay as they were.
    Failed,
}

/// The answer of one task, to hand to [`Driver::handle`].
pub struct Event(Kind);

enum Kind {
    Personas {
        ticket: ReadTicket,
        reply: Result<Vec<u8>, CallError>,
    },
    /// One frame of a subscription, exactly as the link delivered it.
    Notice { watch: WatchId, body: Vec<u8> },
    /// The subscription closed, was refused, or could not be opened.
    Ended { watch: WatchId, end: End },
    Page {
        ticket: PageTicket,
        reply: Result<Vec<u8>, CallError>,
    },
}

/// Sends the engine's reads for every bound computer and delivers their
/// answers. Pair one driver with one [`Sessions`] for their whole life.
pub struct Driver {
    runtime: Handle,
    sink: Sink,
    owners: BTreeMap<OwnerKey, Owner>,
}

#[derive(Default)]
struct Owner {
    /// The greatest sequence number ever supplied for this computer.
    watermark: u64,
    active: Option<Active>,
    /// Whether the last reconcile listed this computer's persona choices.
    wanted: bool,
    persona: personas::Read,
    /// The persona reads on the current link.
    tasks: Tasks,
    /// The subscription in use and the pages read under it.
    epoch: Option<Epoch>,
    /// The current link explicitly refused its watch or whole list operation.
    list_unsupported: bool,
    backoff: Backoff,
    /// When the subscription the engine offers may be sent, if it is being
    /// held back after an end.
    held: Option<Instant>,
}

/// The link in use and the sequence number it was accepted under.
struct Active {
    sequence: u64,
    conn: Conn,
}

impl Owner {
    /// Stop using the current link: the engine withdraws it, its tasks stop,
    /// and its reads start over on the next accepted link. Returns whether
    /// there was a link to withdraw.
    fn disconnect(&mut self, sessions: &mut Sessions, key: &OwnerKey) -> bool {
        self.tasks.cancel();
        self.persona = personas::Read::default();
        self.epoch = None;
        self.list_unsupported = false;
        let Some(active) = self.active.take() else {
            return false;
        };
        sessions.link_lost(key, Generation::new(active.sequence));
        true
    }

    /// Count an end of the current subscription, which ended at `now` after
    /// delivering its first notice at `baseline`, if it did.
    fn ended(
        &mut self,
        sessions: &Sessions,
        key: &OwnerKey,
        baseline: Option<Instant>,
        now: Instant,
    ) {
        let offered = sessions
            .subscribe_demand()
            .any(|offer| offer.owner() == key);
        self.backoff.ended(now, baseline, offered);
    }
}

impl Driver {
    /// A driver with no links. Nothing is sent until a reconcile binds one.
    pub fn new(handle: Handle, sink: Sink) -> Self {
        Self {
            runtime: handle,
            sink,
            owners: BTreeMap::new(),
        }
    }

    /// Apply the app's current links and persona interest, and start every
    /// read they call for. `refresh` asks once more for the choices of each
    /// listed computer that is also in `personas`.
    pub fn reconcile(
        &mut self,
        sessions: &mut Sessions,
        bindings: &[Binding],
        personas: &BTreeSet<OwnerKey>,
        refresh: &BTreeSet<OwnerKey>,
        now: Instant,
    ) -> Reconciled {
        let before = self.statuses();
        let mut result = Reconciled::default();
        let mut supplied: BTreeMap<&OwnerKey, Vec<&Binding>> = BTreeMap::new();
        for binding in bindings {
            supplied.entry(&binding.owner).or_default().push(binding);
        }
        for (key, owner) in &mut self.owners {
            if !supplied.contains_key(key) {
                result.changed |= owner.disconnect(sessions, key);
            }
        }
        for (key, entries) in supplied {
            let known = self.owners.get(key);
            let verdict = bindings::judge(
                known.map(|owner| owner.watermark),
                known.and_then(|owner| owner.active.as_ref()),
                &entries,
            );
            let owner = self.owners.entry(key.clone()).or_default();
            let highest = entries.iter().map(|entry| entry.generation).max();
            owner.watermark = owner.watermark.max(highest.unwrap_or_default());
            match verdict {
                Verdict::Keep => {}
                Verdict::Connect(entry) => {
                    owner.tasks.cancel();
                    owner.persona = personas::Read::default();
                    owner.epoch = None;
                    owner.list_unsupported = false;
                    owner.backoff = Backoff::default();
                    sessions.connect(key, Generation::new(entry.generation));
                    owner.active = Some(Active {
                        sequence: entry.generation,
                        conn: entry.conn.clone(),
                    });
                    result.changed = true;
                }
                Verdict::Refuse => {
                    result.rejected.push(key.clone());
                    result.changed |= owner.disconnect(sessions, key);
                }
            }
        }
        result.changed |= self.expire(sessions, now);
        self.dispatch(sessions, now);
        for (key, owner) in &mut self.owners {
            owner.wanted = personas.contains(key);
            if !owner.wanted {
                owner.persona.lose_interest();
            } else if owner.active.is_some() && owner.persona.wants_read(refresh.contains(key)) {
                start_read(&self.runtime, &self.sink, sessions, key, owner);
            }
        }
        result.changed |= self.owners.iter().any(|(key, owner)| {
            let was = before.get(key).copied();
            owner.persona.status() != was.unwrap_or(PersonaStatus::NotRequested)
        });
        result
    }

    /// Deliver one task's answer to the engine and send whatever it makes
    /// due. Returns whether a window showing the answer should be redrawn.
    pub fn handle(&mut self, sessions: &mut Sessions, event: Event, now: Instant) -> bool {
        // Overdue subscriptions end first, so a first notice handled at or
        // after its deadline finds its subscription already given up.
        let expired = self.expire(sessions, now);
        let delivered = match event.0 {
            Kind::Personas { ticket, reply } => self.personas_reply(sessions, ticket, reply),
            Kind::Notice { watch, body } => self.notice(sessions, &watch, &body, now),
            Kind::Ended { watch, end } => self.watch_ended(sessions, &watch, end, now),
            Kind::Page { ticket, reply } => {
                let accepted = sessions.list_reply(&ticket, reply.as_deref()).is_some();
                if accepted
                    && ticket.is_whole_rail()
                    && let Some(owner) = self.owners.get_mut(ticket.watch().owner())
                {
                    owner.list_unsupported = reply
                        .as_ref()
                        .is_err_and(|error| not_offered_code(error).is_some());
                }
                accepted
            }
        };
        self.dispatch(sessions, now);
        expired || delivered
    }

    /// When the app must call [`Self::reconcile`] again even if nothing else
    /// changes: the first moment a held-back subscription may be sent, or a
    /// new subscription is given up for having delivered nothing.
    pub fn next_due(&self) -> Option<Instant> {
        self.owners
            .values()
            .flat_map(|owner| {
                let opening = owner.epoch.as_ref().and_then(|epoch| epoch.opening_until);
                [owner.held, opening]
            })
            .flatten()
            .min()
    }

    /// How far this computer's persona choices have been read on its link.
    pub fn persona_status(&self, owner: &OwnerKey) -> PersonaStatus {
        self.owners
            .get(owner)
            .map_or(PersonaStatus::NotRequested, |owner| owner.persona.status())
    }

    /// Whether this computer explicitly refused the current link's watch or
    /// whole list as an unknown operation, with no newer read in flight.
    pub fn list_unsupported(&self, owner: &OwnerKey) -> bool {
        self.owners
            .get(owner)
            .is_some_and(|owner| owner.list_unsupported)
    }

    fn statuses(&self) -> BTreeMap<OwnerKey, PersonaStatus> {
        self.owners
            .iter()
            .map(|(key, owner)| (key.clone(), owner.persona.status()))
            .collect()
    }

    /// Give up every subscription whose first notice has not arrived by its
    /// deadline. Each one counts as an end. Returns whether any was current.
    fn expire(&mut self, sessions: &mut Sessions, now: Instant) -> bool {
        let mut expired = false;
        for (key, owner) in &mut self.owners {
            let overdue = owner
                .epoch
                .take_if(|epoch| epoch.opening_until.is_some_and(|deadline| deadline <= now));
            if let Some(epoch) = overdue
                && sessions.is_current_watch(&epoch.id)
            {
                sessions.watch_ended(&epoch.id);
                owner.ended(sessions, key, None, now);
                expired = true;
            }
        }
        expired
    }

    /// Stop the subscriptions the engine no longer uses, then send every
    /// subscription and list page it offers, holding back a subscription
    /// while its computer's wait after an end runs.
    fn dispatch(&mut self, sessions: &mut Sessions, now: Instant) {
        for owner in self.owners.values_mut() {
            if owner
                .epoch
                .as_ref()
                .is_some_and(|epoch| !sessions.is_current_watch(&epoch.id))
            {
                owner.epoch = None;
            }
            owner.held = None;
        }
        let offers: Vec<SubscribeDemand> = sessions.subscribe_demand().collect();
        for offer in offers {
            let Some(owner) = self.owners.get_mut(offer.owner()) else {
                continue;
            };
            let Some(active) = owner
                .active
                .as_ref()
                .filter(|active| Generation::new(active.sequence) == offer.generation())
            else {
                continue;
            };
            if let Some(due) = owner.backoff.holds(now) {
                owner.held = Some(due);
                continue;
            }
            let Some((id, request)) = sessions.take_subscribe(&offer) else {
                continue;
            };
            owner.list_unsupported = false;
            let conn = active.conn.clone();
            owner.epoch = Some(Epoch::start(
                &self.runtime,
                &self.sink,
                conn,
                id,
                request,
                now,
            ));
        }
        let pages: Vec<ListDemand> = sessions.list_demand().collect();
        for demand in pages {
            let Some(owner) = self.owners.get_mut(demand.watch().owner()) else {
                continue;
            };
            let (Some(active), Some(epoch)) = (
                &owner.active,
                owner
                    .epoch
                    .as_mut()
                    .filter(|epoch| &epoch.id == demand.watch()),
            ) else {
                continue;
            };
            let Some((ticket, request)) = sessions.take_list(&demand) else {
                continue;
            };
            if ticket.is_whole_rail() {
                owner.list_unsupported = false;
            }
            epoch.page(
                &self.runtime,
                &self.sink,
                active.conn.clone(),
                ticket,
                request,
            );
        }
    }

    /// Deliver one frame of the current subscription. The first frame must
    /// be a valid notice listing changes; the engine gives the subscription
    /// up otherwise, which counts as an end.
    fn notice(&mut self, sessions: &mut Sessions, id: &WatchId, body: &[u8], now: Instant) -> bool {
        if !sessions.is_current_watch(id) {
            return false;
        }
        let Some(owner) = self.owners.get_mut(id.owner()) else {
            return false;
        };
        let Some(epoch) = owner.epoch.as_mut().filter(|epoch| &epoch.id == id) else {
            return false;
        };
        let opening = epoch.baseline.is_none();
        sessions.watch_notice(id, body);
        if sessions.is_current_watch(id) {
            if opening {
                epoch.baseline = Some(now);
                epoch.opening_until = None;
            }
        } else {
            owner.epoch = None;
            if opening {
                owner.ended(sessions, id.owner(), None, now);
            }
        }
        if !opening && real_change(body) {
            owner.backoff.reset();
        }
        true
    }

    /// The current subscription closed, was refused or never opened. An end
    /// of a subscription already given up is ignored, and not logged.
    fn watch_ended(
        &mut self,
        sessions: &mut Sessions,
        id: &WatchId,
        end: End,
        now: Instant,
    ) -> bool {
        if !sessions.is_current_watch(id) {
            return false;
        }
        let Some(owner) = self.owners.get_mut(id.owner()) else {
            return false;
        };
        end.report();
        owner.list_unsupported = end == End::NotOffered;
        let baseline = owner
            .epoch
            .take_if(|epoch| &epoch.id == id)
            .and_then(|epoch| epoch.baseline);
        sessions.watch_ended(id);
        owner.ended(sessions, id.owner(), baseline, now);
        true
    }

    fn personas_reply(
        &mut self,
        sessions: &mut Sessions,
        ticket: ReadTicket,
        reply: Result<Vec<u8>, CallError>,
    ) -> bool {
        // A ticket the owner no longer waits for comes from a task that was
        // stopped when its link went away; the engine would ignore it too.
        let Some(owner) = self.owners.get_mut(ticket.owner()) else {
            return false;
        };
        if !owner.persona.awaits(&ticket) {
            return false;
        }
        let before = owner.persona.status();
        let outcome = sessions.personas_reply(&ticket, reply.as_deref());
        if owner.persona.finished(outcome.as_ref()) {
            start_read(&self.runtime, &self.sink, sessions, ticket.owner(), owner);
        }
        outcome.is_some() || owner.persona.status() != before
    }
}

/// Whether a notice after the first one names a row that changed or was
/// deleted. A notice that only reports skipped versions is not a change.
fn real_change(body: &[u8]) -> bool {
    decode_notice(body).is_ok_and(|notice| {
        let named = |ids: Option<Vec<String>>| ids.is_some_and(|ids| !ids.is_empty());
        named(notice.changed) || named(notice.deleted)
    })
}

/// Ask the engine for a persona read on the owner's link and send it.
fn start_read(
    runtime: &Handle,
    sink: &Sink,
    sessions: &mut Sessions,
    key: &OwnerKey,
    owner: &mut Owner,
) {
    let Some(active) = &owner.active else {
        return;
    };
    let Some((ticket, request)) = sessions.request_personas(key) else {
        return;
    };
    owner.persona.started(ticket.clone());
    let conn = active.conn.clone();
    let sink = sink.clone();
    owner.tasks.spawn(runtime, async move {
        let reply = conn
            .call(request.op(), request.params(), call_options())
            .await;
        sink(Event(Kind::Personas { ticket, reply }));
    });
}
