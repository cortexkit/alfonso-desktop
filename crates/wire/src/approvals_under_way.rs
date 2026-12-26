//! The approvals whose two writes are not both over, kept in a file so that
//! closing the app between them doesn't lose the first.
//!
//! Allowing some cards takes two writes: the Credential Vault grants, and then
//! Approvals gets the answer. Without this file, an app that closed in between
//! would show the card as if nothing had happened, and a Decline would then say
//! "no access" while the access exists. One [`Entry`] stands for one such card
//! from just before the vault is asked until the answer has arrived.
//!
//! Any program of the same person can write the file, so an entry is only a
//! hint of what to offer:
//!
//! - It counts only for the very card it was written for ([`Entry::digest`]).
//! - Whoever takes one up again builds both requests anew from the card as it
//!   is served now and compares them byte for byte with the kept ones, so an
//!   entry can't make the app send anything the card doesn't ask for.
//! - The vault checks the person itself unless it granted this very request
//!   before, and every press still passes the input gate.
//!
//! The file holds statements, ids and signatures, never a secret, and only an
//! entry's kind and stage ever reach the log.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::wire::Op;

#[cfg(any(test, feature = "test-support"))]
pub mod disk;
#[cfg(test)]
mod tests;

/// The file's name in the app's folder.
pub const FILE: &str = "approvals-under-way.json";

/// How long after its card's deadline an entry is kept. The vault keeps its
/// reply to a request as long after the request's end.
pub const AFTER_DEADLINE_MS: i64 = 24 * 60 * 60 * 1000;

/// Which of the three routes to an answer an entry belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A vault card of this computer: saved-key requests, an automation's
    /// keys or access to the vault.
    Vault,
    /// A fleet card on this computer's own list.
    Fleet,
    /// A permission card with connections, on this or a paired computer.
    Permission,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The vault was asked, or was about to be, and hasn't been heard.
    Asked,
    /// The vault granted, and the answer isn't known to have arrived.
    Granted,
}

/// The vault request an entry keeps. An entry naming any other is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    SecretApprove,
    SecretApproveSigned,
    SecretApproveBatch,
    AccessApprove,
}

impl Operation {
    pub(crate) fn of(op: Op) -> Option<Self> {
        Some(match op {
            Op::VaultSecretApprove => Self::SecretApprove,
            Op::VaultSecretApproveSigned => Self::SecretApproveSigned,
            Op::VaultSecretApproveBatch => Self::SecretApproveBatch,
            Op::VaultAccessApprove => Self::AccessApprove,
            _ => return None,
        })
    }
}

/// What the answer to Approvals needs. Only a permission card's is kept whole:
/// it carries the person's signature, which can't be made again without
/// asking them. The other two are built from the card.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    Vault {
        choice: String,
        duration: Option<String>,
    },
    Fleet {
        choice: String,
        duration: Option<String>,
    },
    Permission {
        answer: String,
    },
}

/// One card whose vault request went and whose answer isn't known to have
/// arrived.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub answer: Answer,
    /// The paired computer whose list holds the card, by fingerprint; none
    /// for this computer's.
    pub computer: Option<String>,
    pub card: String,
    /// The card's round as served, none when it omits one.
    pub round: Option<u64>,
    /// The SHA-256 of the card as the press saw it, in hex: of the facts by
    /// which its route tells a changed card from the same one.
    pub digest: String,
    pub stage: Stage,
    pub operation: Operation,
    /// The vault request's body, byte for byte: the vault answers only the
    /// same bytes as it did before.
    pub request: String,
    /// When the entry goes, on the clock of the computer that lists the card.
    pub until: i64,
}

/// Names no more than the log may hold.
impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("kind", &self.kind())
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

/// Which card an entry stands for. A card that changed under the same id and
/// round is another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub kind: Kind,
    pub computer: Option<String>,
    pub card: String,
    pub round: Option<u64>,
    pub digest: String,
}

