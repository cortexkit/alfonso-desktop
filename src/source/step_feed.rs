//! A chart feed belongs to the computer whose Tracker was listed. Detailed
//! reads have separate demand, so a chart never opens one for every chat.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::steps::{self, Event, Steps, current::Version, history::Session};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::shown::Shown;

pub(super) type Selection = BTreeSet<String>;
pub(super) type Detail = BTreeMap<String, (Session, bool)>;

#[derive(Default)]
pub(super) struct Local {
    pub(super) offer: Option<(u64, Option<Version>)>,
    offered: Option<(u64, Option<Version>)>,
    chart: Option<Chart>,
    details: Details,
    pub(super) logs: Detail,
}

impl Local {
    pub(super) fn refuse_v2(&self) {
        if let Some(chart) = &self.chart {
            chart.refuse_v2();
        }
    }
}

pub(super) struct Chart {
    task: AbortHandle,
    id: Arc<()>,
    wanted: watch::Sender<Wanted>,
    refused: watch::Sender<u64>,
}

impl Drop for Chart {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) sessions: Selection,
    /// An older paired computer starts its feed only while a Cache pane needs it.
    pub(super) legacy: bool,
}

impl Chart {
    pub(super) fn refuse_v2(&self) {
        self.refused.send_modify(|count| *count += 1);
    }

    pub(super) fn want(&self, wanted: Wanted) {
        self.wanted.send_if_modified(|held| {
            if *held == wanted {
                return false;
            }
            *held = wanted;
            true
        });
    }
}

pub(super) fn local(live: &Live, data: &mut Data, mut wanted: Wanted, mut details: Detail) {
    let Some(conn) = live.here_conn() else {
        return;
    };
    let local = &mut data.step_feed;
    wanted.legacy = true;
    let keeps_old = local.offered.is_some_and(|(_, compact)| compact.is_none())
        && local.offer.is_none_or(|(_, compact)| compact.is_none());
    if local.offer != local.offered && !keeps_old {
        local.chart = None;
        local.offered = local.offer;
        if let Some((_, compact)) = local.offer {
            local.chart = Some(live.chart(
                conn.clone(),
                wanted.clone(),
                Offer::Local(compact),
                |data, id, event| {
                    if (data.step_feed.offered == data.step_feed.offer
                        || data
                            .step_feed
                            .offered
                            .is_some_and(|(_, compact)| compact.is_none())
                            && data
                                .step_feed
                                .offer
                                .is_none_or(|(_, compact)| compact.is_none()))
                        && data
                            .step_feed
                            .chart
                            .as_ref()
                            .is_some_and(|job| Arc::ptr_eq(&job.id, id))
                    {
                        data.receive_step(event);
                    }
                },
            ));
        }
    }
    if let Some(chart) = &local.chart {
        chart.want(wanted);
    }
    if local
        .offer
        .is_some_and(|(_, version)| version == Some(Version::V2))
    {
        details.clear();
    }
    for (id, log) in &local.logs {
        details.entry(id.clone()).or_insert_with(|| log.clone());
    }
    if !data.steps.is_compact()
        && (local.offer.is_none_or(|(_, compact)| compact.is_none())
            || data.steps.offered_compact() == Some(false))
    {
        details.clear();
    }
    local.details.sync(
        live,
        conn,
        &mut data.steps,
        details,
        |data, id, session, event| {
            if data.step_feed.details.current(&session, id) {
                Shown::apply(&mut data.steps, |held| held.receive_scope(session, event));
            }
        },
    );
}

pub(super) enum Offer {
    Local(Option<Version>),
    Paired {
        link: Arc<dyn PairedLink>,
        chart_held: bool,
    },
}

impl Live {
    pub(super) fn chart(
        &self,
        conn: Conn,
        wanted: Wanted,
        offer: Offer,
        deliver: impl Fn(&mut Data, &Arc<()>, Event) + Send + Sync + 'static,
    ) -> Chart {
        let id = Arc::new(());
        let (wanted, read) = watch::channel(wanted);
        let (refused, refused_read) = watch::channel(0);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = self
            .runtime
            .spawn(follow(conn, offer, read, refused_read, tx))
            .abort_handle();
        let (out, serial, deliver) = (self.out.clone(), id.clone(), Arc::new(deliver));
        self.runtime.spawn(async move {
            while let Some(event) = rx.recv().await {
                let (serial, deliver) = (serial.clone(), deliver.clone());
                if !out.change(move |data| deliver(data, &serial, event)) {
                    break;
                }
            }
        });
        Chart {
            task,
            id,
            wanted,
            refused,
        }
    }
}

async fn catalog(
    watch: &mut Option<Box<dyn alfonso_core::wire::conn::details_catalog::PairedCatalogWatch>>,
) -> Option<Option<Version>> {
    match watch {
        Some(watch) => watch.next().await.map(|catalog| {
            let summary = steps::current::paired_operation();
            catalog.offers(summary).then(|| {
                if catalog.provides(summary.module, Version::V2.capability()) {
                    Version::V2
                } else {
                    Version::V1
                }
            })
        }),
        None => std::future::pending().await,
    }
}

