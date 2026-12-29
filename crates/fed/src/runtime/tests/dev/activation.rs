use std::{future::Future, pin::Pin};

use cortexkit_fed_client::{
    control::{ControlCredentials, ControlError, account_binding_for_pin},
    remote_pairing::{PairingDetails, PairingHooks, PairingState},
};
use fed_core::{
    identity::PublicKey,
    rdv::{Candidate, CandidateKind, CandidateProvenance, RegistryRow},
    remote_pair::{Class, Decision},
};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::{super::fake::Control, *};

const EXPIRES: &str = "9000000000000";

mod link;
mod pairing;

#[test]
fn control_credential_distinguishes_unenrolled_from_unreadable() {
    let fixture = Fixture::new();
    let secrets = fixture.secrets();
    assert!(
        matches!(secrets.credential(), Err(ControlError::NotEnrolled)),
        "an empty credential store should report NotEnrolled"
    );

    fixture
        .items
        .token
        .set_mock_error(keyring::Error::NoStorageAccess(
            "key store is locked".into(),
        ));
    assert!(
        matches!(secrets.credential(), Err(ControlError::LocalCredential(_))),
        "an unreadable bearer should report LocalCredential"
    );

    secrets.write_pending(b"pending enrollment").unwrap();
    assert!(secrets.waiting_for_approval().unwrap());
    assert!(matches!(
        secrets.credential(),
        Err(ControlError::LocalCredential(_))
    ));
    secrets.delete_pending().unwrap();

    install(&fixture);
    fixture.items.token.delete().unwrap();
    assert!(
        matches!(secrets.credential(), Err(ControlError::LocalCredential(_))),
        "a missing bearer with a saved account pin should report LocalCredential"
    );
}

#[test]
fn saving_enrollment_notifies_control_credentials() {
    let fixture = Fixture::new();
    let secrets = fixture.secrets();
    let mut changes = secrets.enrollment_changes().expect("enrollment watch");
    assert!(!changes.has_changed().unwrap());

    secrets.write_pending(b"pending enrollment").unwrap();
    assert!(
        changes.has_changed().unwrap(),
        "saving pending approval should notify the enrollment watch"
    );
    changes.mark_unchanged();

    let token = active_token(&fixture.view().device_id);
    secrets
        .publish_sign_in(token.clone(), signer().pin())
        .unwrap();
    assert!(
        changes.has_changed().unwrap(),
        "saving the joined credential should notify the enrollment watch"
    );
    assert_eq!(secrets.credential().unwrap().device_token, token);
}

#[test]
fn a_failed_pending_read_does_not_allow_control_to_dial() {
    let fixture = Fixture::new();
    let (secrets, ..) =
        Secrets::with_custody(fixture.store.clone(), || Ok(fixture.items.clone())).unwrap();
    fixture
        .items
        .pending
        .set_mock_error(keyring::Error::NoStorageAccess(
            "key store is locked".into(),
        ));
    assert!(matches!(
        secrets.waiting_for_approval(),
        Err(ControlError::LocalCredential(_))
    ));
    assert!(!secrets.waiting_for_approval().unwrap());
    fixture.items.pending.write(b"pending enrollment").unwrap();
    assert!(secrets.waiting_for_approval().unwrap());
}

pub(super) fn signer() -> AccountSigningKeyPair {
    AccountSigningKeyPair::from_seed("fixture-key", [3; 32])
}

fn active_token(device_key: &str) -> String {
    device_token(json!({
        "account_id": ACCOUNT,
        "x25519_pubkey_hex": device_key,
        "token_id": "01ARZ3NDEKTSV4RRFFQ69G5FAY",
        "token_version": "1",
        "expires_at_ms": EXPIRES,
    }))
}

