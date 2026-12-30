//! Catalog offers on the session the caller is already using.

use cortexkit_fed_client::{
    AppliedCatalog, OperationDelivery, OperationKind, OriginRequest, OriginSession, Terminal,
};
use fed_core::frame::{CallFrameKind, CallSurface};
use futures_util::FutureExt;

use super::{Link, Route, Watch, lost, method, timeout_at, watch_error};
use crate::{ChangeOrder, LinkError, LinkWatch};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Query,
    Mutate,
    Watch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogOp {
    pub module: &'static str,
    pub method: &'static str,
    pub kind: CatalogKind,
}

fn offered(catalog: &AppliedCatalog, op: CatalogOp) -> bool {
    let (kind, delivery) = match op.kind {
        CatalogKind::Query => (OperationKind::Query, OperationDelivery::Unary),
        CatalogKind::Mutate => (OperationKind::Mutate, OperationDelivery::Unary),
        CatalogKind::Watch => (OperationKind::Query, OperationDelivery::Watch),
    };
    catalog.modules.iter().any(|module| {
        module.module_id == op.module
            && module.operations.iter().any(|entry| {
                entry.name == op.method && entry.kind == kind && entry.delivery == delivery
            })
    })
}

/// A presence answer is authorized once, regardless of how its peer
/// transports it. Check the exact unary offer on the session that will
/// carry it; never try a second route after a refusal or a lost reply.
pub(super) fn presence_kind(catalog: &AppliedCatalog) -> Result<CatalogKind, LinkError> {
    let mut entries = catalog
        .modules
        .iter()
        .filter(|module| module.module_id == "callosum")
        .flat_map(|module| &module.operations)
        .filter(|op| op.name == PRESENCE_ANSWER);
    let op = entries.next().ok_or(LinkError::OperationNotShared)?;
    if entries.next().is_some() || op.delivery != OperationDelivery::Unary {
        return Err(LinkError::OperationNotShared);
    }
    match op.kind {
        OperationKind::Query => Ok(CatalogKind::Query),
        OperationKind::Mutate => Ok(CatalogKind::Mutate),
    }
}

pub(super) const PRESENCE_ANSWER: &str = "callosum.presence_answer";

/// A demand-scoped observation. Dropping it stops observation and invalidates
/// reviews made from it. It does not own a connection of its own.
pub struct CatalogWatch {
    link: Arc<Link>,
    route: watch::Receiver<Route>,
    generation: Option<u64>,
    session: Option<OriginSession>,
    current: Option<CatalogView>,
    operations: Vec<CatalogOp>,
    initial: bool,
}

impl CatalogWatch {
    pub(in crate::runtime) fn new(link: Arc<Link>, operations: Vec<CatalogOp>) -> Self {
        Self {
            route: link.route.subscribe(),
            link,
            generation: None,
            session: None,
            current: None,
            operations,
            initial: true,
        }
    }

    fn clear(&mut self) -> bool {
        self.session = None;
        if let Some(view) = self.current.take() {
            for (_, valid) in view.offers.iter() {
                valid.store(false, Ordering::Release);
            }
            true
        } else {
            false
        }
    }

    /// The initial unknown state, then a new view on change. `None` clears
    /// offers; it is not the end of observation. Safe to cancel while waiting.
    pub async fn next(&mut self) -> Option<CatalogView> {
        if std::mem::take(&mut self.initial) {
            return None;
        }
        loop {
            let route = self.route.borrow_and_update().clone();
            let generation = route.generation();
            if self.generation.replace(generation) != Some(generation) && self.clear() {
                return None;
            }
            let Route::Routed { holder, .. } = route else {
                let _ = self.route.changed().await;
                continue;
            };
            if self.session.is_none() {
                self.session = Some(tokio::select! {
                    biased;
                    _ = self.route.changed() => continue,
                    session = holder.session() => match session {
                        Ok(session) => session,
                        Err(_) => {
                            let _ = self.route.changed().await;
                            continue;
                        }
                    },
                });
            }
            let session = self.session.as_ref().unwrap();
            let after = self.current.as_ref().map(CatalogView::generation);
            let update = tokio::select! {
                biased;
                _ = self.route.changed() => continue,
                update = session.wait_for_catalog_change(after) => update,
            };
            match update {
                Ok(catalog) => {
                    let view = self.project(session.clone(), generation, catalog);
                    self.current = Some(view.clone());
                    return Some(view);
                }
                Err(_) if self.clear() => return None,
                Err(_) => {}
            }
        }
    }

