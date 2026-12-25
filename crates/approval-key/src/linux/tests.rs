use std::{collections::BTreeMap, sync::Mutex};

use dbus_secret_service::SearchItemsResult;

use super::*;
use crate::{KeyForm, sign_desktop_approval_bytes};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Call {
    Search,
    Read(Part),
    Write(Part),
    Delete(Part),
    Sign,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    entries: BTreeMap<(SlotId, Part), Entry>,
    calls: Vec<Call>,
    search_error: Option<KeyError>,
    reject_public_write: bool,
    reject_delete: Option<Part>,
}

struct Entry {
    bytes: Zeroizing<Vec<u8>>,
    locked: bool,
}

impl Fake {
    fn open(&self) -> KeyStore {
        KeyStore {
            calls: Arc::new(LinuxStore(self.clone())),
        }
    }

    fn calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.0.lock().unwrap().calls)
    }

    fn seed(&self, slot: &Slot, part: Part, bytes: &[u8], locked: bool) {
        self.0.lock().unwrap().entries.insert(
            (SlotId::new(slot, KeyKind::Approval), part),
            Entry {
                bytes: Zeroizing::new(bytes.to_vec()),
                locked,
            },
        );
    }

    fn classify(&self, slot: &Slot) -> Result<SlotState, KeyError> {
        LinuxStore(self.clone()).classify(slot, KeyKind::Approval)
    }
}

impl SecretStore for Fake {
    fn search_items(&self, slot: &SlotId) -> Result<(Matches, Matches), KeyError> {
        let mut state = self.0.lock().unwrap();
        state.calls.push(Call::Search);
        if let Some(error) = state.search_error.take() {
            return Err(error);
        }
        let search = |part| {
            let entry = state.entries.get(&(slot.clone(), part));
            SearchItemsResult {
                unlocked: entry
                    .filter(|item| !item.locked)
                    .map(|_| ())
                    .into_iter()
                    .collect(),
                locked: entry
                    .filter(|item| item.locked)
                    .map(|_| ())
                    .into_iter()
                    .collect(),
            }
            .into()
        };
        Ok((search(Part::Private), search(Part::Public)))
    }

    fn read(&self, slot: &SlotId, part: Part) -> Result<Zeroizing<Vec<u8>>, KeyError> {
        let mut state = self.0.lock().unwrap();
        state.calls.push(Call::Read(part));
        let entry = state
            .entries
            .get(&(slot.clone(), part))
            .ok_or(KeyError::Backend)?;
        if entry.locked {
            return Err(KeyError::StoreUnavailable);
        }
        Ok(entry.bytes.clone())
    }

    fn write(&self, slot: &SlotId, part: Part, bytes: &[u8]) -> Result<(), KeyError> {
        let mut state = self.0.lock().unwrap();
        state.calls.push(Call::Write(part));
        if part == Part::Public && std::mem::take(&mut state.reject_public_write) {
            return Err(KeyError::Backend);
        }
        state.entries.insert(
            (slot.clone(), part),
            Entry {
                bytes: Zeroizing::new(bytes.to_vec()),
                locked: false,
            },
        );
        Ok(())
    }

    fn delete(&self, slot: &SlotId, part: Part) -> Result<(), KeyError> {
        let mut state = self.0.lock().unwrap();
        state.calls.push(Call::Delete(part));
        if state.reject_delete == Some(part) {
            state.reject_delete = None;
            return Err(KeyError::StoreUnavailable);
        }
        state.entries.remove(&(slot.clone(), part));
        Ok(())
    }

    fn sign_p256(&self, key: &SigningKey, bytes: &[u8]) -> Result<Signature, KeyError> {
        self.0.lock().unwrap().calls.push(Call::Sign);
        software_signature(key, bytes)
    }
}

fn slot(account: &str) -> Slot {
    Slot::new(
        "dev.cortexkit.alfonso.approval-key-linux-test",
        account,
        None,
    )
}

