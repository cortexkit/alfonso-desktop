//! Keeps the flows of the paired computers current while a page shows them.
//!
//! Each paired computer is read over its own link and into its own store
//! (`alfonso_core::wire::flows::There`), with one watch for each overview in
//! sight. Nothing is asked of it while no page needs it. A computer that
//! doesn't answer holds up no other.
//!
//! Every read and watch belongs to the link it was asked over, by the number
//! the app gave that link. When the link goes, they are stopped, and what
//! they still bring is dropped. The rows read over it stay, with the time
//! they were last right, until an overview comes over the next link.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
use std::time::{Duration, Instant};

use alfonso_core::panes::ask_dialog::approval::ANOTHER_COMPUTER;
use alfonso_core::panes::computers as computer_rules;
use alfonso_core::panes::flows as rules;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::flows::{
    self, Flows, Overview, REREAD, Refused, Scope, Standing, There, Trouble,
};
use alfonso_core::wire::{Op, SnapshotEvent};
use rune::Tx;
use tokio::task::AbortHandle;

use super::{Data, Demand, Live};
use crate::shared_clock::Now;
use crate::shown::{Shown, ShownBy};
use crate::source::computer_lists::paired_conn;

/// How long a paired computer may take to connect before its line says that
/// it didn't answer.
const GRACE: Duration = Duration::from_secs(5);

/// The paired computers' flows, by the fingerprint of each pairing.
pub(crate) type Stores = BTreeMap<String, There>;

/// What the computers are called whose flows a list shows, and their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Roster {
    here: Option<String>,
    /// Every paired computer's fingerprint and name, in the order of the
    /// Computers page.
    others: Vec<(String, String)>,
}

impl Roster {
    fn of(data: &Data) -> Self {
        let listed = computer_rules::shown(Shown::peek(&data.computers), false);
        let place = |computer: &str| {
            let mut listed = listed.iter();
            listed
                .position(|row| row.fingerprint == computer)
                .unwrap_or(usize::MAX)
        };
        let mut others: Vec<(String, String)> = data
            .links
            .paired_computers()
            .into_iter()
            .map(|computer| {
                let name = data.flow_computer_name(&computer);
                (computer, name)
            })
            .collect();
        others.sort_by(|a, b| (place(&a.0), &a.1, &a.0).cmp(&(place(&b.0), &b.1, &b.0)));
        Self {
            here: data.this_label().map(str::to_owned),
            others,
        }
    }
}

/// Which computers' flows a list read for one scope shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Homes {
    /// This computer's alone: no other is paired, or the scope is a Fonso
    /// that lives here.
    Here,
    /// The paired computer's alone on which the scope's Fonso lives: a flow
    /// of another computer can't reach it.
    There(String),
    All,
}

/// What pages in sight need from one paired computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) overviews: BTreeSet<Scope>,
    pub(super) restore: bool,
    pub(super) detail: Option<String>,
    pub(super) templates: bool,
    /// As [`Demand::removed`].
    pub(super) removed: BTreeMap<Scope, bool>,
}

impl Wanted {
    pub(super) fn join(&mut self, other: Self) {
        self.overviews.extend(other.overviews);
        self.restore |= other.restore;
        self.templates |= other.templates;
        self.detail = self.detail.take().or(other.detail);
        for (scope, near) in other.removed {
            *self.removed.entry(scope).or_default() |= near;
        }
    }
}

/// The reads of the paired computers' flows.
#[derive(Default)]
pub(super) struct Drivers {
    by: HashMap<String, Driver>,
    /// Since when a computer a page needs has had no link.
    waiting: HashMap<String, Instant>,
    renew_at: Option<f64>,
    /// How many stores were made, which numbers the next one.
    stores: u64,
}