impl Entry {
    pub fn kind(&self) -> Kind {
        match self.answer {
            Answer::Vault { .. } => Kind::Vault,
            Answer::Fleet { .. } => Kind::Fleet,
            Answer::Permission { .. } => Kind::Permission,
        }
    }

    pub fn key(&self) -> Key {
        Key {
            kind: self.kind(),
            computer: self.computer.clone(),
            card: self.card.clone(),
            round: self.round,
            digest: self.digest.clone(),
        }
    }

    /// The parameters of the kept vault request.
    pub(crate) fn params(&self) -> Option<Value> {
        let mut request: Value = serde_json::from_str(&self.request).ok()?;
        Some(request.get_mut("params")?.take())
    }

    /// The envelopes the kept vault request carries, decoded and in order;
    /// none when it carries none that can be read.
    pub(crate) fn envelopes(&self) -> Option<Vec<Value>> {
        let params = self.params()?;
        let encoded: Vec<&Value> = match params.get("items") {
            Some(items) => {
                let items = items.as_array()?.iter();
                items.map(|item| &item["envelope_b64url"]).collect()
            }
            None => vec![&params["envelope_b64url"]],
        };
        let envelopes: Vec<Value> = encoded
            .into_iter()
            .map(|one| serde_json::from_slice(&URL_SAFE_NO_PAD.decode(one.as_str()?).ok()?).ok())
            .collect::<Option<_>>()?;
        (!envelopes.is_empty()).then_some(envelopes)
    }
}

/// The SHA-256 of `facts` in hex, for [`Entry::digest`].
pub(crate) fn digest(facts: &Value) -> String {
    hex::encode(Sha256::digest(
        serde_json::to_vec(facts).expect("card facts encode"),
    ))
}

/// Until when an entry for a card with this deadline is kept.
pub(crate) fn until(deadline_ms: i64) -> i64 {
    deadline_ms.saturating_add(AFTER_DEADLINE_MS)
}

/// Resolves once the disk has answered for what was saved.
pub type Written = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Where the entries are saved. The app gives its file; these rules touch no
/// disk.
pub trait Store: Send + Sync {
    /// Takes the file's new content to write. It must not block.
    fn save(&self, bytes: Vec<u8>);

    /// Waits, for a while at most, until everything saved so far is on disk.
    fn written(&self) -> Written;
}

struct Held {
    entry: Entry,
    /// Read from the file at the start, and its card not found yet.
    waits: bool,
}

struct File {
    held: Mutex<Vec<Held>>,
    store: Box<dyn Store>,
}

/// The entries, shared by the three routes and the tasks that send for them.
/// The default keeps nothing: a window that only looks, a sample and most
/// tests neither read nor write the file.
#[derive(Clone, Default)]
pub struct UnderWay(Option<Arc<File>>);

impl fmt::Debug for UnderWay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnderWay").finish_non_exhaustive()
    }
}

/// Whether `bytes` are a list, as the file holds one. An entry in it that
/// can't be read makes only itself unreadable.
pub fn reads(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Vec<Value>>(bytes).is_ok()
}

impl UnderWay {
    /// Takes in what the file held at the start and saves to `store` from now
    /// on. An entry past its time at `now_ms` is dropped, as is one this
    /// version can't read.
    pub fn open(bytes: Option<&[u8]>, now_ms: i64, store: Box<dyn Store>) -> Self {
        let listed: Vec<Value> = bytes
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or_default();
        let count = listed.len();
        let held: Vec<Held> = listed
            .into_iter()
            .filter_map(|value| {
                let kind = match value["kind"].as_str() {
                    Some("vault") => "vault",
                    Some("fleet") => "fleet",
                    Some("permission") => "permission",
                    _ => "unknown",
                };
                match serde_json::from_value::<Entry>(value) {
                    Ok(entry) => Some(entry),
                    Err(_) => {
                        log_line!("approvals under way: a {kind} entry can't be read and goes");
                        None
                    }
                }
            })
            .filter(|entry| now_ms < entry.until)
            .map(|entry| Held { entry, waits: true })
            .collect();
        let changed = held.len() != count;
        let file = File {
            held: Mutex::new(held),
            store,
        };
        if changed {
            file.save(&file.held.lock().unwrap());
        }
        Self(Some(Arc::new(file)))
    }

