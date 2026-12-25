use std::{
    future::{Future, poll_fn},
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
    task::Poll,
};

use tokio::sync::oneshot;

use super::{
    activation::{expect_closed, hello, reply_active},
    *,
};
use crate::key_store::Change;

pub(super) mod removal;

async fn within<T>(work: impl Future<Output = T>) -> T {
    timeout(LIMIT, work).await.expect("leave fixture timed out")
}

async fn still_pending(mut work: Pin<&mut impl Future>) {
    poll_fn(|cx| {
        assert!(work.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

pub(super) fn pause(
    item: &KeyItem,
    change: Change,
) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
    let (entered, running) = oneshot::channel();
    let (resume, release) = oneshot::channel();
    item.before_next(change, move || {
        let _ = entered.send(());
        let _ = release.blocking_recv();
    });
    (running, resume)
}

fn fail(item: &KeyItem) {
    item.set_mock_error(keyring::Error::NoStorageAccess("fixture failure".into()));
}

impl Fixture {
    pub(super) fn assert_left(&self) {
        let items = &self.items;
        for item in [
            &items.device_key,
            &items.token,
            &items.transition,
            &items.pending,
            &items.leave_marker,
        ] {
            assert!(item.read().unwrap().is_none());
        }
        assert!(self.store.pinned().unwrap().is_empty());
        assert!(!self.store.needs_account_recovery().unwrap());
        self.store
            .read(|conn| {
                // No computer keeps a pairing record either.
                let remaining: i64 = conn.query_row(
                "SELECT (SELECT count(*) FROM registry) + (SELECT count(*) FROM account_pin) + (SELECT count(*) FROM pairing)",
                [], |row| row.get(0),
            ).unwrap();
                assert_eq!(remaining, 0);
                Ok(())
            })
            .unwrap();
    }
}

#[tokio::test]
async fn leave_recovery_is_committed_before_marker_write_and_kept_until_marker_delete() {
    let rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = fixture.runtime(&rdv);
    assert!(!fixture.store.needs_account_recovery().unwrap());
    let (writing, allow_write) = pause(&fixture.items.leave_marker, Change::Write);
    let mut leave = Box::pin(runtime.leave());
    still_pending(leave.as_mut()).await;
    within(writing).await.unwrap();
    assert!(fixture.store.needs_account_recovery().unwrap());
    let (deleting, allow_delete) = pause(&fixture.items.leave_marker, Change::Delete);
    allow_write.send(()).unwrap();

    within(deleting).await.unwrap();
    assert!(fixture.store.needs_account_recovery().unwrap());
    fail(&fixture.items.leave_marker);
    allow_delete.send(()).unwrap();
    assert_eq!(
        within(leave).await.result,
        Err(RuntimeError::IncompleteLeave(LeaveFailures {
            marker: true,
            ..LeaveFailures::default()
        }))
    );
    drop(runtime);

    let reopened = fixture.runtime(&rdv);
    assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(within(reopened.leave()).await.result, Ok(()));
    fixture.assert_left();
}

#[tokio::test]
async fn leave_pending_does_not_withdraw_or_poll_again() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let enrollment = fixture.view();
    fixture.save_pending(&rdv, enrollment.clone());
    let runtime = fixture.runtime(&rdv);
    let held_poll = poll(&mut rdv).await;
    assert!(matches!(
        *runtime.watch().borrow(),
        RuntimeState::Pending(_)
    ));

    assert_eq!(within(runtime.leave()).await.result, Ok(()));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    status_reply(held_poll, &enrollment);
    drop(runtime);
    assert_eq!(
        *fixture.runtime(&rdv).watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    fixture.assert_left();
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
}

#[tokio::test]
async fn leave_during_start_drains_before_fencing_late_reply() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(&runtime, valid_input());
    let enrollment = challenge_reply(challenge(&mut rdv).await);
    let held_start = rdv.next("POST", START).await;

    assert_eq!(within(runtime.leave()).await.result, Ok(()));
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert_eq!(result(started).await, Err(RuntimeError::Closed));
    pending_reply(held_start, &enrollment, 60);
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
    drop(runtime);
    assert_eq!(
        *fixture.runtime(&rdv).watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    fixture.assert_left();
}

#[tokio::test]
async fn concurrent_leave_shares_result_and_shutdown_waits_for_cleanup() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (deleting, resume) = pause(&fixture.items.token, Change::Delete);
    let runtime = fixture.runtime(&rdv);
    fail(&fixture.items.token);
    let mut leave = Box::pin(runtime.leave());
    still_pending(leave.as_mut()).await;
    within(deleting).await.unwrap();
    assert!(fixture.items.leave_marker.read().unwrap().is_some());

    let mut joined = Box::pin(runtime.leave());
    still_pending(joined.as_mut()).await;
    assert_eq!(runtime.start(valid_input()).await, Err(RuntimeError::Busy));
    let mut shutdown = Box::pin(runtime.shutdown());
    still_pending(shutdown.as_mut()).await;
    assert_eq!(runtime.leave().await.result, Err(RuntimeError::Closed));
    assert_eq!(runtime.cancel_enrollment().await, Err(RuntimeError::Closed));

    resume.send(()).unwrap();
    let expected = Err(RuntimeError::IncompleteLeave(LeaveFailures {
        credential: true,
        ..LeaveFailures::default()
    }));
    // Drive shutdown to completion before reading either leave waiter's result.
    within(shutdown).await;
    assert_eq!(within(leave).await.result, expected);
    assert_eq!(within(joined).await.result, expected);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(runtime.leave().await.result, Err(RuntimeError::Closed));
    drop(runtime);
    let reopened = fixture.runtime(&rdv);
    assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(within(reopened.leave()).await.result, Ok(()));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn dropping_leave_caller_does_not_stop_runtime_owned_cleanup() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (deleting, resume) = pause(&fixture.items.token, Change::Delete);
    let runtime = fixture.runtime(&rdv);
    let mut leave = Box::pin(runtime.leave());
    still_pending(leave.as_mut()).await;
    within(deleting).await.unwrap();
    drop(leave);
    assert_eq!(runtime.start(valid_input()).await, Err(RuntimeError::Busy));
    resume.send(()).unwrap();
    within(runtime.shutdown()).await;
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn dropping_runtime_during_leave_preserves_marker_for_reopen() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let (deleting, resume) = pause(&fixture.items.device_key, Change::Delete);
    let runtime = fixture.runtime(&rdv);
    let mut leave = Box::pin(runtime.leave());
    still_pending(leave.as_mut()).await;
    within(deleting).await.unwrap();
    drop(leave);
    let mut state = runtime.watch();
    drop(runtime);
    assert!(within(state.changed()).await.is_err());
    resume.send(()).unwrap();

    let reopened = fixture.runtime(&rdv);
    assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
    assert_eq!(within(reopened.leave()).await.result, Ok(()));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
}

#[tokio::test]
async fn leave_marker_write_failure_deletes_nothing_and_reopens_admission() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    fixture.save_bound_credential();
    fixture.items.transition.write(b"saved transition").unwrap();
    fail(&fixture.items.leave_marker);
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);

    fixture.items.leave_marker.reject_next_write();
    assert_eq!(
        within(runtime.leave()).await.result,
        Err(RuntimeError::LeaveMarkerWriteFailed)
    );
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
    let items = &fixture.items;
    for item in [
        &items.device_key,
        &items.token,
        &items.transition,
        &items.pending,
    ] {
        assert!(item.read().unwrap().is_some());
    }
    assert!(items.leave_marker.read().unwrap().is_none());
    let (secrets, ..) = Secrets::with_custody(fixture.store.clone(), || Ok(items.clone())).unwrap();
    assert_eq!(secrets.credential_binding().unwrap(), Some(true));
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::Unavailable)
    );
    assert_eq!(removal::not_listed(&mut rdv, &runtime).await.result, Ok(()));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
}

