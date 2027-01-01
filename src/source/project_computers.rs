//! Which computers hold each project's folders, as the Projects place reads
//! them while one of its pages is in sight: this computer's directory of
//! computers (`project.computers`), kept current by its watch, and the
//! project listing of each paired computer a page needs, read over that
//! computer's own link.
//!
//! The directory only hints where folders are; a computer's own listing
//! says which folders it holds. The poll follows the shared directory for
//! Projects pages and for local approvals that need to identify the
//! computer. Folder listings are read for Projects, and for a hire form,
//! which offers every paired computer that holds its project's folders.
//! Nothing is read from a draw or on a timer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use alfonso_core::panes::catalog::review::{AttemptOrigin, ServiceContinuity};
use alfonso_core::panes::computers::connected;
use alfonso_core::panes::details_dialog::remote_actions::{Action, Check, Offer};
use alfonso_core::panes::hire::computers::Reach;
use alfonso_core::panes::projects::placement::Computers;
use alfonso_core::wire::bindings::{Binding, LinkAnswer};
use alfonso_core::wire::conn::{DetailsCatalog, DetailsUnavailable};
use alfonso_core::wire::projects::computers::{self, Locations};
use alfonso_core::wire::projects::{self as wire_projects, Listing, installed_watch};
use alfonso_core::wire::{Op, full_read_options, not_offered};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::oneshot;

use super::Data;
use super::catalog_reads;
use super::module_catalog::{ApprovalPin, ApprovalPinState, PinContinuity};
use crate::shown::Shown;
use crate::state::App;

#[derive(Default)]
pub(crate) struct Held {
    directory: Directory,
    approval: Authority,
    /// The listing of each paired computer a page needs, by its machine id.
    listings: BTreeMap<String, Listed>,
    /// The paired computers, by fingerprint, whose offers the pages need
    /// observed, beside those the details dialogs need.
    offers: BTreeSet<String>,
    /// The account's pairings as last seen, by their revision: the pages
    /// name computers from them, so a change draws them again.
    links_seen: Option<u64>,
    /// Numbers every read, so an answer to one since retired is never
    /// taken for the current one's.
    reads: u64,
    /// A listing read still on its way after no demand held its computer
    /// any more, by machine id: its fingerprint, link and number. Until it
    /// answers, a new demand for the computer over the same link sends no
    /// second read; it waits, and reads once after.
    retired: BTreeMap<String, (String, u64, u64)>,
    events: Vec<Event>,
    /// Answers this computer's directory reads in a test.
    #[cfg(test)]
    pub(crate) calls: Option<super::projects::Calls>,
}

/// A cached directory cannot identify a service that might have replaced
/// the one it was read from, even when the daemon connection stayed up.
#[derive(Default)]
struct Authority {
    link: Option<(u64, u64)>,
    watch: Option<ServiceContinuity>,
    saw_cursor: bool,
    pin: Option<ApprovalPin>,
    continuity: u64,
}

impl Authority {
    fn link(origin: Option<&AttemptOrigin>) -> Option<(u64, u64)> {
        origin.map(|origin| (origin.connection, origin.epoch))
    }

    fn boundary(&self, catalog: &catalog_reads::Held, origin: Option<&AttemptOrigin>) -> bool {
        self.link != Self::link(origin)
            || (self.saw_cursor && self.watch.as_ref() != origin.and_then(|o| o.service.as_ref()))
            || self
                .pin
                .as_ref()
                .is_some_and(|pin| catalog.approval_pin_continuity(pin) == PinContinuity::Replaced)
    }

    fn sync(&mut self, catalog: &catalog_reads::Held) -> bool {
        let origin = catalog.approval_origin();
        let boundary = self.boundary(catalog, origin.as_ref());
        if boundary {
            self.continuity += 1;
        }
        let link = Self::link(origin.as_ref());
        self.saw_cursor &= self.link == link;
        self.link = link;
        self.watch = origin.and_then(|origin| origin.service);
        self.saw_cursor |= self.watch.is_some();
        match catalog.approval_pin() {
            ApprovalPinState::Ready(pin) => self.pin = Some(pin),
            _ if self.pin.as_ref().is_some_and(|pin| {
                catalog.approval_pin_continuity(pin) == PinContinuity::Replaced
            }) =>
            {
                self.pin = None
            }
            _ => {}
        }
        boundary
    }
}

/// Only current proof on the same connection can add a computer id to the
/// local origin. A queued watch or pin change can retire that proof before
/// the directory poll has caught up to it.
pub(crate) fn approval_origin(data: &Data) -> Option<AttemptOrigin> {
    let catalog = Shown::peek(&data.cloud_catalog);
    let mut origin = catalog.approval_origin()?;
    let held = Shown::peek(&data.project_computers);
    if held.approval.boundary(catalog, Some(&origin)) {
        origin.service = None;
    } else {
        if let Some(service) = &mut origin.service {
            service.watch = held.approval.continuity;
        }
        if held.directory.link.as_ref().and_then(Link::epoch) == Some(origin.epoch)
            && data
                .sign_ins_transport_epoch
                .is_none_or(|epoch| epoch == origin.epoch)
            && held.current_directory().is_some()
        {
            origin.computer = held.this_computer().map(str::to_owned);
        }
    }
    Some(origin)
}

