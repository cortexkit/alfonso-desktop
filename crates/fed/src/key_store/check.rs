//! Whether this computer's key store keeps what the app gives it, asked
//! before the person signs in: a small item of the check's own is written,
//! read back and deleted.

use std::{
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use tokio::{sync::oneshot, time::timeout};
use uuid::Uuid;

use super::{KeyError, KeyItem};

/// What the check's items are called, before their number. None of the
/// account's items has a name like it.
const NAME: &str = "key-store-check";

/// How long a check waits. The system may show the person a window to unlock
/// the store, and the store answers only once they have.
const LIMIT: Duration = Duration::from_secs(60);

/// Why the key store can't be used. It never holds anything read from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStoreFailure {
    /// Nothing answers for a key store on this computer.
    NoService,
    /// The service answers, but has no default key store to put things in.
    NoDefaultStore,
    /// The store is there and refused, as a locked one does.
    Refused,
    /// The store didn't answer in time.
    NoAnswer,
    /// The store took the item and then didn't have it, or had another.
    NotKept,
}

impl fmt::Display for KeyStoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoService => "no key store service answers",
            Self::NoDefaultStore => "the key store service has no default key store",
            Self::Refused => "the key store is locked or refused",
            Self::NoAnswer => "the key store didn't answer in time",
            Self::NotKept => "the key store didn't keep the item",
        })
    }
}

impl From<KeyError> for KeyStoreFailure {
    fn from(error: KeyError) -> Self {
        match error {
            KeyError::NoService => Self::NoService,
            KeyError::NoDefaultStore => Self::NoDefaultStore,
            _ => Self::Refused,
        }
    }
}

/// Ask the system key store whether it keeps something, waiting up to a
/// minute for the person to unlock it. Dropping the returned future stops the
/// waiting only: the check itself goes on to its end, so that it deletes what
/// it wrote, however late the store lets it write.
pub async fn check_key_store() -> Result<(), KeyStoreFailure> {
    static RUNNING: Numbers = Numbers::new(Vec::new());
    check(|name| KeyItem::new(name).map(Arc::new), &RUNNING, LIMIT).await
}

async fn check(
    open: impl FnOnce(&str) -> Result<Arc<KeyItem>, KeyError> + Send + 'static,
    running: &'static Numbers,
    limit: Duration,
) -> Result<(), KeyStoreFailure> {
    let answer = aside(move || {
        let slot = Slot::take(running);
        let item = open(&slot.name())?;
        try_out(&item)
    });
    timeout(limit, answer)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(Err(KeyStoreFailure::NoAnswer))
}

fn try_out(item: &KeyItem) -> Result<(), KeyStoreFailure> {
    let value = Uuid::new_v4().into_bytes();
    let kept = item.write(&value).and_then(|()| item.read());
    // Also after a write that failed: the store may have taken the item and
    // lost the answer.
    let deleted = item.delete();
    if kept?.is_none_or(|read| *read != value) {
        return Err(KeyStoreFailure::NotKept);
    }
    Ok(deleted?)
}

/// Runs work that can wait on the person for any length of time. A thread of
/// its own, because Tokio waits for its blocking threads when it stops, and
/// the app must be able to quit while a system window stands open.
pub(crate) fn aside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> oneshot::Receiver<T> {
    let (reply, answer) = oneshot::channel();
    // Without a thread the reply is dropped, which reads as no answer.
    let _ = std::thread::Builder::new()
        .name("key-store".into())
        .spawn(move || {
            let _ = reply.send(work());
        });
    answer
}

/// The number of a check that runs, the lowest one free. A check the person
/// cancelled can still wait for the system's window when the next one starts,
/// and with one name for both, one would delete the other's item. Numbers are
/// used again, so an item left by an app that was killed is overwritten and
/// deleted by a later check.
struct Slot {
    number: usize,
    running: &'static Numbers,
}

/// The numbers of the checks that run against one key store.
type Numbers = Mutex<Vec<usize>>;

impl Slot {
    fn take(running: &'static Numbers) -> Self {
        let mut taken = running.lock().unwrap_or_else(PoisonError::into_inner);
        let number = (1..)
            .find(|number| !taken.contains(number))
            .expect("fewer checks than numbers");
        taken.push(number);
        drop(taken);
        Self { number, running }
    }

    fn name(&self) -> String {
        format!("{NAME}-{}", self.number)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|number| *number != self.number);
    }
}

#[cfg(test)]
mod tests;
