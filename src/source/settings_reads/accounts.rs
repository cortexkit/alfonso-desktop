//! Routing's list of the accounts a preferred account order can name
//! (`route.account_choices`), read for one window on one account-order
//! page of the routing provider. Nothing here changes a setting: the list
//! only names the order's saved entries and offers the accounts the person
//! may add.
//!
//! A window's visit to an order begins when the window comes to it, and
//! ends when the window leaves, closes or turns to another order; coming
//! back is a new visit, which starts without names. A visit reads once as
//! it begins, and again only when the person asks (by opening Add account,
//! or by Try again) while no read of it is out. Each read carries the
//! window, the visit, a request number no later read reuses, the
//! connection it went out over and the version of the module catalog the
//! window held then. Its answer is taken only while that window's visit
//! still waits for exactly that request over the same connection and
//! catalog; any other answer, good or failed, changes nothing.
//!
//! A read goes out only while the page's module is the routing provider
//! ([`Role::page`]), and only from a window the person uses: a window a
//! script drives, or one drawn for a picture, never sends one.

use std::collections::BTreeMap;
use std::sync::Arc;

use alfonso_core::panes::settings::review::Owner;
use alfonso_core::panes::settings::routing::accounts::{Position, positions};
use alfonso_core::panes::settings::routing::{OrderPath, Role, order_path};
use alfonso_core::wire::account_choices::{Choices, Failure, Query};
use alfonso_core::wire::settings::DraftKey;
use subc_client_rs::SubcConsumer;

use super::{Data, WindowDemand};
use crate::shown::Shown;

/// One account-order page: the draft it edits, the order's pointer, and the
/// provider whose own order it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Page {
    pub(crate) key: DraftKey,
    pub(crate) path: String,
    /// The provider id as the pointer names it, unescaped; None for the
    /// order every provider inherits.
    pub(crate) provider: Option<String>,
}

impl Page {
    /// The page of the order at `path` in `key`'s draft: `/accounts/order`,
    /// or `/providers/<provider>/accounts/order` for a provider that is
    /// named. None for any other pointer.
    pub(crate) fn of(key: DraftKey, path: &str) -> Option<Self> {
        let provider = match order_path(path)? {
            OrderPath::Global => None,
            OrderPath::Provider(id) => Some(id),
        };
        Some(Self {
            key,
            path: path.to_owned(),
            provider,
        })
    }

    /// What the read asks Routing: every provider for the inherited order,
    /// or only the page's provider, sent exactly as the pointer names it.
    pub(crate) fn query(&self) -> Query {
        match &self.provider {
            None => Query::every_provider(),
            Some(provider) => Query::provider(provider.clone()),
        }
    }
}

/// What a read went out over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    /// The read's own number. Numbers only grow and visits share them, so
    /// no later read, in this window or another, has the same one.
    pub(crate) request: u64,
    /// The connection, as the window-side reads number it
    /// (`Data::sign_ins_transport_epoch`).
    pub(crate) epoch: Option<u64>,
    /// The version of the module catalog the window held.
    pub(crate) names: u64,
}

/// One read, as it is sent and as a test sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call {
    pub(crate) window: Owner,
    pub(crate) visit: u64,
    pub(crate) page: Page,
    pub(crate) stamp: Stamp,
}

impl Call {
    /// Asks the module that provides routing now. A reply from any module
    /// but the page's own, which was the provider when the read was asked
    /// for, fails the read.
    pub(super) async fn read(&self, consumer: &SubcConsumer) -> Result<Choices, Failure> {
        self.page
            .query()
            .read(consumer, &self.page.key.module_id)
            .await
    }
}

/// What a window can offer from Routing's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Inventory {
    /// A read for the visit is out.
    Loading,
    /// The visit has no list it can trust: its read failed, was refused,
    /// could not be sent, or answered over a connection or provider that
    /// has since changed.
    Failed,
    /// The visit's latest read answered with these accounts, over the
    /// connection named here.
    Listed {
        request: u64,
        epoch: Option<u64>,
        positions: Arc<[Position]>,
    },
}

/// One window's visit to one order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    /// The visit's own number, from the same count as the requests.
    pub(crate) id: u64,
    pub(crate) page: Page,
    /// A read is asked for and has not gone out: it waits for the page's
    /// module to be the routing provider.
    due: bool,
    /// The read that is out, if any.
    waiting: Option<Stamp>,
    pub(crate) inventory: Inventory,
    /// The accounts of the visit's latest good read, which name the order's
    /// saved entries. A later failed read leaves them; a new visit starts
    /// without any.
    pub(crate) named: Option<Arc<[Position]>>,
}

