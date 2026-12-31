use std::ptr::null_mut;

use windows::{
    Security::{
        Credentials::{
            KeyCredential, KeyCredentialCreationOption, KeyCredentialManager,
            KeyCredentialOperationResult, KeyCredentialRetrievalResult, KeyCredentialStatus,
        },
        Cryptography::{Core::CryptographicPublicKeyBlobType, CryptographicBuffer},
    },
    Storage::Streams::IBuffer,
    UI::WindowId,
    Win32::{
        Foundation::{
            E_ACCESSDENIED, E_NOINTERFACE, E_NOTIMPL, ERROR_CANCELLED, ERROR_NOT_SUPPORTED,
            REGDB_E_CLASSNOTREG, RPC_E_CHANGED_MODE,
        },
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
};
use windows_core::{Array, Error, HRESULT, HSTRING, Interface, Type, factory};
use windows_future::IAsyncOperation;

use super::{ApprovalPublic, KeyError, KeyKind, System};

mod hello_bindings;
use hello_bindings::{IKeyCredentialManagerCreateWithWindowStatics, IKeyCredentialWithWindow};

pub(super) struct Windows {
    pub(super) before_create: fn(),
}

// Windows Hello rejects a slash in a credential name before it even
// checks whether the key exists. Credential Manager is a separate store.
const APPROVAL: &str = "dev.cortexkit.alfonso.approval-key-v1-";
const OLD_APPROVAL: &str = "dev.cortexkit.alfonso.approval-key/v1/";
const PUBLIC: &str = "dev.cortexkit.alfonso.approval-key/deposit-record-v1";
const PRIVATE: &str = "dev.cortexkit.alfonso.approval-key/deposit-secret-v1";

impl System for Windows {
    fn hello_is_set_up(&self) -> Result<bool, KeyError> {
        open_components()?;
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|operation| operation.join())
            .map_err(hello_error)
    }

    fn find_approval(&self, name: &str) -> Result<ApprovalPublic, KeyError> {
        open_components()?;
        public_half(&open_approval(name)?.1)
    }

    fn create_approval(&self, name: &str, window: WindowId) -> Result<ApprovalPublic, KeyError> {
        open_components()?;
        let name = approval_name(name);
        (self.before_create)();
        let result = create_for_window(window, &name).map_err(hello_error)?;
        let credential = retrieve(result, false)?;
        match public_half(&credential) {
            Ok(public) => Ok(public),
            Err(error) => {
                // Creation used FailIfExists and holds the slot lock. An invalid
                // export must not leave the just-created key in the usable slot.
                delete_credential(&name)?;
                Err(error)
            }
        }
    }

    fn delete_approval(&self, name: &str) -> Result<(), KeyError> {
        open_components()?;
        match open_approval(name) {
            Ok((stored, _)) => delete_credential(&stored),
            Err(KeyError::Gone(KeyKind::Approval)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn sign(
        &self,
        name: &str,
        window: WindowId,
        public: &ApprovalPublic,
        bytes: &[u8],
    ) -> Result<Vec<u8>, KeyError> {
        open_components()?;
        let (_, credential) = open_approval(name)?;
        if &public_half(&credential)? != public || u32::try_from(bytes.len()).is_err() {
            return Err(KeyError::Backend);
        }
        let message = CryptographicBuffer::CreateFromByteArray(bytes).map_err(hello_error)?;
        let result = sign_for_window(&credential, window, &message).map_err(hello_error)?;
        status(result.Status().map_err(hello_error)?, false)?;
        let signature = read_buffer(result.Result().map_err(hello_error)?)?;
        // The shared entry point checks the raw signature against the expected
        // RSA public key with PKCS#1 v1.5 and SHA-256, never PSS.
        if signature.len() != 256 {
            return Err(KeyError::Backend);
        }
        Ok(signature)
    }

    fn read_deposit_record(&self, slot: &str) -> Result<Option<Vec<u8>>, KeyError> {
        match entry(PUBLIC, slot)?.get_secret() {
            Ok(bytes) => Ok(Some(bytes)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(keyring_error(error)),
        }
    }

    fn write_deposit_record(&self, slot: &str, bytes: &[u8]) -> Result<(), KeyError> {
        entry(PUBLIC, slot)?
            .set_secret(bytes)
            .map_err(keyring_error)
    }

    fn write_deposit_secret(&self, name: &str, bytes: &[u8; 32]) -> Result<(), KeyError> {
        entry(PRIVATE, name)?
            .set_secret(bytes)
            .map_err(keyring_error)
    }

    fn delete_deposit_secret(&self, name: &str) -> Result<(), KeyError> {
        delete_entry(PRIVATE, name)
    }

    fn delete_deposit_record(&self, slot: &str) -> Result<(), KeyError> {
        delete_entry(PUBLIC, slot)
    }
}

/// Opens Windows' component system for this worker thread, and leaves it open.
///
/// The `windows` crate keeps a pointer to each class it has used, for as long as
/// the program runs. Once the last thread closes the system, Windows may unload
/// the library behind that pointer, and the next call ends the program.
fn open_components() -> Result<(), KeyError> {
    // SAFETY: It has no conditions, and a thread may call it again.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(hello_error)
}

fn approval_name(name: &str) -> HSTRING {
    HSTRING::from(format!("{APPROVAL}{name}"))
}

fn open_approval(slot: &str) -> Result<(HSTRING, KeyCredential), KeyError> {
    find_named(slot, |name| {
        KeyCredentialManager::OpenAsync(name)
            .and_then(|operation| operation.join())
            .map(|result| retrieve(result, true))
    })
}

// If an older Windows version accepted the original spelling, keep
// using that key. Only an explicit NotFound on the new name permits
// this lookup. Never treat a failure to read an existing key as absence.
fn find_named<T>(
    slot: &str,
    mut open: impl FnMut(&HSTRING) -> windows_core::Result<Result<T, KeyError>>,
) -> Result<(HSTRING, T), KeyError> {
    let name = approval_name(slot);
    match open(&name).map_err(hello_error)? {
        Err(KeyError::Gone(KeyKind::Approval)) => {
            let old = HSTRING::from(format!("{OLD_APPROVAL}{slot}"));
            match open(&old) {
                Err(error) if error.code() == NTE_INVALID_PARAMETER => {
                    Err(KeyError::Gone(KeyKind::Approval))
                }
                result => result.map_err(hello_error)?.map(|key| (old, key)),
            }
        }
        result => result.map(|key| (name, key)),
    }
}

const NTE_INVALID_PARAMETER: HRESULT = HRESULT(0x80090027u32 as i32);

fn delete_credential(name: &HSTRING) -> Result<(), KeyError> {
    KeyCredentialManager::DeleteAsync(name)
        .and_then(|operation| operation.join())
        .map_err(hello_error)
}

fn retrieve(result: KeyCredentialRetrievalResult, lookup: bool) -> Result<KeyCredential, KeyError> {
    status(result.Status().map_err(hello_error)?, lookup)?;
    result.Credential().map_err(hello_error)
}

fn public_half(credential: &KeyCredential) -> Result<ApprovalPublic, KeyError> {
    let buffer = credential
        .RetrievePublicKeyWithBlobType(CryptographicPublicKeyBlobType::X509SubjectPublicKeyInfo)
        .map_err(hello_error)?;
    ApprovalPublic::from_spki(read_buffer(buffer)?)
}

fn read_buffer(buffer: IBuffer) -> Result<Vec<u8>, KeyError> {
    let mut bytes = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&buffer, &mut bytes).map_err(hello_error)?;
    Ok(bytes.to_vec())
}

fn create_for_window(
    window: WindowId,
    name: &HSTRING,
) -> windows_core::Result<KeyCredentialRetrievalResult> {
    let manager = factory::<KeyCredentialManager, IKeyCredentialManagerCreateWithWindowStatics>()?;
    let mut result = null_mut();
    // SAFETY: The factory supplies the SDK-generated interface. The live HSTRING
    // is borrowed by the WinRT call and the success output owns an async operation.
    let operation = unsafe {
        (manager.vtable().RequestCreateForWindowAsync)(
            manager.as_raw(),
            window,
            std::mem::transmute_copy(name),
            KeyCredentialCreationOption::FailIfExists,
            &mut result,
        )
        .ok()?;
        IAsyncOperation::<KeyCredentialRetrievalResult>::from_abi(result)?
    };
    operation.join()
}

fn sign_for_window(
    credential: &KeyCredential,
    window: WindowId,
    message: &IBuffer,
) -> windows_core::Result<KeyCredentialOperationResult> {
    let credential = credential.cast::<IKeyCredentialWithWindow>()?;
    let mut result = null_mut();
    // SAFETY: QueryInterface supplied the SDK-generated interface. The buffer
    // lives through the call and the success output owns an async operation.
    let operation = unsafe {
        (credential.vtable().RequestSignForWindowAsync)(
            credential.as_raw(),
            window,
            message.as_raw(),
            &mut result,
        )
        .ok()?;
        IAsyncOperation::<KeyCredentialOperationResult>::from_abi(result)?
    };
    operation.join()
}

fn status(status: KeyCredentialStatus, lookup: bool) -> Result<(), KeyError> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::NotFound if lookup => Err(KeyError::Gone(KeyKind::Approval)),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(KeyError::CancelledOrDeclined)
        }
        KeyCredentialStatus::SecurityDeviceLocked => Err(KeyError::StoreUnavailable),
        _ => Err(KeyError::Backend),
    }
}

