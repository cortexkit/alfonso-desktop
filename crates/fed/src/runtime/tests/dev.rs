use std::sync::atomic::{AtomicBool, Ordering};

use cortexkit_fed_client::{
    ClientStore, CredentialStore, PeerEpoch,
    enrollment::{EnrollmentStore, PendingEnrollment},
};
use fed_core::{
    frame::EffectRef,
    identity::DeviceKeypair,
    rdv::{
        AccountSigningKeyPair,
        approval_wire::{EnrollmentView, fingerprint_code},
        device_approval as proof,
    },
};
use tokio::{task::JoinHandle, time::timeout};

use super::{
    fake::{LIMIT, Rendezvous, Request},
    *,
};
use crate::{
    Secrets, device_key, key_store::Change, signing_keys::SigningKeys, store::RecoveryItem,
};

const ENROLLMENT: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAW";
const CHALLENGE: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAX";
const START: &str = "/v1/device/enroll";
const SHORT: Duration = Duration::from_millis(80);

mod activation;
mod boot;
mod enrollment_log;
mod leave;
mod peer;
mod reopen;
mod signing_keys;
mod stop_join;
mod too_old;
mod withdrawal;

impl Fixture {
    fn runtime(&self, rdv: &Rendezvous) -> FedRuntime {
        self.runtime_checking(rdv, crate::signing_keys::tests::test_service_keys())
    }

    /// A runtime that checks an account's signing key with `keys`.
    fn runtime_checking(&self, rdv: &Rendezvous, keys: Arc<SigningKeys>) -> FedRuntime {
        FedRuntime::with_custody(rdv.url.clone(), self.store.clone(), keys, || {
            Ok(self.items.clone())
        })
    }

    fn view(&self) -> EnrollmentView {
        let key = device_key::load_or_create(&self.items.device_key).unwrap();
        view(
            key.public().to_hex(),
            key.cloud_signing_public_hex().unwrap(),
        )
    }

    fn save_pending(&self, rdv: &Rendezvous, enrollment: EnrollmentView) {
        let record = PendingEnrollment {
            enrollment,
            enrollment_token: "fixture-pending-token".into(),
            enrollment_token_issued_at_ms: None,
            control_url: rdv.url.clone(),
            push_seal_pubkey_hex: None,
            join: false,
            add_computer_pin: None,
        };
        self.secrets()
            .write_pending(&serde_json::to_vec(&record).unwrap())
            .unwrap();
    }

    fn secrets(&self) -> Secrets {
        Secrets::with_custody(self.store.clone(), || Ok(self.items.clone()))
            .unwrap()
            .0
    }

    fn save_leave_marker(&self) {
        self.store
            .set_account_recovery(RecoveryItem::Leave, true)
            .unwrap();
        self.items.leave_marker.write(b"leaving").unwrap();
    }

    fn save_bound_credential(&self) {
        self.secrets()
            .publish_sign_in(
                device_token(json!({"account_id": ACCOUNT})),
                AccountSigningKeyPair::from_seed("fixture-key", [3; 32]).pin(),
            )
            .unwrap();
    }
}

fn view(x: String, ed: String) -> EnrollmentView {
    let (fingerprint, _) = fingerprint_code("rendezvous", &x, &ed, Some(&x)).unwrap();
    EnrollmentView {
        enrollment_id: ENROLLMENT.into(),
        account: ACCOUNT.into(),
        roster: "rendezvous".into(),
        device_id: x.clone(),
        fingerprint,
        ed25519_pubkey_hex: ed,
        x25519_pubkey_hex: Some(x),
        device_name: "Desktop".into(),
        platform: "linux".into(),
        signin_method: "github".into(),
        created_at_ms: "1000".into(),
        activate_after_ms: "2000".into(),
        state: "pending".into(),
        state_version: "1".into(),
        installation_acknowledged: false,
        access_ready: false,
        automatic_hold: None,
        predecessor: None,
        projection_failure: None,
        // A device joining by sign-in, not by pairing with a computer.
        machine: None,
    }
}

