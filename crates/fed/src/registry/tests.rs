use cortexkit_fed_client::{
    ClientStore,
    remote_pairing::{PairingReceipt, PairingRecord, PairingStart, RemotePairingStore},
};
use fed_core::{
    frame::EffectRef,
    remote_pair::{Attempt, Class, Window},
};

use super::*;

const ACCOUNT: &str = "binding";
const OLD_ACCOUNT: &str = "the account before";

fn key(byte: u8) -> PublicKey {
    PublicKey::try_from_bytes([byte; 32]).unwrap()
}

fn row(peer: PublicKey, name: &str) -> RegistryRow {
    RegistryRow {
        x25519_pubkey_hex: peer.to_hex(),
        ed25519_pubkey_hex: "02".repeat(32),
        name: name.into(),
        platform: "macos".into(),
        capabilities: vec!["remote-pair".into()],
        candidates: vec![],
        last_seen_ms: 1_u64.into(),
        online: true,
        reenrolled_after_tombstone: false,
        enrollment_id: "enrollment".into(),
        supersession_generation: Some(1_u64.into()),
    }
}

fn snapshot(store: &FedStore, rows: Vec<RegistryRow>, retained: &[PublicKey]) -> Result<()> {
    snapshot_of(store, ACCOUNT, rows, retained)
}

fn snapshot_of(
    store: &FedStore,
    account: &str,
    rows: Vec<RegistryRow>,
    retained: &[PublicKey],
) -> Result<()> {
    // The library only constructs RegistryUpdate after verification. Exercise the
    // persistence half with the same view the verified update hands to the store.
    store.apply_registry_view(
        account,
        RegistryUpdateView::Snapshot {
            server_seq: 1,
            rows,
            retained: retained.iter().copied().collect(),
        },
    )
}

/// The row of an enrollment that followed a removal.
fn joined_again(peer: PublicKey, number: u64) -> RegistryRow {
    RegistryRow {
        reenrolled_after_tombstone: true,
        enrollment_id: format!("enrollment {number}"),
        supersession_generation: Some(number.into()),
        ..row(peer, &format!("Joined as {number}"))
    }
}

fn added(store: &FedStore, row: &RegistryRow) {
    store
        .apply_registry_view(
            ACCOUNT,
            RegistryUpdateView::Delta {
                server_seq: 2,
                change: RegistryChange::Added,
                row: row.clone(),
            },
        )
        .unwrap();
}

fn remove(store: &FedStore, peer: PublicKey, generation: u64, number: Option<u64>) {
    remove_in(store, ACCOUNT, peer, generation, number);
}

fn remove_in(
    store: &FedStore,
    account: &str,
    peer: PublicKey,
    generation: u64,
    number: Option<u64>,
) {
    store
        .apply_registry_view(
            account,
            RegistryUpdateView::Tombstone(LocalTombstoneRecord {
                x25519_pubkey_hex: peer.to_hex(),
                enrollment_id: "enrollment".into(),
                generation: generation.into(),
                supersession_generation: number.map(Into::into),
                issued_at_ms: 2_u64.into(),
            }),
        )
        .unwrap();
}

/// Pair with a computer as a ceremony does, down to the grant.
fn pair(store: &FedStore, peer: PublicKey) {
    let start = PairingStart {
        id: [1; 32],
        target: peer,
        class: Class::App,
    };
    let receipt = PairingReceipt {
        start,
        attempt: Attempt {
            window: Window {
                id: [3; 16],
                generation: std::num::NonZeroU64::MIN,
            },
            transcript_hash: [5; 32],
        },
        matched_at: std::time::SystemTime::now(),
    };
    assert!(store.begin_batch_pairing(start).unwrap());
    assert!(
        store
            .replace_pairing(
                &PairingRecord::Pending(start),
                Some(PairingRecord::Matched(receipt))
            )
            .unwrap()
    );
    assert!(
        store
            .commit_pairing_grant_with_machine_id(&receipt, Some(&[7; 16]))
            .unwrap()
    );
}

/// The name under which a computer is listed, or `None` if it isn't.
fn listed(store: &FedStore, peer: PublicKey) -> Option<String> {
    let row = store.registry_row(ACCOUNT, peer).unwrap();
    assert_eq!(row.is_some(), !store.is_tombstoned(peer).unwrap());
    row.map(|row| row.name)
}