fn hello_error(error: Error) -> KeyError {
    match error.code() {
        E_NOINTERFACE | E_NOTIMPL | REGDB_E_CLASSNOTREG | RPC_E_CHANGED_MODE => {
            KeyError::CheckUnavailable
        }
        code if code == HRESULT::from_win32(ERROR_NOT_SUPPORTED.0) => KeyError::CheckUnavailable,
        code if code == HRESULT::from_win32(ERROR_CANCELLED.0) => KeyError::CancelledOrDeclined,
        E_ACCESSDENIED => KeyError::StoreUnavailable,
        _ => KeyError::Backend,
    }
}

fn entry(service: &str, name: &str) -> Result<keyring::Entry, KeyError> {
    keyring::Entry::new(service, name).map_err(keyring_error)
}

fn delete_entry(service: &str, name: &str) -> Result<(), KeyError> {
    match entry(service, name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(keyring_error(error)),
    }
}

fn keyring_error(error: keyring::Error) -> KeyError {
    match error {
        keyring::Error::NoStorageAccess(_) => KeyError::StoreUnavailable,
        _ => KeyError::Backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_lookup_uses_the_same_valid_name_as_creation_and_rejects_other_errors() {
        let slot = "a".repeat(64);
        let current = approval_name(&slot);
        assert_eq!(
            current.to_string(),
            format!("dev.cortexkit.alfonso.approval-key-v1-{slot}")
        );
        let mut calls = 0;
        let result = find_named(&slot, |name| {
            calls += 1;
            if name == &current {
                Ok(Err::<(), _>(KeyError::Gone(KeyKind::Approval)))
            } else {
                Err(Error::from_hresult(NTE_INVALID_PARAMETER))
            }
        });
        assert_eq!(calls, 2);
        assert_eq!(result, Err(KeyError::Gone(KeyKind::Approval)));
        assert_eq!(
            find_named::<()>(&slot, |_| Err(Error::from_hresult(NTE_INVALID_PARAMETER))),
            Err(KeyError::Backend)
        );
        let locked = find_named::<()>(&slot, |name| {
            if name == &current {
                Ok(Err(KeyError::Gone(KeyKind::Approval)))
            } else {
                Err(Error::from_hresult(E_ACCESSDENIED))
            }
        });
        assert_eq!(locked, Err(KeyError::StoreUnavailable));
    }

    #[test]
    fn hello_lookup_keeps_the_name_of_the_key_it_found() {
        let slot = "b".repeat(64);
        for prefix in [APPROVAL, OLD_APPROVAL] {
            let stored = HSTRING::from(format!("{prefix}{slot}"));
            let found = find_named(&slot, |name| {
                Ok(if name == &stored {
                    Ok(42)
                } else {
                    Err(KeyError::Gone(KeyKind::Approval))
                })
            });
            assert_eq!(found, Ok((stored, 42)));
        }
    }
}
