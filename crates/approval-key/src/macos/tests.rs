use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use p256::ecdsa::SigningKey;

use super::*;

struct FakeKeychain {
    biometry: AtomicBool,
    approval: Mutex<Option<Record>>,
}

impl Keychain for Arc<FakeKeychain> {
    fn can_use_group(&self, group: &str) -> bool {
        group == "EXAMPLE.approval-key-test"
    }

    fn biometry_available(&self) -> bool {
        self.biometry.load(Ordering::SeqCst)
    }

    fn find_approval(&self, _slot: &Slot, group: &str) -> Result<Record, KeyError> {
        assert_eq!(group, "EXAMPLE.approval-key-test");
        self.approval
            .lock()
            .unwrap()
            .clone()
            .ok_or(KeyError::Gone(KeyKind::Approval))
    }

    fn create_approval(
        &self,
        slot: &Slot,
        request: CreateApproval<'_>,
    ) -> Result<Record, KeyError> {
        assert_eq!(slot.service, "approval-key-test");
        assert_eq!(slot.account, "throwaway");
        assert_eq!(request.access_group, "EXAMPLE.approval-key-test");
        // SAFETY: Security provides this process-lifetime CFString.
        assert_eq!(request.token, unsafe { kSecAttrTokenIDSecureEnclave });
        assert_eq!(
            request.flags,
            SecAccessControlCreateFlags::PrivateKeyUsage
                | SecAccessControlCreateFlags::UserPresence
        );
        let public = SigningKey::random(&mut OsRng)
            .verifying_key()
            .to_encoded_point(false);
        let record = Record::Approval {
            public: ApprovalPublic::from_sec1(public.as_bytes().try_into().unwrap())?,
            guard: request.guard,
        };
        assert!(
            self.approval
                .lock()
                .unwrap()
                .replace(record.clone())
                .is_none()
        );
        Ok(record)
    }

    fn find_deposit(&self, _slot: &Slot, _group: &str) -> Result<DepositPublic, KeyError> {
        unreachable!("an approval lookup must not touch the deposit key")
    }

    fn create_deposit(
        &self,
        _slot: &Slot,
        _group: &str,
        _public: &DepositPublic,
        _private: &[u8; 32],
    ) -> Result<(), KeyError> {
        unreachable!("approval creation must not touch the deposit key")
    }

    fn delete(&self, _slot: &SlotId, _group: &str) -> Result<(), KeyError> {
        unreachable!("approval creation must not delete entries")
    }

    fn sign(
        &self,
        _slot: &Slot,
        _group: &str,
        _expected: &ApprovalPublic,
        _bytes: &[u8],
        _also: Option<&[u8]>,
        _reason: &str,
    ) -> Result<Signatures, KeyError> {
        unreachable!("approval creation must not sign")
    }
}

#[test]
fn creation_requests_enclave_and_user_presence_and_persists_the_creation_guard() {
    for (available, guard) in [
        (true, GuardKind::BiometryOrPassword),
        (false, GuardKind::PasswordOnly),
    ] {
        let keychain = Arc::new(FakeKeychain {
            biometry: AtomicBool::new(available),
            approval: Mutex::new(None),
        });
        let open = || KeyStore {
            calls: Arc::new(MacStore(keychain.clone())),
        };
        let slot = Slot::new(
            "approval-key-test",
            "throwaway",
            Some("EXAMPLE.approval-key-test".into()),
        );
        let created = open().make_approval_if_absent(&slot).unwrap();
        assert_eq!(created.form(), crate::KeyForm::P256);
        assert_eq!(created.guard(), guard);

        keychain.biometry.store(!available, Ordering::SeqCst);
        assert_eq!(open().find_approval(&slot).unwrap(), created);
        assert_eq!(open().make_approval_if_absent(&slot).unwrap(), created);
    }
}

#[test]
fn missing_or_unentitled_groups_never_look_gone() {
    let store = KeyStore {
        calls: Arc::new(MacStore(Arc::new(FakeKeychain {
            biometry: AtomicBool::new(true),
            approval: Mutex::new(None),
        }))),
    };
    for group in [None, Some("OTHERGROUP".into())] {
        let slot = Slot::new("approval-key-test", "throwaway", group);
        assert_eq!(store.find_approval(&slot), Err(KeyError::StoreUnavailable));
        assert_eq!(
            store.make_approval_if_absent(&slot),
            Err(KeyError::StoreUnavailable)
        );
        assert_eq!(
            store.delete(&slot, KeyKind::Approval),
            Err(KeyError::StoreUnavailable)
        );
    }
}
