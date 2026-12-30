//! Sends the local identity change once; the usual supervisor health feed
//! settles what shows next, including after an answer goes missing.

use alfonso_core::panes::computers::start_anew::Review;
use alfonso_core::wire::start_anew as wire;
use rune::Tx;

use super::Data;
use crate::{shown::Shown, state::App};

pub(crate) fn observe(data: &mut Data) {
    let epoch = data
        .sign_ins_transport_epoch
        .filter(|epoch| *epoch != 0 && data.module_names.start_anew());
    let health = data.health.callosum_identity();
    Shown::apply(&mut data.start_anew, |held| held.observe(epoch, health));
}

pub(crate) fn send(s: &mut App, review: Review, control: &str, tx: &Tx) -> bool {
    if s.data.start_anew.review() != Some(review) {
        return false;
    }
    #[cfg(test)]
    if s.computer_call.is_some() {
        use super::computer_actions::{recorded, reply, request};
        if !s.allows(control, &review.operation(), tx) {
            return false;
        }
        s.data.start_anew.begin(review);
        if let Some(transport) = s.computer_call.as_mut() {
            let answer = recorded(wire::send_using(|op, params, options| {
                reply(transport(op, request(op, &params), Some(options.timeout)))
            }));
            if let Some(answer) = answer {
                let received = s.app_clock_ms();
                answered(&mut s.data, review, answer, received);
            }
        }
        return true;
    }
    let Some(live) = &*s.live else { return false };
    let Some(consumer) = live
        .consumer
        .get()
        .filter(|consumer| consumer.current_epoch() == review.epoch)
        .cloned()
    else {
        return false;
    };
    let runtime = live.runtime.handle().clone();
    let out = live.out.clone();
    if !s.allows(control, &review.operation(), tx) {
        return false;
    }
    s.data.start_anew.begin(review);
    runtime.spawn(async move {
        let answer = wire::send(&consumer, review.epoch).await;
        out.change_at(move |data, received| answered(data, review, answer, received));
    });
    true
}

fn answered(
    data: &mut Data,
    review: Review,
    answer: Result<wire::Started, wire::Failure>,
    received: i64,
) {
    data.start_anew
        .answered(review, answer, u64::try_from(received).unwrap_or_default());
    observe(data);
}
