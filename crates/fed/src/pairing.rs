use std::{
    num::NonZeroU64,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use cortexkit_fed_client::remote_pairing::{
    PairingClaim, PairingReceipt, PairingRecord, PairingStart, RemotePairingStore,
};
use fed_core::{
    cpair::MachineId,
    identity::PublicKey,
    remote_pair::{Attempt, Binding, Class, ConfirmerName, Hash, Window, WindowId},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::store::{FedStore, Result, backend, is_tombstoned};

// The client types do not have a storage encoding. Keep all fields, including
// subsecond match time, so a compare-and-swap compares the actual receipt.
#[derive(Serialize, Deserialize)]
struct StoredPairing(#[serde(with = "RecordDef")] PairingRecord);

#[derive(Serialize, Deserialize)]
#[serde(remote = "PairingRecord", rename_all = "snake_case")]
enum RecordDef {
    Pending(#[serde(with = "StartDef")] PairingStart),
    Claimed(#[serde(with = "ClaimDef")] PairingClaim),
    Consumed(#[serde(with = "ClaimDef")] PairingClaim),
    Matched(#[serde(with = "ReceiptDef")] PairingReceipt),
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "PairingStart")]
struct StartDef {
    id: [u8; 32],
    #[serde(serialize_with = "serialize_key", deserialize_with = "deserialize_key")]
    target: PublicKey,
    #[serde(with = "ClassDef")]
    class: Class,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Class", rename_all = "snake_case")]
enum ClassDef {
    Phone,
    App,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "PairingClaim")]
struct ClaimDef {
    #[serde(with = "StartDef")]
    start: PairingStart,
    #[serde(with = "BindingDef")]
    binding: Binding,
    handshake_hash: Hash,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Binding")]
struct BindingDef {
    #[serde(with = "WindowDef")]
    window: Window,
    #[serde(with = "ClassDef")]
    class: Class,
    confirmer_key: [u8; 32],
    #[serde(
        serialize_with = "serialize_name",
        deserialize_with = "deserialize_name"
    )]
    confirmer_name: ConfirmerName,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Window")]
struct WindowDef {
    id: WindowId,
    generation: NonZeroU64,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "PairingReceipt")]
struct ReceiptDef {
    #[serde(with = "StartDef")]
    start: PairingStart,
    #[serde(with = "AttemptDef")]
    attempt: Attempt,
    #[serde(
        serialize_with = "serialize_time",
        deserialize_with = "deserialize_time"
    )]
    matched_at: SystemTime,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Attempt")]
struct AttemptDef {
    #[serde(with = "WindowDef")]
    window: Window,
    transcript_hash: Hash,
}

fn serialize_key<S: Serializer>(
    key: &PublicKey,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(&key.to_hex())
}

fn deserialize_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<PublicKey, D::Error> {
    PublicKey::from_hex(&String::deserialize(deserializer)?).map_err(D::Error::custom)
}

fn serialize_name<S: Serializer>(
    name: &ConfirmerName,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(name.as_str())
}

fn deserialize_name<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<ConfirmerName, D::Error> {
    ConfirmerName::new(String::deserialize(deserializer)?).map_err(D::Error::custom)
}

fn serialize_time<S: Serializer>(
    time: &SystemTime,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => (false, duration),
        Err(error) => (true, error.duration()),
    }
    .serialize(serializer)
}

fn deserialize_time<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<SystemTime, D::Error> {
    let (before_epoch, duration) = <(bool, Duration)>::deserialize(deserializer)?;
    if before_epoch {
        UNIX_EPOCH.checked_sub(duration)
    } else {
        UNIX_EPOCH.checked_add(duration)
    }
    .ok_or_else(|| D::Error::custom("pairing match time is out of range"))
}

/// The bytes a record is saved as, for a test that writes an older
/// database's row by hand.
#[cfg(test)]
pub(crate) fn stored_bytes(record: PairingRecord) -> Vec<u8> {
    serde_json::to_vec(&StoredPairing(record)).unwrap()
}

/// The computer a saved record names, read from its stored bytes. The
/// version 5 migration keys the record saved before it by this computer.
pub(crate) fn record_peer(bytes: &[u8]) -> Result<PublicKey> {
    serde_json::from_slice::<StoredPairing>(bytes)
        .map(|stored| stored.0.start().target)
        .map_err(backend)
}

fn read_record(conn: &Connection, peer: PublicKey) -> Result<Option<PairingRecord>> {
    let bytes: Option<Vec<u8>> = conn
        .query_row(
            "SELECT record FROM pairing WHERE peer = ?1",
            [peer.to_hex()],
            |row| row.get(0),
        )
        .optional()
        .map_err(backend)?;
    bytes
        .map(|bytes| {
            serde_json::from_slice::<StoredPairing>(&bytes)
                .map(|stored| stored.0)
                .map_err(backend)
        })
        .transpose()
}

fn write_record(tx: &Transaction<'_>, record: PairingRecord) -> Result<()> {
    let peer = record.start().target.to_hex();
    let bytes = serde_json::to_vec(&StoredPairing(record)).map_err(backend)?;
    tx.execute(
        "INSERT INTO pairing VALUES (?1, ?2) ON CONFLICT (peer) DO UPDATE SET record = excluded.record",
        params![peer, bytes],
    )
    .map_err(backend)?;
    Ok(())
}

fn remove_record(tx: &Transaction<'_>, peer: PublicKey) -> Result<()> {
    tx.execute("DELETE FROM pairing WHERE peer = ?1", [peer.to_hex()])
        .map_err(backend)?;
    Ok(())
}

fn is_pinned(conn: &Connection, peer: PublicKey) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pins WHERE peer = ?1)",
        [peer.to_hex()],
        |row| row.get(0),
    )
    .map_err(backend)
}