/// This computer's directory of computers, and its watch.
#[derive(Default)]
struct Directory {
    /// The last reply read over the current connection, kept while a later
    /// read fails.
    locations: Option<Locations>,
    /// This computer's machine id as the last reply read over the current
    /// connection gave it. It stays while later reads fail or the reply
    /// goes out of date, until a reply gives another or none, or the
    /// connection changes.
    this_computer: Option<String>,
    /// Whether `locations` may no longer say what the directory holds: a
    /// notice came after the read that gave it, the watch paused, a later
    /// read failed, or no page watches it now.
    stale: bool,
    sight: bool,
    link: Option<Link>,
    /// Raised whenever the watch is dropped, so its later notices and the
    /// reads made beside it are never taken for current ones.
    generation: u64,
    watch: Option<oneshot::Sender<()>>,
    /// How many notices the current watch has heard, counted where it
    /// hears them, before they reach the window.
    heard: Arc<AtomicU64>,
    /// The read out now: its number, and how many notices it covers.
    out: Option<(u64, u64)>,
    /// A read is due: the page came into sight, or a notice came that no
    /// read started after.
    due: bool,
    /// The next read is the first since the watch opened, so it covers
    /// the watch's first notice too.
    opening: bool,
    /// How many notices the newest read still current covers.
    covered: u64,
    /// How many notices the read that gave `locations` covers.
    held_covers: u64,
    /// The newest notice taken.
    noticed: u64,
}

/// One paired computer's listing, while a page needs it.
struct Listed {
    /// The pairing it is read over: its fingerprint, and the number of the
    /// link the reads use. Another pairing or link is another entry.
    fingerprint: String,
    link: u64,
    /// The last listing it gave, kept while a later read fails or the
    /// session it came over is lost, and forgotten once the listing is no
    /// longer offered.
    listing: Option<Listing>,
    /// The number of the read that gave `listing`.
    read: u64,
    /// Whether `listing` says what the computer holds now: it came over the
    /// offer that still stands, and no read since has failed.
    current: bool,
    /// The offer `listing` was read over: the catalog the pairing gave when
    /// its read started, which holds that offer's token.
    offer: Option<DetailsCatalog>,
    /// The offer the last read that answered went over, whether it gave a
    /// listing or failed. Once that offer no longer stands (the session
    /// was lost, or the listing withdrawn), one fresh read is due; while it
    /// stands, a failed read is not tried again.
    tried: Option<DetailsCatalog>,
    /// The read out now: its number and the offer it went over.
    out: Option<(u64, DetailsCatalog)>,
    /// What the poll last found of the listing's offer. A withdrawal can
    /// show before the pairing's next catalog arrives, so the pages are
    /// drawn again as soon as the poll sees it change.
    seen: Option<Token>,
    /// A read is due: it was just wanted, its offer came back or changed,
    /// or the directory changed what it says of this computer.
    due: bool,
}

