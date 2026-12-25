use cortexkit_fed_client::control::{RegistryStore, RegistryUpdate, RegistryUpdateView};
use fed_core::{
    identity::PublicKey,
    rdv::{LocalTombstoneRecord, RegistryChange, RegistryRow},
};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::store::{FedStore, Result, backend, end_pairing, is_tombstoned, withdraw_everywhere};

impl RegistryStore for FedStore {
    fn apply_registry(
        &self,
        account_binding: &str,
        _local_key: PublicKey,
        update: RegistryUpdate,
    ) -> Result<()> {
        self.apply_registry_view(account_binding, update.into_view())
    }

    fn registry_row(&self, account_binding: &str, peer: PublicKey) -> Result<Option<RegistryRow>> {
        self.read(|conn| {
            let row: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT row FROM registry WHERE account_binding = ?1 AND peer = ?2
                 AND NOT EXISTS (SELECT 1 FROM removed_computers WHERE peer = ?2)",
                    params![account_binding, peer.to_hex()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(backend)?;
            row.map(|bytes| serde_json::from_slice(&bytes).map_err(backend))
                .transpose()
        })
    }
}

impl FedStore {
    pub(crate) fn registry_rows(&self, account_binding: &str) -> Result<Vec<RegistryRow>> {
        self.read(|conn| {
            let mut statement = conn
                .prepare(
                    "SELECT peer, row FROM registry WHERE account_binding = ?1
                 AND peer NOT IN (SELECT peer FROM removed_computers)
                 ORDER BY peer",
                )
                .map_err(backend)?;
            let mut rows = statement.query([account_binding]).map_err(backend)?;
            let mut decoded = Vec::new();
            while let Some(row) = rows.next().map_err(backend)? {
                let Ok(peer) = row.get::<_, String>(0) else {
                    tracing::warn!("Skipping a device registry row with an unreadable key");
                    continue;
                };
                let body: Option<RegistryRow> = row
                    .get::<_, Vec<u8>>(1)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                if let Some(body) = body.filter(|body| {
                    PublicKey::from_hex(&body.x25519_pubkey_hex)
                        .is_ok_and(|key| key.to_hex() == peer)
                }) {
                    decoded.push(body);
                } else {
                    tracing::warn!(%peer, "Skipping an unreadable device registry row");
                }
            }
            Ok(decoded)
        })
    }

    fn apply_registry_view(&self, account_binding: &str, update: RegistryUpdateView) -> Result<()> {
        self.write(|tx| match update {
            // The control connection sequences updates within each session. Its
            // next verified snapshot can start at a new sequence and replaces our view.
            RegistryUpdateView::Snapshot { rows, retained, .. } => {
                let mut keys = tx
                    .prepare("SELECT peer FROM registry WHERE account_binding = ?1")
                    .map_err(backend)?;
                let existing = keys
                    .query_map([account_binding], |row| row.get::<_, String>(0))
                    .map_err(backend)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(backend)?;
                for peer in existing {
                    let key = PublicKey::from_hex(&peer).map_err(backend)?;
                    if !retained.contains(&key) {
                        withdraw_row(tx, account_binding, &peer)?;
                    }
                }
                for row in rows {
                    count_for(tx, account_binding, &peer_of(&row.x25519_pubkey_hex)?)?;
                    number_old_removal(tx, &row)?;
                    write_row(tx, account_binding, &row)?;
                }
                Ok(())
            }
            RegistryUpdateView::Delta {
                change: RegistryChange::Removed,
                row,
                ..
            } => {
                let key = PublicKey::from_hex(&row.x25519_pubkey_hex).map_err(backend)?;
                // A withdrawal removes routing information, not pairing trust.
                withdraw_row(tx, account_binding, &key.to_hex())
            }
            RegistryUpdateView::Delta { row, .. } => write_row(tx, account_binding, &row),
            RegistryUpdateView::Tombstone(record) => remove_computer(tx, account_binding, &record),
        })
    }
}

fn withdraw_row(tx: &Transaction<'_>, account_binding: &str, peer: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM registry WHERE account_binding = ?1 AND peer = ?2",
        [account_binding, peer],
    )
    .map_err(backend)?;
    Ok(())
}

fn peer_of(key: &str) -> Result<String> {
    Ok(PublicKey::from_hex(key).map_err(backend)?.to_hex())
}

