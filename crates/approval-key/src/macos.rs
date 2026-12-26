//! Secure Enclave approval keys and data-protection keychain deposit keys.

use std::sync::Arc;

use objc2_core_foundation::CFString;
use objc2_security::{SecAccessControlCreateFlags, kSecAttrTokenIDSecureEnclave};
use p256::elliptic_curve::rand_core::OsRng;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{
    ApprovalPublic, DepositPublic, GuardKind, KeyError, KeyKind, KeyStore, Slot,
    store::{Check, Record, Signatures, SlotId, SystemCalls},
};

mod native;
#[cfg(test)]
mod tests;

/// Open the data-protection keychain. Each slot must name the signed application
/// identifier or an explicitly entitled keychain group. Opening makes no OS calls.
pub fn open() -> KeyStore {
    KeyStore {
        calls: Arc::new(MacStore(native::Security)),
    }
}

struct CreateApproval<'a> {
    token: &'static CFString,
    access_group: &'a str,
    flags: SecAccessControlCreateFlags,
    guard: GuardKind,
}

trait Keychain: Send + Sync {
    fn can_use_group(&self, group: &str) -> bool;
    fn biometry_available(&self) -> bool;
    fn find_approval(&self, slot: &Slot, group: &str) -> Result<Record, KeyError>;
    fn create_approval(&self, slot: &Slot, request: CreateApproval<'_>)
    -> Result<Record, KeyError>;
    fn find_deposit(&self, slot: &Slot, group: &str) -> Result<DepositPublic, KeyError>;
    fn create_deposit(
        &self,
        slot: &Slot,
        group: &str,
        public: &DepositPublic,
        private: &[u8; 32],
    ) -> Result<(), KeyError>;
    fn delete(&self, slot: &SlotId, group: &str) -> Result<(), KeyError>;
    fn sign(
        &self,
        slot: &Slot,
        group: &str,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: Option<&[u8]>,
        reason: &str,
    ) -> Result<Signatures, KeyError>;
}

struct MacStore<S>(S);

impl<S: Keychain> MacStore<S> {
    fn access_group<'a>(&self, slot: &'a Slot) -> Result<&'a str, KeyError> {
        // SecItem may report an unentitled group as not found. Check the signed
        // group first so a missing entitlement cannot look like a lost key.
        slot.access_group
            .as_deref()
            .filter(|group| !group.is_empty() && self.0.can_use_group(group))
            .ok_or(KeyError::StoreUnavailable)
    }
}

impl<S: Keychain> SystemCalls for MacStore<S> {
    fn find(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let group = self.access_group(&slot.namespace)?;
        match slot.kind {
            KeyKind::Approval => self.0.find_approval(&slot.namespace, group),
            KeyKind::Deposit => self
                .0
                .find_deposit(&slot.namespace, group)
                .map(Record::Deposit),
        }
    }

    fn create(&self, slot: &SlotId) -> Result<Record, KeyError> {
        let group = self.access_group(&slot.namespace)?;
        match slot.kind {
            KeyKind::Approval => {
                let guard = if self.0.biometry_available() {
                    GuardKind::BiometryOrPassword
                } else {
                    GuardKind::PasswordOnly
                };
                self.0.create_approval(
                    &slot.namespace,
                    CreateApproval {
                        // SAFETY: Security provides this process-lifetime CFString.
                        token: unsafe { kSecAttrTokenIDSecureEnclave },
                        access_group: group,
                        flags: SecAccessControlCreateFlags::PrivateKeyUsage
                            | SecAccessControlCreateFlags::UserPresence,
                        guard,
                    },
                )
            }
            KeyKind::Deposit => {
                let key = StaticSecret::random_from_rng(OsRng);
                let public = DepositPublic::new(PublicKey::from(&key).to_bytes());
                self.0
                    .create_deposit(&slot.namespace, group, &public, key.as_bytes())?;
                Ok(Record::Deposit(public))
            }
        }
    }

    fn delete(&self, slot: &SlotId) -> Result<(), KeyError> {
        self.0.delete(slot, self.access_group(&slot.namespace)?)
    }

    fn sign_checked(
        &self,
        slot: &SlotId,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: Option<&[u8]>,
        reason: &str,
        _check: Check<'_>,
    ) -> Result<Signatures, KeyError> {
        self.0.sign(
            &slot.namespace,
            self.access_group(&slot.namespace)?,
            expected,
            bytes,
            also,
            reason,
        )
    }
}
