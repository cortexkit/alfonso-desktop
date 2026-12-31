//! A restore review follows the same demand and connection as its flow list.

use std::{collections::BTreeMap, sync::Arc};

use alfonso_core::{
    panes::flows::restore::{self, Choice, End, Event, Key, Offered, Order, Page, Review, Status},
    wire::{
        self, Op,
        conn::{CancelWrite, CatalogOp, Conn, PairedCatalogView},
        flows::ReadFrom,
    },
};
use subc_client_rs::{CallError, CatalogList};
use tokio::task::AbortHandle;

use super::{Data, Live, link::Link};
use crate::{shown::Shown, state::App};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Here(ReadFrom),
    Paired { binding: u64, generation: u64 },
}

impl Route {
    pub(crate) fn binding(self) -> u64 {
        match self {
            Self::Here(at) => at.link,
            Self::Paired { binding, .. } => binding,
        }
    }

    fn gate_identity(self) -> (u64, u64) {
        match self {
            Self::Here(at) => (at.link, at.source),
            Self::Paired {
                binding,
                generation,
            } => (binding, generation),
        }
    }
}

#[derive(Clone)]
enum Transport {
    Here(Link),
    Paired(Arc<dyn PairedCatalogView>),
}

#[derive(Clone)]
struct Endpoint {
    route: Route,
    offered: Offered,
    transport: Transport,
}

#[derive(Default)]
pub(crate) struct Held {
    here: Entry,
    there: BTreeMap<String, Entry>,
    advertised: Option<(u64, Offered)>,
}

#[derive(Default)]
struct Entry {
    review: Review,
    open: bool,
    endpoint: Option<Endpoint>,
    flight: Option<u64>,
    pending: Vec<Order>,
    change: Option<CancelWrite>,
    dirty: bool,
    reread_rows: bool,
    catalog: Option<CatalogWatch>,
}

struct CatalogWatch {
    binding: u64,
    token: Arc<()>,
    running: Option<AbortHandle>,
}

impl Drop for CatalogWatch {
    fn drop(&mut self) {
        if let Some(task) = &self.running {
            task.abort();
        }
    }
}

impl Entry {
    fn event(&mut self, event: Event) {
        for order in self.review.event(event) {
            self.flight = Some(order.number);
            self.pending.clear();
            self.pending.push(order);
        }
    }

    fn retire(&mut self) {
        if let Some(change) = self.change.take() {
            change.cancel();
        }
        self.pending.clear();
        self.flight = None;
        self.dirty = false;
    }

    fn attach(&mut self, endpoint: Option<Endpoint>) {
        let basis = |on: &Endpoint| (on.route, on.offered);
        if self.endpoint.as_ref().map(basis) != endpoint.as_ref().map(basis) {
            self.retire();
            let event = endpoint
                .as_ref()
                .map_or(Event::Disconnected, |on| Event::Connected(on.offered));
            self.event(event);
        }
        self.endpoint = endpoint;
    }

    fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.event(Event::Open);
        } else {
            self.retire();
            self.event(Event::Close);
            self.reread_rows = false;
        }
    }

    fn take_answer(&mut self, route: Route, number: u64, end: End) {
        if self.endpoint.as_ref().map(|on| on.route) != Some(route) || self.flight != Some(number) {
            return;
        }
        self.flight = None;
        self.change = None;
        let review_id = |page: &Page| match &page.status {
            Status::Pending(card) => {
                Some((card.key.run().to_owned(), card.key.review_id().to_owned()))
            }
            _ => None,
        };
        let before = review_id(self.review.page());
        self.event(Event::Answer { number, end });
        // The service only attaches the held-row projection after a status read.
        // A new review or a release needs an overview from after that read.
        let after = review_id(self.review.page());
        self.reread_rows |= before != after && (before.is_some() || after.is_some());
    }

    fn shown(&self) -> bool {
        self.open && self.endpoint.as_ref().is_none_or(|on| on.offered.status)
    }
}

impl Held {
    fn entry(&self, computer: Option<&str>) -> Option<&Entry> {
        computer.map_or(Some(&self.here), |id| self.there.get(id))
    }

    fn entry_mut(&mut self, computer: Option<&str>) -> Option<&mut Entry> {
        computer.map_or(Some(&mut self.here), |id| self.there.get_mut(id))
    }

