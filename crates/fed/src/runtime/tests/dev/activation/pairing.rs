use std::num::NonZeroU64;

use cortexkit_fed_client::ClientStore;
use fed_core::{
    cpair::MachineId,
    pairing::remote_pairing_trial,
    remote_pair::{self, Binding, ConfirmerName, Exchange, Frame, Mode, Outcome, Purpose, Window},
    transport::{NoiseSession, read_handshake_record},
};
use tokio::net::{TcpListener, TcpStream};

use super::{
    super::leave::{pause, removal::not_listed},
    *,
};
use crate::{
    Attempt, PairedComputer, PairingOutcome, PairingPrompt, PairingResponder, PairingSession,
    PairingState as RuntimePairing, PairingStatus, key_store::Change,
};

const MACHINE_ID: MachineId = [
    0x00, 0xab, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xde,
];
const BOX_ID: &str = "00ab0123456789abcdef0123456789de";

struct Target {
    listener: TcpListener,
    identity: Arc<DeviceKeypair>,
    desktop: PublicKey,
}

impl Target {
    async fn new(desktop: PublicKey) -> Self {
        Self {
            listener: TcpListener::bind("127.0.0.1:0").await.unwrap(),
            identity: Arc::new(DeviceKeypair::generate().unwrap()),
            desktop,
        }
    }

    fn key(&self) -> PublicKey {
        self.identity.public()
    }

    fn row(&self) -> RegistryRow {
        row(
            self.key(),
            "Target computer",
            &["fed-serve"],
            vec![candidate(
                CandidateKind::Lan,
                Some(&self.listener.local_addr().unwrap().to_string()),
            )],
        )
    }

    async fn accept(&self) -> TcpStream {
        within(self.listener.accept()).await.unwrap().0
    }

    async fn connect(&self, purpose: Purpose) -> Link {
        let mut socket = self.accept().await;
        let message = within(read_handshake_record::<96>(&mut socket))
            .await
            .unwrap();
        let handshake =
            remote_pairing_trial(&message, self.identity.clone(), purpose, Mode::Direct)
                .unwrap()
                .expect("wrong Noise purpose or target key");
        assert_eq!(handshake.initiator_static, self.desktop);
        let noise = within(handshake.finish().unwrap().send_message2(&mut socket))
            .await
            .unwrap();
        Link { socket, noise }
    }

    async fn exchange(&self) -> (Link, Attempt) {
        let mut link = self.connect(Purpose::Pair).await;
        let binding = Binding {
            window: Window {
                id: [7; 16],
                generation: NonZeroU64::MIN,
            },
            class: Class::App,
            confirmer_key: *self.key().as_bytes(),
            confirmer_name: ConfirmerName::new("Confirming computer".into()).unwrap(),
        };
        link.send(Frame::Window(binding.clone())).await;
        let Frame::Commit(commit) = link.receive().await else {
            panic!("expected a commitment")
        };
        let nonce = [4; 32];
        link.send(Frame::Nonce(nonce)).await;
        let Frame::Reveal(reveal) = link.receive().await else {
            panic!("expected a reveal")
        };
        let handshake_hash = link.noise.handshake_hash();
        let key = self.key();
        let exchange = Exchange {
            binding: &binding,
            device_key: self.desktop.as_bytes(),
            target_key: key.as_bytes(),
            mode: Mode::Direct,
            handshake_hash: &handshake_hash,
        };
        assert!(exchange.verify_reveal(&commit, &nonce, &reveal));
        let attempt = Attempt {
            window: binding.window,
            transcript_hash: exchange.transcript_hash(&commit, &nonce, &reveal),
        };
        (link, attempt)
    }

    async fn quiet(&self) {
        assert!(
            timeout(SHORT, self.listener.accept()).await.is_err(),
            "unexpected target dial"
        );
    }
}

struct Link {
    socket: TcpStream,
    noise: NoiseSession,
}

impl Link {
    async fn send(&mut self, frame: Frame) {
        within(self.noise.send_chunk(&mut self.socket, &frame.encode()))
            .await
            .unwrap();
    }

    async fn receive(&mut self) -> Frame {
        let mut bytes = Vec::new();
        within(self.noise.recv_chunk(&mut self.socket, &mut bytes))
            .await
            .unwrap();
        Frame::decode(&bytes).unwrap()
    }

    async fn grant(mut self, key: PublicKey, machine_id: Option<MachineId>) {
        self.send(Frame::Result(Outcome::Granted {
            target_key: *key.as_bytes(),
            machine_id,
        }))
        .await;
    }

    async fn late_grant(mut self, key: PublicKey) {
        let grant = Frame::Result(Outcome::Granted {
            target_key: *key.as_bytes(),
            machine_id: None,
        });
        // The other end may already have closed the connection.
        let _ = within(self.noise.send_chunk(&mut self.socket, &grant.encode())).await;
    }
}

