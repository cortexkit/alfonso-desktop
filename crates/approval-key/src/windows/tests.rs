use std::sync::Mutex;

use rsa::{Pkcs1v15Sign, RsaPrivateKey, pkcs8::EncodePublicKey};

use super::*;
use crate::{KeyForm, sign_desktop_approval_bytes};

const WINDOW: WindowId = WindowId { Value: 13 };

#[derive(Default)]
struct Saved {
    hello: Option<RsaPrivateKey>,
    /// What Windows answers when asked for Windows Hello, where it isn't set
    /// up or the question itself fails.
    without_hello: Option<Result<bool, KeyError>>,
    deposit_record: Option<Vec<u8>>,
    private_name: Option<String>,
    writes: usize,
    fail_commit: bool,
    fail_rollback: bool,
}

impl System for Arc<Mutex<Saved>> {
    fn hello_is_set_up(&self) -> Result<bool, KeyError> {
        self.lock().unwrap().without_hello.unwrap_or(Ok(true))
    }

    fn find_approval(&self, _name: &str) -> Result<ApprovalPublic, KeyError> {
        fake_public(
            self.lock()
                .unwrap()
                .hello
                .as_ref()
                .ok_or(KeyError::Gone(KeyKind::Approval))?,
        )
    }

    fn create_approval(&self, _name: &str, window: WindowId) -> Result<ApprovalPublic, KeyError> {
        assert_eq!(window, WINDOW);
        let secret = RsaPrivateKey::new(&mut OsRng, 2048).map_err(|_| KeyError::Backend)?;
        let public = fake_public(&secret)?;
        assert!(self.lock().unwrap().hello.replace(secret).is_none());
        Ok(public)
    }

    fn delete_approval(&self, _name: &str) -> Result<(), KeyError> {
        self.lock().unwrap().hello = None;
        Ok(())
    }

    fn sign(
        &self,
        _name: &str,
        window: WindowId,
        public: &ApprovalPublic,
        bytes: &[u8],
    ) -> Result<Vec<u8>, KeyError> {
        assert_eq!(window, WINDOW);
        let state = self.lock().unwrap();
        let key = state
            .hello
            .as_ref()
            .ok_or(KeyError::Gone(KeyKind::Approval))?;
        if &fake_public(key)? != public {
            return Err(KeyError::Backend);
        }
        key.sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(bytes))
            .map_err(|_| KeyError::Backend)
    }

    fn read_deposit_record(&self, _slot: &str) -> Result<Option<Vec<u8>>, KeyError> {
        Ok(self.lock().unwrap().deposit_record.clone())
    }

    fn write_deposit_record(&self, _slot: &str, bytes: &[u8]) -> Result<(), KeyError> {
        let mut saved = self.lock().unwrap();
        saved.writes += 1;
        if saved.fail_commit && bytes[1] == COMMITTED {
            return Err(KeyError::Backend);
        }
        saved.deposit_record = Some(bytes.to_vec());
        Ok(())
    }

    fn write_deposit_secret(&self, name: &str, private: &[u8; 32]) -> Result<(), KeyError> {
        let mut saved = self.lock().unwrap();
        let secret = StaticSecret::from(*private);
        let public = PublicKey::from(&secret);
        let record = saved.deposit_record.as_ref().unwrap();
        // Compare without printing key bytes on failure.
        assert!(record[1] == STAGED && &record[2..] == public.as_bytes());
        saved.writes += 1;
        assert!(saved.private_name.replace(name.to_owned()).is_none());
        Ok(())
    }

    fn delete_deposit_secret(&self, name: &str) -> Result<(), KeyError> {
        let mut saved = self.lock().unwrap();
        if saved.fail_rollback {
            return Err(KeyError::Backend);
        }
        if let Some(old) = &saved.private_name {
            assert_eq!(old, name);
        }
        saved.private_name = None;
        Ok(())
    }

    fn delete_deposit_record(&self, _slot: &str) -> Result<(), KeyError> {
        let mut saved = self.lock().unwrap();
        assert!(saved.private_name.is_none());
        saved.deposit_record = None;
        Ok(())
    }
}

fn fake_public(key: &RsaPrivateKey) -> Result<ApprovalPublic, KeyError> {
    let spki = key
        .to_public_key()
        .to_public_key_der()
        .map_err(|_| KeyError::Backend)?;
    ApprovalPublic::from_spki(spki.as_bytes().to_vec())
}

fn fake_open(saved: &Arc<Mutex<Saved>>) -> KeyStore {
    KeyStore {
        calls: Arc::new(WindowsStore {
            system: saved.clone(),
            window: WINDOW,
        }),
    }
}