pub(super) fn install(fixture: &Fixture) -> PublicKey {
    let key = fixture.view().device_id;
    let (secrets, ..) =
        Secrets::with_custody(fixture.store.clone(), || Ok(fixture.items.clone())).unwrap();
    secrets
        .publish_sign_in(active_token(&key), signer().pin())
        .unwrap();
    PublicKey::from_hex(&key).unwrap()
}

async fn send(control: &mut Control, message: Value) {
    control
        .send(Message::Text(message.to_string().into()))
        .await
        .unwrap();
}

async fn next_message(control: &mut Control) -> Value {
    timeout(LIMIT, async {
        loop {
            match control.next().await.unwrap().unwrap() {
                Message::Text(text) => return serde_json::from_str(&text).unwrap(),
                Message::Ping(_) | Message::Pong(_) => {}
                _ => panic!("expected a control message"),
            }
        }
    })
    .await
    .expect("no client control message")
}

pub(super) async fn expect_closed(control: &mut Control) {
    timeout(LIMIT, async {
        loop {
            match control.next().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                None | Some(Err(_) | Ok(Message::Close(_))) => break,
                Some(Ok(_)) => panic!("client sent a control message after shutdown"),
            }
        }
    })
    .await
    .expect("shutdown did not close the control WebSocket");
}

pub(super) async fn hello(rdv: &mut Rendezvous) -> Control {
    let mut control = rdv.control().await;
    send(
        &mut control,
        json!({
            "type": "hello_challenge",
            "challenge_id": CHALLENGE,
            "nonce": "01".repeat(32),
            "server_eph_x25519_pubkey": DeviceKeypair::generate().unwrap().public().to_hex(),
            "expires_at_ms": EXPIRES,
        }),
    )
    .await;
    let message = next_message(&mut control).await;
    assert_eq!(message["type"], "hello");
    assert_eq!(message["challenge_id"], CHALLENGE);
    control
}

fn signed(payload: Value) -> Value {
    let key = signer();
    json!({
        "type": "signed",
        "key_id": key.key_id(),
        "sig_hex": key.sign_value(&payload).unwrap(),
        "payload": payload,
    })
}

fn candidate(kind: CandidateKind, addr: Option<&str>) -> Candidate {
    Candidate {
        kind,
        provenance: CandidateProvenance::SelfReported,
        addr: addr.map(str::to_owned),
        generation: 1_u64.into(),
        observed_at_ms: 1_u64.into(),
        expires_at_ms: EXPIRES.parse::<u64>().unwrap().into(),
    }
}

fn row(
    key: PublicKey,
    name: &str,
    capabilities: &[&str],
    candidates: Vec<Candidate>,
) -> RegistryRow {
    RegistryRow {
        x25519_pubkey_hex: key.to_hex(),
        ed25519_pubkey_hex: signer().pin().ed25519_pubkey_hex,
        name: name.into(),
        platform: "linux".into(),
        capabilities: capabilities
            .iter()
            .map(|capability| (*capability).to_owned())
            .collect(),
        candidates,
        last_seen_ms: 1_u64.into(),
        online: true,
        reenrolled_after_tombstone: false,
        enrollment_id: ENROLLMENT.into(),
        supersession_generation: Some(1_u64.into()),
    }
}

fn key(byte: u8) -> PublicKey {
    PublicKey::try_from_bytes([byte; 32]).unwrap()
}

async fn assert_revision(runtime: &FedRuntime, device_list_revision: u64) {
    wait_for_state(
        runtime,
        RuntimeState::Joined {
            device_list_revision,
            pairing: None,
        },
    )
    .await;
}

async fn snapshot(control: &mut Control, rows: &[RegistryRow]) {
    send(
        control,
        signed(json!({"type":"registry_snapshot", "server_seq":"1", "devices":rows})),
    )
    .await;
}

pub(super) async fn reply_active(
    rdv: &mut Rendezvous,
    pending_poll: Request,
    mut enrolled: EnrollmentView,
) {
    enrolled.state = "active".into();
    enrolled.access_ready = true;
    status_reply(pending_poll, &enrolled);
    let collect = possession(rdv, &enrolled, "collect", "collect").await;
    let mut answer = active_answer(&enrolled.device_id);
    answer["account_key_certificate"] = signing_keys::test_service_proof();
    collect.reply(200, 0, answer);
}

