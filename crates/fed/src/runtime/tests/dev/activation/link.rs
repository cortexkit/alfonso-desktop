//! Links to paired computers, through `FedRuntime`, against the test peer.
//! Each test waits on an event (a frame the peer recorded, a state the
//! runtime or the link published), with `LIMIT` only as a failure stop.

use std::{
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use fed_core::{
    profile::MAX_DEADLINE_MS,
    rdv::{PrivateSubnet, lower_pubkey_initiates},
};
use futures_util::{FutureExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{
    super::peer::{FOLLOW, Inbound, MODULE, Peer, READ, Session},
    *,
};
use crate::{ChangeOrder, Link, LinkError, LinkWatch, PairedComputer, PairingLoss};

mod catalog;
mod older_copy;
#[path = "../../../dev/link/presence_tests.rs"]
mod paired_presence_transport;
mod presence;

/// A deadline no test waits out: an answer that comes before `LIMIT` came
/// for its own reason, not because this deadline passed.
const LONG: Duration = Duration::from_secs(60);
/// The shortest real deadline that still lets a live session answer at once.
const BRIEF: Duration = Duration::from_millis(300);
/// For a read that has to be on the wire before it times out. On a computer
/// that runs every test at once, [`BRIEF`] can pass before the read is sent.
const HELD: Duration = Duration::from_secs(3);

async fn within<T>(work: impl Future<Output = T>) -> T {
    timeout(LIMIT, work)
        .await
        .expect("the link did not answer in time")
}

fn read_body() -> Vec<u8> {
    serde_json::to_vec(&json!({"method": READ, "params": {"agent": "planner"}})).unwrap()
}

async fn read(link: &Link, deadline: Duration) -> Result<Vec<u8>, LinkError> {
    link.call(MODULE, read_body(), deadline).await
}

async fn follow(link: &Link, deadline: Duration) -> Result<LinkWatch, LinkError> {
    link.watch(MODULE, FOLLOW, br#"{"agent":"planner"}"#.to_vec(), deadline)
        .await
}

fn lan(address: &str) -> Candidate {
    candidate(CandidateKind::Lan, Some(address))
}

fn served(key: PublicKey, candidates: Vec<Candidate>) -> RegistryRow {
    row(key, "Computer", &["fed-serve"], candidates)
}

// In the app only a granted pairing pins a key.
fn pin(fixture: &Fixture, key: PublicKey) {
    fixture
        .store
        .write(|tx| {
            tx.execute("INSERT INTO pins (peer) VALUES (?1)", [key.to_hex()])
                .map_err(crate::store::backend)?;
            Ok(())
        })
        .unwrap();
}

fn unpin(fixture: &Fixture, key: PublicKey) {
    fixture
        .store
        .write(|tx| {
            tx.execute("DELETE FROM pins WHERE peer = ?1", [key.to_hex()])
                .map_err(crate::store::backend)?;
            Ok(())
        })
        .unwrap();
}

fn grant(store: &crate::FedStore, target: PublicKey) {
    use cortexkit_fed_client::remote_pairing::{
        PairingReceipt, PairingRecord, PairingStart, RemotePairingStore,
    };
    use fed_core::remote_pair::{Attempt, Class, Window};

    let start = PairingStart {
        id: [1; 32],
        target,
        class: Class::App,
    };
    let receipt = PairingReceipt {
        start,
        attempt: Attempt {
            window: Window {
                id: [3; 16],
                generation: std::num::NonZeroU64::MIN,
            },
            transcript_hash: [5; 32],
        },
        matched_at: std::time::SystemTime::now(),
    };
    store.begin_pairing(start).unwrap();
    assert!(
        store
            .replace_pairing(
                &PairingRecord::Pending(start),
                Some(PairingRecord::Matched(receipt))
            )
            .unwrap()
    );
    assert!(
        store
            .commit_pairing_grant_with_machine_id(&receipt, Some(&[7; 16]))
            .unwrap()
    );
}

/// A joined desktop whose device list holds itself and one paired computer,
/// played by the peer, at one direct address.
struct World {
    fixture: Fixture,
    rdv: Rendezvous,
    runtime: FedRuntime,
    control: Control,
    own: PublicKey,
    peer: Peer,
    address: String,
    revision: u64,
}

impl World {
    async fn new() -> Self {
        Self::with_peer(Peer::new).await
    }

    async fn with_peer(make: impl FnOnce(PublicKey) -> Peer) -> Self {
        let fixture = Fixture::new();
        let mut rdv = Rendezvous::new().await;
        let own = install(&fixture);
        let peer = make(own);
        let address = peer.listen().await;
        pin(&fixture, peer.key());
        let runtime = fixture.runtime(&rdv);
        let mut control = hello(&mut rdv).await;
        let desktop = row(own, "This desktop", &[], vec![]);
        snapshot(
            &mut control,
            &[desktop, served(peer.key(), vec![lan(&address)])],
        )
        .await;
        assert_revision(&runtime, 1).await;
        Self {
            fixture,
            rdv,
            runtime,
            control,
            own,
            peer,
            address,
            revision: 1,
        }
    }

    /// The peer's row with these direct addresses.
    fn row(&self, addresses: &[&str]) -> RegistryRow {
        served(
            self.peer.key(),
            addresses.iter().map(|address| lan(address)).collect(),
        )
    }

    /// Send one device-list change, without waiting for its state.
    async fn send_change(&mut self, row: RegistryRow, change: &str) {
        self.revision += 1;
        let delta = json!({
            "type": "registry_delta",
            "server_seq": self.revision.to_string(),
            "device": row,
            "change": change,
        });
        send(&mut self.control, signed(delta)).await;
    }

    /// Send one device-list change and wait for its state.
    async fn change(&mut self, row: RegistryRow, change: &str) {
        self.send_change(row, change).await;
        assert_revision(&self.runtime, self.revision).await;
    }

    async fn update(&mut self, row: RegistryRow) {
        self.change(row, "updated").await;
    }

    async fn link(&self) -> Link {
        let fingerprint = self.peer.key().fingerprint();
        match within(self.runtime.link(&fingerprint)).await {
            Ok(link) => link,
            Err(error) => panic!("no link: {error}"),
        }
    }
}

/// Answer the next read on `far` with `reply` while `link` makes it.
async fn answered(link: &Link, far: &mut Session, reply: &[u8]) {
    let (answer, ()) = tokio::join!(read(link, LONG), async {
        let call = far.call().await;
        far.respond(&call, reply).await;
    });
    assert_eq!(answer.unwrap(), reply);
}

#[tokio::test]
async fn first_use_makes_one_link_with_one_session_and_each_read_reaches_it_once() {
    let mut world = World::new().await;
    let fingerprint = world.peer.key().fingerprint();
    let (first, second) = tokio::join!(
        world.runtime.link(&fingerprint),
        world.runtime.link(&fingerprint)
    );
    let (Ok(first), Ok(second)) = (first, second) else {
        panic!("a first use was refused")
    };
    assert!(Arc::ptr_eq(&first.inner, &second.inner));
    assert!(first.routed() && second.routed());
    let mut far = world.peer.session().await;
    answered(&first, &mut far, b"one").await;
    answered(&second, &mut far, b"two").await;
    let again = world.link().await;
    assert!(Arc::ptr_eq(&first.inner, &again.inner));
    answered(&again, &mut far, b"three").await;

    let log = world.peer.log();
    assert_eq!(log.dials_at(&world.address), 1);
    assert_eq!(log.sessions_at(&world.address), 1);
    let calls = log.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|call| call.body == read_body()));
}

#[tokio::test]
async fn computers_a_restored_local_pin_uses_a_new_link_and_never_sends_the_queued_read() {
    let mut world = World::new().await;
    world.peer.stop(&world.address);
    let old = world.link().await;
    let mut queued = pin!(read(&old, LONG));
    assert!(
        queued.as_mut().now_or_never().is_none(),
        "the read waits for a session"
    );

    let peer = world.peer.key();
    unpin(&world.fixture, peer);
    assert!(matches!(
        world.runtime.link(&peer.fingerprint()).await,
        Err(RuntimeError::NotPaired)
    ));
    assert_eq!(old.no_longer_paired(), PairingLoss::LeftLocalList);
    pin(&world.fixture, peer);
    let address = world.peer.listen().await;
    world.update(world.row(&[&address])).await;
    let fresh = world.link().await;
    assert!(!fresh.same(&old));
    assert_eq!(within(queued).await, Err(LinkError::CannotBeReached));
    let mut far = world.peer.session().await;
    answered(&fresh, &mut far, b"fresh read").await;
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn computers_a_proved_ended_pairing_stops_old_and_new_requests() {
    use cortexkit_fed_client::{AwayReason, LinkStatus};

    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    link.inner
        .report_test_status(LinkStatus::Away(AwayReason::ClosedWithoutAnswer))
        .await;
    answered(&link, &mut far, b"still connected").await;
    within(
        link.inner
            .report_test_status(LinkStatus::Away(AwayReason::RemovedByComputer)),
    )
    .await;
    assert_eq!(
        *link.pairing_ended().borrow(),
        Some(PairingLoss::RemovedByComputer)
    );
    let row = world.row(&[&world.address]);
    world.update(row).await;
    let again = world.link().await;
    assert!(again.same(&link));
    assert!(!again.routed());
    assert_eq!(
        within(read(&link, LONG)).await,
        Err(LinkError::CannotBeReached)
    );
    assert_eq!(
        within(read(&again, LONG)).await,
        Err(LinkError::CannotBeReached)
    );
    assert!(within(follow(&again, LONG)).await.is_err());
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn computers_only_a_committed_grant_replaces_the_link_the_peer_ended() {
    use cortexkit_fed_client::{AwayReason, LinkStatus};

    let mut world = World::new().await;
    let old = world.link().await;
    let _old_session = world.peer.session().await;
    within(
        old.inner
            .report_test_status(LinkStatus::Away(AwayReason::RemovedByComputer)),
    )
    .await;
    let peer = world.peer.key();
    unpin(&world.fixture, peer);
    assert_eq!(old.no_longer_paired(), PairingLoss::RemovedByComputer);
    pin(&world.fixture, peer);
    world.runtime.check_connections();
    assert!(world.link().await.same(&old));

    let changed = world.fixture.store.paired_computers_changed();
    grant(&world.fixture.store, peer);
    assert!(
        changed.has_changed().unwrap(),
        "a committed grant wakes the inventory reader"
    );
    let fresh = world.link().await;
    assert!(!fresh.same(&old));
    assert_eq!(
        within(read(&old, LONG)).await,
        Err(LinkError::CannotBeReached)
    );
    let mut far = world.peer.session().await;
    answered(&fresh, &mut far, b"read after pairing").await;
}

#[tokio::test]
async fn same_holds_for_one_computers_link_and_its_clones_and_not_for_another_computer() {
    let world = World::new().await;
    let first = world.link().await;
    let again = world.link().await;
    assert!(first.same(&again) && again.same(&first));
    assert!(first.same(&first.clone()));

    let other = key(12);
    pin(&world.fixture, other);
    let Ok(elsewhere) = within(world.runtime.link(&other.fingerprint())).await else {
        panic!("no link to the second computer")
    };
    assert!(!first.same(&elsewhere) && !elsewhere.same(&first));
    assert!(elsewhere.same(&elsewhere.clone()));
}

#[tokio::test]
async fn link_refuses_an_unpinned_computer_and_a_desktop_not_joined_making_nothing() {
    let world = World::new().await;
    let unpinned = key(12).fingerprint();
    assert_eq!(
        within(world.runtime.link(&unpinned)).await.err(),
        Some(RuntimeError::NotPaired)
    );
    assert_eq!(
        within(world.runtime.link("not a fingerprint")).await.err(),
        Some(RuntimeError::NotPaired)
    );

    let fixture = Fixture::new();
    let rdv = Rendezvous::new().await;
    let not_joined = fixture.runtime(&rdv);
    let fingerprint = world.peer.key().fingerprint();
    assert_eq!(
        within(not_joined.link(&fingerprint)).await.err(),
        Some(RuntimeError::NotJoined)
    );
    assert!(world.peer.log().dials.is_empty());
}

#[tokio::test]
async fn a_read_made_before_the_catalog_waits_for_it_and_is_sent_once() {
    let mut world = World::with_peer(|own| {
        let peer = Peer::new(own);
        peer.hold_catalog();
        peer
    })
    .await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    // A watch needs no catalog, so its opening shows the session is live.
    let _live = within(follow(&link, LONG)).await.unwrap();
    far.subscribe().await;
    let (answer, ()) = tokio::join!(read(&link, LONG), async {
        // The read is already waiting: its first poll found no catalog.
        far.send_catalog().await;
        let call = far.call().await;
        far.respond(&call, b"after").await;
    });
    assert_eq!(answer.unwrap(), b"after");
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn a_read_with_no_catalog_before_its_cutoff_times_out_and_sends_nothing() {
    let mut world = World::with_peer(|own| {
        let peer = Peer::new(own);
        peer.hold_catalog();
        peer
    })
    .await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let _live = within(follow(&link, LONG)).await.unwrap();
    far.subscribe().await;
    assert_eq!(within(read(&link, BRIEF)).await, Err(LinkError::TimedOut));
    assert!(world.peer.log().calls().is_empty());
}

#[tokio::test]
async fn a_new_session_whose_catalog_never_applies_times_the_read_out_unsent() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    answered(&link, &mut far, b"{}").await;

    // The next session's catalog repeats a generation the desktop has seen
    // for this computer, so the library ignores it.
    world.peer.hold_catalog();
    let next = world.peer.listen().await;
    world.update(world.row(&[&next])).await;
    let mut closed = within(follow(&link, LONG)).await.unwrap();
    far.subscribe().await;
    far.kill();
    assert_eq!(
        within(closed.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    let mut far = world.peer.session().await;
    assert_eq!(far.address, next);
    far.send_catalog_at(1).await;
    let _live = within(follow(&link, LONG)).await.unwrap();
    far.subscribe().await;
    assert_eq!(within(read(&link, BRIEF)).await, Err(LinkError::TimedOut));
    let log = world.peer.log();
    assert_eq!(
        log.frames_at(&next)
            .filter(|frame| matches!(frame, Inbound::Call(_)))
            .count(),
        0
    );
}

/// A way to `peer` that passes its bytes on in small pieces, each after a
/// pause, once `slow` is set.
async fn slow_way(peer: String, slow: Arc<AtomicBool>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = tokio::net::TcpStream::connect(&peer).await.unwrap();
            let slow = slow.clone();
            tokio::spawn(async move {
                let (mut near_in, mut near_out) = near.into_split();
                let (mut far_in, mut far_out) = far.into_split();
                let up = tokio::io::copy(&mut near_in, &mut far_out);
                let down = async {
                    let mut piece = vec![0; 16 * 1024];
                    while let Ok(read @ 1..) = far_in.read(&mut piece).await {
                        if slow.load(Ordering::Relaxed) {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                        if near_out.write_all(&piece[..read]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::select! { _ = up => {}, () = down => {} }
            });
        }
    });
    address
}

/// A chat's large page on a slow network takes longer than a read's deadline.
/// The time it needs to arrive doesn't count.
#[tokio::test]
async fn an_answer_that_is_arriving_outlasts_the_deadline() {
    let slow = Arc::new(AtomicBool::new(false));
    let mut world = World::new().await;
    let way = slow_way(world.address.clone(), slow.clone()).await;
    world.update(world.row(&[&way])).await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    answered(&link, &mut far, b"{}").await;

    let page = vec![b'x'; 2 * 1024 * 1024];
    slow.store(true, Ordering::Relaxed);
    let started = Instant::now();
    let (answer, ()) = tokio::join!(read(&link, BRIEF), async {
        let call = far.call().await;
        far.respond(&call, &page).await;
    });
    assert_eq!(answer.map(|page| page.len()), Ok(page.len()));
    assert!(started.elapsed() > BRIEF, "the way wasn't slow enough");
}

#[tokio::test]
async fn a_huge_deadline_is_sent_capped_and_a_held_read_times_out_at_its_cutoff() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let huge = Duration::from_secs(48 * 3_600);
    let (answer, ()) = tokio::join!(link.call(MODULE, read_body(), huge), async {
        let call = far.call().await;
        assert_eq!(call.deadline_ms, MAX_DEADLINE_MS);
        far.respond(&call, b"{}").await;
    });
    assert_eq!(answer.unwrap(), b"{}");

    let started = tokio::time::Instant::now();
    let (answer, held) = tokio::join!(read(&link, HELD), far.call());
    assert_eq!(answer, Err(LinkError::TimedOut));
    assert!(started.elapsed() >= HELD);
    // After the cutoff only a cancel for that read may follow it on the wire.
    // The library sends none when its own deadline ended the read first.
    answered(&link, &mut far, b"later").await;
    let log = world.peer.log();
    let frames: Vec<_> = log.frames_at(&world.address).collect();
    let at = frames
        .iter()
        .position(|frame| matches!(frame, Inbound::Call(call) if call.effect == held.effect))
        .unwrap();
    match &frames[at + 1..] {
        [Inbound::Call(later)] | [Inbound::Cancel(_), Inbound::Call(later)]
            if later.effect != held.effect => {}
        after => panic!("unexpected frames after the held read: {after:?}"),
    }
    if let Inbound::Cancel(effect) = frames[at + 1] {
        assert_eq!(*effect, held.effect);
    }
    assert_eq!(log.calls().len(), 3);
}

#[tokio::test]
async fn an_error_terminal_is_a_refusal_when_it_reads_and_cannot_be_reached_when_not() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let readable =
        br#"{"code":"not_found","message":"No such agent","detail":{"agent":"planner"}}"#;
    let (answer, ()) = tokio::join!(read(&link, LONG), async {
        let call = far.call().await;
        far.error(&call, readable, false).await;
    });
    assert_eq!(
        answer,
        Err(LinkError::Refused {
            code: "not_found".into(),
            message: "No such agent".into(),
            detail: Some(br#"{"agent":"planner"}"#.to_vec()),
        })
    );
    for (body, binary) in [(&readable[..], true), (b"not json", false)] {
        let (answer, ()) = tokio::join!(read(&link, LONG), async {
            let call = far.call().await;
            far.error(&call, body, binary).await;
        });
        assert_eq!(answer, Err(LinkError::CannotBeReached));
    }
}

#[tokio::test]
async fn with_no_session_before_the_cutoff_a_read_cannot_be_reached_and_nothing_arrives() {
    let world = World::new().await;
    world.peer.stop(&world.address);
    let link = world.link().await;
    assert!(link.routed());
    assert_eq!(
        within(read(&link, BRIEF)).await,
        Err(LinkError::CannotBeReached)
    );
    let log = world.peer.log();
    assert!(log.dials.is_empty() && log.frames.is_empty());
}

/// A computer and an app without a common version say which one needs the
/// update, for a read, a watch and a change alike. The link goes on trying and
/// connects once that one is updated.
#[tokio::test]
async fn without_a_common_version_the_link_says_who_is_too_old_until_that_changes() {
    for (version, error) in [(2, LinkError::AppTooOld), (0, LinkError::ComputerTooOld)] {
        let mut world = World::with_peer(|own| {
            let peer = Peer::new(own);
            peer.speak(Some(version));
            peer
        })
        .await;
        let link = world.link().await;
        world
            .peer
            .wait_for(|log| log.dials_at(&world.address) > 1)
            .await;
        assert_eq!(within(read(&link, BRIEF)).await, Err(error.clone()));
        assert_eq!(
            within(follow(&link, BRIEF)).await.err(),
            Some(error.clone())
        );
        let change = link.change(
            MODULE,
            ChangeOrder::InTurn,
            read_body(),
            None,
            BRIEF,
            std::future::pending(),
        );
        assert_eq!(within(change).await, Err(error));
        assert!(link.routed(), "the pairing stays");

        world.peer.speak(None);
        world.runtime.check_connections();
        let mut far = world.peer.session().await;
        answered(&link, &mut far, b"updated").await;
    }
}

#[tokio::test]
async fn a_watch_ends_as_the_computer_ends_it() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;

    let mut watch = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    far.notice(id, b"one").await;
    far.notice(id, b"two").await;
    far.end(id, "completed", b"").await;
    assert_eq!(within(watch.next()).await, Some(Ok(b"one".to_vec())));
    assert_eq!(within(watch.next()).await, Some(Ok(b"two".to_vec())));
    assert_eq!(within(watch.next()).await, None);

    let mut refused = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.refuse(id, "not_exposed").await;
    let refusal = LinkError::Refused {
        code: "not_exposed".into(),
        message: String::new(),
        detail: None,
    };
    assert_eq!(within(refused.next()).await, Some(Err(refusal)));
    assert_eq!(within(refused.next()).await, None);

    let module_error = br#"{"code":"busy","message":"Try again later"}"#;
    let busy = LinkError::Refused {
        code: "busy".into(),
        message: "Try again later".into(),
        detail: None,
    };
    for (reason, body, expected) in [
        ("module_error", &module_error[..], busy),
        ("revoked", b"", LinkError::CannotBeReached),
    ] {
        let mut ended = within(follow(&link, LONG)).await.unwrap();
        let id = far.subscribe().await.id;
        far.open(id).await;
        far.end(id, reason, body).await;
        assert_eq!(within(ended.next()).await, Some(Err(expected)));
        assert_eq!(within(ended.next()).await, None);
    }
}

#[tokio::test]
async fn an_unanswered_watch_is_returned_at_once_and_dropping_it_unsubscribes() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let mut watch = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    assert!(watch.next().now_or_never().is_none());
    drop(watch);
    assert_eq!(far.next().await, Inbound::Unsubscribe(id));
}

#[tokio::test]
async fn at_the_watch_limit_an_opening_cannot_be_reached_until_the_dropped_watch_ends() {
    let mut world = World::with_peer(|own| {
        let peer = Peer::new(own);
        peer.limit_watches(1);
        peer.hold_unsubscribe_ends();
        peer
    })
    .await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let first = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    assert_eq!(
        within(follow(&link, LONG)).await.err(),
        Some(LinkError::CannotBeReached)
    );
    drop(first);
    assert_eq!(far.next().await, Inbound::Unsubscribe(id));
    assert_eq!(
        within(follow(&link, LONG)).await.err(),
        Some(LinkError::CannotBeReached)
    );
    far.end_unsubscribed(id).await;
    // One session's frames are read in order: once this read's answer is
    // back, the end sent before it has been read too.
    answered(&link, &mut far, b"{}").await;
    let _second = within(follow(&link, LONG)).await.unwrap();
    assert!(far.subscribe().await.id > id);
    let subscribes = world
        .peer
        .log()
        .frames
        .iter()
        .filter(|received| matches!(received.frame, Inbound::Subscribe(_)))
        .count();
    assert_eq!(subscribes, 2);
}

#[tokio::test]
async fn a_killed_session_ends_open_watches_keeps_queued_ends_and_the_gap_waits_for_the_next() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let mut open = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    let mut clean = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    far.notice(id, b"last").await;
    far.end(id, "completed", b"").await;
    let mut refused = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.refuse(id, "not_exposed").await;
    // One session's frames are read in order: once this read's answer is
    // back, the ends sent before it are queued on their watches.
    answered(&link, &mut far, b"{}").await;

    let (pending, ()) = tokio::join!(read(&link, LONG), async {
        far.call().await;
        far.kill();
    });
    assert_eq!(pending, Err(LinkError::CannotBeReached));
    assert_eq!(
        within(open.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    assert_eq!(within(open.next()).await, None);
    assert_eq!(within(clean.next()).await, Some(Ok(b"last".to_vec())));
    assert_eq!(within(clean.next()).await, None);
    let refusal = LinkError::Refused {
        code: "not_exposed".into(),
        message: String::new(),
        detail: None,
    };
    assert_eq!(within(refused.next()).await, Some(Err(refusal)));

    // The pending read's answer shows the session closed. A read and a watch
    // opening made now wait for the next session.
    let (answer, opened, index) = tokio::join!(read(&link, LONG), follow(&link, LONG), async {
        let mut far = world.peer.session().await;
        let (mut read, mut subscribed) = (false, false);
        while !(read && subscribed) {
            match far.next().await {
                Inbound::Catalog { .. } => {}
                Inbound::Call(call) => {
                    far.respond(&call, b"next").await;
                    read = true;
                }
                Inbound::Subscribe(subscribe) => {
                    far.open(subscribe.id).await;
                    far.notice(subscribe.id, b"fresh").await;
                    subscribed = true;
                }
                other => panic!("unexpected frame in the next session: {other:?}"),
            }
        }
        far.index
    });
    assert_eq!(answer.unwrap(), b"next");
    let mut opened = opened.unwrap();
    assert_eq!(within(opened.next()).await, Some(Ok(b"fresh".to_vec())));
    let log = world.peer.log();
    let next: Vec<_> = log
        .frames
        .iter()
        .filter(|received| received.session == index)
        .map(|received| &received.frame)
        .filter(|frame| !matches!(frame, Inbound::Catalog { .. }))
        .collect();
    assert_eq!(next.len(), 2, "{next:?}");
}

#[tokio::test]
async fn a_new_address_leaves_the_live_session_and_the_next_session_uses_it() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let next = world.peer.listen().await;
    world.update(world.row(&[&next])).await;
    answered(&link, &mut far, b"still here").await;

    let mut watch = within(follow(&link, LONG)).await.unwrap();
    far.subscribe().await;
    far.kill();
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    let (answer, ()) = tokio::join!(read(&link, LONG), async {
        let mut far = world.peer.session().await;
        assert_eq!(far.address, next);
        let call = far.call().await;
        far.respond(&call, b"moved").await;
    });
    assert_eq!(answer.unwrap(), b"moved");
    let log = world.peer.log();
    assert_eq!(log.dials_at(&world.address), 1);
    assert_eq!(log.sessions_at(&world.address), 1);
    assert_eq!(log.sessions_at(&next), 1);
}

/// A computer's private address is tried first in a network this desktop is
/// in, last where only a router could lead to it, and not at all where this
/// desktop is in no private network. No link is made, so nothing is dialled.
#[tokio::test]
async fn a_move_to_another_network_changes_which_addresses_are_tried() {
    let mut world = World::new().await;
    let (home, office) = ("192.168.1.1:8757", "10.1.2.3:8757");
    world.update(world.row(&[home, office])).await;
    let peer = world.peer.key();
    let active = world.runtime.dev.activation().unwrap();
    let links = active.links();
    let network = |address: [u8; 4]| vec![PrivateSubnet::new(address.into(), 24).unwrap()];
    let tried = || {
        let addresses = links.addresses(peer)?;
        Some((addresses.near().to_vec(), addresses.routed().to_vec()))
    };

    assert!(links.moved_to(network([192, 168, 1, 20])));
    let at_home = Some((vec![home.to_owned()], vec![office.to_owned()]));
    assert_eq!(tried(), at_home);
    assert!(!links.moved_to(network([192, 168, 1, 20])));

    assert!(links.moved_to(network([10, 1, 2, 9])));
    let at_work = Some((vec![office.to_owned()], vec![home.to_owned()]));
    assert_eq!(tried(), at_work);

    assert!(links.moved_to(vec![]));
    assert_eq!(tried(), None);
}

/// The shortest pause the library makes after a dial that failed. It waits a
/// second there, give or take a fifth, and twice as long after each further
/// failure.
const SHORTEST_PAUSE: Duration = Duration::from_millis(800);
/// How often a test that has to beat that pause may start over, on a machine
/// too busy to be faster.
const TRIES: usize = 20;

/// A computer that turns this desktop away at every dial.
fn unwilling(_: PublicKey) -> Peer {
    Peer::new(DeviceKeypair::generate().unwrap().public())
}

#[tokio::test]
async fn a_change_with_the_same_routes_causes_no_dial_while_the_link_waits_to_dial_again() {
    for _ in 0..TRIES {
        let before = Instant::now();
        let mut world = World::with_peer(unwilling).await;
        let _link = world.link().await;
        let address = world.address.clone();
        world.peer.wait_for(|log| log.dials_at(&address) == 1).await;

        let renamed = RegistryRow {
            name: "Renamed computer".into(),
            ..world.row(&[&address])
        };
        world.update(renamed).await;
        // New addresses do wake the link, so the dial there shows that the
        // change before it had already been taken in.
        let next = world.peer.listen().await;
        world.update(world.row(&[&next])).await;
        world.peer.wait_for(|log| log.dials_at(&next) == 1).await;
        let dials = world.peer.log().dials_at(&address);
        // Later than this, the link may have dialled again by itself.
        if before.elapsed() < SHORTEST_PAUSE {
            assert_eq!(dials, 1);
            return;
        }
    }
    panic!("this machine was never faster than the library's pause");
}

#[tokio::test]
async fn a_check_makes_a_waiting_link_dial_at_once() {
    let mut before = Instant::now();
    let world = World::with_peer(unwilling).await;
    let _link = world.link().await;
    let address = world.address.clone();
    for dials in 1..=TRIES {
        world
            .peer
            .wait_for(|log| log.dials_at(&address) >= dials)
            .await;
        let checked = Instant::now();
        let next_is_later = world.peer.log().dials_at(&address) == dials;
        // The app calls it from its own thread, outside the async runtime.
        std::thread::scope(|threads| {
            threads.spawn(|| world.runtime.check_connections());
        });
        world
            .peer
            .wait_for(|log| log.dials_at(&address) > dials)
            .await;
        // The dial before came after `before`, so the link's own next one
        // can't have come yet.
        if before.elapsed() < SHORTEST_PAUSE {
            return;
        }
        if next_is_later {
            before = checked;
        }
    }
    panic!("no check made the link dial before its pause was over");
}

#[tokio::test]
async fn a_check_asks_the_account_connection_too() {
    let mut world = World::new().await;
    assert!(
        timeout(SHORT, world.control.next()).await.is_err(),
        "the account connection sent something before the check"
    );
    world.runtime.check_connections();
    let asked = within(world.control.next()).await;
    assert!(matches!(asked, Some(Ok(_))), "{asked:?}");
}

#[tokio::test]
async fn a_check_without_an_account_does_nothing() {
    let fixture = Fixture::new();
    let mut rdv = Rendezvous::new().await;
    fixture.runtime(&rdv).check_connections();
    rdv.quiet_control(SHORT).await;
}

#[derive(Clone, Copy)]
enum Unroute {
    Gone,
    NotServing,
    NoRoute,
}

async fn unroute(world: &mut World, way: Unroute, address: &str) {
    let row = world.row(&[address]);
    match way {
        Unroute::Gone => world.change(row, "removed").await,
        Unroute::NotServing => {
            let row = RegistryRow {
                capabilities: vec![],
                ..row
            };
            world.update(row).await;
        }
        Unroute::NoRoute => world.update(world.row(&[])).await,
    }
}

async fn unrouted_by(way: Unroute) {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let mut open = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    let mut clean = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;
    far.notice(id, b"last").await;
    far.end(id, "completed", b"").await;
    answered(&link, &mut far, b"{}").await;

    let address = world.address.clone();
    unroute(&mut world, way, &address).await;
    assert!(!link.routed());
    assert_eq!(
        within(open.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    // An end that had already arrived keeps its meaning.
    assert_eq!(within(clean.next()).await, Some(Ok(b"last".to_vec())));
    assert_eq!(within(clean.next()).await, None);
    let calls = world.peer.log().calls().len();
    assert_eq!(
        within(read(&link, LONG)).await,
        Err(LinkError::CannotBeReached)
    );
    assert_eq!(
        within(follow(&link, LONG)).await.err(),
        Some(LinkError::CannotBeReached)
    );

    // Routed to an address where nothing answers, a read and a watch opening
    // wait for a session; losing the route again answers both at once.
    let dead = world.peer.listen().await;
    world.peer.stop(&dead);
    world.update(world.row(&[&dead])).await;
    assert!(link.routed());
    let mut waiting_read = pin!(read(&link, LONG));
    let mut waiting_watch = pin!(follow(&link, LONG));
    assert!(waiting_read.as_mut().now_or_never().is_none());
    assert!(waiting_watch.as_mut().now_or_never().is_none());
    unroute(&mut world, way, &dead).await;
    assert_eq!(within(waiting_read).await, Err(LinkError::CannotBeReached));
    assert_eq!(
        within(waiting_watch).await.err(),
        Some(LinkError::CannotBeReached)
    );
    assert_eq!(world.peer.log().calls().len(), calls);

    // Routed again at a live address, the same link reaches the peer there:
    // the new session's catalog applies and a read goes through.
    let next = world.peer.listen().await;
    world.update(world.row(&[&next])).await;
    assert!(link.routed());
    let mut far = world.peer.session().await;
    assert_eq!(far.address, next);
    answered(&link, &mut far, b"there").await;
}

#[tokio::test]
async fn a_computer_gone_from_the_device_list_makes_its_link_unrouted() {
    unrouted_by(Unroute::Gone).await;
}

#[tokio::test]
async fn a_computer_that_no_longer_serves_makes_its_link_unrouted() {
    unrouted_by(Unroute::NotServing).await;
}

#[tokio::test]
async fn a_computer_with_no_usable_route_left_makes_its_link_unrouted() {
    unrouted_by(Unroute::NoRoute).await;
}

#[tokio::test]
async fn a_relay_only_computer_is_routed_only_from_the_lower_key() {
    let mut world = World::new().await;
    let own = world.own;
    // The desktop's key starts with a zero byte, so a random key below it could
    // take minutes to find.
    let higher = key(u8::MAX);
    let mut bytes = [0; 32];
    bytes[31] = 9;
    let lower = PublicKey::try_from_bytes(bytes).unwrap();
    assert!(lower_pubkey_initiates(own, higher) && lower_pubkey_initiates(lower, own));
    for computer in [higher, lower] {
        pin(&world.fixture, computer);
        let relay_only = served(computer, vec![candidate(CandidateKind::Relay, None)]);
        world.change(relay_only, "added").await;
    }
    for (computer, routed) in [(higher, true), (lower, false)] {
        let link = match within(world.runtime.link(&computer.fingerprint())).await {
            Ok(link) => link,
            Err(error) => panic!("no link: {error}"),
        };
        assert_eq!(link.routed(), routed);
    }
}

#[tokio::test]
async fn a_relay_change_replaces_the_session_holder_and_ends_its_open_watch() {
    let mut world = World::with_peer(|own| {
        loop {
            let peer = Peer::new(own);
            if lower_pubkey_initiates(own, peer.key()) {
                break peer;
            }
        }
    })
    .await;
    let address = world.address.clone();
    let relay = candidate(CandidateKind::Relay, None);
    world
        .update(served(world.peer.key(), vec![lan(&address), relay]))
        .await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let mut watch = within(follow(&link, LONG)).await.unwrap();
    let id = far.subscribe().await.id;
    far.open(id).await;

    world.update(world.row(&[&address])).await;
    assert!(link.routed());
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    let (answer, ()) = tokio::join!(read(&link, LONG), async {
        let mut next = world.peer.session().await;
        assert_ne!(next.index, far.index);
        let call = next.call().await;
        next.respond(&call, b"new").await;
    });
    assert_eq!(answer.unwrap(), b"new");
    assert_eq!(world.peer.log().sessions_at(&address), 2);
}

fn revision(state: &RuntimeState) -> Option<u64> {
    match state {
        RuntimeState::Joined {
            device_list_revision,
            ..
        } => Some(*device_list_revision),
        _ => None,
    }
}

#[tokio::test]
async fn links_are_brought_up_to_date_before_the_change_is_published() {
    let mut world = World::new().await;
    let link = world.link().await;
    assert!(link.routed());
    let (arrived, arrival) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let active = world.runtime.dev.activation().unwrap();
    *active.links().gate.lock().unwrap() = Some(crate::runtime::dev::link::Gate {
        arrived,
        release: released,
    });
    let row = world.row(&[&world.address.clone()]);
    world.send_change(row, "removed").await;
    // The change is held while it brings the links up to date, so its state
    // must not be out yet.
    tokio::task::spawn_blocking(move || arrival.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        revision(&world.runtime.watch().borrow()),
        Some(world.revision - 1)
    );
    assert!(link.routed());
    release.send(()).unwrap();
    // A caller woken by the change's state reads the link as it is after it.
    let mut state = world.runtime.watch();
    within(state.wait_for(|state| revision(state) == Some(world.revision)))
        .await
        .unwrap();
    assert!(!link.routed());
}

#[tokio::test]
async fn leaving_makes_every_link_unrouted_and_link_refuses_after() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    answered(&link, &mut far, b"{}").await;
    // With the account service out of reach a leave doesn't wait for it.
    drop(world.rdv);
    assert_eq!(within(world.runtime.leave()).await.result, Ok(()));
    assert!(!link.routed());
    assert_eq!(
        within(read(&link, LONG)).await,
        Err(LinkError::CannotBeReached)
    );
    let fingerprint = world.peer.key().fingerprint();
    assert_eq!(
        within(world.runtime.link(&fingerprint)).await.err(),
        Some(RuntimeError::NotJoined)
    );
}

#[tokio::test]
async fn paired_computers_lists_each_pinned_computer_with_no_box_id() {
    let world = World::new().await;
    pin(&world.fixture, key(12));
    let mut listed = world.runtime.paired_computers().unwrap();
    listed.sort_by(|a, b| a.fingerprint.cmp(&b.fingerprint));
    let mut expected: Vec<_> = [world.peer.key(), key(12)]
        .into_iter()
        .map(|key| PairedComputer {
            fingerprint: key.fingerprint(),
            box_id: None,
        })
        .collect();
    expected.sort_by(|a, b| a.fingerprint.cmp(&b.fingerprint));
    assert_eq!(listed, expected);
}

#[tokio::test]
async fn first_hello_fills_the_machine_id_in_the_running_account() {
    const MACHINE: &str = "00112233445566778899aabbccddeeff";
    let mut world = World::new().await;
    let fingerprint = world.peer.key().fingerprint();
    assert_eq!(
        world.runtime.paired_computers().unwrap(),
        [PairedComputer {
            fingerprint: fingerprint.clone(),
            box_id: None,
        }]
    );

    let mut ids = world.fixture.store.paired_computers_changed();
    let mut runtime = world.runtime.watch();
    drop(runtime.borrow_and_update());
    world.peer.announce_machine_id(MACHINE);
    let _link = world.link().await;
    let _session = world.peer.session().await;
    within(ids.changed()).await.unwrap();
    assert!(
        !runtime.has_changed().unwrap(),
        "this isn't a device-list change"
    );
    assert_eq!(
        world.runtime.paired_computers().unwrap(),
        [PairedComputer {
            fingerprint,
            box_id: Some(MACHINE.into()),
        }]
    );
}