#[test]
fn synthetic_hello_uses_the_caller_window_and_returns_a_raw_rsa_signature() {
    let saved = Arc::new(Mutex::new(Saved::default()));
    let slot = Slot::new("approval-key-test", "hello", None);
    let store = fake_open(&saved);
    let made = store.make_approval_if_absent(&slot).unwrap();
    let reopened = fake_open(&saved).find_approval(&slot).unwrap();
    assert_eq!(made, reopened);
    assert_eq!(reopened.form(), KeyForm::Rsa2048);
    assert_eq!(reopened.guard(), GuardKind::WindowsHello);
    let signature = sign_desktop_approval_bytes(&store, &made, b"synthetic", "Test prompt", |_| {
        panic!("the Windows backend must call Windows Hello, not a supplied callback")
    })
    .unwrap();
    assert_eq!(signature.len(), 256);
    assert!(made.public().verify(b"synthetic", &signature));
    assert!(!made.public().verify(b"other", &signature));
    store.delete(&slot, KeyKind::Approval).unwrap();
    assert_eq!(
        store.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );
}

#[test]
fn a_missing_private_credential_does_not_make_public_lookup_replace_it() {
    let saved = Arc::new(Mutex::new(Saved::default()));
    let slot = Slot::new("approval-key-test", "externally-removed-secret", None);
    let made = fake_open(&saved).make_deposit_if_absent(&slot).unwrap();
    saved.lock().unwrap().private_name = None;
    assert_eq!(fake_open(&saved).find_deposit(&slot).unwrap(), made);
    assert_eq!(
        fake_open(&saved).make_deposit_if_absent(&slot).unwrap(),
        made
    );
    let state = saved.lock().unwrap();
    assert_eq!(state.writes, 3);
    assert!(state.private_name.is_none());
}

#[test]
fn a_failed_commit_rolls_back_or_leaves_an_unusable_staged_record() {
    for (fail_rollback, expected) in [
        (false, KeyError::Gone(KeyKind::Deposit)),
        (true, KeyError::HalfMade(KeyKind::Deposit)),
    ] {
        let saved = Arc::new(Mutex::new(Saved {
            fail_commit: true,
            fail_rollback,
            ..Saved::default()
        }));
        let store = fake_open(&saved);
        let slot = Slot::new("approval-key-test", "failed-commit", None);
        assert_eq!(store.make_deposit_if_absent(&slot), Err(KeyError::Backend));
        assert_eq!(store.find_deposit(&slot), Err(expected));
        if fail_rollback {
            assert_eq!(
                store.make_deposit_if_absent(&slot),
                Err(KeyError::HalfMade(KeyKind::Deposit))
            );
            assert_eq!(saved.lock().unwrap().writes, 3);
        }
        saved.lock().unwrap().fail_rollback = false;
        store.delete(&slot, KeyKind::Deposit).unwrap();
        assert_eq!(
            store.find_deposit(&slot),
            Err(KeyError::Gone(KeyKind::Deposit))
        );
    }
}

#[test]
fn a_computer_without_windows_hello_has_no_store() {
    let saved = Arc::new(Mutex::new(Saved {
        without_hello: Some(Ok(false)),
        ..Saved::default()
    }));
    let store = fake_open(&saved);
    let slot = Slot::new("approval-key-test", "no-hello", None);
    assert_eq!(store.find_approval(&slot), Err(KeyError::NoStore));
    assert_eq!(store.make_approval_if_absent(&slot), Err(KeyError::NoStore));
    assert!(saved.lock().unwrap().hello.is_none());
    // Credential Manager keeps the deposit key and needs no Windows Hello.
    store.make_deposit_if_absent(&slot).unwrap();
}

/// Only a clear "no" from Windows means that there is no store.
#[test]
fn an_unanswered_question_about_windows_hello_is_no_missing_store() {
    let slot = Slot::new("approval-key-test", "unanswered", None);
    for error in [
        KeyError::StoreUnavailable,
        KeyError::CheckUnavailable,
        KeyError::Backend,
    ] {
        let saved = Arc::new(Mutex::new(Saved {
            without_hello: Some(Err(error)),
            ..Saved::default()
        }));
        assert_eq!(fake_open(&saved).find_approval(&slot), Err(error));
        assert_eq!(fake_open(&saved).make_approval_if_absent(&slot), Err(error));
        assert!(saved.lock().unwrap().hello.is_none());
    }
}

#[test]
fn a_key_that_is_there_stays_usable_whatever_windows_says_of_hello() {
    let saved = Arc::new(Mutex::new(Saved::default()));
    let slot = Slot::new("approval-key-test", "kept", None);
    let made = fake_open(&saved).make_approval_if_absent(&slot).unwrap();
    saved.lock().unwrap().without_hello = Some(Ok(false));
    assert_eq!(fake_open(&saved).find_approval(&slot), Ok(made));
}
