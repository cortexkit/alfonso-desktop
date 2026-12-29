use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use super::*;
use crate::{ApprovalKey, sign_desktop_approval_bytes, sign_desktop_approval_texts};

const TIMEOUT: Duration = Duration::from_secs(10);
const NO_COMPLETION: Duration = Duration::from_millis(100);

fn slot(account: &str) -> Slot {
    Slot::new("alfonso-approval-key-memory-test", account, None)
}

fn open(memory: &MemoryStore) -> KeyStore {
    memory.open(KeyForm::P256, GuardKind::PasswordOnly)
}

fn pause_next_write(memory: &MemoryStore) -> (Receiver<()>, Sender<()>) {
    let (paused, awaiting_pause) = mpsc::channel();
    let (resume, awaiting_resume) = mpsc::channel();
    memory.lock().unwrap().before_public_write = Some(Box::new(move || {
        paused.send(()).unwrap();
        awaiting_resume
            .recv_timeout(TIMEOUT)
            .expect("creation was never resumed");
    }));
    (awaiting_pause, resume)
}

#[test]
fn synthetic_key_exports_signatures_and_reload() {
    for (form, guard, next_form) in [
        (
            KeyForm::P256,
            GuardKind::BiometryOrPassword,
            KeyForm::Rsa2048,
        ),
        (KeyForm::Rsa2048, GuardKind::WindowsHello, KeyForm::P256),
    ] {
        let memory = MemoryStore::default();
        let slot = slot("round-trip");
        let store = memory.open(form, guard);
        assert_eq!(
            store.find_approval(&slot),
            Err(KeyError::Gone(KeyKind::Approval))
        );
        assert_eq!(
            store.find_deposit(&slot),
            Err(KeyError::Gone(KeyKind::Deposit))
        );
        let approval = store.make_approval_if_absent(&slot).unwrap();
        let deposit = store.make_deposit_if_absent(&slot).unwrap();
        drop(store);

        let store = memory.open(next_form, GuardKind::PasswordOnly);
        assert_eq!(store.find_approval(&slot).unwrap(), approval);
        assert_eq!(store.make_approval_if_absent(&slot).unwrap().form(), form);
        assert_eq!(store.find_approval(&slot).unwrap().guard(), guard);
        assert_eq!(store.find_deposit(&slot).unwrap(), deposit);
        assert_eq!(deposit.public().as_bytes().len(), 32);
        assert_eq!(
            hex::decode(deposit.public().to_hex()).unwrap(),
            deposit.public().as_bytes()
        );

        let public = approval.public();
        assert_eq!(
            STANDARD.decode(public.to_base64()).unwrap(),
            public.as_bytes()
        );
        let bytes = b"synthetic approval statement";
        let signature =
            sign_desktop_approval_bytes(&store, &approval, bytes, "synthetic check", |reason| {
                assert_eq!(reason, "synthetic check");
                CheckOutcome::Approved
            })
            .unwrap();
        assert!(public.verify(bytes, &signature));
        assert!(!public.verify(b"different message", &signature));
        match form {
            KeyForm::P256 => {
                assert_eq!(public.as_bytes().len(), 65);
                assert_eq!(public.as_bytes()[0], 4);
                assert_eq!(
                    ApprovalPublic::from_sec1(public.as_bytes().try_into().unwrap()).unwrap(),
                    *public
                );
                assert!(
                    Signature::from_der(&signature)
                        .unwrap()
                        .normalize_s()
                        .is_none()
                );
            }
            KeyForm::Rsa2048 => {
                use rsa::{pkcs8::DecodePublicKey, traits::PublicKeyParts};
                let parsed = rsa::RsaPublicKey::from_public_key_der(public.as_bytes()).unwrap();
                assert_eq!(parsed.n().bits(), 2048);
                assert_eq!(hex::decode(public.to_hex()).unwrap(), public.as_bytes());
                assert_eq!(signature.len(), 256);
                assert!(
                    parsed
                        .verify(
                            Pkcs1v15Sign::new::<Sha256>(),
                            &Sha256::digest(bytes),
                            &signature
                        )
                        .is_ok()
                );
                let mut wrong_oid = public.as_bytes().to_vec();
                let oid = [
                    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01,
                ];
                let index = wrong_oid
                    .windows(oid.len())
                    .position(|field| field == oid)
                    .unwrap();
                wrong_oid[index + oid.len() - 1] = 0x0a;
                assert_eq!(ApprovalPublic::from_spki(wrong_oid), Err(KeyError::Backend));
            }
        }

        store.delete(&slot, KeyKind::Approval).unwrap();
        assert_eq!(
            store.find_approval(&slot),
            Err(KeyError::Gone(KeyKind::Approval))
        );
        assert_eq!(store.find_deposit(&slot).unwrap(), deposit);
        assert_eq!(
            sign_desktop_approval_bytes(&store, &approval, bytes, "", |_| CheckOutcome::Approved),
            Err(KeyError::Gone(KeyKind::Approval))
        );
        store.delete(&slot, KeyKind::Deposit).unwrap();
        store.delete(&slot, KeyKind::Deposit).unwrap();
        assert_eq!(
            store.find_deposit(&slot),
            Err(KeyError::Gone(KeyKind::Deposit))
        );
    }
}

