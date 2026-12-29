use cortexkit_fed_client::{
    ClientStore, PeerEpoch, SendLogRow, SendLogState, SettlementTransition, StoreIdentity,
    UnrecordedSettlement,
};
use fed_core::{
    cpair::MachineId,
    frame::{CallFrameKind, EffectRef, MAX_CONFIRMED_RANGES},
    identity::PublicKey,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::store::{FedStore, Result, backend, is_tombstoned};

const LOG_COLUMNS: &str =
    "incarnation, seq, peer_incarnation, peer_ledger_epoch, state, kind, body, binary";

/// Holds for a row `settled` of `send_log` if it and every earlier change of its
/// incarnation for the same computer is settled.
const NONE_OPEN_BEFORE: &str = "NOT EXISTS (
    SELECT 1 FROM send_log AS earlier
    WHERE earlier.peer = settled.peer AND earlier.incarnation = settled.incarnation
        AND earlier.seq <= settled.seq AND earlier.state = 'intent')";

fn read_row(row: &Row<'_>) -> rusqlite::Result<SendLogRow> {
    let state = match row.get_ref(4)?.as_str()? {
        "intent" => SendLogState::Unsettled,
        "recorded" => SendLogState::Recorded {
            kind: row.get(5)?,
            body: row.get(6)?,
            binary: row.get(7)?,
        },
        "not_sent" => SendLogState::NotSent,
        "ambiguous" => SendLogState::Ambiguous,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(SendLogRow {
        incarnation: row.get(0)?,
        seq: from_sql_seq(1, row.get(1)?)?,
        peer_incarnation: row.get(2)?,
        peer_ledger_epoch: row.get(3)?,
        state,
    })
}

fn read_effect(row: &Row<'_>) -> rusqlite::Result<EffectRef> {
    Ok(EffectRef {
        incarnation: row.get(0)?,
        seq: from_sql_seq(1, row.get(1)?)?,
    })
}

/// SQLite keeps every integer as a signed 64-bit value, so an effect
/// sequence is bound and read as `i64`, range-checked on the way in and out.
fn to_sql_seq(seq: u64) -> Result<i64> {
    i64::try_from(seq).map_err(backend)
}

fn from_sql_seq(column: usize, value: i64) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}

fn log_row(conn: &Connection, effect: &EffectRef) -> Result<Option<SendLogRow>> {
    let seq = to_sql_seq(effect.seq)?;
    conn.query_row(
        &format!("SELECT {LOG_COLUMNS} FROM send_log WHERE incarnation = ?1 AND seq = ?2"),
        params![effect.incarnation, seq],
        read_row,
    )
    .optional()
    .map_err(backend)
}

impl FedStore {
    fn allocate(&self, sql: &str) -> Result<u64> {
        self.write(|tx| {
            let raw: i64 = tx.query_row(sql, [], |row| row.get(0)).map_err(backend)?;
            u64::try_from(raw).map_err(backend)
        })
    }

    fn settle(
        &self,
        effect: &EffectRef,
        state: &str,
        kind: Option<&str>,
        body: Option<&[u8]>,
        binary: bool,
    ) -> Result<SettlementTransition> {
        self.write(|tx| {
            let seq = to_sql_seq(effect.seq)?;
            let changed = tx
                .execute(
                    "UPDATE send_log SET state = ?3, kind = ?4, body = ?5, binary = ?6
                 WHERE incarnation = ?1 AND seq = ?2 AND state = 'intent'",
                    params![effect.incarnation, seq, state, kind, body, binary],
                )
                .map_err(backend)?;
            if changed == 1 {
                return Ok(SettlementTransition::Applied);
            }
            // A retry acknowledges only the exact terminal already committed.
            let same = match log_row(tx, effect)?.map(|row| row.state) {
                Some(SendLogState::Recorded {
                    kind: saved_kind,
                    body: saved_body,
                    binary: saved_binary,
                }) => {
                    state == "recorded"
                        && saved_kind.as_deref() == kind
                        && saved_body.as_deref() == body
                        && saved_binary == binary
                }
                Some(SendLogState::NotSent) => state == "not_sent",
                Some(SendLogState::Ambiguous) => state == "ambiguous",
                _ => false,
            };
            Ok(if same {
                SettlementTransition::AlreadyTerminal
            } else {
                SettlementTransition::Conflict
            })
        })
    }
}

impl ClientStore for FedStore {
    fn local_identity(&self) -> Result<StoreIdentity> {
        self.read(|conn| {
            conn.query_row(
                "SELECT this_open.incarnation, ledger_epoch FROM local_state, this_open
                 WHERE singleton = 1",
                [],
                |row| {
                    Ok(StoreIdentity {
                        incarnation: row.get(0)?,
                        ledger_epoch: row.get(1)?,
                    })
                },
            )
            .map_err(backend)
        })
    }

    fn next_sequence(&self) -> Result<u64> {
        self.allocate(
            "UPDATE local_state SET sequence = sequence + 1 WHERE singleton = 1 RETURNING sequence",
        )
    }

    fn next_catalog_generation(&self) -> Result<u64> {
        self.allocate(
            "UPDATE local_state SET catalog_generation = catalog_generation + 1
                       WHERE singleton = 1 RETURNING catalog_generation",
        )
    }

    fn record_intent(
        &self,
        peer: &PeerEpoch,
        effect: &EffectRef,
        module: &str,
        name: &str,
    ) -> Result<()> {
        self.write(|tx| {
            let seq = to_sql_seq(effect.seq)?;
            tx.execute(
                "INSERT INTO send_log (incarnation, seq, peer, peer_incarnation, peer_ledger_epoch, module, name)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![effect.incarnation, seq, peer.fingerprint, peer.incarnation, peer.ledger_epoch, module, name],
            ).map_err(backend)?;
            Ok(())
        })
    }

