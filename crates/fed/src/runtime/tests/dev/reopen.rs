//! Opening the saved account anew in the running app, after the key store
//! couldn't be read.

use super::{
    activation::{hello, install},
    leave::{pause, removal},
    *,
};

fn fail(item: &KeyItem) {
    item.set_mock_error(keyring::Error::NoStorageAccess("locked".into()));
}

impl Fixture {
    /// Everything the account keeps in the key store.
    fn saved(&self) -> [Option<Vec<u8>>; 5] {
        let items = &self.items;
        [
            &items.device_key,
            &items.token,
            &items.pending,
            &items.transition,
            &items.leave_marker,
        ]
        .map(|item| item.read().unwrap().map(|bytes| bytes.to_vec()))
    }
}

#[tokio::test]
async fn an_unlocked_store_gives_the_joined_account_back_as_a_restart_would() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let own = install(&fixture);
    let computer = DeviceKeypair::generate().unwrap().public();
    fixture
        .store
        .write(|tx| {
            tx.execute("INSERT INTO pins (peer) VALUES (?1)", [computer.to_hex()])
                .unwrap();
            Ok(())
        })
        .unwrap();
    let saved = fixture.saved();
    fail(&fixture.items.token);
    let runtime = fixture.runtime(&rdv);
    let mut state = runtime.watch();
    assert_eq!(*state.borrow_and_update(), RuntimeState::Unavailable);

    // Still locked: nothing is told and nothing is saved.
    for item in [&fixture.items.leave_marker, &fixture.items.token] {
        fail(item);
        runtime.reopen().await;
        assert!(!state.has_changed().unwrap());
        assert_eq!(runtime.device_key(), Err(RuntimeError::Unavailable));
    }
    rdv.quiet_control(SHORT).await;

    runtime.reopen().await;
    assert_eq!(*state.borrow_and_update(), RuntimeState::joined());
    assert_eq!(runtime.device_key(), Ok(own.to_hex()));
    assert_eq!(runtime.account_id(), Ok(ACCOUNT.into()));
    assert_eq!(runtime.paired(), Ok(vec![computer.fingerprint()]));
    let _control = hello(&mut rdv).await;
    assert!(fixture.saved() == saved, "opening it again only reads");
    assert!(fixture.store.needs_account_recovery().unwrap());

    // Joined now, so there is nothing to open: no second connection.
    runtime.reopen().await;
    rdv.quiet_control(SHORT).await;
    rdv.quiet(SHORT).await;
    runtime.shutdown().await;

    let restarted = fixture.runtime(&rdv);
    assert_eq!(*restarted.watch().borrow(), RuntimeState::joined());
    assert_eq!(restarted.device_key(), Ok(own.to_hex()));
    restarted.shutdown().await;
}

#[tokio::test]
async fn an_unlocked_store_goes_on_with_the_join_that_waited() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    let saved = fixture.saved();
    fail(&fixture.items.pending);
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);

    runtime.reopen().await;
    let state = runtime.watch().borrow().clone();
    assert!(
        matches!(&state, RuntimeState::Pending(pending) if pending.enrollment_id == ENROLLMENT)
    );
    // It asks how the request stands. A second one would be a POST.
    let held = poll(&mut rdv).await;
    assert!(fixture.saved() == saved);
    runtime.shutdown().await;
    drop(held);
}

/// A join whose first look at the key store failed had saved nothing, so the
/// app can join again after the store was unlocked.
#[tokio::test]
async fn an_unlocked_store_lets_a_join_that_never_began_start_over() {
    let mut rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    fail(&fixture.items.pending);
    assert_eq!(
        runtime.start(valid_input()).await,
        Err(RuntimeError::Unavailable)
    );
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
    runtime.reopen().await;
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    let started = start(&runtime, valid_input());
    drop(challenge(&mut rdv).await);
    assert!(result(started).await.is_err());
    runtime.shutdown().await;
}

/// The system can ask the person to unlock the store for a long time, and
/// they can leave the account meanwhile. What the read then finds is from
/// before the leave.
#[tokio::test]
async fn a_late_answer_never_brings_back_an_account_the_person_left() {
    for left_first in [false, true] {
        let mut rdv = Rendezvous::new().await;
        let fixture = Fixture::new();
        // The read stops at the last item that a joined account has, or at
        // the one after a waiting request to join.
        let waits_at = if left_first {
            fixture.save_pending(&rdv, fixture.view());
            &fixture.items.transition
        } else {
            install(&fixture);
            &fixture.items.device_key
        };
        fail(&fixture.items.leave_marker);
        let runtime = Arc::new(fixture.runtime(&rdv));
        assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);

        let (reading, unlock) = pause(waits_at, Change::Read);
        let reopening = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.reopen().await }
        });
        timeout(LIMIT, reading).await.unwrap().unwrap();
        if left_first {
            assert_eq!(runtime.leave().await.result, Ok(()));
            unlock.send(()).unwrap();
        } else {
            let leave = removal::not_listed(&mut rdv, &runtime);
            let unlock = async {
                while runtime.device_key() != Err(RuntimeError::Busy) {
                    tokio::task::yield_now().await;
                }
                unlock.send(()).unwrap();
            };
            assert_eq!(tokio::join!(leave, unlock).0.result, Ok(()));
        }
        result(reopening).await;
        assert_eq!(
            *runtime.watch().borrow(),
            RuntimeState::NotJoined { reason: None },
            "left first: {left_first}"
        );
        assert_eq!(runtime.device_key(), Err(RuntimeError::NotJoined));
        fixture.assert_left();
        rdv.quiet_control(SHORT).await;
        rdv.quiet(SHORT).await;
        runtime.shutdown().await;
    }
}
