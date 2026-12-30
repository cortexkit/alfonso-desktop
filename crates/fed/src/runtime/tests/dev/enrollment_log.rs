use std::{fmt::Debug, sync::Mutex, time::Duration};

use tracing::{
    Event, Level, Metadata, Subscriber,
    field::Field,
    span::{Attributes, Id, Record},
    subscriber::DefaultGuard,
};

use super::{
    Arc, Fixture, Rendezvous, RuntimeError, START, challenge, challenge_reply, json, result, start,
    valid_input,
};

#[tokio::test]
async fn refused_start_warns_with_stage_status_and_code() {
    let (warnings, _capture) = capture();
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    challenge_reply(challenge(&mut rdv).await);
    rdv.next("POST", START).await.reply(
        400,
        0,
        json!({"error": "bad_request", "message": "The desktop name was refused"}),
    );

    assert_eq!(result(started).await, Err(RuntimeError::EnrollmentRefused));
    runtime.shutdown().await;
    assert_eq!(
        *warnings.lock().unwrap(),
        ["message=enroll enrollment failed (HTTP 400): bad_request"],
        "expected one warning with the service's error code and nothing else of its reply",
    );
}

#[tokio::test]
async fn refused_start_passes_on_the_service_wait_without_retrying() {
    for (status, retry, expected) in [
        (
            429,
            720,
            RuntimeError::EnrollmentRefusedRetry(Duration::from_secs(720)),
        ),
        (
            503,
            60,
            RuntimeError::ServiceUnreachableRetry(Duration::from_secs(60)),
        ),
        (429, 0, RuntimeError::EnrollmentRefused),
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let runtime = Arc::new(fixture.runtime(&rdv));
        let started = start(&runtime, valid_input());
        challenge_reply(challenge(&mut rdv).await);
        rdv.next("POST", START)
            .await
            .reply(status, retry, json!({"error": "try_later"}));
        assert_eq!(result(started).await, Err(expected));
        rdv.quiet(Duration::from_millis(20)).await;
        runtime.shutdown().await;
    }
}

/// Signing in again doesn't help there, so a person has to hear why.
#[tokio::test]
async fn a_computer_in_another_account_is_told_so() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    challenge_reply(challenge(&mut rdv).await);
    let refusal = json!({"error": "enrolled_elsewhere", "message": "in another account"});
    rdv.next("POST", START).await.reply(409, 0, refusal);
    assert_eq!(result(started).await, Err(RuntimeError::EnrolledElsewhere));
    assert_eq!(
        crate::desktop::refusal_words(&RuntimeError::EnrolledElsewhere),
        "This computer still belongs to another account. Remove it there first, then sign in \
         here again."
    );
    runtime.shutdown().await;
}

/// Trying again can't help there either, until the person removes a device.
#[tokio::test]
async fn an_account_without_room_for_another_device_says_so() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    challenge_reply(challenge(&mut rdv).await);
    let refusal = json!({"error": "enroll_limit", "message": "50 devices"});
    rdv.next("POST", START).await.reply(409, 0, refusal);
    assert_eq!(result(started).await, Err(RuntimeError::AccountFull));
    assert_eq!(
        crate::desktop::refusal_words(&RuntimeError::AccountFull),
        "Your account has no room for another device. Remove one you don’t use, then sign in \
         again."
    );
    runtime.shutdown().await;
}

/// The account answers at once and for good, so the card mustn't speak of a lost
/// answer, which leaves the person waiting for one.
#[tokio::test]
async fn an_account_that_is_deleted_or_about_to_be_says_so() {
    for (status, code, expected, words) in [
        (
            409,
            "account_deletion_pending",
            RuntimeError::AccountBeingDeleted,
            "This account is being deleted, so nothing can join it. Cancel the deletion on one \
             of its devices or with the link in its email, or sign in with another address.",
        ),
        (
            403,
            "account_deleted",
            RuntimeError::AccountDeleted,
            "This account was deleted, so nothing can join it any more.",
        ),
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let runtime = Arc::new(fixture.runtime(&rdv));
        let started = start(&runtime, valid_input());
        challenge_reply(challenge(&mut rdv).await);
        rdv.next("POST", START)
            .await
            .reply(status, 0, json!({ "error": code }));
        assert_eq!(result(started).await, Err(expected), "{code}");
        assert_eq!(crate::desktop::refusal_words(&expected), words);
        runtime.shutdown().await;
    }
}

/// The warnings about joining on this thread, until the guard is dropped. The
/// enrollment task runs there too, on the test's current-thread runtime.
pub(super) fn capture() -> (Arc<Mutex<Vec<String>>>, DefaultGuard) {
    // `tracing` asks once whether anybody listens to a line of the log, when it
    // is first reached. Another test can reach this one first, on a thread
    // where nobody does, and then nobody hears it. With a listener for the whole
    // process the answer is yes on every thread.
    let _ = tracing::subscriber::set_global_default(Capture(Arc::default()));
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let guard = tracing::subscriber::set_default(Capture(warnings.clone()));
    (warnings, guard)
}

struct Capture(Arc<Mutex<Vec<String>>>);

impl Subscriber for Capture {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event()
            && *metadata.level() == Level::WARN
            && matches!(
                metadata.target(),
                "alfonso_fed::runtime::dev::enrollment" | "alfonso_fed::signing_keys"
            )
    }

    fn event(&self, event: &Event<'_>) {
        let mut fields = Vec::new();
        event.record(&mut |field: &Field, value: &dyn Debug| {
            fields.push(format!("{}={value:?}", field.name()));
        });
        self.0.lock().unwrap().push(fields.join(" "));
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        unreachable!("the warning capture does not enable spans")
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}
