use std::sync::Arc;

use alfonso_core::wire::flows;
use alfonso_core::wire::persona_flows::{Failure, List, Override};
use subc_client_rs::SubcConsumer;

use super::{Data, Demand, Live, link::Link};
use crate::{shown::Shown, state::App};

impl Live {
    /// Starts the reads of the flow templates and of each persona flow list
    /// that came into demand, unless one is already on its way.
    pub(super) fn read_flow_extras(&mut self, data: &mut Data, shown: &Demand, call: &Link) {
        if self.flow_reads.templates_due && !data.flows.templates_reading {
            self.flow_reads.templates_due = false;
            Shown::quiet(&mut data.flows).templates_reading = true;
            let (call, out) = (call.clone(), self.out.clone());
            self.runtime.spawn(async move {
                let result = call.templates().await;
                out.change(move |data| {
                    Shown::quiet(&mut data.flows).templates_reading = false;
                    if data.flows.templates.as_ref() != Some(&result) {
                        data.flows.templates = Some(result);
                    }
                });
            });
        }
        for agent in &shown.personas {
            // A list already on its way was asked before this demand came:
            // the Alfonso stays due, and is read again once it lands.
            if !self.flow_reads.personas_due.contains(agent) {
                continue;
            }
            let Some(read) = Shown::quiet(&mut data.flows).begin_persona(agent) else {
                continue;
            };
            self.flow_reads.personas_due.remove(agent);
            let (agent, call, out) = (agent.clone(), call.clone(), self.out.clone());
            self.runtime.spawn(async move {
                let result = call.persona_list(&agent).await;
                out.change(move |data| land_list(data, agent, read, result));
            });
        }
    }

    /// Starts the read of the next page of each list of removed flows in
    /// sight that wants one.
    pub(super) fn read_removed(
        &self,
        data: &mut Data,
        shown: &Demand,
        consumer: &Arc<SubcConsumer>,
    ) {
        while let Some((scope, page)) = shown.begin_removed(Shown::quiet(&mut data.flows)) {
            let (consumer, out) = (consumer.clone(), self.out.clone());
            let refused = self.flow_reads.refused.clone();
            self.runtime.spawn(async move {
                let result = flows::fetch_removed(&consumer, &refused, &scope, page.cursor()).await;
                out.change(move |data| {
                    if let Some(pages) = data.flows.removed.get_mut(&scope) {
                        pages.apply(page, result);
                    }
                });
            });
        }
    }
}

/// Takes the answer to the read of `agent`'s list numbered `read`, drawing
/// again only when what a pane shows of it changed.
fn land_list(data: &mut Data, agent: String, read: u64, result: Result<List, Failure>) {
    Shown::apply(&mut data.flows, |flows| {
        flows.apply_persona(agent, read, result)
    });
}

fn writes_configuration(data: &Data, request: &Override) -> bool {
    data.flows
        .persona_held(&request.agent)
        .list
        .is_some_and(|list| {
            list.flows
                .iter()
                .any(|row| row.package == request.package && row.is_catalog())
        })
}

fn land_switch(
    data: &mut Data,
    request: &Override,
    sent: u64,
    refused: bool,
    configured: bool,
) -> Option<u64> {
    let read = data.flows.persona_written(request, sent, refused)?;
    if configured {
        // A Catalog switch saves the configuration too. The revision held
        // by the page cannot back another change until it is read again.
        crate::source::agent_dialogs::persona_config::read_again(data, &request.agent);
    }
    Some(read)
}

impl Live {
    /// Sends `request` through `call`, then reads its Alfonso's list again.
    /// That read is numbered when the write's answer lands, so it is the
    /// first that may confirm the write. Nothing is sent while a write of
    /// the same package is on its way or waits for that confirmation.
    pub(super) fn switch_persona_flow(&self, data: &mut Data, request: Override, call: Link) {
        let configured = writes_configuration(data, &request);
        let mut sent = None;
        Shown::apply(&mut data.flows, |flows| {
            sent = flows.begin_persona_write(&request);
            sent.is_some()
        });
        let Some(sent) = sent else {
            return;
        };
        let (out, runtime) = (self.out.clone(), self.runtime.handle().clone());
        self.runtime.spawn(async move {
            let result = call.clone().send_override(&request).await;
            let then = out.clone();
            out.change(move |data| {
                let refused = result.is_err();
                let Some(read) = land_switch(data, &request, sent, refused, configured) else {
                    return;
                };
                let agent = request.agent;
                runtime.spawn(async move {
                    let result = call.persona_list(&agent).await;
                    then.change(move |data| land_list(data, agent, read, result));
                });
            });
        });
    }
}

/// Send only after the input gate admits the press for this agent, package and choice.
pub(crate) fn override_persona(s: &mut App, request: Override) {
    #[cfg(test)]
    if let Some(call) = s.place_write_calls.as_mut() {
        use std::{
            future::Future,
            task::{Context, Poll, Waker},
        };

        let configured = writes_configuration(&s.data, &request);
        let Some(sent) = s.data.flows.begin_persona_write(&request) else {
            return;
        };
        let result = {
            let future = request.send_using(async |op, params| match call(op, params) {
                Some(result) => result,
                None => std::future::pending().await,
            });
            match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(result) => result,
                Poll::Pending => return,
            }
        };
        let answer =
            move |s: &mut App| land_switch_for_test(s, request, sent, result.is_err(), configured);
        if let Some(held) = &mut s.held_persona_override {
            *held = Some(Box::new(answer));
        } else {
            answer(s);
        }
        return;
    }
    let Some(live) = &*s.live else { return };
    let Some(call) = live.flow_link() else {
        return;
    };
    live.switch_persona_flow(&mut s.data, request, call);
}

/// A switch answer a test delivers after drawing the waiting frames.
#[cfg(test)]
pub(crate) type HeldOverride = Option<Box<dyn FnOnce(&mut App)>>;

#[cfg(test)]
fn land_switch_for_test(
    s: &mut App,
    request: Override,
    sent: u64,
    refused: bool,
    configured: bool,
) {
    use alfonso_core::wire::{Op, persona_flows};

    let Some(read) = land_switch(&mut s.data, &request, sent, refused, configured) else {
        return;
    };
    if let Some(result) = s.place_write_calls.as_mut().unwrap()(
        Op::CorePersonaFlowsList,
        persona_flows::list_params(&request.agent),
    ) {
        let result = result
            .map_err(|_| Failure::Unanswered)
            .and_then(|bytes| persona_flows::list_reply(&bytes));
        land_list(&mut s.data, request.agent, read, result);
    }
}
