use std::{path::Path, sync::Mutex, time::Duration};

use cortexkit_fed_client::StoreError;
use fed_core::cpair::MachineId;
use fed_core::identity::PublicKey;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use tokio::sync::watch;
use uuid::Uuid;

mod account_recovery;
#[cfg(test)]
mod rules_tests;
pub(crate) use account_recovery::RecoveryItem;

pub(crate) type Result<T> = std::result::Result<T, StoreError>;
type GrantObserver = Box<dyn Fn(PublicKey) + Send + Sync>;

pub(crate) fn backend(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> StoreError {
    StoreError::Backend(error.into())
}

/// The file has a version this app doesn't know: a newer one wrote it.
#[derive(Debug)]
struct NewerVersion;

impl std::fmt::Display for NewerVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The federation database was written by an unsupported version.")
    }
}

impl std::error::Error for NewerVersion {}

/// Durable federation state. Secrets are kept separately in the system key store.
pub struct FedStore {
    connection: Mutex<Connection>,
    pub(crate) paired_computers_changed: watch::Sender<()>,
    grant_observer: Mutex<Option<GrantObserver>>,
}

impl FedStore {
    /// Open the desktop's database in its configuration directory.
    pub fn open_desktop(config: &Path) -> Result<Self> {
        Self::open(config.join("fed.db"))
    }

    /// Open or create a federation database at `path`.
    ///
    /// Each open numbers its changes under a new incarnation
    /// ([`new_incarnation`]), so one that can't write fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open(path).map_err(backend)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(backend)?;
        let journal: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(backend)?;
        if !journal.eq_ignore_ascii_case("wal") {
            return Err(backend("The federation database could not enter WAL mode."));
        }
        connection
            .pragma_update(None, "synchronous", "FULL")
            .map_err(backend)?;
        // On macOS the usual sync leaves a write in the drive's own cache,
        // where a power cut loses it. Other systems ignore this setting.
        connection
            .pragma_update(None, "fullfsync", true)
            .map_err(backend)?;
        let store = Self {
            connection: Mutex::new(connection),
            paired_computers_changed: watch::Sender::new(()),
            grant_observer: Mutex::default(),
        };
        store.write(|tx| {
            let version: u32 = tx
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .map_err(backend)?;
            match version {
                0 => initialize_v2(tx)?,
                1 => {
                    // Existing pins predate machine ids and start out unbound.
                    tx.execute_batch(
                        "ALTER TABLE pins ADD COLUMN machine_id BLOB CHECK (length(machine_id) = 16)",
                    )
                    .map_err(backend)?;
                }
                2..=7 => {}
                _ => return Err(backend(NewerVersion)),
            }
            if version < 3 {
                tx.execute_batch(
                    "CREATE TABLE enrollment_submissions (public_hex TEXT NOT NULL PRIMARY KEY) STRICT;",
                )
                .map_err(backend)?;
            }
            if version < 4 {
                account_recovery::initialize(tx, version != 0)?;
            }
            if version < 5 {
                pairing_per_target(tx)?;
            }
            if version < 6 {
                numbered_tombstones(tx)?;
            }
            if version < 7 {
                numbers_by_account(tx)?;
            }
            new_incarnation(tx)
        })?;
        Ok(store)
    }

    /// Signals a committed pairing grant or a hello filling in a pinned
    /// computer's missing machine id.
    pub fn paired_computers_changed(&self) -> watch::Receiver<()> {
        self.paired_computers_changed.subscribe()
    }

    pub(crate) fn on_pairing_grant(&self, observer: impl Fn(PublicKey) + Send + Sync + 'static) {
        *self.grant_observer.lock().unwrap() = Some(Box::new(observer));
    }

    pub(crate) fn pairing_granted(&self, peer: PublicKey) {
        // A consumer woken for the committed pin must not get the old link.
        if let Some(observer) = &*self.grant_observer.lock().unwrap() {
            observer(peer);
        }
        self.paired_computers_changed.send_replace(());
    }

    /// Whether opening a database failed with `error` because a newer version
    /// of this app wrote it.
    pub fn written_by_newer(error: &StoreError) -> bool {
        matches!(error, StoreError::Backend(inner) if inner.is::<NewerVersion>())
    }

    #[cfg(test)]
    pub(crate) fn open_v2_for_test(path: &Path) -> Self {
        let store = Self {
            connection: Mutex::new(Connection::open(path).unwrap()),
            paired_computers_changed: watch::Sender::new(()),
            grant_observer: Mutex::default(),
        };
        store.write(initialize_v2).unwrap();
        store
    }

    /// A database as the last version that kept removals without their numbers
    /// left it.
    #[cfg(test)]
    pub(crate) fn open_v5_for_test(path: &Path) -> Self {
        let store = Self::open_v2_for_test(path);
        store
            .write(|tx| {
                tx.execute_batch(
                    "CREATE TABLE enrollment_submissions (public_hex TEXT NOT NULL PRIMARY KEY) STRICT;",
                )
                .map_err(backend)?;
                account_recovery::initialize(tx, false)?;
                pairing_per_target(tx)
            })
            .unwrap();
        store
    }

    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| backend("The federation database lock failed."))?;
        f(&connection)
    }

    pub(crate) fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| backend("The federation database lock failed."))?;
        // Take the writer lock before reading predicates, including across separate opens.
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(backend)?;
        let result = f(&tx)?;
        tx.commit().map_err(backend)?;
        Ok(result)
    }

    /// Forget a computer without allowing a later registry replay to restore
    /// trust. Only leaving the account undoes this.
    pub fn forget(&self, peer: PublicKey) -> Result<()> {
        let peer = peer.to_hex();
        self.write(|tx| {
            // The account gave no removal, so there is no generation to keep.
            tx.execute(
                "INSERT INTO tombstones (peer, generation) VALUES (?1, x'') ON CONFLICT DO NOTHING",
                [&peer],
            )
            .map_err(backend)?;
            end_pairing(tx, &peer)?;
            withdraw_everywhere(tx, &peer)
        })
    }

    /// Start over after leaving an account. Stop the client before resetting its store.
    /// This resets SQLite state only; the system key store is separate.
    /// Leaving does not confirm whether the service saved a staged key. Keep
    /// its submission marker so later cleanup does not delete the key.
    pub fn reset(&self) -> Result<()> {
        self.write(|tx| {
            tx.execute_batch(
                "DELETE FROM account_pin; DELETE FROM registry; DELETE FROM tombstones;
                 DELETE FROM reenrollments; DELETE FROM counted_by; DELETE FROM pins; DELETE FROM pairing; DELETE FROM epoch_poison;
                 DELETE FROM send_log; DELETE FROM local_state;",
            )
            .map_err(backend)?;
            initialize_identity(tx)
        })
    }

    /// List the keys granted trust by a pairing ceremony.
    pub fn pinned(&self) -> Result<Vec<PublicKey>> {
        self.read(|conn| {
            let mut statement = conn
                .prepare("SELECT peer FROM pins ORDER BY peer")
                .map_err(backend)?;
            let keys = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(backend)?;
            keys.map(|key| PublicKey::from_hex(&key.map_err(backend)?).map_err(backend))
                .collect()
        })
    }

    pub(crate) fn pinned_with_machine_ids(&self) -> Result<Vec<(PublicKey, Option<MachineId>)>> {
        self.read(|conn| {
            let mut statement = conn
                .prepare("SELECT peer, machine_id FROM pins ORDER BY peer")
                .map_err(backend)?;
            let rows = statement
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))
                .map_err(backend)?;
            rows.map(|row| {
                let (key, machine_id) = row.map_err(backend)?;
                Ok((PublicKey::from_hex(&key).map_err(backend)?, machine_id))
            })
            .collect()
        })
    }
}

