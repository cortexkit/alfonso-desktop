//! A paired computer played by the test. It admits this desktop's ordinary
//! sessions on loopback addresses and answers only when a test tells it to,
//! so a test decides when a catalog, a read's terminal or a watch's frames
//! reach the desktop. It records every dial, every admitted session and every
//! frame it receives, per address, so a test can say what reached it, where,
//! and how many times.
//!
//! Callosum exports no serving peer an app can use, so this one is built from
//! the library's own pieces: Noise `respond`, `exchange_hello` and a
//! `SessionDriver`, as the library's own tests build theirs.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use fed_core::{
    frame::{
        CallFrameKind, CallSurface, EffectRef, EffectStatusKind, FedFrame, FedHeader,
        HelloAnnouncement, encode_frame, subscription_header,
    },
    profile::{DEFAULT_KEEPALIVE_MS, DEFAULT_MAX_BODY_BYTES, DEFAULT_MAX_IN_FLIGHT},
    session::{
        FEATURE_EFFECTS_V1, FEATURE_MGMT_V1, FEATURE_SUBSCRIBE_V1, HelloParams, OutboundFrame,
        SessionDriver, SessionEvent, SessionHandle, call_frame_header, catalog_header,
        effect_status_result_header, encode_hello, exchange_hello_announcing,
    },
    transport::respond,
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, watch},
    task::AbortHandle,
};

use super::*;

mod tests;

/// The module the peer's catalog lists, with one read and one watch.
pub(super) const MODULE: &str = "alfonso";
pub(super) const READ: &str = "status.read";
pub(super) const FOLLOW: &str = "events.follow";
/// The ledger epoch every session of the peer announces.
pub(super) const EPOCH: &str = "test-peer-ledger-epoch";

pub(super) struct Peer {
    identity: Arc<DeviceKeypair>,
    desktop: PublicKey,
    shared: Arc<Shared>,
    admitted: mpsc::UnboundedSender<Session>,
    sessions: mpsc::UnboundedReceiver<Session>,
    listeners: Mutex<HashMap<String, AbortHandle>>,
}

struct Shared {
    incarnation: String,
    options: Mutex<Options>,
    // The library ignores a catalog whose generation is not above every one it
    // applied for this peer's incarnation, on any session. One counter across
    // the peer's sessions keeps each new session's catalog applicable.
    generation: AtomicU64,
    log: watch::Sender<Log>,
    tasks: Mutex<Vec<AbortHandle>>,
}

#[derive(Clone, Copy)]
struct Options {
    effects: bool,
    presence_review: bool,
    presence_result: bool,
    watch_limit: u64,
    catalog_on_admission: bool,
    answer_unsubscribe: bool,
    machine_id: Option<&'static str>,
    /// The one version of the protocol the peer speaks, if not this app's.
    version: Option<u64>,
}

/// Everything that reached the peer, in arrival order.
#[derive(Clone, Debug, Default)]
pub(super) struct Log {
    /// The address of each accepted TCP connection.
    pub(super) dials: Vec<String>,
    /// The address of each session that passed Noise and hello, by session index.
    pub(super) admitted: Vec<String>,
    /// The indexes of sessions whose transport has closed.
    pub(super) closed: Vec<usize>,
    pub(super) frames: Vec<Received>,
}

