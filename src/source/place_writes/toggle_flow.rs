use std::sync::Arc;

use alfonso_core::wire::flows::{self, Scope, TOGGLE_WAIT, Toggle, ToggleAttempt, ToggleFollowup};
use subc_client_rs::SubcConsumer;
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::{App, Live};
use crate::shown::Shown;

/// Called only after the press has spent the gate's authorization for this action.
pub(crate) fn toggle(s: &mut App, id: String, scope: Scope, action: Toggle) {
    let Some((attempt, settled)) = s.data.flows.begin_toggle(id, scope, action) else {
        return;
    };
    #[cfg(test)]
    if let Some(call) = s.place_write_calls.as_mut() {
        use super::{recorded, reply};
        use alfonso_core::wire::{Op, flows::ToggleReply};
        match recorded(action.send_using(&attempt.id, async |op, params| {
            reply(call(op, params)).await
        })) {
            Some(ToggleReply::Refused(reason)) => {
                s.data.flows.refuse_toggle(&attempt, reason);
            }
            Some(ToggleReply::Unanswered) => {
                let read = s.data.flows.begin_toggle_reread(&attempt).unwrap();
                if let Some(reply) = call(
                    Op::BasalFlowOverview,
                    flows::overview_params(&attempt.scope),
                ) {
                    let result = reply
                        .map_err(|error| error.to_string())
                        .and_then(|bytes| flows::overview_reply(&bytes));
                    s.data.flows.end_toggle_reread(&attempt, read, result);
                }
            }
            Some(ToggleReply::Accepted { .. }) | None => {}
        }
        return;
    }
    if let Some(live) = &*s.live
        && let Some(consumer) = live.consumer.get().cloned()
    {
        live.toggle_flow(consumer, attempt, settled);
    } else {
        s.data.flows.refuse_toggle(
            &attempt,
            "Couldn’t reach Automations. Nothing was sent.".into(),
        );
    }
}

impl Live {
    fn toggle_flow(
        &self,
        consumer: Arc<SubcConsumer>,
        attempt: ToggleAttempt,
        settled: oneshot::Receiver<()>,
    ) {
        let epoch = consumer.current_epoch();
        let deadline = Instant::now() + TOGGLE_WAIT;
        let out = self.out.clone();
        let runtime = self.runtime.handle().clone();
        self.runtime.spawn(async move {
            let sent = attempt.action.send(&consumer, epoch, &attempt.id);
            match flows::follow_toggle(deadline, settled, sent).await {
                ToggleFollowup::Confirmed => {}
                ToggleFollowup::Refused(reason) => {
                    out.change(move |data| {
                        Shown::apply(&mut data.flows, |held| held.refuse_toggle(&attempt, reason));
                    });
                }
                ToggleFollowup::Read => {
                    out.clone().change(move |data| {
                        let held = Shown::quiet(&mut data.flows);
                        let Some(read) = held.begin_toggle_reread(&attempt) else {
                            return;
                        };
                        runtime.spawn(async move {
                            let result = flows::fetch_list(&consumer, &attempt.scope).await;
                            out.change(move |data| {
                                Shown::apply(&mut data.flows, |held| {
                                    held.end_toggle_reread(&attempt, read, result)
                                });
                            });
                        });
                    });
                }
            }
        });
    }
}