/// What runs over one link to a paired computer. Dropping it stops that.
#[derive(Default)]
struct Driver {
    link: Option<u64>,
    leases: HashMap<Scope, Arc<AtomicI64>>,
    refused: Arc<Refused>,
    watches: Vec<AbortHandle>,
    /// When the templates were last asked for, on the shared clock.
    templates_at: Option<f64>,
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.watches.iter().for_each(AbortHandle::abort);
    }
}

impl Drivers {
    /// Has the next poll renew the watches, as pages need others now.
    pub(super) fn renew_now(&mut self) {
        self.renew_at = None;
    }

    /// Lets go of the watch of every overview no page needs any more. Its
    /// loop closes it at its next look.
    pub(super) fn let_go(&self, shown: &Demand) {
        for (computer, driver) in &self.by {
            let wanted = shown.there.get(computer);
            for (scope, token) in &driver.leases {
                if !wanted.is_some_and(|wanted| wanted.overviews.contains(scope)) {
                    token.store(0, Ordering::Relaxed);
                }
            }
        }
    }
}

impl Data {
    /// What the person calls a paired computer, in the page's sentences.
    pub(crate) fn flow_computer_name(&self, computer: &str) -> String {
        self.known_computer_name(computer)
            .unwrap_or_else(|| ANOTHER_COMPUTER.into())
    }

    /// Which computers' flows a list read for `scope` shows.
    pub(crate) fn flow_homes(&self, scope: &Scope) -> Homes {
        match scope {
            None => Homes::All,
            Some(agent) => match self.read_from(agent) {
                Some(computer) => Homes::There(computer.to_owned()),
                None => Homes::Here,
            },
        }
    }

    /// The flows a list read for `scope` shows. With `only`, those of that
    /// computer alone, none being this one, so what draws them is built
    /// again for no other computer's news.
    pub(crate) fn flow_sources(
        &self,
        scope: &Scope,
        only: Option<Option<&str>>,
    ) -> rules::Sources<'_> {
        let homes = self.flow_homes(scope);
        let roster = &*self.flow_computers;
        // With no other computer paired, every list is this one's alone.
        let named = !roster.others.is_empty() || matches!(homes, Homes::There(_));
        if !named {
            return rules::Sources::here(&self.flows);
        }
        let shows = |computer: Option<&str>| {
            only.is_none_or(|only| only == computer)
                && match (&homes, computer) {
                    (Homes::All, _) | (Homes::Here, None) => true,
                    (Homes::There(home), Some(computer)) => home == computer,
                    (Homes::There(_), None) | (Homes::Here, Some(_)) => false,
                }
        };
        let mut list = Vec::new();
        if shows(None) {
            list.push(rules::Source {
                computer: None,
                name: roster.here.as_deref().unwrap_or("this computer"),
                held: &self.flows,
                standing: Standing::Current,
            });
        }
        for (computer, name) in &roster.others {
            if shows(Some(computer))
                && let Some(there) = ShownBy::of(&self.flows_there, computer).get(computer)
            {
                list.push(rules::Source {
                    computer: Some(computer),
                    name,
                    held: &there.flows,
                    standing: there.standing(scope),
                });
            }
        }
        rules::Sources { list, named }
    }

    /// What the app holds of a paired computer's flows.
    pub(crate) fn flows_there(&self, computer: &str) -> Option<&There> {
        ShownBy::of(&self.flows_there, computer).get(computer)
    }

    /// Changes what is held of the flows of `computer`, or of this one.
    /// Nothing happens for a computer that is no longer paired.
    pub(crate) fn change_flows(&mut self, computer: Option<&str>, change: impl FnOnce(&mut Flows)) {
        let Some(computer) = computer else {
            return change(&mut self.flows);
        };
        ShownBy::apply_key(&mut self.flows_there, computer, |stores| {
            let there = stores.get_mut(computer);
            there.map(|there| change(&mut there.flows)).is_some()
        });
    }

    /// Lets go of an Uninstall readied for a flow of any computer.
    pub(crate) fn disarm_flows(&mut self) {
        if Shown::peek(&self.flows).armed.is_some() {
            self.flows.armed = None;
        }
        let stores = ShownBy::peek(&self.flows_there).iter();
        let readied: Vec<String> = stores
            .filter(|(_, there)| there.flows.armed.is_some())
            .map(|(computer, _)| computer.clone())
            .collect();
        for computer in readied {
            self.change_flows(Some(&computer), |held| held.armed = None);
        }
    }

    /// Changes the store numbered `serial` of `computer`, while that is the
    /// one held: a computer paired again has another.
    pub(crate) fn change_there(
        &mut self,
        computer: &str,
        serial: u64,
        change: impl FnOnce(&mut There) -> bool,
    ) {
        ShownBy::apply_key(&mut self.flows_there, computer, |stores| {
            stores
                .get_mut(computer)
                .filter(|there| there.serial == serial)
                .is_some_and(change)
        });
    }
}