impl Visit {
    /// Whether a read for the visit is out.
    pub(crate) fn reading(&self) -> bool {
        self.waiting.is_some()
    }

    /// Keeps the visit true to the catalog and connection the window holds
    /// now. A read that is out fails once either changed, or once the
    /// page's module stopped being the routing provider; a list already
    /// taken fails once the connection or the provider changed. Names
    /// already taken stay.
    fn verify(&mut self, provider: bool, epoch: Option<u64>, names: u64) -> bool {
        let stale_read = self
            .waiting
            .is_some_and(|out| out.names != names || out.epoch != epoch || !provider);
        let stale_list = matches!(&self.inventory, Inventory::Listed { epoch: was, .. }
            if *was != epoch || !provider);
        if stale_read {
            self.waiting = None;
        }
        if stale_read || stale_list {
            self.inventory = Inventory::Failed;
        }
        stale_read || stale_list
    }
}

/// The accounts a scene gives one window for one order in place of a read
/// of Routing's list, which a window drawn for a picture never sends.
#[derive(Clone)]
struct Sample {
    page: Page,
    /// The request number the list stands as the answer to, so a pick the
    /// scene makes from it holds.
    request: u64,
    positions: Arc<[Position]>,
}

/// Every window's visit, and the count that numbers visits and requests.
#[derive(Default)]
pub(super) struct Reads {
    serial: u64,
    visits: BTreeMap<Owner, Visit>,
    /// The accounts scenes gave their windows; empty in a live app.
    samples: BTreeMap<Owner, Sample>,
}

impl Reads {
    /// Window `window`'s visit to the order at `path` of `key`'s draft,
    /// while the window is on it.
    pub(crate) fn visit(&self, window: Owner, key: &DraftKey, path: &str) -> Option<&Visit> {
        self.visits
            .get(&window)
            .filter(|visit| visit.page.key == *key && visit.page.path == path)
    }

    /// Asks for a fresh read in window `window`'s visit to the order at
    /// `path` of `key`'s draft, unless a read of it is out already; the
    /// next poll sends it. True when it asked.
    pub(crate) fn ask(&mut self, window: Owner, key: &DraftKey, path: &str) -> bool {
        let reading = match self.visit(window, key, path) {
            Some(visit) => visit.reading(),
            None => return false,
        };
        let Some(visit) = self.visits.get_mut(&window).filter(|_| !reading) else {
            return false;
        };
        let asked = !visit.due;
        visit.due = true;
        asked
    }

    /// Window `window`'s visit ends: an answer still out then finds none,
    /// and its names go with it. True when there was one.
    pub(crate) fn leave(&mut self, window: Owner) -> bool {
        self.visits.remove(&window).is_some()
    }

    /// For a scene: every visit window `window` makes to `page` begins with
    /// `choices` as its latest good read and asks for none. A visit already
    /// begun ends, so the next poll begins one with them. Returns the
    /// request number the list stands as the answer to.
    pub(super) fn sample(&mut self, window: Owner, page: Page, choices: &Choices) -> u64 {
        self.serial += 1;
        let request = self.serial;
        self.samples.insert(
            window,
            Sample {
                page,
                request,
                positions: positions(choices).into(),
            },
        );
        self.visits.remove(&window);
        request
    }
}

impl WindowDemand {
    /// The order whose page the window shows, while it shows that module's
    /// draft.
    fn account_page(&self) -> Option<Page> {
        let path = self.account_order.as_deref().filter(|_| self.shown)?;
        Page::of(self.key.clone()?, path)
    }
}

