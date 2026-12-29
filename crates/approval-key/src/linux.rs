//! Software keys kept in the user's Secret Service.

use std::sync::Arc;

use p256::{
    ecdsa::{Signature, SigningKey, signature::Signer as _},
    elliptic_curve::rand_core::OsRng,
};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::{
    ApprovalPublic, CheckOutcome, DepositPublic, GuardKind, KeyError, KeyKind, KeyStore, Slot,
    store::{Check, Record, Signatures, SlotId, SystemCalls, with_slot},
};

mod native;
#[cfg(test)]
mod tests;

/// Presence as reported by Secret Service, including items in locked collections.
/// This says nothing about whether an item's contents can be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotState {
    Gone,
    Found,
    HalfMade,
}

/// Use Secret Service for keys. Opening does not contact the store until an operation needs it.
/// The caller's approval check prevents accidental approval, not use by other
/// programs running as this user, which can read the user's keyring themselves.
pub fn open() -> KeyStore {
    KeyStore {
        calls: Arc::new(LinuxStore(native::SecretServiceStore)),
    }
}

/// Search for both entries without unlocking them or reading their contents.
pub fn classify(slot: &Slot, kind: KeyKind) -> Result<SlotState, KeyError> {
    LinuxStore(native::SecretServiceStore).classify(slot, kind)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Part {
    Private,
    Public,
}

struct Matches {
    unlocked: usize,
    locked: usize,
}

impl Matches {
    fn is_empty(&self) -> bool {
        (self.unlocked, self.locked) == (0, 0)
    }

    fn present(&self) -> Result<bool, KeyError> {
        match (self.unlocked, self.locked) {
            (0, 0) => Ok(false),
            (1, 0) | (0, 1) => Ok(true),
            // Never select one of several entries claiming the same identity.
            _ => Err(KeyError::Backend),
        }
    }
}

struct Presence {
    private: bool,
    public: bool,
}

impl Presence {
    fn state(self) -> SlotState {
        match (self.private, self.public) {
            (true, true) => SlotState::Found,
            (false, false) => SlotState::Gone,
            _ => SlotState::HalfMade,
        }
    }
}

trait SecretStore: Send + Sync {
    fn search_items(&self, slot: &SlotId) -> Result<(Matches, Matches), KeyError>;
    fn read(&self, slot: &SlotId, part: Part) -> Result<Zeroizing<Vec<u8>>, KeyError>;
    fn write(&self, slot: &SlotId, part: Part, bytes: &[u8]) -> Result<(), KeyError>;
    fn delete(&self, slot: &SlotId, part: Part) -> Result<(), KeyError>;

    fn sign_p256(&self, key: &SigningKey, bytes: &[u8]) -> Result<Signature, KeyError> {
        software_signature(key, bytes)
    }
}

fn software_signature(key: &SigningKey, bytes: &[u8]) -> Result<Signature, KeyError> {
    key.try_sign(bytes).map_err(|_| KeyError::Backend)
}

struct LinuxStore<S>(S);

// The public record starts with version, key form, and guard (zero for unguarded).
// Its remaining bytes are uncompressed SEC1 for P-256 or raw X25519 public bytes.
const APPROVAL_RECORD: &[u8] = &[1, 1, 1];
const DEPOSIT_RECORD: &[u8] = &[1, 2, 0];

impl<S: SecretStore> LinuxStore<S> {
    fn classify(&self, slot: &Slot, kind: KeyKind) -> Result<SlotState, KeyError> {
        with_slot(slot, kind, |id| self.presence(id).map(Presence::state))
    }

    fn presence(&self, slot: &SlotId) -> Result<Presence, KeyError> {
        let (private, public) = self.0.search_items(slot)?;
        Ok(Presence {
            private: private.present()?,
            public: public.present()?,
        })
    }

    fn save(
        &self,
        slot: &SlotId,
        private: &[u8],
        record_prefix: &[u8],
        public: &[u8],
    ) -> Result<(), KeyError> {
        self.0.write(slot, Part::Private, private)?;
        let record = [record_prefix, public].concat();
        if let Err(failure) = self.0.write(slot, Part::Public, &record) {
            // The caller holds the slot lock until the rollback is finished.
            self.0.delete(slot, Part::Private)?;
            return Err(failure);
        }
        Ok(())
    }
}

impl<S: SecretStore> SystemCalls for LinuxStore<S> {
    fn find(&self, slot: &SlotId) -> Result<Record, KeyError> {
        match self.presence(slot)?.state() {
            SlotState::Gone => return Err(KeyError::Gone(slot.kind)),
            SlotState::HalfMade => return Err(KeyError::HalfMade(slot.kind)),
            SlotState::Found => {}
        }
        let bytes = self.0.read(slot, Part::Public)?;
        match slot.kind {
            KeyKind::Approval => Ok(Record::Approval {
                public: ApprovalPublic::from_sec1(record_bytes(&bytes, APPROVAL_RECORD)?)?,
                guard: GuardKind::PasswordOnly,
            }),
            KeyKind::Deposit => Ok(Record::Deposit(DepositPublic::new(record_bytes(
                &bytes,
                DEPOSIT_RECORD,
            )?))),
        }
    }

    fn create(&self, slot: &SlotId) -> Result<Record, KeyError> {
        match slot.kind {
            KeyKind::Approval => {
                let key = SigningKey::random(&mut OsRng);
                let public = approval_public(&key)?;
                let private = Zeroizing::new(key.to_bytes());
                self.save(slot, &private[..], APPROVAL_RECORD, public.as_bytes())?;
                Ok(Record::Approval {
                    public,
                    guard: GuardKind::PasswordOnly,
                })
            }
            KeyKind::Deposit => {
                let key = StaticSecret::random_from_rng(OsRng);
                let public = DepositPublic::new(PublicKey::from(&key).to_bytes());
                self.save(slot, key.as_bytes(), DEPOSIT_RECORD, public.as_bytes())?;
                Ok(Record::Deposit(public))
            }
        }
    }

    fn delete(&self, slot: &SlotId) -> Result<(), KeyError> {
        let presence = self.presence(slot)?;
        if !presence.private && !presence.public {
            return Ok(());
        }
        // Keep the public record if removing the private entry failed: a
        // private-only entry must never have been returned to a caller.
        let private_removed = !presence.private || self.0.delete(slot, Part::Private).is_ok();
        if private_removed && presence.public {
            let _ = self.0.delete(slot, Part::Public);
        }
        match self.presence(slot).map(Presence::state) {
            Ok(SlotState::Gone) => Ok(()),
            _ => Err(KeyError::Backend),
        }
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
            CheckOutcome::Approved => {}
            CheckOutcome::Unavailable => return Err(KeyError::CheckUnavailable),
            CheckOutcome::CancelledOrDeclined => return Err(KeyError::CancelledOrDeclined),
        }
        // Do not hold the lock during the person's check. Once it passes,
        // keep the record and private read together with respect to local edits.
        with_slot(&slot.namespace, slot.kind, |id| {
            let Record::Approval { public, .. } = self.find(id)? else {
                return Err(KeyError::Backend);
            };
            if &public != expected {
                return Err(KeyError::Backend);
            }
            let secret = self.0.read(id, Part::Private)?;
            let key = SigningKey::from_slice(&secret).map_err(|_| KeyError::Backend)?;
            if approval_public(&key)? != public {
                return Err(KeyError::Backend);
            }
            let sign = |text: &[u8]| {
                let signature = self.0.sign_p256(&key, text)?;
                Ok::<_, KeyError>(signature.to_der().as_bytes().to_vec())
            };
            let own = sign(bytes)?;
            Ok((own, also.iter().map(|text| sign(text).ok()).collect()))
        })
    }
}

fn record_bytes<const N: usize>(bytes: &[u8], prefix: &[u8]) -> Result<[u8; N], KeyError> {
    bytes
        .strip_prefix(prefix)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(KeyError::Backend)
}

fn approval_public(key: &SigningKey) -> Result<ApprovalPublic, KeyError> {
    let point = key.verifying_key().to_encoded_point(false);
    ApprovalPublic::from_sec1(point.as_bytes().try_into().map_err(|_| KeyError::Backend)?)
}
