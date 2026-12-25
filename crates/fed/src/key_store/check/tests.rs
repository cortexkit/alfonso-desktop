use std::{collections::BTreeMap, sync::mpsc};

use super::*;
use crate::key_store::Change;

/// What the account keeps in the key store, by its names there.
const ACCOUNT: [&str; 5] = [
    "device-key",
    "device-token",
    "pending-enrollment",
    "enrollment-transition",
    "leave-marker",
];
const SOON: Duration = Duration::from_millis(60);
const PLENTY: Duration = Duration::from_secs(20);

/// Stands in for the system's key store: one item per name, with the
/// account's in it, and the numbers of its own checks.
#[derive(Clone)]
struct StandIn(Arc<Mutex<BTreeMap<String, Arc<KeyItem>>>>, &'static Numbers);

impl StandIn {
    fn new() -> Self {
        let store = Self(Arc::default(), Box::leak(Box::default()));
        for name in ACCOUNT {
            store.item(name).write(name.as_bytes()).unwrap();
        }
        store
    }

    fn item(&self, name: &str) -> Arc<KeyItem> {
        let mut items = self.0.lock().unwrap();
        let new = || Arc::new(KeyItem::mock(name));
        items.entry(name.into()).or_insert_with(new).clone()
    }

    /// One check of this store, whose item `prepare` readies first.
    async fn check(
        &self,
        limit: Duration,
        prepare: impl FnOnce(&Arc<KeyItem>) + Send + 'static,
    ) -> Result<(), KeyStoreFailure> {
        let store = self.clone();
        let open = move |name: &str| {
            let item = store.item(name);
            prepare(&item);
            Ok(item)
        };
        check(open, self.1, limit).await
    }

    /// Whether every item but the account's is empty.
    fn is_clean(&self) -> bool {
        let items = self.0.lock().unwrap();
        items
            .iter()
            .filter(|(name, _)| !ACCOUNT.contains(&name.as_str()))
            .all(|(_, item)| item.read().unwrap().is_none())
    }

    /// The check opened an item of its own, left nothing in it, and asked the
    /// store nothing about the account's.
    fn assert_untouched(&self) {
        assert!(self.is_clean(), "the check left something behind");
        let items = self.0.lock().unwrap();
        assert!(items.len() > ACCOUNT.len(), "the check used no item");
        for name in ACCOUNT {
            let item = &items[name];
            assert_eq!(item.calls(), 1, "{name} was only written by this test");
            assert_eq!(item.read().unwrap().unwrap().as_slice(), name.as_bytes());
        }
    }
}

/// An error as the keyring library hands it on: it prints as `text`.
struct Printed(&'static str);

impl fmt::Debug for Printed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl fmt::Display for Printed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a system error")
    }
}

impl std::error::Error for Printed {}

fn failure(text: &'static str) -> keyring::Error {
    keyring::Error::PlatformFailure(Box::new(Printed(text)))
}

fn no_access(text: &'static str) -> keyring::Error {
    keyring::Error::NoStorageAccess(Box::new(Printed(text)))
}

#[tokio::test]
async fn a_key_store_that_works_passes_and_keeps_nothing() {
    let store = StandIn::new();
    for _ in 0..2 {
        assert_eq!(store.check(PLENTY, |_| {}).await, Ok(()));
    }
    store.assert_untouched();
}

#[tokio::test]
async fn a_missing_or_locked_key_store_is_told_apart_and_keeps_nothing() {
    for (error, expected) in [
        (
            failure(
                "Dbus(D-Bus error: The name org.freedesktop.secrets was not provided by any \
                 .service files (org.freedesktop.DBus.Error.ServiceUnknown))",
            ),
            KeyStoreFailure::NoService,
        ),
        (
            failure(
                "Dbus(D-Bus error: Failed to connect to socket /run/user/1000/bus \
                 (org.freedesktop.DBus.Error.FileNotFound))",
            ),
            KeyStoreFailure::NoService,
        ),
        (
            failure("Dbus(D-Bus error: no luck (org.freedesktop.DBus.Error.Spawn.ExecFailed))"),
            KeyStoreFailure::NoService,
        ),
        (no_access("NoResult"), KeyStoreFailure::NoDefaultStore),
        (no_access("Locked"), KeyStoreFailure::Refused),
        (no_access("Prompt"), KeyStoreFailure::Refused),
        (
            failure(
                "Dbus(D-Bus error: Cannot create an item in a locked collection \
                 (org.freedesktop.Secret.Error.IsLocked))",
            ),
            KeyStoreFailure::Refused,
        ),
        (
            failure("Dbus(D-Bus error: not allowed (org.freedesktop.DBus.Error.AccessDenied))"),
            KeyStoreFailure::Refused,
        ),
        (failure("a Keychain error"), KeyStoreFailure::Refused),
    ] {
        let store = StandIn::new();
        let said = format!("{error:?}");
        let answer = store.check(PLENTY, move |item| item.set_mock_error(error));
        assert_eq!(answer.await, Err(expected), "{said}");
        store.assert_untouched();
    }
}

