use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

use super::*;

struct Harness {
    dir: tempfile::TempDir,
    token: Arc<KeyItem>,
    pending: Arc<KeyItem>,
    transition: Arc<KeyItem>,
}

impl Harness {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            token: Arc::new(KeyItem::mock(TOKEN)),
            pending: Arc::new(KeyItem::mock(PENDING)),
            transition: Arc::new(KeyItem::mock(TRANSITION)),
        }
    }

    fn open(&self) -> Secrets {
        Secrets::with_items(
            Arc::new(FedStore::open(self.dir.path().join("fed.db")).unwrap()),
            Arc::clone(&self.token),
            Arc::clone(&self.pending),
            Arc::clone(&self.transition),
        )
    }
}

impl cortexkit_fed_client::store_rules::StoreFiles for Harness {
    type Store = Secrets;

    fn open(&self) -> Arc<Secrets> {
        Arc::new(Harness::open(self))
    }
}

cortexkit_fed_client::store_tests!(CredentialStore, Harness::new());

fn token(account: &str, version: u8) -> String {
    let claims = serde_json::json!({ "account_id": account, "test_version": version });
    format!("{}.seal", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

fn pin(id: &str) -> AccountSigningKeyPin {
    AccountSigningKeyPin {
        key_id: id.into(),
        ed25519_pubkey_hex: "02".repeat(32),
    }
}

#[test]
fn enrollment_secrets_replace_and_delete_independently() {
    let harness = Harness::new();
    let secrets = harness.open();
    assert!(secrets.read_pending().unwrap().is_none());
    assert!(secrets.read_transition().unwrap().is_none());
    assert!(!secrets.renewal_blocked().unwrap());
    secrets.delete_pending().unwrap();
    secrets.delete_transition().unwrap();
    secrets.write_pending(b"earlier pending").unwrap();
    secrets.write_transition(b"earlier transition").unwrap();
    secrets.write_pending(b"later pending").unwrap();
    secrets.write_transition(b"later transition").unwrap();
    drop(secrets);

    let secrets = harness.open();
    assert_eq!(
        secrets.read_pending().unwrap().as_deref(),
        Some(b"later pending".as_slice())
    );
    assert_eq!(
        secrets.read_transition().unwrap().as_deref(),
        Some(b"later transition".as_slice())
    );
    assert!(secrets.renewal_blocked().unwrap());
    harness
        .pending
        .set_mock_error(keyring::Error::NoStorageAccess(
            "mock service offline".into(),
        ));
    assert!(secrets.renewal_blocked().is_err());
    secrets.delete_pending().unwrap();
    assert!(!secrets.renewal_blocked().unwrap());
    assert_eq!(
        secrets.read_transition().unwrap().as_deref(),
        Some(b"later transition".as_slice())
    );
    secrets.delete_transition().unwrap();
    drop(secrets);
    let secrets = harness.open();
    assert!(secrets.read_pending().unwrap().is_none());
    assert!(secrets.read_transition().unwrap().is_none());
    secrets.delete_pending().unwrap();
    secrets.delete_transition().unwrap();
}

#[test]
fn marking_a_submission_records_each_key_only_once() {
    let harness = Harness::new();
    let secrets = harness.open();
    let key = "01".repeat(32);
    secrets.mark_enrollment_submission(&key).unwrap();
    secrets.mark_enrollment_submission(&key).unwrap();
    assert_eq!(secrets.uncertain_enrollment_keys().unwrap(), [key]);
}

#[test]
fn clearing_a_submission_removes_only_that_key() {
    let harness = Harness::new();
    let secrets = harness.open();
    let cleared = "01".repeat(32);
    let uncertain = "02".repeat(32);
    secrets.mark_enrollment_submission(&cleared).unwrap();
    secrets.mark_enrollment_submission(&uncertain).unwrap();
    secrets.clear_enrollment_submission(&cleared).unwrap();
    secrets.clear_enrollment_submission(&cleared).unwrap();
    assert_eq!(secrets.uncertain_enrollment_keys().unwrap(), [uncertain]);
}

#[test]
fn listing_submissions_survives_reopen_and_account_reset() {
    let harness = Harness::new();
    let first = "01".repeat(32);
    let second = "02".repeat(32);
    {
        let secrets = harness.open();
        secrets.mark_enrollment_submission(&second).unwrap();
        secrets.mark_enrollment_submission(&first).unwrap();
    }
    let secrets = harness.open();
    let expected = [first, second];
    assert_eq!(secrets.uncertain_enrollment_keys().unwrap(), expected);
    secrets.store.reset().unwrap();
    assert_eq!(secrets.uncertain_enrollment_keys().unwrap(), expected);
}

#[test]
fn interrupted_sign_in_never_serves_a_split_credential() {
    let harness = Harness::new();
    let secrets = harness.open();
    assert!(secrets.renewal_token().is_err());
    assert!(secrets.account_pin().unwrap().is_none());
    let original = token("account one", 1);
    let original_pin = pin("one");
    secrets
        .publish_sign_in(original.clone(), original_pin.clone())
        .unwrap();
    drop(secrets);

    let secrets = harness.open();
    assert_eq!(secrets.renewal_token().unwrap(), original);
    let next = token("account two", 1);
    let next_pin = pin("two");
    secrets.store.write(|tx| tx.execute_batch(
        "CREATE TRIGGER refuse_pin_update BEFORE UPDATE ON account_pin BEGIN SELECT RAISE(ABORT, 'test rollback'); END;"
    ).map_err(backend)).unwrap();
    assert!(
        secrets
            .publish_sign_in(next.clone(), next_pin.clone())
            .is_err()
    );
    assert!(secrets.read_token().unwrap().unwrap().device_token.as_str() == next);
    drop(secrets);

    let secrets = harness.open();
    assert_eq!(
        secrets.account_pin().unwrap(),
        Some(("account one".into(), original_pin))
    );
    assert_eq!(
        secrets.renewal_token().unwrap_err().to_string(),
        BINDING_ERROR
    );
    secrets
        .store
        .write(|tx| {
            tx.execute_batch("DROP TRIGGER refuse_pin_update")
                .map_err(backend)
        })
        .unwrap();
    secrets
        .publish_sign_in(next.clone(), next_pin.clone())
        .unwrap();
    assert_eq!(secrets.renewal_token().unwrap(), next);
    assert_eq!(
        secrets.account_pin().unwrap(),
        Some(("account two".into(), next_pin))
    );
    secrets.store.reset().unwrap();
    assert!(secrets.account_pin().unwrap().is_none());
    assert_eq!(
        secrets.renewal_token().unwrap_err().to_string(),
        BINDING_ERROR
    );
}

#[test]
fn renewal_compares_and_durably_replaces_only_the_bearer() {
    let harness = Harness::new();
    let secrets = harness.open();
    let original = token("account", 1);
    let renewed = token("account", 2);
    let wrong_account = token("another account", 2);
    let pin = pin("one");
    secrets
        .publish_sign_in(original.clone(), pin.clone())
        .unwrap();
    assert!(!secrets.renew("stale", renewed.clone()).unwrap());
    assert!(secrets.renew(&original, wrong_account).is_err());
    assert_eq!(secrets.renewal_token().unwrap(), original);
    assert!(secrets.renew(&original, renewed.clone()).unwrap());
    drop(secrets);

    let secrets = harness.open();
    assert_eq!(secrets.renewal_token().unwrap(), renewed);
    assert_eq!(
        secrets.account_pin().unwrap(),
        Some(("account".into(), pin))
    );
    assert!(!secrets.renew(&original, token("account", 3)).unwrap());
    assert_eq!(secrets.renewal_token().unwrap(), renewed);
}

#[test]
fn a_failed_renewal_retries_exactly_unless_sign_in_supersedes_it() {
    let harness = Harness::new();
    let secrets = harness.open();
    let initial = token("account", 1);
    let replacement = token("account", 2);
    let pin = pin("one");
    secrets
        .publish_sign_in(initial.clone(), pin.clone())
        .unwrap();
    harness.token.reject_next_write();
    assert!(secrets.renew(&initial, replacement.clone()).is_err());
    assert_eq!(harness.open().renewal_token().unwrap(), initial);
    secrets.persist_renewal().unwrap();
    assert_eq!(harness.open().renewal_token().unwrap(), replacement);

    harness.token.reject_next_write();
    assert!(secrets.renew(&replacement, token("account", 3)).is_err());
    let other = harness.open();
    other.publish_sign_in(replacement.clone(), pin).unwrap();
    secrets.persist_renewal().unwrap();
    assert_eq!(harness.open().renewal_token().unwrap(), replacement);
}

#[test]
fn a_failed_sign_in_keeps_the_renewal_that_still_has_to_be_saved() {
    let harness = Harness::new();
    let secrets = harness.open();
    let initial = token("account", 1);
    let renewed = token("account", 2);
    secrets
        .publish_sign_in(initial.clone(), pin("one"))
        .unwrap();
    harness.token.reject_next_write();
    assert!(secrets.renew(&initial, renewed.clone()).is_err());
    harness.token.reject_next_write();
    assert!(
        secrets
            .publish_sign_in(token("account", 3), pin("one"))
            .is_err()
    );
    secrets.persist_renewal().unwrap();
    assert!(
        harness.open().renewal_token().unwrap() == renewed,
        "a sign-in that saved nothing discarded the renewed token"
    );
}

#[test]
fn renewal_upgrades_an_unbound_legacy_token_record() {
    let harness = Harness::new();
    let secrets = harness.open();
    let original = token("account", 1);
    let renewed = token("account", 2);
    let pin = pin("one");
    secrets
        .publish_sign_in(original.clone(), pin.clone())
        .unwrap();
    let legacy = serde_json::json!({ "device_token": original });
    harness.token.write(legacy.to_string().as_bytes()).unwrap();
    assert_eq!(secrets.renewal_token().unwrap(), original);
    assert!(secrets.renew(&original, renewed.clone()).unwrap());
    let replacement = secrets.read_token().unwrap().unwrap();
    assert_eq!(
        replacement.pin_digest,
        Some(credential_pin_digest("account", &pin))
    );
    assert_eq!(harness.open().renewal_token().unwrap(), renewed);
}

#[test]
fn credential_binding_distinguishes_absence_mismatch_and_read_failure() {
    let harness = Harness::new();
    let secrets = harness.open();
    assert_eq!(secrets.credential_binding().unwrap(), None);
    secrets
        .publish_sign_in(token("account", 1), pin("original"))
        .unwrap();
    assert_eq!(secrets.credential_binding().unwrap(), Some(true));
    harness
        .token
        .set_mock_error(keyring::Error::NoStorageAccess(
            "mock service offline".into(),
        ));
    assert!(secrets.credential_binding().is_err());

    secrets
        .store
        .write(|tx| {
            tx.execute_batch("UPDATE account_pin SET key_id = 'different'")
                .map_err(backend)
        })
        .unwrap();
    assert_eq!(secrets.credential_binding().unwrap(), Some(false));
    secrets.store.reset().unwrap();
    assert_eq!(secrets.credential_binding().unwrap(), Some(false));
}

#[test]
fn failed_credential_delete_discards_queued_renewal() {
    let harness = Harness::new();
    let secrets = harness.open();
    let original = token("account", 1);
    secrets
        .publish_sign_in(original.clone(), pin("original"))
        .unwrap();
    harness.token.reject_next_write();
    assert!(secrets.renew(&original, token("account", 2)).is_err());
    harness
        .token
        .set_mock_error(keyring::Error::NoStorageAccess(
            "mock service offline".into(),
        ));
    assert!(secrets.delete_credential().is_err());
    secrets.persist_renewal().unwrap();
    assert!(harness.open().renewal_token().unwrap() == original);

    secrets.delete_credential().unwrap();
    secrets.delete_credential().unwrap();
    assert_eq!(harness.open().credential_binding().unwrap(), None);
}

#[test]
fn custody_factory_reopens_with_the_same_five_items() {
    use crate::device_key;

    let harness = Harness::new();
    let device_key = Arc::new(KeyItem::mock(device_key::ACCOUNT));
    let leave_marker = Arc::new(KeyItem::mock("leave-marker"));
    let open = || {
        let store = Arc::new(FedStore::open(harness.dir.path().join("fed.db")).unwrap());
        Secrets::with_custody(store, || {
            Ok(CustodyItems {
                device_key: Arc::clone(&device_key),
                token: Arc::clone(&harness.token),
                pending: Arc::clone(&harness.pending),
                transition: Arc::clone(&harness.transition),
                leave_marker: Arc::clone(&leave_marker),
            })
        })
        .unwrap()
    };

    let (secrets, key, marker) = open();
    assert!(Arc::ptr_eq(&secrets.token, &harness.token));
    assert!(Arc::ptr_eq(&secrets.pending, &harness.pending));
    assert!(Arc::ptr_eq(&secrets.transition, &harness.transition));
    let public = device_key::load_or_create(&key).unwrap().public();
    marker.write(b"leaving").unwrap();
    drop((secrets, key, marker));

    let (_, key, marker) = open();
    assert_eq!(device_key::load(&key).unwrap().unwrap().public(), public);
    assert!(marker.read().unwrap().is_some());
}