/// The accounts part of the Settings poll: ends the visit of each window
/// that left its order or closed, begins one for each window that came to
/// an order, fails what a changed catalog or connection makes stale, and
/// returns the reads to send now. `linked` says whether a read can go out
/// at all.
pub(super) fn poll(data: &mut Data, windows: &[WindowDemand], linked: bool) -> Vec<Call> {
    let names = Shown::version(&data.module_names);
    let epoch = data.sign_ins_transport_epoch;
    let catalog = Shown::peek(&data.module_names);
    let pages: BTreeMap<Owner, (Page, bool)> = windows
        .iter()
        .filter_map(|window| Some((window.window, (window.account_page()?, !window.looks_only))))
        .collect();
    let mut calls = Vec::new();
    Shown::apply(&mut data.settings_reads, |inbox| {
        let reads = &mut inbox.accounts;
        let mut changed = false;
        let left: Vec<Owner> = reads
            .visits
            .iter()
            .filter(|(window, visit)| {
                pages
                    .get(window)
                    .is_none_or(|(page, _)| *page != visit.page)
            })
            .map(|(window, _)| *window)
            .collect();
        for window in left {
            changed |= reads.leave(window);
        }
        for (window, (page, trusted)) in pages {
            if !reads.visits.contains_key(&window) {
                reads.serial += 1;
                let (key, path) = (page.key.clone(), page.path.clone());
                // A scene's window begins with the accounts the scene gave
                // it, as if its read had answered, and asks for no read.
                let sample = reads
                    .samples
                    .get(&window)
                    .filter(|sample| sample.page == page)
                    .cloned();
                let (inventory, named) = match &sample {
                    Some(sample) => (
                        Inventory::Listed {
                            request: sample.request,
                            epoch,
                            positions: sample.positions.clone(),
                        },
                        Some(sample.positions.clone()),
                    ),
                    None => (Inventory::Failed, None),
                };
                reads.visits.insert(
                    window,
                    Visit {
                        id: reads.serial,
                        page,
                        due: false,
                        waiting: None,
                        inventory,
                        named,
                    },
                );
                if sample.is_none() {
                    reads.ask(window, &key, &path);
                }
                changed = true;
            }
            let Some(visit) = reads.visits.get_mut(&window) else {
                continue;
            };
            let provider = Role::of(catalog, &visit.page.key.module_id).page();
            changed |= visit.verify(provider, epoch, names);
            // The page stands while the modules are listed again. Its accounts
            // are read anew once the provider is back.
            visit.due |= !provider;
            if !(visit.due && provider) {
                continue;
            }
            visit.due = false;
            changed = true;
            if !(trusted && linked) {
                visit.inventory = Inventory::Failed;
                continue;
            }
            reads.serial += 1;
            let stamp = Stamp {
                request: reads.serial,
                epoch,
                names,
            };
            visit.waiting = Some(stamp);
            visit.inventory = Inventory::Loading;
            calls.push(Call {
                window,
                visit: visit.id,
                page: visit.page.clone(),
                stamp,
            });
        }
        changed
    });
    calls
}

/// Takes the answer to `call`, only while its window's visit still waits
/// for exactly that read and the window holds the catalog and connection
/// it went out over. Any other answer changes nothing. A failure is logged
/// by its kind only, which names no account, person or provider.
pub(super) fn take(data: &mut Data, call: &Call, reply: Result<Choices, Failure>) {
    if let Err(failure) = &reply {
        alfonso_core::log_line!("settings: reading Routing's accounts: {failure}");
    }
    let names = Shown::version(&data.module_names);
    let epoch = data.sign_ins_transport_epoch;
    Shown::apply(&mut data.settings_reads, |inbox| {
        let Some(visit) = inbox
            .accounts
            .visits
            .get_mut(&call.window)
            .filter(|visit| visit.id == call.visit && visit.page == call.page)
            .filter(|visit| visit.waiting == Some(call.stamp))
        else {
            return false;
        };
        visit.waiting = None;
        let current = call.stamp.names == names && call.stamp.epoch == epoch;
        visit.inventory = match reply {
            Ok(choices) if current => {
                let listed: Arc<[Position]> = positions(&choices).into();
                if visit.named.as_ref() != Some(&listed) {
                    visit.named = Some(listed.clone());
                }
                Inventory::Listed {
                    request: call.stamp.request,
                    epoch,
                    positions: listed,
                }
            }
            _ => Inventory::Failed,
        };
        true
    });
}

/// Answers a read a test kept with what `answered_by` sent, through the
/// same decoder and the same check of which module answered as a live
/// answer.
#[cfg(test)]
pub(crate) fn answer(
    data: &mut Data,
    call: &Call,
    answered_by: &str,
    reply: Result<&[u8], Failure>,
) {
    let reply = reply.and_then(|bytes| {
        call.page
            .query()
            .accept(&call.page.key.module_id, answered_by, bytes)
    });
    take(data, call, reply);
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