/// What a paired computer's listing says now, as a page draws it.
#[derive(Clone, Copy)]
pub(crate) enum Folders<'a> {
    /// Its listing, read over the offer that stands since a page last
    /// wanted it.
    Current(&'a Listing),
    /// Its last listing, from before a read that failed or a session that
    /// was lost: out of date.
    Stale(&'a Listing),
    /// Not read yet, being read, not offered, or a read failed with nothing
    /// before it.
    Unknown,
}

pub(crate) enum Event {
    /// The watch of that generation heard its notice of that number.
    Notice(u64, u64),
    /// The watch of that generation paused before opening again.
    Paused(u64),
    /// The directory read of that generation and number answered.
    Directory(u64, u64, Answer),
    /// The listing read of that number, of the computer with that machine
    /// id, answered: `None` when it failed or couldn't be read.
    Listing(String, u64, Option<Listing>),
}

pub(crate) enum Answer {
    Read(Locations),
    /// This computer's Entorhinal doesn't offer the directory.
    Unoffered,
    Failed,
}

impl Held {
    /// This computer's machine id, as the last directory read over the
    /// current connection gave it.
    pub(crate) fn this_computer(&self) -> Option<&str> {
        self.directory.this_computer.as_deref()
    }

    /// The last directory read over the current connection, current or
    /// not: where computers are named and which records they hold.
    pub(crate) fn directory(&self) -> Option<&Locations> {
        self.directory.locations.as_ref()
    }

    /// The directory while it is current; none while it may be out of date.
    pub(crate) fn current_directory(&self) -> Option<&Locations> {
        self.directory.locations.as_ref().filter(|_| {
            !self.directory.stale
                && self.directory.heard.load(Ordering::SeqCst) <= self.directory.held_covers
        })
    }

    /// What the paired computer `machine` lists, while a page needs it.
    pub(crate) fn folders(&self, machine: &str) -> Folders<'_> {
        match self.listings.get(machine) {
            Some(Listed {
                listing: Some(listing),
                current,
                ..
            }) => {
                if *current {
                    Folders::Current(listing)
                } else {
                    Folders::Stale(listing)
                }
            }
            _ => Folders::Unknown,
        }
    }

    /// Whether the paired computer `machine` has still to say what it
    /// lists: nothing it said is held, and no read of it has answered.
    pub(crate) fn awaited(&self, machine: &str) -> bool {
        self.listings
            .get(machine)
            .is_none_or(|listed| listed.listing.is_none() && listed.tried.is_none())
    }

    /// Whether the directory that tells the paired computers apart has
    /// still to name this one.
    pub(crate) fn finding(&self) -> bool {
        let directory = &self.directory;
        directory.this_computer.is_none()
            && (!directory.sight
                || directory.link.is_some() && (directory.due || directory.out.is_some()))
    }

    /// The paired computer `machine`'s listing while it is current.
    pub(crate) fn current(&self, machine: &str) -> Option<&Listing> {
        match self.folders(machine) {
            Folders::Current(listing) => Some(listing),
            Folders::Stale(_) | Folders::Unknown => None,
        }
    }

    /// The exact listing a folder approval was drawn from. A pending
    /// refresh can still change the path behind a workspace id.
    pub(crate) fn approval_listing(
        &self,
        machine: &str,
        fingerprint: &str,
        binding: &Binding,
    ) -> Option<(u64, &Listing)> {
        let listed = self.listings.get(machine)?;
        if listed.fingerprint != fingerprint
            || listed.link != binding.number
            || !listed.current
            || listed.due
            || listed.out.is_some()
            || !matches!(Token::of(listed.offer.as_ref()?, binding), Token::Stands)
        {
            return None;
        }
        Some((listed.read, listed.listing.as_ref()?))
    }

    /// The paired computer `machine`'s listing while it is current and was
    /// read after the read numbered `after` went out: one that shows what
    /// a change answered since did.
    pub(crate) fn current_after(&self, machine: &str, after: u64) -> Option<&Listing> {
        self.current(machine).filter(|_| {
            self.listings
                .get(machine)
                .is_some_and(|listed| listed.read > after)
        })
    }

    /// The number of the last read sent, of any computer.
    pub(crate) fn last_read(&self) -> u64 {
        self.reads
    }

    /// A refresh the person asked for may still be queued or waiting on the computer.
    pub(crate) fn refreshing(&self, machine: &str) -> bool {
        self.listings
            .get(machine)
            .is_some_and(|listed| listed.due || listed.out.is_some())
    }

    /// The paired computers whose offers the pages need, by fingerprint.
    pub(crate) fn offers(&self) -> impl Iterator<Item = &String> {
        self.offers.iter()
    }
}

/// The local connection the directory is read over.
enum Link {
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
    fn epoch(&self) -> Option<u64> {
        match self {
            Self::Live(consumer, epoch) => {
                (consumer.upgrade()?.current_epoch() == *epoch).then_some(*epoch)
            }
            #[cfg(test)]
            Self::Test(epoch) => Some(epoch.unwrap_or(1)),
        }
    }

    fn current(s: &App) -> Option<Self> {
        let reported = s.data.sign_ins_transport_epoch;
        if reported == Some(0) {
            return None;
        }
        #[cfg(test)]
        if let Some(link) = tests::link(s, reported) {
            return Some(link);
        }
        let consumer = s.live.as_ref()?.consumer.get()?;
        let epoch = consumer.current_epoch();
        (reported.is_none() || reported == Some(epoch))
            .then(|| Self::Live(Arc::downgrade(consumer), epoch))
    }
}

impl Directory {
    fn retire_proof(&mut self) -> bool {
        // A read already out cannot prove what service stands now. Keep the
        // directory watch, whose notification numbers still belong to it.
        self.out = None;
        self.due = self.sight && self.link.is_some();
        let changed = self.locations.is_some() && !self.stale;
        self.stale = true;
        changed
    }

    /// Drops the watch and the read out, for a page coming into or going
    /// out of sight, or another connection. True when what a page draws
    /// changed.
    fn reset(&mut self, sight: bool, link: Option<Link>) -> bool {
        let before = (
            self.locations.is_some(),
            self.this_computer.clone(),
            self.stale,
        );
        if self.link != link {
            // Another connection may reach another daemon: nothing read
            // over the last one says anything of this one.
            self.locations = None;
            self.this_computer = None;
            self.stale = false;
        } else if self.locations.is_some() {
            // Unwatched, the directory can change unseen.
            self.stale = true;
        }
        self.watch = None;
        self.generation += 1;
        self.heard = Arc::default();
        self.out = None;
        self.covered = 0;
        self.held_covers = 0;
        self.noticed = 0;
        self.sight = sight;
        self.link = link;
        self.due = sight && self.link.is_some();
        self.opening = self.due;
        before
            != (
                self.locations.is_some(),
                self.this_computer.clone(),
                self.stale,
            )
    }
}