fn device_token(claims: Value) -> String {
    format!("{}.seal", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

fn start(runtime: &Arc<FedRuntime>, input: JoinInput) -> JoinHandle<Result<(), RuntimeError>> {
    let runtime = runtime.clone();
    tokio::spawn(async move { runtime.start(input).await })
}

fn cancel(runtime: &Arc<FedRuntime>) -> JoinHandle<Result<CancelEnrollment, RuntimeError>> {
    let runtime = runtime.clone();
    tokio::spawn(async move { runtime.cancel_enrollment().await })
}

async fn result<T>(task: JoinHandle<T>) -> T {
    timeout(LIMIT, task)
        .await
        .expect("operation did not finish")
        .unwrap()
}

async fn challenge(rdv: &mut Rendezvous) -> Request {
    rdv.next("POST", &format!("{START}/challenge")).await
}

fn challenge_reply(request: Request) -> EnrollmentView {
    let view = view(
        request.body["x25519_pubkey_hex"].as_str().unwrap().into(),
        request.body["ed25519_pubkey_hex"].as_str().unwrap().into(),
    );
    request.reply(
        200,
        0,
        json!({
            "challenge_id": CHALLENGE,
            "nonce": "01".repeat(32),
            "server_eph_x25519_pubkey": DeviceKeypair::generate().unwrap().public().to_hex(),
            "expires_at_ms": "4000",
        }),
    );
    view
}

fn pending_reply(request: Request, view: &EnrollmentView, retry: u64) {
    request.reply(
        200,
        retry,
        json!({
            "status": "pending",
            "enrollment": view,
            "enrollment_token": "fixture-pending-token",
            "retry_after_s": retry,
        }),
    );
}

fn status_reply(request: Request, view: &EnrollmentView) {
    request.reply(200, 0, json!({"enrollment": view, "retry_after_s": 0}));
}

async fn poll(rdv: &mut Rendezvous) -> Request {
    rdv.next("GET", &format!("{START}ments/{ENROLLMENT}")).await
}

async fn possession(
    rdv: &mut Rendezvous,
    view: &EnrollmentView,
    purpose: &str,
    op: &str,
) -> Request {
    let request = rdv
        .next(
            "POST",
            &format!("{START}ments/{ENROLLMENT}/proof/challenge"),
        )
        .await;
    assert_eq!(request.body, json!({"purpose": purpose}));
    let nonce = URL_SAFE_NO_PAD.encode([0xdb; 32]);
    let transcript = proof::Possession {
        account: ACCOUNT.parse().unwrap(),
        lifecycle_generation: "1".parse().unwrap(),
        enrollment_id: ENROLLMENT.parse().unwrap(),
        enrollment_version: view.state_version.parse().unwrap(),
        target_approval_generation: "1".parse().unwrap(),
        owner_generation: "1".parse().unwrap(),
        target_approval_fingerprint: view.fingerprint.parse().unwrap(),
        challenge: proof::Challenge {
            id: CHALLENGE.parse().unwrap(),
            nonce: nonce.parse().unwrap(),
            expires_at_ms: "4000".parse().unwrap(),
        },
    }
    .build(match purpose {
        "collect" => proof::PossessionPurpose::Collect,
        "withdraw" => proof::PossessionPurpose::Withdraw,
        _ => unreachable!(),
    });
    request.reply(200, 0, json!({
        "purpose": purpose, "challenge_id": CHALLENGE, "nonce": nonce,
        "expires_at_ms": "4000", "account": ACCOUNT, "lifecycle_generation": "1",
        "enrollment_id": ENROLLMENT, "enrollment_version": view.state_version,
        "target_approval_generation": "1", "owner_generation": "1",
        "target_roster": view.roster, "target_device_id": view.device_id,
        "target_approval_fingerprint": view.fingerprint,
        "ed25519_pubkey_hex": view.ed25519_pubkey_hex, "x25519_pubkey_hex": view.x25519_pubkey_hex,
        "transcript": transcript.as_str(),
    }));
    rdv.next("POST", &format!("{START}ments/{ENROLLMENT}/{op}"))
        .await
}

async fn wait_for_state(runtime: &FedRuntime, state: RuntimeState) {
    let mut watch = runtime.watch();
    timeout(LIMIT, watch.wait_for(|actual| actual == &state))
        .await
        .unwrap_or_else(|_| panic!("never saw {state:?}"))
        .unwrap();
}

#[tokio::test]
async fn invalid_join_is_refused_before_requests_and_key_creation() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert!(fixture.items.device_key.read().unwrap().is_none());
    for (claims, name, age, expected) in [
        (
            json!({"account_id": "", "sub": ACCOUNT}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({"account_id": 7, "sub": ACCOUNT}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({"account_id": null, "sub": ACCOUNT}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({"sub": ""}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({"sub": 7}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({}),
            "Desktop",
            Duration::ZERO,
            RuntimeError::InvalidAccount,
        ),
        (
            json!({"account_id": ACCOUNT}),
            "",
            Duration::ZERO,
            RuntimeError::InvalidDeviceName,
        ),
        (
            json!({"account_id": ACCOUNT}),
            "Desktop",
            Duration::from_secs(300),
            RuntimeError::SignInExpired,
        ),
    ] {
        let error = runtime
            .start(input(claims.clone(), name, age))
            .await
            .unwrap_err();
        assert_eq!(error, expected);
        let printed = format!("{error:?} {error}");
        assert!(!printed.contains(&jwt(claims)) && !printed.contains(CONTEXT));
    }
    assert_eq!(
        runtime
            .start(input(
                json!({"sub": ACCOUNT}),
                &"e\u{301}".repeat(129),
                Duration::ZERO
            ))
            .await,
        Err(RuntimeError::InvalidDeviceName)
    );
    assert_eq!(
        JoinPlatform::try_from("other"),
        Err(RuntimeError::InvalidPlatform)
    );
    assert!(fixture.items.device_key.read().unwrap().is_none());
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

#[tokio::test]
async fn accepted_join_sends_normalized_name_and_prefers_account_id() {
    for claims in [
        json!({"account_id": ACCOUNT, "sub": "different-account"}),
        json!({"sub": ACCOUNT}),
        json!({"account_id": ACCOUNT, "sub": ["not a string"]}),
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let runtime = Arc::new(fixture.runtime(&rdv));
        let started = start(
            &runtime,
            input(claims, &"e\u{301}".repeat(128), Duration::ZERO),
        );
        let request = challenge(&mut rdv).await;
        assert_eq!(request.body["device_name"], "é".repeat(128));
        assert_eq!(request.body["platform"], "linux");
        assert_eq!(request.body["signin_context"], CONTEXT);
        // The client wire type omits an empty capabilities list on the wire.
        assert!(
            request
                .body
                .get("capabilities")
                .is_none_or(|v| v == &json!([]))
        );
        let enrollment = challenge_reply(request);
        let request = rdv.next("POST", START).await;
        pending_reply(request, &enrollment, 5);
        assert_eq!(result(started).await, Ok(()));
        let RuntimeState::Pending(approval) = runtime.watch().borrow().clone() else {
            panic!("no pending card");
        };
        assert_eq!(
            approval.code.as_deref(),
            Some(enrollment.validate().unwrap().as_str())
        );
        assert!(approval.next_poll_at.unwrap() > Instant::now() + Duration::from_secs(4));
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn marker_precedes_other_reads() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_leave_marker();
    fixture
        .items
        .token
        .set_mock_error(keyring::Error::NoStorageAccess("fixture error".into()));
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::CleanupRequired)
    );
    assert!(
        fixture.items.token.read().is_err(),
        "boot must not probe the token"
    );
    assert!(fixture.items.device_key.read().unwrap().is_none());
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn marker_and_other_read_failures_precede_saved_work() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    fixture
        .items
        .leave_marker
        .set_mock_error(keyring::Error::NoStorageAccess(
            "marker cannot be read".into(),
        ));
    fixture
        .items
        .token
        .set_mock_error(keyring::Error::NoStorageAccess(
            "token cannot be read".into(),
        ));
    for _ in 0..2 {
        let runtime = fixture.runtime(&rdv);
        assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
        assert_eq!(
            runtime.start(valid_input()).await,
            Err(RuntimeError::Unavailable)
        );
        rdv.quiet(SHORT).await;
        runtime.shutdown().await;
    }
    let runtime = fixture.runtime(&rdv);
    let request = poll(&mut rdv).await;
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));
    runtime.shutdown().await;
    drop(request);
}

#[tokio::test]
async fn incomplete_custody_never_starts_or_creates_a_key_at_boot() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    fixture.items.device_key.delete().unwrap();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert!(fixture.items.device_key.read().unwrap().is_none());
    runtime.shutdown().await;
    fixture.items.pending.delete().unwrap();

    fixture.save_bound_credential();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert!(fixture.items.device_key.read().unwrap().is_none());
    runtime.shutdown().await;

    let _ = fixture.view();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::joined());
    runtime.shutdown().await;

    fixture
        .store
        .write(|tx| {
            tx.execute("UPDATE account_pin SET key_id = 'wrong'", [])
                .unwrap();
            Ok(())
        })
        .unwrap();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    runtime.shutdown().await;

    fixture.store.reset().unwrap();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::CleanupRequired)
    );
    runtime.shutdown().await;
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn transition_recovers_without_starting_a_new_enrollment() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    let key = AccountSigningKeyPair::from_seed("fixture-key", [3; 32]);
    let transition = json!({"credential": {
        "device_token": device_token(json!({"account_id": ACCOUNT, "x25519_pubkey_hex": view.device_id})),
        "account_signing_key": key.pin(),
    }});
    fixture
        .secrets()
        .write_transition(&serde_json::to_vec(&transition).unwrap())
        .unwrap();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Installing);
    wait_for_state(&runtime, RuntimeState::joined()).await;
    assert!(fixture.items.transition.read().unwrap().is_none());
    assert!(fixture.items.token.read().unwrap().is_some());
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

