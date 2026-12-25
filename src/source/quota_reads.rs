//! Follow quota readings as soon as the window connects, even if Usage is
//! not open. Core owns when to read, and when to retry or use timed reads.

use std::sync::Arc;

use alfonso_core::wire::quota::{self, Event};
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc;

use super::{Data, Out};
use crate::shown::Shown;

pub(super) fn follow(consumer: Arc<SubcConsumer>, out: &Out) {
    follow_with(out, |tx| {
        tokio::spawn(quota::follower(consumer, tx));
    });
}

fn follow_with(out: &Out, start: impl FnOnce(mpsc::UnboundedSender<Event>)) {
    let (tx, rx) = mpsc::unbounded_channel();
    start(tx);
    out.forward(rx, Data::apply_quota);
}

impl Data {
    pub(crate) fn apply_quota(&mut self, event: Event) {
        Shown::apply(&mut self.quotas, |held| held.apply(event));
    }
}

#[cfg(test)]
mod tests {
    use alfonso_core::wire::{Link, quota::QuotaState};

    use super::*;

    #[tokio::test]
    async fn one_quota_follower_per_connection_forwards_reads_and_failures_to_the_store() {
        let mut started = 0;
        let (send, receive) = std::sync::mpsc::channel();
        let (woke, mut wakes) = mpsc::unbounded_channel();
        let out = Out {
            send,
            waker: Arc::new(move || {
                let _ = woke.send(());
            }),
        };
        let mut data = Data::new(Link::Connected {
            modules: 1,
            ready: 1,
        });
        follow_with(&out, |tx| {
            started += 1;
            let bytes = include_bytes!("../../fixtures/quota-wire-v1/usage-get.json");
            tx.send(Event::Read(quota::reply(bytes).unwrap())).unwrap();
            tx.send(Event::Failed("test refusal".into())).unwrap();
        });
        // Both messages must come through the same follower, in order.
        tokio::time::timeout(std::time::Duration::from_secs(2), wakes.recv())
            .await
            .unwrap();
        (receive.try_recv().unwrap().apply)(&mut data, 0);
        assert_eq!(data.quotas.state, QuotaState::Live);
        assert_eq!(data.quotas.entries.len(), 6);
        tokio::time::timeout(std::time::Duration::from_secs(2), wakes.recv())
            .await
            .unwrap();
        (receive.try_recv().unwrap().apply)(&mut data, 0);
        assert_eq!(data.quotas.state, QuotaState::Behind("test refusal".into()));
        assert_eq!(data.quotas.entries.len(), 6);
        assert_eq!(started, 1);
    }
}