/// Only the filing computer can name the projects in a Settings approval.
/// A project id alone may also exist on this computer.
pub(crate) fn for_settings<'a>(data: &'a Data, computer: &str) -> Option<&'a Listing> {
    let held = &data.project_computers;
    let known = Computers::new(held.this_computer(), data.links.paired_entries());
    let candidate = known
        .candidates()
        .iter()
        .find(|c| c.fingerprint == computer)?;
    let binding = data.computer_bindings.get(computer)?;
    Some(
        held.approval_listing(candidate.machine, computer, binding)?
            .1,
    )
}

fn settings_computers(data: &Data) -> impl Iterator<Item = &str> {
    let approvals = Shown::peek(&data.approvals);
    approvals.cards.values().filter_map(|card| {
        let computer = approvals.computer_of(&card.id)?;
        card.plan.as_ref()?.needs_names().then_some(computer)
    })
}

/// Follows the directory over the current connection while any window
/// needs it: the watch opens first, then the read. Without demand, or on
/// another connection, the watch is dropped and its later notices and
/// answers are ignored. A terminal refusal ends the watch until demand
/// returns or the connection changes.
pub(crate) fn sync(s: &mut App, sight: bool) {
    let sight = sight
        || crate::dialog::hire::elsewhere::wants_computers(s)
        || settings_computers(&s.data).next().is_some();
    let link = Link::current(s);
    let catalog = Shown::peek(&s.data.cloud_catalog);
    let restart = {
        let directory = &Shown::peek(&s.data.project_computers).directory;
        directory.sight != sight || directory.link != link
    };
    Shown::apply(&mut s.data.project_computers, |held| {
        let boundary = held.approval.sync(catalog);
        if restart {
            held.directory.reset(sight, link)
        } else {
            boundary && held.directory.retire_proof()
        }
    });
    if restart && sight {
        open_watch(s);
    }
}

fn open_watch(s: &mut App) {
    let held = Shown::quiet(&mut s.data.project_computers);
    let (Some(Link::Live(consumer, epoch)), Some(live)) = (&held.directory.link, s.live.as_ref())
    else {
        return;
    };
    let Some(consumer) = consumer.upgrade() else {
        return;
    };
    let epoch = *epoch;
    let generation = held.directory.generation;
    let heard = held.directory.heard.clone();
    let (stop, stopped) = oneshot::channel();
    held.directory.watch = Some(stop);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let notice = || {
            let number = heard.fetch_add(1, Ordering::SeqCst) + 1;
            out.change(move |data| push(data, Event::Notice(generation, number)));
        };
        let paused = || {
            out.change(move |data| push(data, Event::Paused(generation)));
        };
        tokio::select! {
            biased;
            _ = stopped => {}
            () = installed_watch::follow_computers(&consumer, epoch, notice, paused) => {}
        }
    });
}

fn push(data: &mut Data, event: Event) {
    Shown::quiet(&mut data.project_computers).events.push(event);
}

/// Applies what arrived. True when what a page draws changed.
pub(crate) fn arrivals(s: &mut App) -> bool {
    let held = Shown::quiet(&mut s.data.project_computers);
    if held.events.is_empty() {
        return false;
    }
    let events = std::mem::take(&mut held.events);
    let mut changed = false;
    for event in events {
        // A listing counts only while the offer its read went over still
        // stands: one withdrawn, or from a session since lost, even if
        // offered again since, is read afresh instead.
        if let Event::Listing(machine, number, _) = &event
            && out_over(&s.data, machine, *number).is_some_and(|over| over != Token::Stands)
        {
            let listed = Shown::quiet(&mut s.data.project_computers)
                .listings
                .get_mut(machine)
                .expect("checked the read out");
            listed.out = None;
            listed.due = true;
            continue;
        }
        Shown::apply(&mut s.data.project_computers, |held| {
            let differs = apply(held, event);
            changed |= differs;
            differs
        });
    }
    changed
}

/// Whether an offer, as a catalog captured from it holds it, still stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Token {
    Stands,
    /// The computer withdrew it, perhaps offering it again since.
    Withdrawn,
    /// The session it came on is gone: the computer may be reconnecting.
    Lapsed,
}

impl Token {
    /// What became of the listing's offer `catalog` holds, as the paired
    /// link `binding` checks it.
    fn of(catalog: &DetailsCatalog, binding: &Binding) -> Self {
        match catalog.recheck(binding, Action::CheckAgain(Check::Folders)) {
            Ok(()) => Self::Stands,
            Err(CallError::NotSent(why)) if why.downcast_ref::<DetailsUnavailable>().is_some() => {
                Self::Withdrawn
            }
            Err(_) => Self::Lapsed,
        }
    }

    /// Whether the paired computer `fingerprint` shares its listing over
    /// `binding` now. Its catalog's own check tells a withdrawn listing
    /// from one whose session was lost before the new session's catalog
    /// arrived: the old catalog's offers read as absent then, but the
    /// computer is only reconnecting. No catalog yet is lapsed too.
    fn now(data: &Data, fingerprint: &str, binding: &Binding) -> Self {
        Shown::peek(&data.details_actions)
            .offers
            .catalog(fingerprint, binding)
            .map_or(Self::Lapsed, |catalog| Self::of(catalog, binding))
    }
}

