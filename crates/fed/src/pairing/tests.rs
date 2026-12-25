use cortexkit_fed_client::ClientStore;
use fed_core::remote_pair::RECEIPT_LIFETIME_S;

use super::*;

fn start(id: u8) -> PairingStart {
    PairingStart {
        id: [id; 32],
        target: PublicKey::try_from_bytes([id; 32]).unwrap(),
        class: Class::App,
    }
}

fn window() -> Window {
    Window {
        id: [3; 16],
        generation: NonZeroU64::new(4).unwrap(),
    }
}

fn receipt(start: PairingStart, matched_at: SystemTime) -> PairingReceipt {
    PairingReceipt {
        start,
        attempt: Attempt {
            window: window(),
            transcript_hash: [5; 32],
        },
        matched_at,
    }
}

fn save_receipt(store: &FedStore, receipt: PairingReceipt) {
    store.begin_pairing(receipt.start).unwrap();
    assert!(
        store
            .replace_pairing(
                &PairingRecord::Pending(receipt.start),
                Some(PairingRecord::Matched(receipt))
            )
            .unwrap()
    );
}

/// Saves a receipt also for a computer that no pairing step accepts.
fn save_receipt_unchecked(store: &FedStore, receipt: PairingReceipt) {
    store
        .write(|tx| write_record(tx, PairingRecord::Matched(receipt)))
        .unwrap();
}

#[test]
fn pairing_compare_and_swap_checks_the_whole_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let start = start(9);
    let pending = PairingRecord::Pending(start);
    let claim = PairingClaim {
        start,
        binding: Binding {
            window: window(),
            class: Class::App,
            confirmer_key: [11; 32],
            confirmer_name: ConfirmerName::new("Desk computer".into()).unwrap(),
        },
        handshake_hash: [4; 32],
    };
    let claimed = PairingRecord::Claimed(claim.clone());
    store.begin_pairing(start).unwrap();
    assert!(
        store
            .replace_pairing(&pending, Some(claimed.clone()))
            .unwrap()
    );
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(claimed.clone())
    );
    let mut different = claim.clone();
    different.handshake_hash = [5; 32];
    assert!(
        !store
            .replace_pairing(&PairingRecord::Claimed(different), None)
            .unwrap()
    );
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(claimed.clone())
    );
    let consumed = PairingRecord::Consumed(claim);
    assert!(
        store
            .replace_pairing(&claimed, Some(consumed.clone()))
            .unwrap()
    );
    store.forget(start.target).unwrap();
    assert!(store.pairing_record(start.target).unwrap().is_none());
    store
        .write(|tx| write_record(tx, consumed.clone()))
        .unwrap();
    assert!(!store.replace_pairing(&consumed, Some(pending)).unwrap());
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(consumed.clone())
    );
    assert!(store.replace_pairing(&consumed, None).unwrap());
    assert!(store.pairing_record(start.target).unwrap().is_none());
}

#[test]
fn grant_publishes_pin_and_consumes_current_receipt_durably() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let start = start(9);
    let current = receipt(start, SystemTime::now());
    save_receipt(&store, current);
    assert!(!store.is_pinned(start.target).unwrap());
    assert!(
        store
            .pin_peer(start.target)
            .unwrap_err()
            .to_string()
            .contains("only from a pairing grant")
    );
    assert!(!store.is_pinned(start.target).unwrap());

    // An abort after the pin insert must roll back both sides of the grant.
    store.write(|tx| tx.execute_batch(
        "CREATE TRIGGER refuse_receipt_removal BEFORE DELETE ON pairing BEGIN SELECT RAISE(ABORT, 'test rollback'); END;"
    ).map_err(backend)).unwrap();
    assert!(store.commit_pairing_grant(&current).is_err());
    assert!(!store.is_pinned(start.target).unwrap());
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(PairingRecord::Matched(current))
    );
    store
        .write(|tx| {
            tx.execute_batch("DROP TRIGGER refuse_receipt_removal")
                .map_err(backend)
        })
        .unwrap();

    assert!(store.commit_pairing_grant(&current).unwrap());
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert!(store.is_pinned(start.target).unwrap());
    assert_eq!(store.pinned().unwrap(), [start.target]);
    assert!(store.pairing_record(start.target).unwrap().is_none());
    assert!(!store.commit_pairing_grant(&current).unwrap());
    assert!(store.is_pinned(start.target).unwrap());
}

