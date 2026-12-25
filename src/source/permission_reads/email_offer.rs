//! What the email rule form offers, from the app's side: the Fonsos and the
//! computers it can list, and, for each computer a form chose, the Gmail
//! addresses that computer can send from.
//!
//! A form says which computer it chose ([`Data::choose_email_computer`]).
//! From then on that computer's Service Connections is followed over the
//! one connection that reaches it: this computer's own, or a paired
//! computer's link through the email operations its catalog shares
//! ([`super::paired::Route`]). A `connections.watch` opens there, naming no
//! digest, so its first frame comes at once and says the watch works. That
//! frame, and every later one, has the senders read again
//! (`connections.email_senders`, with an empty request), beside a read of the
//! connections overview that can only name a connection or contradict its
//! credential ([`OverviewRead`]). The overview's own watch says nothing of
//! the senders, so each of its changes reads them again.
//!
//! The addresses read can be relied on only while the watch they were read
//! under stays open: when it ends, a saving press can't use them until a
//! watch opens again and a read under it answers. Each change the watch
//! tells of lets go of the read on its way, if any, and no press can use
//! the addresses until the read that change starts is taken in; they stay
//! drawn meanwhile. A read begun before the last one taken in never
//! changes them. A watch that never opened leaves nothing read, which the
//! form shows as a failed read. A computer whose connection changes, or
//! that stops sharing what saving takes, starts over from nothing: its
//! addresses are pending again, and they are read anew once it can be
//! reached again.
//!
//! A press on Allow sending reads the senders once more ([`press`]): only a
//! read that leaves the reviewed rule exactly as drawn can hand it on to be
//! saved. The save itself, which asks the input gate and sends the one
//! `rules.add`, is [`save`]'s; nothing else here writes anything.
//!
//! Nothing read here is written to the log: addresses, accounts and
//! connection names stay in memory, and a failed read is logged only as
//! having failed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use alfonso_core::panes::email_rule::{Computer, Fonso, Method, MethodKind, Offer, Senders};
use alfonso_core::panes::projects::placement::{Computers, directory_name};
use alfonso_core::wire::connections::email_senders::{self, OverviewRead, OverviewTag};
use alfonso_core::wire::{REOPEN_AFTER, retry_wait};
use cortexkit_agent_identity::FleetAgentRole;
use tokio::sync::oneshot;

use super::paired::{self, Interest, Route};
use crate::shown::{Shown, ShownBy};
use crate::source::{Data, Live};

mod press;
mod save;
mod transport;
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use press::{AttemptId, Matched, PressRead};
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use save::{AllowToken, SaveState};
// This computer's rules module's stand-in and what it answers, for the
// dialog's tests.
#[cfg(test)]
pub(crate) use save::route::{Answer, StandIn};
use transport::{Transport, follow};

/// One opening of the email rule form in one window. Each opening chooses
/// at most one computer, and lets go of only its own choice.
pub(crate) type Opening = Interest;

/// Every open form's choice of computer, and what each chosen computer
/// offers.
#[derive(Default)]
pub(crate) struct Offers {
    /// Each open form, with the computer it chose, by machine id, if any.
    openings: HashMap<Opening, Option<String>>,
    /// Each computer some form chose, by machine id.
    computers: BTreeMap<String, Watched>,
    /// Each press's read of the senders, by the number it was given.
    presses: BTreeMap<u64, press::Attempt>,
    /// The last number given to a watch, a read or a press. Numbers are
    /// never given twice, so nothing answering an earlier one is taken for
    /// a later one.
    serial: u64,
    /// When the app was last asked to wake for a watch to open again.
    wake: Option<Instant>,
    /// Each form's save: what it draws, its press and its rule on its way.
    saves: save::Saves,
}