async fn within<T>(work: impl Future<Output = T>) -> T {
    timeout(LIMIT, work)
        .await
        .expect("pairing operation did not finish")
}

async fn joined(fixture: &Fixture) -> (Rendezvous, FedRuntime, Control, Target) {
    let mut rdv = Rendezvous::new().await;
    let target = Target::new(install(fixture)).await;
    let runtime = fixture.runtime(&rdv);
    let mut control = hello(&mut rdv).await;
    snapshot(&mut control, &[target.row()]).await;
    assert_revision(&runtime, 1).await;
    (rdv, runtime, control, target)
}

async fn start(runtime: &FedRuntime, target: &Target) -> PairingSession {
    within(runtime.pair(target.key())).await.unwrap()
}

async fn prompt(session: &mut PairingSession) -> PairingPrompt {
    within(session.next_prompt())
        .await
        .expect("no confirmation prompt")
}

async fn ended(session: &mut PairingSession, outcome: PairingOutcome) {
    assert!(within(session.next_prompt()).await.is_none());
    assert_eq!(within(session.result()).await, outcome);
}

async fn expect_busy(runtime: &FedRuntime, key: PublicKey, attempt: Attempt) {
    assert_eq!(
        within(runtime.pair(key)).await.unwrap_err(),
        RuntimeError::Busy
    );
    assert_eq!(
        within(runtime.status(key, attempt)).await,
        Err(RuntimeError::Busy)
    );
}

