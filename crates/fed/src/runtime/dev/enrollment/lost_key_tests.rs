//! A join that was interrupted while it was being saved, and whose key for
//! sealed push messages is gone from the key store since. This app uses no such
//! key today, so the test makes a client that does.

use fed_core::identity::PublicKey;
use serde_json::json;
use tokio::sync::Notify;

use super::*;
use crate::secrets::CustodyItems;

/// A key store that answers, and has no sealing key.
struct Empty;

impl cortexkit_fed_client::enrollment::PushSealProvider for Empty {
    fn stage(&self) -> Result<PublicKey, StoreError> {
        unreachable!("no new key is made")
    }
    fn find_staged(&self, _: &str) -> Result<Option<PublicKey>, StoreError> {
        Ok(None)
    }
    fn active(&self) -> Result<Option<PublicKey>, StoreError> {
        Ok(None)
    }
    fn demote_active(&self) -> Result<(), StoreError> {
        Ok(())
    }
    fn activate(&self, _: &str) -> Result<(), StoreError> {
        unreachable!("there is no key to make active")
    }
    fn discard_staged(&self, _: &str) -> Result<(), StoreError> {
        Ok(())
    }
    fn prune_abandoned(&self, _: &[String]) -> Result<(), StoreError> {
        Ok(())
    }
    fn prune(&self, _: &str, _: Option<&str>, _: &[String]) -> Result<(), StoreError> {
        Ok(())
    }
}

#[tokio::test]
async fn a_join_whose_key_is_gone_is_given_up_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(FedStore::open(dir.path().join("fed.db")).unwrap());
    let item = |name| Arc::new(KeyItem::mock(name));
    let (secrets, ..) = Secrets::with_custody(store, || {
        Ok(CustodyItems {
            device_key: item("key"),
            token: item("token"),
            pending: item("pending"),
            transition: item("transition"),
            leave_marker: item("marker"),
        })
    })
    .unwrap();
    let secrets = Arc::new(secrets);
    let key = Arc::new(DeviceKeypair::generate().unwrap());
    let half_saved = json!({"push_seal_pubkey_hex": key.public().to_hex()});
    secrets
        .write_transition(half_saved.to_string().as_bytes())
        .unwrap();
    let keys = crate::signing_keys::tests::test_service_keys();
    let client = EnrollmentClient::new(
        secrets.clone(),
        secrets.clone(),
        key.clone(),
        key,
        Some(Arc::new(Empty)),
    )
    .with_signing_keys(keys.clone());
    let shared = Shared {
        app_version: None,
        state: watch::Sender::new(RuntimeState::Installing),
        deleted: watch::Sender::new(false),
        ended: watch::Sender::new(None),
        deletion_notices: watch::Sender::new(0),
        too_old: watch::Sender::new(None),
        proxy_fault: watch::Sender::new(None),
        key_unproven: watch::Sender::new(false),
        admission: Default::default(),
        cancel_ready: Notify::new(),
        collect_now: Notify::new(),
    };
    let runner = Runner {
        control_url: "https://service.invalid",
        client: &client,
        keys: &keys,
        secrets: &secrets,
        shared: &shared,
    };
    let ended = tokio::time::timeout(
        Duration::from_secs(8),
        runner.run(First::Resume(None), &mut None),
    )
    .await
    .expect("it never ended");
    let end = EnrollmentEnd::KeyLost;
    assert_eq!(
        ended,
        (RuntimeState::NotJoined { reason: Some(end) }, Ok(()))
    );
    assert!(secrets.read_transition().unwrap().is_none());
    assert_eq!(
        crate::desktop::ended_words(end),
        "This join can’t be finished, because part of its key is gone from the system’s key \
         store. Start again."
    );
}