    fn project(
        &self,
        session: OriginSession,
        route_generation: u64,
        catalog: AppliedCatalog,
    ) -> CatalogView {
        // Once we observe an offer's removal, any later return gets a fresh
        // token. Changes to other offers keep their existing tokens.
        let previous = self.current.as_ref();
        if let Some(previous) = previous {
            for (op, valid) in previous.offers.iter() {
                if !offered(&catalog, *op) {
                    valid.store(false, Ordering::Release);
                }
            }
        }
        let offers = self
            .operations
            .iter()
            .filter(|&&op| offered(&catalog, op))
            .map(|&op| {
                let valid = previous
                    .and_then(|view| view.token(op))
                    .filter(|valid| valid.load(Ordering::Acquire));
                (
                    op,
                    valid
                        .cloned()
                        .unwrap_or_else(|| Arc::new(AtomicBool::new(true))),
                )
            })
            .collect();
        let provisions = catalog
            .modules
            .into_iter()
            .filter(|module| {
                self.operations
                    .iter()
                    .any(|op| module.module_id == op.module)
            })
            .map(|module| (module.module_id, module.provides))
            .collect();
        CatalogView {
            link: self.link.clone(),
            session,
            route_generation,
            generation: catalog.generation,
            offers,
            provisions,
        }
    }
}

impl Drop for CatalogWatch {
    fn drop(&mut self) {
        self.clear();
    }
}

/// The small set offered by one applied catalog, with a handle to its session
/// for dispatch. It never follows the link to a different session.
#[derive(Clone)]
pub struct CatalogView {
    link: Arc<Link>,
    session: OriginSession,
    route_generation: u64,
    generation: u64,
    offers: Arc<[(CatalogOp, Arc<AtomicBool>)]>,
    provisions: Arc<[(String, Vec<String>)]>,
}

impl CatalogView {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn offers(&self, op: CatalogOp) -> bool {
        self.token(op)
            .is_some_and(|valid| valid.load(Ordering::Acquire))
    }

    /// Capabilities carried by the applied catalog for the modules being watched.
    pub fn provides(&self, module: &str, capability: &str) -> bool {
        self.provisions.iter().any(|(id, capabilities)| {
            id == module && capabilities.iter().any(|offered| offered == capability)
        })
    }

    fn token(&self, op: CatalogOp) -> Option<&Arc<AtomicBool>> {
        self.offers
            .iter()
            .find_map(|(key, valid)| (*key == op).then_some(valid))
    }

    /// Check the exact same session without waiting for it to reconnect.
    pub fn recheck(&self, required: &[CatalogOp]) -> Result<(), LinkError> {
        self.recheck_all(required.iter().copied())
    }

    fn recheck_all(&self, required: impl IntoIterator<Item = CatalogOp>) -> Result<(), LinkError> {
        let route = self.link.route.borrow();
        let Route::Routed {
            generation, holder, ..
        } = &*route
        else {
            return Err(not_sent());
        };
        if *generation != self.route_generation
            || !matches!(holder.session().now_or_never(), Some(Ok(_)))
        {
            return Err(not_sent());
        }
        // applied_catalog() alone still reports the last view after a socket
        // closes. This non-waiting read also checks that the reviewed session
        // is live, not just that its holder has a session now.
        let Some(Ok(catalog)) = self.session.wait_for_catalog_change(None).now_or_never() else {
            return Err(not_sent());
        };
        for op in required {
            self.recheck_offer(&catalog, op)?;
        }
        Ok(())
    }