#[derive(Clone, Debug)]
pub(super) struct Received {
    pub(super) address: String,
    pub(super) session: usize,
    pub(super) frame: Inbound,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Inbound {
    Catalog {
        generation: u64,
        body: Vec<u8>,
    },
    Call(Call),
    Cancel(EffectRef),
    /// The desktop asks what became of a change.
    Asked(EffectRef),
    Subscribe(Subscribe),
    Unsubscribe(u64),
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub(super) effect: EffectRef,
    pub(super) module: String,
    pub(super) management: bool,
    pub(super) deadline_ms: u64,
    pub(super) body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Subscribe {
    pub(super) id: u64,
    pub(super) module: String,
    pub(super) op: String,
    pub(super) params: Vec<u8>,
}

impl Log {
    pub(super) fn dials_at(&self, address: &str) -> usize {
        self.dials.iter().filter(|dial| *dial == address).count()
    }

    pub(super) fn sessions_at(&self, address: &str) -> usize {
        self.admitted.iter().filter(|seen| *seen == address).count()
    }

    pub(super) fn frames_at<'a>(&'a self, address: &'a str) -> impl Iterator<Item = &'a Inbound> {
        self.frames
            .iter()
            .filter(move |received| received.address == address)
            .map(|received| &received.frame)
    }

    pub(super) fn calls(&self) -> Vec<&Call> {
        self.frames
            .iter()
            .filter_map(|received| match &received.frame {
                Inbound::Call(call) => Some(call),
                _ => None,
            })
            .collect()
    }
}

impl Peer {
    /// A peer that admits only `desktop`, offering management and watches.
    pub(super) fn new(desktop: PublicKey) -> Self {
        let (admitted, sessions) = mpsc::unbounded_channel();
        Self {
            identity: Arc::new(DeviceKeypair::generate().unwrap()),
            desktop,
            shared: Arc::new(Shared {
                incarnation: uuid::Uuid::new_v4().to_string(),
                options: Mutex::new(Options {
                    effects: false,
                    presence_review: false,
                    presence_result: false,
                    watch_limit: 4,
                    catalog_on_admission: true,
                    answer_unsubscribe: true,
                    machine_id: None,
                    version: None,
                }),
                generation: AtomicU64::new(0),
                log: watch::Sender::new(Log::default()),
                tasks: Mutex::default(),
            }),
            admitted,
            sessions,
            listeners: Mutex::default(),
        }
    }

    pub(super) fn key(&self) -> PublicKey {
        self.identity.public()
    }

    pub(super) fn announce_machine_id(&self, id: &'static str) {
        self.shared.options().machine_id = Some(id);
    }

    /// Sessions admitted from now on also offer `effects-v1`, as a person's
    /// real computers do.
    pub(super) fn offer_effects(&self) {
        self.shared.options().effects = true;
    }

    /// Only subsequent sessions see the changed hello.
    pub(super) fn announce_presence_review(&self, announces: bool) {
        self.shared.options().presence_review = announces;
    }

    pub(super) fn announce_presence_result(&self, announces: bool) {
        self.shared.options().presence_result = announces;
    }

    /// From now on the peer speaks only this version of the protocol.
    pub(super) fn speak(&self, version: Option<u64>) {
        self.shared.options().version = version;
    }

    /// Sessions admitted from now on advertise this many open watches.
    pub(super) fn limit_watches(&self, limit: u64) {
        self.shared.options().watch_limit = limit;
    }

    /// Sessions admitted from now on send no catalog until the test does.
    pub(super) fn hold_catalog(&self) {
        self.shared.options().catalog_on_admission = false;
    }

    /// From now on an unsubscribe is recorded but its end is sent only by
    /// `Session::end_unsubscribed`.
    pub(super) fn hold_unsubscribe_ends(&self) {
        self.shared.options().answer_unsubscribe = false;
    }

    /// Start accepting dials on a new loopback address.
    pub(super) async fn listen(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let task = tokio::spawn({
            let (identity, desktop) = (self.identity.clone(), self.desktop);
            let (shared, admitted) = (self.shared.clone(), self.admitted.clone());
            let address = address.clone();
            async move {
                loop {
                    let Ok((tcp, _)) = listener.accept().await else {
                        return;
                    };
                    shared
                        .log
                        .send_modify(|log| log.dials.push(address.clone()));
                    let admit = tokio::spawn(admit(
                        tcp,
                        address.clone(),
                        identity.clone(),
                        desktop,
                        shared.clone(),
                        admitted.clone(),
                    ));
                    shared.track(admit.abort_handle());
                }
            }
        });
        self.shared.track(task.abort_handle());
        self.listeners
            .lock()
            .unwrap()
            .insert(address.clone(), task.abort_handle());
        address
    }

    /// Close an address, so a dial to it is refused and recorded nowhere.
    pub(super) fn stop(&self, address: &str) {
        if let Some(task) = self.listeners.lock().unwrap().remove(address) {
            task.abort();
        }
    }

    /// The next admitted session, in admission order.
    pub(super) async fn session(&mut self) -> Session {
        timeout(LIMIT, self.sessions.recv())
            .await
            .expect("the peer admitted no session")
            .unwrap()
    }

    pub(super) fn log(&self) -> Log {
        self.shared.log.borrow().clone()
    }

    /// Wait until the record satisfies `what`, and return it.
    pub(super) async fn wait_for(&self, what: impl FnMut(&Log) -> bool) -> Log {
        timeout(LIMIT, self.shared.log.subscribe().wait_for(what))
            .await
            .expect("the peer's record never reached the expected state")
            .unwrap()
            .clone()
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        for task in self.shared.tasks.lock().unwrap().drain(..) {
            task.abort();
        }
    }
}

impl Shared {
    fn options(&self) -> std::sync::MutexGuard<'_, Options> {
        self.options.lock().unwrap()
    }

    fn track(&self, task: AbortHandle) {
        self.tasks.lock().unwrap().push(task);
    }

    fn hello(&self) -> (HelloParams, Options) {
        let options = *self.options();
        let mut features = vec![FEATURE_MGMT_V1, FEATURE_SUBSCRIBE_V1];
        if options.effects {
            features.push(FEATURE_EFFECTS_V1);
        }
        if options.presence_review {
            features.push("presence-review-v1");
        }
        if options.presence_result {
            features.push("presence-result-v1");
        }
        let params = HelloParams {
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            max_subscriptions: options.watch_limit,
            keepalive_interval_ms: DEFAULT_KEEPALIVE_MS,
            incarnation: self.incarnation.clone(),
            ledger_epoch: EPOCH.into(),
            device_name: "Test computer".into(),
            app_version: None,
            features: features.into_iter().map(str::to_owned).collect(),
            connection_attempt_id: None,
            quantum_safe_link: true,
        };
        (params, options)
    }
}

async fn admit(
    mut tcp: TcpStream,
    address: String,
    identity: Arc<DeviceKeypair>,
    desktop: PublicKey,
    shared: Arc<Shared>,
    admitted: mpsc::UnboundedSender<Session>,
) {
    // Only this desktop's key is pinned, as on a real computer it paired with.
    let Ok(mut noise) = respond(&mut tcp, identity, &[desktop]).await else {
        return;
    };
    let (params, options) = shared.hello();
    if let Some(version) = options.version {
        let hello = encode_hello(&params, &HelloAnnouncement::default());
        let mut hello: Value = serde_json::from_slice(&hello).unwrap();
        hello["versions"] = json!([version]);
        let frame = encode_frame(&serde_json::to_vec(&hello).unwrap(), &[]).unwrap();
        if noise.send_all(&mut tcp, &frame).await.is_ok() {
            // The desktop closes the connection once it has read the hello.
            let _ = tokio::io::copy(&mut tcp, &mut tokio::io::sink()).await;
        }
        return;
    }
    let announcement = HelloAnnouncement {
        machine_id: options.machine_id.map(str::to_owned),
        ..Default::default()
    };
    let Ok(negotiated) =
        exchange_hello_announcing(&mut tcp, &mut noise, &params, &announcement).await
    else {
        return;
    };
    let (driver, handle, events) = SessionDriver::new(tcp, noise, negotiated, params);
    let driver = tokio::spawn(driver.run()).abort_handle();
    shared.track(driver.clone());
    let mut index = 0;
    shared.log.send_modify(|log| {
        index = log.admitted.len();
        log.admitted.push(address.clone());
    });
    let (frames_in, frames) = mpsc::unbounded_channel();
    let watches = Arc::new(Mutex::new(HashMap::new()));
    let route = tokio::spawn(route(
        Arrival {
            address: address.clone(),
            index,
            frames: frames_in,
        },
        events,
        handle.clone(),
        watches.clone(),
        shared.clone(),
    ));
    shared.track(route.abort_handle());
    let session = Session {
        address,
        index,
        handle,
        frames,
        watches,
        shared,
        driver,
    };
    if options.catalog_on_admission {
        session.send_catalog().await;
    }
    let _ = admitted.send(session);
}

struct Arrival {
    address: String,
    index: usize,
    frames: mpsc::UnboundedSender<Inbound>,
}

// Read the session's events: record each frame, hand it to the test's
// `Session`, and answer an unsubscribe unless the test holds those answers.
async fn route(
    arrival: Arrival,
    mut events: mpsc::Receiver<SessionEvent>,
    handle: SessionHandle,
    watches: Watches,
    shared: Arc<Shared>,
) {
    while let Some(event) = events.recv().await {
        let frame = match event {
            SessionEvent::Frame(frame) | SessionEvent::CatalogFrame { frame, .. } => frame,
            SessionEvent::Closed(_) => break,
            _ => continue,
        };
        let frame = inbound(frame);
        if let Inbound::Subscribe(subscribe) = &frame {
            watches.lock().unwrap().insert(subscribe.id, false);
        }
        shared.log.send_modify(|log| {
            log.frames.push(Received {
                address: arrival.address.clone(),
                session: arrival.index,
                frame: frame.clone(),
            });
        });
        let answer = shared.options().answer_unsubscribe;
        if let (Inbound::Unsubscribe(id), true) = (&frame, answer) {
            // A session closing meanwhile loses this end with everything else.
            let _ = end_unsubscribed(&handle, &watches, *id).await;
        }
        let _ = arrival.frames.send(frame);
    }
    shared.log.send_modify(|log| log.closed.push(arrival.index));
}

fn inbound(frame: FedFrame) -> Inbound {
    match frame.header {
        FedHeader::Catalog { generation } => Inbound::Catalog {
            generation,
            body: frame.body,
        },
        FedHeader::Call {
            effect,
            module,
            surface,
            deadline_ms,
            ..
        } => Inbound::Call(Call {
            effect,
            module,
            management: surface == CallSurface::Management,
            deadline_ms,
            body: frame.body,
        }),
        FedHeader::CallCancel { effect } => Inbound::Cancel(effect),
        FedHeader::EffectStatus { effect } => Inbound::Asked(effect),
        FedHeader::Subscribe { id, module, op } => Inbound::Subscribe(Subscribe {
            id,
            module,
            op,
            params: frame.body,
        }),
        FedHeader::Unsubscribe { id } => Inbound::Unsubscribe(id),
        header => Inbound::Other(format!("{header:?}")),
    }
}

/// Whether each watch the desktop subscribed has been opened, by id. A watch
/// leaves the map once the peer sends its terminal.
type Watches = Arc<Mutex<HashMap<u64, bool>>>;

/// One admitted session, as the peer's side of it.
pub(super) struct Session {
    pub(super) address: String,
    pub(super) index: usize,
    handle: SessionHandle,
    frames: mpsc::UnboundedReceiver<Inbound>,
    watches: Watches,
    shared: Arc<Shared>,
    driver: AbortHandle,
}

impl Session {
    /// The next frame the desktop sent on this session.
    pub(super) async fn next(&mut self) -> Inbound {
        timeout(LIMIT, self.frames.recv())
            .await
            .expect("the desktop sent nothing")
            .expect("the session closed")
    }

