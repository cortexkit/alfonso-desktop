//! Runs approver-list calls on the local connection. A press never enters a
//! queue to be sent again after a dropped connection or a lost answer.

use std::sync::Arc;

use alfonso_core::panes::computers::approvers::Press;
use alfonso_core::wire::approvers as wire;
use alfonso_core::wire::conn::SubcConsumer;
use rune::Tx;

use super::{Data, Live};
use crate::{shown::Shown, state::App};

pub(super) fn offer(data: &mut Data, epoch: Option<u64>) {
    Shown::apply(&mut data.approvers, |held| held.offer(epoch));
}

pub(crate) fn request(s: &mut App) {
    refresh(&mut s.data);
}

pub(super) fn refresh(data: &mut Data) {
    Shown::quiet(&mut data.approvers).request_read();
}

pub(crate) fn poll(s: &mut App, visible: bool) {
    let Some(epoch) = Shown::peek(&s.data.approvers).read_due(visible) else {
        return;
    };
    let Some((live, consumer)) = connection(s, epoch) else {
        return;
    };
    let out = live.out.clone();
    let runtime = live.runtime.handle().clone();
    let serial = if s.data.approvers.can_check_again() {
        s.data.approvers.reading()
    } else {
        Shown::quiet(&mut s.data.approvers).reading()
    };
    runtime.spawn(async move {
        let reply = wire::read(&consumer).await;
        if consumer.current_epoch() == epoch {
            out.change(move |data| {
                Shown::apply(&mut data.approvers, |held| held.read(epoch, serial, reply));
            });
        }
    });
}

pub(crate) fn decide(s: &mut App, control: &str, press: &Press, tx: &Tx) {
    if !Shown::peek(&s.data.approvers).permits(press) || !s.allows(control, &press.operation(), tx)
    {
        return;
    }
    let epoch = press.epoch;
    let Some((live, consumer)) = connection(s, epoch) else {
        return;
    };
    let out = live.out.clone();
    let runtime = live.runtime.handle().clone();
    let press = press.clone();
    s.data.approvers.deciding(press.clone());
    runtime.spawn(async move {
        if consumer.current_epoch() != epoch {
            return;
        }
        let reply = wire::decide(&consumer, &press.decision).await;
        if consumer.current_epoch() == epoch {
            out.change(move |data| {
                Shown::apply(&mut data.approvers, |held| held.decided(&press, reply));
            });
        }
    });
}

fn connection(s: &App, epoch: u64) -> Option<(&Live, Arc<SubcConsumer>)> {
    if s.sample()
        || s.run().looks_only()
        || s.data.sign_ins_transport_epoch != Some(epoch)
        || !s.data.link.is_connected()
    {
        return None;
    }
    let live = s.live.as_ref()?;
    let consumer = live.consumer.get()?;
    (consumer.current_epoch() == epoch).then(|| (live, Arc::clone(consumer)))
}
