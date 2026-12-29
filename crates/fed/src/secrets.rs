use std::sync::{Arc, Mutex, MutexGuard};

use cortexkit_fed_client::{
    CredentialStore, credential_pin_digest,
    enrollment::{EnrollmentStore, enrollment_account},
};
use fed_core::rdv::AccountSigningKeyPin;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    FedStore,
    key_store::KeyItem,
    store::{RecoveryItem, Result, backend},
};

pub(crate) const TOKEN: &str = "device-token";
pub(crate) const PENDING: &str = "pending-enrollment";
pub(crate) const TRANSITION: &str = "enrollment-transition";
const BINDING_ERROR: &str = "The saved device credential does not match the saved account.";

type AccountPin = (String, AccountSigningKeyPin);

/// System key store custody for account enrollment and the device credential.
pub struct Secrets {
    store: Arc<FedStore>,
    token: Arc<KeyItem>,
    pending: Arc<KeyItem>,
    transition: Arc<KeyItem>,
    renewal: Mutex<Option<PendingRenewal>>,
    enrollment_changes: watch::Sender<()>,
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct CustodyItems {
    pub(crate) device_key: Arc<KeyItem>,
    pub(crate) token: Arc<KeyItem>,
    pub(crate) pending: Arc<KeyItem>,
    pub(crate) transition: Arc<KeyItem>,
    pub(crate) leave_marker: Arc<KeyItem>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TokenRecord {
    device_token: Zeroizing<String>,
    pin_digest: Option<String>,
    // Even a sign-in that returns the same bearer supersedes a queued renewal.
    write_id: Option<String>,
}

struct PendingRenewal {
    previous: TokenRecord,
    replacement: TokenRecord,
}

impl TokenRecord {
    fn bound(device_token: Zeroizing<String>, (account, pin): &AccountPin) -> Self {
        Self {
            device_token,
            pin_digest: Some(credential_pin_digest(account, pin)),
            write_id: Some(Uuid::new_v4().to_string()),
        }
    }

    fn same_write(&self, other: &Self) -> bool {
        self.write_id == other.write_id
            && self.pin_digest == other.pin_digest
            && self.device_token.as_str() == other.device_token.as_str()
    }

    fn check_binding(&self, account: Option<&AccountPin>) -> Result<()> {
        if !self.binding_matches(account) {
            return Err(backend(BINDING_ERROR));
        }
        Ok(())
    }

    fn binding_matches(&self, account: Option<&AccountPin>) -> bool {
        self.pin_digest.as_ref().is_none_or(|digest| {
            account.is_some_and(|(id, pin)| *digest == credential_pin_digest(id, pin))
        })
    }
}

impl Secrets {
    /// Open the system key store entries for this desktop's account.
    pub fn new(store: Arc<FedStore>) -> Result<Self> {
        Ok(Self::with_items(
            store,
            Arc::new(KeyItem::new(TOKEN).map_err(backend)?),
            Arc::new(KeyItem::new(PENDING).map_err(backend)?),
            Arc::new(KeyItem::new(TRANSITION).map_err(backend)?),
        ))
    }

    fn with_items(
        store: Arc<FedStore>,
        token: Arc<KeyItem>,
        pending: Arc<KeyItem>,
        transition: Arc<KeyItem>,
    ) -> Self {
        Self {
            store,
            token,
            pending,
            transition,
            renewal: Mutex::new(None),
            enrollment_changes: watch::Sender::new(()),
        }
    }

    /// Build `Secrets` from the supplied key-store items and return the device-key item and leave marker.
    #[cfg(test)]
    pub(crate) fn with_custody(
        store: Arc<FedStore>,
        factory: impl FnOnce() -> Result<CustodyItems>,
    ) -> Result<(Self, Arc<KeyItem>, Arc<KeyItem>)> {
        let CustodyItems {
            device_key,
            token,
            pending,
            transition,
            leave_marker,
        } = factory()?;
        Ok((
            Self::with_items(store, token, pending, transition),
            device_key,
            leave_marker,
        ))
    }

    /// Check the saved credential without returning its bearer token.
    /// `Ok(None)` means absent; `Ok(Some(true))` means bound; `Ok(Some(false))`
    /// means the pin is missing or does not match; `Err` means a read failed.
    pub(crate) fn credential_binding(&self) -> Result<Option<bool>> {
        // Take the SQLite writer lock without modifying the database, so even
        // sign-in through a different connection cannot split the pin and token reads.
        self.store.write(|tx| {
            let account = account_pin(tx)?;
            Ok(self
                .read_token()?
                .map(|token| account.is_some() && token.binding_matches(account.as_ref())))
        })
    }

    pub(crate) fn control_credential(
        &self,
    ) -> Result<Option<cortexkit_fed_client::control::ControlCredential>> {
        self.store.write(|tx| {
            let account = account_pin(tx)?;
            let Some(token) = self.read_token()? else {
                // A saved pin means a bearer is missing, not that the device never joined.
                if account.is_some() || self.renewal_blocked()? {
                    return Err(backend("No device credential has been saved."));
                }
                return Ok(None);
            };
            let account = account.ok_or_else(|| backend(BINDING_ERROR))?;
            token.check_binding(Some(&account))?;
            // The control session uses the account in the device token, and
            // the device list uses the account stored with the signing pin.
            if token_account(&token.device_token)? != account.0 {
                return Err(backend(BINDING_ERROR));
            }
            Ok(Some(cortexkit_fed_client::control::ControlCredential {
                device_token: token.device_token.to_string(),
                account_signing_key: account.1,
            }))
        })
    }

    pub(crate) fn subscribe_enrollment(&self) -> watch::Receiver<()> {
        self.enrollment_changes.subscribe()
    }

    pub(crate) fn delete_credential(&self) -> Result<()> {
        let mut pending = self.renewal_lock()?;
        // A queued renewal must not revive the credential after an incomplete leave.
        *pending = None;
        delete_account_item(&self.store, RecoveryItem::Token, &self.token)
    }

    fn renewal_lock(&self) -> Result<MutexGuard<'_, Option<PendingRenewal>>> {
        self.renewal
            .lock()
            .map_err(|_| backend("The device credential lock failed."))
    }

    fn read_token(&self) -> Result<Option<TokenRecord>> {
        self.token
            .read()
            .map_err(backend)?
            .map(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|_| backend("The saved device credential is invalid."))
            })
            .transpose()
    }

    fn write_token(&self, record: &TokenRecord) -> Result<()> {
        let mut bytes = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *bytes, record)
            .map_err(|_| backend("The device credential could not be encoded."))?;
        self.token.write(&bytes).map_err(backend)
    }

    fn write_enrollment_item(
        &self,
        recovery: RecoveryItem,
        item: &KeyItem,
        bytes: &[u8],
    ) -> Result<()> {
        self.store.set_account_recovery(recovery, true)?;
        item.write(bytes).map_err(backend)
    }

    fn finish_renewal(&self, pending: &mut Option<PendingRenewal>) -> Result<()> {
        let Some(renewal) = pending.as_ref() else {
            return Ok(());
        };
        self.store.write(|tx| {
            let account = account_pin(tx)?;
            if let Some(current) = self.read_token()?
                && current.same_write(&renewal.previous)
                && renewal.replacement.check_binding(account.as_ref()).is_ok()
            {
                self.write_token(&renewal.replacement)?;
            }
            // A different record means the write already landed or a sign-in won.
            Ok(())
        })?;
        *pending = None;
        Ok(())
    }
}