/// The answer that lets the device with this key into the account.
pub(super) fn active_answer(device_key: &str) -> Value {
    let payload = json!({"type": "registry_snapshot", "rows": []});
    json!({
        "status": "active",
        "enrollment_id": ENROLLMENT,
        "device_token": active_token(device_key),
        "token_expires_at_ms": EXPIRES,
        "account_signing_key": signer().pin(),
        "registry_snapshot": {"key_id": signer().key_id(), "sig_hex": signer().sign_value(&payload).unwrap(), "payload": payload},
    })
}

#[tokio::test]
async fn activation_after_poll_and_joined_boot_each_open_one_dial_only_control() {
    let fixture = Fixture::new();
    let mut rdv = Rendezvous::new().await;
    let enrolled = fixture.view();
    fixture.save_pending(&rdv, enrolled.clone());
    let runtime = fixture.runtime(&rdv);
    let pending_poll = poll(&mut rdv).await;
    assert_eq!(
        runtime.devices().await.unwrap_err(),
        RuntimeError::NotJoined
    );
    rdv.quiet_control(SHORT).await;

    reply_active(&mut rdv, pending_poll, enrolled).await;

    let mut control = hello(&mut rdv).await;
    assert_revision(&runtime, 0).await;
    let peer = row(
        key(12),
        "Computer",
        &["fed-serve"],
        vec![candidate(CandidateKind::Relay, None)],
    );
    snapshot(&mut control, &[peer]).await;
    assert_revision(&runtime, 1).await;
    rdv.quiet_control(SHORT).await;
    rdv.quiet(SHORT).await;
    assert!(
        timeout(SHORT, next_message(&mut control)).await.is_err(),
        "dial-only must not advertise candidates"
    );

    let saved_key = fixture.items.device_key.read().unwrap().unwrap();
    let saved_token = fixture.items.token.read().unwrap().unwrap();
    timeout(LIMIT, runtime.shutdown()).await.unwrap();
    expect_closed(&mut control).await;
    assert_eq!(runtime.devices().await.unwrap_err(), RuntimeError::Closed);
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::Closed)
    );
    assert_eq!(runtime.cancel_enrollment().await, Err(RuntimeError::Closed));
    assert!(fixture.items.device_key.read().unwrap().unwrap() == saved_key);
    assert!(fixture.items.token.read().unwrap().unwrap() == saved_token);
    drop(runtime);
    drop(control);

    let reopened = fixture.runtime(&rdv);
    let mut control = hello(&mut rdv).await;
    assert_revision(&reopened, 0).await;
    let devices = reopened.devices().await.unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].key, key(12));
    assert!(
        timeout(SHORT, next_message(&mut control)).await.is_err(),
        "dial-only must not advertise candidates after reopen"
    );
    rdv.quiet_control(SHORT).await;
    rdv.quiet(SHORT).await;
    timeout(LIMIT, reopened.shutdown()).await.unwrap();
}

