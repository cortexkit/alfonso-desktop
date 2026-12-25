//! Follows the run chart that the window has open. The subscription and its
//! arrival queue belong to that opening, not to the run's reusable id.

use std::sync::Arc;

use alfonso_core::wire::graph::{self, Graph, LIVE_EVERY, Runs};
use alfonso_core::wire::{
    Op, SnapshotEvent, SnapshotWatch, conn::watch_snapshot_params, describe_core, renew_snapshot,
};
use rune::Tx;
use tokio::task::JoinHandle;

use super::{Data, Live};

pub(crate) struct Read {
    pub runs: Runs,
    opening: Arc<()>,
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
    pub fn new(id: &str) -> Self {
        Self {
            runs: Runs::showing(id),
            opening: Arc::new(()),
            watch: SnapshotWatch::default(),
            subscription: None,
        }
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
    pub(crate) fn read_run_chart(&self, data: &mut Data, tx: &mut Tx) {
        // A run comes from this computer's ledger, and its chart from this
        // computer's Prefrontal.
        let (Some(read), Some(conn)) = (&*data.run_chart, self.here_conn()) else {
            return;
        };
        if !read.watch.needs_receiver()
            && !read.watch.needs_start()
            && ((read.watch.live() && read.runs.read.is_some()) || !read.runs.due())
        {
            return;
        }
        let read = data.run_chart.as_mut().unwrap();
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
                        if !data
                            .run_chart
                            .as_ref()
                            .is_some_and(|read| Arc::ptr_eq(&read.opening, &opening))
                        {
                            return;
                        }
                        let read = data.run_chart.as_mut().unwrap();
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
            self.runtime.spawn(async move {
                let result = graph::fetch(&conn, id).await;
                let _ = arrival.send(SnapshotEvent::Read(result));
            });
            // The watch normally supplies further changes; wake only for a fallback read.
            tx.wake_after(LIVE_EVERY);
        }
    }
}