#[tokio::test]
async fn the_account_id_is_known_only_while_joined() {
    let rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(runtime.account_id(), Err(RuntimeError::NotJoined));
    runtime.shutdown().await;

    let _ = fixture.view();
    fixture.save_bound_credential();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::joined());
    assert_eq!(runtime.account_id().as_deref(), Ok(ACCOUNT));
    runtime.shutdown().await;
}

/// A key store that lost everything while the database stayed, as on a
/// computer restored from a backup: joining makes a new key, and nothing sent
/// under the old one is left. Joining with the key still there keeps it all.
#[tokio::test]
async fn joining_with_a_new_key_leaves_nothing_sent_under_the_old_one() {
    for lost in [true, false] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let old_key = fixture.view().device_id;
        let old = fixture.store.local_identity().unwrap();
        let open = EffectRef {
            incarnation: old.incarnation.clone(),
            seq: fixture.store.next_sequence().unwrap(),
        };
        let computer = PeerEpoch {
            fingerprint: "computer".into(),
            incarnation: "theirs".into(),
            ledger_epoch: "their-epoch".into(),
        };
        fixture
            .store
            .record_intent(&computer, &open, "files", "rename")
            .unwrap();
        if lost {
            device_key::delete(&fixture.items.device_key).unwrap();
        }
        // When the new key is saved, the old store is already empty.
        let left = Arc::new(AtomicBool::new(false));
        fixture.items.device_key.before_next(Change::Write, {
            let (left, store) = (left.clone(), fixture.store.clone());
            move || left.store(store.has_unsettled("computer").unwrap(), Ordering::Relaxed)
        });

        let runtime = Arc::new(fixture.runtime(&rdv));
        let started = start(&runtime, valid_input());
        let joining = challenge_reply(challenge(&mut rdv).await);
        assert_eq!(joining.device_id == old_key, !lost);
        assert_eq!(fixture.store.has_unsettled("computer").unwrap(), !lost);
        assert_eq!(fixture.store.local_identity().unwrap() == old, !lost);
        assert!(!left.load(Ordering::Relaxed));
        timeout(LIMIT, runtime.shutdown()).await.unwrap();
        assert_eq!(result(started).await, Err(RuntimeError::Closed));
    }
}