impl Offers {
    /// Whether some form is open: then the computers it can list, and their
    /// names and offers, are wanted.
    pub(crate) fn wanted(&self) -> bool {
        !self.openings.is_empty()
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Stops following each computer no form has chosen.
    fn let_go(&mut self) {
        let chosen: HashSet<&String> = self.openings.values().flatten().collect();
        self.computers.retain(|machine, _| chosen.contains(machine));
    }
}

/// One chosen computer: the connection it is followed over, its watch, and
/// the senders read there.
struct Watched {
    /// The way the computer was reached when it was first followed; none
    /// until it can be reached with every operation saving takes.
    over: Option<Way>,
    /// The watch on its way, if any.
    watch: Option<Subscription>,
    /// When the next watch may open, while none is.
    reopen_at: Option<Instant>,
    /// Watches in a row that ended other than cleanly, which set the pause
    /// before the next one.
    failures: u32,
    senders: Senders,
    /// The senders were read under the watch open now, after the last
    /// change it told of. A change clears it until the read it starts is
    /// taken in; the senders stay drawn meanwhile.
    fresh: bool,
    /// A read is due at the next poll.
    due: bool,
    /// The read on its way, if any. A frame of the watch lets go of it at
    /// once, so its answer is never taken in after the change.
    reading: Option<Reading>,
    /// The number of the last read taken in, the watch's or a press's.
    /// Numbers grow with every read begun, so a read begun before it, even
    /// one that answers later, never changes what is offered.
    applied: u64,
}

impl Watched {
    fn new() -> Self {
        Self {
            over: None,
            watch: None,
            reopen_at: None,
            failures: 0,
            senders: Senders::pending(),
            fresh: false,
            due: false,
            reading: None,
            applied: 0,
        }
    }

    /// Whether a press may rely on the senders held: the watch is open,
    /// the senders were read after its last change, they are a list, and no
    /// read is due or on its way. Whether the computer is still reached as
    /// it was is the caller's to check.
    fn settled(&self) -> bool {
        self.fresh
            && !self.due
            && self.reading.is_none()
            && self.watch.as_ref().is_some_and(|watch| watch.open)
            && self.senders.list().is_some()
    }
}

/// One `connections.watch`, by its number. Dropping it ends the watch.
struct Subscription {
    number: u64,
    /// Its first frame came: it works.
    open: bool,
    /// How many frames since the first said something changed.
    changes: u64,
    _stop: oneshot::Sender<()>,
}

/// One read of the senders and the overview, by its number, under the
/// watch numbered `watch`.
struct Reading {
    serial: u64,
    watch: u64,
    tag: OverviewTag,
}

/// How a computer is reached.
#[derive(Clone)]
enum Way {
    /// This computer, over the app's connection numbered `link`.
    Here { link: u64 },
    /// A paired computer, over its link and the offers its catalog gave.
    Paired(Route),
}

impl Way {
    /// Whether `other` reaches the computer over the same connection.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Here { link }, Self::Here { link: now }) => link == now,
            (Self::Paired(held), Self::Paired(now)) => held.link() == now.link(),
            _ => false,
        }
    }

    /// The connection's number, which an overview read is tagged with.
    fn generation(&self) -> u64 {
        match self {
            Self::Here { link } => *link,
            Self::Paired(route) => route.link().1,
        }
    }
}

/// Where a Fonso lives, as its place's claim says: the machine id of the
/// computer that holds it, and which side of a move it is on, if one is
/// under way. Any change to it is a move.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Residence {
    machine: String,
    moving: Option<String>,
}

/// This computer and the paired computers the app can tell apart, once the
/// directory has named this computer (`placement::Computers`).
fn computers(data: &Data) -> Option<Computers<'_>> {
    let here = Shown::peek(&data.project_computers).this_computer()?;
    let computers = Computers::new(Some(here), data.links.paired_entries());
    computers.this_computer().is_some().then_some(computers)
}

/// Where the Fonso `agent` lives, while its place can be trusted: a claim
/// confirmed recently, held by this computer or by a paired computer the
/// app can tell apart, by its machine id. None for any other claim, which
/// leaves the Fonso out of the form.
fn residence(data: &Data, computers: &Computers<'_>, agent: &str) -> Option<Residence> {
    let place = ShownBy::peek(&data.places).by_agent.get(agent)?;
    if place.stale || place.agent_id != agent {
        return None;
    }
    let holder = place.holder_box.as_deref()?;
    // `Computers` admits only machine ids, so a holder that isn't one
    // matches neither this computer nor a candidate.
    let verified = match place.status.as_str() {
        "held_here" => computers.this_computer() == Some(holder),
        "held_elsewhere" => computers.candidate(holder).is_some(),
        _ => false,
    };
    verified.then(|| Residence {
        machine: holder.to_owned(),
        moving: place.moving.as_ref().map(|moving| moving.side.clone()),
    })
}