    fn effect(&self, effect: &EffectRef) -> Result<Option<SendLogRow>> {
        self.read(|conn| log_row(conn, effect))
    }

    fn unsettled(&self, peer: &str) -> Result<Vec<SendLogRow>> {
        self.read(|conn| {
            let mut statement = conn.prepare(&format!(
                "SELECT {LOG_COLUMNS} FROM send_log WHERE peer = ?1 AND state = 'intent' ORDER BY seq"
            )).map_err(backend)?;
            let rows = statement.query_map([peer], read_row).map_err(backend)?;
            rows.collect::<rusqlite::Result<_>>().map_err(backend)
        })
    }

    fn has_unsettled(&self, peer: &str) -> Result<bool> {
        self.read(|conn| {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM send_log WHERE peer = ?1 AND state = 'intent')",
                [peer],
                |row| row.get(0),
            )
            .map_err(backend)
        })
    }

    fn recorded_sentinel(&self, peer: &str, epoch: &str) -> Result<Option<EffectRef>> {
        self.read(|conn| {
            conn.query_row(
                "SELECT incarnation, seq FROM send_log WHERE peer = ?1 AND peer_ledger_epoch = ?2
             AND state = 'recorded' ORDER BY seq DESC LIMIT 1",
                [peer, epoch],
                read_effect,
            )
            .optional()
            .map_err(backend)
        })
    }

    fn settle_recorded(
        &self,
        effect: &EffectRef,
        kind: CallFrameKind,
        body: &[u8],
        binary: bool,
    ) -> Result<SettlementTransition> {
        self.settle(effect, "recorded", Some(kind.as_str()), Some(body), binary)
    }

    fn settle_without_outcome(
        &self,
        effect: &EffectRef,
        state: UnrecordedSettlement,
    ) -> Result<SettlementTransition> {
        let state = match state {
            UnrecordedSettlement::NotSent => "not_sent",
            UnrecordedSettlement::Ambiguous => "ambiguous",
        };
        self.settle(effect, state, None, None, false)
    }

    fn poison_epoch(&self, peer: &str, epoch: &str, reason: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO epoch_poison VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
                [peer, epoch, reason],
            )
            .map_err(backend)?;
            Ok(())
        })
    }

    fn is_epoch_poisoned(&self, peer: &str, epoch: &str) -> Result<bool> {
        self.read(|conn| {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM epoch_poison WHERE peer = ?1 AND epoch = ?2)",
                [peer, epoch],
                |row| row.get(0),
            )
            .map_err(backend)
        })
    }

    fn settled_watermark(&self, peer: &str) -> Result<Option<EffectRef>> {
        // The client asks this for every change. The `+` keeps SQLite from
        // going through all changes ever sent to the computer: it reads those
        // made since this open instead.
        self.read(|conn| {
            conn.query_row(
                &format!(
                    "SELECT incarnation, seq FROM send_log AS settled
                     WHERE +peer = ?1 AND incarnation = (SELECT incarnation FROM this_open)
                         AND {NONE_OPEN_BEFORE}
                     ORDER BY seq DESC LIMIT 1"
                ),
                [peer],
                read_effect,
            )
            .optional()
            .map_err(backend)
        })
    }

    fn earlier_watermarks(&self, peer: &str) -> Result<Vec<EffectRef>> {
        // The numbers go on over a new incarnation, so the incarnation with the
        // highest one is the newest.
        self.read(|conn| {
            let mut statement = conn
                .prepare(&format!(
                    "SELECT incarnation, max(seq) AS last FROM send_log AS settled
                     WHERE peer = ?1 AND incarnation != (SELECT incarnation FROM this_open)
                         AND {NONE_OPEN_BEFORE}
                     GROUP BY incarnation ORDER BY last DESC LIMIT {MAX_CONFIRMED_RANGES}"
                ))
                .map_err(backend)?;
            let rows = statement.query_map([peer], read_effect).map_err(backend)?;
            rows.collect::<rusqlite::Result<_>>().map_err(backend)
        })
    }

    fn is_pinned(&self, peer: PublicKey) -> Result<bool> {
        self.read(|conn| {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM pins WHERE peer = ?1)",
                [peer.to_hex()],
                |row| row.get(0),
            )
            .map_err(backend)
        })
    }

    fn peer_machine_id(&self, peer: PublicKey) -> Result<Option<MachineId>> {
        self.read(|conn| {
            conn.query_row(
                "SELECT machine_id FROM pins WHERE peer = ?1",
                [peer.to_hex()],
                |row| row.get(0),
            )
            .optional()
            .map(Option::flatten)
            .map_err(backend)
        })
    }

    fn keep_first_machine_id(&self, peer: PublicKey, id: &MachineId) -> Result<()> {
        let changed = self.write(|tx| {
            tx.execute(
                "UPDATE pins SET machine_id = ?2 WHERE peer = ?1 AND machine_id IS NULL",
                params![peer.to_hex(), id.as_slice()],
            )
            .map_err(backend)
        })?;
        if changed != 0 {
            self.paired_computers_changed.send_replace(());
        }
        Ok(())
    }

    fn is_tombstoned(&self, peer: PublicKey) -> Result<bool> {
        self.read(|conn| is_tombstoned(conn, &peer.to_hex()))
    }

    fn pin_peer(&self, _peer: PublicKey) -> Result<()> {
        Err(backend("Peer pins come only from a pairing grant."))
    }
}

#[cfg(test)]
mod tests;