#[tokio::test]
async fn device_list_applies_snapshot_and_delta_filters_by_computer_key_and_route() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let own = install(&fixture);
    let runtime = fixture.runtime(&rdv);
    let mut control = hello(&mut rdv).await;
    let mixed = row(
        key(12),
        "My computer",
        &["fed-serve", "remote-pair"],
        vec![
            candidate(CandidateKind::Public, Some("203.0.113.5:9000")),
            candidate(CandidateKind::Relay, None),
            candidate(CandidateKind::Lan, Some("192.0.2.3:9000")),
        ],
    );
    let relay_only = || vec![candidate(CandidateKind::Relay, None)];
    snapshot(
        &mut control,
        &[
            mixed.clone(),
            row(own, "This desktop", &["fed-serve"], relay_only()),
            row(key(13), "App", &[], relay_only()),
            row(key(14), "Unreachable", &["fed-serve"], vec![]),
            RegistryRow {
                reenrolled_after_tombstone: true,
                ..row(key(15), "Relay only", &["fed-serve"], relay_only())
            },
        ],
    )
    .await;
    assert_revision(&runtime, 1).await;

    let binding = account_binding_for_pin(ACCOUNT, &signer().pin());
    fixture
        .store
        .write(|tx| {
            let insert = |binding: &str, peer: PublicKey, body: &[u8]| {
                tx.execute(
                    "INSERT INTO registry(account_binding, peer, row) VALUES (?1, ?2, ?3)",
                    rusqlite::params![binding, peer.to_hex(), body],
                )
                .map_err(crate::store::backend)
            };
            insert(&binding, key(16), b"unreadable")?;
            let other = row(key(17), "Other account", &["fed-serve"], relay_only());
            let encoded = serde_json::to_vec(&other).unwrap();
            insert("old-binding", key(17), &encoded)?;
            insert(&binding, key(18), &encoded)?;
            Ok(())
        })
        .unwrap();

    let targets = runtime.devices().await.unwrap();
    assert_eq!(
        targets.iter().map(|target| target.key).collect::<Vec<_>>(),
        [key(12), key(15)]
    );
    assert_eq!(targets[0].name, "My computer");
    assert_eq!(targets[0].direct, ["203.0.113.5:9000", "192.0.2.3:9000"]);
    assert!(targets[0].relay);
    assert!(targets[1].direct.is_empty());
    assert!(targets[1].relay);
    let computers = runtime.computers().await.unwrap();
    assert_eq!(
        computers
            .iter()
            .map(|computer| (computer.target.key, computer.joined_again))
            .collect::<Vec<_>>(),
        [(key(12), false), (key(15), true)]
    );

    send(
        &mut control,
        signed(json!({
            "type":"registry_delta", "server_seq":"2", "device":mixed, "change":"removed",
        })),
    )
    .await;
    assert_revision(&runtime, 2).await;
    let targets = runtime.devices().await.unwrap();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].key, key(15));
    runtime.shutdown().await;
}

struct Decline;

impl PairingHooks for Decline {
    fn confirm<'a, 'hook>(
        &'a self,
        _details: PairingDetails,
    ) -> Pin<Box<dyn Future<Output = Decision> + Send + 'hook>>
    where
        'a: 'hook,
        Self: 'hook,
    {
        Box::pin(std::future::ready(Decision::Decline))
    }
}

#[tokio::test]
async fn pairing_factory_uses_the_active_control_relay_channel() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let own = install(&fixture);
    let runtime = fixture.runtime(&rdv);
    let mut control = hello(&mut rdv).await;
    // The relay opener has to be the lower key. No Noise exchange is needed
    // here; the first relay_open is enough to identify the channel in use.
    let peer = key(u8::MAX);
    assert!(own < peer);
    snapshot(
        &mut control,
        &[row(
            peer,
            "Computer",
            &["fed-serve"],
            vec![candidate(CandidateKind::Relay, None)],
        )],
    )
    .await;
    assert_revision(&runtime, 1).await;

    let pairing = runtime.dev.activation().unwrap().pairing(Arc::new(Decline));
    let target = runtime.devices().await.unwrap().pop().unwrap();
    let handle = pairing.start(target, Class::App).await.unwrap();
    let message = next_message(&mut control).await;
    assert_eq!(message["type"], "relay_open");
    assert_eq!(message["to"], peer.to_hex());

    handle.cancel();
    timeout(
        LIMIT,
        handle
            .states()
            .wait_for(|state| *state == PairingState::Cancelled),
    )
    .await
    .unwrap()
    .unwrap();
    timeout(LIMIT, runtime.shutdown()).await.unwrap();
}