#[tokio::test]
async fn held_start_refuses_a_second_start_and_shutdown_fences_late_reply() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    let enrollment = challenge_reply(challenge(&mut rdv).await);
    let request = rdv.next("POST", START).await;
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Starting);
    assert_eq!(
        timeout(SHORT, runtime.start(valid_input())).await.unwrap(),
        Err(RuntimeError::Busy)
    );
    rdv.quiet(SHORT).await;
    timeout(SHORT, runtime.shutdown()).await.unwrap();
    assert_eq!(result(started).await, Err(RuntimeError::Closed));
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::Closed)
    );
    assert_eq!(runtime.cancel_enrollment().await, Err(RuntimeError::Closed));
    pending_reply(request, &enrollment, 1);
    rdv.quiet(SHORT).await;
    assert!(fixture.items.pending.read().unwrap().is_none());
    assert!(fixture.items.device_key.read().unwrap().is_some());
}

#[tokio::test]
async fn first_poll_waits_for_service_delay_and_failed_poll_keeps_service_backoff() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    let enrollment = challenge_reply(challenge(&mut rdv).await);
    pending_reply(rdv.next("POST", START).await, &enrollment, 1);
    assert_eq!(result(started).await, Ok(()));
    rdv.quiet(Duration::from_millis(700)).await;
    let mut state = runtime.watch();
    state.borrow_and_update();
    poll(&mut rdv)
        .await
        .reply(503, 150, json!({"error": "unavailable"}));
    timeout(LIMIT, state.changed()).await.unwrap().unwrap();
    let RuntimeState::Pending(approval) = state.borrow().clone() else {
        panic!("retry must stay pending");
    };
    assert!(approval.next_poll_at.unwrap() >= Instant::now() + Duration::from_secs(149));
    runtime.shutdown().await;
}

