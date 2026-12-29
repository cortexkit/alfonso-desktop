//! Local keys shared by all paired computers for one app and user account.

use std::{fmt, sync::Arc};

use p256::ecdsa::Signature;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(any(test, feature = "test-support"))]
pub mod memory;
mod public;
mod store;
#[cfg(windows)]
pub mod windows;

pub use public::{ApprovalPublic, DepositPublic};
use store::{Check, Record, Signatures, SlotId, SystemCalls, with_slot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyForm {
    P256,
    Rsa2048,
}

/// The check offered by the system when an approval key was created.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuardKind {
    BiometryOrPassword,
    WindowsHello,
    PasswordOnly,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum KeyKind {
    Approval,
    Deposit,
}

/// An error carries no OS diagnostic, prompt, or key bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyError {
    Gone(KeyKind),
    /// This computer has no key store: no Secret Service on Linux, or one
    /// without a default collection, or no Windows Hello set up on Windows. A
    /// store that is there but locked, or that failed, is
    /// [`Self::StoreUnavailable`] or another error, never this.
    NoStore,
    StoreUnavailable,
    CheckUnavailable,
    CancelledOrDeclined,
    HalfMade(KeyKind),
    Backend,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone(kind) => write!(f, "{kind:?} key is gone"),
            Self::NoStore => f.write_str("this computer has no key store"),
            Self::StoreUnavailable => f.write_str("key store is locked or unavailable"),
            Self::CheckUnavailable => f.write_str("person check is unavailable"),
            Self::CancelledOrDeclined => f.write_str("person check was cancelled or declined"),
            Self::HalfMade(kind) => write!(f, "{kind:?} key is incomplete"),
            Self::Backend => f.write_str("key store operation failed"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Reply to an approval check on a backend which needs a caller-supplied check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckOutcome {
    Approved,
    Unavailable,
    CancelledOrDeclined,
}

/// Names the app's key pair for a user. It never includes a paired computer.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct Slot {
    service: String,
    account: String,
    access_group: Option<String>,
}

impl Slot {
    pub fn new(
        service: impl Into<String>,
        account: impl Into<String>,
        access_group: Option<String>,
    ) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
            access_group,
        }
    }
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot").finish_non_exhaustive()
    }
}

/// A saved approval key's identity and public record, with no private material.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalKey {
    slot: Slot,
    public: ApprovalPublic,
    guard: GuardKind,
}

impl ApprovalKey {
    pub fn public(&self) -> &ApprovalPublic {
        &self.public
    }

    pub fn form(&self) -> KeyForm {
        self.public.form()
    }

    pub fn guard(&self) -> GuardKind {
        self.guard
    }
}

/// A saved deposit key's identity and public record, with no private material.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepositKey {
    slot: Slot,
    public: DepositPublic,
}

impl DepositKey {
    pub fn public(&self) -> &DepositPublic {
        &self.public
    }
}

/// An open key store. Only backends in this crate can provide system calls.
#[derive(Clone)]
pub struct KeyStore {
    calls: Arc<dyn SystemCalls>,
}

/// How this call obtained the key, not a property of the key itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyOrigin {
    Existing,
    Created,
}

impl KeyStore {
    pub fn find_approval(&self, slot: &Slot) -> Result<ApprovalKey, KeyError> {
        self.approval(slot, false).map(|(key, _)| key)
    }

    pub fn find_deposit(&self, slot: &Slot) -> Result<DepositKey, KeyError> {
        self.deposit(slot, false)
    }

    /// Return the stored approval key or create it only after confirming absence.
    pub fn make_approval_if_absent(&self, slot: &Slot) -> Result<ApprovalKey, KeyError> {
        self.make_approval_with_origin(slot).map(|(key, _)| key)
    }

    /// A setup that saw an empty slot must not claim a key that appeared
    /// while it waited. Report which branch ran under the slot lock; a
    /// separate lookup before or after this call cannot tell them apart.
    pub fn make_approval_with_origin(
        &self,
        slot: &Slot,
    ) -> Result<(ApprovalKey, KeyOrigin), KeyError> {
        self.approval(slot, true)
    }

