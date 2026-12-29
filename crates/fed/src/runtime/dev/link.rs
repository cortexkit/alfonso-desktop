//! One link per paired computer, kept up to date with the account's device
//! list. Everything here that touches Callosum's client stays inside
//! alfonso-fed; callers see only `crate::Link` and its plain types.
//!
//! A link with a route holds one reconnecting session from the coordinator
//! the account activation owns. The library dials again by itself after a
//! session drops. A link with no route holds none and dials nothing.
//!
//! Each change of holder (a new one, or none) moves the link to a new
//! generation. Every read and watch waiting on the link watches that number,
//! and stops at once when it moves, instead of waiting for the library to
//! finish closing the old session on its own task.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use cortexkit_fed_client::{
    AppVersion, AwayReason, ClientCoordinator, ClientStore, LeafDialConfig, LinkStatus, OlderSide,
    OriginRequest, OriginSession, ReconnectingSession, control::RelayControlHandle, own_networks,
};
use fed_core::{
    frame::CallSurface,
    identity::{CloudSigner, DeviceKeypair, PublicKey},
    profile::{MAX_DEADLINE_MS, MIN_DEADLINE_MS},
    rdv::{DirectAddresses, PrivateSubnet, direct_addresses, lower_pubkey_initiates},
};
use futures_util::Stream;
use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};

use super::activation::listed;
use crate::{ChangeOrder, FedStore, LinkError, PairingLoss, RuntimeError};
use cortexkit_fed_client::control::RegistryStore as _;

mod answers;
pub(in crate::runtime) mod catalog;
mod presence;
mod presence_reply;
pub use presence::PresenceWatchMode;
pub use presence_reply::PresenceReplyRoute;
use presence_reply::ReplyWatch;

use answers::{
    call_error, change_answer, coordinator_error_name, origin_error_name, terminal, watch_error,
};

/// Every link of one account connection, by computer.
pub(in crate::runtime) struct Links {
    store: Arc<FedStore>,
    key: Arc<DeviceKeypair>,
    coordinator: Arc<ClientCoordinator<FedStore>>,
    relay: (RelayControlHandle, Arc<dyn CloudSigner>),
    app_version: Option<AppVersion>,
    // Making a link and bringing links up to date for a device-list change
    // both hold this lock, so each reads the computer's current row under it.
    state: Mutex<State>,
    /// The networks this computer was in when the links last looked. Which of
    /// a computer's private addresses are worth a try depends on them.
    networks: Mutex<Option<Vec<PrivateSubnet>>>,
    missing_own_row_logged: AtomicBool,
    #[cfg(test)]
    pub(in crate::runtime) gate: Mutex<Option<Gate>>,
}

/// Holds the next device-list update inside the links lock until the test
/// releases it: `arrived` is sent when it gets there, then it waits on
/// `release`. A test uses it to see what was published while the links were
/// not yet up to date.
#[cfg(test)]
pub(in crate::runtime) struct Gate {
    pub(in crate::runtime) arrived: std::sync::mpsc::Sender<()>,
    pub(in crate::runtime) release: std::sync::mpsc::Receiver<()>,
}

#[derive(Default)]
struct State {
    closed: bool,
    /// The account whose device list the links were last planned from.
    binding: Option<String>,
    links: HashMap<PublicKey, Arc<Link>>,
}

/// The routes a computer's row gives this desktop.
#[derive(Clone, PartialEq, Eq)]
struct Plan {
    direct: DirectAddresses,
    /// The row offers a relay and this desktop may open it: an ordinary
    /// session goes through the relay only from the lower key.
    relay: bool,
}

enum OpenWatch {
    Plain(cortexkit_fed_client::Watch),
    Presence(presence::Opened),
}

#[derive(Clone)]
enum Route {
    Unrouted {
        generation: u64,
    },
    Routed {
        generation: u64,
        holder: ReconnectingSession<FedStore>,
        plan: Plan,
        presence: presence::Subscriptions,
    },
}

impl Route {
    fn generation(&self) -> u64 {
        match self {
            Self::Unrouted { generation } | Self::Routed { generation, .. } => *generation,
        }
    }
}