/// Takes what came over the link `number` to `computer` for its overview of
/// `scope`, and gives the digest when a read is to start for it. News of an
/// earlier link is dropped.
fn land(
    data: &mut Data,
    (computer, number): (&str, u64),
    scope: &Scope,
    event: flows::OverviewEvent,
    trouble: Option<Trouble>,
    now: i64,
) -> Option<String> {
    let mut digest = None;
    ShownBy::apply_key(&mut data.flows_there, computer, |stores| {
        let there = stores.get_mut(computer);
        let Some(there) = there.filter(|there| there.link() == Some(number)) else {
            return false;
        };
        let (changed, read) = there.take(scope, event, trouble, now);
        digest = read;
        changed
    });
    digest
}

/// A read's answer as the store takes it, with why it failed beside it.
#[allow(clippy::type_complexity)]
fn answer(
    name: &str,
    result: Result<(Overview, Vec<String>), Trouble>,
) -> (Result<(Overview, Vec<String>), String>, Option<Trouble>) {
    match result {
        Ok(read) => (Ok(read), None),
        Err(trouble) => (Err(rules::trouble_words(name, trouble)), Some(trouble)),
    }
}

fn overview_answer(
    name: &str,
    result: Result<(Overview, Vec<String>), flows::OverviewTrouble>,
) -> (flows::OverviewAnswer, Option<Trouble>) {
    use flows::{OverviewFailure, OverviewTrouble};
    match result {
        Ok(read) => (Ok(read), None),
        Err(OverviewTrouble::Damaged(damage)) => (
            Err(OverviewFailure::Damaged(
                damage.on_other_computer(Some(name)),
            )),
            None,
        ),
        Err(OverviewTrouble::Other(trouble)) => (
            Err(OverviewFailure::Other(rules::trouble_words(name, trouble))),
            Some(trouble),
        ),
    }
}

/// One paired computer as a poll reaches it.
struct Reached<'a> {
    computer: &'a str,
    name: String,
    number: u64,
    conn: Conn,
}

