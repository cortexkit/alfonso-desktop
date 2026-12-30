use std::sync::Arc;
use std::time::Duration;

use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::{asks, avatars, consent, fleet, places, snapshot, steps, user_notices};
use subc_client_rs::SubcConsumer;
use tokio::sync::{mpsc, oneshot};

use super::{Data, Out};
use crate::shown::{Change, Shown, ShownBy};

pub(super) fn follow_approvals(consumer: Arc<SubcConsumer>, out: &Out) {
    let owner = Arc::downgrade(&consumer);
    let out = out.clone();
    // Nothing on this computer's list waits on the order its deliveries
    // and answers' replies arrived in, so it keeps an order of its own.
    let received = consent::Received::default();
    let (asks, settings) = tokio::sync::watch::channel(consent::Features::default());
    out.change(move |data| data.settings_cards_follow(asks));
    tokio::spawn(consent::watch_here(
        Conn::Here(consumer),
        received,
        settings,
        move |delivery, requested| {
            let owner = owner.clone();
            out.change(move |data| {
                let alive = owner.upgrade().map(|consumer| consumer.current_epoch());
                let full = delivery.is_full_list()
                    && delivery.epoch() == alive
                    && data.sign_ins_transport_epoch == alive;
                if data.approval_keys.settings.accepts_list(requested, full) {
                    data.apply_approvals_here(delivery, alive);
                }
            })
        },
    ));
}

impl Data {
    /// Takes what this computer's approval watch delivered, with `alive`
    /// the current epoch of the consumer the watch runs on, none once it is
    /// gone.
    pub(crate) fn apply_approvals_here(
        &mut self,
        delivery: consent::WatchDelivery,
        alive: Option<u64>,
    ) {
        // The local consumer and this inbox belong to the same Live. It
        // keeps that consumer across reconnects; the watch epoch must agree
        // with the reported connection for deadline retention, and for a
        // fleet card to be served over that connection's generation.
        let epoch = delivery.epoch().filter(|epoch| *epoch != 0);
        let current = epoch.is_some() && self.sign_ins_transport_epoch == epoch && alive == epoch;
        let issuer = if current {
            self.computers
                .inventory
                .as_ref()
                .and_then(|inventory| inventory.fingerprint.as_deref())
                .filter(|computer| !computer.is_empty())
        } else {
            None
        };
        let generation = epoch.filter(|_| current);
        super::settings_waiting::take_approvals(
            &mut self.settings_waiting,
            &mut self.approvals,
            |held| held.apply_watch_delivery_at(None, issuer, generation, delivery),
        );
    }
}

impl Data {
    pub(crate) fn receive_step(&mut self, event: steps::Event) {
        Shown::apply(&mut self.steps, |held| held.receive(event));
    }

    pub(super) fn publish_steps(&mut self) {
        Shown::apply(&mut self.steps, |held| held.publish().is_some());
    }

    pub(crate) fn apply_asks(&mut self, update: snapshot::Update<asks::Pending>) {
        // Even a full read identical to the last one can settle a proposal
        // whose answer finished between those reads. A delta cannot.
        let full = matches!(&update, snapshot::Update::All { .. });
        Shown::apply(&mut self.asks, |held| held.apply(update));
        if full {
            crate::panes::ask_dialog::proposal::full_listing(self, None);
        }
    }

    pub(crate) fn apply_notices(&mut self, update: snapshot::Update<user_notices::FirstPage>) {
        Shown::apply(&mut self.notices, |held| held.apply(update));
    }

    pub(crate) fn apply_fleet_identity(&mut self, update: fleet::IdentityUpdate) {
        Shown::apply(&mut self.fleet, |held| held.apply(update));
        self.want_places();
    }

    pub(crate) fn connect_genomes(&mut self, asks: mpsc::UnboundedSender<Vec<(String, String)>>) {
        // Creature drawing reads the genomes held, not the sender asking for
        // ones that are still missing.
        Shown::quiet(&mut self.genomes).connect(asks);
    }