#[tokio::test]
async fn waiting_approval_keeps_the_activation_time_from_each_status() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let mut state = runtime.watch();
    let started = start(&runtime, valid_input());
    let mut enrollment = challenge_reply(challenge(&mut rdv).await);
    // Recorded activation times: the first reply's date, a later date without
    // a warning address, and a date pulled back when a warning was accepted.
    enrollment.activate_after_ms = "1929182400000".into();
    pending_reply(rdv.next("POST", START).await, &enrollment, 1);
    assert_eq!(result(started).await, Ok(()));
    let activation = |state: &RuntimeState| match state {
        RuntimeState::Pending(approval) => approval.activate_after_ms,
        _ => panic!("the approval should still be waiting: {state:?}"),
    };
    assert_eq!(
        activation(&state.borrow_and_update()),
        Some(1_929_182_400_000)
    );
    for (wire, expected) in [
        ("1930305600000", 1_930_305_600_000),
        ("1926423000000", 1_926_423_000_000),
    ] {
        enrollment.activate_after_ms = wire.into();
        poll(&mut rdv).await.reply(
            200,
            1,
            json!({"enrollment": enrollment, "retry_after_s": 1}),
        );
        timeout(LIMIT, state.changed()).await.unwrap().unwrap();
        assert_eq!(activation(&state.borrow_and_update()), Some(expected));
    }
    runtime.shutdown().await;
}

#[tokio::test]
async fn enrollment_cooldown_keeps_the_service_delay_without_using_the_generic_refusal() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    challenge_reply(challenge(&mut rdv).await);
    rdv.next("POST", START).await.reply(
        429,
        120,
        json!({"error": "enrollment_cooldown", "retry_after_s": 180}),
    );
    assert_eq!(
        result(started).await,
        Err(RuntimeError::EnrollmentCooldown(Duration::from_secs(180)))
    );
    runtime.shutdown().await;
}

#[tokio::test]
async fn failed_poll_without_delay_uses_five_second_fallback() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    let runtime = fixture.runtime(&rdv);
    let mut state = runtime.watch();
    let sent = Instant::now();
    poll(&mut rdv)
        .await
        .reply(200, 0, json!({"invalid_status_reply": true}));
    timeout(LIMIT, state.changed()).await.unwrap().unwrap();
    let RuntimeState::Pending(approval) = state.borrow().clone() else {
        panic!("retry must stay pending");
    };
    let next = approval.next_poll_at.unwrap();
    assert!(next >= sent + Duration::from_secs(5));
    assert!(next <= Instant::now() + Duration::from_secs(5));
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

