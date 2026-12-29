//! Reads the Spending Tracker's limits while the Spending page in Settings
//! or Budgets in Analytics is in sight, or Sign-ins & keys says what the calls
//! of a key do to them that nobody has said is paid how: its status and events at once, and
//! again on each notice of its watch, which stays open only while one of
//! them is in sight, and once when the status's day or month has ended.
//! The pages share one read: two in sight ask no more than one.

use std::time::{Duration, Instant};

use alfonso_core::panes::spending;
use alfonso_core::wire::spend_limits;
use tokio::sync::mpsc;

use super::{Data, Live};
use crate::shown::Shown;

pub(crate) mod media_check;

impl Live {
    /// Starts what the pages need while one is in sight; says when the
    /// next read is due. `wall` is the app's clock in milliseconds, against
    /// which the status's period resets are checked.
    pub(crate) fn read_spending(
        &self,
        data: &mut Data,
        shown: bool,
        wall: i64,
    ) -> Option<Duration> {
        data.spending.set_wanted(shown);
        if !shown {
            return None;
        }
        let consumer = self.consumer.get()?;
        if let Some(wanted) = Shown::quiet(&mut data.spending).begin_watch() {
            let (tx, rx) = mpsc::unbounded_channel();
            let out = self.out.clone();
            let link = consumer.clone();
            self.runtime.spawn(async move {
                out.forward(rx, Data::apply_spending_watch);
                spend_limits::watch(link, wanted, tx).await;
            });
        }
        let now = Instant::now();
        // The tracker sends no notice when its day ends, so a reset that
        // has passed asks for a read of its own.
        let ended = match data.spending.read.as_ref() {
            Some(Ok(read)) => spending::ended_reset(&read.status, wall),
            _ => None,
        };
        // Taking a read's bookkeeping draws nothing new; its answer does.
        let Some(after) = Shown::quiet(&mut data.spending).begin_after(now, ended) else {
            return data.spending.due_after(now, ended);
        };
        let out = self.out.clone();
        let consumer = consumer.clone();
        let epoch = consumer.current_epoch();
        self.runtime.spawn(async move {
            let answer = spend_limits::read(&consumer, after).await;
            out.change(move |data| {
                Shown::apply(&mut data.spending, |held| {
                    if consumer.current_epoch() == epoch {
                        held.take_on(epoch, answer)
                    } else {
                        // The status and its event pages may span two connections.
                        held.take(answer)
                    }
                });
            });
        });
        None
    }
}

impl Data {
    pub(crate) fn apply_spending_watch(&mut self, event: spend_limits::WatchEvent) {
        // A notice says a read is due; the page draws that read's answer.
        Shown::quiet(&mut self.spending).apply_watch(event);
    }
}
