use std::collections::HashMap;

use dbus_secret_service::{EncryptionType, SearchItemsResult, SecretService};
use keyring::{Entry, secret_service::SsCredential};
use zeroize::Zeroizing;

use super::{KeyError, KeyKind, Matches, Part, SecretStore, SlotId};

pub(super) struct SecretServiceStore;

// For keyring's Secret Service backend, the target also names the collection.
// Use the user's default collection rather than creating one per key.
const TARGET: &str = "default";

struct EntryName<'a> {
    service: &'a str,
    username: String,
}

impl<'a> EntryName<'a> {
    fn new(slot: &'a SlotId, part: Part) -> Self {
        let kind = match slot.kind {
            KeyKind::Approval => "approval",
            KeyKind::Deposit => "deposit",
        };
        let part = match part {
            Part::Private => "private",
            Part::Public => "public",
        };
        // Encode the fields so separators in caller-supplied names cannot
        // make two slots share an entry even though they have different locks.
        let group = slot.namespace.access_group.as_ref().map(hex::encode);
        let account = hex::encode(&slot.namespace.account);
        let group = group.as_deref().unwrap_or("-");
        Self {
            service: &slot.namespace.service,
            username: format!("cortexkit-approval-key-v1/{kind}/{part}/{group}/{account}"),
        }
    }

    fn attributes(&self) -> HashMap<&str, &str> {
        // These are the identifying attributes keyring's SsCredential writes.
        HashMap::from([
            ("service", self.service),
            ("username", self.username.as_str()),
            ("target", TARGET),
        ])
    }

    fn entry(&self) -> Result<Entry, KeyError> {
        // Select Secret Service without changing other callers' keyring backend.
        let credential = SsCredential::new_with_target(Some(TARGET), self.service, &self.username)
            .map_err(keyring_error)?;
        Ok(Entry::new_with_credential(Box::new(credential)))
    }
}

impl SecretStore for SecretServiceStore {
    fn search_items(&self, slot: &SlotId) -> Result<(Matches, Matches), KeyError> {
        // This session reads item paths only. Actual keyring reads and writes
        // use keyring's encrypted session, not this one.
        let service = SecretService::connect(EncryptionType::Plain).map_err(search_error)?;
        let search = |part| {
            service
                .search_items(EntryName::new(slot, part).attributes())
                .map(Matches::from)
                .map_err(search_error)
        };
        let found = (search(Part::Private)?, search(Part::Public)?);
        // A service that has no default collection has nowhere to keep a key,
        // such as one on a desktop where nobody signs in with a password. It
        // says so only when something is written, so it is asked before.
        if found.0.is_empty() && found.1.is_empty() {
            service
                .get_default_collection()
                .map(|_| ())
                .or_else(no_default_collection)?;
        }
        Ok(found)
    }

    fn read(&self, slot: &SlotId, part: Part) -> Result<Zeroizing<Vec<u8>>, KeyError> {
        EntryName::new(slot, part)
            .entry()?
            .get_secret()
            .map(Zeroizing::new)
            .map_err(keyring_error)
    }

    fn write(&self, slot: &SlotId, part: Part, bytes: &[u8]) -> Result<(), KeyError> {
        EntryName::new(slot, part)
            .entry()?
            .set_secret(bytes)
            .map_err(keyring_error)
    }

    fn delete(&self, slot: &SlotId, part: Part) -> Result<(), KeyError> {
        match EntryName::new(slot, part).entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(keyring_error(error)),
        }
    }
}

impl<T> From<SearchItemsResult<T>> for Matches {
    fn from(result: SearchItemsResult<T>) -> Self {
        Self {
            unlocked: result.unlocked.len(),
            locked: result.locked.len(),
        }
    }
}

/// What a failed look for the default collection means for a store in which
/// no key was found. Any other failure leaves the search's own answer: whether
/// the store takes a key shows when one is written.
fn no_default_collection(error: dbus_secret_service::Error) -> Result<(), KeyError> {
    match error {
        dbus_secret_service::Error::NoResult => Err(KeyError::NoStore),
        _ => Ok(()),
    }
}

fn search_error(error: dbus_secret_service::Error) -> KeyError {
    use dbus_secret_service::Error;
    match error {
        Error::Dbus(error) => bus_error(error.name()),
        Error::Unavailable | Error::Locked | Error::Prompt => KeyError::StoreUnavailable,
        _ => KeyError::Backend,
    }
}