/// The shared state behind every clone of one `crate::Link`.
pub(in crate::runtime) struct Link {
    peer: PublicKey,
    coordinator: Arc<ClientCoordinator<FedStore>>,
    route: watch::Sender<Route>,
    ended: watch::Sender<Option<PairingLoss>>,
    update: Mutex<()>,
    // The last session error logged, so a repeated one is logged only once.
    session_error: Mutex<Option<&'static str>>,
}

impl Links {
    pub(in crate::runtime) fn new(
        store: Arc<FedStore>,
        key: Arc<DeviceKeypair>,
        coordinator: Arc<ClientCoordinator<FedStore>>,
        relay: (RelayControlHandle, Arc<dyn CloudSigner>),
        app_version: Option<AppVersion>,
    ) -> Self {
        Self {
            store,
            key,
            coordinator,
            relay,
            app_version,
            state: Mutex::default(),
            networks: Mutex::default(),
            missing_own_row_logged: AtomicBool::new(false),
            #[cfg(test)]
            gate: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The link to a pinned computer, made on first use. Reads the store, so
    /// run it off the async threads.
    pub(in crate::runtime) fn link(
        &self,
        binding: &str,
        peer: PublicKey,
    ) -> Result<Arc<Link>, RuntimeError> {
        let mut state = self.state();
        if state.closed {
            return Err(RuntimeError::NotJoined);
        }
        if let Some(link) = state.links.get(&peer) {
            if *link.ended.borrow() != Some(PairingLoss::LeftLocalList) {
                return Ok(link.clone());
            }
            // The caller looked up the pin before taking the links lock. It
            // must still exist before we replace a link retired on its loss.
            if !self
                .store
                .is_pinned(peer)
                .map_err(|_| RuntimeError::Unavailable)?
            {
                return Err(RuntimeError::NotPaired);
            }
        }
        state.binding = Some(binding.to_owned());
        let route = match self.plan(binding, peer) {
            Some(plan) => self.routed(binding, 0, peer, plan),
            None => Route::Unrouted { generation: 0 },
        };
        let link = Arc::new(Link {
            peer,
            coordinator: self.coordinator.clone(),
            route: watch::Sender::new(route),
            ended: watch::Sender::new(None),
            update: Mutex::default(),
            session_error: Mutex::default(),
        });
        tokio::spawn(Link::follow_removal(
            Arc::downgrade(&link),
            link.route.subscribe(),
        ));
        state.links.insert(peer, link.clone());
        Ok(link)
    }

    /// Bring every link up to date with the device list as it now is. Called
    /// on each device-list change, before that change's state is published.
    pub(in crate::runtime) fn refresh(&self, binding: &str) {
        let mut state = self.state();
        #[cfg(test)]
        if let Some(gate) = self.gate.lock().unwrap().take() {
            let _ = gate.arrived.send(());
            let _ = gate.release.recv();
        }
        if state.closed {
            return;
        }
        state.binding = Some(binding.to_owned());
        for link in state.links.values() {
            let _update = link.update.lock().unwrap();
            if link.ended.borrow().is_some() {
                continue;
            }
            let plan = self.plan(binding, link.peer);
            let current = link.route.borrow().clone();
            match (current, plan) {
                (Route::Unrouted { .. }, None) => {}
                (Route::Unrouted { generation }, Some(plan)) => {
                    link.route
                        .send_replace(self.routed(binding, generation + 1, link.peer, plan));
                }
                (Route::Routed { generation, .. }, None) => {
                    link.route.send_replace(Route::Unrouted {
                        generation: generation + 1,
                    });
                }
                // The library reads a holder's relay once, when it is made.
                (
                    Route::Routed {
                        generation,
                        plan: old,
                        ..
                    },
                    Some(plan),
                ) if old.relay != plan.relay => {
                    link.route
                        .send_replace(self.routed(binding, generation + 1, link.peer, plan));
                }
                (
                    Route::Routed {
                        holder, plan: old, ..
                    },
                    Some(plan),
                ) => {
                    // Handing over equal addresses would still cut short the
                    // library's pause before it dials again, so only new
                    // ones are handed over. A live session is left alone.
                    if old.direct != plan.direct {
                        holder.update_direct_candidates(plan.direct.clone());
                        // Waiters follow the holder, not its addresses: update
                        // the plan without waking them.
                        link.route.send_if_modified(|route| {
                            if let Route::Routed { plan: kept, .. } = route {
                                *kept = plan;
                            }
                            false
                        });
                    }
                }
            }
        }
    }

    /// Look at the networks this computer is in, and bring every link's
    /// addresses up to date when it moved, as a laptop does between home and
    /// office. True when it moved. Asks the operating system and reads the
    /// store, so run it off the async threads.
    pub(in crate::runtime) fn look_at_networks(&self) -> bool {
        // A test's computers all stand on this machine's loopback address,
        // which is in no network that a computer could be in.
        !cfg!(test) && self.moved_to(own_networks())
    }

    pub(in crate::runtime) fn moved_to(&self, networks: Vec<PrivateSubnet>) -> bool {
        {
            let mut seen = self.networks();
            if seen.as_ref() == Some(&networks) {
                return false;
            }
            *seen = Some(networks);
        }
        let binding = self.state().binding.clone();
        if let Some(binding) = &binding {
            self.refresh(binding);
        }
        binding.is_some()
    }

    fn networks(&self) -> std::sync::MutexGuard<'_, Option<Vec<PrivateSubnet>>> {
        self.networks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// One check for each link with a route, to run at the same time. Each ends
    /// early once its link moves to another holder, so that it keeps no
    /// connection open that the link has given up.
    pub(in crate::runtime) fn checks(&self) -> Vec<impl Future<Output = ()> + Send + 'static> {
        self.state()
            .links
            .values()
            .filter_map(|link| link.start())
            .map(|(holder, generation, route)| async move {
                tokio::select! {
                    () = lost(route, generation) => {}
                    _ = holder.check_now() => {}
                }
            })
            .collect()
    }

    /// Make every link unrouted for good: the desktop is leaving the account
    /// or shutting the connection down.
    pub(in crate::runtime) fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        for link in state.links.values() {
            let _update = link.update.lock().unwrap();
            link.route.send_modify(|route| {
                if let Route::Routed { generation, .. } = route {
                    *route = Route::Unrouted {
                        generation: *generation + 1,
                    };
                }
            });
        }
        state.links.clear();
    }

