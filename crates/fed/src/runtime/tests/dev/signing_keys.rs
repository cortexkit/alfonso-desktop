//! An account key always needs proof, including on an older service and
//! after a restart while approval is pending.

use std::sync::atomic::Ordering;

use super::{
    activation::{active_answer, signer},
    enrollment_log::capture,
    *,
};
use crate::{
    StoppedJoin,
    signing_keys::{
        KeyListCall,
        tests::{Issuer, sample, sample_root, service},
    },
};

/// The answer that lets the device in, with this certificate for its key.
fn answer(device_key: &str, certificate: Value) -> Value {
    let mut answer = active_answer(device_key);
    answer["account_key_certificate"] = certificate;
    answer
}

/// The certificate of the fake account's own key.
fn proof(issuer: &Issuer) -> Value {
    let pin = signer().pin();
    issuer.certificate(ACCOUNT, &pin.key_id, &pin.ed25519_pubkey_hex)
}

pub(super) fn test_service_proof() -> Value {
    proof(crate::signing_keys::tests::test_service_issuer())
}

fn joined(runtime: &FedRuntime) -> bool {
    matches!(*runtime.watch().borrow(), RuntimeState::Joined { .. })
}

/// A join up to the request that brings the account's key.
async fn enrolling(
    runtime: &Arc<FedRuntime>,
    rdv: &mut Rendezvous,
) -> (JoinHandle<Result<(), RuntimeError>>, Request, String) {
    let started = start(runtime, valid_input());
    let request = challenge(rdv).await;
    assert!(!request.asks_for_certificate, "no key comes with it");
    let view = challenge_reply(request);
    (started, rdv.next("POST", START).await, view.device_id)
}

/// Answers a status read with the news that the request was approved, and
/// gives the request for the account's key that follows.
async fn approved(rdv: &mut Rendezvous, status: Request, view: &EnrollmentView) -> Request {
    let mut view = view.clone();
    view.state = "active".into();
    view.access_ready = true;
    status_reply(status, &view);
    possession(rdv, &view, "collect", "collect").await
}

async fn told(runtime: &FedRuntime, unproven: bool) {
    timeout(
        LIMIT,
        runtime.key_unproven().wait_for(|now| *now == unproven),
    )
    .await
    .unwrap_or_else(|_| panic!("never said {unproven}"))
    .unwrap();
}

