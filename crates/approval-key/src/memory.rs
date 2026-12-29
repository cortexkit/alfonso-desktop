//! Synthetic software keys and injectable failures for tests, not a system key store.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard},
};

use p256::{
    ecdsa::{Signature, SigningKey, signature::Signer as _},
    elliptic_curve::rand_core::OsRng,
};
use rsa::{Pkcs1v15Sign, RsaPrivateKey, pkcs8::EncodePublicKey};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{
    ApprovalPublic, CheckOutcome, DepositPublic, GuardKind, KeyError, KeyForm, KeyKind, KeyStore,
    Slot,
    store::{Check, Record, Signatures, SlotId, SystemCalls},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Failure {
    FindUnavailable,
    FindBackend,
    StoreWrite,
    StoreRollback,
    PartialDelete,
    WrongKeySignature,
}

/// A storage instance that can be reopened without changing its saved records.
#[derive(Clone, Default)]
pub struct MemoryStore {
    state: Arc<Mutex<State>>,
}

impl MemoryStore {
    /// The form and guard passed here apply only to newly created approval keys.
    pub fn open(&self, form: KeyForm, guard: GuardKind) -> KeyStore {
        KeyStore {
            calls: Arc::new(MemoryCalls {
                store: self.clone(),
                form,
                guard,
            }),
        }
    }

    /// Inject a one-use failure in the named operation for this slot and key kind.
    pub fn fail_next(&self, slot: &Slot, kind: KeyKind, failure: Failure) -> Result<(), KeyError> {
        self.lock()?
            .failures
            .insert((SlotId::new(slot, kind), failure));
        Ok(())
    }

    /// Stand for a computer that has no key store at all, or has one again.
    /// Keys saved before are kept for when it does.
    pub fn have_no_store(&self, none: bool) -> Result<(), KeyError> {
        self.lock()?.no_store = none;
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, KeyError> {
        self.state.lock().map_err(|_| KeyError::Backend)
    }
}

#[derive(Default)]
struct State {
    entries: BTreeMap<SlotId, Entry>,
    failures: BTreeSet<(SlotId, Failure)>,
    no_store: bool,
    #[cfg(test)]
    before_public_write: Option<Box<dyn FnOnce() + Send>>,
}

impl State {
    fn take_failure(&mut self, slot: &SlotId, failure: Failure) -> bool {
        self.failures.remove(&(slot.clone(), failure))
    }
}

struct Entry {
    record: Option<Record>,
    private: Option<Private>,
}

enum Private {
    P256(SigningKey),
    Rsa(Box<RsaPrivateKey>),
    Deposit(StaticSecret),
}

impl Private {
    fn make_approval(form: KeyForm) -> Result<Self, KeyError> {
        match form {
            KeyForm::P256 => Ok(Self::P256(SigningKey::random(&mut OsRng))),
            KeyForm::Rsa2048 => RsaPrivateKey::new(&mut OsRng, 2048)
                .map(|key| Self::Rsa(Box::new(key)))
                .map_err(|_| KeyError::Backend),
        }
    }

    fn approval_public(&self) -> Result<ApprovalPublic, KeyError> {
        match self {
            Self::P256(key) => ApprovalPublic::from_sec1(
                key.verifying_key()
                    .to_encoded_point(false)
                    .as_bytes()
                    .try_into()
                    .map_err(|_| KeyError::Backend)?,
            ),
            Self::Rsa(key) => ApprovalPublic::from_spki(
                key.to_public_key()
                    .to_public_key_der()
                    .map_err(|_| KeyError::Backend)?
                    .as_bytes()
                    .to_vec(),
            ),
            Self::Deposit(_) => Err(KeyError::Backend),
        }
    }

    fn record(&self, guard: GuardKind) -> Result<Record, KeyError> {
        match self {
            Self::Deposit(key) => Ok(Record::Deposit(DepositPublic::new(
                PublicKey::from(key).to_bytes(),
            ))),
            _ => Ok(Record::Approval {
                public: self.approval_public()?,
                guard,
            }),
        }
    }

    fn sign_bytes(&self, bytes: &[u8]) -> Result<Vec<u8>, KeyError> {
        match self {
            Self::P256(key) => {
                let signature: Signature = key.try_sign(bytes).map_err(|_| KeyError::Backend)?;
                Ok(signature.to_der().as_bytes().to_vec())
            }
            Self::Rsa(key) => key
                .sign_with_rng(
                    &mut OsRng,
                    Pkcs1v15Sign::new::<Sha256>(),
                    &Sha256::digest(bytes),
                )
                .map_err(|_| KeyError::Backend),
            Self::Deposit(_) => Err(KeyError::Backend),
        }
    }
}

struct MemoryCalls {
    store: MemoryStore,
    form: KeyForm,
    guard: GuardKind,
}

impl SystemCalls for MemoryCalls {
    fn find(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let mut state = self.store.lock()?;
        if state.no_store {
            return Err(KeyError::NoStore);
        }
        if state.take_failure(slot, Failure::FindUnavailable) {
            return Err(KeyError::StoreUnavailable);
        }
        if state.take_failure(slot, Failure::FindBackend) {
            return Err(KeyError::Backend);
        }
        match state.entries.get(slot) {
            None => Err(KeyError::Gone(slot.kind)),
            Some(Entry {
                record: Some(record),
                private: Some(_),
            }) => Ok(record.clone()),
            Some(_) => Err(KeyError::HalfMade(slot.kind)),
        }
    }

    fn create(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let private = match slot.kind {
            KeyKind::Approval => Private::make_approval(self.form)?,
            KeyKind::Deposit => Private::Deposit(StaticSecret::random_from_rng(OsRng)),
        };
        let record = private.record(self.guard)?;
        let mut state = self.store.lock()?;
        let std::collections::btree_map::Entry::Vacant(entry) = state.entries.entry(slot.clone())
        else {
            return Err(KeyError::Backend);
        };
        entry.insert(Entry {
            record: None,
            private: Some(private),
        });
        #[cfg(test)]
        if let Some(before_write) = state.before_public_write.take() {
            drop(state);
            before_write();
            state = self.store.lock()?;
        }
        let rollback_fails = state.take_failure(slot, Failure::StoreRollback);
        if state.take_failure(slot, Failure::StoreWrite) || rollback_fails {
            if !rollback_fails {
                state.entries.remove(slot);
            }
            return Err(KeyError::Backend);
        }
        state.entries.get_mut(slot).ok_or(KeyError::Backend)?.record = Some(record.clone());
        Ok(record)
    }

    fn delete(&self, slot: &SlotId) -> Result<(), KeyError> {
        let mut state = self.store.lock()?;
        if state.take_failure(slot, Failure::PartialDelete)
            && let Some(entry) = state.entries.get_mut(slot)
            && entry.record.is_some()
        {
            entry.private = None;
            return Err(KeyError::Backend);
        }
        state.entries.remove(slot);
        Ok(())
    }

    fn sign_checked(
        &self,
        slot: &SlotId,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: &[&[u8]],
        reason: &str,
        check: Check<'_>,
    ) -> Result<Signatures, KeyError> {
        match check(reason) {
            CheckOutcome::Approved => (),
            CheckOutcome::Unavailable => return Err(KeyError::CheckUnavailable),
            CheckOutcome::CancelledOrDeclined => return Err(KeyError::CancelledOrDeclined),
        }
        let mut state = self.store.lock()?;
        let wrong_key = state.take_failure(slot, Failure::WrongKeySignature);
        let entry = state.entries.get(slot).ok_or(KeyError::Gone(slot.kind))?;
        let (Some(Record::Approval { public, guard }), Some(private)) =
            (&entry.record, &entry.private)
        else {
            return Err(KeyError::HalfMade(slot.kind));
        };
        if public != expected || &private.approval_public()? != expected {
            return Err(KeyError::Backend);
        }
        if wrong_key {
            let wrong = Private::make_approval(public.form())?;
            return Ok((wrong.sign_bytes(bytes)?, vec![None; also.len()]));
        }
        // As the system it stands for: Windows Hello asks for each one.
        let covers = *guard != GuardKind::WindowsHello;
        let others = also
            .iter()
            .map(|text| covers.then(|| private.sign_bytes(text).ok()).flatten())
            .collect();
        Ok((private.sign_bytes(bytes)?, others))
    }
}

#[cfg(test)]
mod tests;