    pub(in crate::runtime) fn repaired(&self, peer: PublicKey) {
        let mut state = self.state();
        if state
            .links
            .get(&peer)
            .is_some_and(|link| link.ended.borrow().is_some())
        {
            // Holders of the old link may still have work queued. Only a new
            // link may send anything after the new pairing.
            state.links.remove(&peer);
        }
    }

    /// The addresses at which a link to `peer` would try it now.
    #[cfg(test)]
    pub(in crate::runtime) fn addresses(&self, peer: PublicKey) -> Option<DirectAddresses> {
        let binding = self.state().binding.clone()?;
        Some(self.plan(&binding, peer)?.direct)
    }

    fn plan(&self, binding: &str, peer: PublicKey) -> Option<Plan> {
        let own = self.key.public();
        let row = match self.store.registry_row(binding, peer) {
            Ok(row) => row?,
            Err(error) => {
                tracing::warn!(peer = %peer.fingerprint(), "Couldn't read a paired computer's device-list row: {error}");
                return None;
            }
        };
        let mut networks = self.networks();
        if networks.is_none() && !cfg!(test) {
            *networks = Some(own_networks());
        }
        let direct = networks
            .as_ref()
            .map(|networks| direct_addresses(&[], Some(&row), networks));
        drop(networks);
        let target = listed(row, own)?;
        let relay = target.relay && lower_pubkey_initiates(own, peer);
        let direct = direct.unwrap_or_else(|| target.direct.into());
        (!direct.is_empty() || relay).then_some(Plan { direct, relay })
    }

    fn routed(&self, binding: &str, generation: u64, peer: PublicKey, plan: Plan) -> Route {
        let config = LeafDialConfig {
            direct: plan.direct.clone(),
            relay: plan.relay.then(|| self.relay.clone()),
            app_version: self.app_version.clone(),
            ..LeafDialConfig::new(self.key.clone(), self.device_name(binding), peer)
        };
        match self.coordinator.reconnect_leaf(config) {
            Ok(holder) => Route::Routed {
                generation,
                holder,
                plan,
                presence: presence::Subscriptions::default(),
            },
            Err(error) => {
                tracing::warn!(
                    peer = %peer.fingerprint(),
                    error = coordinator_error_name(&error),
                    "Couldn't start the connection to a paired computer",
                );
                Route::Unrouted { generation }
            }
        }
    }

