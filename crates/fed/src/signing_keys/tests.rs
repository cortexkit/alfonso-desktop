use std::{
    collections::VecDeque,
    sync::atomic::{AtomicUsize, Ordering},
};

use cortexkit_fed_client::cortexkit_trust::{Purpose, issuer::signing_input};
use fed_core::identity::{CloudSigner, DeviceKeypair};
use serde_json::{Value, json};

use super::*;

/// The key the recorded samples are signed with, as their README gives it.
const SAMPLE_ROOT: [u8; 32] = [
    0xb7, 0x5f, 0x09, 0x87, 0x50, 0x19, 0x25, 0xfd, 0xea, 0x10, 0x82, 0x43, 0xc4, 0x18, 0x69, 0x54,
    0x97, 0x72, 0x97, 0x9c, 0x69, 0xbc, 0x2a, 0x37, 0xda, 0xf3, 0x10, 0xa7, 0xf9, 0x5d, 0x18, 0x99,
];

pub(crate) fn sample_root() -> TrustRoot {
    TrustRoot {
        key_id: "fleet-test-root-1".into(),
        public_key: VerifyingKey::from_bytes(&SAMPLE_ROOT).unwrap(),
    }
}

/// The signed list in the recorded reply `name`.
pub(crate) fn sample(name: &str) -> String {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/trust-keys-get-v1/"
    );
    let reply: Value =
        serde_json::from_slice(&std::fs::read(format!("{folder}{name}")).unwrap()).unwrap();
    reply["envelope"].as_str().unwrap().to_owned()
}

/// Keys of a test's own, since nobody has the private ones of the samples.
pub(crate) struct Issuer {
    root: DeviceKeypair,
    certifier: DeviceKeypair,
}

pub(crate) const CERTIFIER: &str = "account-key-1";

/// The stand-in account service signs its own replies. It must not depend
/// on an enrollment mode that the desktop never uses.
pub(crate) fn test_service_issuer() -> &'static Issuer {
    static ISSUER: std::sync::OnceLock<Issuer> = std::sync::OnceLock::new();
    ISSUER.get_or_init(Issuer::new)
}

pub(crate) fn test_service_keys() -> Arc<SigningKeys> {
    let issuer = test_service_issuer();
    let (call, _) = service([Ok(issuer.list(1, Some("active")))]);
    SigningKeys::new(call, Some(issuer.root()))
}

pub(crate) fn with_offline_service(issuer: &Issuer) -> Arc<SigningKeys> {
    let (call, _) = service([Err("older service".into())]);
    SigningKeys::with_first_list(
        call,
        Some(issuer.root()),
        issuer.list(1, Some("active")).as_bytes(),
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Issuer {
    pub(crate) fn new() -> Self {
        Self {
            root: DeviceKeypair::generate().unwrap(),
            certifier: DeviceKeypair::generate().unwrap(),
        }
    }

    pub(crate) fn root(&self) -> TrustRoot {
        TrustRoot {
            key_id: ROOT_KEY_ID.into(),
            public_key: VerifyingKey::from_bytes(&CloudSigner::public_key(&self.root).unwrap())
                .unwrap(),
        }
    }

    /// List number `seq`, on which the key that certifies accounts has `state`.
    /// Without one, the list doesn't have that key.
    pub(crate) fn list(&self, seq: u64, state: Option<&str>) -> String {
        let other = DeviceKeypair::from_secret_bytes(&[[1; 1].as_slice(), &[7; 64]].concat());
        let mut keys = vec![json!({
            "purpose": "device-record",
            "key_id": "fed-cloud-v1",
            "public_key": other.unwrap().cloud_signing_public_hex().unwrap(),
            "state": "active",
        })];
        keys.extend(state.map(|state| {
            json!({
                "purpose": "account-key",
                "key_id": CERTIFIER,
                "public_key": self.certifier.cloud_signing_public_hex().unwrap(),
                "state": state,
            })
        }));
        let document = json!({
            "format": "cortexkit-keys/v1",
            "seq": seq,
            "issued_at": "2026-12-01T00:00:00Z",
            "keys": keys,
        })
        .to_string();
        let signature = self.root.sign(&signing_input(document.as_bytes())).unwrap();
        json!({
            "document": document,
            "key_id": ROOT_KEY_ID,
            "signature": hex(signature.as_ref()),
        })
        .to_string()
    }

    /// The certificate that `account` signs with the key `public_key`, which
    /// goes by `key_id`.
    pub(crate) fn certificate(&self, account: &str, key_id: &str, public_key: &str) -> Value {
        // The members' order is part of the signed form.
        let document = format!(
            r#"{{"account_id":"{account}","format":"ck-account-key/v1","key_id":"{key_id}","public_key":"{public_key}"}}"#
        );
        let digest = signing_input(document.as_bytes());
        let mut message = b"ck-account-key/v1\0".to_vec();
        message.extend_from_slice(&digest[digest.len() - 32..]);
        json!({
            "document": document,
            "key_id": CERTIFIER,
            "signature": hex(self.certifier.sign(&message).unwrap().as_ref()),
        })
    }
}

/// A service that gives these answers in turn, and the last of them from then
/// on, with how often it was asked.
pub(crate) fn service(
    answers: impl IntoIterator<Item = Result<String, String>>,
) -> (KeyListCall, Arc<AtomicUsize>) {
    let answers: Mutex<VecDeque<_>> = Mutex::new(answers.into_iter().collect());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let call: KeyListCall = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        let mut answers = answers.lock().unwrap();
        let answer = if answers.len() > 1 {
            answers.pop_front()
        } else {
            answers.front().cloned()
        };
        Box::pin(std::future::ready(answer.expect("an answer")))
    });
    (call, asked)
}