/// A database from a version that kept a removal without its numbers.
/// The computer still has a key and a receipt there.
fn older_database(path: &std::path::Path, removed: PublicKey, paired: PublicKey) {
    let store = FedStore::open_v5_for_test(path);
    store
        .write(|tx| {
            tx.execute(
                "INSERT INTO tombstones (peer) VALUES (?1)",
                [removed.to_hex()],
            )
            .map_err(backend)?;
            for peer in [removed, paired] {
                let pending = PairingRecord::Pending(PairingStart {
                    id: [2; 32],
                    target: peer,
                    class: Class::App,
                });
                let record = crate::pairing::stored_bytes(pending);
                tx.execute(
                    "INSERT INTO pins VALUES (?1, ?2)",
                    params![peer.to_hex(), [7_u8; 16]],
                )
                .map_err(backend)?;
                tx.execute(
                    "INSERT INTO pairing VALUES (?1, ?2)",
                    params![peer.to_hex(), record],
                )
                .map_err(backend)?;
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn an_older_databases_removal_ends_the_pairing_and_keeps_the_computer_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let [removed, paired] = [key(9), key(10)];
    older_database(&path, removed, paired);

    for _ in ["moved forward", "opened again"] {
        let store = FedStore::open(&path).unwrap();
        assert!(store.is_tombstoned(removed).unwrap());
        assert!(!store.is_pinned(removed).unwrap());
        assert_eq!(store.peer_machine_id(removed).unwrap(), None);
        assert!(store.pairing_record(removed).unwrap().is_none());
        // The other computer's pairing isn't touched.
        assert!(!store.is_tombstoned(paired).unwrap());
        assert_eq!(store.pinned().unwrap(), [paired]);
        assert_eq!(store.peer_machine_id(paired).unwrap(), Some([7; 16]));
        assert!(store.pairing_record(paired).unwrap().is_some());
    }
}

#[test]
fn only_a_snapshot_lifts_an_older_databases_removal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let peer = key(9);
    older_database(&path, peer, key(10));
    let store = FedStore::open(&path).unwrap();

    let again = joined_again(peer, 5);
    added(&store, &again);
    assert_eq!(listed(&store, peer), None, "a delta lifted the removal");
    let mut unnumbered = again.clone();
    unnumbered.supersession_generation = None;
    let mut first = again.clone();
    first.reenrolled_after_tombstone = false;
    for row in [unnumbered, first, joined_again(peer, 0)] {
        snapshot(&store, vec![row.clone()], &[]).unwrap();
        assert_eq!(listed(&store, peer), None, "lifted by {row:?}");
    }

    snapshot(&store, vec![again.clone()], &[]).unwrap();
    assert_eq!(listed(&store, peer).as_deref(), Some("Joined as 5"));
    assert!(!store.is_pinned(peer).unwrap());
    pair(&store, peer);
    drop(store);

    // The lifted removal now has the number 4, and old news changes nothing:
    // neither older rows nor the removal itself, delivered once more.
    let store = FedStore::open(&path).unwrap();
    added(&store, &joined_again(peer, 3));
    snapshot(&store, vec![joined_again(peer, 3)], &[]).unwrap();
    remove(&store, peer, 1, Some(4));
    assert!(!store.is_tombstoned(peer).unwrap());
    assert!(store.is_pinned(peer).unwrap());

    // A new removal counts, and none of the rows from before it lift it.
    remove(&store, peer, 2, Some(6));
    assert!(!store.is_pinned(peer).unwrap());
    for number in [3, 5, 6] {
        snapshot(&store, vec![joined_again(peer, number)], &[]).unwrap();
        assert_eq!(listed(&store, peer), None, "lifted by the row {number}");
    }
    added(&store, &joined_again(peer, 7));
    assert_eq!(listed(&store, peer).as_deref(), Some("Joined as 7"));
}

#[test]
fn a_new_removal_without_a_number_is_final() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let [old, fresh, forgotten] = [key(9), key(11), key(12)];
    older_database(&path, old, key(10));
    let store = FedStore::open(&path).unwrap();
    // One for a computer an older database has as removed, too.
    remove(&store, old, 1, None);
    remove(&store, fresh, 1, None);
    store.forget(forgotten).unwrap();
    let peers = [old, fresh, forgotten];
    snapshot(
        &store,
        peers.map(|peer| joined_again(peer, u64::MAX)).to_vec(),
        &[],
    )
    .unwrap();
    for peer in peers {
        added(&store, &joined_again(peer, u64::MAX));
        assert_eq!(listed(&store, peer), None);
    }
}

/// Every account counts from 1, so its first numbers say nothing about the
/// high ones of the account before.
#[test]
fn another_account_that_names_a_removed_computer_ends_the_removal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let [in_snapshot, in_delta, unnamed, last, forgotten] = [9, 10, 11, 12, 13].map(key);
    for peer in [in_snapshot, in_delta, unnamed] {
        pair(&store, peer);
        remove_in(&store, OLD_ACCOUNT, peer, 1, Some(40));
    }
    remove_in(&store, OLD_ACCOUNT, last, 1, None);
    store.forget(forgotten).unwrap();
    drop(store);

    let store = FedStore::open(&path).unwrap();
    let rows = [in_snapshot, last, forgotten].map(|peer| row(peer, "Moved"));
    snapshot(&store, rows.to_vec(), &[]).unwrap();
    added(&store, &row(in_delta, "Moved"));
    for peer in [in_snapshot, in_delta] {
        assert_eq!(listed(&store, peer).as_deref(), Some("Moved"));
        assert!(!store.is_pinned(peer).unwrap(), "the pairing came back");
    }
    // One the new account doesn't name, and removals that end everywhere.
    for peer in [unnamed, last, forgotten] {
        assert_eq!(listed(&store, peer), None);
    }
}