#[test]
fn synthetic_one_key_pair_serves_two_computers() {
    let memory = MemoryStore::default();
    let slot = slot("shared-pair");
    let registrations = ["first computer", "second computer"].map(|computer| {
        let store = open(&memory);
        let approval = store.make_approval_if_absent(&slot).unwrap();
        let deposit = store.make_deposit_if_absent(&slot).unwrap();
        (
            computer,
            (
                approval.public().fingerprint(),
                deposit.public().fingerprint(),
            ),
        )
    });
    assert_ne!(registrations[0].0, registrations[1].0);
    assert_eq!(registrations[0].1, registrations[1].1);
    assert_eq!(memory.lock().unwrap().entries.len(), 2);
}

#[test]
fn only_the_call_that_saved_the_approval_key_reports_creation() {
    use crate::KeyOrigin;

    let memory = MemoryStore::default();
    let slot = slot("pending-setup");
    let a = open(&memory);
    let b = open(&memory);
    assert_eq!(
        b.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );
    let (paused, resume) = pause_next_write(&memory);
    thread::scope(|scope| {
        let first = scope.spawn(|| a.make_approval_with_origin(&slot));
        paused.recv_timeout(TIMEOUT).unwrap();
        let second = scope.spawn(|| b.make_approval_with_origin(&slot));
        resume.send(()).unwrap();
        let (key, origin) = first.join().unwrap().unwrap();
        assert_eq!(origin, KeyOrigin::Created);
        assert_eq!(
            second.join().unwrap().unwrap(),
            (key.clone(), KeyOrigin::Existing)
        );
        assert_eq!(open(&memory).make_approval_if_absent(&slot).unwrap(), key);
        assert_eq!(memory.lock().unwrap().entries.len(), 1);
    });
}

#[test]
fn a_failed_write_has_no_creation_result_and_a_fresh_attempt_can_create() {
    use crate::KeyOrigin;

    let memory = MemoryStore::default();
    let slot = slot("approval-origin-rollback");
    memory
        .fail_next(&slot, KeyKind::Approval, Failure::StoreWrite)
        .unwrap();
    let store = open(&memory);
    assert_eq!(
        store.make_approval_with_origin(&slot),
        Err(KeyError::Backend)
    );
    assert_eq!(
        store.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );
    let (key, origin) = store.make_approval_with_origin(&slot).unwrap();
    assert_eq!(origin, KeyOrigin::Created);
    assert_eq!(store.find_approval(&slot).unwrap(), key);
}

#[test]
fn synthetic_overlapping_makes_return_the_one_saved_key() {
    let memory = MemoryStore::default();
    let slot = slot("overlap");
    let a = open(&memory);
    let b = open(&memory);
    let (paused, resume) = pause_next_write(&memory);
    thread::scope(|scope| {
        let first = scope.spawn(|| a.make_approval_if_absent(&slot));
        paused.recv_timeout(TIMEOUT).unwrap();
        let (started, starting) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let second_slot = &slot;
        scope.spawn(move || {
            started.send(()).unwrap();
            done.send(b.make_approval_if_absent(second_slot)).unwrap();
        });
        starting.recv_timeout(TIMEOUT).unwrap();
        let early = finished.recv_timeout(NO_COMPLETION);
        resume.send(()).unwrap();
        assert!(
            matches!(early, Err(mpsc::RecvTimeoutError::Timeout)),
            "second make finished during the first write"
        );
        let first = first.join().unwrap().unwrap();
        let second = finished.recv_timeout(TIMEOUT).unwrap().unwrap();
        assert_eq!(first, second);
        assert_eq!(a.find_approval(&slot).unwrap(), first);
        assert_eq!(memory.lock().unwrap().entries.len(), 1);
    });
}