fn initialize_v2(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(include_str!("schema.sql"))
        .map_err(backend)?;
    initialize_identity(tx)?;
    tx.pragma_update(None, "user_version", 2).map_err(backend)
}

/// Version 5 keeps one pairing record for each computer instead of a single
/// one for the whole app, so pairing with several computers at once can hold
/// a pending start or a receipt for each. The record saved before keeps its
/// place under the computer it names.
fn pairing_per_target(tx: &Transaction<'_>) -> Result<()> {
    let saved: Option<Vec<u8>> = tx
        .query_row(
            "SELECT record FROM pairing WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(backend)?;
    tx.execute_batch(
        "DROP TABLE pairing;
         CREATE TABLE pairing (peer TEXT NOT NULL PRIMARY KEY, record BLOB NOT NULL) STRICT;",
    )
    .map_err(backend)?;
    if let Some(bytes) = saved {
        let peer = crate::pairing::record_peer(&bytes)?;
        tx.execute(
            "INSERT INTO pairing (peer, record) VALUES (?1, ?2)",
            rusqlite::params![peer.to_hex(), bytes],
        )
        .map_err(backend)?;
    }
    tx.pragma_update(None, "user_version", 5).map_err(backend)
}

/// Version 6 keeps the numbers of each removal, so that a computer that joins
/// the account again can be told from an old row of the removed one. Numbers
/// are saved as eight bytes, highest first, which SQLite compares in the order
/// of the numbers and which hold every `u64`.
///
/// The `generation` of a removal is:
/// - its number at the service, eight bytes;
/// - empty, if the person's app forgot the computer without the account;
/// - NULL, if an earlier version saved the removal without its numbers.
///
/// A removal without a `supersession_generation` is final, except that a device
/// list from the service can still supply the number an earlier version lost.
///
/// `reenrollments` has the highest number seen of an enrollment that followed a
/// removal. It outlives the computer's row, and it counts whether the row or
/// the removal arrived first.
fn numbered_tombstones(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "-- An earlier version left an unfinished pairing behind.
         DELETE FROM pins WHERE peer IN (SELECT peer FROM tombstones);
         DELETE FROM pairing WHERE peer IN (SELECT peer FROM tombstones);

         ALTER TABLE tombstones RENAME TO old_tombstones;
         CREATE TABLE tombstones (
             peer TEXT NOT NULL,
             generation BLOB CHECK (length(generation) IN (0, 8)),
             supersession_generation BLOB CHECK (length(supersession_generation) = 8),
             UNIQUE (peer, generation)
         ) STRICT;
         INSERT INTO tombstones (peer) SELECT peer FROM old_tombstones;
         DROP TABLE old_tombstones;

         CREATE TABLE reenrollments (
             peer TEXT NOT NULL PRIMARY KEY,
             supersession_generation BLOB NOT NULL CHECK (length(supersession_generation) = 8)
         ) STRICT;

         CREATE VIEW removed_computers AS
             SELECT tombstones.peer FROM tombstones
             LEFT JOIN reenrollments ON reenrollments.peer = tombstones.peer
             WHERE tombstones.supersession_generation IS NULL
                 OR reenrollments.supersession_generation IS NULL
                 OR tombstones.supersession_generation >= reenrollments.supersession_generation;",
    )
    .map_err(backend)?;
    tx.pragma_update(None, "user_version", 6).map_err(backend)
}

