use std::sync::{Arc, Mutex};

use fed_core::identity::DeviceKeypair;

use crate::key_store::{KeyError, KeyItem};

pub(crate) const ACCOUNT: &str = "device-key";

// The desktop has one device key. Keep first creation and deletion from racing
// so a second caller cannot receive a key that was never the saved identity.
static DEVICE_KEY: Mutex<()> = Mutex::new(());

/// A software device key kept in the system key store for development pairing.
pub struct DeviceKey;

impl DeviceKey {
    /// Load the current key, or generate and durably save it if it is absent.
    pub fn load_or_create() -> Result<Arc<DeviceKeypair>, KeyError> {
        load_or_create(&KeyItem::new(ACCOUNT)?)
    }

    /// Load the saved device key without creating one.
    pub fn load() -> Result<Option<Arc<DeviceKeypair>>, KeyError> {
        load(&KeyItem::new(ACCOUNT)?)
    }

    /// Delete the saved device key, if present.
    pub fn delete() -> Result<(), KeyError> {
        delete(&KeyItem::new(ACCOUNT)?)
    }
}

pub(crate) fn load_or_create(item: &KeyItem) -> Result<Arc<DeviceKeypair>, KeyError> {
    let _guard = DEVICE_KEY.lock().map_err(|_| KeyError::OperationFailed)?;
    if let Some(key) = read(item)? {
        return Ok(key);
    }
    // Of two devices only the one with the lower public key may open a relay,
    // and an app can't accept one that a computer opens. A key made for an app
    // starts with a zero byte, which puts it below almost every computer's.
    // With an ordinary key, about half of all laptops couldn't reach their
    // computers through the relay when away from home. A key saved earlier
    // stays: it is this device's identity, and it stays valid.
    let key = DeviceKeypair::generate_for_app().map_err(|_| KeyError::CannotGenerate)?;
    let bytes = key.secret_bytes().map_err(|_| KeyError::CannotGenerate)?;
    item.write(&bytes)?;
    Ok(Arc::new(key))
}

pub(crate) fn load(item: &KeyItem) -> Result<Option<Arc<DeviceKeypair>>, KeyError> {
    let _guard = DEVICE_KEY.lock().map_err(|_| KeyError::OperationFailed)?;
    read(item)
}

pub(crate) fn delete(item: &KeyItem) -> Result<(), KeyError> {
    let _guard = DEVICE_KEY.lock().map_err(|_| KeyError::OperationFailed)?;
    item.delete()
}

fn read(item: &KeyItem) -> Result<Option<Arc<DeviceKeypair>>, KeyError> {
    item.read()?
        .map(|bytes| {
            DeviceKeypair::from_secret_bytes(&bytes)
                .map(Arc::new)
                .map_err(|_| KeyError::InvalidDeviceKey)
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_same_device_key_until_deleted() {
        let item = KeyItem::mock(ACCOUNT);
        let first = load_or_create(&item).unwrap().public();
        assert_eq!(item.read().unwrap().unwrap().len(), 65);
        assert_eq!(load_or_create(&item).unwrap().public(), first);
        assert_eq!(load(&item).unwrap().unwrap().public(), first);
        delete(&item).unwrap();
        assert!(item.read().unwrap().is_none());
        delete(&item).unwrap();
        assert_ne!(load_or_create(&item).unwrap().public(), first);
    }

    #[test]
    fn a_new_key_is_an_apps_and_a_saved_ordinary_key_stays() {
        let item = KeyItem::mock(ACCOUNT);
        // One ordinary key in 256 starts with a zero byte by chance.
        for _ in 0..3 {
            let new = load_or_create(&item).unwrap().public();
            assert_eq!(new.as_bytes()[0], 0);
            delete(&item).unwrap();
        }

        let ordinary = loop {
            let key = DeviceKeypair::generate().unwrap();
            if key.public().as_bytes()[0] != 0 {
                break key;
            }
        };
        let saved = ordinary.secret_bytes().unwrap();
        item.write(&saved).unwrap();
        assert_eq!(load_or_create(&item).unwrap().public(), ordinary.public());
        assert_eq!(load(&item).unwrap().unwrap().public(), ordinary.public());
        assert!(*item.read().unwrap().unwrap() == *saved);
    }

    #[test]
    fn read_only_device_key_load_distinguishes_absence_and_failure() {
        let item = KeyItem::mock(ACCOUNT);
        assert!(load(&item).unwrap().is_none());
        assert!(item.read().unwrap().is_none());
        item.set_mock_error(keyring::Error::NoStorageAccess(
            "mock service offline".into(),
        ));
        assert!(matches!(load(&item), Err(KeyError::Unavailable)));
        item.write(b"corrupt key").unwrap();
        assert!(matches!(load(&item), Err(KeyError::InvalidDeviceKey)));
    }

    #[test]
    fn key_store_failure_does_not_replace_the_key() {
        let item = KeyItem::mock(ACCOUNT);
        let first = load_or_create(&item).unwrap().public();
        item.set_mock_error(keyring::Error::NoStorageAccess(
            "mock service offline".into(),
        ));
        let error = load_or_create(&item).unwrap_err();
        assert_eq!(
            error.to_string(),
            "The system key store could not be reached."
        );
        assert_eq!(load_or_create(&item).unwrap().public(), first);
    }
}