    /// The next read, passing over the desktop's own catalog.
    pub(super) async fn call(&mut self) -> Call {
        loop {
            match self.next().await {
                Inbound::Call(call) => return call,
                Inbound::Catalog { .. } => {}
                other => panic!("expected a read, got {other:?}"),
            }
        }
    }

    /// The next subscribe, passing over the desktop's own catalog.
    pub(super) async fn subscribe(&mut self) -> Subscribe {
        loop {
            match self.next().await {
                Inbound::Subscribe(subscribe) => return subscribe,
                Inbound::Catalog { .. } => {}
                other => panic!("expected a subscribe, got {other:?}"),
            }
        }
    }

    /// Send the catalog at the next generation of the peer's counter.
    pub(super) async fn send_catalog(&self) -> u64 {
        let generation = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.send_catalog_at(generation).await;
        generation
    }

    /// Send the catalog at a chosen generation, for example one the desktop
    /// has already seen, which it then ignores.
    pub(super) async fn send_catalog_at(&self, generation: u64) {
        let body = json!({"modules": [{
            "module_id": MODULE,
            "module_version": "1",
            "management": {"operations": [
                {"name": READ, "kind": "query"},
                {"name": FOLLOW, "kind": "query", "delivery": "watch"},
            ]},
        }]});
        self.send_catalog_body(generation, &body).await;
    }