/// The list that CortexKit published verifies with the key in this app, and
/// names the key that certifies accounts.
#[tokio::test]
async fn the_published_list_verifies_with_the_shipped_root() {
    let (call, asked) = service([
        Err("older service".into()),
        Ok("unreadable".into()),
        Ok(String::from_utf8(FIRST_LIST.to_vec()).unwrap()),
    ]);
    let keys = SigningKeys::shipped(call);
    for step in 0..=3 {
        let list = keys.stored().await.expect("a verified list");
        assert_eq!(list.seq(), 1);
        assert!(list.for_new(&Purpose::AccountKey, CERTIFIER).is_ok());
        assert_eq!(asked.load(Ordering::Relaxed), step);
        if step < 3 {
            assert!(keys.refreshed().await.is_some());
        }
    }
}

#[tokio::test]
async fn a_later_withdrawal_survives_an_older_or_unavailable_service() {
    let issuer = Issuer::new();
    let first = issuer.list(2, Some("active"));
    let (call, _) = service([
        Ok(issuer.list(1, Some("active"))),
        Ok(issuer.list(3, Some("compromised"))),
        Ok(first.clone()),
        Err("unavailable".into()),
    ]);
    let keys = SigningKeys::with_first_list(call, Some(issuer.root()), first.as_bytes());
    for (seq, active) in [(2, true), (3, false), (3, false), (3, false)] {
        let list = keys.refreshed().await.unwrap();
        assert_eq!(list.seq(), seq);
        assert_eq!(
            list.for_new(&Purpose::AccountKey, CERTIFIER).is_ok(),
            active
        );
    }
}

#[test]
fn the_samples_root_key_is_never_the_shipped_one() {
    let readme = include_str!("../../../../fixtures/trust-keys-get-v1/README.md");
    assert!(
        readme.contains(&hex(&SAMPLE_ROOT)),
        "it is the samples' key"
    );
    assert_ne!(ROOT_PUBLIC_KEY, SAMPLE_ROOT);
    assert_ne!(ROOT_KEY_ID, sample_root().key_id);
}

#[tokio::test]
async fn the_recorded_lists_verify_with_their_own_root_only() {
    for name in [
        "reply-refresh-advanced.json",
        "reply-refresh-unchanged.json",
        "reply-refresh-failed.json",
    ] {
        let keys = SigningKeys::new(service([Ok(sample(name))]).0, Some(sample_root()));
        assert!(keys.look(&mut None).await, "{name}");
        assert_eq!(keys.stored().await.unwrap().seq(), 1);

        let keys = SigningKeys::new(service([Ok(sample(name))]).0, Some(Issuer::new().root()));
        let mut said = None;
        assert!(!keys.look(&mut said).await, "{name}");
        assert!(keys.stored().await.is_none());
        assert_eq!(
            said.as_deref(),
            Some("the list doesn’t verify (wrong_root)")
        );
    }
}

/// A key withdrawn since would count again on an older list.
#[tokio::test]
async fn an_older_list_never_replaces_a_newer_one() {
    let issuer = Issuer::new();
    let (call, _) = service([
        Ok(issuer.list(2, Some("compromised"))),
        Ok(issuer.list(1, Some("active"))),
        Err("away".into()),
        Ok(issuer.list(3, Some("compromised"))),
    ]);
    let keys = SigningKeys::new(call, Some(issuer.root()));
    for (seq, why) in [
        (2, None),
        (
            2,
            Some("the service’s list doesn’t follow the last (older_list)"),
        ),
        (2, Some("away")),
        (3, None),
    ] {
        let mut said = None;
        assert!(keys.look(&mut said).await);
        assert_eq!(keys.held().unwrap().seq(), seq);
        assert_eq!(said.as_deref(), why);
    }
}
