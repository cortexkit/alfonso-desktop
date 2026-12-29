use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};

use crate::{ApprovalPublic, CheckOutcome, DepositPublic, GuardKind, KeyError, KeyKind, Slot};

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct SlotId {
    pub(crate) namespace: Slot,
    pub(crate) kind: KeyKind,
}

impl SlotId {
    pub(crate) fn new(namespace: &Slot, kind: KeyKind) -> Self {
        Self {
            namespace: namespace.clone(),
            kind,
        }
    }
}

#[derive(Clone)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    allow(
        dead_code,
        reason = "The system backends construct records when they are enabled"
    )
)]
pub(crate) enum Record {
    Approval {
        public: ApprovalPublic,
        guard: GuardKind,
    },
    Deposit(DepositPublic),
}

/// The signature over the text, and one for each further text that the same
/// check could have covered, none where it couldn't.
pub(crate) type Signatures = (Vec<u8>, Vec<Option<Vec<u8>>>);

pub(crate) type Check<'a> = Box<dyn FnOnce(&str) -> CheckOutcome + 'a>;

// Every implementation supplies the same system-call boundary. Native backends
// can put a smaller fakeable OS interface under it to test their orchestration.
pub(crate) trait SystemCalls: Send + Sync {
    /// Read public metadata only. Only confirmed absence returns `Gone`.
    fn find(&self, slot: &SlotId) -> Result<Record, KeyError>;

    /// Run under the slot lock, after confirmed absence. Do any rollback before
    /// returning; do not return a key unless it was saved.
    fn create(&self, slot: &SlotId) -> Result<Record, KeyError>;

    /// Delete all entries for the slot, or report a failure.
    fn delete(&self, slot: &SlotId) -> Result<(), KeyError>;

    /// Check the person, then sign with the expected key, not a replacement.
    /// For software keys, do not retrieve the private entry before the check.
    /// The same check covers each text of `also`, or that one stays unsigned:
    /// the person is never asked a second time, and a failure there fails
    /// nothing else. The answer has one place for each of them, in order.
    fn sign_checked(
        &self,
        slot: &SlotId,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: &[&[u8]],
        reason: &str,
        check: Check<'_>,
    ) -> Result<Signatures, KeyError>;
}

// A reopened store shares the same lock as any other handle to the slot in
// this process. No part of this lock coordinates with another process.
static LOCKS: Mutex<BTreeMap<SlotId, Weak<Mutex<()>>>> = Mutex::new(BTreeMap::new());

pub(crate) fn with_slot<T>(
    slot: &Slot,
    kind: KeyKind,
    op: impl FnOnce(&SlotId) -> Result<T, KeyError>,
) -> Result<T, KeyError> {
    let id = SlotId::new(slot, kind);
    let lock = {
        let mut locks = LOCKS.lock().map_err(|_| KeyError::Backend)?;
        locks.retain(|_, slot| slot.strong_count() != 0);
        if let Some(lock) = locks.get(&id).and_then(Weak::upgrade) {
            lock
        } else {
            let lock = Arc::new(Mutex::new(()));
            locks.insert(id.clone(), Arc::downgrade(&lock));
            lock
        }
    };
    let _guard = lock.lock().map_err(|_| KeyError::Backend)?;
    op(&id)
}