    pub(super) async fn send_catalog_body(&self, generation: u64, body: &Value) {
        self.send(
            catalog_header(generation),
            serde_json::to_vec(body).unwrap(),
        )
        .await;
    }

    pub(super) async fn respond(&self, call: &Call, body: &[u8]) {
        self.terminal(call, "response", body, false).await;
    }

    pub(super) async fn error(&self, call: &Call, body: &[u8], binary: bool) {
        self.terminal(call, "error", body, binary).await;
    }

    /// Tell what became of a change: the answer it ended with, or that the
    /// peer, whose record of changes is complete, never saw it.
    pub(super) async fn outcome(&self, effect: &EffectRef, answer: Option<&[u8]>) {
        let (status, kind) = match answer {
            Some(_) => (EffectStatusKind::Recorded, Some(CallFrameKind::Response)),
            None => (EffectStatusKind::NotFound, None),
        };
        let header = effect_status_result_header(
            &effect.incarnation,
            effect.seq,
            EPOCH,
            status,
            kind,
            false,
            true,
        );
        self.send(header, answer.unwrap_or_default().to_vec()).await;
    }

    async fn terminal(&self, call: &Call, kind: &str, body: &[u8], binary: bool) {
        let header = call_frame_header(
            &call.effect.incarnation,
            call.effect.seq,
            kind,
            binary,
            true,
            false,
        );
        self.send(header, body.to_vec()).await;
    }

