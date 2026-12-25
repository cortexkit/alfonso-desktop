//! A join whose first answer is slow or lost, and one the person stops before
//! that answer. The account takes a waiting device in by itself after two
//! days, so a stopped request that arrived must not be left there.

use super::{
    activation::{install, reply_active},
    *,
};
use crate::StoppedJoin;

const LEAVE: &str = "/v1/device/removals/self/challenge";

/// A join whose request is with the service, which hasn't answered it.
async fn held(
    rdv: &mut Rendezvous,
    fixture: &Fixture,
) -> (
    Arc<FedRuntime>,
    JoinHandle<Result<(), RuntimeError>>,
    EnrollmentView,
    Request,
) {
    let runtime = Arc::new(fixture.runtime(rdv));
    let started = start(&runtime, valid_input());
    let view = challenge_reply(challenge(rdv).await);
    let request = rdv.next("POST", START).await;
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Starting);
    (runtime, started, view, request)
}

/// Stops the join, and returns once the runtime has taken the stop.
async fn stop(runtime: &Arc<FedRuntime>) -> JoinHandle<StoppedJoin> {
    let stopping = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.stop_join().await }
    });
    tokio::time::sleep(SHORT).await;
    assert!(!stopping.is_finished(), "the request may have arrived");
    stopping
}

#[tokio::test]
async fn a_lost_answer_is_asked_for_again_with_the_same_request() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, started, view, lost) = held(&mut rdv, &fixture).await;
    let body = lost.body.clone();
    drop(lost);
    let again = rdv.next("POST", START).await;
    assert_eq!(again.body, body, "the service knows it by its content");
    pending_reply(again, &view, 60);
    assert_eq!(result(started).await, Ok(()));
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));
    runtime.shutdown().await;
}

#[tokio::test]
async fn without_the_service_joining_says_that_trying_again_helps() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    drop(challenge(&mut rdv).await);
    let error = result(started).await.unwrap_err();
    assert_eq!(error, RuntimeError::ServiceUnreachable);
    assert_eq!(
        crate::desktop::refusal_words(&error),
        "The account service can’t be reached right now."
    );
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    runtime.shutdown().await;
}

/// A new join waits until the stopped one has withdrawn its request, so the
/// withdrawal can't take the new one back.
#[tokio::test]
async fn a_stopped_request_that_arrived_is_withdrawn_before_a_new_one_goes_out() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _started, mut view, request) = held(&mut rdv, &fixture).await;
    let stopping = stop(&runtime).await;
    let again = start(&runtime, valid_input());
    rdv.quiet(SHORT).await;

    pending_reply(request, &view, 60);
    status_reply(poll(&mut rdv).await, &view);
    let withdraw = possession(&mut rdv, &view, "withdraw", "cancel").await;
    view.state = "cancelled".into();
    withdraw.reply(200, 0, json!({"enrollment": view}));
    assert_eq!(result(stopping).await, StoppedJoin::Gone);

    let view = challenge_reply(challenge(&mut rdv).await);
    assert!(fixture.items.pending.read().unwrap().is_none());
    pending_reply(rdv.next("POST", START).await, &view, 60);
    assert_eq!(result(again).await, Ok(()));
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

/// The stop of a join right after it was pressed has to find that join.
#[tokio::test]
async fn a_second_join_can_be_stopped_while_it_waits_for_the_first() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _started, _, request) = held(&mut rdv, &fixture).await;
    let first = stop(&runtime).await;
    let again = start(&runtime, valid_input());
    tokio::time::sleep(SHORT).await;
    let second = stop(&runtime).await;
    request.reply(400, 0, json!({"error": "bad_request"}));
    assert_eq!(result(first).await, StoppedJoin::Gone);
    challenge(&mut rdv)
        .await
        .reply(400, 0, json!({"error": "bad_request"}));
    assert_eq!(result(again).await, Err(RuntimeError::EnrollmentRefused));
    assert_eq!(result(second).await, StoppedJoin::Gone);
    runtime.shutdown().await;
}