/// Version 7 keeps the account whose service counted a computer's removals and
/// enrollments. Every account counts from 1, so the numbers of two are never
/// compared.
///
/// Leaving an account empties the store ([`FedStore::reset`]), so all numbers
/// saved until now are from the account that the listed computers are in.
fn numbers_by_account(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "CREATE TABLE counted_by (
             peer TEXT NOT NULL PRIMARY KEY,
             account_binding TEXT NOT NULL
         ) STRICT;
         INSERT INTO counted_by (peer, account_binding)
             SELECT numbered.peer, listed.account_binding
             FROM (SELECT peer FROM tombstones UNION SELECT peer FROM reenrollments) AS numbered,
                 (SELECT max(account_binding) AS account_binding FROM registry) AS listed
             WHERE listed.account_binding IS NOT NULL;",
    )
    .map_err(backend)?;
    tx.pragma_update(None, "user_version", 7).map_err(backend)
}

fn initialize_identity(tx: &Transaction<'_>) -> Result<()> {
    // The empty incarnation is replaced before anything can read it.
    tx.execute(
        "INSERT INTO local_state (singleton, incarnation, ledger_epoch) VALUES (1, '', ?1)",
        [Uuid::new_v4().to_string()],
    )
    .map_err(backend)?;
    new_incarnation(tx)
}

/// Number the changes made from now on under a new incarnation.
///
/// A paired computer remembers the outcome of a change by its incarnation and
/// number. This file may be an older copy of itself that a person brought back,
/// for example from a backup, and then counts on from a number that was already
/// used after the copy was made. Under the same incarnation the computer would
/// take the new change for the old one: it would answer "ran" and do nothing.
/// The file can't show that it is such a copy, so every open does this.
///
/// The counters go on, and the changes in `send_log` keep the incarnation they
/// were made under, because the computers know them by it.
///
/// The table `this_open` belongs to this connection alone. A development build
/// and the released app can have the same file open at once, and each must keep
/// its own incarnation until it closes the file.
fn new_incarnation(tx: &Transaction<'_>) -> Result<()> {
    let incarnation = Uuid::new_v4().to_string();
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS this_open (incarnation TEXT NOT NULL) STRICT;
         DELETE FROM this_open;",
    )
    .map_err(backend)?;
    for save in [
        "UPDATE local_state SET incarnation = ?1 WHERE singleton = 1",
        "INSERT INTO this_open (incarnation) VALUES (?1)",
    ] {
        let saved = tx.execute(save, [&incarnation]).map_err(backend)?;
        if saved != 1 {
            return Err(backend("The federation database has no identity."));
        }
    }
    Ok(())
}

pub(crate) fn is_tombstoned(conn: &Connection, peer: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM removed_computers WHERE peer = ?1)",
        [peer],
        |row| row.get(0),
    )
    .map_err(backend)
}

/// End everything between this device and a removed computer: its saved key and
/// machine name, and a pairing under way. The record of the changes sent to it
/// stays: one without a known outcome may have run there, and must not turn
/// into one that didn't.
pub(crate) fn end_pairing(tx: &Transaction<'_>, peer: &str) -> Result<()> {
    tx.execute("DELETE FROM pins WHERE peer = ?1", [peer])
        .map_err(backend)?;
    tx.execute("DELETE FROM pairing WHERE peer = ?1", [peer])
        .map_err(backend)?;
    Ok(())
}