/// Whether the paired computer `fingerprint` shares its list of projects
/// over its current link: shared, withdrawn, or unknown while it hasn't
/// said, has no link, or is reconnecting. Its reads of the link and the
/// offers register with the pane that draws it, so that pane is built
/// again when either changes.
pub(crate) fn listing_offer(data: &Data, fingerprint: &str) -> Offer {
    let Some(binding) = data.computer_bindings.get(fingerprint) else {
        return Offer::Unknown;
    };
    let catalog = data.details_actions.offers.catalog(fingerprint, binding);
    match catalog.map_or(Token::Lapsed, |catalog| Token::of(catalog, binding)) {
        Token::Stands => Offer::Shared,
        Token::Withdrawn => Offer::Absent,
        Token::Lapsed => Offer::Unknown,
    }
}

/// Whether the paired computer `fingerprint` shares `op` over its current
/// link now. While its session holds, its catalog says; while it is
/// reconnecting, or before it has said, it is unknown, never withdrawn. Its
/// reads register with the pane that draws it, as [`listing_offer`]'s do.
pub(crate) fn offer_now(data: &Data, fingerprint: &str, op: Op) -> Offer {
    let Some(binding) = data.computer_bindings.get(fingerprint) else {
        return Offer::Unknown;
    };
    let Some(catalog) = data.details_actions.offers.catalog(fingerprint, binding) else {
        return Offer::Unknown;
    };
    match Token::of(catalog, binding) {
        Token::Lapsed => Offer::Unknown,
        Token::Stands | Token::Withdrawn => catalog.offer(binding, op),
    }
}

/// Whether the paired computer `fingerprint` can be asked now for work that
/// needs the operations `needed`: from the app's link to it, what the list
/// of computers says of its connection, and the catalog it gave over that
/// link.
pub(crate) fn reach_for<const N: usize>(data: &Data, needed: [Op; N], fingerprint: &str) -> Reach {
    let linked = matches!(data.links.link_for(fingerprint), LinkAnswer::Ready(_))
        && data.computer_bindings.get(fingerprint).is_some();
    let device = data.computers.inventory.as_ref().and_then(|list| {
        list.devices
            .iter()
            .find(|one| one.fingerprint == fingerprint)
    });
    Reach::needing(
        needed,
        linked,
        device.map(|device| connected(Some(device))),
        |op| offer_now(data, fingerprint, op),
    )
}

/// The paired computer `machine` answered a change: its listing is read
/// again, once, while some demand still holds it. One no demand holds is
/// not read for it.
pub(crate) fn refresh(s: &mut App, machine: &str) {
    if let Some(listed) = Shown::quiet(&mut s.data.project_computers)
        .listings
        .get_mut(machine)
    {
        listed.due = true;
        s.wake_for_poll();
    }
}

/// The paired link `listed` is read over, while it is still the one its
/// pairing has.
fn link_of<'a>(data: &'a Data, listed: &Listed) -> Option<&'a Binding> {
    Shown::peek(&data.computer_bindings)
        .get(&listed.fingerprint)
        .filter(|binding| binding.number == listed.link)
}

/// What became of the offer the read `number` of `machine`'s listing went
/// over; none when that read is not the one out.
fn out_over(data: &Data, machine: &str, number: u64) -> Option<Token> {
    let listed = Shown::peek(&data.project_computers).listings.get(machine)?;
    let (_, over) = listed.out.as_ref().filter(|(out, _)| *out == number)?;
    Some(link_of(data, listed).map_or(Token::Lapsed, |binding| Token::of(over, binding)))
}