#[test]
fn synthetic_failed_make_rolls_back_before_delete_and_fresh_make() {
    let memory = MemoryStore::default();
    let slot = slot("rollback");
    let a = open(&memory);
    let b = open(&memory);
    let (paused, resume) = pause_next_write(&memory);
    memory
        .fail_next(&slot, KeyKind::Approval, Failure::StoreWrite)
        .unwrap();
    thread::scope(|scope| {
        let first = scope.spawn(|| a.make_approval_if_absent(&slot));
        paused.recv_timeout(TIMEOUT).unwrap();
        let (started, starting) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let second_slot = &slot;
        scope.spawn(move || {
            started.send(()).unwrap();
            done.send(
                b.delete(second_slot, KeyKind::Approval)
                    .and_then(|()| b.make_approval_if_absent(second_slot)),
            )
            .unwrap();
        });
        starting.recv_timeout(TIMEOUT).unwrap();
        let early = finished.recv_timeout(NO_COMPLETION);
        resume.send(()).unwrap();
        assert!(
            matches!(early, Err(mpsc::RecvTimeoutError::Timeout)),
            "delete and fresh make finished during the failed write"
        );
        assert_eq!(first.join().unwrap(), Err(KeyError::Backend));
        let second = finished.recv_timeout(TIMEOUT).unwrap().unwrap();
        assert_eq!(a.find_approval(&slot).unwrap(), second);
        assert_eq!(memory.lock().unwrap().entries.len(), 1);
    });
}

#[test]
fn synthetic_only_confirmed_absence_makes_keys() {
    let memory = MemoryStore::default();
    let slot = slot("failure");
    let store = open(&memory);
    for (failure, expected) in [
        (Failure::FindUnavailable, KeyError::StoreUnavailable),
        (Failure::FindBackend, KeyError::Backend),
        (Failure::StoreWrite, KeyError::Backend),
    ] {
        memory.fail_next(&slot, KeyKind::Approval, failure).unwrap();
        assert_eq!(store.make_approval_if_absent(&slot), Err(expected));
        assert_eq!(
            store.find_approval(&slot),
            Err(KeyError::Gone(KeyKind::Approval))
        );
    }
    memory
        .fail_next(&slot, KeyKind::Approval, Failure::StoreRollback)
        .unwrap();
    assert_eq!(store.make_approval_if_absent(&slot), Err(KeyError::Backend));
    let reopened = open(&memory);
    assert_eq!(
        reopened.make_approval_if_absent(&slot),
        Err(KeyError::HalfMade(KeyKind::Approval))
    );
    reopened.delete(&slot, KeyKind::Approval).unwrap();
    let saved = reopened.make_approval_if_absent(&slot).unwrap();

    let bytes = b"synthetic statement";
    for (check, expected) in [
        (CheckOutcome::Unavailable, KeyError::CheckUnavailable),
        (
            CheckOutcome::CancelledOrDeclined,
            KeyError::CancelledOrDeclined,
        ),
    ] {
        assert_eq!(
            sign_desktop_approval_bytes(&store, &saved, bytes, "", |_| check),
            Err(expected)
        );
        assert_eq!(reopened.find_approval(&slot).unwrap(), saved);
    }
    memory
        .fail_next(&slot, KeyKind::Approval, Failure::WrongKeySignature)
        .unwrap();
    assert_eq!(
        sign_desktop_approval_bytes(&store, &saved, bytes, "", |_| CheckOutcome::Approved),
        Err(KeyError::Backend)
    );
    assert_eq!(reopened.find_approval(&slot).unwrap(), saved);

    memory
        .fail_next(&slot, KeyKind::Approval, Failure::PartialDelete)
        .unwrap();
    assert_eq!(
        store.delete(&slot, KeyKind::Approval),
        Err(KeyError::Backend)
    );
    assert_eq!(
        reopened.make_approval_if_absent(&slot),
        Err(KeyError::HalfMade(KeyKind::Approval))
    );
    reopened.delete(&slot, KeyKind::Approval).unwrap();
    let replacement = reopened.make_approval_if_absent(&slot).unwrap();
    assert_ne!(replacement.public(), saved.public());
    assert_eq!(
        sign_desktop_approval_bytes(&store, &saved, bytes, "", |_| CheckOutcome::Approved),
        Err(KeyError::Backend)
    );
}