#[test]
fn machine_id_write_failure_rolls_back_pin_and_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let current = receipt(start(9), SystemTime::now());
    let peer = current.start.target;
    let machine_id = [0xab; 16];
    save_receipt(&store, current);

    // Refuse the id but allow the pin by itself, so splitting the write can leave a pin behind.
    store
        .write(|tx| {
            tx.execute_batch(
                "CREATE TRIGGER refuse_id_insert BEFORE INSERT ON pins
                 WHEN NEW.machine_id IS NOT NULL BEGIN SELECT RAISE(ABORT, 'test id write'); END;
                 CREATE TRIGGER refuse_id_update BEFORE UPDATE OF machine_id ON pins
                 WHEN NEW.machine_id IS NOT NULL BEGIN SELECT RAISE(ABORT, 'test id write'); END;",
            )
            .map_err(backend)
        })
        .unwrap();
    let result = store.commit_pairing_grant_with_machine_id(&current, Some(&machine_id));
    assert!(
        !store.is_pinned(peer).unwrap(),
        "a failed id write left a pin"
    );
    assert!(result.unwrap_err().to_string().contains("test id write"));
    assert_eq!(store.peer_machine_id(peer).unwrap(), None);
    assert_eq!(
        store.pairing_record(peer).unwrap(),
        Some(PairingRecord::Matched(current))
    );

    store
        .write(|tx| {
            tx.execute_batch("DROP TRIGGER refuse_id_insert; DROP TRIGGER refuse_id_update;")
                .map_err(backend)
        })
        .unwrap();
    assert!(
        store
            .commit_pairing_grant_with_machine_id(&current, Some(&machine_id))
            .unwrap()
    );
    let reopened = FedStore::open(&path).unwrap();
    assert!(reopened.is_pinned(peer).unwrap());
    assert_eq!(reopened.peer_machine_id(peer).unwrap(), Some(machine_id));
    assert!(reopened.pairing_record(peer).unwrap().is_none());
}

#[test]
fn grant_with_stale_receipt_leaves_current_pin_and_machine_id_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let start = start(9);
    let first = receipt(start, SystemTime::now());
    let machine_id = [0xab; 16];
    save_receipt(&store, first);
    assert!(
        store
            .commit_pairing_grant_with_machine_id(&first, Some(&machine_id))
            .unwrap()
    );

    let mut next = first;
    next.attempt.transcript_hash[0] ^= 1;
    save_receipt(&store, next);
    let committed = store
        .commit_pairing_grant_with_machine_id(&first, Some(&[0xcd; 16]))
        .unwrap();
    assert!(store.is_pinned(start.target).unwrap());
    assert_eq!(
        store.peer_machine_id(start.target).unwrap(),
        Some(machine_id)
    );
    assert!(!committed, "a displaced receipt was accepted");
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(PairingRecord::Matched(next))
    );
}

#[test]
fn version_one_pins_survive_migration_and_can_receive_machine_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let legacy = FedStore::open_v2_for_test(&path);
    let current = receipt(start(9), SystemTime::now());
    let peer = current.start.target;
    // Version 1 had no machine id column for pin bindings.
    legacy
        .write(|tx| {
            tx.execute_batch("ALTER TABLE pins DROP COLUMN machine_id; PRAGMA user_version = 1;")
                .map_err(backend)?;
            tx.execute("INSERT INTO pins (peer) VALUES (?1)", [peer.to_hex()])
                .map_err(backend)?;
            Ok(())
        })
        .unwrap();
    drop(legacy);

    let migrated = FedStore::open(&path).unwrap();
    assert_eq!(migrated.pinned().unwrap(), [peer]);
    assert_eq!(migrated.peer_machine_id(peer).unwrap(), None);
    let machine_id = [0xab; 16];
    save_receipt(&migrated, current);
    assert!(
        migrated
            .commit_pairing_grant_with_machine_id(&current, Some(&machine_id))
            .unwrap()
    );
    drop(migrated);
    let reopened = FedStore::open(&path).unwrap();
    assert_eq!(reopened.pinned().unwrap(), [peer]);
    assert_eq!(reopened.peer_machine_id(peer).unwrap(), Some(machine_id));
}

#[test]
fn grants_refuse_an_expired_or_different_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let now = SystemTime::now();
    let start = start(9);
    let expired = receipt(start, now - Duration::from_secs(RECEIPT_LIFETIME_S));
    save_receipt(&store, expired);
    assert!(!store.commit_pairing_grant(&expired).unwrap());
    assert!(!store.is_pinned(start.target).unwrap());
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(PairingRecord::Matched(expired))
    );
    let current = receipt(start, now);
    save_receipt(&store, current);
    let different = receipt(start, now - Duration::from_micros(1));
    assert!(!store.commit_pairing_grant(&different).unwrap());
    assert!(!store.is_pinned(start.target).unwrap());
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(PairingRecord::Matched(current))
    );
    assert!(store.commit_pairing_grant(&current).unwrap());
    assert!(store.is_pinned(start.target).unwrap());
}

#[test]
fn tombstoned_target_loses_its_receipt_and_refuses_a_grant() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let start = start(9);
    let current = receipt(start, SystemTime::now());
    save_receipt(&store, current);
    let other = FedStore::open(&path).unwrap();
    other.forget(start.target).unwrap();
    assert!(store.is_tombstoned(start.target).unwrap());
    assert!(store.pairing_record(start.target).unwrap().is_none());
    // Even a receipt that is there gives a removed computer no pairing.
    save_receipt_unchecked(&store, current);
    assert!(
        !store.commit_pairing_grant(&current).unwrap(),
        "tombstoned target received a pairing grant"
    );
    assert!(!store.is_pinned(start.target).unwrap());
    assert_eq!(
        store.pairing_record(start.target).unwrap(),
        Some(PairingRecord::Matched(current))
    );
}

