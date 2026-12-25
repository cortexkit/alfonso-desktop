use super::*;
use crate::key_store::Change;

impl Fixture {
    fn key_items(&self) -> [&KeyItem; 5] {
        [
            &self.items.leave_marker,
            &self.items.pending,
            &self.items.transition,
            &self.items.token,
            &self.items.device_key,
        ]
    }

    fn key_calls(&self) -> [usize; 5] {
        self.key_items().map(KeyItem::calls)
    }

    fn reopen_store(&mut self) {
        self.store = Arc::new(FedStore::open(self._dir.path().join("fed.sqlite")).unwrap());
    }

    fn upgrade_from_v3(&mut self) {
        // The v3 store had all the current tables except the one recording
        // which account items may still be in the system key store, it kept
        // one pairing record for the whole app, and it saved removals without
        // their numbers.
        self.store
            .write(|tx| {
                tx.execute_batch(
                    "DROP TABLE account_recovery; DROP TABLE pairing;
                     CREATE TABLE pairing (singleton INTEGER PRIMARY KEY CHECK (singleton = 1), record BLOB NOT NULL) STRICT;
                     DROP VIEW removed_computers; DROP TABLE reenrollments; DROP TABLE tombstones;
                     DROP TABLE counted_by;
                     CREATE TABLE tombstones (peer TEXT NOT NULL PRIMARY KEY) STRICT;
                     PRAGMA user_version = 3;",
                )
                .unwrap();
                Ok(())
            })
            .unwrap();
        self.reopen_store();
    }
}

fn fail_key_store_call(item: &KeyItem) {
    item.set_mock_error(keyring::Error::NoStorageAccess("fixture error".into()));
}

#[tokio::test]
async fn never_joined_boot_makes_zero_key_store_calls() {
    let rdv = Rendezvous::new().await;
    let fixture = Fixture::new();
    for item in fixture.key_items() {
        fail_key_store_call(item);
    }
    let runtime = fixture.runtime(&rdv);
    assert_eq!(
        fixture.key_calls(),
        [0; 5],
        "never-joined startup touched the key store"
    );
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    runtime.shutdown().await;
}

#[tokio::test]
async fn joined_boot_keeps_key_store_reads_and_unavailable_state() {
    let rdv = Rendezvous::new().await;
    let mut fixture = Fixture::new();
    fixture.view();
    fixture.save_bound_credential();
    fixture.reopen_store();
    let before = fixture.key_calls();
    fail_key_store_call(&fixture.items.token);
    let runtime = fixture.runtime(&rdv);
    assert_eq!(fixture.key_calls(), before.map(|count| count + 1));
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
    runtime.shutdown().await;
}

#[tokio::test]
async fn upgrade_checks_an_empty_key_store_once_after_a_successful_read() {
    let rdv = Rendezvous::new().await;
    let mut fixture = Fixture::new();
    fixture.upgrade_from_v3();
    fail_key_store_call(&fixture.items.leave_marker);
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::Unavailable);
    assert_eq!(fixture.key_calls(), [1, 0, 0, 0, 0]);
    runtime.shutdown().await;

    fixture.reopen_store();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    let after_scan = [2, 1, 1, 1, 1];
    assert_eq!(fixture.key_calls(), after_scan);
    runtime.shutdown().await;

    fixture.reopen_store();
    for item in fixture.key_items() {
        fail_key_store_call(item);
    }
    let runtime = fixture.runtime(&rdv);
    assert_eq!(
        *runtime.watch().borrow(),
        RuntimeState::NotJoined { reason: None }
    );
    assert_eq!(fixture.key_calls(), after_scan);
    runtime.shutdown().await;
}