#[tokio::test]
async fn delayed_marker_failure_preserves_join_completed_by_in_flight_poll() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let enrollment = fixture.view();
    fixture.save_pending(&rdv, enrollment.clone());
    let runtime = fixture.runtime(&rdv);
    let held_poll = poll(&mut rdv).await;
    let (writing, release) = pause(&fixture.items.leave_marker, Change::Write);
    fixture.items.leave_marker.reject_next_write();
    let mut leave = Box::pin(runtime.leave());
    still_pending(leave.as_mut()).await;
    within(writing).await.unwrap();
    assert_eq!(runtime.cancel_enrollment().await, Err(RuntimeError::Busy));

    reply_active(&mut rdv, held_poll, enrollment).await;
    let mut control = hello(&mut rdv).await;
    wait_for_state(&runtime, RuntimeState::joined()).await;
    release.send(()).unwrap();
    assert_eq!(
        within(leave).await.result,
        Err(RuntimeError::LeaveMarkerWriteFailed)
    );
    assert_eq!(*runtime.watch().borrow(), RuntimeState::joined());
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::AlreadyJoined)
    );
    assert!(fixture.items.leave_marker.read().unwrap().is_none());
    let saved_token = fixture.items.token.read().unwrap().unwrap();
    within(runtime.shutdown()).await;
    expect_closed(&mut control).await;
    drop(runtime);

    let reopened = fixture.runtime(&rdv);
    let mut control = hello(&mut rdv).await;
    assert_eq!(*reopened.watch().borrow(), RuntimeState::joined());
    assert!(fixture.items.token.read().unwrap().unwrap() == saved_token);
    rdv.quiet(SHORT).await;
    within(reopened.shutdown()).await;
    expect_closed(&mut control).await;
}