#[test]
fn forget_durably_unpins_and_tombstones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let current = receipt(start(9), SystemTime::now());
    let key = current.start.target;
    save_receipt(&store, current);
    let machine_id = [0xab; 16];
    assert_eq!(store.peer_machine_id(key).unwrap(), None);
    assert!(
        store
            .commit_pairing_grant_with_machine_id(&current, Some(&machine_id))
            .unwrap()
    );
    assert_eq!(store.peer_machine_id(key).unwrap(), Some(machine_id));
    assert!(!store.is_tombstoned(key).unwrap());
    assert!(store.is_pinned(key).unwrap());
    store.forget(key).unwrap();
    store.forget(key).unwrap();
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert!(store.is_tombstoned(key).unwrap());
    assert!(!store.is_pinned(key).unwrap());
    assert_eq!(store.peer_machine_id(key).unwrap(), None);
    assert!(store.pinned().unwrap().is_empty());
}

/// Each computer keeps its own record: a pairing started with another
/// computer leaves this one's receipt where Check status can find it, and a
/// new pairing with the same computer displaces it durably.
#[test]
fn starting_a_pairing_displaces_only_that_computers_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let current = receipt(start(9), SystemTime::now());
    save_receipt(&store, current);
    let other = start(10);
    FedStore::open(&path).unwrap().begin_pairing(other).unwrap();
    assert_eq!(
        store.pairing_record(current.start.target).unwrap(),
        Some(PairingRecord::Matched(current))
    );
    assert_eq!(
        store.pairing_record(other.target).unwrap(),
        Some(PairingRecord::Pending(other))
    );
    let mut again = current.start;
    again.id = [11; 32];
    FedStore::open(&path).unwrap().begin_pairing(again).unwrap();
    assert!(!store.commit_pairing_grant(&current).unwrap());
    assert!(!store.is_pinned(current.start.target).unwrap());
    assert_eq!(
        store.pairing_record(current.start.target).unwrap(),
        Some(PairingRecord::Pending(again))
    );
}

/// A batch start is installed only for a computer with neither a pin nor a
/// matched receipt, so pairing several at once never displaces a result that
/// Check status still needs; a removed computer is refused outright.
#[test]
fn a_batch_start_keeps_pins_and_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let matched = receipt(start(9), SystemTime::now());
    save_receipt(&store, matched);
    let mut batch = matched.start;
    batch.id = [12; 32];
    assert!(!store.begin_batch_pairing(batch).unwrap());
    assert_eq!(
        store.pairing_record(batch.target).unwrap(),
        Some(PairingRecord::Matched(matched))
    );

    let pinned = receipt(start(10), SystemTime::now());
    save_receipt(&store, pinned);
    assert!(store.commit_pairing_grant(&pinned).unwrap());
    assert!(!store.begin_batch_pairing(start(10)).unwrap());
    assert!(store.pairing_record(pinned.start.target).unwrap().is_none());

    // A pending or claimed start from an earlier try is replaced.
    store.begin_pairing(start(13)).unwrap();
    let mut fresh = start(13);
    fresh.id = [14; 32];
    assert!(store.begin_batch_pairing(fresh).unwrap());
    assert_eq!(
        store.pairing_record(fresh.target).unwrap(),
        Some(PairingRecord::Pending(fresh))
    );

    store.forget(start(15).target).unwrap();
    assert!(store.begin_batch_pairing(start(15)).is_err());
    assert!(store.pairing_record(start(15).target).unwrap().is_none());
}

/// The one pairing record an older database kept for the whole app moves
/// under the computer it names.
#[test]
fn an_older_databases_pairing_moves_under_its_computer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let legacy = FedStore::open_v2_for_test(&path);
    let saved = receipt(start(9), SystemTime::now());
    legacy
        .write(|tx| {
            let bytes = serde_json::to_vec(&StoredPairing(PairingRecord::Matched(saved)))
                .map_err(backend)?;
            tx.execute("INSERT INTO pairing VALUES (1, ?1)", [bytes])
                .map_err(backend)?;
            Ok(())
        })
        .unwrap();
    drop(legacy);
    let migrated = FedStore::open(&path).unwrap();
    assert_eq!(
        migrated.pairing_record(saved.start.target).unwrap(),
        Some(PairingRecord::Matched(saved))
    );
    assert!(migrated.pairing_record(start(10).target).unwrap().is_none());
    assert!(migrated.commit_pairing_grant(&saved).unwrap());
    assert!(migrated.is_pinned(saved.start.target).unwrap());
}