/// What a failed call to the Secret Service says of the store, by the name of
/// the D-Bus error. The bus answers `ServiceUnknown` itself, and only when no
/// program owns the service's name and none is installed that it could start
/// for it. A program that is installed and doesn't start, one that doesn't
/// answer, and a missing session bus all give other names.
fn bus_error(name: Option<&str>) -> KeyError {
    match name {
        Some("org.freedesktop.DBus.Error.ServiceUnknown") => KeyError::NoStore,
        _ => KeyError::StoreUnavailable,
    }
}

fn keyring_error(error: keyring::Error) -> KeyError {
    // Keyring errors can carry platform diagnostics. A missing read after
    // SearchItems is also not confirmed absence of the whole slot.
    match error {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            KeyError::StoreUnavailable
        }
        _ => KeyError::Backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second key would be made on a computer whose store is only locked or
    /// slow if any of these other errors read as "no store".
    #[test]
    fn only_a_name_nobody_owns_and_nothing_provides_means_no_store() {
        assert_eq!(
            bus_error(Some("org.freedesktop.DBus.Error.ServiceUnknown")),
            KeyError::NoStore
        );
        for name in [
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.DBus.Error.TimedOut",
            "org.freedesktop.DBus.Error.Spawn.ChildExited",
            "org.freedesktop.DBus.Error.Spawn.ExecFailed",
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.NoServer",
            "org.freedesktop.DBus.Error.NotSupported",
            "org.freedesktop.Secret.Error.IsLocked",
        ] {
            assert_eq!(bus_error(Some(name)), KeyError::StoreUnavailable, "{name}");
        }
        assert_eq!(bus_error(None), KeyError::StoreUnavailable);
    }

    /// Only a service that has no default collection counts as no store. One
    /// that is locked or fails is asked again when a key is written.
    #[test]
    fn a_service_without_a_default_collection_keeps_no_key() {
        use dbus_secret_service::Error;
        assert_eq!(
            no_default_collection(Error::NoResult),
            Err(KeyError::NoStore)
        );
        for other in [Error::Locked, Error::Prompt, Error::Unavailable] {
            assert_eq!(no_default_collection(other), Ok(()));
        }
    }

    /// Names the answer that [`on_the_bus_it_was_started_on`] expects.
    const EXPECT: &str = "APPROVAL_KEY_TEST_BUS";

    /// Runs only as the program [`a_real_session_bus_tells_no_store_from_a_broken_one`]
    /// starts on a bus of its own. By itself it would ask the keyring of
    /// whoever runs the tests, so it does nothing.
    #[test]
    fn on_the_bus_it_was_started_on() {
        let expected = match std::env::var(EXPECT).as_deref() {
            Ok("nothing provides the store") => KeyError::NoStore,
            Ok("the store doesn't start") => KeyError::StoreUnavailable,
            _ => return,
        };
        let slot = crate::Slot::new("approval-key-test", "real-bus", None);
        let store = super::super::open();
        assert_eq!(store.find_approval(&slot), Err(expected));
        assert_eq!(store.make_approval_if_absent(&slot), Err(expected));
        assert_eq!(store.find_deposit(&slot), Err(expected));
    }

    /// The names above are only as good as what a bus really answers, so this
    /// starts two: one that knows no Secret Service, and one that knows a
    /// program for it that ends at once.
    #[test]
    fn a_real_session_bus_tells_no_store_from_a_broken_one() {
        let dir = std::env::temp_dir().join(format!("approval-key-bus-{}", std::process::id()));
        for (expected, service) in [
            ("nothing provides the store", None),
            (
                "the store doesn't start",
                Some("[D-BUS Service]\nName=org.freedesktop.secrets\nExec=/bin/false\n"),
            ),
        ] {
            let services = dir.join("services");
            std::fs::create_dir_all(&services).unwrap();
            if let Some(service) = service {
                std::fs::write(services.join("secrets.service"), service).unwrap();
            }
            let config = dir.join("bus.conf");
            std::fs::write(
                &config,
                format!(
                    r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <servicedir>{}</servicedir>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>"#,
                    services.display()
                ),
            )
            .unwrap();
            let run = std::process::Command::new("dbus-run-session")
                .arg("--config-file")
                .arg(&config)
                .arg("--")
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "linux::native::tests::on_the_bus_it_was_started_on",
                ])
                .env(EXPECT, expected)
                .output();
            let _ = std::fs::remove_dir_all(&dir);
            let output = match run {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    eprintln!("skipped: dbus-run-session isn't installed here");
                    return;
                }
                run => run.unwrap(),
            };
            let said = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && said.contains("1 passed"),
                "{expected}: {said}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