    /// The name the account's device list gives this desktop, which the other
    /// computer may show for this connection.
    fn device_name(&self, binding: &str) -> String {
        match self.store.registry_row(binding, self.key.public()) {
            Ok(Some(row)) => row.name,
            Ok(None) | Err(_) => {
                if !self.missing_own_row_logged.swap(true, Ordering::Relaxed) {
                    tracing::warn!("This desktop is missing from its account's device list");
                }
                String::new()
            }
        }
    }
}

impl Link {
    #[cfg(feature = "test-support")]
    pub(in crate::runtime) fn offline_for_test(store: Arc<FedStore>, peer: PublicKey) -> Arc<Self> {
        Arc::new(Self {
            peer,
            coordinator: Arc::new(ClientCoordinator::new(store)),
            route: watch::Sender::new(Route::Unrouted { generation: 0 }),
            ended: watch::Sender::new(None),
            update: Mutex::default(),
            session_error: Mutex::default(),
        })
    }

    pub(in crate::runtime) fn pairing_ended(&self) -> watch::Receiver<Option<PairingLoss>> {
        self.ended.subscribe()
    }

    async fn follow_removal(link: std::sync::Weak<Self>, mut route: watch::Receiver<Route>) {
        loop {
            let current = route.borrow_and_update().clone();
            if let Route::Routed {
                holder, generation, ..
            } = current
            {
                tokio::select! {
                    biased;
                    result = route.changed() => {
                        if result.is_err() { return }
                        if link.upgrade().is_some_and(|link| link.ended.borrow().is_some()) {
                            holder.close().await;
                            return;
                        }
                    },
                    () = wait_for_removal(&holder) => {
                        if let Some(link) = link.upgrade() && link.retire(Some(generation)) {
                            holder.close().await;
                            return;
                        }
                    }
                }
            } else if route.changed().await.is_err() {
                return;
            }
        }
    }

    pub(in crate::runtime) fn retire(&self, expected: Option<u64>) -> bool {
        let _update = self.update.lock().unwrap();
        let current = self.route.borrow();
        let generation = current.generation();
        if expected.is_some_and(|expected| expected != generation) || self.ended.borrow().is_some()
        {
            return false;
        }
        // The peer's notice may already have arrived before its watcher ran.
        let loss = if expected.is_some()
            || matches!(&*current, Route::Routed { holder, .. } if is_removal(&holder.status()))
        {
            PairingLoss::RemovedByComputer
        } else {
            PairingLoss::LeftLocalList
        };
        drop(current);
        self.ended.send_replace(Some(loss));
        self.route.send_replace(Route::Unrouted {
            generation: generation + 1,
        });
        true
    }

    #[cfg(test)]
    pub(in crate::runtime) async fn report_test_status(&self, status: LinkStatus) {
        let current = self.route.borrow().clone();
        if let Route::Routed {
            holder, generation, ..
        } = current
            && is_removal(&status)
            && self.retire(Some(generation))
        {
            holder.close().await;
        }
    }

    pub(in crate::runtime) fn routed(&self) -> bool {
        matches!(*self.route.borrow(), Route::Routed { .. })
    }

    /// The holder a waiter starts on, its generation, and a receiver that
    /// sees the link move off that generation.
    fn start(&self) -> Option<(ReconnectingSession<FedStore>, u64, watch::Receiver<Route>)> {
        if self.ended.borrow().is_some() {
            return None;
        }
        let route = self.route.subscribe();
        let (holder, generation) = match &*route.borrow() {
            Route::Unrouted { .. } => return None,
            Route::Routed {
                holder, generation, ..
            } => (holder.clone(), *generation),
        };
        if is_removal(&holder.status()) {
            return None;
        }
        Some((holder, generation, route))
    }