#[tokio::test]
async fn poll_refusal_keeps_pending_record_and_uses_fallback() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    let saved = fixture.items.pending.read().unwrap().unwrap();
    let runtime = fixture.runtime(&rdv);
    let mut state = runtime.watch();
    let request = poll(&mut rdv).await;
    let sent = Instant::now();
    request.reply(400, 0, json!({"error": "bad_request"}));
    timeout(LIMIT, state.changed()).await.unwrap().unwrap();
    let RuntimeState::Pending(approval) = state.borrow().clone() else {
        panic!("poll refusal must leave the enrollment pending");
    };
    assert_eq!(
        fixture.items.pending.read().unwrap().as_deref(),
        Some(saved.as_ref())
    );
    let next = approval.next_poll_at.unwrap();
    assert!(next >= sent + Duration::from_secs(5));
    assert!(next <= Instant::now() + Duration::from_secs(5));
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

async fn assert_terminal_enrollment(
    runtime: &FedRuntime,
    fixture: &Fixture,
    bound: bool,
    reason: Option<EnrollmentEnd>,
) {
    let expected = if bound {
        RuntimeState::joined()
    } else {
        RuntimeState::NotJoined { reason }
    };
    wait_for_state(runtime, expected).await;
    assert!(fixture.items.pending.read().unwrap().is_none());
    assert_eq!(fixture.items.token.read().unwrap().is_some(), bound);
    runtime.shutdown().await;
}

async fn terminal_poll_refusal(status: u16, code: &str, reason: Option<EnrollmentEnd>) {
    for bound in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        fixture.save_pending(&rdv, fixture.view());
        if bound {
            fixture.save_bound_credential();
        }
        let runtime = fixture.runtime(&rdv);
        poll(&mut rdv)
            .await
            .reply(status, 0, json!({"error": code}));
        assert_terminal_enrollment(&runtime, &fixture, bound, reason).await;
    }
}

#[tokio::test]
async fn poll_account_not_active_ends_without_a_sentence() {
    terminal_poll_refusal(403, "account_not_active", None).await;
}

#[tokio::test]
async fn poll_enrollment_not_found_ends_without_a_sentence() {
    terminal_poll_refusal(404, "enrollment_not_found", None).await;
}

#[tokio::test]
async fn poll_enrollment_cancelled_reports_withdrawn_unless_already_joined() {
    terminal_poll_refusal(409, "enrollment_cancelled", Some(EnrollmentEnd::Withdrawn)).await;
}

#[tokio::test]
async fn terminal_status_keeps_a_bound_credential_joined() {
    for cancelled in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let mut enrollment = fixture.view();
        fixture.save_pending(&rdv, enrollment.clone());
        fixture.save_bound_credential();
        let runtime = fixture.runtime(&rdv);
        if cancelled {
            enrollment.state = "cancelled".into();
        } else {
            enrollment.projection_failure = Some("enroll_limit".into());
        }
        status_reply(poll(&mut rdv).await, &enrollment);
        assert_terminal_enrollment(&runtime, &fixture, true, None).await;
    }
}

#[tokio::test]
async fn withdrawal_of_an_already_cancelled_request_respects_the_credential() {
    for bound in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let mut enrollment = fixture.view();
        fixture.save_pending(&rdv, enrollment.clone());
        if bound {
            fixture.save_bound_credential();
        }
        let runtime = Arc::new(fixture.runtime(&rdv));
        let initial_poll = poll(&mut rdv).await;
        let cancelled = cancel(&runtime);
        // A resumed request checks its status before it can start a withdrawal.
        status_reply(initial_poll, &enrollment);
        enrollment.state = "cancelled".into();
        status_reply(poll(&mut rdv).await, &enrollment);
        assert_eq!(
            result(cancelled).await,
            Ok(if bound {
                CancelEnrollment::Joined
            } else {
                CancelEnrollment::Ended(EnrollmentEnd::Withdrawn)
            })
        );
        assert_terminal_enrollment(&runtime, &fixture, bound, Some(EnrollmentEnd::Withdrawn)).await;
    }
}

#[derive(Clone, Copy)]
enum PollResult {
    Active,
    Denied,
    Withdrawn,
    Pending,
}

