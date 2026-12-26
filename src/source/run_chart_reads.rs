//! Follows the run charts the windows have open, one read for each dialog. The
//! subscription and its arrival queue belong to that opening, not to the run's
//! reusable id, so two windows can show two runs, or one run twice.

use std::sync::Arc;

use alfonso_core::wire::graph::{self, Graph, LIVE_EVERY, Runs};
use alfonso_core::wire::{
    Op, SnapshotEvent, SnapshotWatch, conn::watch_snapshot_params, describe_core, renew_snapshot,
};
use rune::Tx;
use tokio::task::JoinHandle;

use super::{Conn, Data, Live};
use crate::shown::Shown;

/// Names one opening of a chart. Its dialog and its read both hold it.
#[derive(Clone, Default)]
pub(crate) struct Opening(Arc<()>);

impl PartialEq for Opening {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The reads of the charts open in all windows. A chart's read begins as its
/// dialog opens and lasts while some window holds that dialog, also under
/// another one ([`crate::state::App::settle_run_charts`]).
#[derive(Default)]
pub(crate) struct Charts(Vec<Read>);

impl Charts {
    /// Begins the read of run `id`, for the dialog about to open on it.
    pub(crate) fn begin(&mut self, id: &str) -> Opening {
        let read = Read::new(id);
        let opening = read.opening.clone();
        self.0.push(read);
        opening
    }

    pub(crate) fn get(&self, opening: &Opening) -> Option<&Read> {
        self.0.iter().find(|read| read.opening == *opening)
    }

    pub(crate) fn get_mut(&mut self, opening: &Opening) -> Option<&mut Read> {
        self.0.iter_mut().find(|read| read.opening == *opening)
    }

    /// The openings read for, oldest first.
    pub(crate) fn openings(&self) -> impl Iterator<Item = &Opening> {
        self.0.iter().map(|read| &read.opening)
    }

    /// Ends every read whose opening isn't among `open`.
    pub(crate) fn keep(&mut self, open: &[Opening]) {
        self.0.retain(|read| open.contains(&read.opening));
    }

    /// The read of the chart opened first, for a test that opens one.
    #[cfg(test)]
    pub(crate) fn first(&self) -> Option<&Read> {
        self.0.first()
    }

    #[cfg(test)]
    pub(crate) fn first_mut(&mut self) -> Option<&mut Read> {
        self.0.first_mut()
    }
}

pub(crate) struct Read {
    pub runs: Runs,
    opening: Opening,
    watch: SnapshotWatch<Graph>,
    subscription: Option<Subscription>,
}

struct Subscription(JoinHandle<()>);

impl Drop for Subscription {
    fn drop(&mut self) {
        // Dropping the task drops the stream, even when it is quiet or waiting to reconnect.
        self.0.abort();
    }
}

impl Read {
    fn new(id: &str) -> Self {
        Self {
            runs: Runs::showing(id),
            opening: Opening::default(),
            watch: SnapshotWatch::default(),
            subscription: None,
        }
    }

    /// Whether nothing has to be asked or followed for it now.
    fn rests(&self) -> bool {
        !self.watch.needs_receiver()
            && !self.watch.needs_start()
            && ((self.watch.live() && self.runs.read.is_some()) || !self.runs.due())
    }

    fn accept(&mut self, event: SnapshotEvent<Graph>) -> Option<String> {
        self.watch.status(&event);
        let hint = match &event {
            SnapshotEvent::Hint(_, digest) if self.watch.read_hint(digest) => Some(digest.clone()),
            _ => None,
        };
        let id = self.runs.picked.clone().expect("the dialog names a run");
        self.runs.apply_event(&id, event);
        hint
    }

    #[cfg(test)]
    pub(crate) fn notice(&mut self, graph: Graph) {
        self.accept(SnapshotEvent::Notice(graph, Vec::new()));
    }

    #[cfg(test)]
    pub(crate) fn hold_test_subscription(&mut self, task: JoinHandle<()>) {
        self.subscription = Some(Subscription(task));
    }
}

impl Live {
    pub(crate) fn read_run_charts(&self, data: &mut Data, tx: &mut Tx) {
        // A run comes from this computer's ledger, and its chart from this
        // computer's Prefrontal.
        let Some(conn) = self.here_conn() else {
            return;
        };
        for at in 0..Shown::peek(&data.run_charts).0.len() {
            if !Shown::peek(&data.run_charts).0[at].rests() {
                self.read_run_chart(&mut data.run_charts.0[at], &conn, tx);
            }
        }
    }

    fn read_run_chart(&self, read: &mut Read, conn: &Conn, tx: &mut Tx) {
        let id = read.runs.picked.clone().expect("the dialog names a run");
        if let Some(mut incoming) = read.watch.receiver() {
            let out = self.out.clone();
            let opening = read.opening.clone();
            let runtime = self.runtime.handle().clone();
            let (conn, id) = (conn.clone(), id.clone());
            self.runtime.spawn(async move {
                while let Some(event) = incoming.recv().await {
                    let (opening, conn, id, runtime) =
                        (opening.clone(), conn.clone(), id.clone(), runtime.clone());
                    if !out.change(move |data| {
                        // What still comes for a chart that closed is no
                        // change to the others.
                        if Shown::peek(&data.run_charts).get(&opening).is_none() {
                            return;
                        }
                        let Some(read) = data.run_charts.get_mut(&opening) else {
                            return;
                        };
                        if let Some(digest) = read.accept(event) {
                            let arrival = read.watch.sender();
                            runtime.spawn(async move {
                                let result = graph::fetch(&conn, id).await;
                                let _ = arrival.send(SnapshotEvent::HintRead(
                                    Op::CoreWorkGraphWatch,
                                    digest,
                                    result,
                                ));
                            });
                        }
                    }) {
                        break;
                    }
                }
            });
        }
        if let Some(wanted) = read.watch.start() {
            read.watch.want();
            let follow = watch_snapshot_params(
                conn.clone(),
                Op::CoreWorkGraphWatch,
                graph::watch_params(&id),
                wanted.clone(),
                read.watch.sender(),
                graph::decode_graph,
                |error| describe_core(error, "the run chart", true),
            );
            read.subscription = Some(Subscription(self.runtime.spawn(async move {
                // A quiet stream still belongs to the dialog. Renew off the window thread
                // without asking the window to draw a frame.
                tokio::select! {
                    () = follow => {},
                    () = async {
                        loop {
                            tokio::time::sleep(LIVE_EVERY).await;
                            renew_snapshot(&wanted);
                        }
                    } => {},
                }
            })));
        }
        if read.watch.live() && read.runs.read.is_some() {
            return;
        }
        if let Some(id) = read.runs.start_read() {
            let arrival = read.watch.sender();
            let conn = conn.clone();
            self.runtime.spawn(async move {
                let result = graph::fetch(&conn, id).await;
                let _ = arrival.send(SnapshotEvent::Read(result));
            });
            // The watch normally supplies further changes; wake only for a fallback read.
            tx.wake_after(LIVE_EVERY);
        }
    }
}