#[test]
fn search_items_classifies_without_retrieval_and_never_replaces_half_made() {
    for (private, public, expected) in [
        (false, false, SlotState::Gone),
        (true, true, SlotState::Found),
        (false, true, SlotState::HalfMade),
        (true, false, SlotState::HalfMade),
    ] {
        let fake = Fake::default();
        let slot = slot("search");
        if private {
            fake.seed(&slot, Part::Private, &[], true);
        }
        if public {
            fake.seed(&slot, Part::Public, &[], false);
        }
        assert_eq!(fake.classify(&slot), Ok(expected));
        assert_eq!(
            fake.calls(),
            [Call::Search],
            "classification reads no secret"
        );
        if expected == SlotState::HalfMade {
            assert_eq!(
                fake.open().make_approval_if_absent(&slot),
                Err(KeyError::HalfMade(KeyKind::Approval)),
            );
            assert_eq!(
                fake.calls(),
                [Call::Search],
                "an incomplete slot is not rewritten"
            );
        }
    }
}

#[test]
fn failed_search_is_not_absence_and_does_not_make() {
    let fake = Fake::default();
    let slot = slot("failed-search");
    for error in [
        KeyError::NoStore,
        KeyError::StoreUnavailable,
        KeyError::Backend,
    ] {
        fake.0.lock().unwrap().search_error = Some(error);
        assert_eq!(fake.open().make_approval_if_absent(&slot), Err(error));
        assert_eq!(fake.calls(), [Call::Search]);
    }
}

#[test]
fn reload_export_and_guard_read_only_public_records() {
    let fake = Fake::default();
    let slot = slot("public-records");
    let first = fake.open();
    assert_eq!(
        first.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );
    let approval = first.make_approval_if_absent(&slot).unwrap();
    let deposit = first.make_deposit_if_absent(&slot).unwrap();
    drop(first);
    assert!(!fake.calls().contains(&Call::Read(Part::Private)));

    let reopened = fake.open();
    let loaded_approval = reopened.find_approval(&slot).unwrap();
    let loaded_deposit = reopened.find_deposit(&slot).unwrap();
    assert_eq!(loaded_approval.form(), KeyForm::P256);
    assert_eq!(loaded_approval.guard(), GuardKind::PasswordOnly);
    assert_eq!(
        loaded_approval.public().to_base64(),
        approval.public().to_base64()
    );
    assert_eq!(loaded_deposit.public().to_hex(), deposit.public().to_hex());
    assert_eq!(
        fake.calls(),
        [
            Call::Search,
            Call::Read(Part::Public),
            Call::Search,
            Call::Read(Part::Public)
        ]
    );
}

#[test]
fn checked_sign_reads_the_private_entry_only_after_approval() {
    let fake = Fake::default();
    let store = fake.open();
    let slot = slot("check");
    let key = store.make_approval_if_absent(&slot).unwrap();
    fake.calls();

    for (outcome, error) in [
        (CheckOutcome::Unavailable, KeyError::CheckUnavailable),
        (
            CheckOutcome::CancelledOrDeclined,
            KeyError::CancelledOrDeclined,
        ),
    ] {
        let mut asked = false;
        let result = sign_desktop_approval_bytes(&store, &key, b"sample", "test check", |reason| {
            assert_eq!(reason, "test check");
            asked = true;
            outcome
        });
        assert!(asked);
        assert_eq!(result, Err(error));
        assert!(
            fake.calls().is_empty(),
            "a denied check reads and signs nothing"
        );
    }

    let signature = sign_desktop_approval_bytes(&store, &key, b"sample", "test check", |_| {
        assert!(fake.calls().is_empty(), "no reads before the check");
        CheckOutcome::Approved
    })
    .unwrap();
    assert!(key.public().verify(b"sample", &signature));
    assert_eq!(
        fake.calls(),
        [
            Call::Search,
            Call::Read(Part::Public),
            Call::Read(Part::Private),
            Call::Sign
        ]
    );
}

