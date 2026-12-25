//! Leaving also takes this app off the account's list of devices.

use super::*;
use crate::runtime::tests::{dev::activation::install, fake::Control};

const ASK: &str = "/v1/device/removals/self/challenge";
const REMOVE: &str = "/v1/device/removals/self";
const REMOVAL: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAZ";

/// Leaves the account of a service that doesn't know this device any more.
pub(in crate::runtime::tests::dev) async fn not_listed(
    rdv: &mut Rendezvous,
    runtime: &FedRuntime,
) -> Left {
    let (left, ()) = tokio::join!(within(runtime.leave()), async {
        refuse(rdv.next("POST", ASK).await, 404, "removal_not_found");
    });
    left
}

/// A desktop joined to the account, with its account connection open.
async fn joined(rdv: &mut Rendezvous, fixture: &Fixture) -> (FedRuntime, Control) {
    install(fixture);
    let runtime = fixture.runtime(rdv);
    let control = hello(rdv).await;
    (runtime, control)
}

/// A leave's first request, once it has closed the account connection.
async fn asked(rdv: &mut Rendezvous, control: &mut Control) -> Request {
    expect_closed(control).await;
    rdv.next("POST", ASK).await
}

fn refuse(request: Request, status: u16, code: &str) {
    let mut body = json!({"error": code});
    if status == 429 {
        body["retry_after_s"] = json!(1);
    }
    request.reply(status, 1, body);
}

/// The device as a removal names it, in the challenge and in the answer.
fn target(fixture: &Fixture) -> Value {
    let view = fixture.view();
    json!({
        "removal_id": REMOVAL,
        "account": ACCOUNT,
        "kind": "revoke",
        "target_roster": view.roster,
        "target_device_id": view.device_id,
        "target_approval_generation": "1",
        "target_approval_fingerprint": view.fingerprint,
        "ed25519_pubkey_hex": view.ed25519_pubkey_hex,
        "x25519_pubkey_hex": view.x25519_pubkey_hex,
    })
}

fn with(mut value: Value, more: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    value
}

fn challenge_for(fixture: &Fixture) -> Value {
    let view = fixture.view();
    let nonce = URL_SAFE_NO_PAD.encode([0xdb; 32]);
    let transcript = proof::Removal {
        account: ACCOUNT.parse().unwrap(),
        lifecycle_generation: "1".parse().unwrap(),
        removal_id: REMOVAL.parse().unwrap(),
        removal_version: "1".parse().unwrap(),
        kind: "revoke".parse().unwrap(),
        target: proof::DeviceId::parse(view.roster.parse().unwrap(), &view.device_id).unwrap(),
        target_approval_generation: "1".parse().unwrap(),
        target_approval_fingerprint: view.fingerprint.parse().unwrap(),
        actor: view.device_id.parse().unwrap(),
        actor_approval_generation: "1".parse().unwrap(),
        actor_key_id: "-".parse().unwrap(),
        challenge: proof::Challenge {
            id: CHALLENGE.parse().unwrap(),
            nonce: nonce.parse().unwrap(),
            expires_at_ms: "4000".parse().unwrap(),
        },
    }
    .build(proof::RemovalAction::Authorize)
    .unwrap();
    with(
        target(fixture),
        json!({
            "challenge_id": CHALLENGE,
            "nonce": nonce,
            "expires_at_ms": "4000",
            "lifecycle_generation": "1",
            "removal_version": "1",
            "action": "authorize",
            "actor_roster": view.roster,
            "actor_device_id": view.device_id,
            "actor_approval_generation": "1",
            "actor_key_id": "-",
            "transcript": transcript.as_str(),
        }),
    )
}

/// The service takes this device off the account. Everything the removal
/// needs is still saved while it is asked.
async fn remove(asked: Request, rdv: &mut Rendezvous, fixture: &Fixture) {
    let nothing_deleted = || {
        assert!(fixture.items.device_key.read().unwrap().is_some());
        assert!(fixture.items.token.read().unwrap().is_some());
        assert!(fixture.items.leave_marker.read().unwrap().is_some());
    };
    nothing_deleted();
    assert_eq!(
        asked.body,
        json!({
            "account": ACCOUNT,
            "target_roster": "rendezvous",
            "target_device_id": fixture.view().device_id,
            "actor_key_id": "-",
            "kind": "revoke",
        })
    );
    asked.reply(200, 0, challenge_for(fixture));
    let signed = rdv.next("POST", REMOVE).await;
    nothing_deleted();
    assert_eq!(signed.body["challenge_id"], CHALLENGE);
    let removed = with(
        target(fixture),
        json!({
            "device_name": "Desktop",
            "platform": "linux",
            "signin_method": "github",
            "created_at_ms": "1000",
            "execute_after_ms": "1000",
            "state": "removed",
            "state_version": "2",
            "automatic_hold": null,
            "owner_fenced": false,
            "external_cleanup_pending": false,
        }),
    );
    signed.reply(200, 0, json!({"removal": removed}));
}

const fn left(end: LeaveEnd) -> Left {
    Left {
        result: Ok(()),
        end,
    }
}