fn apply(held: &mut Held, event: Event) -> bool {
    let directory = &mut held.directory;
    match event {
        Event::Notice(generation, number) if generation == directory.generation => {
            directory.noticed = directory.noticed.max(number);
            // A read started after the notice already reads what it says.
            if number > directory.covered {
                directory.due = true;
            }
            let stale = number > directory.held_covers && directory.locations.is_some();
            let differs = stale && !directory.stale;
            directory.stale |= stale;
            differs
        }
        Event::Paused(generation) if generation == directory.generation => {
            // The read out began before the pause, and no read is made
            // until the reopened watch's next notice. The opening read
            // counted on covering the first notice of a stream that paused
            // before sending it: the reopened stream's first notice gets
            // that number, and nothing has read what it says.
            directory.out = None;
            directory.due = false;
            directory.held_covers = directory.held_covers.min(directory.noticed);
            directory.covered = directory.held_covers;
            let differs = !directory.stale && directory.locations.is_some();
            directory.stale = true;
            differs
        }
        Event::Directory(generation, number, answer)
            if generation == directory.generation
                && directory.out.is_some_and(|(out, _)| out == number) =>
        {
            let (_, covers) = directory.out.take().expect("checked the read out");
            match answer {
                Answer::Read(locations) => {
                    let before = directory.locations.take();
                    let stale = directory.noticed > covers;
                    let differs = before.as_ref() != Some(&locations)
                        || directory.stale != stale
                        || directory.this_computer != locations.this_computer;
                    directory.held_covers = covers;
                    directory.stale = stale;
                    directory.this_computer.clone_from(&locations.this_computer);
                    // A paired computer the directory now says other things
                    // of may hold other folders: its listing is read again.
                    if let Some(before) = &before {
                        for (machine, listed) in &mut held.listings {
                            if facts(before, machine) != facts(&locations, machine) {
                                listed.due = true;
                            }
                        }
                    }
                    held.directory.locations = Some(locations);
                    differs
                }
                Answer::Unoffered => {
                    let differs = directory.locations.is_some()
                        || directory.this_computer.is_some()
                        || directory.stale;
                    directory.locations = None;
                    directory.this_computer = None;
                    directory.stale = false;
                    differs
                }
                Answer::Failed => {
                    let differs = !directory.stale && directory.locations.is_some();
                    directory.stale = true;
                    differs
                }
            }
        }
        Event::Listing(machine, number, listing) => {
            // The answer to a read no demand held any more: the computer may
            // be read again now.
            if held
                .retired
                .get(&machine)
                .is_some_and(|(_, _, out)| *out == number)
            {
                held.retired.remove(&machine);
                return false;
            }
            let Some(listed) = held
                .listings
                .get_mut(&machine)
                .filter(|listed| listed.out.as_ref().is_some_and(|(out, _)| *out == number))
            else {
                return false;
            };
            let (_, over) = listed.out.take().expect("checked the read out");
            listed.tried = Some(over.clone());
            match listing {
                Some(listing) => {
                    // A fresh read is news even when it lists the same: a
                    // change's Try again waits for a list read after it.
                    let differs = !listed.current
                        || listed.listing.as_ref() != Some(&listing)
                        || listed.read != number;
                    listed.current = true;
                    listed.listing = Some(listing);
                    listed.read = number;
                    listed.offer = Some(over);
                    differs
                }
                // A failed read is not read again while its offer stands,
                // unless something else asks for it: the last listing
                // stays, out of date.
                None => {
                    let differs = listed.current;
                    listed.current = false;
                    differs
                }
            }
        }
        Event::Notice(..) | Event::Paused(..) | Event::Directory(..) => false,
    }
}

/// One thing the directory says of a computer: a project or workspace it
/// lists the computer for, with a project's folder keys and whether one of
/// its folders there has none.
type Fact<'a> = (&'a str, Option<(&'a [String], bool)>);

/// What the directory says of the computer `machine`.
fn facts<'a>(directory: &'a Locations, machine: &str) -> Vec<Fact<'a>> {
    let projects = directory.projects.iter().flat_map(|(project, rows)| {
        rows.iter()
            .filter(|row| row.computer.machine == machine)
            .map(|row| {
                (
                    project.as_str(),
                    Some((row.root_keys.as_slice(), row.unkeyed)),
                )
            })
    });
    let workspaces = directory
        .workspaces
        .iter()
        .filter(|(_, rows)| rows.iter().any(|row| row.machine == machine))
        .map(|(workspace, _)| (workspace.as_str(), None));
    projects.chain(workspaces).collect()
}

/// Keeps the listing of each paired computer in `listings` (by machine id,
/// with its pairing's fingerprint) and forgets every other: a computer no
/// page needs any more, or now reached over another pairing or link, is
/// read afresh when needed again, and an answer to its earlier read is
/// ignored. Starts the reads due, each computer's one at a time, and the
/// directory's. `offers` names the computers whose offers the pages need.
/// An open hire form adds every paired computer to both: any of them may
/// hold its project's folder, whatever the directory says of it.
/// True when those changed.
pub(crate) fn want(
    s: &mut App,
    mut listings: BTreeMap<String, String>,
    mut offers: BTreeSet<String>,
) -> bool {
    let hiring = crate::dialog::hire::elsewhere::wants_computers(s);
    let settings = settings_computers(&s.data).collect::<BTreeSet<_>>();
    if hiring || !settings.is_empty() {
        let held = Shown::peek(&s.data.project_computers);
        let known = Computers::new(held.this_computer(), s.data.links.paired_entries());
        for candidate in known.candidates() {
            if !hiring && !settings.contains(candidate.fingerprint) {
                continue;
            }
            listings.insert(candidate.machine.into(), candidate.fingerprint.into());
            offers.insert(candidate.fingerprint.into());
        }
    }
    let links = Shown::peek(&s.data.computer_bindings);
    let reached: BTreeMap<String, (String, u64)> = listings
        .into_iter()
        .filter_map(|(machine, fingerprint)| {
            let number = links.get(&fingerprint)?.number;
            Some((machine, (fingerprint, number)))
        })
        .collect();
    let revision = s.data.links.revision();
    let held = Shown::peek(&s.data.project_computers);
    let gone = held.listings.iter().any(|(machine, listed)| {
        reached.get(machine) != Some(&(listed.fingerprint.clone(), listed.link))
    });
    if gone || held.links_seen != Some(revision) {
        Shown::apply(&mut s.data.project_computers, |held| {
            held.links_seen = Some(revision);
            let mut retired = Vec::new();
            held.listings.retain(|machine, listed| {
                let kept = reached.get(machine) == Some(&(listed.fingerprint.clone(), listed.link));
                if !kept && let Some((number, _)) = &listed.out {
                    retired.push((
                        machine.clone(),
                        (listed.fingerprint.clone(), listed.link, *number),
                    ));
                }
                kept
            });
            held.retired.extend(retired);
            true
        });
    }
    let held = Shown::quiet(&mut s.data.project_computers);
    for (machine, (fingerprint, link)) in reached {
        held.listings.entry(machine).or_insert(Listed {
            fingerprint,
            link,
            listing: None,
            read: 0,
            current: false,
            offer: None,
            tried: None,
            out: None,
            seen: None,
            due: true,
        });
    }
    let offers_changed = held.offers != offers;
    if offers_changed {
        held.offers = offers;
    }
    hold_to_offers(s);
    read_directory(s);
    let due: Vec<String> = Shown::peek(&s.data.project_computers)
        .listings
        .iter()
        .filter(|(_, listed)| listed.due && listed.out.is_none())
        .map(|(machine, _)| machine.clone())
        .collect();
    for machine in due {
        read_listing(s, &machine);
    }
    offers_changed
}