#[test]
fn synthetic_high_s_from_backend_is_normalised_to_low_s_der() {
    let memory = MemoryStore::default();
    let slot = slot("low-s");
    let private = Private::P256(SigningKey::from_slice(&[42; 32]).unwrap());
    let (bytes, high_s, low_s) = (0_u8..32)
        .find_map(|byte| {
            let bytes = [byte];
            let der = private.sign_bytes(&bytes).unwrap();
            let signature = Signature::from_der(&der).unwrap();
            signature
                .normalize_s()
                .map(|low| (bytes, der, low.to_der()))
        })
        .expect("fixed synthetic key produces a high-S sample");
    let record = private.record(GuardKind::PasswordOnly).unwrap();
    memory.lock().unwrap().entries.insert(
        SlotId::new(&slot, KeyKind::Approval),
        Entry {
            record: Some(record),
            private: Some(private),
        },
    );
    let store = open(&memory);
    let key = store.find_approval(&slot).unwrap();
    assert!(!key.public().verify(&bytes, &high_s));
    let result = sign_desktop_approval_bytes(&store, &key, &bytes, "", |_| CheckOutcome::Approved);
    assert!(
        matches!(result, Ok(ref der) if der == low_s.as_bytes()),
        "the high-S backend result did not become the corresponding low-S DER signature"
    );
}

#[test]
fn synthetic_debug_and_display_do_not_show_a_sentinel_secret() {
    const SENTINEL: &str = "sentinel-private-check-material!";
    let memory = MemoryStore::default();
    let store = open(&memory);
    let slot = Slot::new(SENTINEL, SENTINEL, Some(SENTINEL.into()));
    let approval: ApprovalKey = store.make_approval_if_absent(&slot).unwrap();
    let deposit = store.make_deposit_if_absent(&slot).unwrap();
    let cancelled =
        sign_desktop_approval_bytes(&store, &approval, SENTINEL.as_bytes(), SENTINEL, |_| {
            CheckOutcome::CancelledOrDeclined
        })
        .unwrap_err();
    let errors = [
        KeyError::Gone(KeyKind::Approval),
        KeyError::Gone(KeyKind::Deposit),
        KeyError::StoreUnavailable,
        KeyError::CheckUnavailable,
        cancelled,
        KeyError::HalfMade(KeyKind::Approval),
        KeyError::Backend,
    ];
    assert!(!format!("{store:?} {approval:?} {deposit:?} {slot:?} {errors:?}").contains(SENTINEL));
    assert!(
        errors
            .iter()
            .all(|error| !error.to_string().contains(SENTINEL))
    );
}

#[test]
fn synthetic_absence_of_a_store_makes_no_key() {
    let memory = MemoryStore::default();
    let slot = slot("no-store");
    let store = open(&memory);
    memory.have_no_store(true).unwrap();
    assert_eq!(store.find_approval(&slot), Err(KeyError::NoStore));
    assert_eq!(store.make_approval_if_absent(&slot), Err(KeyError::NoStore));
    assert_eq!(store.make_deposit_if_absent(&slot), Err(KeyError::NoStore));
    memory.have_no_store(false).unwrap();
    assert_eq!(
        store.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );
}

/// One check covers further texts, but not on a system that asks at every
/// signature, where they come back unsigned rather than asked about.
#[test]
fn one_check_covers_several_texts_or_leaves_the_others_unsigned() {
    let slot = Slot::new("approval-key-test", "several-texts", None);
    let others: [&[u8]; 2] = [b"two", b"three"];
    for (form, guard, all) in [
        (KeyForm::P256, GuardKind::BiometryOrPassword, true),
        (KeyForm::P256, GuardKind::PasswordOnly, true),
        (KeyForm::Rsa2048, GuardKind::WindowsHello, false),
    ] {
        let store = MemoryStore::default().open(form, guard);
        let key = store.make_approval_if_absent(&slot).unwrap();
        let mut asked = 0;
        let (own, signed) =
            sign_desktop_approval_texts(&store, &key, b"one", &others, "all", |_| {
                asked += 1;
                CheckOutcome::Approved
            })
            .unwrap();
        assert_eq!(asked, 1);
        assert!(key.public().verify(b"one", &own));
        assert_eq!(signed.len(), others.len());
        for (text, signature) in others.iter().zip(signed) {
            assert_eq!(signature.is_some(), all, "{guard:?}");
            assert!(signature.is_none_or(|signature| key.public().verify(text, &signature)));
        }
        let declined = sign_desktop_approval_texts(&store, &key, b"one", &others, "all", |_| {
            CheckOutcome::CancelledOrDeclined
        });
        assert_eq!(declined, Err(KeyError::CancelledOrDeclined));
    }
}
