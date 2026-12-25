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
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
};
use windows_core::{Array, Error, HRESULT, HSTRING, Interface, Type, factory};
use windows_future::IAsyncOperation;

use super::{ApprovalPublic, KeyError, KeyKind, System};

mod hello_bindings;
use hello_bindings::{IKeyCredentialManagerCreateWithWindowStatics, IKeyCredentialWithWindow};

pub(super) struct Windows;

const APPROVAL: &str = "dev.cortexkit.alfonso.approval-key/v1/";
const PUBLIC: &str = "dev.cortexkit.alfonso.approval-key/deposit-record-v1";
const PRIVATE: &str = "dev.cortexkit.alfonso.approval-key/deposit-secret-v1";

impl System for Windows {
    fn hello_is_set_up(&self) -> Result<bool, KeyError> {
        let _apartment = Apartment::new()?;
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|operation| operation.join())
            .map_err(hello_error)
    }

    fn find_approval(&self, name: &str) -> Result<ApprovalPublic, KeyError> {
        let _apartment = Apartment::new()?;
        public_half(&open_credential(&approval_name(name))?)
    }

    fn create_approval(&self, name: &str, window: WindowId) -> Result<ApprovalPublic, KeyError> {
        let _apartment = Apartment::new()?;
        let name = approval_name(name);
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
        let _apartment = Apartment::new()?;
        let name = approval_name(name);
        match open_credential(&name) {
            Ok(_) => delete_credential(&name),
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
        let _apartment = Apartment::new()?;
        let credential = open_credential(&approval_name(name))?;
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

struct Apartment;

impl Apartment {
    fn new() -> Result<Self, KeyError> {
        // SAFETY: Initialization and its matching drop occur on this worker thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(hello_error)?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Every constructed Apartment owns one successful RoInitialize.
        unsafe { RoUninitialize() };
    }
}

fn approval_name(name: &str) -> HSTRING {
    HSTRING::from(format!("{APPROVAL}{name}"))
}

fn open_credential(name: &HSTRING) -> Result<KeyCredential, KeyError> {
    let result = KeyCredentialManager::OpenAsync(name)
        .and_then(|operation| operation.join())
        .map_err(hello_error)?;
    retrieve(result, true)
}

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