/// The way to `machine` now with every operation saving takes: this
/// computer while its connection is up, or a paired computer over its
/// current link whose catalog shares them all. None otherwise.
fn way_now(data: &Data, machine: &str) -> Option<Way> {
    let computers = computers(data)?;
    if computers.this_computer() == Some(machine) {
        let reads = &data.permission_reads;
        return (!reads.down).then_some(Way::Here { link: reads.link });
    }
    let route = paired::route_now(data, machine)?;
    route.email(machine).ok()?.check_save().ok()?;
    Some(Way::Paired(route))
}

/// Whether `way` still reaches `machine` as it did: over the connection
/// that reaches it now, and, for a paired computer, with the offers it was
/// reached with still standing. An offer withdrawn, or a new session, shows
/// on those offers even once the computer shares them again.
fn current(data: &Data, machine: &str, way: &Way) -> bool {
    let offers_stand = match way {
        Way::Here { .. } => true,
        Way::Paired(route) => route
            .email(machine)
            .and_then(|email| email.check_save())
            .is_ok(),
    };
    offers_stand && way_now(data, machine).is_some_and(|now| way.same(&now))
}

impl Data {
    /// What the email rule form offers now. The Fonsos are the fleet's
    /// heads and workspace heads whose place says, by machine id, which of
    /// these computers holds them, in the order of their names. The
    /// computers are this computer, then each paired computer the app can
    /// tell apart, in the paired inventory's order: this computer by the
    /// name its Computers inventory gives it, a paired one by its name
    /// there, or else by the one name the directory gives it. Each offers
    /// Gmail, with the senders as last read for a computer a form chose,
    /// and pending for any other. Nothing at all until the directory has
    /// named this computer.
    pub(crate) fn email_offer(&self) -> Offer {
        let Some(computers) = computers(self) else {
            return Offer::default();
        };
        let mut fonsos: Vec<Fonso> = self
            .fleet
            .agents
            .values()
            .filter(|identity| {
                matches!(
                    identity.role,
                    FleetAgentRole::Head | FleetAgentRole::WorkspaceHead
                )
            })
            .filter(|identity| residence(self, &computers, &identity.agent_id).is_some())
            .map(|identity| Fonso {
                agent_id: identity.agent_id.clone(),
                name: identity.display_name.clone(),
            })
            .collect();
        fonsos.sort_by(|one, other| {
            one.name
                .to_lowercase()
                .cmp(&other.name.to_lowercase())
                .then_with(|| one.agent_id.cmp(&other.agent_id))
        });
        let directory = Shown::peek(&self.project_computers).directory();
        let here = computers.this_computer().map(|machine| {
            let name = self
                .computers
                .inventory
                .as_ref()
                .and_then(|inventory| inventory.name.clone());
            (machine, true, name)
        });
        let paired = computers.candidates().iter().map(|candidate| {
            let name = self
                .paired_computer_name(candidate.fingerprint)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .or_else(|| directory.and_then(|held| directory_name(held, candidate.machine)))
                .map(str::to_owned);
            (candidate.machine, false, name)
        });
        let computers = here
            .into_iter()
            .chain(paired)
            .map(|(machine, here, name)| Computer {
                machine_id: machine.to_owned(),
                here,
                name,
                can_save: way_now(self, machine).is_some(),
                methods: vec![Method {
                    kind: MethodKind::Gmail,
                    senders: self.email_senders(machine),
                }],
            })
            .collect();
        Offer { fonsos, computers }
    }

    /// The senders last read on `machine`, while a form has it chosen and
    /// it is followed; pending otherwise.
    fn email_senders(&self, machine: &str) -> Senders {
        self.permission_reads
            .offers
            .computers
            .get(machine)
            .filter(|watched| watched.over.is_some())
            .map_or_else(Senders::pending, |watched| watched.senders.clone())
    }

    /// Whether a press may rely on the senders read on `machine`: they
    /// answered with a list, under the watch open now and after the last
    /// change it told of, with no read due or on its way, over the
    /// connection that reaches the computer now, with every operation
    /// saving takes.
    pub(crate) fn email_senders_usable(&self, machine: &str) -> bool {
        let Some(watched) = self.permission_reads.offers.computers.get(machine) else {
            return false;
        };
        let Some(way) = &watched.over else {
            return false;
        };
        watched.settled() && current(self, machine, way)
    }