async fn follow(
    conn: Conn,
    offer: Offer,
    mut wanted: watch::Receiver<Wanted>,
    mut refused: watch::Receiver<u64>,
    tx: mpsc::UnboundedSender<Event>,
) {
    let (mut offer, mut peer, mut chart_held) = match offer {
        Offer::Local(compact) => (Some(compact), None, false),
        Offer::Paired { link, chart_held } => {
            let peer = link.steps_catalog();
            (peer.is_none().then_some(None), peer, chart_held)
        }
    };
    let mut fell_back = false;
    loop {
        chart_held |= offer.flatten().is_some();
        let (sessions, read) = watch::channel(wanted.borrow_and_update().sessions.clone());
        // A downgrade still owes a replacement to the cards already on screen.
        let needs_full =
            |wanted: &Wanted| wanted.legacy || chart_held && !wanted.sessions.is_empty();
        let legacy = needs_full(&wanted.borrow());
        let mode = if fell_back { Some(None) } else { offer };
        let running = async {
            if let Some(compact) = mode
                && tx.send(Event::Strategy(compact)).is_err()
            {
                return;
            }
            match mode {
                Some(Some(version)) => {
                    steps::current::follow(conn.clone(), version, read, tx.clone()).await
                }
                Some(None) if legacy && tx.send(Event::Restart).is_ok() => {
                    steps::follower(conn.clone(), tx.clone()).await;
                }
                _ => {}
            }
            std::future::pending::<()>().await;
        };
        tokio::pin!(running);
        loop {
            tokio::select! {
                biased;
                next = catalog(&mut peer) => {
                    if next != offer { offer = next; fell_back = false; break; }
                }
                changed = refused.changed() => {
                    if changed.is_err() { return; }
                    drop(refused.borrow_and_update());
                    if mode == Some(Some(Version::V2)) {
                        fell_back = true;
                        alfonso_core::log_line!("cache chart: compact history refused on {}; using full steps", conn.paired_fingerprint().unwrap_or("this computer"));
                        break;
                    }
                }
                changed = wanted.changed() => {
                    if changed.is_err() { return; }
                    let wanted = wanted.borrow_and_update();
                    if mode == Some(None) && legacy != needs_full(&wanted) { break; }
                    sessions.send_if_modified(|held| {
                        if *held == wanted.sessions { return false; }
                        held.clone_from(&wanted.sessions);
                        true
                    });
                }
                () = &mut running => unreachable!(),
                () = tx.closed() => return,
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Details(BTreeMap<String, DetailJob>);

struct DetailJob {
    session: (Session, bool),
    id: Arc<()>,
    task: AbortHandle,
}

impl Drop for DetailJob {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Details {
    pub(super) fn current(&self, session: &str, id: &Arc<()>) -> bool {
        self.0
            .get(session)
            .is_some_and(|job| Arc::ptr_eq(&job.id, id))
    }

    pub(super) fn sync(
        &mut self,
        live: &Live,
        conn: Conn,
        steps: &mut Shown<Steps>,
        wanted: Detail,
        deliver: impl Fn(&mut Data, &Arc<()>, String, Event) + Send + Sync + 'static,
    ) {
        Shown::apply(steps, |held| {
            self.follow(live, &conn, held, wanted, deliver)
        });
    }

    pub(super) fn follow(
        &mut self,
        live: &Live,
        conn: &Conn,
        steps: &mut Steps,
        wanted: Detail,
        deliver: impl Fn(&mut Data, &Arc<()>, String, Event) + Send + Sync + 'static,
    ) -> bool {
        self.0
            .retain(|id, job| wanted.get(id) == Some(&job.session));
        let mut changed = steps.retain_scopes(|id| wanted.contains_key(id));
        let deliver = Arc::new(deliver);
        for (session, scope @ (_, cache)) in wanted {
            changed |= steps.want_scope(session.clone(), cache);
            self.0.entry(session.clone()).or_insert_with(|| {
                let id = Arc::new(());
                let serial = id.clone();
                let (tx, mut rx) = mpsc::unbounded_channel();
                let (route, target) = (conn.clone(), scope.0.clone());
                let task = live
                    .runtime
                    .spawn(async move {
                        if cache {
                            steps::follow_cache(route, target, tx).await;
                        } else {
                            steps::follow_session(route, target, tx).await;
                        }
                    })
                    .abort_handle();
                let (out, deliver) = (live.out.clone(), deliver.clone());
                live.runtime.spawn(async move {
                    while let Some(event) = rx.recv().await {
                        let (session, serial, deliver) =
                            (session.clone(), serial.clone(), deliver.clone());
                        if !out.change(move |data| deliver(data, &serial, session, event)) {
                            break;
                        }
                    }
                });
                DetailJob {
                    session: scope,
                    id,
                    task,
                }
            });
        }
        changed
    }
}