/// Losing contact with the local service must not change the proof a join asks for.
#[tokio::test]
async fn an_older_service_cannot_turn_off_the_account_proof() {
    for resume in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let view = fixture.view();
        if resume {
            fixture.save_pending(&rdv, view.clone());
        }
        let saved = fixture.items.pending.read().unwrap();
        let keys = SigningKeys::shipped(service([Err("older service".to_owned())]).0);
        let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
        if resume {
            let status = poll(&mut rdv).await;
            let collect = approved(&mut rdv, status, &view).await;
            assert!(
                collect.asks_for_certificate,
                "resuming without a certificate request"
            );
            collect.reply(200, 0, active_answer(&view.device_id));
            told(&runtime, true).await;
        } else {
            let (started, request, device) = enrolling(&runtime, &mut rdv).await;
            assert!(
                request.asks_for_certificate,
                "joining without a certificate request"
            );
            request.reply(200, 0, active_answer(&device));
            assert_eq!(result(started).await, Err(RuntimeError::AccountKeyUnproven));
        }
        assert!(!joined(&runtime));
        assert_eq!(fixture.items.pending.read().unwrap(), saved);
        assert!(fixture.items.token.read().unwrap().is_none());
        assert!(fixture.items.transition.read().unwrap().is_none());
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn a_key_that_the_list_proves_joins_at_either_step() {
    let issuer = Issuer::new();
    for collects in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let (call, asked) = service([Ok(issuer.list(1, Some("active")))]);
        let keys = SigningKeys::new(call, Some(issuer.root()));
        let view = fixture.view();
        if collects {
            fixture.save_pending(&rdv, view.clone());
        }
        let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
        let request = if collects {
            let status = poll(&mut rdv).await;
            approved(&mut rdv, status, &view).await
        } else {
            enrolling(&runtime, &mut rdv).await.1
        };
        assert!(request.asks_for_certificate);
        request.reply(200, 0, answer(&view.device_id, proof(&issuer)));
        timeout(
            LIMIT,
            runtime
                .watch()
                .wait_for(|state| matches!(state, RuntimeState::Joined { .. })),
        )
        .await
        .expect("a proven key joins")
        .unwrap();
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert!(!*runtime.key_unproven().borrow());
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn an_unproven_key_saves_nothing_and_the_next_try_can_join() {
    let issuer = Issuer::new();
    let pin = signer().pin();
    let other = AccountSigningKeyPair::from_seed("fixture-key", [4; 32]).pin();
    for certificate in [
        None,
        Some(json!("no certificate")),
        // Signed by a key that isn't on the list.
        Some(proof(&Issuer::new())),
        Some(issuer.certificate(ACCOUNT, &pin.key_id, &other.ed25519_pubkey_hex)),
        Some(issuer.certificate(ENROLLMENT, &pin.key_id, &pin.ed25519_pubkey_hex)),
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        // The service is away at the second try, and the first try's list counts.
        let (call, _) = service([Ok(issuer.list(1, Some("active"))), Err("away".into())]);
        let keys = SigningKeys::new(call, Some(issuer.root()));
        let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
        for _ in 0..2 {
            let (started, request, device) = enrolling(&runtime, &mut rdv).await;
            request.reply(
                200,
                0,
                match &certificate {
                    Some(certificate) => answer(&device, certificate.clone()),
                    None => active_answer(&device),
                },
            );
            assert_eq!(
                result(started).await,
                Err(RuntimeError::AccountKeyUnproven),
                "{certificate:?}"
            );
            assert_eq!(
                *runtime.watch().borrow(),
                RuntimeState::NotJoined { reason: None }
            );
            assert!(fixture.items.token.read().unwrap().is_none());
            assert!(fixture.items.transition.read().unwrap().is_none());
        }

        let (started, request, device) = enrolling(&runtime, &mut rdv).await;
        request.reply(200, 0, answer(&device, proof(&issuer)));
        assert_eq!(result(started).await, Ok(()));
        assert!(joined(&runtime));
        runtime.shutdown().await;
    }
}

/// The recorded list has no key for certifying accounts. The service is asked
/// for a newer one, once, before the answer is refused.
#[tokio::test]
async fn the_recorded_list_proves_no_account_key() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (call, asked) = service([
        Ok(sample("reply-refresh-failed.json")),
        Ok(sample("reply-refresh-unchanged.json")),
    ]);
    let keys = SigningKeys::new(call, Some(sample_root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let (started, request, device) = enrolling(&runtime, &mut rdv).await;
    assert!(request.asks_for_certificate, "the recorded list counts");
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    request.reply(200, 0, answer(&device, proof(&Issuer::new())));
    assert_eq!(result(started).await, Err(RuntimeError::AccountKeyUnproven));
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    assert!(fixture.items.token.read().unwrap().is_none());
    runtime.shutdown().await;
}

#[tokio::test]
async fn a_key_that_only_the_newest_list_proves_joins() {
    let issuer = Issuer::new();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (call, asked) = service([Ok(issuer.list(1, None)), Ok(issuer.list(2, Some("active")))]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let (started, request, device) = enrolling(&runtime, &mut rdv).await;
    request.reply(200, 0, answer(&device, proof(&issuer)));
    assert_eq!(result(started).await, Ok(()));
    assert!(joined(&runtime));
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    runtime.shutdown().await;
}

/// Each reason for having no list, a list somebody else signed among them.
#[tokio::test]
async fn without_a_verified_list_no_account_key_is_accepted() {
    let issuer = Issuer::new();
    let answered = |answer: Result<String, &str>| service([answer.map_err(str::to_owned)]).0;
    let root = || Some(issuer.root());
    let forged = {
        let mut list: Value = serde_json::from_str(&Issuer::new().list(1, Some("active"))).unwrap();
        list["key_id"] = json!(issuer.root().key_id);
        list.to_string()
    };
    for (call, root, why) in [
        (
            answered(Err("the CortexKit service has no list of signing keys")),
            root(),
            "the CortexKit service has no list of signing keys",
        ),
        (
            answered(Err("the CortexKit service is too old")),
            root(),
            "the CortexKit service is too old",
        ),
        (
            answered(Err("no connection to the CortexKit service")),
            root(),
            "no connection to the CortexKit service",
        ),
        (
            answered(Ok(issuer.list(1, Some("active")))),
            None,
            "this build has no root key for CortexKit’s list of signing keys",
        ),
        (
            answered(Ok(forged)),
            root(),
            "the list doesn’t verify (invalid_signature)",
        ),
    ] {
        let (warnings, _capture) = capture();
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let keys = SigningKeys::new(call, root);
        let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
        let (started, request, device) = enrolling(&runtime, &mut rdv).await;
        assert!(request.asks_for_certificate, "{why}");
        request.reply(200, 0, active_answer(&device));
        assert_eq!(
            result(started).await,
            Err(RuntimeError::AccountKeyUnproven),
            "{why}"
        );
        assert!(!joined(&runtime));
        assert!(fixture.items.token.read().unwrap().is_none());
        assert!(fixture.items.transition.read().unwrap().is_none());
        {
            let warnings = warnings.lock().unwrap();
            assert_eq!(warnings.len(), 2, "{warnings:?}");
            assert_eq!(
                warnings[0],
                format!("message=no verified list to check the account's signing key: {why}")
            );
            assert!(
                warnings[1]
                    .contains("enrollment start failed: the account signing key was not proven")
            );
        }
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn a_join_can_use_the_bundled_list_while_the_service_is_offline() {
    let issuer = Issuer::new();
    let keys = crate::signing_keys::tests::with_offline_service(&issuer);
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let (started, request, device) = enrolling(&runtime, &mut rdv).await;
    assert!(request.asks_for_certificate);
    request.reply(200, 0, answer(&device, proof(&issuer)));
    assert_eq!(result(started).await, Ok(()));
    assert!(joined(&runtime));
    runtime.shutdown().await;
}

#[tokio::test]
async fn even_a_certificate_cannot_join_with_no_trusted_list() {
    let issuer = Issuer::new();
    let (call, asked) = service([Err("unavailable".into())]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let (started, request, device) = enrolling(&runtime, &mut rdv).await;
    assert!(request.asks_for_certificate);
    request.reply(200, 0, answer(&device, proof(&issuer)));
    assert_eq!(result(started).await, Err(RuntimeError::AccountKeyUnproven));
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    assert!(!joined(&runtime));
    assert!(fixture.items.token.read().unwrap().is_none());
    assert!(fixture.items.transition.read().unwrap().is_none());
    runtime.shutdown().await;
}

/// An app that starts goes on with a saved request, maybe before it reaches
/// the service.
#[tokio::test]
async fn a_list_that_comes_while_the_request_waits_still_counts() {
    let issuer = Issuer::new();
    let (warnings, _capture) = capture();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    fixture.save_pending(&rdv, view.clone());
    let (call, asked) = service([
        Err("away".into()),
        Err("away".into()),
        Ok(issuer.list(1, Some("active"))),
    ]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = fixture.runtime_checking(&rdv, keys);
    for _ in 0..2 {
        let status = json!({"enrollment": view, "retry_after_s": 1});
        poll(&mut rdv).await.reply(200, 1, status);
    }
    let status = poll(&mut rdv).await;
    let collect = approved(&mut rdv, status, &view).await;
    assert!(collect.asks_for_certificate);
    assert_eq!(asked.load(Ordering::Relaxed), 3);
    assert_eq!(warnings.lock().unwrap().len(), 1, "the same is said once");
    runtime.shutdown().await;
}

#[tokio::test]
async fn an_approved_request_with_an_unproven_key_stays_and_can_be_tried_again() {
    let issuer = Issuer::new();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    fixture.save_pending(&rdv, view.clone());
    let saved = fixture.items.pending.read().unwrap();
    let (call, _) = service([Ok(issuer.list(1, Some("active")))]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = fixture.runtime_checking(&rdv, keys);
    let status = poll(&mut rdv).await;
    let collect = approved(&mut rdv, status, &view).await;
    collect.reply(200, 0, active_answer(&view.device_id));
    told(&runtime, true).await;
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));
    assert_eq!(fixture.items.pending.read().unwrap(), saved);
    assert!(fixture.items.token.read().unwrap().is_none());
    // Other failed polls come again after five seconds, this one after a minute.
    rdv.quiet(Duration::from_secs(6)).await;

    // Pressing Try again asks at once. A service that can't prove its key just
    // then has refused nothing.
    runtime.collect();
    let status = poll(&mut rdv).await;
    let collect = approved(&mut rdv, status, &view).await;
    collect.reply(503, 1, json!({"error": "account_key_unavailable"}));
    let status = poll(&mut rdv).await;
    assert!(*runtime.key_unproven().borrow(), "nothing was proven");
    assert_eq!(fixture.items.pending.read().unwrap(), saved);
    let collect = approved(&mut rdv, status, &view).await;
    collect.reply(200, 0, answer(&view.device_id, proof(&issuer)));
    told(&runtime, false).await;
    assert!(joined(&runtime));
    assert!(fixture.items.pending.read().unwrap().is_none());
    runtime.shutdown().await;
}

/// The account has taken the app in, so the request can't be withdrawn any
/// more, and the app can't join either.
#[tokio::test]
async fn cancelling_an_approved_request_with_an_unproven_key_forgets_it() {
    let issuer = Issuer::new();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    fixture.save_pending(&rdv, view.clone());
    let (call, _) = service([Ok(issuer.list(1, Some("active")))]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let status = poll(&mut rdv).await;
    let collect = approved(&mut rdv, status, &view).await;
    collect.reply(200, 0, active_answer(&view.device_id));
    told(&runtime, true).await;

    let cancelled = cancel(&runtime);
    status_reply(poll(&mut rdv).await, &view);
    possession(&mut rdv, &view, "withdraw", "cancel")
        .await
        .reply(409, 0, json!({"error": "enrollment_already_active"}));
    let status = poll(&mut rdv).await;
    let collect = approved(&mut rdv, status, &view).await;
    collect.reply(200, 0, active_answer(&view.device_id));
    assert_eq!(
        result(cancelled).await,
        Ok(CancelEnrollment::Ended(EnrollmentEnd::Unconfirmed))
    );
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined {
            reason: Some(EnrollmentEnd::Unconfirmed)
        }
    );
    assert!(fixture.items.pending.read().unwrap().is_none());
    assert!(!*runtime.key_unproven().borrow());
    runtime.shutdown().await;
}

/// The request is let in at once, but unproven, after the person stopped the
/// join: the account lists an app that doesn't join.
#[tokio::test]
async fn a_stopped_join_with_an_unproven_key_may_be_listed() {
    let issuer = Issuer::new();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (call, _) = service([Ok(issuer.list(1, Some("active")))]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let (_started, request, device) = enrolling(&runtime, &mut rdv).await;
    let stopping = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.stop_join().await }
    });
    tokio::time::sleep(SHORT).await;
    request.reply(200, 0, active_answer(&device));
    assert_eq!(result(stopping).await, StoppedJoin::MayBeListed);
    runtime.shutdown().await;
}

#[tokio::test]
async fn a_join_stopped_while_the_list_is_asked_for_sends_nothing() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let call: KeyListCall = Arc::new(|| Box::pin(std::future::pending()));
    let keys = SigningKeys::new(call, Some(Issuer::new().root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let started = start(&runtime, valid_input());
    rdv.quiet(SHORT).await;
    let stopped = timeout(LIMIT, runtime.stop_join()).await;
    assert_eq!(stopped.expect("the stop waits"), StoppedJoin::Gone);
    assert_eq!(result(started).await, Ok(()));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

/// The service can't prove its key for a while. It has done nothing then, so
/// this is no refusal, and nothing is left in doubt either.
#[tokio::test]
async fn a_service_that_cant_prove_its_key_now_is_asked_again_and_never_a_refusal() {
    let issuer = Issuer::new();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (call, _) = service([Ok(issuer.list(1, Some("active")))]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    let runtime = Arc::new(fixture.runtime_checking(&rdv, keys));
    let unavailable = || json!({"error": "account_key_unavailable"});
    // A longer wait than the library gives it: the person is told how long.
    let (started, request, _) = enrolling(&runtime, &mut rdv).await;
    request.reply(503, 60, unavailable());
    assert_eq!(
        result(started).await,
        Err(RuntimeError::ServiceUnreachableRetry(Duration::from_secs(
            60
        )))
    );

    let (started, request, device) = enrolling(&runtime, &mut rdv).await;
    request.reply(503, 1, unavailable());
    let again = rdv.next("POST", START).await;
    again.reply(200, 0, answer(&device, proof(&issuer)));
    assert_eq!(result(started).await, Ok(()));
    assert!(joined(&runtime));
    runtime.shutdown().await;
}
