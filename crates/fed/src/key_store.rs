#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{error::Error, fmt};

use keyring::Entry;
use zeroize::Zeroizing;

mod check;

pub(crate) use check::aside;
pub use check::{KeyStoreFailure, check_key_store};

const SERVICE: &str = "dev.cortexkit.alfonso.fed";

/// Failure to use a device key in the system key store.
#[derive(Debug)]
pub enum KeyError {
    Unavailable,
    /// Nothing answers for a key store on this computer.
    NoService,
    /// The key store service has no default store to put things in.
    NoDefaultStore,
    OperationFailed,
    InvalidDeviceKey,
    CannotGenerate,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "The system key store could not be reached.",
            Self::NoService => "No system key store is running.",
            Self::NoDefaultStore => "The system has no default key store.",
            Self::OperationFailed => "The system key store could not complete the operation.",
            Self::InvalidDeviceKey => "The device key in the system key store is invalid.",
            Self::CannotGenerate => "The device key could not be generated.",
        })
    }
}

impl Error for KeyError {}

fn key_error(error: keyring::Error) -> KeyError {
    // Some backend errors can carry a credential or its contents. Never forward them.
    match error {
        keyring::Error::NoStorageAccess(error) if no_default_store(&*error) => {
            KeyError::NoDefaultStore
        }
        keyring::Error::PlatformFailure(error) if no_service(&*error) => KeyError::NoService,
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            KeyError::Unavailable
        }
        _ => KeyError::OperationFailed,
    }
}

type Cause = dyn std::error::Error + Send + Sync;

/// Whether a Linux key store service answered that it has no default store.
///
/// The keyring library hands on the errors of the library below it without
/// that library's types, so this and [`no_service`] can only go by how they
/// print. The text itself is read here and never handed on.
fn no_default_store(cause: &Cause) -> bool {
    format!("{cause:?}") == "NoResult"
}

/// Whether this is D-Bus, which Linux programs reach their key store through,
/// saying that nobody answers there: no bus to connect to, nobody on it who is
/// a key store, or nobody who could be started as one. A store that refuses
/// answers with other names.
fn no_service(cause: &Cause) -> bool {
    const NOBODY: [&str; 11] = [
        "ServiceUnknown",
        "NameHasNoOwner",
        "Spawn.",
        "NoServer",
        "NoNetwork",
        "FileNotFound",
        "BadAddress",
        "NotSupported",
        "Disconnected",
        "NoReply",
        "Timeout",
    ];
    // Such an error prints as "… (org.freedesktop.DBus.Error.ServiceUnknown)".
    let text = format!("{cause:?}");
    text.rsplit_once("(org.freedesktop.DBus.Error.")
        .is_some_and(|(_, name)| NOBODY.iter().any(|nobody| name.starts_with(nobody)))
}

pub(crate) struct KeyItem {
    entry: Entry,
    #[cfg(test)]
    reject_write: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    before_change: std::sync::Mutex<Option<ChangeHook>>,
    #[cfg(test)]
    calls: AtomicUsize,
}

#[cfg(test)]
type ChangeHook = (Change, Box<dyn FnOnce() + Send>);

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Read,
    Write,
    Delete,
}

impl KeyItem {
    fn for_entry(entry: Entry) -> Self {
        Self {
            entry,
            #[cfg(test)]
            reject_write: Default::default(),
            #[cfg(test)]
            before_change: Default::default(),
            #[cfg(test)]
            calls: AtomicUsize::new(0),
        }
    }

    pub(crate) fn new(account: &str) -> Result<Self, KeyError> {
        Entry::new(SERVICE, account)
            .map(Self::for_entry)
            .map_err(key_error)
    }

    pub(crate) fn read(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyError> {
        #[cfg(test)]
        self.calls.fetch_add(1, Ordering::Relaxed);
        #[cfg(test)]
        self.run_hook(Change::Read);
        match self.entry.get_secret() {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(key_error(error)),
        }
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> Result<(), KeyError> {
        #[cfg(test)]
        self.calls.fetch_add(1, Ordering::Relaxed);
        #[cfg(test)]
        self.run_hook(Change::Write);
        #[cfg(test)]
        if self
            .reject_write
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(KeyError::Unavailable);
        }
        self.entry.set_secret(bytes).map_err(key_error)
    }

    pub(crate) fn delete(&self) -> Result<(), KeyError> {
        #[cfg(test)]
        self.calls.fetch_add(1, Ordering::Relaxed);
        #[cfg(test)]
        self.run_hook(Change::Delete);
        match self.entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(key_error(error)),
        }
    }

    #[cfg(test)]
    pub(crate) fn before_next(&self, change: Change, hook: impl FnOnce() + Send + 'static) {
        *self.before_change.lock().unwrap() = Some((change, Box::new(hook)));
    }

    #[cfg(test)]
    pub(crate) fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    fn run_hook(&self, change: Change) {
        let hook = self
            .before_change
            .lock()
            .unwrap()
            .take_if(|(kind, _)| *kind == change);
        if let Some((_, hook)) = hook {
            hook();
        }
    }

    #[cfg(test)]
    pub(crate) fn mock(account: &str) -> Self {
        let credential = keyring::mock::default_credential_builder()
            .build(None, SERVICE, account)
            .unwrap();
        Self::for_entry(Entry::new_with_credential(credential))
    }

    #[cfg(test)]
    pub(crate) fn reject_next_write(&self) {
        self.reject_write
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn set_mock_error(&self, error: keyring::Error) {
        self.entry
            .get_credential()
            .downcast_ref::<keyring::mock::MockCredential>()
            .unwrap()
            .set_error(error);
    }
}