#[test]
fn the_first_removal_of_another_account_counts() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let [removed, rejoined] = [9, 10].map(key);
    remove_in(&store, OLD_ACCOUNT, removed, 1, Some(2));
    snapshot_of(&store, OLD_ACCOUNT, vec![joined_again(rejoined, 50)], &[]).unwrap();
    let rows = [removed, rejoined].map(|peer| row(peer, "Moved"));
    snapshot(&store, rows.to_vec(), &[]).unwrap();
    for peer in [removed, rejoined] {
        pair(&store, peer);
        // The same generation as in the old account, and a lower number than
        // the enrollment there.
        remove(&store, peer, 1, Some(2));
        assert!(!store.is_pinned(peer).unwrap());
        assert_eq!(listed(&store, peer), None);
    }
}

/// The version before kept the numbers without their account. They are from
/// the account the store is in, which can still repeat a removal.
#[test]
fn numbers_from_before_the_account_was_kept_still_count_in_theirs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let peer = key(9);
    let store = FedStore::open(&path).unwrap();
    remove(&store, peer, 1, Some(2));
    snapshot(&store, vec![joined_again(peer, 3)], &[]).unwrap();
    pair(&store, peer);
    store
        .write(|tx| {
            tx.execute_batch("DROP TABLE counted_by; PRAGMA user_version = 6;")
                .map_err(backend)
        })
        .unwrap();
    drop(store);

    let store = FedStore::open(&path).unwrap();
    remove(&store, peer, 1, Some(2));
    assert!(store.is_pinned(peer).unwrap(), "old news ended the pairing");
    remove_in(&store, "the account after", peer, 1, Some(2));
    assert!(!store.is_pinned(peer).unwrap());
}

#[test]
fn a_repeated_removal_leaves_the_pairing_made_after_joining_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let peer = key(9);
    let store = FedStore::open(&path).unwrap();
    snapshot(&store, vec![row(peer, "Before")], &[]).unwrap();
    pair(&store, peer);
    remove(&store, peer, 1, Some(2));
    assert!(!store.is_pinned(peer).unwrap());
    snapshot(&store, vec![joined_again(peer, 3)], &[]).unwrap();
    assert!(!store.is_pinned(peer).unwrap());
    pair(&store, peer);
    drop(store);

    let store = FedStore::open(&path).unwrap();
    remove(&store, peer, 1, Some(2));
    assert!(store.is_pinned(peer).unwrap());
    assert_eq!(store.peer_machine_id(peer).unwrap(), Some([7; 16]));
    assert_eq!(listed(&store, peer).as_deref(), Some("Joined as 3"));
}

#[test]
fn registry_snapshot_replaces_rows_atomically_and_retains_omissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let first = key(9);
    let omitted = key(10);
    let absent = key(11);
    let old = row(first, "Old name");
    let retained = row(omitted, "Too large to send again");
    snapshot(
        &store,
        vec![old.clone(), retained.clone(), row(absent, "Removed")],
        &[],
    )
    .unwrap();
    assert!(
        store
            .registry_row("other account", first)
            .unwrap()
            .is_none()
    );
    let update = row(first, "New name");
    let mut invalid = row(absent, "Invalid");
    invalid.x25519_pubkey_hex = "bad key encoding".into();
    assert!(snapshot(&store, vec![update.clone(), invalid], &[omitted]).is_err());
    assert_eq!(store.registry_row(ACCOUNT, first).unwrap(), Some(old));
    assert!(store.registry_row(ACCOUNT, absent).unwrap().is_some());

    snapshot(&store, vec![update.clone()], &[omitted]).unwrap();
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert_eq!(
        store.registry_row(ACCOUNT, first).unwrap(),
        Some(update.clone())
    );
    assert_eq!(
        store.registry_row(ACCOUNT, omitted).unwrap(),
        Some(retained)
    );
    assert!(store.registry_row(ACCOUNT, absent).unwrap().is_none());
    assert!(!store.is_tombstoned(absent).unwrap());
    assert!(!store.is_pinned(first).unwrap());
    store
        .apply_registry_view(
            ACCOUNT,
            RegistryUpdateView::Delta {
                server_seq: 2,
                change: RegistryChange::Removed,
                row: update,
            },
        )
        .unwrap();
    assert!(store.registry_row(ACCOUNT, first).unwrap().is_none());
    assert!(!store.is_tombstoned(first).unwrap());
}