    pub async fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        deadline: Duration,
    ) -> Result<Vec<u8>, LinkError> {
        let cutoff = Instant::now() + deadline;
        if op.kind != CatalogKind::Query || op.method != method(&body) {
            return Err(LinkError::OperationNotShared);
        }
        self.recheck(&[op])?;
        self.link
            .call_session(&self.session, op.module, body, cutoff, || Ok(()))
            .await
            .map_err(|error| checked_error(error, self.token(op)))
    }

    pub async fn change(
        &self,
        op: CatalogOp,
        required: &[CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        cancelled: impl FnOnce() -> bool + Send,
    ) -> Result<Vec<u8>, LinkError> {
        let cutoff = Instant::now() + deadline;
        if op.kind != CatalogKind::Mutate || op.method != method(&body) {
            return Err(LinkError::OperationNotShared);
        }
        let input = OriginRequest::Unary {
            surface: CallSurface::Management,
            body,
        };
        self.recheck_all(std::iter::once(op).chain(required.iter().copied()))?;
        if cancelled() {
            return Err(not_sent());
        }
        // Nothing that stops running work is offered through a catalog view,
        // so none of these has to go ahead of an earlier change.
        let order = (op.module, ChangeOrder::InTurn);
        self.link
            .change_session(&self.session, order, input, cutoff, true, || Ok(()))
            .await
            .map_err(|error| checked_error(error, self.token(op)))
    }

    pub async fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        deadline: Duration,
    ) -> Result<LinkWatch, LinkError> {
        let cutoff = Instant::now() + deadline;
        if op.kind != CatalogKind::Watch {
            return Err(LinkError::OperationNotShared);
        }
        let route = self.link.route.subscribe();
        self.recheck(&[op])?;
        let opening = self.session.open_watch(op.module, op.method, params);
        let stream = timeout_at(cutoff, opening)
            .await
            .map_err(|_| LinkError::TimedOut)?
            .map_err(|error| checked_error(watch_error(self.link.peer, error), self.token(op)))?;
        Ok(LinkWatch {
            inner: Watch {
                peer: self.link.peer,
                watch: Some(stream),
                retry: None,
                lost: Box::pin(lost(route, self.route_generation)),
                finished: false,
                reviewed_offer: self.token(op).cloned(),
                mode: None,
                delivered_mode: None,
                private_presence: false,
                session: None,
                claim: None,
                reply: None,
            },
        })
    }

    fn recheck_offer(&self, catalog: &AppliedCatalog, op: CatalogOp) -> Result<(), LinkError> {
        let valid = self.token(op).ok_or(LinkError::OperationNotShared)?;
        if !offered(catalog, op) {
            valid.store(false, Ordering::Release);
            return Err(LinkError::OperationNotShared);
        }
        if !valid.load(Ordering::Acquire) {
            return Err(LinkError::OperationNotShared);
        }
        Ok(())
    }
}

/// Whether a refusal names Connected Devices' vault hold as its reason: code
/// `fed_not_exposed` with `detail.reason` `"vault_hold"`. Only the final check
/// before a vault operation starts sends that reason. A computer that sends
/// plain `fed_not_exposed` without it (an older computer, or one that could not
/// read the hold from its store) is not known to be holding its vault back.
pub(super) fn vault_hold(code: &str, detail: Option<&serde_json::Value>) -> bool {
    code == "fed_not_exposed"
        && detail
            .and_then(|detail| detail.get("reason"))
            .and_then(serde_json::Value::as_str)
            == Some("vault_hold")
}

/// [`vault_hold`] on a terminal reply's refusal body.
pub(super) fn vault_hold_reply(reply: &Terminal) -> bool {
    if reply.kind != CallFrameKind::Error || reply.binary {
        return false;
    }
    serde_json::from_slice::<serde_json::Value>(&reply.body)
        .ok()
        .is_some_and(|body| {
            let code = body
                .get("code")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            vault_hold(code, body.get("detail"))
        })
}

pub(super) fn checked_error(error: LinkError, offer: Option<&Arc<AtomicBool>>) -> LinkError {
    // A vault hold leaves the operation in the catalog (it is withheld only
    // while held) and refuses this call alone. Reading it as an offer withdrawn
    // would drop the offer and tell the caller the computer doesn't share the
    // operation, so it stays the module's refusal with its reason attached.
    let vault_held = match &error {
        LinkError::Refused { code, detail, .. } => detail
            .as_deref()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
            .is_some_and(|detail| vault_hold(code, Some(&detail))),
        _ => false,
    };
    let error = if vault_held {
        error
    } else {
        match error {
            LinkError::Refused { ref code, .. } if code == "fed_not_exposed" => {
                LinkError::OperationNotShared
            }
            LinkError::ReadNotShared => LinkError::OperationNotShared,
            error => error,
        }
    };
    if error == LinkError::OperationNotShared
        && let Some(offer) = offer
    {
        offer.store(false, Ordering::Release);
    }
    error
}

fn not_sent() -> LinkError {
    LinkError::NotSent { timed_out: false }
}

pub(super) fn unexposed(reply: &Terminal) -> bool {
    reply.kind == CallFrameKind::Error
        && !reply.binary
        && serde_json::from_slice::<serde_json::Value>(&reply.body)
            .is_ok_and(|body| body["code"] == "fed_not_exposed")
}