#[tokio::test]
async fn a_store_that_takes_an_item_and_loses_it_fails_the_check() {
    let store = StandIn::new();
    let answer = store.check(PLENTY, |item| {
        let same = item.clone();
        item.before_next(Change::Read, move || same.delete().unwrap());
    });
    assert_eq!(answer.await, Err(KeyStoreFailure::NotKept));
    store.assert_untouched();
}

#[tokio::test]
async fn an_item_that_cannot_be_deleted_fails_the_check_and_goes_with_the_next() {
    let store = StandIn::new();
    let answer = store.check(PLENTY, |item| {
        let same = item.clone();
        item.before_next(Change::Delete, move || {
            same.set_mock_error(no_access("Locked"));
        });
    });
    assert_eq!(answer.await, Err(KeyStoreFailure::Refused));
    assert_eq!(store.check(PLENTY, |_| {}).await, Ok(()));
    store.assert_untouched();
}

#[tokio::test]
async fn a_key_store_that_answers_after_a_while_passes() {
    let store = StandIn::new();
    let answer = store.check(PLENTY, |item| {
        // As long as the person needs to unlock it.
        item.before_next(Change::Write, || std::thread::sleep(SOON));
    });
    assert_eq!(answer.await, Ok(()));
    store.assert_untouched();
}

/// The store lets the check write long after nobody waits for it any more,
/// and a check begun meanwhile isn't disturbed by it.
#[tokio::test]
async fn a_key_store_that_never_answers_ends_the_wait_and_keeps_nothing() {
    let store = StandIn::new();
    let (unlock, unlocked) = mpsc::channel::<()>();
    let (deleting, deleted) = mpsc::channel::<Arc<KeyItem>>();
    let answer = store.check(SOON, move |item| {
        let same = item.clone();
        item.before_next(Change::Write, move || {
            let _ = unlocked.recv();
            same.before_next(Change::Delete, {
                let same = same.clone();
                move || deleting.send(same).unwrap()
            });
        });
    });
    assert_eq!(answer.await, Err(KeyStoreFailure::NoAnswer));
    assert!(store.is_clean(), "nothing was written yet");
    assert_eq!(store.check(PLENTY, |_| {}).await, Ok(()));

    unlock.send(()).unwrap();
    let item = tokio::task::spawn_blocking(move || deleted.recv_timeout(PLENTY))
        .await
        .unwrap()
        .expect("the late check deletes what it wrote");
    for _ in 0..200 {
        if item.read().unwrap().is_none() {
            store.assert_untouched();
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the late check left its item behind");
}

#[test]
fn the_log_names_each_kind_and_no_value() {
    let said = [
        KeyStoreFailure::NoService,
        KeyStoreFailure::NoDefaultStore,
        KeyStoreFailure::Refused,
        KeyStoreFailure::NoAnswer,
        KeyStoreFailure::NotKept,
    ]
    .map(|failure| failure.to_string());
    let kinds: std::collections::BTreeSet<_> = said.iter().collect();
    assert_eq!(kinds.len(), said.len());
}

/// The errors above are written down by hand. This one comes from the real
/// library, in a second run of this test that is given no D-Bus to connect
/// to. Programs reach a Linux key store only through D-Bus, so the run
/// touches none either.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_real_library_without_a_bus_reads_as_no_service() {
    const SECOND: &str = "ALFONSO_FED_TEST_WITHOUT_BUS";
    if std::env::var_os(SECOND).is_some() {
        assert_eq!(check_key_store().await, Err(KeyStoreFailure::NoService));
        return;
    }
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "key_store::check::tests::the_real_library_without_a_bus_reads_as_no_service",
        ])
        .env(SECOND, "1")
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success(), "{said}");
    assert!(said.contains("1 passed"), "{said}");
}