#[tokio::test]
async fn incomplete_leave_reports_every_failed_delete_and_keeps_marker() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    fixture.save_bound_credential();
    fixture.items.transition.write(b"saved transition").unwrap();
    fixture.save_leave_marker();
    fixture
        .store
        .write(|tx| {
            tx.execute_batch(
                "CREATE TRIGGER block_reset BEFORE DELETE ON account_pin
                          BEGIN SELECT RAISE(ABORT, 'fixture reset failure'); END;",
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    let runtime = fixture.runtime(&rdv);
    for item in [
        &fixture.items.token,
        &fixture.items.transition,
        &fixture.items.pending,
    ] {
        fail(item);
    }
    // The leave reads this key before it deletes it, and only the deletion
    // is to fail.
    fixture.items.device_key.before_next(Change::Delete, {
        let item = Arc::downgrade(&fixture.items.device_key);
        move || fail(&item.upgrade().unwrap())
    });

    assert_eq!(
        removal::not_listed(&mut rdv, &runtime).await.result,
        Err(RuntimeError::IncompleteLeave(LeaveFailures {
            device_key: true,
            credential: true,
            transition: true,
            pending: true,
            store: true,
            marker: false,
        }))
    );
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    assert!(fixture.items.leave_marker.read().unwrap().is_some());
    fixture
        .store
        .write(|tx| {
            tx.execute_batch("DROP TRIGGER block_reset").unwrap();
            Ok(())
        })
        .unwrap();
    assert_eq!(removal::not_listed(&mut rdv, &runtime).await.result, Ok(()));
    fixture.assert_left();
    rdv.quiet(SHORT).await;
    rdv.quiet_control(SHORT).await;
}

#[tokio::test]
async fn incomplete_leave_reopens_for_cleanup_and_next_start_uses_fresh_key() {
    for expected in [
        LeaveFailures {
            credential: true,
            ..LeaveFailures::default()
        },
        LeaveFailures {
            device_key: true,
            ..LeaveFailures::default()
        },
        LeaveFailures {
            marker: true,
            ..LeaveFailures::default()
        },
    ] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        let old_key = fixture.view().device_id;
        fixture.save_bound_credential();
        // An unreadable pending record blocks activation but not leave.
        fixture
            .items
            .pending
            .write(b"unreadable pending record")
            .unwrap();
        let runtime = fixture.runtime(&rdv);
        assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
        let item = if expected.credential {
            &fixture.items.token
        } else if expected.device_key {
            &fixture.items.device_key
        } else {
            &fixture.items.leave_marker
        };
        item.before_next(Change::Delete, {
            let item = Arc::downgrade(item);
            move || fail(&item.upgrade().unwrap())
        });

        assert_eq!(
            removal::not_listed(&mut rdv, &runtime).await.result,
            Err(RuntimeError::IncompleteLeave(expected))
        );
        assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
        assert_eq!(
            runtime.start(valid_input()).await,
            Err(RuntimeError::CleanupRequired)
        );
        assert_eq!(
            runtime.devices().await.unwrap_err(),
            RuntimeError::CleanupRequired
        );
        assert!(fixture.items.leave_marker.read().unwrap().is_some());
        drop(runtime);

        let wrote_key = Arc::new(AtomicBool::new(false));
        fixture.items.device_key.before_next(Change::Write, {
            let wrote_key = wrote_key.clone();
            move || wrote_key.store(true, Ordering::Relaxed)
        });
        let reopened = Arc::new(fixture.runtime(&rdv));
        assert_eq!(*reopened.watch().borrow(), RuntimeState::CleanupRequired);
        assert_eq!(
            reopened.start(valid_input()).await,
            Err(RuntimeError::CleanupRequired)
        );
        rdv.quiet(SHORT).await;
        rdv.quiet_control(SHORT).await;
        assert_eq!(within(reopened.leave()).await.result, Ok(()));
        assert_eq!(
            *reopened.watch().borrow(),
            RuntimeState::NotJoined { reason: None }
        );
        fixture.assert_left();
        assert!(!wrote_key.load(Ordering::Relaxed));

        let started = start(&reopened, valid_input());
        let enrollment = challenge_reply(challenge(&mut rdv).await);
        assert_ne!(enrollment.device_id, old_key);
        assert!(wrote_key.load(Ordering::Relaxed));
        let _held_start = rdv.next("POST", START).await;
        within(reopened.shutdown()).await;
        assert_eq!(result(started).await, Err(RuntimeError::Closed));
    }
}