    pub(crate) fn review(&self, computer: Option<&str>) -> Option<(&Review, Option<Route>)> {
        let entry = self.entry(computer)?;
        entry
            .shown()
            .then(|| (&entry.review, entry.endpoint.as_ref().map(|on| on.route)))
    }

    fn update(&mut self, computer: Option<&str>, f: impl FnOnce(&mut Entry)) -> bool {
        let Some(entry) = self.entry_mut(computer) else {
            return false;
        };
        let before = (
            entry.shown(),
            entry.review.page().clone(),
            entry.endpoint.as_ref().map(|on| on.route),
        );
        f(entry);
        before
            != (
                entry.shown(),
                entry.review.page().clone(),
                entry.endpoint.as_ref().map(|on| on.route),
            )
    }
}

pub(crate) fn local_offers(data: &mut Data, epoch: u64, catalog: &CatalogList) {
    let offered = Offered {
        status: wire::served::serves(catalog, Op::BasalFlowRestoreStatus),
        resume: wire::served::serves(catalog, Op::BasalFlowRestoreResume),
    };
    Shown::quiet(&mut data.flow_restore).advertised = Some((epoch, offered));
}

pub(super) fn overview_changed(data: &mut Data, computer: Option<&str>) {
    if let Some(entry) = Shown::quiet(&mut data.flow_restore).entry_mut(computer)
        && entry.open
        && entry.endpoint.as_ref().is_some_and(|on| on.offered.status)
    {
        entry.dirty = true;
    }
}

impl Live {
    pub(super) fn restore_here(&self, data: &mut Data, call: Option<&Link>, shown: bool) -> bool {
        let endpoint = call.and_then(|call| {
            let at = call.read_from(data);
            let (epoch, offered) = Shown::peek(&data.flow_restore).advertised?;
            (at.link != 0 && at.link == epoch && at.link == call.epoch()).then(|| Endpoint {
                route: Route::Here(at),
                offered,
                transport: Transport::Here(call.clone()),
            })
        });
        self.restore_demand(data, None, shown, |entry| entry.attach(endpoint))
    }

    pub(super) fn restore_there(&self, data: &mut Data, computer: &str, shown: bool) -> bool {
        self.restore_demand(data, Some(computer), shown, |_| {})
    }

    pub(super) fn close_other_reviews(&self, data: &mut Data, wanted: &super::Demand) {
        let closed: Vec<_> = Shown::peek(&data.flow_restore)
            .there
            .keys()
            .filter(|id| !wanted.there.get(*id).is_some_and(|want| want.restore))
            .cloned()
            .collect();
        for computer in closed {
            self.restore_demand(data, Some(&computer), false, |entry| {
                entry.catalog = None;
                entry.attach(None);
            });
        }
        let paired = data.links.paired_computers();
        Shown::quiet(&mut data.flow_restore)
            .there
            .retain(|id, _| paired.contains(id));
    }

    pub(super) fn restore_catalog(
        &self,
        data: &mut Data,
        computer: &str,
        link: Option<(u64, &Conn)>,
    ) {
        let Some((binding, Conn::Paired { link, .. })) = link else {
            Shown::apply(&mut data.flow_restore, |reviews| {
                reviews.update(Some(computer), |entry| {
                    entry.catalog = None;
                    entry.attach(None);
                })
            });
            return;
        };
        let entry = Shown::quiet(&mut data.flow_restore)
            .there
            .entry(computer.to_owned())
            .or_default();
        if entry
            .catalog
            .as_ref()
            .is_some_and(|held| held.binding == binding)
        {
            return;
        }
        let token = Arc::new(());
        let running = link.automation_restore_catalog().map(|mut watch| {
            let (out, computer, token) = (self.out.clone(), computer.to_owned(), token.clone());
            self.runtime
                .spawn(async move {
                    loop {
                        let view = watch.next().await;
                        let (computer, token) = (computer.clone(), token.clone());
                        if !out.change(move |data| {
                            Shown::apply(&mut data.flow_restore, |reviews| {
                                reviews.update(Some(&computer), |entry| {
                                    if entry
                                        .catalog
                                        .as_ref()
                                        .is_some_and(|held| Arc::ptr_eq(&held.token, &token))
                                    {
                                        let [status, resume] = CatalogOp::automation_restore();
                                        entry.attach(view.map(|view| Endpoint {
                                            route: Route::Paired {
                                                binding,
                                                generation: view.generation(),
                                            },
                                            offered: Offered {
                                                status: view.offers(status),
                                                resume: view.offers(resume),
                                            },
                                            transport: Transport::Paired(view),
                                        }));
                                    }
                                })
                            });
                        }) {
                            break;
                        }
                    }
                })
                .abort_handle()
        });
        Shown::apply(&mut data.flow_restore, |reviews| {
            reviews.update(Some(computer), |entry| {
                entry.attach(None);
                entry.catalog = Some(CatalogWatch {
                    binding,
                    token,
                    running,
                });
            })
        });
    }