impl Live {
    /// Reads what `shown` needs from the paired computers. `wall` is the
    /// app's clock in milliseconds since the Unix epoch.
    pub(crate) fn read_flows_there(
        &mut self,
        data: &mut Data,
        shown: &Demand,
        wall: i64,
        now: Now,
        tx: &mut Tx,
    ) {
        self.set_flow_demand(shown);
        self.close_other_reviews(data, shown);
        if shown.there.is_empty() {
            self.flow_reads.there.waiting.clear();
            self.flow_reads.there.renew_at = None;
            return;
        }
        let roster = Roster::of(data);
        Shown::apply(&mut data.flow_computers, |held| {
            let news = *held != roster;
            *held = roster;
            news
        });
        self.forget_unpaired(data);
        let now = now.seconds();
        let drivers = &mut self.flow_reads.there;
        if drivers.renew_at.is_none_or(|at| at <= now) {
            drivers.renew_at = Some(now + REREAD.as_secs_f64());
            // A timed poll renews a quiet watch without drawing a frame.
            tx.wake_after(REREAD);
        }
        let place = Shown::peek(&data.flows).scope.clone();
        for (computer, wanted) in &shown.there {
            let Some(reached) = self.reach_flows(data, computer, wanted, wall) else {
                if wanted.restore {
                    self.restore_catalog(data, computer, None);
                }
                continue;
            };
            let reread_rows = if wanted.restore {
                self.restore_catalog(data, computer, Some((reached.number, &reached.conn)));
                self.restore_there(data, computer, true)
            } else {
                false
            };
            let there = &mut ShownBy::quiet(&mut data.flows_there);
            let held = &mut there.get_mut(computer).expect("made above").flows;
            held.move_scope(place.clone());
            for scope in &wanted.overviews {
                if reread_rows {
                    held.reread_after_restore(scope);
                }
            }
            for scope in &wanted.overviews {
                self.follow_there(data, &reached, scope);
            }
            self.read_there(data, &reached, wanted, now, tx);
        }
    }

    /// Forgets everything of the computers that are no longer paired.
    fn forget_unpaired(&mut self, data: &mut Data) {
        let paired = data.links.paired_computers();
        let stores = ShownBy::peek(&data.flows_there).keys();
        let gone: Vec<String> = stores
            .filter(|computer| !paired.contains(*computer))
            .cloned()
            .collect();
        for computer in gone {
            ShownBy::quiet(&mut data.flows_there).remove(&computer);
            ShownBy::forget(&mut data.flows_there, &computer);
            self.flow_reads.there.by.remove(&computer);
            self.flow_reads.there.waiting.remove(&computer);
        }
    }

