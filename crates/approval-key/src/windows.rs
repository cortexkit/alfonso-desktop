//! Windows Hello approval keys and Credential Manager deposit keys.

use std::sync::Arc;

use p256::elliptic_curve::rand_core::OsRng;
use sha2::{Digest, Sha256};
use windows::UI::WindowId;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{
    ApprovalPublic, DepositPublic, GuardKind, KeyError, KeyKind, KeyStore, Slot,
    store::{Check, Record, Signatures, SlotId, SystemCalls},
};

mod native;
#[cfg(test)]
mod tests;

/// Use the caller's live window for Windows Hello prompts. Keep the window alive
/// until any approval operation finishes and run those synchronous operations off its UI thread.
pub fn open(window: WindowId) -> KeyStore {
    open_with_creation_hook(window, || {})
}

fn open_with_creation_hook(window: WindowId, before_create: fn()) -> KeyStore {
    KeyStore {
        calls: Arc::new(WindowsStore {
            system: native::Windows { before_create },
            window,
        }),
    }
}

/// [`open`] for a native window handle (`HWND`): a desktop app's
/// `WindowId` carries the handle's value.
pub fn open_for_window_handle(hwnd: usize) -> KeyStore {
    open(WindowId { Value: hwnd as u64 })
}

/// Like [`open_for_window_handle`], with a hook immediately before Windows
/// Hello is asked to create a key, not when reading an existing key.
pub fn open_for_window_handle_with_creation_hook(hwnd: usize, before_create: fn()) -> KeyStore {
    open_with_creation_hook(WindowId { Value: hwnd as u64 }, before_create)
}

trait System: Send + Sync {
    /// Whether the person has set up Windows Hello, without which Windows
    /// keeps no key for approvals.
    fn hello_is_set_up(&self) -> Result<bool, KeyError>;
    fn find_approval(&self, name: &str) -> Result<ApprovalPublic, KeyError>;
    fn create_approval(&self, name: &str, window: WindowId) -> Result<ApprovalPublic, KeyError>;
    fn delete_approval(&self, name: &str) -> Result<(), KeyError>;
    fn sign(
        &self,
        name: &str,
        window: WindowId,
        public: &ApprovalPublic,
        bytes: &[u8],
    ) -> Result<Vec<u8>, KeyError>;

    fn read_deposit_record(&self, slot: &str) -> Result<Option<Vec<u8>>, KeyError>;
    fn write_deposit_record(&self, slot: &str, bytes: &[u8]) -> Result<(), KeyError>;
    fn write_deposit_secret(&self, name: &str, bytes: &[u8; 32]) -> Result<(), KeyError>;
    fn delete_deposit_secret(&self, name: &str) -> Result<(), KeyError>;
    fn delete_deposit_record(&self, slot: &str) -> Result<(), KeyError>;
}

struct WindowsStore<S> {
    system: S,
    window: WindowId,
}

const STAGED: u8 = 0;
const COMMITTED: u8 = 1;

impl<S: System> WindowsStore<S> {
    /// Windows gives the same answer for a key that isn't there and for a
    /// computer that has no Windows Hello to keep one, so it is asked for
    /// Windows Hello itself before a key counts as gone.
    fn find_approval(&self, name: &str) -> Result<Record, KeyError> {
        match self.system.find_approval(name) {
            Err(KeyError::Gone(KeyKind::Approval)) if !self.system.hello_is_set_up()? => {
                Err(KeyError::NoStore)
            }
            found => found.map(approval_record),
        }
    }

    fn window(&self) -> Result<WindowId, KeyError> {
        (self.window.Value != 0)
            .then_some(self.window)
            .ok_or(KeyError::CheckUnavailable)
    }

    fn read_deposit(&self, slot: &str) -> Result<(u8, DepositPublic), KeyError> {
        let bytes = self
            .system
            .read_deposit_record(slot)?
            .ok_or(KeyError::Gone(KeyKind::Deposit))?;
        let [version, state, rest @ ..] = bytes.as_slice() else {
            return Err(KeyError::Backend);
        };
        if *version != 1 || !matches!(*state, STAGED | COMMITTED) {
            return Err(KeyError::Backend);
        }
        let public = DepositPublic::new(rest.try_into().map_err(|_| KeyError::Backend)?);
        Ok((*state, public))
    }