#[tokio::test]
async fn upgrade_backfills_recovery_for_a_legacy_pending_join() {
    let mut rdv = Rendezvous::new().await;
    let mut fixture = Fixture::new();
    fixture.save_pending(&rdv, fixture.view());
    fixture.upgrade_from_v3();
    for _ in 0..2 {
        let runtime = fixture.runtime(&rdv);
        assert!(matches!(
            *runtime.watch().borrow(),
            RuntimeState::Pending(_)
        ));
        let held = poll(&mut rdv).await;
        runtime.shutdown().await;
        drop(held);
        fixture.reopen_store();
    }
}

#[tokio::test]
async fn a_reopened_pending_join_keeps_its_request_id_and_approval_fingerprint() {
    let mut rdv = Rendezvous::new().await;
    let mut fixture = Fixture::new();
    let runtime = Arc::new(fixture.runtime(&rdv));
    let started = start(
        &runtime,
        input(json!({"account_id": ACCOUNT}), "Desktop", Duration::ZERO),
    );
    let enrollment = challenge_reply(challenge(&mut rdv).await);
    pending_reply(rdv.next("POST", START).await, &enrollment, 60);
    assert_eq!(result(started).await, Ok(()));
    let named = |runtime: &FedRuntime| {
        let RuntimeState::Pending(approval) = runtime.watch().borrow().clone() else {
            panic!("no pending approval");
        };
        (approval.enrollment_id, approval.fingerprint)
    };
    let expected = (ENROLLMENT.to_string(), enrollment.fingerprint.clone());
    assert_eq!(expected.1.len(), 64);
    assert_eq!(named(&runtime), expected, "taken from the enroll reply");
    runtime.shutdown().await;

    fixture.reopen_store();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(
        named(&runtime),
        expected,
        "read again from the saved request"
    );
    let held = poll(&mut rdv).await;
    runtime.shutdown().await;
    drop(held);
}

#[test]
fn enrollment_evidence_is_committed_before_write_and_retained_until_delete_succeeds() {
    for pending in [true, false] {
        let fixture = Fixture::new();
        let secrets = fixture.secrets();
        let item = if pending {
            &fixture.items.pending
        } else {
            &fixture.items.transition
        };
        let write = || {
            if pending {
                secrets.write_pending(b"pending")
            } else {
                secrets.write_transition(b"transition")
            }
        };
        let delete = || {
            if pending {
                secrets.delete_pending()
            } else {
                secrets.delete_transition()
            }
        };
        assert!(!fixture.store.needs_account_recovery().unwrap());
        item.before_next(Change::Write, {
            let store = fixture.store.clone();
            move || assert!(store.needs_account_recovery().unwrap())
        });
        write().unwrap();
        fail_key_store_call(item);
        assert!(delete().is_err());
        assert!(fixture.store.needs_account_recovery().unwrap());
        item.before_next(Change::Delete, {
            let store = fixture.store.clone();
            move || assert!(store.needs_account_recovery().unwrap())
        });
        delete().unwrap();
        assert!(!fixture.store.needs_account_recovery().unwrap());
    }
}

#[tokio::test]
async fn token_recovery_survives_a_rolled_back_first_account_pin() {
    let rdv = Rendezvous::new().await;
    let mut fixture = Fixture::new();
    fixture
        .store
        .write(|tx| {
            tx.execute_batch(
                "CREATE TRIGGER refuse_pin BEFORE INSERT ON account_pin
                 BEGIN SELECT RAISE(ABORT, 'fixture rollback'); END;",
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    let observer = FedStore::open(fixture._dir.path().join("fed.sqlite")).unwrap();
    fixture.items.token.before_next(Change::Write, move || {
        assert!(observer.needs_account_recovery().unwrap());
    });
    assert!(
        fixture
            .secrets()
            .publish_sign_in(
                device_token(json!({"account_id": ACCOUNT})),
                AccountSigningKeyPair::from_seed("fixture-key", [3; 32]).pin(),
            )
            .is_err()
    );

    fixture.reopen_store();
    let runtime = fixture.runtime(&rdv);
    assert_eq!(*runtime.watch().borrow(), RuntimeState::CleanupRequired);
    runtime.shutdown().await;
}
