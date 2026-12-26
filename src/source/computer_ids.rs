//! Reads which machine each paired computer is, when
//! `alfonso_core::wire::computer_ids` says so, and hands it to the one place
//! that names computers ([`Data::computer_names`]). A Fonso's place names a
//! machine, so without this a computer the app itself isn't connected to has
//! no name in it.

use std::collections::BTreeSet;
use std::time::Instant;

use alfonso_core::wire::computer_ids::{self, Ids, Reads};
use rune::Tx;
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

use super::Data;
use crate::shown::{Shown, ShownBy};
use crate::state::App;

type Reply = Result<(Ids, Vec<String>), String>;

#[derive(Default)]
pub(super) struct Driver {
    reads: Reads,
    pending: Option<Receiver<Reply>>,
}

impl Data {
    /// Connected Devices said that something in its list changed.
    pub(super) fn computer_ids_changed(&mut self) {
        self.computer_id_reads.reads.changed();
    }

    /// The last good answer stays when a read fails.
    pub(crate) fn apply_computer_ids(&mut self, reply: Reply) -> bool {
        let (ids, unreadable) = match reply {
            Ok(read) => read,
            Err(reason) => {
                alfonso_core::log_line!("computers: which machine each is: {reason}");
                return false;
            }
        };
        for line in unreadable {
            alfonso_core::log_line!("computers: skipped {line}");
        }
        Shown::apply(&mut self.computers, |held| {
            let changed = held.ids.as_ref() != Some(&ids);
            if changed {
                held.ids = Some(ids);
            }
            changed
        });
        true
    }

    /// The machine ids in the Fonsos' places that nothing here translates.
    fn unknown_machines(&self) -> BTreeSet<String> {
        let machines = self.machines_with(None);
        let places = ShownBy::peek(&self.places).by_agent.values();
        places
            .flat_map(|place| {
                let away = (place.status == "held_elsewhere").then_some(&place.holder_box);
                let moving = place.moving.as_ref().map(|moving| &moving.peer);
                away.into_iter().chain(moving).flatten()
            })
            .filter(|machine| machines.id_of(machine).is_none())
            .cloned()
            .collect()
    }
}

/// Takes an answer, and asks when a read is due.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let now = Instant::now();
    if let Some(pending) = &mut s.data.computer_id_reads.pending {
        let reply = match pending.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(reply) => reply,
            Err(TryRecvError::Closed) => Err("the read did not finish".into()),
        };
        s.data.computer_id_reads.pending = None;
        let ok = s.data.apply_computer_ids(reply);
        s.data.computer_id_reads.reads.answered(ok, now);
    }
    let Some(live) = Shown::peek(&s.live) else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let link = consumer.current_epoch();
    let unknown = s.data.unknown_machines();
    let reads = &mut s.data.computer_id_reads.reads;
    let due = reads.due(link, unknown, now);
    if let Some(at) = reads.again_at() {
        tx.wake_after(at.saturating_duration_since(now));
    }
    if !due {
        return;
    }
    let (send, pending) = oneshot::channel();
    s.data.computer_id_reads.pending = Some(pending);
    let wake = live.out.waker.clone();
    live.runtime.spawn(async move {
        let reply = computer_ids::read(&consumer).await;
        if send.send(reply).is_ok() {
            wake();
        }
    });
}