    fn create_deposit(&self, slot: &str) -> Result<Record, KeyError> {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = DepositPublic::new(PublicKey::from(&secret).to_bytes());
        let name = secret_name(slot, &public);
        // A public marker precedes any private credential so an interrupted make
        // cannot look committed or be overwritten by the next make.
        self.system
            .write_deposit_record(slot, &deposit_record(STAGED, &public))?;
        let saved = self
            .system
            .write_deposit_secret(&name, secret.as_bytes())
            .and_then(|()| {
                self.system
                    .write_deposit_record(slot, &deposit_record(COMMITTED, &public))
            });
        if let Err(failure) = saved {
            self.remove_deposit(slot, &public)?;
            return Err(failure);
        }
        Ok(Record::Deposit(public))
    }

    fn remove_deposit(&self, slot: &str, public: &DepositPublic) -> Result<(), KeyError> {
        self.system
            .delete_deposit_secret(&secret_name(slot, public))?;
        self.system.delete_deposit_record(slot)
    }
}

impl<S: System> SystemCalls for WindowsStore<S> {
    fn find(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let name = slot_name(&slot.namespace);
        match slot.kind {
            KeyKind::Approval => self.find_approval(&name),
            KeyKind::Deposit => match self.read_deposit(&name)? {
                (COMMITTED, public) => Ok(Record::Deposit(public)),
                _ => Err(KeyError::HalfMade(KeyKind::Deposit)),
            },
        }
    }

    fn create(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let name = slot_name(&slot.namespace);
        match slot.kind {
            KeyKind::Approval => self
                .system
                .create_approval(&name, self.window()?)
                .map(approval_record),
            KeyKind::Deposit => self.create_deposit(&name),
        }
    }

    fn delete(&self, slot: &SlotId) -> Result<(), KeyError> {
        let name = slot_name(&slot.namespace);
        match slot.kind {
            KeyKind::Approval => self.system.delete_approval(&name),
            KeyKind::Deposit => match self.read_deposit(&name) {
                Ok((state, public)) => {
                    // A delete interrupted after removing the secret must not
                    // leave a public record that looks ready for use.
                    if state == COMMITTED {
                        self.system
                            .write_deposit_record(&name, &deposit_record(STAGED, &public))?;
                    }
                    self.remove_deposit(&name, &public)
                }
                Err(KeyError::Gone(KeyKind::Deposit)) => Ok(()),
                Err(error) => Err(error),
            },
        }
    }

    fn sign_checked(
        &self,
        slot: &SlotId,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: &[&[u8]],
        _reason: &str,
        _check: Check<'_>,
    ) -> Result<Signatures, KeyError> {
        // Hello supplies its own prompt; the API takes a window and message, not caller text.
        // It asks at every signature, so any further text is left to a question of its own.
        self.system
            .sign(&slot_name(&slot.namespace), self.window()?, expected, bytes)
            .map(|signature| (signature, vec![None; also.len()]))
    }
}

fn approval_record(public: ApprovalPublic) -> Record {
    Record::Approval {
        public,
        guard: GuardKind::WindowsHello,
    }
}

fn deposit_record(state: u8, public: &DepositPublic) -> [u8; 34] {
    let mut record = [0; 34];
    record[0] = 1;
    record[1] = state;
    record[2..].copy_from_slice(public.as_bytes());
    record
}

fn slot_name(slot: &Slot) -> String {
    let mut name = Sha256::new();
    name.update(b"dev.cortexkit.alfonso.approval-key/v1\0");
    for field in [&slot.service, &slot.account] {
        name.update((field.len() as u64).to_be_bytes());
        name.update(field.as_bytes());
    }
    if let Some(group) = &slot.access_group {
        name.update([1]);
        name.update(group.as_bytes());
    }
    hex::encode(name.finalize())
}

fn secret_name(slot: &str, public: &DepositPublic) -> String {
    // Include the public fingerprint so an orphaned secret is not overwritten
    // if another process removes just the public marker and a new key is made.
    format!("{slot}/{}", hex::encode(public.fingerprint()))
}