pub(crate) fn delete_account_item(
    store: &FedStore,
    recovery: RecoveryItem,
    item: &KeyItem,
) -> Result<()> {
    item.delete().map_err(backend)?;
    store.set_account_recovery(recovery, false)
}

/// The id of the account whose sign-in is saved here, if there is one.
pub(crate) fn saved_account(store: &FedStore) -> Result<Option<String>> {
    Ok(store.read(account_pin)?.map(|(account, _)| account))
}

fn account_pin(conn: &Connection) -> Result<Option<AccountPin>> {
    conn.query_row(
        "SELECT account, key_id, public_key FROM account_pin WHERE singleton = 1",
        [],
        |row| {
            Ok((
                row.get(0)?,
                AccountSigningKeyPin {
                    key_id: row.get(1)?,
                    ed25519_pubkey_hex: row.get(2)?,
                },
            ))
        },
    )
    .optional()
    .map_err(backend)
}

pub(crate) fn token_account(token: &str) -> Result<String> {
    enrollment_account(token).map_err(|_| backend("The device credential has no readable account."))
}

impl CredentialStore for Secrets {
    fn renewal_blocked(&self) -> Result<bool> {
        // Let a pending enrollment finish before renewing the current credential.
        Ok(self.pending.read().map_err(backend)?.is_some())
    }

    fn renewal_token(&self) -> Result<String> {
        // Serialize reads with sign-in even across distinct handles to the same database.
        self.store.write(|tx| {
            let account = account_pin(tx)?;
            let token = self
                .read_token()?
                .ok_or_else(|| backend("No device credential has been saved."))?;
            token.check_binding(account.as_ref())?;
            Ok(token.device_token.to_string())
        })
    }

    fn account_pin(&self) -> Result<Option<AccountPin>> {
        // Enrollment recovery still needs the last saved pin if sign-in was
        // interrupted between saving the bearer and committing the account pin.
        self.store.read(account_pin)
    }

