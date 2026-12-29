//! A delivered full-review watch can answer only on its original session.

use std::{
    future::Future,
    pin::pin,
    sync::{Arc, OnceLock, Weak},
};

use cortexkit_fed_client::{AppliedCatalog, OriginRequest, OriginSession};
use fed_core::frame::CallSurface;
use futures_util::FutureExt;
use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};

use super::{
    Link,
    catalog::{self, CatalogKind, PRESENCE_ANSWER},
    lost,
    presence::MODULE,
};
use crate::{ChangeOrder, LinkError};

/// Permission to route an answer to a notice delivered by a full-review
/// watch. Holding a copy keeps neither the watch nor its session alive.
#[derive(Clone)]
pub struct PresenceReplyRoute {
    link: Weak<Link>,
    generation: u64,
    session: Weak<OriginSession>,
    lifetime: watch::Receiver<()>,
    offer: Arc<OnceLock<Option<Offer>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Offer {
    generation: u64,
    kind: CatalogKind,
}

impl Offer {
    fn from_catalog(catalog: &AppliedCatalog) -> Option<Self> {
        Some(Self {
            generation: catalog.generation,
            kind: catalog::presence_kind(catalog).ok()?,
        })
    }
}

pub(super) struct ReplyWatch {
    link: Weak<Link>,
    generation: u64,
    lifetime: watch::Sender<()>,
    delivered: Option<PresenceReplyRoute>,
}

impl ReplyWatch {
    pub(super) fn new(link: &Arc<Link>, generation: u64) -> Self {
        Self {
            link: Arc::downgrade(link),
            generation,
            lifetime: watch::channel(()).0,
            delivered: None,
        }
    }

    pub(super) fn delivered(&mut self, session: &Arc<OriginSession>) {
        // A later notice cannot refresh the catalog that an earlier answer
        // relied on. All copies of those routes stop working when the watch ends.
        let offer = session
            .applied_catalog()
            .map(|catalog| Offer::from_catalog(&catalog));
        self.delivered = Some(PresenceReplyRoute {
            link: self.link.clone(),
            generation: self.generation,
            session: Arc::downgrade(session),
            lifetime: self.lifetime.subscribe(),
            offer: Arc::new(offer.map_or_else(OnceLock::new, OnceLock::from)),
        });
    }

    pub(super) fn route(&self) -> Option<PresenceReplyRoute> {
        self.delivered.clone()
    }
}

impl PresenceReplyRoute {
    fn check(&self, link: &Arc<Link>, cutoff: Instant) -> Result<(), LinkError> {
        if !std::ptr::eq(self.link.as_ptr(), Arc::as_ptr(link))
            || self.lifetime.has_changed().is_err()
            || link.route.borrow().generation() != self.generation
        {
            return Err(not_sent(false));
        }
        if cutoff <= Instant::now() {
            return Err(not_sent(true));
        }
        Ok(())
    }

    async fn ended(&self) {
        // The sender belongs to the consumer, not the draining task that
        // retains the session until the peer acknowledges unsubscribe.
        let _ = self.lifetime.clone().changed().await;
    }
}

impl Link {
    pub(in crate::runtime) async fn answer_presence(
        self: &Arc<Self>,
        route: &PresenceReplyRoute,
        body: Vec<u8>,
        cutoff: Instant,
        cancel: impl Future<Output = ()> + Send,
    ) -> Result<Vec<u8>, LinkError> {
        if !answer_head(&body) {
            return Err(LinkError::OperationNotShared);
        }
        let mut cancel = pin!(cancel);
        route.check(self, cutoff)?;
        if cancel.as_mut().now_or_never().is_some() {
            return Err(not_sent(false));
        }
        let session = route.session.upgrade().ok_or_else(|| not_sent(false))?;
        let expected = match route.offer.get() {
            Some(offer) => *offer,
            None => {
                let catalog = tokio::select! {
                    biased;
                    () = &mut cancel => return Err(not_sent(false)),
                    () = route.ended() => return Err(not_sent(false)),
                    () = lost(self.route.subscribe(), route.generation) => return Err(not_sent(false)),
                    catalog = timeout_at(cutoff, session.wait_for_catalog_change(None)) => {
                        catalog.map_err(|_| not_sent(true))?.map_err(|_| not_sent(false))?
                    }
                };
                route.check(self, cutoff)?;
                *route.offer.get_or_init(|| Offer::from_catalog(&catalog))
            }
        }.ok_or(LinkError::OperationNotShared)?;

        // The last applied catalog survives a closed socket. A nonwaiting
        // catalog read also checks that this exact session has not closed.
        let before_handoff = || {
            let Some(Ok(current)) = session.wait_for_catalog_change(None).now_or_never() else {
                return Err(not_sent(false));
            };
            if Offer::from_catalog(&current) != Some(expected) {
                return Err(LinkError::OperationNotShared);
            }
            if cancel.as_mut().now_or_never().is_some() {
                return Err(not_sent(false));
            }
            route.check(self, cutoff)
        };

        // Do not race cancellation or route loss against the client's call:
        // once handed over, its verdict says whether the answer might have run.
        match expected.kind {
            CatalogKind::Query => {
                self.call_session(&session, MODULE, body, cutoff, before_handoff)
                    .await
            }
            CatalogKind::Mutate => {
                let input = OriginRequest::Unary {
                    surface: CallSurface::Management,
                    body,
                };
                let order = (MODULE, ChangeOrder::InTurn);
                self.change_session(&session, order, input, cutoff, true, before_handoff)
                    .await
            }
            CatalogKind::Watch => Err(LinkError::OperationNotShared),
        }
    }
}

fn not_sent(timed_out: bool) -> LinkError {
    LinkError::NotSent { timed_out }
}

fn answer_head(body: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Head {
        method: String,
        #[serde(rename = "params")]
        _params: serde::de::IgnoredAny,
    }
    body.trim_ascii_start().starts_with(b"{")
        && serde_json::from_slice::<Head>(body).is_ok_and(|head| head.method == PRESENCE_ANSWER)
}

#[cfg(test)]
#[test]
fn presence_reply_transport_rejects_an_ambiguous_applied_offer() {
    use cortexkit_fed_client::{AppliedModule, AppliedOperation, OperationDelivery, OperationKind};

    let answer = |kind| AppliedOperation {
        name: PRESENCE_ANSWER.to_owned(),
        kind,
        delivery: OperationDelivery::Unary,
        payload_max_bytes: None,
    };
    let catalog = AppliedCatalog {
        generation: 1,
        modules: vec![AppliedModule {
            module_id: MODULE.to_owned(),
            tools: vec![],
            provides: vec![],
            operations: vec![answer(OperationKind::Query), answer(OperationKind::Mutate)],
        }],
    };
    assert!(Offer::from_catalog(&catalog).is_none());
}