async fn lose_grant(runtime: &FedRuntime, target: &Target) -> Attempt {
    let mut session = start(runtime, target).await;
    let (mut link, attempt) = target.exchange().await;
    assert!(prompt(&mut session).await.responder.r#match());
    assert_eq!(link.receive().await, Frame::Match(true));
    drop(link);
    ended(&mut session, PairingOutcome::Unknown).await;
    let saved = runtime
        .receipt(target.key())
        .await
        .unwrap()
        .expect("saved match");
    assert_eq!(saved.key, target.key());
    assert!(saved.attempt == attempt);
    target.quiet().await;
    attempt
}

#[tokio::test]
async fn pair_prompt_and_watch_match_and_grant_keeps_guard_after_confirmation() {
    fn send_static<T: Send + 'static>() {}
    send_static::<PairingSession>();
    send_static::<PairingResponder>();

    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    let mut session = start(&runtime, &target).await;
    let (mut link, attempt) = target.exchange().await;
    let prompt = prompt(&mut session).await;
    assert!(prompt.details.code == remote_pair::code(&attempt.transcript_hash).render());
    assert_eq!(prompt.details.class, Class::App);
    assert_eq!(prompt.details.target_name, "Target computer");
    assert_eq!(
        prompt.details.target_fingerprint,
        target.key().fingerprint()
    );
    assert_eq!(prompt.details.confirmer_name, "Confirming computer");
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::Joined {
            device_list_revision: 1,
            pairing: Some(RuntimePairing::AwaitingConfirmation {
                id: prompt.id,
                details: prompt.details.clone(),
            }),
        }
    );
    expect_busy(&runtime, target.key(), attempt).await;

    let answer = std::thread::spawn(move || prompt.responder.r#match());
    assert!(answer.join().unwrap());
    assert_eq!(link.receive().await, Frame::Match(true));
    assert_eq!(
        within(session.cancel()).await,
        Err(RuntimeError::TooLateToCancelPairing)
    );
    expect_busy(&runtime, target.key(), attempt).await;
    assert!(timeout(SHORT, session.next_prompt()).await.is_err());
    link.grant(target.key(), None).await;
    ended(&mut session, PairingOutcome::Granted).await;
    assert!(fixture.store.is_pinned(target.key()).unwrap());
    assert_eq!(runtime.paired(), Ok(vec![target.key().fingerprint()]));
    assert_eq!(
        runtime.paired_computers().unwrap(),
        [PairedComputer {
            fingerprint: target.key().fingerprint(),
            box_id: None,
        }]
    );
    let saved = fixture.items.device_key.read().unwrap().unwrap();
    let own = fed_core::identity::DeviceKeypair::from_secret_bytes(&saved).unwrap();
    assert_eq!(runtime.device_fingerprint(), Ok(own.public().fingerprint()));
    assert_eq!(runtime.receipt(target.key()).await.unwrap(), None);
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn pair_lists_granted_box_id_until_a_grant_without_one_replaces_it() {
    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    for (machine_id, box_id) in [(Some(MACHINE_ID), Some(BOX_ID.into())), (None, None)] {
        let mut session = start(&runtime, &target).await;
        let (mut link, _) = target.exchange().await;
        assert!(prompt(&mut session).await.responder.r#match());
        assert_eq!(link.receive().await, Frame::Match(true));
        link.grant(target.key(), machine_id).await;
        ended(&mut session, PairingOutcome::Granted).await;
        assert_eq!(
            runtime.paired_computers().unwrap(),
            [PairedComputer {
                fingerprint: target.key().fingerprint(),
                box_id,
            }]
        );
    }
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn pair_mismatch_dropped_responder_and_dropped_session_decline_once() {
    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    for response in ["mismatch", "drop responder", "drop session"] {
        let mut session = start(&runtime, &target).await;
        let (mut link, _) = target.exchange().await;
        let prompt = prompt(&mut session).await;
        match response {
            "mismatch" => assert!(prompt.responder.mismatch()),
            "drop responder" => drop(prompt.responder),
            "drop session" => {
                drop(session);
                assert_eq!(link.receive().await, Frame::Match(false));
                within(runtime.watch().wait_for(|state| {
                    matches!(
                        state,
                        RuntimeState::Joined {
                            pairing: Some(RuntimePairing::Finished(PairingOutcome::Declined)),
                            ..
                        }
                    )
                }))
                .await
                .unwrap();
                assert!(!prompt.responder.r#match());
                target.quiet().await;
                continue;
            }
            _ => unreachable!(),
        }
        assert_eq!(link.receive().await, Frame::Match(false));
        ended(&mut session, PairingOutcome::Declined).await;
        assert_eq!(runtime.receipt(target.key()).await.unwrap(), None);
        target.quiet().await;
    }
    assert!(!fixture.store.is_pinned(target.key()).unwrap());
    let session = start(&runtime, &target).await;
    within(session.cancel()).await.unwrap();
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn pair_cancel_distinguishes_connecting_from_prompt_and_old_prompt_cannot_answer_again() {
    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    let mut connecting = start(&runtime, &target).await;
    let socket = target.accept().await;
    within(connecting.cancel()).await.unwrap();
    ended(&mut connecting, PairingOutcome::Cancelled).await;
    drop(socket);

    let mut first = start(&runtime, &target).await;
    let (mut first_link, _) = target.exchange().await;
    let old = prompt(&mut first).await;
    within(first.cancel()).await.unwrap();
    assert_eq!(first_link.receive().await, Frame::Match(false));
    // Cancellation releases admission even if the caller has not read the result.
    let mut second = start(&runtime, &target).await;
    ended(&mut first, PairingOutcome::Declined).await;
    let (mut second_link, _) = target.exchange().await;
    let current = prompt(&mut second).await;
    assert_ne!(old.id, current.id);
    assert!(!old.responder.r#match());
    assert!(matches!(*runtime.watch().borrow(), RuntimeState::Joined {
        pairing: Some(RuntimePairing::AwaitingConfirmation { id, .. }), ..
    } if id == current.id));
    assert!(timeout(SHORT, second.result()).await.is_err());
    assert!(current.responder.mismatch());
    assert_eq!(second_link.receive().await, Frame::Match(false));
    ended(&mut second, PairingOutcome::Declined).await;
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn check_again_asks_only_for_exact_receipt_and_keeps_guard_until_reply() {
    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    let runtime = Arc::new(runtime);
    let attempt = lose_grant(&runtime, &target).await;
    let key = target.key();
    let mut wrong = attempt;
    wrong.transcript_hash[0] ^= 1;
    assert_eq!(
        within(runtime.status(key, wrong)).await,
        Ok(PairingStatus::Superseded { pinned: false })
    );
    target.quiet().await;

    let check = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.status(key, attempt).await }
    });
    let mut link = target.connect(Purpose::Status).await;
    assert!(link.receive().await == Frame::Status(attempt));
    expect_busy(&runtime, key, attempt).await;
    link.grant(key, Some(MACHINE_ID)).await;
    assert_eq!(within(check).await.unwrap(), Ok(PairingStatus::Granted));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::Joined {
            device_list_revision: 1,
            pairing: Some(RuntimePairing::Checked(Ok(PairingStatus::Granted))),
        }
    );
    assert!(fixture.store.is_pinned(key).unwrap());
    assert_eq!(
        runtime.paired_computers().unwrap(),
        [PairedComputer {
            fingerprint: key.fingerprint(),
            box_id: Some(BOX_ID.into()),
        }]
    );
    assert_eq!(runtime.receipt(key).await.unwrap(), None);
    target.quiet().await;
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn check_again_does_not_attribute_a_later_grant_to_a_superseded_attempt() {
    let fixture = Fixture::new();
    let (_rdv, runtime, _control, target) = joined(&fixture).await;
    let first = lose_grant(&runtime, &target).await;
    let mut session = start(&runtime, &target).await;
    let (mut link, second) = target.exchange().await;
    assert!(first != second);
    assert!(prompt(&mut session).await.responder.r#match());
    assert_eq!(link.receive().await, Frame::Match(true));
    link.grant(target.key(), None).await;
    ended(&mut session, PairingOutcome::Granted).await;

    assert_eq!(
        within(runtime.status(target.key(), first)).await,
        Ok(PairingStatus::Superseded { pinned: true })
    );
    target.quiet().await;
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn pair_refuses_not_joined_removed_and_previous_account_targets_without_dial() {
    let fixture = Fixture::new();
    let rdv = Rendezvous::new().await;
    let not_joined = fixture.runtime(&rdv);
    let unlisted = Target::new(key(9)).await;
    assert_eq!(
        within(not_joined.pair(unlisted.key())).await.unwrap_err(),
        RuntimeError::NotJoined
    );
    unlisted.quiet().await;
    within(not_joined.shutdown()).await;

    let (_rdv, runtime, mut control, target) = joined(&fixture).await;
    let old_target = Target::new(target.desktop).await;
    let old_row = old_target.row();
    fixture
        .store
        .write(|tx| {
            tx.execute(
                "INSERT INTO registry(account_binding, peer, row) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    "previous-account-binding",
                    old_target.key().to_hex(),
                    serde_json::to_vec(&old_row).unwrap()
                ],
            )
            .map_err(crate::store::backend)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        within(runtime.pair(old_target.key())).await.unwrap_err(),
        RuntimeError::PairingTargetUnavailable
    );
    old_target.quiet().await;

    send(
        &mut control,
        signed(json!({
            "type":"registry_delta", "server_seq":"2", "device":target.row(), "change":"removed",
        })),
    )
    .await;
    assert_revision(&runtime, 2).await;
    assert_eq!(
        within(runtime.pair(target.key())).await.unwrap_err(),
        RuntimeError::PairingTargetUnavailable
    );
    target.quiet().await;
    within(runtime.shutdown()).await;
}

#[tokio::test]
async fn leave_drains_pairing_and_control_before_removing_saved_account() {
    let fixture = Fixture::new();
    let (mut rdv, runtime, mut control, target) = joined(&fixture).await;
    let unrelated = KeyItem::mock("unrelated account item");
    unrelated.write(b"keep").unwrap();
    fixture
        .store
        .write(|tx| {
            for peer in [key(13), key(14)] {
                tx.execute("INSERT INTO pins (peer) VALUES (?1)", [peer.to_hex()])
                    .map_err(crate::store::backend)?;
            }
            Ok(())
        })
        .unwrap();
    fixture.save_pending(&rdv, fixture.view());
    fixture.items.transition.write(b"saved transition").unwrap();
    let mut session = start(&runtime, &target).await;
    let (mut link, _) = target.exchange().await;
    assert!(prompt(&mut session).await.responder.r#match());
    assert_eq!(link.receive().await, Frame::Match(true));
    assert!(runtime.receipt(target.key()).await.unwrap().is_some());

    let (deleting, resume) = pause(&fixture.items.device_key, Change::Delete);
    let before_delete = async {
        within(deleting).await.unwrap();
        assert!(fixture.items.leave_marker.read().unwrap().is_some());
        ended(&mut session, PairingOutcome::Unknown).await;
        expect_closed(&mut control).await;
        assert_eq!(fixture.store.pinned().unwrap().len(), 2);
        assert_eq!(runtime.devices().await.unwrap_err(), RuntimeError::Busy);
        resume.send(()).unwrap();
    };
    let (left, ()) = tokio::join!(not_listed(&mut rdv, &runtime), before_delete);
    assert_eq!(left.result, Ok(()));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    link.late_grant(target.key()).await;
    drop(runtime);

    let reopened = fixture.runtime(&rdv);
    assert_eq!(
        *reopened.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    fixture.assert_left();
    assert!(&*unrelated.read().unwrap().unwrap() == b"keep");
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
    target.quiet().await;
}

#[tokio::test]
async fn leave_drains_status_and_late_status_grant_cannot_restore_pin() {
    let fixture = Fixture::new();
    let (mut rdv, runtime, mut control, target) = joined(&fixture).await;
    let runtime = Arc::new(runtime);
    let attempt = lose_grant(&runtime, &target).await;
    let key = target.key();
    let check = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.status(key, attempt).await }
    });
    let mut link = target.connect(Purpose::Status).await;
    assert!(link.receive().await == Frame::Status(attempt));

    assert_eq!(not_listed(&mut rdv, &runtime).await.result, Ok(()));
    assert_eq!(within(check).await.unwrap(), Err(RuntimeError::Closed));
    expect_closed(&mut control).await;
    link.late_grant(key).await;
    fixture.assert_left();
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
    target.quiet().await;
}