async fn cancel_behind_poll(outcome: PollResult) {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let mut enrollment = fixture.view();
    fixture.save_pending(&rdv, enrollment.clone());
    let runtime = Arc::new(fixture.runtime(&rdv));
    let in_flight = poll(&mut rdv).await;
    let mut cancelled = cancel(&runtime);
    assert!(
        timeout(SHORT, &mut cancelled).await.is_err(),
        "cancel must wait for the poll"
    );
    rdv.quiet(SHORT).await;

    let result_expected = match outcome {
        PollResult::Active => {
            enrollment.state = "active".into();
            enrollment.access_ready = true;
            status_reply(in_flight, &enrollment);
            let collect = possession(&mut rdv, &enrollment, "collect", "collect").await;
            let key = AccountSigningKeyPair::from_seed("fixture-key", [3; 32]);
            let payload = json!({"type": "registry_snapshot", "rows": []});
            collect.reply(200, 0, json!({
                "status": "active",
                "enrollment_id": ENROLLMENT,
                "device_token": device_token(json!({"account_id": ACCOUNT, "x25519_pubkey_hex": enrollment.device_id})),
                "token_expires_at_ms": "4000",
                "account_signing_key": key.pin(),
                "account_key_certificate": signing_keys::test_service_proof(),
                "registry_snapshot": {"key_id": key.key_id(), "sig_hex": key.sign_value(&payload).unwrap(), "payload": payload},
            }));
            CancelEnrollment::Joined
        }
        PollResult::Denied => {
            enrollment.projection_failure = Some("enroll_limit".into());
            status_reply(in_flight, &enrollment);
            CancelEnrollment::Ended(EnrollmentEnd::Denied)
        }
        PollResult::Withdrawn => {
            enrollment.state = "cancelled".into();
            status_reply(in_flight, &enrollment);
            CancelEnrollment::Ended(EnrollmentEnd::Withdrawn)
        }
        PollResult::Pending => {
            status_reply(in_flight, &enrollment);
            status_reply(poll(&mut rdv).await, &enrollment);
            let withdraw = possession(&mut rdv, &enrollment, "withdraw", "cancel").await;
            enrollment.state = "cancelled".into();
            withdraw.reply(200, 0, json!({"enrollment": enrollment}));
            CancelEnrollment::Ended(EnrollmentEnd::Withdrawn)
        }
    };

    assert_eq!(result(cancelled).await, Ok(result_expected));
    assert!(fixture.items.pending.read().unwrap().is_none());
    let expected_state = match result_expected {
        CancelEnrollment::Joined => RuntimeState::joined(),
        CancelEnrollment::Ended(reason) => RuntimeState::NotJoined {
            reason: Some(reason),
        },
    };
    assert_eq!(*runtime.watch().borrow(), expected_state);
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
    assert_eq!(
        fixture.items.token.read().unwrap().is_some(),
        result_expected == CancelEnrollment::Joined
    );
}

#[tokio::test]
async fn queued_cancel_reports_active_or_terminal_poll_without_withdrawing() {
    for outcome in [
        PollResult::Active,
        PollResult::Denied,
        PollResult::Withdrawn,
    ] {
        cancel_behind_poll(outcome).await;
    }
}

#[tokio::test]
async fn queued_cancel_withdraws_once_after_pending_poll() {
    cancel_behind_poll(PollResult::Pending).await;
}

#[tokio::test]
async fn lost_withdraw_reply_is_not_resent_and_poll_resolves_it() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    let mut enrollment = challenge_reply(challenge(&mut rdv).await);
    pending_reply(rdv.next("POST", START).await, &enrollment, 1);
    assert_eq!(result(started).await, Ok(()));
    let cancelled = cancel(&runtime);
    status_reply(poll(&mut rdv).await, &enrollment);
    drop(possession(&mut rdv, &enrollment, "withdraw", "cancel").await);
    assert_eq!(result(cancelled).await, Err(RuntimeError::UnknownOutcome));
    assert_eq!(
        runtime.cancel_enrollment().await,
        Err(RuntimeError::UnknownOutcome)
    );
    enrollment.state = "cancelled".into();
    status_reply(poll(&mut rdv).await, &enrollment);
    wait_for_state(
        &runtime,
        RuntimeState::NotJoined {
            reason: Some(EnrollmentEnd::Withdrawn),
        },
    )
    .await;
    assert!(fixture.items.pending.read().unwrap().is_none());
    assert!(fixture.items.token.read().unwrap().is_none());
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}