    /// The email rule form opened in `opening`: the computers it can list
    /// are named and their offers observed, until it is let go.
    pub(crate) fn open_email_offer(&mut self, opening: Opening) {
        self.permission_reads
            .offers
            .openings
            .entry(opening)
            .or_insert(None);
    }

    /// The form in `opening` chose the computer `machine`, or none. The
    /// computer is followed from the next poll, and a press made on the
    /// form's earlier choice reads nothing more. False, and nothing kept,
    /// for a value that is no machine id at all.
    pub(crate) fn choose_email_computer(
        &mut self,
        opening: Opening,
        machine: Option<&str>,
    ) -> bool {
        if machine.is_some_and(|machine| !paired::machine_id(machine)) {
            return false;
        }
        let offers = &mut self.permission_reads.offers;
        let chosen = offers.openings.entry(opening).or_insert(None);
        if chosen.as_deref() == machine {
            return true;
        }
        *chosen = machine.map(str::to_owned);
        press::retire_opening(&mut offers.presses, opening, press::Why::Closed);
        if let Some(machine) = machine {
            offers
                .computers
                .entry(machine.to_owned())
                .or_insert_with(Watched::new);
        }
        offers.let_go();
        save::sweep(self);
        true
    }

    /// The form in `opening` closed: its press, if any, reads nothing
    /// more, its save goes nowhere unless it has already been handed to
    /// its connection, and a computer no other form chose stops being
    /// followed.
    pub(crate) fn forget_email_opening(&mut self, opening: Opening) {
        save::forget(self, opening);
        let offers = &mut self.permission_reads.offers;
        offers.openings.remove(&opening);
        offers
            .presses
            .retain(|_, attempt| attempt.opening() != opening);
        offers.let_go();
        save::sweep(self);
    }

    /// The form in `opening` was covered by another dialog: a press made on
    /// it reads nothing more, and a new one is needed once it shows again.
    /// Being covered is a change of what the form draws, so a save of it not
    /// yet handed to its connection goes nowhere.
    pub(crate) fn retire_email_presses(&mut self, opening: Opening) {
        let presses = &mut self.permission_reads.offers.presses;
        press::retire_opening(presses, opening, press::Why::Closed);
        save::covered(self, opening);
    }
}