    pub(crate) fn apply_genomes(
        &mut self,
        asked: Vec<(String, String)>,
        rows: Option<Vec<avatars::StoredGenome>>,
    ) {
        Shown::apply(&mut self.genomes, |held| held.apply(asked, rows));
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn apply_approval(&mut self, update: consent::Update) {
        // The ask dialog checks the watch observation after the inbox is
        // drained. That can finish a recheck without rebuilding the page
        // underneath it for an approval card that stayed the same.
        super::settings_waiting::take_approvals(
            &mut self.settings_waiting,
            &mut self.approvals,
            |held| held.apply(update),
        );
    }

    pub(super) fn want_places(&mut self) {
        // The rail, Alfonso card and chat use the last known places. None
        // reads which places have been requested or are due another read.
        ShownBy::quiet(&mut self.places).want(&self.fleet, &self.residences);
    }

    pub(crate) fn refresh_holder(&mut self, agent: &str) {
        ShownBy::quiet(&mut self.places).refresh(&self.residences, agent);
    }

    pub(crate) fn apply_places(
        &mut self,
        asked: Vec<(String, String)>,
        rows: Option<Vec<alfonso_core::model::Place>>,
    ) -> bool {
        let mut read_again = false;
        let mut archive_changed = false;
        ShownBy::apply(&mut self.places, |held| {
            let (due, changed) = held.apply_observed(asked, rows);
            read_again = due;
            archive_changed = changed.iter().any(|id| {
                held.by_agent
                    .get(id)
                    .is_some_and(|place| place.is_archived())
            });
            Change::Keys(changed)
        });
        if archive_changed {
            super::archive_fleet::refresh(self);
        }
        read_again
    }
}

impl Data {
    /// Takes this computer's name as Entorhinal gives it now, or none while it
    /// has none. Panes read it, so it is written only when it is another one.
    pub(super) fn name_this_computer(&mut self, name: Option<String>) {
        if *self.this_computer != name {
            *self.this_computer = name;
        }
    }
}

/// Answers the genome reads the fleet's creatures ask for, and wakes the
/// window when a read that failed may go again: with nothing else arriving,
/// nothing would ask for it.
pub(super) fn follow_genomes(consumer: Arc<SubcConsumer>, out: &Out) {
    let (want_tx, want_rx) = mpsc::unbounded_channel();
    let (genomes_tx, mut genomes_rx) = mpsc::unbounded_channel();
    tokio::spawn(avatars::answer_reads(consumer, want_rx, genomes_tx));
    out.change(move |data| data.connect_genomes(want_tx));
    let out = out.clone();
    tokio::spawn(async move {
        while let Some((asked, rows)) = genomes_rx.recv().await {
            let failed = rows.is_none();
            let (tell, wait) = oneshot::channel();
            if !out.change(move |data| {
                data.apply_genomes(asked, rows);
                let _ = tell.send(Shown::peek(&data.genomes).asks_again_in());
            }) {
                return;
            }
            if failed && let Ok(Some(wait)) = wait.await {
                let out = out.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(wait).await;
                    out.change(|_| {});
                });
            }
        }
    });
}

/// Give the computers time to confirm who holds the session before asking again.
const RETRY_PLACES_AFTER: Duration = Duration::from_secs(10);

pub(super) fn follow_places(consumer: Arc<SubcConsumer>, out: &Out) {
    let (ask_tx, ask_rx) = mpsc::unbounded_channel();
    let (answer_tx, mut answer_rx) = mpsc::unbounded_channel();
    let (changed_tx, mut changed_rx) = mpsc::unbounded_channel();

    // A notice says that something in Entorhinal's record of the computers
    // changed, which this computer's name is part of.
    let (name_tx, name_rx) = mpsc::unbounded_channel();
    let (reader, to) = (consumer.clone(), out.clone());
    tokio::spawn(places::follow_this_computer(
        move || {
            let reader = reader.clone();
            async move { places::this_computer(&reader).await }
        },
        name_rx,
        move |name| to.change(move |data| data.name_this_computer(name)),
    ));
    tokio::spawn(places::follow_changes(consumer.clone(), changed_tx));
    tokio::spawn(places::answer_reads(consumer, ask_rx, answer_tx));
    out.change(move |data| {
        // Only the driver uses the channel for requesting places.
        ShownBy::quiet(&mut data.places).connect(ask_tx);
        data.want_places();
    });
    let to = out.clone();
    tokio::spawn(async move {
        while changed_rx.recv().await.is_some() {
            let _ = name_tx.send(());
            if !to.change(|data| {
                data.where_notices = data.where_notices.wrapping_add(1);
                ShownBy::quiet(&mut data.places).read_again();
                data.want_places();
            }) {
                return;
            }
        }
    });

    let out = out.clone();
    tokio::spawn(async move {
        while let Some((asked, rows)) = answer_rx.recv().await {
            let (retry, due) = oneshot::channel();
            if !out.change(move |data| {
                // A watch notice that arrived during the read leaves a
                // follow-up due. A failure waits for the next change.
                if data.apply_places(asked, rows) {
                    data.want_places();
                }
                let _ = retry.send(ShownBy::quiet(&mut data.places).retry_due());
            }) {
                return;
            }
            if due.await == Ok(true) {
                let out = out.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(RETRY_PLACES_AFTER).await;
                    out.change(|data| {
                        ShownBy::quiet(&mut data.places).retry();
                        data.want_places();
                    });
                });
            }
        }
    });
}