pub(crate) fn withdraw_everywhere(tx: &Transaction<'_>, peer: &str) -> Result<()> {
    tx.execute("DELETE FROM registry WHERE peer = ?1", [peer])
        .map_err(backend)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use cortexkit_fed_client::{
        ClientStore, PeerEpoch, SendLogState, SettlementTransition,
        remote_pairing::{PairingRecord, PairingStart, RemotePairingStore},
    };
    use fed_core::{
        frame::{CallFrameKind, EffectRef},
        remote_pair::Class,
    };

    use super::*;

    #[test]
    fn upgrading_v2_keeps_pairing_and_send_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fed.db");
        let v2 = FedStore::open_v2_for_test(&path);
        let target = PublicKey::try_from_bytes([9; 32]).unwrap();
        let pairing = PairingStart {
            id: [8; 32],
            target,
            class: Class::App,
        };
        // The v2 database kept one pairing record for the whole app.
        v2.write(|tx| {
            tx.execute(
                "INSERT INTO pairing VALUES (1, ?1)",
                [crate::pairing::stored_bytes(PairingRecord::Pending(
                    pairing,
                ))],
            )
            .map_err(backend)
        })
        .unwrap();
        let identity = v2.local_identity().unwrap();
        let effect = EffectRef {
            incarnation: identity.incarnation.clone(),
            seq: v2.next_sequence().unwrap(),
        };
        let peer = PeerEpoch {
            fingerprint: target.fingerprint(),
            incarnation: "peer-incarnation".into(),
            ledger_epoch: "peer-epoch".into(),
        };
        v2.record_intent(&peer, &effect, "files", "rename").unwrap();
        assert_eq!(
            v2.settle_recorded(&effect, CallFrameKind::Response, b"reply", true)
                .unwrap(),
            SettlementTransition::Applied
        );
        drop(v2);

        let upgraded = FedStore::open(&path).unwrap();
        let now = upgraded.local_identity().unwrap();
        assert_eq!(now.ledger_epoch, identity.ledger_epoch);
        assert_ne!(now.incarnation, identity.incarnation);
        assert!(upgraded.next_sequence().unwrap() > effect.seq);
        assert_eq!(
            upgraded.pairing_record(target).unwrap(),
            Some(PairingRecord::Pending(pairing))
        );
        let row = upgraded.effect(&effect).unwrap().unwrap();
        assert_eq!(
            row.peer_ledger_epoch.as_deref(),
            Some(peer.ledger_epoch.as_str())
        );
        assert!(
            matches!(row.state, SendLogState::Recorded { body: Some(body), binary: true, .. } if body == b"reply")
        );
        let submissions: u32 = upgraded
            .read(|conn| {
                let version: u32 = conn
                    .pragma_query_value(None, "user_version", |row| row.get(0))
                    .map_err(backend)?;
                assert_eq!(version, 7, "the v2 database did not migrate");
                conn.query_row("SELECT count(*) FROM enrollment_submissions", [], |row| {
                    row.get(0)
                })
                .map_err(backend)
            })
            .unwrap();
        assert_eq!(submissions, 0);
    }

    #[test]
    fn a_write_waits_for_the_drive_itself() {
        let dir = tempfile::tempdir().unwrap();
        let store = FedStore::open(dir.path().join("fed.db")).unwrap();
        for (setting, expected) in [("synchronous", 2), ("fullfsync", 1)] {
            let value: i64 = store
                .read(|conn| {
                    conn.pragma_query_value(None, setting, |row| row.get(0))
                        .map_err(backend)
                })
                .unwrap();
            assert_eq!(value, expected, "{setting}");
        }
    }

    #[test]
    fn bundled_sqlite_has_the_wal_reset_fix() {
        // SQLite before 3.51.3 can lose committed data when two connections
        // write to a database in write-ahead-log mode at the same moment, so
        // the copy bundled with this store must stay above the fixed version.
        let dir = tempfile::tempdir().unwrap();
        let store = FedStore::open(dir.path().join("fed.db")).unwrap();
        let version: String = store
            .read(|conn| {
                conn.query_row("SELECT sqlite_version()", [], |row| row.get(0))
                    .map_err(backend)
            })
            .unwrap();
        let mut numbers = version.split('.').map(|part| part.parse::<u64>().unwrap());
        let (Some(major), Some(minor), Some(patch)) =
            (numbers.next(), numbers.next(), numbers.next())
        else {
            panic!("unreadable SQLite version: {version}");
        };
        assert!(
            (major, minor, patch) >= (3, 51, 3),
            "bundled SQLite is too old: {version}"
        );
    }
}