    /// Return the stored deposit key or create it only after confirming absence.
    pub fn make_deposit_if_absent(&self, slot: &Slot) -> Result<DepositKey, KeyError> {
        self.deposit(slot, true)
    }

    /// Remove one key, without changing the other kind in the same slot.
    /// Succeeds if the backend confirms the key was already gone.
    pub fn delete(&self, slot: &Slot, kind: KeyKind) -> Result<(), KeyError> {
        with_slot(slot, kind, |id| self.calls.delete(id))
    }

    fn approval(&self, slot: &Slot, make: bool) -> Result<(ApprovalKey, KeyOrigin), KeyError> {
        let (record, origin) = self.load(slot, KeyKind::Approval, make)?;
        match record {
            Record::Approval { public, guard } => Ok((
                ApprovalKey {
                    slot: slot.clone(),
                    public,
                    guard,
                },
                origin,
            )),
            Record::Deposit(_) => Err(KeyError::Backend),
        }
    }

    fn deposit(&self, slot: &Slot, make: bool) -> Result<DepositKey, KeyError> {
        let (record, _) = self.load(slot, KeyKind::Deposit, make)?;
        match record {
            Record::Deposit(public) => Ok(DepositKey {
                slot: slot.clone(),
                public,
            }),
            Record::Approval { .. } => Err(KeyError::Backend),
        }
    }

    fn load(
        &self,
        slot: &Slot,
        kind: KeyKind,
        make: bool,
    ) -> Result<(Record, KeyOrigin), KeyError> {
        with_slot(slot, kind, |id| match self.calls.find(id) {
            Err(KeyError::Gone(missing)) if make && missing == kind => self
                .calls
                .create(id)
                .map(|record| (record, KeyOrigin::Created)),
            result => result.map(|record| (record, KeyOrigin::Existing)),
        })
    }
}

impl fmt::Debug for KeyStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyStore").finish_non_exhaustive()
    }
}

/// Sign exact bytes after the system's person check and verify against the saved public key.
/// Backends with their own prompt do not call the supplied callback.
/// A successful signature does not authorise a daemon write. The app's rules must
/// consume their one-use authorisation from the person's approval press separately.
pub fn sign_desktop_approval_bytes(
    store: &KeyStore,
    key: &ApprovalKey,
    bytes: &[u8],
    reason: &str,
    check: impl FnOnce(&str) -> CheckOutcome,
) -> Result<Vec<u8>, KeyError> {
    sign_desktop_approval_texts(store, key, bytes, &[], reason, check).map(|(own, _)| own)
}

/// [`sign_desktop_approval_bytes`], where the same one check also covers each
/// text of `also`. One comes back without a signature when it couldn't be
/// signed under this check: always on a system that asks the person at every
/// signature ([`GuardKind::WindowsHello`]), which this never has ask twice.
pub fn sign_desktop_approval_texts(
    store: &KeyStore,
    key: &ApprovalKey,
    bytes: &[u8],
    also: &[&[u8]],
    reason: &str,
    check: impl FnOnce(&str) -> CheckOutcome,
) -> Result<Signatures, KeyError> {
    let slot = SlotId::new(&key.slot, KeyKind::Approval);
    let check: Check<'_> = Box::new(check);
    let calls = &store.calls;
    let (signature, others) = calls.sign_checked(&slot, &key.public, bytes, also, reason, check)?;
    let others = also
        .iter()
        .zip(others)
        .map(|(text, signature)| verified(key, text, signature?).ok())
        .collect();
    Ok((verified(key, bytes, signature)?, others))
}

/// `signature` in the form that others take, once it verifies as the one by
/// `key` over `bytes`.
fn verified(key: &ApprovalKey, bytes: &[u8], signature: Vec<u8>) -> Result<Vec<u8>, KeyError> {
    let signature = match key.form() {
        KeyForm::P256 => {
            let der = Signature::from_der(&signature).map_err(|_| KeyError::Backend)?;
            der.normalize_s()
                .unwrap_or(der)
                .to_der()
                .as_bytes()
                .to_vec()
        }
        KeyForm::Rsa2048 => signature,
    };
    if !key.public.verify(bytes, &signature) {
        return Err(KeyError::Backend);
    }
    Ok(signature)
}
