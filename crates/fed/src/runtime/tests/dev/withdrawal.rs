//! How a cancelled join ends when the request isn't simply withdrawn.

use super::{
    activation::{hello, reply_active},
    *,
};
use crate::{StoppedJoin, desktop::ended_words};

/// A waiting request whose cancel is under way, and has read once more how
/// the request stands.
async fn cancelling(
    rdv: &mut Rendezvous,
    fixture: &Fixture,
) -> (
    Arc<FedRuntime>,
    EnrollmentView,
    JoinHandle<Result<CancelEnrollment, RuntimeError>>,
    Request,
) {
    let view = fixture.view();
    fixture.save_pending(rdv, view.clone());
    let runtime = Arc::new(fixture.runtime(rdv));
    let first = poll(rdv).await;
    let cancelled = cancel(&runtime);
    tokio::time::sleep(SHORT).await;
    status_reply(first, &view);
    let standing = poll(rdv).await;
    (runtime, view, cancelled, standing)
}

async fn refuse_as_active(rdv: &mut Rendezvous, view: &EnrollmentView) {
    possession(rdv, view, "withdraw", "cancel").await.reply(
        409,
        0,
        json!({"error": "enrollment_already_active"}),
    );
}

#[tokio::test]
async fn a_cancel_after_the_approval_ends_joined() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, view, cancelled, standing) = cancelling(&mut rdv, &fixture).await;
    status_reply(standing, &view);
    refuse_as_active(&mut rdv, &view).await;
    let collected = poll(&mut rdv).await;
    reply_active(&mut rdv, collected, view).await;
    assert_eq!(result(cancelled).await, Ok(CancelEnrollment::Joined));
    let _control = hello(&mut rdv).await;
    assert_eq!(*runtime.watch().borrow(), RuntimeState::joined());
    assert!(fixture.items.pending.read().unwrap().is_none());
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;
}

/// The service has refused the withdrawal, but its next answer still says that
/// the request waits. The app must not ask for the withdrawal again and again.
#[tokio::test]
async fn a_cancel_after_the_approval_is_asked_once_and_the_app_joins_later() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, view, cancelled, standing) = cancelling(&mut rdv, &fixture).await;
    status_reply(standing, &view);
    refuse_as_active(&mut rdv, &view).await;
    poll(&mut rdv)
        .await
        .reply(200, 1, json!({"enrollment": view, "retry_after_s": 1}));
    assert_eq!(result(cancelled).await, Err(RuntimeError::UnknownOutcome));
    rdv.quiet(SHORT).await;
    // The next request is a read again, after the pause the service asked for.
    let collected = poll(&mut rdv).await;
    reply_active(&mut rdv, collected, view).await;
    let _control = hello(&mut rdv).await;
    wait_for_state(&runtime, RuntimeState::joined()).await;
    runtime.shutdown().await;
}

#[tokio::test]
async fn a_request_given_up_without_an_answer_says_where_to_look() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (runtime, _, cancelled, standing) = cancelling(&mut rdv, &fixture).await;
    standing.reply(400, 0, json!({"error": "not_understood"}));
    let end = EnrollmentEnd::Unconfirmed;
    assert_eq!(result(cancelled).await, Ok(CancelEnrollment::Ended(end)));
    assert_eq!(
        ended_words(end),
        "It isn’t known whether the request was withdrawn. Check the list of devices in Alfonso \
         on your phone or on another computer."
    );
    assert_terminal_enrollment(&runtime, &fixture, false, Some(end)).await;
    rdv.quiet(SHORT).await;
}

/// The same end for a join stopped just after its request had been taken: the
/// account may still list this app.
#[tokio::test]
async fn a_stopped_waiting_request_given_up_without_an_answer_may_be_listed() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let view = fixture.view();
    fixture.save_pending(&rdv, view.clone());
    let runtime = Arc::new(fixture.runtime(&rdv));
    let first = poll(&mut rdv).await;
    let stopping = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.stop_join().await }
    });
    tokio::time::sleep(SHORT).await;
    status_reply(first, &view);
    poll(&mut rdv)
        .await
        .reply(400, 0, json!({"error": "not_understood"}));
    assert_eq!(result(stopping).await, StoppedJoin::MayBeListed);
    let end = Some(EnrollmentEnd::Unconfirmed);
    assert_terminal_enrollment(&runtime, &fixture, false, end).await;
}
