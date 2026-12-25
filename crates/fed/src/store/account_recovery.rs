use rusqlite::Transaction;

use super::{FedStore, Result, backend};

/// A kind of account record that may still be in the system key store.
#[derive(Clone, Copy)]
pub(crate) enum RecoveryItem {
    Legacy,
    Token,
    Pending,
    Transition,
    Leave,
}

impl RecoveryItem {
    fn name(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Token => "token",
            Self::Pending => "pending",
            Self::Transition => "transition",
            Self::Leave => "leave",
        }
    }
}

pub(super) fn initialize(tx: &Transaction<'_>, legacy: bool) -> Result<()> {
    tx.execute_batch("CREATE TABLE account_recovery (item TEXT NOT NULL PRIMARY KEY) STRICT;")
        .map_err(backend)?;
    // Older databases did not track work saved only in the system key store.
    if legacy {
        set(tx, RecoveryItem::Legacy, true)?;
    }
    Ok(())
}

impl FedStore {
    pub(crate) fn needs_account_recovery(&self) -> Result<bool> {
        self.read(|conn| {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM account_recovery)",
                [],
                |row| row.get(0),
            )
            .map_err(backend)
        })
    }

    pub(crate) fn set_account_recovery(&self, item: RecoveryItem, present: bool) -> Result<()> {
        self.write(|tx| set(tx, item, present))
    }

    pub(crate) fn reconcile_account_recovery(&self, items: &[(RecoveryItem, bool)]) -> Result<()> {
        self.write(|tx| {
            for &(item, present) in items {
                set(tx, item, present)?;
            }
            set(tx, RecoveryItem::Legacy, false)
        })
    }
}

fn set(tx: &Transaction<'_>, item: RecoveryItem, present: bool) -> Result<()> {
    let sql = if present {
        "INSERT INTO account_recovery (item) VALUES (?1) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM account_recovery WHERE item = ?1"
    };
    tx.execute(sql, [item.name()]).map_err(backend)?;
    Ok(())
}