    /// Keeps `entry` before its vault request leaves; the sender waits for
    /// [`Self::written`] first. The same request sent again keeps its stage.
    pub fn asked(&self, entry: Entry) {
        self.change(|held| {
            let key = entry.key();
            match held.iter_mut().find(|one| one.entry.key() == key) {
                Some(one) if one.entry.request == entry.request => {
                    one.waits = false;
                    false
                }
                Some(one) => {
                    *one = Held {
                        entry,
                        waits: false,
                    };
                    true
                }
                None => {
                    held.push(Held {
                        entry,
                        waits: false,
                    });
                    true
                }
            }
        });
    }

    /// The vault said yes to the request kept for `key`.
    pub fn granted(&self, key: &Key) {
        self.change(|held| {
            let one = held.iter_mut().find(|one| one.entry.key() == *key);
            one.is_some_and(|one| {
                std::mem::replace(&mut one.entry.stage, Stage::Granted) != Stage::Granted
            })
        });
    }

    /// Nothing is left to finish for `key`: the answer arrived, the card is
    /// over, or the vault proved that it granted nothing.
    pub fn over(&self, key: &Key) {
        self.drop_where(|entry| entry.key() == *key);
    }

    /// A read showed that card `card` of this computer's list no longer waits
    /// in `round` on the route of `kind`.
    pub(crate) fn answered(&self, kind: Kind, card: &str, round: u64) {
        self.drop_where(|entry| {
            entry.kind() == kind
                && entry.computer.is_none()
                && entry.card == card
                && entry.round.unwrap_or(0) == round
        });
    }

    /// Lets go of each entry whose time has come, by the clock of the
    /// computer that lists its card.
    pub fn prune(&self, now_on: impl Fn(Option<&str>) -> i64) {
        self.drop_where(|entry| now_on(entry.computer.as_deref()) >= entry.until);
    }

    /// The entries of `kind` from before the start whose card hasn't been
    /// found again yet.
    pub fn waiting(&self, kind: Kind) -> Vec<Entry> {
        self.0.as_ref().map_or_else(Vec::new, |file| {
            let held = file.held.lock().unwrap();
            held.iter()
                .filter(|one| one.waits && one.entry.kind() == kind)
                .map(|one| one.entry.clone())
                .collect()
        })
    }

    /// The card of the entry `key` was found and its state brought back.
    pub fn found(&self, key: &Key) {
        self.change(|held| {
            if let Some(one) = held.iter_mut().find(|one| one.entry.key() == *key) {
                one.waits = false;
            }
            false
        });
    }

    /// Resolves once the disk has answered for the entries as they are now.
    pub fn written(&self) -> Written {
        match &self.0 {
            Some(file) => file.store.written(),
            None => Box::pin(std::future::ready(())),
        }
    }

    fn drop_where(&self, gone: impl Fn(&Entry) -> bool) {
        self.change(|held| {
            let before = held.len();
            held.retain(|one| !gone(&one.entry));
            held.len() != before
        });
    }

    /// Changes the entries and saves them when `change` says it did. The save
    /// is handed over under the lock, so two tasks can't save out of order.
    fn change(&self, change: impl FnOnce(&mut Vec<Held>) -> bool) {
        if let Some(file) = &self.0 {
            let mut held = file.held.lock().unwrap();
            if change(&mut held) {
                file.save(&held);
            }
        }
    }
}

impl File {
    fn save(&self, held: &[Held]) {
        let entries: Vec<&Entry> = held.iter().map(|one| &one.entry).collect();
        self.store
            .save(serde_json::to_vec(&entries).expect("the entries encode"));
    }
}