    fn restore_demand(
        &self,
        data: &mut Data,
        computer: Option<&str>,
        shown: bool,
        update: impl FnOnce(&mut Entry),
    ) -> bool {
        Shown::apply(&mut data.flow_restore, |reviews| {
            reviews.update(computer, |entry| {
                if !shown {
                    entry.set_open(false);
                }
                update(entry);
                if shown {
                    entry.set_open(true);
                }
                if entry.open && entry.flight.is_none() && std::mem::take(&mut entry.dirty) {
                    entry.event(Event::Refresh);
                }
            })
        });
        self.send_restore_reads(data, computer);
        Shown::quiet(&mut data.flow_restore)
            .entry_mut(computer)
            .is_some_and(|entry| std::mem::take(&mut entry.reread_rows))
    }

    fn send_restore_reads(&self, data: &mut Data, computer: Option<&str>) {
        let Some(entry) = Shown::quiet(&mut data.flow_restore).entry_mut(computer) else {
            return;
        };
        let Some(on) = entry.endpoint.clone() else {
            return;
        };
        for order in std::mem::take(&mut entry.pending) {
            // Only a gate-authorized press can send a change, never this read queue.
            assert!(!order.needs_resume_check());
            self.send_restore(computer, on.clone(), order, CancelWrite::default());
        }
    }

    fn send_restore(
        &self,
        computer: Option<&str>,
        on: Endpoint,
        order: Order,
        cancel: CancelWrite,
    ) {
        let computer = computer.map(str::to_owned);
        let out = self.out.clone();
        let route = on.route;
        self.runtime.spawn(async move {
            let number = order.number;
            let end = on.send(order, cancel).await;
            out.change(move |data| {
                Shown::apply(&mut data.flow_restore, |reviews| {
                    reviews.update(computer.as_deref(), |entry| {
                        entry.take_answer(route, number, end);
                    })
                });
            });
        });
    }
}

impl Endpoint {
    async fn send(self, order: Order, cancel: CancelWrite) -> End {
        let change = order.needs_resume_check();
        let (op, catalog) = if change {
            (
                Op::BasalFlowRestoreResume,
                CatalogOp::automation_restore()[1],
            )
        } else {
            (
                Op::BasalFlowRestoreStatus,
                CatalogOp::automation_restore()[0],
            )
        };
        debug_assert_eq!(order.operation, op.name());
        let result = match self.transport {
            Transport::Here(call) => {
                call.restore(self.route.binding(), op, order.params, &cancel)
                    .await
            }
            Transport::Paired(view) => {
                let body = wire::request(op, &order.params).2;
                let timeout = wire::call_options().timeout;
                if change {
                    view.change(
                        catalog,
                        &CatalogOp::automation_restore(),
                        body,
                        timeout,
                        &cancel,
                    )
                    .await
                } else {
                    view.call(catalog, body, timeout).await
                }
                .map_err(CallError::from)
            }
        };
        restore::answer(result)
    }

    fn current(&self, data: &Data, computer: Option<&str>) -> bool {
        match (&self.transport, computer) {
            (Transport::Here(call), None) => {
                self.route == Route::Here(call.read_from(data))
                    && call.epoch() == self.route.binding()
                    && Shown::peek(&data.flow_restore).advertised
                        == Some((self.route.binding(), self.offered))
            }
            (Transport::Paired(view), Some(computer)) => {
                data.computer_bindings
                    .get(computer)
                    .is_some_and(|binding| binding.number == self.route.binding())
                    && view.recheck(&CatalogOp::automation_restore()).is_ok()
            }
            _ => false,
        }
    }
}