    /// The link to read `computer`'s flows over now, once what was read over
    /// an earlier one is told apart. None while there is none; its line then
    /// says so, at once or after [`GRACE`].
    fn reach_flows<'a>(
        &mut self,
        data: &mut Data,
        computer: &'a str,
        wanted: &Wanted,
        wall: i64,
    ) -> Option<Reached<'a>> {
        if !data.links.paired_computers().contains(computer) {
            return None;
        }
        let binding = Shown::peek(&data.computer_bindings).get(computer).cloned();
        let link = binding.as_ref().map(|binding| binding.number);
        let drivers = &mut self.flow_reads.there;
        if drivers
            .by
            .get(computer)
            .is_none_or(|held| held.link != link)
        {
            let mut driver = Driver::default();
            driver.link = link;
            drivers.by.insert(computer.to_owned(), driver);
        }
        ShownBy::apply_key(&mut data.flows_there, computer, |stores| {
            let mut news = false;
            let there = stores.entry(computer.to_owned()).or_insert_with(|| {
                drivers.stores += 1;
                news = true;
                There::new(drivers.stores)
            });
            there.over_link(link, wall) || news
        });
        let conn = binding.and_then(|binding| paired_conn(data, &binding));
        if let (Some(conn), Some(number)) = (conn, link) {
            drivers.waiting.remove(computer);
            return Some(Reached {
                computer,
                name: data.flow_computer_name(computer),
                number,
                conn,
            });
        }
        let since = drivers.waiting.get(computer).copied();
        let late = match since {
            _ if matches!(data.links.link_for(computer), LinkAnswer::NoLink) => true,
            Some(since) => since.elapsed() >= GRACE,
            None => {
                drivers.waiting.insert(computer.to_owned(), Instant::now());
                self.wake_in(GRACE);
                false
            }
        };
        if late {
            ShownBy::apply_key(&mut data.flows_there, computer, |stores| {
                let there = stores.get_mut(computer).expect("made above");
                let mut news = false;
                for scope in &wanted.overviews {
                    news |= there.unreached(scope);
                }
                news
            });
        }
        None
    }

    /// Opens the watch of `scope`'s overview on the computer `to` unless it is
    /// open, and keeps it wanted for as long as this is called each poll.
    fn follow_there(&mut self, data: &mut Data, to: &Reached<'_>, scope: &Scope) {
        let stores = ShownBy::quiet(&mut data.flows_there);
        let held = &mut stores.get_mut(to.computer).expect("made above").flows;
        let watch = held.watches.entry(scope.clone()).or_default();
        let runtime = self.runtime.handle().clone();
        if let Some(mut incoming) = watch.receiver() {
            let (out, demand) = (self.out.clone(), self.flow_reads.demand.clone());
            let (computer, name) = (to.computer.to_owned(), to.name.clone());
            let (number, conn, scope) = (to.number, to.conn.clone(), scope.clone());
            runtime.clone().spawn(async move {
                while let Some(event) = incoming.recv().await {
                    let (computer, name, scope) = (computer.clone(), name.clone(), scope.clone());
                    let (conn, demand) = (conn.clone(), demand.clone());
                    let (again, runtime) = (out.clone(), runtime.clone());
                    if !out.change_at(move |data, now| {
                        // A hint that waited while the person left the page
                        // starts no read.
                        if matches!(event, SnapshotEvent::Hint(..))
                            && !demand.lock().expect("flow demand").wants(&computer, &scope)
                        {
                            return;
                        }
                        let at = (computer.as_str(), number);
                        if matches!(
                            event,
                            SnapshotEvent::Notice(..)
                                | SnapshotEvent::Versioned(..)
                                | SnapshotEvent::Hint(..)
                        ) && data
                            .computer_bindings
                            .get(&computer)
                            .is_some_and(|binding| binding.number == number)
                        {
                            super::restore::overview_changed(data, Some(&computer));
                        }
                        let Some(digest) = land(data, at, &scope, event, None, now) else {
                            return;
                        };
                        runtime.spawn(async move {
                            let read = flows::fetch_overview_there(&conn, &scope).await;
                            let (read, trouble) = overview_answer(&name, read);
                            again.change_at(move |data, now| {
                                let op = Op::BasalFlowOverviewWatch;
                                let event = SnapshotEvent::HintRead(op, digest, read);
                                land(data, (&computer, number), &scope, event, trouble, now);
                            });
                        });
                    }) {
                        break;
                    }
                }
            });
        }
        watch.want();
        if let Some(token) = watch.start() {
            let driver = self.flow_reads.there.by.entry(to.computer.to_owned());
            let driver = driver.or_default();
            driver.leases.insert(scope.clone(), token.clone());
            let watch = flows::watch_list_there(
                to.conn.clone(),
                to.number,
                driver.refused.clone(),
                scope.clone(),
                token,
                watch.sender(),
            );
            let running = self.runtime.spawn(watch).abort_handle();
            driver.watches.retain(|watch| !watch.is_finished());
            driver.watches.push(running);
        }
    }

    /// Starts every read from the computer `to` that is due.
    fn read_there(
        &mut self,
        data: &mut Data,
        to: &Reached<'_>,
        wanted: &Wanted,
        now: f64,
        tx: &mut Tx,
    ) {
        let stores = ShownBy::quiet(&mut data.flows_there);
        let held = &mut stores.get_mut(to.computer).expect("made above").flows;
        let number = to.number;
        let parts = || {
            (
                self.out.clone(),
                to.conn.clone(),
                to.computer.to_owned(),
                to.name.clone(),
            )
        };
        while let Some(scope) = wanted.overviews.iter().find(|scope| held.begin_list(scope)) {
            tx.wake_after(REREAD);
            let (scope, (out, conn, computer, name)) = (scope.clone(), parts());
            self.runtime.spawn(async move {
                let read = flows::fetch_overview_there(&conn, &scope).await;
                let (read, trouble) = overview_answer(&name, read);
                out.change_at(move |data, now| {
                    let event = SnapshotEvent::Read(read);
                    land(data, (&computer, number), &scope, event, trouble, now);
                });
            });
        }
        if let Some(id) = wanted
            .detail
            .as_ref()
            .filter(|id| held.begin_details(id))
            .cloned()
        {
            tx.wake_after(REREAD);
            let (out, conn, computer, name) = parts();
            self.runtime.spawn(async move {
                let read = flows::fetch_details_there(&conn, &id).await;
                let read = read.map_err(|unread| rules::unread_words(&name, unread));
                out.change(move |data| {
                    over(data, &computer, number, |held| held.apply_details(id, read));
                });
            });
        }
        for (scope, near) in &wanted.removed {
            let pages = held.removed.entry(scope.clone()).or_default();
            let Some(page) = pages.begin(*near) else {
                continue;
            };
            let refused = self.flow_reads.there.by[to.computer].refused.clone();
            let (scope, (out, conn, computer, name)) = (scope.clone(), parts());
            self.runtime.spawn(async move {
                let cursor = page.cursor();
                let read =
                    flows::fetch_removed_there(&conn, number, &refused, &scope, cursor).await;
                let (read, _) = answer(&name, read);
                out.change(move |data| {
                    over(data, &computer, number, |held| {
                        if let Some(pages) = held.removed.get_mut(&scope) {
                            pages.apply(page, read);
                        }
                    });
                });
            });
        }
        let driver = self.flow_reads.there.by.get_mut(to.computer);
        let asked = &mut driver.expect("made above").templates_at;
        let read = matches!(held.templates, Some(Ok(_)));
        let due = asked.is_none_or(|at| !read && now - at >= REREAD.as_secs_f64());
        if wanted.templates && due {
            *asked = Some(now);
            let (out, conn, computer, name) = parts();
            self.runtime.spawn(async move {
                let read = flows::fetch_templates_there(&conn).await;
                let read = read.map_err(|trouble| rules::trouble_words(&name, trouble));
                out.change(move |data| {
                    ShownBy::apply_key(&mut data.flows_there, &computer, |stores| {
                        let there = stores.get_mut(&computer);
                        let Some(there) = there.filter(|there| there.link() == Some(number)) else {
                            return false;
                        };
                        // The names read before stay beside a read that failed.
                        let keeps = read.is_err() && there.flows.templates.is_some();
                        if keeps || there.flows.templates.as_ref() == Some(&read) {
                            return false;
                        }
                        there.flows.templates = Some(read);
                        true
                    });
                });
            });
        }
    }
}