    fn publish_sign_in(&self, token: String, pin: AccountSigningKeyPin) -> Result<()> {
        let token = Zeroizing::new(token);
        let account = (token_account(&token)?, pin);
        let record = TokenRecord::bound(token, &account);
        let mut pending = self.renewal_lock()?;
        // Commit the recovery evidence before the token write. The pin transaction
        // below may roll back after the token has already reached the key store.
        self.store.set_account_recovery(RecoveryItem::Token, true)?;
        self.store.write(|tx| {
            // A crash before the SQLite commit leaves a detectable mismatch, not
            // a bearer accepted with the previous account or signing key.
            self.write_token(&record)?;
            tx.execute(
                "INSERT INTO account_pin (singleton, account, key_id, public_key) VALUES (1, ?1, ?2, ?3)
                 ON CONFLICT (singleton) DO UPDATE SET account = excluded.account,
                     key_id = excluded.key_id, public_key = excluded.public_key",
                params![account.0, account.1.key_id, account.1.ed25519_pubkey_hex],
            ).map_err(backend)?;
            Ok(())
        })?;
        // A sign-in that failed leaves a renewal that still has to be saved.
        *pending = None;
        self.enrollment_changes.send_replace(());
        Ok(())
    }

    fn renew(&self, expected: &str, replacement: String) -> Result<bool> {
        let replacement = Zeroizing::new(replacement);
        let mut pending = self.renewal_lock()?;
        self.finish_renewal(&mut pending)?;
        let replaced = self.store.write(|tx| {
            let account = account_pin(tx)?;
            let Some(previous) = self.read_token()? else {
                return Ok(false);
            };
            previous.check_binding(account.as_ref())?;
            if previous.device_token.as_str() != expected {
                return Ok(false);
            }
            let account = account.as_ref().ok_or_else(|| backend(BINDING_ERROR))?;
            if token_account(&replacement)? != account.0 {
                return Err(backend(BINDING_ERROR));
            }
            let renewal = pending.insert(PendingRenewal {
                previous,
                replacement: TokenRecord::bound(replacement, account),
            });
            self.write_token(&renewal.replacement)?;
            Ok(true)
        })?;
        *pending = None;
        Ok(replaced)
    }

    fn persist_renewal(&self) -> Result<()> {
        let mut pending = self.renewal_lock()?;
        self.finish_renewal(&mut pending)
    }
}

impl EnrollmentStore for Secrets {
    fn read_pending(&self) -> Result<Option<Vec<u8>>> {
        Ok(self
            .pending
            .read()
            .map_err(backend)?
            .map(|bytes| bytes.to_vec()))
    }

    fn write_pending(&self, bytes: &[u8]) -> Result<()> {
        self.write_enrollment_item(RecoveryItem::Pending, &self.pending, bytes)?;
        self.enrollment_changes.send_replace(());
        Ok(())
    }

    fn delete_pending(&self) -> Result<()> {
        delete_account_item(&self.store, RecoveryItem::Pending, &self.pending)
    }

    fn read_transition(&self) -> Result<Option<Vec<u8>>> {
        Ok(self
            .transition
            .read()
            .map_err(backend)?
            .map(|bytes| bytes.to_vec()))
    }

    fn write_transition(&self, bytes: &[u8]) -> Result<()> {
        self.write_enrollment_item(RecoveryItem::Transition, &self.transition, bytes)
    }

    fn delete_transition(&self) -> Result<()> {
        delete_account_item(&self.store, RecoveryItem::Transition, &self.transition)
    }

    fn mark_enrollment_submission(&self, public_hex: &str) -> Result<()> {
        self.store.write(|tx| {
            tx.execute(
                "INSERT INTO enrollment_submissions (public_hex) VALUES (?1) ON CONFLICT DO NOTHING",
                [public_hex],
            )
            .map_err(backend)?;
            Ok(())
        })
    }

    fn clear_enrollment_submission(&self, public_hex: &str) -> Result<()> {
        self.store.write(|tx| {
            tx.execute(
                "DELETE FROM enrollment_submissions WHERE public_hex = ?1",
                [public_hex],
            )
            .map_err(backend)?;
            Ok(())
        })
    }

    fn uncertain_enrollment_keys(&self) -> Result<Vec<String>> {
        self.store.read(|conn| {
            let mut statement = conn
                .prepare("SELECT public_hex FROM enrollment_submissions ORDER BY public_hex")
                .map_err(backend)?;
            let keys = statement.query_map([], |row| row.get(0)).map_err(backend)?;
            keys.map(|key| key.map_err(backend)).collect()
        })
    }
}

#[cfg(test)]
mod tests;