/// This account names the computer `peer` now. Its service counted that
/// computer's removals and enrollments itself, from 1, so what another account
/// counted for it is forgotten before anything is compared. A removal without a
/// `supersession_generation` is final in every account and stays. A pairing
/// that the old account ended doesn't come back.
fn count_for(tx: &Transaction<'_>, account_binding: &str, peer: &str) -> Result<()> {
    let is_another = tx
        .execute(
            "INSERT INTO counted_by (peer, account_binding) VALUES (?1, ?2)
             ON CONFLICT (peer) DO UPDATE SET account_binding = excluded.account_binding
                 WHERE account_binding <> excluded.account_binding",
            [peer, account_binding],
        )
        .map_err(backend)?
        == 1;
    if is_another {
        for forget in [
            "DELETE FROM tombstones WHERE peer = ?1 AND supersession_generation IS NOT NULL",
            "DELETE FROM reenrollments WHERE peer = ?1",
        ] {
            tx.execute(forget, [peer]).map_err(backend)?;
        }
    }
    Ok(())
}

/// The number of an enrollment that followed a removal, or `None` for a row
/// that doesn't end one.
fn reenrollment(row: &RegistryRow) -> Result<Option<u64>> {
    row.supersession_generation
        .as_ref()
        .filter(|_| row.reenrolled_after_tombstone)
        .map(|number| number.parse_u64().map_err(backend))
        .transpose()
}

/// Give a removal that an earlier version saved without its numbers the number
/// just below this enrollment's, so that the computer counts as joined again
/// and can be paired. The removal's own number is lost: the service deletes a
/// removal once a device has acknowledged it.
///
/// Call this only for a row of a snapshot, which lists the computers that are
/// in the account now. A single change could be an old one that arrives late.
fn number_old_removal(tx: &Transaction<'_>, row: &RegistryRow) -> Result<()> {
    if let Some(before) = reenrollment(row)?.and_then(|number| number.checked_sub(1)) {
        tx.execute(
            "UPDATE tombstones SET supersession_generation = ?2
             WHERE peer = ?1 AND generation IS NULL AND supersession_generation IS NULL",
            params![peer_of(&row.x25519_pubkey_hex)?, before.to_be_bytes()],
        )
        .map_err(backend)?;
    }
    Ok(())
}

fn write_row(tx: &Transaction<'_>, account_binding: &str, row: &RegistryRow) -> Result<()> {
    let peer = peer_of(&row.x25519_pubkey_hex)?;
    count_for(tx, account_binding, &peer)?;
    if let Some(number) = reenrollment(row)? {
        // Kept without a removal too: an older removal can still be on its way.
        tx.execute(
            "INSERT INTO reenrollments (peer, supersession_generation) VALUES (?1, ?2)
             ON CONFLICT (peer) DO UPDATE
                 SET supersession_generation = excluded.supersession_generation
                 WHERE excluded.supersession_generation > supersession_generation",
            params![peer, number.to_be_bytes()],
        )
        .map_err(backend)?;
    }
    if !is_tombstoned(tx, &peer)? {
        let body = serde_json::to_vec(row).map_err(backend)?;
        tx.execute(
            "INSERT INTO registry (account_binding, peer, row) VALUES (?1, ?2, ?3)
             ON CONFLICT (account_binding, peer) DO UPDATE SET row = excluded.row",
            params![account_binding, peer, body],
        )
        .map_err(backend)?;
    }
    Ok(())
}

/// Save a removal by the account and end the pairing with that computer. The
/// computer stays listed if a newer enrollment of it is already known.
fn remove_computer(
    tx: &Transaction<'_>,
    account_binding: &str,
    record: &LocalTombstoneRecord,
) -> Result<()> {
    let peer = peer_of(&record.x25519_pubkey_hex)?;
    count_for(tx, account_binding, &peer)?;
    let generation = record.generation.parse_u64().map_err(backend)?;
    let number = record
        .supersession_generation
        .as_ref()
        .map(|number| number.parse_u64().map_err(backend))
        .transpose()?
        .map(u64::to_be_bytes);
    // A removal saved before its numbers were kept can't be recognized by its
    // generation. Once a newer enrollment has ended it, it stands for every
    // removal up to its number: the pairing from before them has ended, and one
    // made since is with the newer enrollment.
    let known_as_old: bool = tx
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM tombstones
             WHERE peer = ?1 AND generation IS NULL AND supersession_generation >= ?2)",
            params![peer, number],
            |row| row.get(0),
        )
        .map_err(backend)?;
    let new = tx
        .execute(
            "INSERT INTO tombstones (peer, generation, supersession_generation)
             VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![peer, generation.to_be_bytes(), number],
        )
        .map_err(backend)?
        == 1;
    // The service repeats a removal until it is acknowledged. The person may
    // have paired again since the first time.
    if !new || known_as_old {
        return Ok(());
    }
    end_pairing(tx, &peer)?;
    if is_tombstoned(tx, &peer)? {
        withdraw_everywhere(tx, &peer)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
