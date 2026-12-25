//! The test peer against Callosum's client, driven directly. These show the
//! peer does what the library requires of a paired computer, and that every
//! reply it can send reaches the library as sent, without closing the session.

use cortexkit_fed_client::{
    ClientCoordinator, LeafDialConfig, OriginCallError, OriginSession, ReconnectingSession,
    Terminal, WatchError,
};
use fed_core::frame::{CallFrameKind, CallSurface};
use futures_util::StreamExt;

use super::*;

struct Desktop {
    fixture: Fixture,
    key: Arc<DeviceKeypair>,
    coordinator: Arc<ClientCoordinator<FedStore>>,
}

impl Desktop {
    fn new() -> Self {
        let fixture = Fixture::new();
        Self {
            key: Arc::new(DeviceKeypair::generate().unwrap()),
            coordinator: Arc::new(ClientCoordinator::new(fixture.store.clone())),
            fixture,
        }
    }

    // In the app only a granted pairing pins a key, and the library's dial
    // refuses a computer whose key is not pinned.
    fn pin(&self, peer: &Peer) {
        self.fixture
            .store
            .write(|tx| {
                tx.execute("INSERT INTO pins (peer) VALUES (?1)", [peer.key().to_hex()])
                    .map_err(crate::store::backend)?;
                Ok(())
            })
            .unwrap();
    }

    fn link(&self, peer: &Peer, direct: Vec<String>) -> ReconnectingSession<FedStore> {
        self.coordinator
            .reconnect_leaf(LeafDialConfig {
                direct: direct.into(),
                ..LeafDialConfig::new(self.key.clone(), "Desktop".into(), peer.key())
            })
            .unwrap()
    }

    async fn read(
        &self,
        session: &OriginSession,
        body: &[u8],
    ) -> Result<Terminal, OriginCallError> {
        self.coordinator
            .call_unary(
                session,
                MODULE,
                CallSurface::Management,
                body.to_vec(),
                DEADLINE_MS,
            )
            .await
    }
}

const DEADLINE_MS: u64 = 60_000;

fn read_body() -> Vec<u8> {
    serde_json::to_vec(&json!({"method": READ, "params": {"agent": "planner"}})).unwrap()
}

fn watch_params() -> Vec<u8> {
    br#"{"agent":"planner"}"#.to_vec()
}

async fn within<T>(work: impl Future<Output = T>) -> T {
    timeout(LIMIT, work)
        .await
        .expect("the desktop did not finish in time")
}

/// Dial the peer at one address and wait for the published session and the
/// peer's side of it.
async fn connected(
    desktop: &Desktop,
    peer: &mut Peer,
) -> (
    String,
    ReconnectingSession<FedStore>,
    OriginSession,
    Session,
) {
    let address = peer.listen().await;
    desktop.pin(peer);
    let link = desktop.link(peer, vec![address.clone()]);
    let session = within(link.session()).await.unwrap();
    let far = peer.session().await;
    assert_eq!(far.address, address);
    (address, link, session, far)
}