#[test]
fn private_key_mismatch_does_not_sign_or_replace_either_entry() {
    let fake = Fake::default();
    let store = fake.open();
    let slot = slot("mismatch");
    let key = SigningKey::from_slice(&[1; 32]).unwrap();
    let public = approval_public(&key).unwrap();
    fake.seed(
        &slot,
        Part::Public,
        &[APPROVAL_RECORD, public.as_bytes()].concat(),
        false,
    );
    fake.seed(&slot, Part::Private, &[2; 32], false);
    let handle = store.find_approval(&slot).unwrap();
    fake.calls();

    let result = sign_desktop_approval_bytes(&store, &handle, b"sample", "test check", |_| {
        CheckOutcome::Approved
    });
    assert_eq!(result, Err(KeyError::Backend));
    assert_eq!(
        fake.calls(),
        [
            Call::Search,
            Call::Read(Part::Public),
            Call::Read(Part::Private)
        ],
        "mismatch must not reach signing, writing, or deletion"
    );
}

#[test]
fn public_write_failure_rolls_back_or_leaves_half_made() {
    for reject_rollback in [false, true] {
        let fake = Fake::default();
        let slot = slot("rollback");
        {
            let mut state = fake.0.lock().unwrap();
            state.reject_public_write = true;
            state.reject_delete = reject_rollback.then_some(Part::Private);
        }
        assert!(fake.open().make_approval_if_absent(&slot).is_err());
        assert_eq!(
            fake.calls(),
            [
                Call::Search,
                Call::Write(Part::Private),
                Call::Write(Part::Public),
                Call::Delete(Part::Private)
            ]
        );
        let expected = if reject_rollback {
            KeyError::HalfMade(KeyKind::Approval)
        } else {
            KeyError::Gone(KeyKind::Approval)
        };
        assert_eq!(fake.open().find_approval(&slot), Err(expected));
        assert_eq!(fake.calls(), [Call::Search]);
        if reject_rollback {
            assert_eq!(fake.open().delete(&slot, KeyKind::Approval), Ok(()));
            assert_eq!(fake.classify(&slot), Ok(SlotState::Gone));
        }
    }
}

#[test]
fn delete_keeps_the_public_record_if_the_private_entry_cannot_be_removed() {
    let fake = Fake::default();
    let slot = slot("failed-private-delete");
    let store = fake.open();
    store.make_approval_if_absent(&slot).unwrap();
    fake.calls();
    fake.0.lock().unwrap().reject_delete = Some(Part::Private);

    assert_eq!(
        store.delete(&slot, KeyKind::Approval),
        Err(KeyError::Backend)
    );
    assert_eq!(
        fake.calls(),
        [Call::Search, Call::Delete(Part::Private), Call::Search]
    );
    assert_eq!(fake.classify(&slot), Ok(SlotState::Found));
}

#[test]
fn partial_delete_is_backend_error_and_full_delete_confirms_absence() {
    let fake = Fake::default();
    let slot = slot("partial-delete");
    let store = fake.open();
    store.make_approval_if_absent(&slot).unwrap();
    fake.calls();
    fake.0.lock().unwrap().reject_delete = Some(Part::Public);

    assert_eq!(
        store.delete(&slot, KeyKind::Approval),
        Err(KeyError::Backend)
    );
    assert_eq!(
        fake.calls(),
        [
            Call::Search,
            Call::Delete(Part::Private),
            Call::Delete(Part::Public),
            Call::Search
        ]
    );
    assert_eq!(
        store.find_approval(&slot),
        Err(KeyError::HalfMade(KeyKind::Approval))
    );
    assert_eq!(store.delete(&slot, KeyKind::Approval), Ok(()));
    assert_eq!(
        store.find_approval(&slot),
        Err(KeyError::Gone(KeyKind::Approval))
    );

    store.make_approval_if_absent(&slot).unwrap();
    assert_eq!(store.delete(&slot, KeyKind::Approval), Ok(()));
    assert_eq!(fake.classify(&slot), Ok(SlotState::Gone));
}
