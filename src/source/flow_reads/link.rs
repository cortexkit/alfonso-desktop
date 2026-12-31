use std::sync::{Arc, atomic::AtomicI64};

use alfonso_core::wire::{
    flows::{self, Details, OverviewAnswer, OverviewEvent, ReadFrom, Refused, Scope, Template},
    persona_flows::{self, Failure, List, Override, Receipt},
};
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc::UnboundedSender;

#[cfg(test)]
use alfonso_core::wire::SnapshotEvent;

use super::Data;
use alfonso_core::wire::{Op, call_options, conn::CancelWrite, request};
use serde_json::Value;
use subc_client_rs::CallError;

/// The way the flow reads reach Automations and Agent Coordination: this
/// computer's connection, or in a test a stand-in that records each
/// request and answers it when the test says.
#[derive(Clone)]
pub(super) enum Link {
    Live(Arc<SubcConsumer>),
    #[cfg(test)]
    Replay(Arc<super::replay::Replay>),
}

impl Link {
    /// Which of the client's connections to Subconscious is open now: a
    /// number that grows each time it is made again.
    pub(super) fn epoch(&self) -> u64 {
        match self {
            Self::Live(consumer) => consumer.current_epoch(),
            #[cfg(test)]
            Self::Replay(replay) => replay.epoch(),
        }
    }

    /// Where the overviews are read from now: the client, by its address,
    /// which it keeps when its connection comes back, and that connection,
    /// by the number `data` last heard for it, which is 0 while it is down.
    /// The first connection's number may not have been reported yet.
    pub(super) fn read_from(&self, data: &Data) -> ReadFrom {
        let client = match self {
            Self::Live(consumer) => Arc::as_ptr(consumer) as usize,
            #[cfg(test)]
            Self::Replay(replay) => Arc::as_ptr(replay) as usize,
        };
        ReadFrom {
            link: data
                .sign_ins_transport_epoch
                .unwrap_or_else(|| self.epoch()),
            source: client as u64,
        }
    }

    pub(super) async fn watch(
        self,
        scope: Scope,
        refused: Arc<Refused>,
        wanted: Arc<AtomicI64>,
        out: UnboundedSender<OverviewEvent>,
    ) {
        match self {
            Self::Live(consumer) => flows::watch_list(consumer, refused, scope, wanted, out).await,
            #[cfg(test)]
            Self::Replay(replay) => {
                let op = Op::BasalFlowOverviewWatch;
                let result = replay
                    .call(op, flows::watch_params(&scope, true))
                    .await
                    .and_then(|bytes| flows::overview_notice(&bytes));
                let event =
                    result.unwrap_or_else(|error| SnapshotEvent::WatchDown(op, Some(error)));
                let _ = out.send(event);
            }
        }
    }

    pub(super) async fn overview(self, scope: &Scope) -> OverviewAnswer {
        match self {
            Self::Live(consumer) => flows::fetch_overview(&consumer, scope).await,
            #[cfg(test)]
            Self::Replay(replay) => replay
                .call(Op::BasalFlowOverview, flows::overview_params(scope))
                .await
                .and_then(|bytes| flows::overview_reply(&bytes))
                .map_err(flows::OverviewFailure::Other),
        }
    }

    /// Send once over the same connection that supplied the offer.
    pub(super) async fn restore(
        self,
        epoch: u64,
        op: Op,
        params: Value,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        let gone = || CallError::NotSent("the automation review connection changed".into());
        if self.epoch() != epoch || cancel.cancelled() {
            return Err(gone());
        }
        match self {
            Self::Live(consumer) => {
                let (target, identity, body) = request(op, &params);
                let options = call_options();
                let route = consumer
                    .open_route(target, identity, options.clone())
                    .await?;
                if consumer.current_epoch() != epoch || cancel.cancelled() {
                    return Err(gone());
                }
                consumer.request(&route, body, options).await
            }
            #[cfg(test)]
            Self::Replay(replay) => replay
                .call(op, params)
                .await
                .map_err(|reason| CallError::OutcomeUnknown(reason.into())),
        }
    }

    /// The flow `id` in full, with a line for each part of it this app can't
    /// read.
    pub(super) async fn details(self, id: &str) -> Result<(Details, Vec<String>), String> {
        match self {
            Self::Live(consumer) => flows::fetch_details(&consumer, id).await,
            #[cfg(test)]
            Self::Replay(replay) => replay
                .call(Op::BasalFlowDetails, serde_json::json!({ "flow_id": id }))
                .await
                .and_then(|bytes| {
                    let reply: serde_json::Value =
                        serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
                    // Basal wraps every live reply in its `result`.
                    flows::details(&reply["result"])
                }),
        }
    }

    /// Basal's flow templates, which name and explain a flow made from one.
    pub(super) async fn templates(self) -> Result<Vec<Template>, String> {
        match self {
            Self::Live(consumer) => flows::fetch_templates(&consumer).await,
            #[cfg(test)]
            Self::Replay(replay) => replay
                .call(Op::BasalFlowTemplates, serde_json::json!({}))
                .await
                .and_then(|bytes| flows::templates_reply(&bytes)),
        }
    }

    /// Sends the Turn off or Turn on `request` to Agent Coordination.
    pub(super) async fn send_override(self, request: &Override) -> Result<Receipt, Failure> {
        match self {
            Self::Live(consumer) => request.send(&consumer).await,
            #[cfg(test)]
            Self::Replay(replay) => {
                request
                    .send_using(async |op, params| {
                        replay.call(op, params).await.map_err(|reason| {
                            subc_client_rs::CallError::OutcomeUnknown(reason.into())
                        })
                    })
                    .await
            }
        }
    }

    /// The flows the Alfonso's persona declares, as Agent Coordination
    /// lists them for `agent`.
    pub(super) async fn persona_list(self, agent: &str) -> Result<List, Failure> {
        match self {
            Self::Live(consumer) => persona_flows::fetch_list(&consumer, agent).await,
            #[cfg(test)]
            Self::Replay(replay) => replay
                .call(Op::CorePersonaFlowsList, persona_flows::list_params(agent))
                .await
                .map_err(|_| Failure::Unanswered)
                .and_then(|bytes| persona_flows::list_reply(&bytes))
                // As the live read does: a list for another Alfonso is not
                // this one's.
                .and_then(|list| {
                    if list.agent_id == agent {
                        Ok(list)
                    } else {
                        Err(Failure::Unreadable)
                    }
                }),
        }
    }
}