    pub(super) async fn open(&self, id: u64) {
        self.watches.lock().unwrap().insert(id, true);
        self.send(watch_header(FedHeader::Open { id }), vec![])
            .await;
    }

    pub(super) async fn notice(&self, id: u64, body: &[u8]) {
        self.send(watch_header(FedHeader::Notice { id }), body.to_vec())
            .await;
    }

    /// End an open watch. "completed" and "unsubscribed" are clean ends.
    pub(super) async fn end(&self, id: u64, reason: &str, body: &[u8]) {
        self.watches.lock().unwrap().remove(&id);
        let header = watch_header(FedHeader::End {
            id,
            reason: reason.into(),
        });
        self.send(header, body.to_vec()).await;
    }

    /// Refuse a watch that has not been opened.
    pub(super) async fn refuse(&self, id: u64, code: &str) {
        self.watches.lock().unwrap().remove(&id);
        let header = watch_header(FedHeader::SubscriptionRefused {
            id,
            code: code.into(),
        });
        self.send(header, vec![]).await;
    }

    /// Answer an unsubscribe the peer was told to hold.
    pub(super) async fn end_unsubscribed(&self, id: u64) {
        assert!(
            end_unsubscribed(&self.handle, &self.watches, id).await,
            "the peer's session refused a frame"
        );
    }

    /// Drop the transport at once, with no farewell, as a computer that
    /// loses its network does.
    pub(super) fn kill(&self) {
        self.handle.fence();
        self.driver.abort();
    }
}

// The desktop's reader closes the whole session on a watch frame out of
// order, so a watch that was never opened is opened before its end. Answers
// whether the frames were queued.
async fn end_unsubscribed(handle: &SessionHandle, watches: &Watches, id: u64) -> bool {
    let Some(opened) = watches.lock().unwrap().remove(&id) else {
        return true;
    };
    if !opened && !send(handle, watch_header(FedHeader::Open { id }), vec![]).await {
        return false;
    }
    let end = FedHeader::End {
        id,
        reason: "unsubscribed".into(),
    };
    send(handle, watch_header(end), vec![]).await
}

fn watch_header(header: FedHeader) -> Vec<u8> {
    subscription_header(&header).unwrap()
}

/// Queue one frame; false if the session is gone.
async fn send(handle: &SessionHandle, header_json: Vec<u8>, body: Vec<u8>) -> bool {
    matches!(
        timeout(LIMIT, handle.send(OutboundFrame { header_json, body })).await,
        Ok(Ok(()))
    )
}

impl Session {
    async fn send(&self, header_json: Vec<u8>, body: Vec<u8>) {
        assert!(
            send(&self.handle, header_json, body).await,
            "the peer's session refused a frame"
        );
    }
}