/// The pairings whose offers must be observed for the forms open now:
/// every paired computer a form can list, as its Computer menu can offer
/// only one that shares what saving takes.
pub(super) fn offers_needed(data: &Data) -> Vec<String> {
    if !data.permission_reads.offers.wanted() {
        return Vec::new();
    }
    computers(data)
        .map(|computers| {
            computers
                .candidates()
                .iter()
                .map(|candidate| candidate.fingerprint.to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The app's connection to this computer dropped or came back: whatever
/// was read over the old one is let go at once, before anything still
/// answering over it can land.
pub(super) fn connection_changed(data: &mut Data) {
    let offers = &mut data.permission_reads.offers;
    let here: Vec<String> = offers
        .computers
        .iter()
        .filter(|(_, watched)| matches!(watched.over, Some(Way::Here { .. })))
        .map(|(machine, _)| machine.clone())
        .collect();
    for machine in here {
        reset(offers, &machine);
    }
    save::sweep(data);
}

/// A Fonso's place changed: a press made for a Fonso that has moved since
/// reads nothing more, even if it moves back before its read answers, and
/// its save goes nowhere unless it has already been handed to its
/// connection.
pub(crate) fn places_changed(data: &mut Data) {
    press::check(data);
    save::sweep(data);
}

/// Has `machine`'s senders read again at the next poll, as after a save the
/// service refused because a reviewed sign-in changed: the senders held are
/// known to be out of date, so they show as pending and every form's From
/// that chose among them is chosen again over the new read. A read already
/// on its way may predate that change, so it is let go, and no press may
/// rely on the senders until the new read is taken in.
fn read_again(offers: &mut Offers, machine: &str) {
    if let Some(watched) = offers.computers.get_mut(machine) {
        watched.senders = Senders::pending();
        watched.fresh = false;
        watched.reading = None;
        watched.due = true;
    }
}

/// Starts following `machine` over again from nothing: its watch ends, its
/// senders are pending, and every press on it reads nothing more.
fn reset(offers: &mut Offers, machine: &str) {
    if let Some(watched) = offers.computers.get_mut(machine) {
        *watched = Watched::new();
    }
    press::retire_on(&mut offers.presses, machine, None, press::Why::RouteChanged);
}

/// At each poll: lets go of every press that no longer stands, starts over
/// each chosen computer whose connection or offers changed, and opens the
/// watches and starts the reads due.
pub(super) fn poll(live: &Live, data: &mut Data) {
    let now = data.permission_reads.now();
    press::check(data);
    let machines: Vec<String> = data
        .permission_reads
        .offers
        .computers
        .keys()
        .cloned()
        .collect();
    for machine in machines {
        let held = data.permission_reads.offers.computers[&machine]
            .over
            .clone();
        if held.is_some_and(|way| !current(data, &machine, &way)) {
            alfonso_core::log_line!(
                "email offer: a chosen computer's connection or offers changed"
            );
            reset(&mut data.permission_reads.offers, &machine);
        }
        let way = way_now(data, &machine);
        let Some(watched) = data.permission_reads.offers.computers.get_mut(&machine) else {
            continue;
        };
        if watched.over.is_none() {
            let Some(way) = way else {
                continue;
            };
            watched.over = Some(way);
            watched.reopen_at = Some(now);
        }
        if watched.watch.is_none() && watched.reopen_at.is_some_and(|at| at <= now) {
            start_watch(live, data, &machine);
        }
        let Some(watched) = data.permission_reads.offers.computers.get(&machine) else {
            continue;
        };
        if watched.due && watched.watch.as_ref().is_some_and(|watch| watch.open) {
            start_read(live, data, &machine);
        }
    }
    wake_for_reopen(live, data, now);
    save::poll(live, data);
}

/// Opens a watch on `machine` over the way it is followed by.
fn start_watch(live: &Live, data: &mut Data, machine: &str) {
    let offers = &mut data.permission_reads.offers;
    let number = offers.next_serial();
    let Some(watched) = offers.computers.get_mut(machine) else {
        return;
    };
    let Some(transport) = watched
        .over
        .as_ref()
        .and_then(|way| Transport::of(live, way, machine))
    else {
        return;
    };
    let (stop, stopped) = oneshot::channel();
    watched.reopen_at = None;
    watched.watch = Some(Subscription {
        number,
        open: false,
        changes: 0,
        _stop: stop,
    });
    let out = live.out.clone();
    let machine = machine.to_owned();
    live.runtime.spawn(follow(transport, stopped, move |event| {
        let machine = machine.clone();
        out.change(move |data| watch_event(data, &machine, number, event));
    }));
}

/// Starts a read of `machine`'s senders and overview under its open watch.
/// A read already on its way is let go: only the newest one is taken in.
fn start_read(live: &Live, data: &mut Data, machine: &str) {
    let offers = &mut data.permission_reads.offers;
    let serial = offers.next_serial();
    let Some(watched) = offers.computers.get_mut(machine) else {
        return;
    };
    let (Some(way), Some(watch)) = (watched.over.clone(), watched.watch.as_ref()) else {
        return;
    };
    let Some(transport) = Transport::of(live, &way, machine) else {
        return;
    };
    let tag = OverviewTag::new(machine.to_owned(), way.generation(), serial);
    watched.due = false;
    watched.reading = Some(Reading {
        serial,
        watch: watch.number,
        tag: tag.clone(),
    });
    let machine = machine.to_owned();
    read(live, transport, tag, move |data, senders, overview| {
        read_landed(data, &machine, serial, senders, overview);
    });
}

/// Reads the senders and the overview at once over `transport`, and hands
/// both to `landed` in the window. The replies are decoded there, on the
/// window's thread, where a test can see everything their reading logs.
fn read(
    live: &Live,
    transport: Transport,
    tag: OverviewTag,
    landed: impl FnOnce(&mut Data, Senders, OverviewRead) + Send + 'static,
) {
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let (senders, overview) = tokio::join!(transport.senders(), transport.overview());
        out.change(move |data| {
            if senders.is_err() {
                alfonso_core::log_line!("email offer: a sender read failed");
            }
            let senders = email_senders::reply(senders);
            let overview = OverviewRead::reply(tag, overview);
            landed(data, senders, overview);
        });
    });
}

/// Takes in the read numbered `serial` of `machine`. Only the read on its
/// way now, begun after every read already taken in, under the watch still
/// open and over the connection that still reaches the computer, is taken
/// in. Senders that changed let go of every press made over the ones held.
fn read_landed(
    data: &mut Data,
    machine: &str,
    serial: u64,
    senders: Senders,
    overview: OverviewRead,
) {
    let over = data
        .permission_reads
        .offers
        .computers
        .get(machine)
        .and_then(|watched| watched.over.clone());
    let reaches = over.is_some_and(|way| current(data, machine, &way));
    let offers = &mut data.permission_reads.offers;
    let Some(watched) = offers.computers.get_mut(machine) else {
        return;
    };
    let Some(reading) = watched.reading.take_if(|reading| reading.serial == serial) else {
        alfonso_core::log_line!(
            "email offer: dropped a sender read a change or a newer read replaced"
        );
        return;
    };
    let open = watched
        .watch
        .as_ref()
        .is_some_and(|watch| watch.number == reading.watch && watch.open);
    if !reaches || !open || serial <= watched.applied {
        return;
    }
    let read = overview.enrich(&reading.tag, &senders).unwrap_or(senders);
    if read != watched.senders {
        press::retire_on(
            &mut offers.presses,
            machine,
            None,
            press::Why::SnapshotChanged,
        );
    }
    watched.senders = read;
    watched.fresh = true;
    watched.applied = serial;
    save::sweep(data);
}

/// What a watch delivered.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// A frame naming a digest: the first says the watch works, every later
    /// one that the overview changed.
    Frame,
    /// The watch ended, cleanly or not.
    Ended { clean: bool },
}

/// Takes in what the watch numbered `number` on `machine` delivered. What
/// any other watch delivered is dropped.
fn watch_event(data: &mut Data, machine: &str, number: u64, event: Event) {
    let now = data.permission_reads.now();
    let offers = &mut data.permission_reads.offers;
    let Some(watched) = offers.computers.get_mut(machine) else {
        return;
    };
    let Some(watch) = watched
        .watch
        .as_mut()
        .filter(|watch| watch.number == number)
    else {
        return;
    };
    match event {
        Event::Frame => {
            if watch.open {
                // The overview changed: every read already asked, the
                // watch's or a press's, was asked before the change, and
                // no press may rely on the senders until the read this
                // change starts is taken in. What is drawn stays.
                watch.changes += 1;
                watched.fresh = false;
                press::retire_on(&mut offers.presses, machine, None, press::Why::WatchChanged);
            }
            watch.open = true;
            watched.failures = 0;
            watched.reading = None;
            watched.due = true;
        }
        Event::Ended { clean } => {
            let opened = watch.open;
            watched.watch = None;
            watched.fresh = false;
            watched.due = false;
            watched.reading = None;
            // A watch that never opened read nothing: the form shows the
            // read as failed until one does.
            if !opened && watched.senders.is_pending() {
                watched.senders = Senders::invalid();
            }
            let wait = if clean {
                REOPEN_AFTER
            } else {
                watched.failures = watched.failures.saturating_add(1);
                retry_wait(watched.failures)
            };
            watched.reopen_at = Some(now + wait);
            alfonso_core::log_line!("email offer: a chosen computer's connections watch ended");
            press::retire_on(&mut offers.presses, machine, None, press::Why::WatchEnded);
        }
    }
    save::sweep(data);
}

/// Wakes the app when a watch that ended may open again: with nothing else
/// changing, no poll would come then.
fn wake_for_reopen(live: &Live, data: &mut Data, now: Instant) {
    let offers = &mut data.permission_reads.offers;
    let Some(at) = offers
        .computers
        .values()
        .filter(|watched| watched.watch.is_none() && watched.over.is_some())
        .filter_map(|watched| watched.reopen_at)
        .filter(|at| *at > now)
        .min()
    else {
        return;
    };
    if offers.wake.is_some_and(|armed| armed <= at && armed > now) {
        return;
    }
    offers.wake = Some(at);
    let waker = live.out.waker.clone();
    live.runtime.spawn(async move {
        tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
        waker();
    });
}

// The test rig the email rule dialog's tests drive its live form with.
#[cfg(test)]
pub(crate) mod tests;
