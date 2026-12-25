//! An account service that no longer speaks this app's version, or not yet.
//! Whatever the app was doing, its sign-in and what it saved stay.

use super::{activation::install, *};
use crate::OlderSide;

async fn told(runtime: &FedRuntime, older: Option<OlderSide>) {
    timeout(LIMIT, runtime.too_old().wait_for(|now| *now == older))
        .await
        .unwrap_or_else(|_| panic!("never said {older:?}"))
        .unwrap();
}

#[tokio::test]
async fn a_refused_connection_says_who_is_older_and_keeps_the_sign_in() {
    for (versions, older) in [
        (json!(["rdv-v2", "rdv-v3"]), OlderSide::Us),
        (json!(["rdv-v0"]), OlderSide::Them),
    ] {
        let mut rdv = Rendezvous::new().await;
        *rdv.too_old.lock().unwrap() = Some(json!({
            "error": "client_too_old", "supported_versions": versions,
        }));
        let fixture = Fixture::new();
        install(&fixture);
        let saved = fixture.items.token.read().unwrap().unwrap();
        let runtime = fixture.runtime(&rdv);
        told(&runtime, Some(older)).await;
        assert_eq!(*runtime.watch().borrow(), RuntimeState::joined());
        assert!(!*runtime.account_deleted().borrow());

        // The library tries again by itself, and the app is still joined.
        *rdv.too_old.lock().unwrap() = None;
        let _control = rdv.control().await;
        assert_eq!(
            fixture.items.token.read().unwrap().as_deref(),
            Some(saved.as_ref())
        );
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn a_join_that_is_refused_as_too_old_says_so_at_either_step() {
    for step in 0..2 {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let runtime = Arc::new(fixture.runtime(&rdv));
        let started = start(&runtime, valid_input());
        let mut request = challenge(&mut rdv).await;
        if step == 1 {
            challenge_reply(request);
            request = rdv.next("POST", START).await;
        }
        request.reply(426, 0, json!({"error": "client_too_old"}));
        assert_eq!(result(started).await, Err(RuntimeError::AppTooOld));
        rdv.quiet(Duration::from_secs(2)).await;
        runtime.shutdown().await;
    }
}

#[tokio::test]
async fn a_request_waiting_for_approval_stays_and_goes_on_after_the_update() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    fixture.save_pending(&rdv, view.clone());
    let saved = fixture.items.pending.read().unwrap().unwrap();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let too_old = |request: Request| request.reply(426, 0, json!({"error": "client_too_old"}));
    too_old(poll(&mut rdv).await);
    told(&runtime, Some(OlderSide::Us)).await;
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));
    assert_eq!(
        fixture.items.pending.read().unwrap().as_deref(),
        Some(saved.as_ref())
    );
    status_reply(poll(&mut rdv).await, &view);
    told(&runtime, None).await;

    // A withdrawal the service didn't take can be asked for again.
    let cancelled = cancel(&runtime);
    status_reply(poll(&mut rdv).await, &view);
    let path = format!("{START}ments/{ENROLLMENT}/proof/challenge");
    too_old(rdv.next("POST", &path).await);
    assert_eq!(result(cancelled).await, Err(RuntimeError::AppTooOld));
    assert!(fixture.items.pending.read().unwrap().is_some());
    runtime.shutdown().await;
}