impl RemotePairingStore for FedStore {
    fn begin_pairing(&self, start: PairingStart) -> Result<()> {
        self.write(|tx| write_record(tx, PairingRecord::Pending(start)))
    }

    fn begin_batch_pairing(&self, start: PairingStart) -> Result<bool> {
        self.write(|tx| {
            let peer = start.target;
            if is_tombstoned(tx, &peer.to_hex())? {
                return Err(backend("That computer was removed from this app."));
            }
            if is_pinned(tx, peer)?
                || matches!(read_record(tx, peer)?, Some(PairingRecord::Matched(_)))
            {
                return Ok(false);
            }
            write_record(tx, PairingRecord::Pending(start))?;
            Ok(true)
        })
    }

    fn pairing_record(&self, target: PublicKey) -> Result<Option<PairingRecord>> {
        self.read(|conn| read_record(conn, target))
    }

    fn replace_pairing(
        &self,
        expected: &PairingRecord,
        next: Option<PairingRecord>,
    ) -> Result<bool> {
        let peer = expected.start().target;
        self.write(|tx| {
            if read_record(tx, peer)?.as_ref() != Some(expected) {
                return Ok(false);
            }
            if let Some(next) = next {
                // Each computer's record changes only under its own key.
                if next.start().target != peer || is_tombstoned(tx, &peer.to_hex())? {
                    return Ok(false);
                }
                write_record(tx, next)?;
            } else {
                remove_record(tx, peer)?;
            }
            Ok(true)
        })
    }

    fn commit_pairing_grant(&self, expected: &PairingReceipt) -> Result<bool> {
        self.commit_pairing_grant_with_machine_id(expected, None)
    }

    fn commit_pairing_grant_with_machine_id(
        &self,
        expected: &PairingReceipt,
        machine_id: Option<&MachineId>,
    ) -> Result<bool> {
        let target = expected.start.target;
        let granted = self.write(|tx| {
            let peer = target.to_hex();
            if read_record(tx, target)? != Some(PairingRecord::Matched(*expected))
                || !expected.is_unexpired()
                || is_tombstoned(tx, &peer)?
            {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO pins (peer, machine_id) VALUES (?1, ?2)
                 ON CONFLICT (peer) DO UPDATE SET machine_id = excluded.machine_id",
                params![peer, machine_id.map(|id| id.as_slice())],
            )
            .map_err(backend)?;
            remove_record(tx, target)?;
            Ok(true)
        })?;
        if granted {
            self.pairing_granted(target);
        }
        Ok(granted)
    }
}

#[cfg(test)]
mod tests;