#[tokio::test]
async fn a_failed_withdrawal_is_told_and_the_app_never_joins_with_that_request() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _started, view, request) = held(&mut rdv, &fixture).await;
    let stopping = stop(&runtime).await;
    pending_reply(request, &view, 1);
    status_reply(poll(&mut rdv).await, &view);
    drop(possession(&mut rdv, &view, "withdraw", "cancel").await);
    assert_eq!(result(stopping).await, StoppedJoin::MayBeListed);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert!(fixture.items.pending.read().unwrap().is_none());
    // Neither now nor after a restart does the app ask whether it was let in.
    rdv.quiet(Duration::from_secs(2)).await;
    runtime.shutdown().await;
    drop(runtime);
    let runtime = fixture.runtime(&rdv);
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

/// The client gives up after 45 seconds of asking, which this waits out.
#[tokio::test]
async fn an_answer_that_never_comes_leaves_it_open_whether_the_account_has_the_request() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, started, _, lost) = held(&mut rdv, &fixture).await;
    let stopping = stop(&runtime).await;
    drop(lost);
    let answers = tokio::spawn(async move {
        // Every repeat is lost, too.
        for pause in [0, 1, 3, 7, 15] {
            tokio::time::sleep(Duration::from_secs(pause)).await;
            drop(rdv.next("POST", START).await);
        }
        rdv
    });
    let limit = Duration::from_secs(60);
    assert_eq!(
        timeout(limit, stopping).await.unwrap().unwrap(),
        StoppedJoin::MayBeListed
    );
    assert_eq!(result(started).await, Err(RuntimeError::ServiceUnreachable));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    let mut rdv = result(answers).await;
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

/// Nobody approves an account's first device, so the answer to a stopped
/// request can be that the app is in the account already. It leaves again.
#[tokio::test]
async fn a_stopped_join_that_was_let_in_at_once_leaves_the_account() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    install(&fixture);
    let runtime = Arc::new(fixture.runtime(&rdv));
    let stopping = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.stop_join().await }
    });
    // The control connection opens with the account and is closed again.
    let _control = rdv.control().await;
    drop(rdv.next("POST", LEAVE).await);
    assert_eq!(result(stopping).await, StoppedJoin::MayBeListed);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert!(fixture.items.token.read().unwrap().is_none());
    runtime.shutdown().await;
}

/// The request was approved before the withdrawal came. The app joins, so
/// that it can then take itself off the account's list of devices.
#[tokio::test]
async fn a_stopped_join_that_was_approved_meanwhile_leaves_the_account() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _started, view, request) = held(&mut rdv, &fixture).await;
    let stopping = stop(&runtime).await;
    pending_reply(request, &view, 60);
    status_reply(poll(&mut rdv).await, &view);
    possession(&mut rdv, &view, "withdraw", "cancel")
        .await
        .reply(409, 0, json!({"error": "enrollment_already_active"}));
    let collected = poll(&mut rdv).await;
    reply_active(&mut rdv, collected, view).await;
    // The control connection opens with the account and is closed again.
    let _control = rdv.control().await;
    rdv.next("POST", LEAVE)
        .await
        .reply(404, 0, json!({"error": "removal_not_found"}));
    assert_eq!(result(stopping).await, StoppedJoin::Gone);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert!(fixture.items.token.read().unwrap().is_none());
    runtime.shutdown().await;
}

#[tokio::test]
async fn a_stopped_request_that_nobody_can_say_anything_about_may_be_listed() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _started, view, request) = held(&mut rdv, &fixture).await;
    let stopping = stop(&runtime).await;
    pending_reply(request, &view, 60);
    poll(&mut rdv)
        .await
        .reply(400, 0, json!({"error": "not_understood"}));
    assert_eq!(result(stopping).await, StoppedJoin::MayBeListed);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert!(fixture.items.pending.read().unwrap().is_none());
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}