#[tokio::test]
async fn leaving_takes_the_app_off_the_account_before_its_device_key_is_deleted() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, mut control) = joined(&mut rdv, &fixture).await;
    let (ended, ()) = tokio::join!(within(runtime.leave()), async {
        let asked = asked(&mut rdv, &mut control).await;
        remove(asked, &mut rdv, &fixture).await;
    });
    assert_eq!(ended, left(LeaveEnd::Gone));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn a_refusal_says_the_device_is_gone_only_when_it_or_the_account_isnt_known() {
    for (status, code, end) in [
        (404, "removal_not_found", LeaveEnd::Gone),
        (403, "account_deleted", LeaveEnd::Gone),
        (429, "rate_limited", LeaveEnd::Unsure),
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let (runtime, mut control) = joined(&mut rdv, &fixture).await;
        let (ended, ()) = tokio::join!(within(runtime.leave()), async {
            refuse(asked(&mut rdv, &mut control).await, status, code);
        });
        assert_eq!(ended, left(end), "{code}");
        fixture.assert_left();
        rdv.quiet(SHORT).await;
    }
}

#[tokio::test]
async fn a_service_that_never_answers_holds_a_leave_for_fifteen_seconds() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, mut control) = joined(&mut rdv, &fixture).await;
    let started = tokio::time::Instant::now();
    let mut leave = Box::pin(runtime.leave());
    // Never answered, and kept so that the connection stays open.
    let _asked = tokio::select! {
        ended = leave.as_mut() => panic!("{ended:?} without waiting for the service"),
        asked = asked(&mut rdv, &mut control) => asked,
    };
    // Real time until here: a paused clock would run out the limit while the
    // request is still on its way through the socket.
    tokio::time::pause();
    assert_eq!(leave.await, left(LeaveEnd::Unsure));
    let waited = started.elapsed();
    assert!(
        (Duration::from_secs(15)..Duration::from_secs(16)).contains(&waited),
        "{waited:?}"
    );
    fixture.assert_left();
}

#[tokio::test]
async fn an_unreachable_service_doesnt_stop_a_leave() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, mut control) = joined(&mut rdv, &fixture).await;
    drop(rdv);
    let (ended, ()) = tokio::join!(within(runtime.leave()), expect_closed(&mut control));
    assert_eq!(ended, left(LeaveEnd::Unsure));
    fixture.assert_left();
}

#[tokio::test]
async fn without_a_device_key_or_a_sign_in_nothing_is_asked() {
    let mut rdv = Rendezvous::new().await;
    for sign_in in [true, false] {
        let fixture = Fixture::new();
        if sign_in {
            fixture.save_bound_credential();
        } else {
            fixture.view();
        }
        let runtime = fixture.runtime(&rdv);
        assert_eq!(within(runtime.leave()).await, left(LeaveEnd::NotAsked));
        fixture.assert_left();
        rdv.quiet(SHORT).await;
    }
}

#[tokio::test]
async fn an_unreadable_device_key_leaves_it_unsure() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_bound_credential();
    fixture.items.device_key.write(b"unreadable key").unwrap();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(within(runtime.leave()).await, left(LeaveEnd::Unsure));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn a_leave_cut_off_before_the_removal_asks_again_at_the_next_start() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, mut control) = joined(&mut rdv, &fixture).await;
    let mut leave = Box::pin(runtime.leave());
    let asked = tokio::select! {
        ended = leave.as_mut() => panic!("{ended:?} without waiting for the service"),
        asked = asked(&mut rdv, &mut control) => asked,
    };
    drop(leave);
    drop(runtime);
    drop(asked);

    let reopened = fixture.runtime(&rdv);
    assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
    let (ended, ()) = tokio::join!(within(reopened.leave()), async {
        let asked = rdv.next("POST", ASK).await;
        remove(asked, &mut rdv, &fixture).await;
    });
    assert_eq!(ended, left(LeaveEnd::Gone));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn a_leave_cut_off_after_the_removal_asks_again_only_with_its_device_key() {
    for key_kept in [true, false] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let (runtime, mut control) = joined(&mut rdv, &fixture).await;
        let (entered, deleting) = oneshot::channel();
        let (resume, release) = oneshot::channel();
        fixture.items.device_key.before_next(Change::Delete, {
            let item = Arc::downgrade(&fixture.items.device_key);
            move || {
                let _ = entered.send(());
                let _ = release.blocking_recv();
                if key_kept {
                    fail(&item.upgrade().unwrap());
                }
            }
        });
        let mut leave = Box::pin(runtime.leave());
        tokio::select! {
            ended = leave.as_mut() => panic!("{ended:?} without deleting the device key"),
            () = async {
                let asked = asked(&mut rdv, &mut control).await;
                remove(asked, &mut rdv, &fixture).await;
                within(deleting).await.unwrap();
            } => {}
        }
        drop(leave);
        let mut state = runtime.watch();
        drop(runtime);
        assert!(within(state.changed()).await.is_err());
        resume.send(()).unwrap();

        let reopened = fixture.runtime(&rdv);
        assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
        if key_kept {
            assert_eq!(not_listed(&mut rdv, &reopened).await, left(LeaveEnd::Gone));
        } else {
            assert_eq!(within(reopened.leave()).await, left(LeaveEnd::NotAsked));
        }
        fixture.assert_left();
        rdv.quiet(SHORT).await;
    }
}

#[tokio::test]
async fn forgetting_a_deleted_account_asks_nothing() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, mut control) = joined(&mut rdv, &fixture).await;
    let (result, ()) = tokio::join!(
        within(runtime.forget_deleted_account()),
        expect_closed(&mut control)
    );
    assert_eq!(result, Ok(()));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}