#[tokio::test]
async fn reconnect_leaf_reaches_the_peer_reads_once_and_follows_a_watch_to_its_end() {
    let desktop = Desktop::new();
    let mut peer = Peer::new(desktop.key.public());
    let (address, link, session, mut far) = connected(&desktop, &mut peer).await;
    within(session.wait_for_catalog_change(None)).await.unwrap();

    let body = read_body();
    let (reply, ()) = tokio::join!(desktop.read(&session, &body), async {
        let call = far.call().await;
        assert_eq!(call.module, MODULE);
        assert!(call.management);
        assert_eq!(call.deadline_ms, DEADLINE_MS);
        assert_eq!(call.body, body);
        far.respond(&call, br#"{"state":"idle"}"#).await;
    });
    let reply = reply.unwrap();
    assert_eq!(reply.kind, CallFrameKind::Response);
    assert!(!reply.binary);
    assert_eq!(reply.body, br#"{"state":"idle"}"#);

    let mut watch = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    let subscribe = far.subscribe().await;
    assert_eq!(subscribe.module, MODULE);
    assert_eq!(subscribe.op, FOLLOW);
    assert_eq!(subscribe.params, watch_params());
    far.open(subscribe.id).await;
    far.notice(subscribe.id, b"first").await;
    far.end(subscribe.id, "completed", b"").await;
    assert_eq!(within(watch.next()).await.unwrap().unwrap(), b"first");
    assert!(within(watch.next()).await.is_none());
    drop(watch);

    // Shutting the coordinator down closes the session, and nothing reaches
    // the peer after its session closed, so the record below is complete.
    drop(session);
    within(link.shutdown()).await;
    let log = peer.wait_for(|log| log.closed.contains(&far.index)).await;
    assert_eq!(log.dials_at(&address), 1);
    assert_eq!(log.sessions_at(&address), 1);
    assert_eq!(log.calls().len(), 1);
    let frames: Vec<_> = log.frames_at(&address).collect();
    assert_eq!(frames.len(), 3, "{frames:?}");
    assert!(matches!(frames[0], Inbound::Catalog { .. }));
    assert!(matches!(frames[1], Inbound::Call(call) if call.body == body));
    assert!(matches!(frames[2], Inbound::Subscribe(seen) if *seen == subscribe));
}

#[tokio::test]
async fn a_peer_offering_effects_reaches_a_session_and_a_read_with_no_send_log_rows() {
    let desktop = Desktop::new();
    let mut peer = Peer::new(desktop.key.public());
    peer.offer_effects();
    let (address, link, session, mut far) = connected(&desktop, &mut peer).await;
    within(session.wait_for_catalog_change(None)).await.unwrap();
    let body = read_body();
    let (reply, ()) = tokio::join!(desktop.read(&session, &body), async {
        let call = far.call().await;
        far.respond(&call, b"{}").await;
    });
    assert_eq!(reply.unwrap().body, b"{}");

    drop(session);
    within(link.shutdown()).await;
    let log = peer.wait_for(|log| log.closed.contains(&far.index)).await;
    // A peer offering effects-v1 makes the desktop ask, before it publishes
    // a session, about every earlier change whose outcome it never learned.
    // Reads leave no such record, so nothing beyond the read reached the peer.
    let frames: Vec<_> = log.frames_at(&address).collect();
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(matches!(frames[0], Inbound::Catalog { .. }));
    assert!(matches!(frames[1], Inbound::Call(_)));
}

#[tokio::test]
async fn each_reply_the_peer_sends_reaches_the_library_as_sent() {
    let desktop = Desktop::new();
    let mut peer = Peer::new(desktop.key.public());
    let (address, link, session, mut far) = connected(&desktop, &mut peer).await;
    let first = within(session.wait_for_catalog_change(None)).await.unwrap();
    let body = read_body();

    // Error terminals, readable and binary.
    let readable = br#"{"code":"not_found","message":"No such agent"}"#;
    for binary in [false, true] {
        let sent: &[u8] = if binary { b"\x00\xff" } else { readable };
        let (reply, ()) = tokio::join!(desktop.read(&session, &body), async {
            let call = far.call().await;
            far.error(&call, sent, binary).await;
        });
        let reply = reply.unwrap();
        assert_eq!(reply.kind, CallFrameKind::Error);
        assert_eq!(reply.binary, binary);
        assert_eq!(reply.body, sent);
    }

    // A read dropped before its terminal reaches the peer as a cancel.
    let call = {
        let read = desktop.read(&session, &body);
        tokio::pin!(read);
        tokio::select! {
            _ = &mut read => panic!("the read answered without a terminal"),
            call = far.call() => call,
        }
    };
    assert_eq!(far.next().await, Inbound::Cancel(call.effect.clone()));

    // A refusal, an end by the module's error, and an end with another reason.
    let mut refused = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    let id = far.subscribe().await.id;
    far.refuse(id, "not_exposed").await;
    assert!(matches!(
        within(refused.next()).await,
        Some(Err(WatchError::Refused { code })) if code == "not_exposed"
    ));
    assert!(within(refused.next()).await.is_none());
    let module_error = br#"{"code":"busy","message":"Try again later"}"#;
    for (reason, sent) in [("module_error", &module_error[..]), ("revoked", b"")] {
        let mut ended = within(session.open_watch(MODULE, FOLLOW, watch_params()))
            .await
            .unwrap();
        let id = far.subscribe().await.id;
        far.open(id).await;
        far.end(id, reason, sent).await;
        assert!(matches!(
            within(ended.next()).await,
            Some(Err(WatchError::Ended { reason: got, body })) if got == reason && body == sent
        ));
        assert!(within(ended.next()).await.is_none());
    }

    // A watch dropped before it was opened reaches the peer as an unsubscribe,
    // and the peer's end for it leaves the session usable.
    let unanswered = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    let id = far.subscribe().await.id;
    drop(unanswered);
    assert_eq!(far.next().await, Inbound::Unsubscribe(id));
    let (reply, ()) = tokio::join!(desktop.read(&session, &body), async {
        let call = far.call().await;
        far.respond(&call, b"{}").await;
    });
    assert_eq!(reply.unwrap().body, b"{}");

    // Killing the session ends an open watch after its delivered notice, and
    // a pending read; the link then dials the address it was given next.
    let mut open = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    far.notice(id, b"delivered").await;
    assert_eq!(within(open.next()).await.unwrap().unwrap(), b"delivered");
    let (reply, ()) = tokio::join!(desktop.read(&session, &body), async {
        far.call().await;
        far.kill();
    });
    assert!(matches!(reply, Err(OriginCallError::OutcomeUnknown { .. })));
    assert!(matches!(
        within(open.next()).await,
        Some(Err(WatchError::SessionClosed))
    ));
    assert!(matches!(
        within(session.wait_for_catalog_change(Some(u64::MAX))).await,
        Err(OriginCallError::SessionClosed)
    ));

    let next = peer.listen().await;
    peer.stop(&address);
    link.update_direct_candidates(vec![next.clone()].into());
    let replacement = within(link.session()).await.unwrap();
    let mut far = peer.session().await;
    assert_eq!(far.address, next);
    let second = within(replacement.wait_for_catalog_change(None))
        .await
        .unwrap();
    assert!(second.generation > first.generation);
    let (reply, ()) = tokio::join!(desktop.read(&replacement, &body), async {
        let call = far.call().await;
        far.respond(&call, b"{\"again\":true}").await;
    });
    assert_eq!(reply.unwrap().body, b"{\"again\":true}");
    let log = peer.log();
    assert_eq!((log.dials_at(&address), log.dials_at(&next)), (1, 1));
    assert_eq!((log.sessions_at(&address), log.sessions_at(&next)), (1, 1));
    assert!(
        log.frames
            .iter()
            .filter(|received| received.session == far.index)
            .all(|received| received.address == next)
    );
    within(link.shutdown()).await;
}

#[tokio::test]
async fn a_held_unsubscribe_end_keeps_the_watch_slot_until_the_peer_sends_it() {
    let desktop = Desktop::new();
    let mut peer = Peer::new(desktop.key.public());
    peer.limit_watches(1);
    peer.hold_unsubscribe_ends();
    peer.hold_catalog();
    let (address, link, session, mut far) = connected(&desktop, &mut peer).await;
    // A session is published before any catalog; only calls need one.
    assert!(session.applied_catalog().is_none());

    let first = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    let id = far.subscribe().await.id;
    let full = within(session.open_watch(MODULE, FOLLOW, watch_params())).await;
    assert!(matches!(full, Err(WatchError::Limit)));
    drop(first);
    assert_eq!(far.next().await, Inbound::Unsubscribe(id));
    let still_full = within(session.open_watch(MODULE, FOLLOW, watch_params())).await;
    assert!(matches!(still_full, Err(WatchError::Limit)));

    far.end_unsubscribed(id).await;
    // The desktop reads one session's frames in order, so once the catalog
    // sent after the end is applied, the end has been read too.
    let generation = far.send_catalog().await;
    let applied = within(session.wait_for_catalog_change(None)).await.unwrap();
    assert_eq!(applied.generation, generation);
    let _second = within(session.open_watch(MODULE, FOLLOW, watch_params()))
        .await
        .unwrap();
    assert!(far.subscribe().await.id > id);

    let subscribes = peer
        .log()
        .frames_at(&address)
        .filter(|frame| matches!(frame, Inbound::Subscribe(_)))
        .count();
    assert_eq!(subscribes, 2);
    within(link.shutdown()).await;
}