#[test]
fn registry_tombstone_refuses_replay_even_after_reopen_until_reset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let peer = key(9);
    let present = row(peer, "Computer");
    snapshot(&store, vec![present.clone()], &[]).unwrap();
    assert!(store.registry_row(ACCOUNT, peer).unwrap().is_some());
    remove(&store, peer, 1, Some(2));
    remove(&store, peer, 1, Some(2));
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert!(store.is_tombstoned(peer).unwrap());
    // No newer than the removal, so both are old rows that arrive again.
    let replayed = joined_again(peer, 2);
    for old in [&present, &replayed] {
        snapshot(&store, vec![old.clone()], &[]).unwrap();
        added(&store, old);
    }
    assert!(store.is_tombstoned(peer).unwrap());
    assert!(store.registry_row(ACCOUNT, peer).unwrap().is_none());

    let before = store.local_identity().unwrap();
    let effect = EffectRef {
        incarnation: before.incarnation.clone(),
        seq: store.next_sequence().unwrap(),
    };
    store
        .record_intent(
            &cortexkit_fed_client::PeerEpoch {
                fingerprint: peer.fingerprint(),
                incarnation: "peer".into(),
                ledger_epoch: "epoch".into(),
            },
            &effect,
            "module",
            "operation",
        )
        .unwrap();
    store
        .poison_epoch(&peer.fingerprint(), "epoch", "lost result")
        .unwrap();
    store
        .begin_pairing(PairingStart {
            id: [1; 32],
            target: peer,
            class: Class::App,
        })
        .unwrap();
    store.reset().unwrap();
    drop(store);
    let store = FedStore::open(&path).unwrap();
    let after = store.local_identity().unwrap();
    assert_ne!(before.incarnation, after.incarnation);
    assert_ne!(before.ledger_epoch, after.ledger_epoch);
    assert!(store.effect(&effect).unwrap().is_none());
    assert!(
        !store
            .is_epoch_poisoned(&peer.fingerprint(), "epoch")
            .unwrap()
    );
    assert!(store.pairing_record(peer).unwrap().is_none());
    assert!(!store.is_tombstoned(peer).unwrap());
    assert!(store.registry_row(ACCOUNT, peer).unwrap().is_none());
    snapshot(&store, vec![replayed.clone()], &[]).unwrap();
    assert_eq!(store.registry_row(ACCOUNT, peer).unwrap(), Some(replayed));
}

#[test]
fn admission_lookups_do_not_hide_database_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let peer = key(9);
    snapshot(&store, vec![row(peer, "Computer")], &[]).unwrap();
    assert!(store.registry_row(ACCOUNT, peer).unwrap().is_some());
    assert!(!store.is_tombstoned(peer).unwrap());
    assert!(!store.is_pinned(peer).unwrap());
    store
        .write(|tx| {
            tx.execute_batch("DROP TABLE tombstones; DROP TABLE pins;")
                .map_err(backend)
        })
        .unwrap();
    assert!(store.is_tombstoned(peer).is_err());
    assert!(store.is_pinned(peer).is_err());
    assert!(store.registry_row(ACCOUNT, peer).is_err());
    assert!(store.registry_rows(ACCOUNT).is_err());
}

#[test]
fn registry_list_for_binding_skips_corruption_and_stale_tombstones() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let first = row(key(9), "First");
    let corrupt = key(10);
    let forgotten = key(11);
    let last = row(key(12), "Last");
    let foreign = row(key(13), "Other binding");
    snapshot(
        &store,
        vec![
            first.clone(),
            row(corrupt, "Corrupt"),
            row(forgotten, "Forgotten"),
            last.clone(),
        ],
        &[],
    )
    .unwrap();
    store
        .write(|tx| {
            tx.execute(
                "UPDATE registry SET row = ?3 WHERE account_binding = ?1 AND peer = ?2",
                params![ACCOUNT, corrupt.to_hex(), b"invalid JSON".as_slice()],
            )
            .map_err(backend)?;
            // Leave the forgotten row in place to exercise the read-side filter.
            tx.execute(
                "INSERT INTO tombstones (peer, generation) VALUES (?1, x'')",
                [forgotten.to_hex()],
            )
            .map_err(backend)?;
            write_row(tx, "other binding", &foreign)
        })
        .unwrap();

    assert_eq!(store.registry_rows(ACCOUNT).unwrap(), vec![first, last]);
    assert_eq!(store.registry_rows("other binding").unwrap(), vec![foreign]);
}