    pub(in crate::runtime) async fn call(
        &self,
        module: &str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> Result<Vec<u8>, LinkError> {
        let cutoff = Instant::now() + deadline;
        let Some((holder, generation, route)) = self.start() else {
            return Err(LinkError::CannotBeReached);
        };
        tokio::select! {
            biased;
            () = lost(route, generation) => Err(LinkError::CannotBeReached),
            answer = self.call_on(&holder, module, body, cutoff) => answer,
        }
    }

    async fn call_on(
        &self,
        holder: &ReconnectingSession<FedStore>,
        module: &str,
        body: Vec<u8>,
        cutoff: Instant,
    ) -> Result<Vec<u8>, LinkError> {
        let session = self.catalog_session(holder, cutoff).await?;
        self.call_session(&session, module, body, cutoff, || Ok(()))
            .await
    }

    async fn call_session(
        &self,
        session: &OriginSession,
        module: &str,
        body: Vec<u8>,
        cutoff: Instant,
        before_handoff: impl FnOnce() -> Result<(), LinkError>,
    ) -> Result<Vec<u8>, LinkError> {
        let method = method(&body);
        before_handoff()?;
        let now = Instant::now();
        if now >= cutoff {
            return Err(LinkError::TimedOut);
        }
        let call = self.coordinator.call_unary(
            session,
            module,
            CallSurface::Management,
            body,
            library_deadline_ms(cutoff - now),
        );
        // The library keeps the deadline, and stops the clock while a long
        // answer is arriving: a timer of ours would give up a large page on
        // a slow network that is on its way.
        match call.await {
            Ok(reply) => terminal(self.peer, reply),
            Err(error) => Err(call_error(
                self.peer,
                error,
                Instant::now() >= cutoff,
                &method,
            )),
        }
    }

    async fn catalog_session(
        &self,
        holder: &ReconnectingSession<FedStore>,
        cutoff: Instant,
    ) -> Result<OriginSession, LinkError> {
        loop {
            let session = self.session(holder, cutoff).await?;
            if session.applied_catalog().is_some() {
                return Ok(session);
            }
            match timeout_at(cutoff, session.wait_for_catalog_change(None)).await {
                Err(_) => return Err(LinkError::TimedOut),
                Ok(Ok(_)) => return Ok(session),
                Ok(Err(error)) => match error {
                    // Nothing was sent on the closed session: wait for the
                    // next one within the same cutoff.
                    cortexkit_fed_client::OriginCallError::SessionClosed => {}
                    error => {
                        tracing::warn!(
                            peer = %self.peer.fingerprint(),
                            error = origin_error_name(&error),
                            "A paired computer's catalog couldn't be read",
                        );
                        return Err(LinkError::CannotBeReached);
                    }
                },
            }
        }
    }

    pub(in crate::runtime) async fn change(
        &self,
        module: &str,
        order: ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        deadline: Duration,
        cancel: impl Future<Output = ()> + Send,
    ) -> Result<Vec<u8>, LinkError> {
        let cutoff = Instant::now() + deadline;
        let not_sent = |timed_out| LinkError::NotSent { timed_out };
        let Some((holder, generation, route)) = self.start() else {
            return Err(not_sent(false));
        };
        let session = tokio::select! {
            biased;
            () = cancel => return Err(not_sent(false)),
            () = lost(route, generation) => return Err(not_sent(false)),
            session = self.catalog_session(&holder, cutoff) => {
                session.map_err(|error| match error {
                    // Only an update helps, so the person hears that instead.
                    LinkError::AppTooOld | LinkError::ComputerTooOld => error,
                    error => not_sent(error == LinkError::TimedOut || Instant::now() >= cutoff),
                })?
            }
        };
        // A change to Callosum can be waiting for the very answer sent here,
        // and one in turn holds back every later one to the same module. A
        // peer offering presence answers as queries can take that one signed
        // response while the change still waits.
        if module == "callosum" && method(&head) == catalog::PRESENCE_ANSWER {
            if payload.is_some() {
                return Err(not_sent(false));
            }
            let catalog = session
                .applied_catalog()
                .ok_or(LinkError::OperationNotShared)?;
            if catalog::presence_kind(&catalog)? == catalog::CatalogKind::Query {
                return self
                    .call_session(&session, module, head, cutoff, || Ok(()))
                    .await;
            }
        }
        let input = match payload {
            Some(payload) => OriginRequest::Framed { head, payload },
            None => OriginRequest::Unary {
                surface: CallSurface::Management,
                body: head,
            },
        };
        self.change_session(&session, (module, order), input, cutoff, false, || Ok(()))
            .await
    }

    async fn change_session(
        &self,
        session: &OriginSession,
        (module, order): (&str, ChangeOrder),
        input: OriginRequest,
        cutoff: Instant,
        checked: bool,
        before_handoff: impl FnOnce() -> Result<(), LinkError>,
    ) -> Result<Vec<u8>, LinkError> {
        let not_sent = |timed_out| LinkError::NotSent { timed_out };
        let method = match &input {
            OriginRequest::Framed { head, .. } => method(head),
            OriginRequest::Unary { body, .. } => method(body),
        };
        before_handoff()?;
        let now = Instant::now();
        if now >= cutoff {
            return Err(not_sent(true));
        }
        // Changes of one module keep the order the app made them in, as the
        // pieces of an upload need. A slow module doesn't hold back another.
        let order = match order {
            ChangeOrder::Now => cortexkit_fed_client::ChangeOrder::Now,
            ChangeOrder::InTurn => cortexkit_fed_client::ChangeOrder::InTurn(module.to_owned()),
        };
        // Once the client can dispatch the change, only its durable verdict
        // says whether it ran. Losing the route is no longer a cancellation.
        let answer = self
            .coordinator
            .call_mutating_with_verdict(
                session,
                module,
                input,
                order,
                library_deadline_ms(cutoff - now),
            )
            .await;
        // A vault hold refusal still names an offered operation; let it reach
        // `change_answer` as the module's refusal instead of a lost offer.
        if checked
            && let Ok((reply, _)) = &answer
            && catalog::unexposed(reply)
            && !catalog::vault_hold_reply(reply)
        {
            return Err(LinkError::OperationNotShared);
        }
        change_answer(self.peer, answer, Instant::now() >= cutoff, &method)
    }

    pub(in crate::runtime) async fn watch(
        self: &Arc<Self>,
        module: &str,
        method: &str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> Result<Watch, LinkError> {
        self.watch_inner(module, method, params, deadline, None)
            .await
    }

    pub(in crate::runtime) async fn watch_presence(
        self: &Arc<Self>,
        ready: bool,
        deadline: Duration,
    ) -> Result<Watch, LinkError> {
        self.watch_inner(
            presence::MODULE,
            presence::METHOD,
            presence::SHARED.to_vec(),
            deadline,
            Some(ready),
        )
        .await
    }

    async fn watch_inner(
        self: &Arc<Self>,
        module: &str,
        method: &str,
        params: Vec<u8>,
        deadline: Duration,
        review_ready: Option<bool>,
    ) -> Result<Watch, LinkError> {
        let cutoff = Instant::now() + deadline;
        let Some((holder, generation, route)) = self.start() else {
            return Err(LinkError::CannotBeReached);
        };
        let stream_route = route.clone();
        let presence =
            presence::Subscriptions::for_request(&route.borrow(), module, method, &params);
        let (opened, claim) = tokio::select! {
            biased;
            () = lost(route, generation) => Err(LinkError::CannotBeReached),
            opened = async {
                // A cancelled typed watch keeps its claim until the peer ends
                // it or the session goes away. The next open has its own cutoff.
                let claim = match (&presence, review_ready) {
                    (Some(presence), Some(_)) => Some(presence.claim(cutoff).await?),
                    _ => None,
                };
                let opened = self.open_on(&holder, (module, method, params), cutoff, presence, review_ready).await?;
                Ok((opened, claim))
            } => opened,
        }?;
        let (opened, mode, retry, session) = match opened {
            OpenWatch::Plain(watch) => (watch, None, None, None),
            OpenWatch::Presence(opened) => (
                opened.watch,
                Some(opened.mode),
                opened.retry,
                Some(opened.session),
            ),
        };
        Ok(Watch {
            peer: self.peer,
            watch: Some(opened),
            retry,
            lost: Box::pin(lost(stream_route, generation)),
            finished: false,
            reviewed_offer: None,
            mode,
            delivered_mode: None,
            private_presence: review_ready.is_some(),
            session,
            claim,
            reply: (mode.is_some_and(PresenceWatchMode::reviews) && review_ready == Some(true))
                .then(|| ReplyWatch::new(self, generation)),
        })
    }

    async fn open_on(
        &self,
        holder: &ReconnectingSession<FedStore>,
        request: (&str, &str, Vec<u8>),
        cutoff: Instant,
        presence: Option<presence::Subscriptions>,
        review_ready: Option<bool>,
    ) -> Result<OpenWatch, LinkError> {
        let private = review_ready.is_some();
        let (module, method, params) = request;
        loop {
            let session = self.session(holder, cutoff).await?;
            if let Some(subscriptions) = &presence {
                // A cached refusal is useful only on the exact session that
                // sent it. Its open returns SessionClosed after replacement;
                // the installed session then gets its own hello decision.
                if let Some(opened) = subscriptions.reopen(self.peer, cutoff, private).await? {
                    return Ok(OpenWatch::Presence(opened));
                }
                match subscriptions
                    .on_session(
                        self.peer,
                        session,
                        review_ready.unwrap_or(false),
                        cutoff,
                        private,
                    )
                    .await
                {
                    Ok(opened) => return Ok(OpenWatch::Presence(opened)),
                    // This open wrote nothing. Only a fresh session can be used.
                    Err(cortexkit_fed_client::WatchError::SessionClosed) => continue,
                    Err(error) => return Err(presence::end_error(self.peer, error, private)),
                }
            }
            // The library's opening waits on its own lock and queue timeout
            // and takes no deadline, so the cutoff bounds it here.
            let opening = session.open_watch(module, method, params.clone());
            match timeout_at(cutoff, opening).await {
                Err(_) => return Err(LinkError::TimedOut),
                Ok(Ok(watch)) => return Ok(OpenWatch::Plain(watch)),
                // The session closed before the subscription was written, so
                // nothing was sent: wait for the next one within the cutoff.
                Ok(Err(cortexkit_fed_client::WatchError::SessionClosed)) => {}
                Ok(Err(error)) => return Err(watch_error(self.peer, error)),
            }
        }
    }

    /// The current or next live session, until the cutoff.
    async fn session(
        &self,
        holder: &ReconnectingSession<FedStore>,
        cutoff: Instant,
    ) -> Result<OriginSession, LinkError> {
        match timeout_at(cutoff, holder.session()).await {
            Err(_) => {
                let (error, diagnostic) = session_cutoff_error(holder.status());
                if let Some(name) = diagnostic {
                    // Version mismatches are diagnosed per peer. Other away
                    // diagnostics only need the library's reason code.
                    let peer = matches!(error, LinkError::AppTooOld | LinkError::ComputerTooOld)
                        .then_some(self.peer);
                    self.log_no_session(name, peer);
                }
                Err(error)
            }
            Ok(Ok(session)) => {
                *self.session_error.lock().unwrap() = None;
                Ok(session)
            }
            Ok(Err(error)) => {
                self.log_no_session(coordinator_error_name(&error), Some(self.peer));
                Err(LinkError::CannotBeReached)
            }
        }
    }

    fn log_no_session(&self, name: &'static str, peer: Option<PublicKey>) {
        let mut last = self.session_error.lock().unwrap();
        if *last != Some(name) {
            let peer = peer.map(|key| tracing::field::display(key.fingerprint()));
            tracing::warn!(peer, error = name, "No session with a paired computer");
            *last = Some(name);
        }
    }
}

fn is_removal(status: &LinkStatus) -> bool {
    matches!(status, LinkStatus::Away(AwayReason::RemovedByComputer))
}

async fn wait_for_removal(holder: &ReconnectingSession<FedStore>) {
    let mut status = holder.status();
    while !is_removal(&status) {
        status = holder.wait_for_status_change(&status).await;
    }
}

fn session_cutoff_error(status: LinkStatus) -> (LinkError, Option<&'static str>) {
    match status {
        LinkStatus::Away(AwayReason::NoCommonVersion(OlderSide::Us)) => {
            (LinkError::AppTooOld, Some("AppTooOld"))
        }
        LinkStatus::Away(AwayReason::NoCommonVersion(OlderSide::Them)) => {
            (LinkError::ComputerTooOld, Some("ComputerTooOld"))
        }
        LinkStatus::Away(AwayReason::RemovedByComputer) => {
            (LinkError::CannotBeReached, Some("removed_by_computer"))
        }
        LinkStatus::Away(AwayReason::AccountUnreachable) => {
            (LinkError::CannotBeReached, Some("account_unreachable"))
        }
        _ => (LinkError::CannotBeReached, None),
    }
}

/// Answers once the link has moved off `generation`: it has a new holder, or
/// none. A closed sender means the link itself is gone, which counts too.
async fn lost(mut route: watch::Receiver<Route>, generation: u64) {
    let _ = route
        .wait_for(|route| route.generation() != generation)
        .await;
}

/// The library's deadline for the time left before the cutoff, rounded up to
/// whole milliseconds so that it never fires before the cutoff does.
pub(in crate::runtime) fn library_deadline_ms(left: Duration) -> u64 {
    let ms = left.as_nanos().div_ceil(1_000_000);
    u64::try_from(ms)
        .unwrap_or(u64::MAX)
        .clamp(MIN_DEADLINE_MS, MAX_DEADLINE_MS)
}

fn method(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|body| body.get("method")?.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The stream behind `crate::LinkWatch`.
pub(in crate::runtime) struct Watch {
    peer: PublicKey,
    watch: Option<cortexkit_fed_client::Watch>,
    retry: Option<presence::Retry>,
    lost: Pin<Box<dyn Future<Output = ()> + Send>>,
    finished: bool,
    reviewed_offer: Option<Arc<AtomicBool>>,
    mode: Option<PresenceWatchMode>,
    delivered_mode: Option<PresenceWatchMode>,
    private_presence: bool,
    session: Option<Arc<OriginSession>>,
    claim: Option<tokio::sync::OwnedMutexGuard<()>>,
    reply: Option<ReplyWatch>,
}

impl Stream for Watch {
    type Item = Result<Vec<u8>, LinkError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.finished {
            return Poll::Ready(None);
        }
        if self.private_presence && self.lost.as_mut().poll(cx).is_ready() {
            self.finish();
            return Poll::Ready(Some(Err(LinkError::CannotBeReached)));
        }
        // What the library already holds comes first: queued notices, then a
        // terminal that already arrived. Only an empty, open stream ends
        // because the link lost its holder.
        let peer = self.peer;
        if let Some(watch) = self.watch.as_mut() {
            match Pin::new(watch).poll_next(cx) {
                Poll::Ready(Some(Ok(body))) => {
                    self.retry = None;
                    self.delivered_mode = self.mode;
                    let this = &mut *self;
                    if let (Some(reply), Some(session)) = (&mut this.reply, &this.session) {
                        reply.delivered(session);
                    }
                    return Poll::Ready(Some(Ok(body)));
                }
                Poll::Ready(Some(Err(cortexkit_fed_client::WatchError::Refused { code })))
                    if code == "fed_bad_request" && self.retry.is_some() =>
                {
                    // Only a peer refusing to open the subscription can
                    // trigger a retry. The module may return the same code
                    // after accepting the stream, but then the error stands.
                    self.watch = None;
                    self.session = None;
                }
                Poll::Ready(Some(Err(error))) => {
                    self.session = None;
                    self.finish();
                    let error = presence::end_error(peer, error, self.private_presence);
                    let error = match &self.reviewed_offer {
                        Some(offer) => catalog::checked_error(error, Some(offer)),
                        None => error,
                    };
                    return Poll::Ready(Some(Err(error)));
                }
                Poll::Ready(None) => {
                    self.session = None;
                    self.finish();
                    return Poll::Ready(None);
                }
                Poll::Pending => {}
            }
        }
        match self.lost.as_mut().poll(cx) {
            Poll::Ready(()) => {
                self.finish();
                Poll::Ready(Some(Err(LinkError::CannotBeReached)))
            }
            Poll::Pending => {
                if self.watch.is_none()
                    && let Some(retry) = &mut self.retry
                {
                    let result = std::task::ready!(retry.as_mut().poll(cx));
                    self.retry = None;
                    match result {
                        Ok(opened) => {
                            if !opened.mode.reviews() {
                                self.reply = None;
                            }
                            self.watch = Some(opened.watch);
                            self.mode = Some(opened.mode);
                            self.session = Some(opened.session);
                            self.retry = opened.retry;
                            return self.poll_next(cx);
                        }
                        Err(error) => {
                            self.finish();
                            return Poll::Ready(Some(Err(error)));
                        }
                    }
                }
                Poll::Pending
            }
        }
    }
}

impl Watch {
    pub(in crate::runtime) fn delivered_presence_mode(&self) -> Option<PresenceWatchMode> {
        self.delivered_mode
    }

    pub(in crate::runtime) fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        self.reply.as_ref()?.route()
    }

    fn finish(&mut self) {
        self.finished = true;
        self.reply = None;
        if let (Some(watch), Some(session), Some(claim)) =
            (self.watch.take(), self.session.take(), self.claim.take())
        {
            presence::drain(session, watch, claim);
        }
        self.retry = None;
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests;