/// Holds each listing to the offer it was read over, as the pairing's
/// catalog checks the listing's offer now. A withdrawn offer forgets the
/// computer's folders at once, even one offered again since; a session
/// lost or replaced leaves them out of date, since the computer may only
/// be reconnecting. Either way, an answer still awaited from a read sent
/// over that offer is no longer taken. Once the offer
/// the last answered read went over no longer stands, whether that read
/// gave a listing or failed, the next offer that stands is read once. A
/// change to other offers reads nothing.
fn hold_to_offers(s: &mut App) {
    let mut found = Vec::new();
    for (machine, listed) in &Shown::peek(&s.data.project_computers).listings {
        let Some(binding) = link_of(&s.data, listed) else {
            continue;
        };
        let now = Token::now(&s.data, &listed.fingerprint, binding);
        let token = |catalog: &Option<DetailsCatalog>| {
            catalog.as_ref().map(|catalog| Token::of(catalog, binding))
        };
        let listing = token(&listed.offer);
        let tried = token(&listed.tried);
        let read = listed
            .out
            .as_ref()
            .map(|(_, over)| Token::of(over, binding));
        found.push((machine.clone(), now, listing, tried, read));
    }
    for (machine, now, listing, tried, read) in found {
        let listed = Shown::peek(&s.data.project_computers)
            .listings
            .get(&machine)
            .expect("found above");
        // The listing may be older than the offer the last read went over:
        // either one withdrawn withdraws what it listed.
        let withdrawn = now == Token::Withdrawn
            || listing == Some(Token::Withdrawn)
            || tried == Some(Token::Withdrawn);
        let forget = withdrawn && listed.listing.is_some();
        let lapse = !withdrawn
            && listed.current
            && (now != Token::Stands || listing != Some(Token::Stands));
        let retire = listed.out.is_some()
            && (now != Token::Stands || read.is_some_and(|read| read != Token::Stands));
        let retry = tried.is_some_and(|tried| tried != Token::Stands);
        let seen = listed.seen != Some(now);
        let write = |listed: &mut Listed| {
            listed.seen = Some(now);
            if forget {
                listed.listing = None;
                listed.offer = None;
                listed.current = false;
            }
            if lapse {
                listed.current = false;
            }
            if retire {
                listed.out = None;
            }
            if retry {
                listed.tried = None;
            }
            if forget || lapse || retire || retry {
                listed.due = true;
            }
        };
        if forget || lapse || seen {
            Shown::apply(&mut s.data.project_computers, |held| {
                if let Some(listed) = held.listings.get_mut(&machine) {
                    write(listed);
                }
                true
            });
        } else if (retire || retry)
            && let Some(listed) = Shown::quiet(&mut s.data.project_computers)
                .listings
                .get_mut(&machine)
        {
            write(listed);
        }
    }
}

fn read_directory(s: &mut App) {
    let held = Shown::quiet(&mut s.data.project_computers);
    let directory = &mut held.directory;
    if !directory.sight || directory.link.is_none() || directory.out.is_some() || !directory.due {
        return;
    }
    held.reads += 1;
    let number = held.reads;
    let mut covers = directory.heard.load(Ordering::SeqCst);
    if std::mem::take(&mut directory.opening) {
        covers = covers.max(1);
    }
    directory.covered = covers;
    directory.out = Some((number, covers));
    directory.due = false;
    let generation = directory.generation;
    let request = wire_projects::computers();
    #[cfg(test)]
    if matches!(held.directory.link, Some(Link::Test(_))) {
        tests::read(s, generation, number, request);
        return;
    }
    let (Some(Link::Live(consumer, epoch)), Some(live)) = (&held.directory.link, s.live.as_ref())
    else {
        return;
    };
    let Some(consumer) = consumer.upgrade() else {
        return;
    };
    let epoch = *epoch;
    let out = live.out.clone();
    live.runtime.spawn(async move {
        if consumer.current_epoch() != epoch {
            return;
        }
        let result = request.call(&consumer).await;
        if consumer.current_epoch() == epoch {
            let answer = answer(result);
            out.change(move |data| push(data, Event::Directory(generation, number, answer)));
        }
    });
}

