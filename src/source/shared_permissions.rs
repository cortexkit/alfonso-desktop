//! Runs the one local request authorized by Allow them here.

use alfonso_core::panes::computers::shared_permissions::Review;
use alfonso_core::wire::shared_permissions_use as wire;
use rune::Tx;

use super::Data;
use crate::{shown::Shown, state::App};

pub(crate) fn observe(data: &mut Data) {
    let epoch = data
        .sign_ins_transport_epoch
        .filter(|epoch| *epoch != 0 && data.module_names.shared_permissions_use());
    let health = data.health.callosum_shared_permissions();
    Shown::apply(&mut data.shared_permissions, |held| {
        held.observe(epoch, health)
    });
}

pub(crate) fn send(s: &mut App, review: Review, control: &str, tx: &Tx) {
    if s.data.shared_permissions.review() != Some(review) {
        return;
    }
    #[cfg(test)]
    if s.computer_call.is_some() {
        use super::computer_actions::{recorded, reply, request};
        if !s.allows(control, &review.operation(), tx) {
            return;
        }
        s.data.shared_permissions.begin(review);
        if let Some(transport) = s.computer_call.as_mut() {
            let answer = recorded(wire::send_using(|op, params, options| {
                reply(transport(op, request(op, &params), Some(options.timeout)))
            }));
            if let Some(answer) = answer {
                let received = s.app_clock_ms();
                answered(&mut s.data, review, answer, received);
            }
        }
        return;
    }
    let Some(live) = &*s.live else { return };
    let Some(consumer) = live
        .consumer
        .get()
        .filter(|consumer| consumer.current_epoch() == review.epoch())
        .cloned()
    else {
        return;
    };
    let runtime = live.runtime.handle().clone();
    let out = live.out.clone();
    if !s.allows(control, &review.operation(), tx) {
        return;
    }
    s.data.shared_permissions.begin(review);
    runtime.spawn(async move {
        let answer = wire::send(&consumer, review.epoch()).await;
        out.change_at(move |data, received| answered(data, review, answer, received));
    });
}

fn answered(
    data: &mut Data,
    review: Review,
    answer: Result<wire::Answer, wire::Failure>,
    received: i64,
) {
    data.shared_permissions
        .answered(review, answer, u64::try_from(received).unwrap_or_default());
    observe(data);
}