/// Changes what is held of `computer`'s flows by what came over the link
/// `number`, while that is its link.
fn over(data: &mut Data, computer: &str, number: u64, change: impl FnOnce(&mut Flows)) {
    let current = ShownBy::peek(&data.flows_there)
        .get(computer)
        .is_some_and(|there| there.link() == Some(number));
    if current {
        data.change_flows(Some(computer), change);
    }
}

/// For a picture: the paired computer `other`, a fingerprint and a name, with
/// what `made` says it gave of its flows, beside this one, called `here`.
/// `made` is given the number of its link. A picture has no connection, so
/// nothing is read or sent; without `linked` its buttons draw as they do
/// while it can't be reached.
pub(crate) fn scene_there(
    data: &mut Data,
    here: &str,
    (computer, name): (&str, &str),
    linked: bool,
    made: impl FnOnce(u64) -> There,
) {
    data.links
        .scene(&[(computer, "5ce5ce5ce5ce5ce5ce5ce5ce5ce5ce00", linked)]);
    data.scene_paired(computer);
    let link = Shown::peek(&data.computer_bindings).get(computer);
    let number = link.expect("just linked").number;
    if !linked {
        Shown::quiet(&mut data.computer_bindings).resolve([]);
    }
    data.flows_there.insert(computer.to_owned(), made(number));
    *data.flow_computers = Roster {
        here: Some(here.to_owned()),
        others: vec![(computer.to_owned(), name.to_owned())],
    };
}