pub(crate) fn choose(
    s: &mut App,
    computer: Option<&str>,
    route: Route,
    key: Key,
    choice: Choice,
    control: &str,
    tx: &rune::Tx,
) {
    if s.data
        .flow_sources(&s.data.flows.scope, None)
        .of(computer)
        .is_none()
    {
        return;
    }
    let Some(entry) = Shown::peek(&s.data.flow_restore).entry(computer) else {
        return;
    };
    let Some(on) = entry
        .endpoint
        .as_ref()
        .filter(|on| on.route == route && on.current(&s.data, computer))
        .cloned()
    else {
        return;
    };
    if entry.dirty
        || !on.offered.resume
        || !matches!(&entry.review.page().status, Status::Pending(card) if card.key == key && card.can_press)
    {
        return;
    }
    if !s.allows(
        control,
        &restore::operation(computer, route.gate_identity(), &key, choice),
        tx,
    ) {
        return;
    }
    let Some(live) = &*s.live else {
        return;
    };
    let mut work = None;
    Shown::apply(&mut s.data.flow_restore, |reviews| {
        reviews.update(computer, |entry| {
            entry.event(Event::Choose { key, choice });
            if let Some(order) = entry
                .pending
                .pop()
                .filter(|order| entry.review.may_dispatch(order.number))
            {
                let cancel = CancelWrite::default();
                entry.change = Some(cancel.clone());
                work = Some((order, cancel));
            }
        })
    });
    if let Some((order, cancel)) = work {
        live.send_restore(computer, on, order, cancel);
    }
}

pub(crate) fn inspect(s: &mut App, computer: Option<&str>, event: Event) {
    let mut reading = false;
    Shown::apply(&mut s.data.flow_restore, |reviews| {
        reviews.update(computer, |entry| {
            if entry.open {
                entry.event(event);
                reading = !entry.pending.is_empty();
            }
        })
    });
    if reading {
        s.wake_for_poll();
    }
}

pub(crate) fn more_reminders(s: &mut App, computer: Option<&str>, key: &Key, next: usize) {
    let Some((review, _)) = Shown::peek(&s.data.flow_restore).review(computer) else {
        return;
    };
    let Status::Pending(card) = &review.page().status else {
        return;
    };
    if &card.key != key {
        return;
    }
    let event = match &card.detail {
        Some(restore::Detail::Reminders(rows)) if rows.next_offset == Some(next) => {
            Event::NextReminders(key.clone())
        }
        None | Some(restore::Detail::CanGoOn) if next == 0 => Event::OpenReminders(key.clone()),
        _ => return,
    };
    inspect(s, computer, event);
}

/// A disconnected picture runs the same reader and machine, without a transport.
pub(crate) fn scene(
    data: &mut Data,
    computer: Option<&str>,
    status: serde_json::Value,
    reminders: Option<serde_json::Value>,
    changed: bool,
) -> Key {
    let held = Shown::quiet(&mut data.flow_restore);
    if let Some(computer) = computer {
        held.there.entry(computer.into()).or_default();
    }
    let entry = held.entry_mut(computer).expect("scene review");
    let apply = |entry: &mut Entry, event, value: &serde_json::Value| {
        entry.event(event);
        let order = entry.pending.pop().expect("scene status order");
        entry.flight = None;
        entry.event(Event::Answer {
            number: order.number,
            end: End::Answer(value.to_string().into_bytes()),
        });
    };
    entry.event(Event::Connected(Offered {
        status: true,
        resume: true,
    }));
    entry.open = true;
    let mut before = status.clone();
    if changed {
        before["restore"]["review_id"] = "earlier-review".into();
    }
    apply(entry, Event::Open, &before);
    if changed {
        apply(entry, Event::Refresh, &status);
    }
    let Status::Pending(card) = &entry.review.page().status else {
        panic!("scene review status");
    };
    let key = card.key.clone();
    if let Some(reminders) = reminders {
        apply(entry, Event::OpenReminders(key.clone()), &reminders);
    }
    key
}

#[cfg(test)]
tests_in! { source: mod tests; }