fn answer(result: Result<Vec<u8>, CallError>) -> Answer {
    match result {
        Ok(bytes) => computers::locations(&bytes).map_or_else(
            |error| {
                alfonso_core::log_line!("project.computers reply: {error}");
                Answer::Failed
            },
            Answer::Read,
        ),
        Err(error) => {
            alfonso_core::log_line!("project.computers: {error}");
            let refusal = match &error {
                CallError::Module(refusal) => Some(refusal),
                _ => error.route_open_refusal(),
            };
            if refusal.is_some_and(|refusal| not_offered(&refusal.code)) {
                Answer::Unoffered
            } else {
                Answer::Failed
            }
        }
    }
}

/// Reads the paired computer `machine`'s listing over its own link, once
/// that link shares the listing; until then it waits.
fn read_listing(s: &mut App, machine: &str) {
    let Some(listed) = Shown::peek(&s.data.project_computers).listings.get(machine) else {
        return;
    };
    // A read of this computer over this link that no demand held any more
    // is still on its way: this one waits for its answer.
    if Shown::peek(&s.data.project_computers)
        .retired
        .get(machine)
        .is_some_and(|(fingerprint, link, _)| {
            *fingerprint == listed.fingerprint && *link == listed.link
        })
    {
        return;
    }
    let Some(binding) = Shown::peek(&s.data.computer_bindings)
        .get(&listed.fingerprint)
        .filter(|binding| binding.number == listed.link)
        .cloned()
    else {
        return;
    };
    if Token::now(&s.data, &listed.fingerprint, &binding) != Token::Stands {
        return;
    }
    let offers = &Shown::peek(&s.data.details_actions).offers;
    let (Some(catalog), Some(conn), Some(live)) = (
        offers.catalog(&listed.fingerprint, &binding).cloned(),
        super::computer_lists::paired_conn(&s.data, &binding),
        s.live.as_ref(),
    ) else {
        return;
    };
    let held = Shown::quiet(&mut s.data.project_computers);
    held.reads += 1;
    let number = held.reads;
    let listed = held.listings.get_mut(machine).expect("checked the listing");
    // The read holds the offer it goes over, which its answer must find
    // still standing.
    listed.out = Some((number, catalog.clone()));
    listed.due = false;
    let out = live.out.clone();
    let machine = machine.to_owned();
    live.runtime.spawn(async move {
        let request = wire_projects::enumerate();
        let result = conn
            .call_details(
                &binding,
                &catalog,
                request.op(),
                request.params(),
                full_read_options(),
            )
            .await;
        let listing = match result {
            Ok(bytes) => wire_projects::listing(&bytes)
                .inspect_err(|error| alfonso_core::log_line!("paired project list reply: {error}"))
                .ok(),
            Err(error) => {
                alfonso_core::log_line!("paired project list: {error}");
                None
            }
        };
        out.change(move |data| push(data, Event::Listing(machine, number, listing)));
    });
}

/// A sample window gets its computer links and folder lists here instead
/// of from the account and the project directory watch.
/// Each pairing names a fingerprint, a machine and whether it is reachable.
pub(crate) fn scene(
    s: &mut App,
    locations: Locations,
    paired: &[(&str, &str, bool)],
    listings: impl IntoIterator<Item = (String, Listing)>,
) {
    use alfonso_core::wire::bindings::LinkAnswer;

    if !s.run().uses_sample_data() || s.live.is_some() {
        return;
    }
    s.data.links.scene(paired);
    let mut reached = BTreeMap::new();
    let mut ready = Vec::new();
    for &(id, machine, _) in paired {
        if let LinkAnswer::Ready(link) = s.data.links.link_for(id) {
            reached.insert(machine.to_owned(), id.to_owned());
            ready.push((id.to_owned(), link));
        }
    }
    Shown::apply(&mut s.data.computer_bindings, |held| {
        !held.resolve(ready).is_empty()
    });
    for id in reached.values() {
        super::agent_dialogs::details::offers::scene_catalog(&mut s.data, id);
    }
    sync(s, true);
    Shown::apply(&mut s.data.project_computers, |held| {
        held.directory
            .this_computer
            .clone_from(&locations.this_computer);
        held.directory.locations = Some(locations);
        held.directory.stale = false;
        true
    });
    want(s, reached, BTreeSet::new());
    for (machine, listing) in listings {
        let listed = &s.data.project_computers.listings[&machine];
        let link = link_of(&s.data, listed).expect("sample listing has a paired computer");
        let catalog = s
            .data
            .details_actions
            .offers
            .catalog(&listed.fingerprint, link)
            .expect("sample listing has an offer")
            .clone();
        Shown::apply(&mut s.data.project_computers, |held| {
            held.reads += 1;
            let read = held.reads;
            let listed = held.listings.get_mut(&machine).expect("sample computer");
            listed.due = false;
            listed.out = Some((read, catalog));
            apply(held, Event::Listing(machine, read, Some(listing)))
        });
    }
}

#[cfg(test)]
mod tests;
