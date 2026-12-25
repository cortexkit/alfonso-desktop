//! This computer's side of pairing a phone or app, or this app, with several
//! of its computers in one step: Callosum's batch open, the watch of the
//! batch's states, and its cancel.
//!
//! Nothing here decides whether a request may go out. The callers in
//! `panes/computers/one_step.rs` call [`send`] only after the input gate
//! allowed exactly that press, once. A request is never sent again on its
//! own; the watch is a read and may be opened again.

use alfonso_core::wire::remote_pairing_batch::{self as batch, Failure, Reply, Snapshot, Write};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::state::App;

/// The watch of the batch under way, and whether one is due.
#[derive(Default)]
pub(crate) struct Watch {
    due: bool,
    task: Option<AbortHandle>,
}

impl Watch {
    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// Forgets the batch and stops following it. Nothing is sent: a batch still
/// under way goes on without this app.
pub(crate) fn put_away(data: &mut Data) {
    data.one_step_watch.stop();
    data.one_step_watch.due = false;
    data.one_step.put_away();
}

/// Reads the batch's state again, from this computer only.
pub(crate) fn check_again(data: &mut Data) {
    if data.one_step.batch_id().is_some() && !data.one_step.watching() {
        data.one_step_watch.due = true;
    }
}

/// Opens the watch once one is due.
pub(crate) fn poll(s: &mut App) -> bool {
    if !s.data.one_step_watch.due {
        return false;
    }
    s.data.one_step_watch.due = false;
    watch(s);
    true
}

/// Sends an open or a cancel the gate allowed. An open is refused here while
/// another batch this app opened is under way.
pub(crate) fn send(s: &mut App, write: Write) {
    let started = match &write {
        Write::Cancel { .. } => true,
        _ => s.data.one_step.begin_open(write.clone()),
    };
    if !started {
        alfonso_core::log_line!("computers: a batch is already under way; nothing sent");
        return;
    }
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        use super::computer_actions::{recorded, reply, request};
        if let Some(result) = recorded(batch::send_using(&write, async |op, params, options| {
            reply(transport(op, request(op, &params), Some(options.timeout))).await
        })) {
            finish(&mut s.data, &write, result);
        }
        return;
    }
    if let Some(live) = &*s.live
        && live.send_batch_write(write.clone())
    {
        return;
    }
    finish(&mut s.data, &write, Err(Failure::Unavailable));
}

fn finish(data: &mut Data, write: &Write, result: Result<Reply, Failure>) {
    match &result {
        Ok(reply) => {
            alfonso_core::log_line!("computers: batch {:?} answered: {reply:?}", write.op())
        }
        Err(failure) => {
            alfonso_core::log_line!("computers: batch {:?} failed: {failure:?}", write.op())
        }
    }
    match write {
        Write::Cancel { .. } => data.one_step.finish_cancel(write, result),
        _ => {
            if data.one_step.finish_open(write, result) {
                data.one_step_watch.due = true;
            }
        }
    }
}

fn apply(data: &mut Data, generation: u64, snapshot: Snapshot) {
    data.one_step.apply(generation, snapshot);
}

fn watch(s: &mut App) {
    s.data.one_step_watch.stop();
    let Some((generation, batch_id)) = s.data.one_step.begin_watch() else {
        return;
    };
    #[cfg(test)]
    if let Some(transport) = s.computer_subscription.as_mut() {
        use super::computer_actions::{TestSubscription, recorded, request};
        let (tx, mut rx) = mpsc::unbounded_channel();
        let result = recorded(batch::watch_using(
            &batch_id,
            tx,
            |op, params| std::future::ready(transport(request(op, &params))),
            async |sub: &mut TestSubscription| match sub.notices.pop_front() {
                None if !sub.ends => std::future::pending().await,
                next => next,
            },
            async |_| Ok(()),
        ));
        while let Ok(snapshot) = rx.try_recv() {
            apply(&mut s.data, generation, snapshot);
        }
        if let Some(result) = result {
            s.data.one_step.finish_watch(generation, result);
        }
        return;
    }
    match s
        .live
        .as_ref()
        .and_then(|live| live.watch_batch(generation, batch_id))
    {
        Some(task) => s.data.one_step_watch.task = Some(task),
        None => s
            .data
            .one_step
            .finish_watch(generation, Err(Failure::Unavailable)),
    }
}

impl Live {
    fn send_batch_write(&self, write: Write) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let sent = write.clone();
        let call = self
            .runtime
            .spawn(async move { batch::send(&consumer, &sent).await });
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = call.await.unwrap_or(Err(Failure::OutcomeUnknown));
            out.change(move |data| finish(data, &write, result));
        });
        true
    }

    fn watch_batch(&self, generation: u64, batch_id: String) -> Option<AbortHandle> {
        let consumer = self.consumer.get().cloned()?;
        let out = self.out.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = self
            .runtime
            .spawn(async move { batch::watch(&consumer, &batch_id, tx).await });
        let abort = task.abort_handle();
        self.runtime.spawn(async move {
            while let Some(snapshot) = rx.recv().await {
                if !out.change(move |data| apply(data, generation, snapshot)) {
                    break;
                }
            }
            drop(rx);
            let result = task.await.unwrap_or(Err(Failure::Unavailable));
            if let Err(failure) = &result {
                alfonso_core::log_line!("computers: updates on the batch stopped: {failure:?}");
            }
            out.change(move |data| data.one_step.finish_watch(generation, result));
        });
        Some(abort)
    }
}
