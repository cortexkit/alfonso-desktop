//! The vault's recovery key: the 24 words that open the vault again if this
//! computer is lost, for example from a backup on a new computer. The vault
//! (`claustrum`) answers these operations from this app:
//!
//! - `recovery.status {}`: whether there is a key and when it was kept, a
//!   change to it that didn't finish, a key the vault can't read, how the
//!   person's other computers' keys compare, and when the vault last
//!   opened. A read, with no check.
//! - `recovery.key_create_prepare {replace}`: after this computer's check
//!   (Touch ID, Windows Hello or the password), new words and the ids that
//!   confirm them, until a deadline. Nothing changes yet. It names the key
//!   the person's other computers share, if they do, as the state does.
//! - `recovery.key_create_confirm {recovery_key_id, request_id}`: the person
//!   wrote the words down, and the vault keeps them from now on.
//! - `recovery.lock_confirm {recovery_key_id, entry_sha256}`: after this
//!   computer's check, lets the account key open this computer's backup, too.
//! - `recovery.key_change_discard {}`: after this computer's check, throws
//!   away a change that didn't finish and answers the state after it.
//!
//! Every answer is wrapped in `{"result": …}`, and a refusal is
//! `{"result": {"error": {class, code, reason?}}}`. A route the daemon
//! doesn't trust as this app's is refused before the vault sees the
//! request, as a route error.
//!
//! The words live only in [`Words`]: the answer's bytes are wiped once
//! read, and nothing here formats, logs or copies them.
//!
//! A passkey file, a copy of the key that a passkey opens, has two
//! operations of its own ([`passkey`]). Taking the key the person's other
//! computers keep onto this one has its own as well ([`import`]).

pub mod import;
pub mod passkey;
pub mod password;
pub mod transfer;

#[cfg(feature = "test-support")]
pub mod fixture_encoding {
    pub use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
}

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::json;
use subc_client_rs::CallError;
use zeroize::Zeroizing;

use super::{Op, Request, request};

/// How many words a recovery key has. A key shown with fewer would be
/// written down unusable, so an answer with another count is unreadable.
pub const WORD_COUNT: usize = 24;

/// The module that keeps the recovery key, which the daemon restarts when
/// the app can't tell whether the vault kept new words.
pub const VAULT: &str = "claustrum";

pub fn status_request() -> Request {
    request(Op::VaultRecoveryStatus, &json!({}))
}

/// New words, replacing the key the vault has (`replace`) or making the
/// first one.
pub fn prepare_request(replace: bool) -> Request {
    request(Op::VaultRecoveryPrepare, &json!({ "replace": replace }))
}

/// Keeps the words of the key `recovery_key_id`, which the request
/// `request_id` made.
pub fn confirm_request(request_id: &str, recovery_key_id: &str) -> Request {
    request(
        Op::VaultRecoveryConfirm,
        &json!({
            "recovery_key_id": recovery_key_id,
            "request_id": request_id,
        }),
    )
}

pub fn discard_request() -> Request {
    request(Op::VaultRecoveryDiscard, &json!({}))
}

pub fn lock_confirm_request(waiting: &LockWaiting) -> Request {
    request(
        Op::VaultRecoveryLockConfirm,
        &json!({
            "recovery_key_id": waiting.recovery_key_id,
            "entry_sha256": waiting.entry_sha256,
        }),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockFinding {
    NeedsPerson,
    WrongEntry,
}

fn lock_finding<'de, D: Deserializer<'de>>(de: D) -> Result<Option<LockFinding>, D::Error> {
    Ok(match Option::<String>::deserialize(de)?.as_deref() {
        Some("needs_person") => Some(LockFinding::NeedsPerson),
        Some("wrong_entry") => Some(LockFinding::WrongEntry),
        _ => None,
    })
}

/// A yes names both parts: an entry can change without changing the key id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LockWaiting {
    pub recovery_key_id: String,
    pub entry_sha256: String,
}

fn lock_waiting<'de, D: Deserializer<'de>>(de: D) -> Result<Option<LockWaiting>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    let pair = serde_json::from_value::<LockWaiting>(value).ok();
    let lower_hex = |s: &str, len| {
        s.len() == len
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    Ok(pair
        .filter(|pair| lower_hex(&pair.recovery_key_id, 32) && lower_hex(&pair.entry_sha256, 64)))
}

/// What the vault says of its recovery key.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Status {
    /// The kept key's id, or none while there is no key.
    #[serde(deserialize_with = "nullable")]
    pub recovery_key_id: Option<String>,
    /// When the key was kept, or none while there is no key.
    #[serde(deserialize_with = "nullable")]
    pub kept_at_ms: Option<i64>,
    /// A change to the key started and didn't finish; until it is thrown
    /// away the key can't be created or replaced.
    pub recovery_change_pending: bool,
    /// The vault has a key it can't read.
    pub recovery_key_unreadable: bool,
    /// The person's other computers keep different keys from each other.
    pub fleet_recovery_key_conflict: bool,
    /// The key the person's other computers agree on, or none when they
    /// have none or disagree.
    #[serde(deserialize_with = "nullable")]
    pub fleet_recovery_key_id: Option<String>,
    /// When the vault last opened, by this computer's clock.
    pub vault_opened_at_ms: i64,
    /// When a passkey file was last made for the kept key, from this
    /// computer or the phone.
    // A vault from before passkey files leaves this out, which says nothing
    // either way; it is never read as "none yet".
    #[serde(default, deserialize_with = "file_made")]
    pub passkey_file_made_at_ms: FileMade,
    /// A passkey file was made for an earlier recovery key and none yet for
    /// the kept one, so the files the person has open the old key only.
    // A vault from before passkey files leaves this out; it has made no file
    // for any key, so none opens an old one.
    #[serde(default)]
    pub passkey_file_older_key: bool,
    /// When a password file was last made for the kept key, if the vault says.
    #[serde(default, deserialize_with = "file_made")]
    pub password_file_made_at_ms: FileMade,
    /// The ids of the recovery keys that open this computer's backup of the
    /// vault. A vault can lock it for the account's recovery key without
    /// having that key, so this can name one that isn't kept here.
    // A vault from before that leaves this out. Only the kept key opens its
    // backup, which `opened_by` reads instead.
    #[serde(default)]
    pub recovery_opens_with: Option<Vec<String>>,
    #[serde(default, deserialize_with = "lock_finding")]
    pub recovery_lock: Option<LockFinding>,
    #[serde(default, deserialize_with = "lock_waiting")]
    pub recovery_lock_waiting: Option<LockWaiting>,
}

impl Status {
    /// Whether the recovery key `id` opens this computer's backup of the vault.
    pub fn opened_by(&self, id: &str) -> bool {
        match &self.recovery_opens_with {
            Some(keys) => keys.iter().any(|key| key == id),
            None => !self.recovery_key_unreadable && self.recovery_key_id.as_deref() == Some(id),
        }
    }
}

/// What the vault says of the newest file of one kind for the kept key. Its
/// three readings are distinct: a vault that doesn't say, none yet, and the
/// time one was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileMade {
    /// The vault doesn't say: one from before this kind of file.
    #[default]
    Unsaid,
    /// None has been made for the kept key.
    None,
    /// The newest was made then, by this computer's clock.
    At(i64),
}

/// A file time as sent: `null` for none yet, or a time. Left out, the
/// field's default says the vault didn't say.
fn file_made<'de, D: Deserializer<'de>>(de: D) -> Result<FileMade, D::Error> {
    Ok(match Option::<i64>::deserialize(de)? {
        Some(ms) => FileMade::At(ms),
        None => FileMade::None,
    })
}

/// A field that is `null` when it has no value but is never left out, so a
/// renamed field fails to decode instead of reading as absent.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(de: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(de)
}

/// The words of a new key, in order. Not `Clone`, never shown by debug
/// formatting, and wiped when dropped.
pub struct Words {
    text: Zeroizing<String>,
}

impl Words {
    /// The words from `text`, separated by single spaces, if there are
    /// [`WORD_COUNT`] of them. `text` is wiped either way.
    pub fn new(text: Zeroizing<String>) -> Option<Self> {
        let count = text.split(' ').filter(|word| !word.is_empty()).count();
        let whole = count == WORD_COUNT
            && text
                .split(' ')
                .all(|word| !word.is_empty() && word.chars().all(|c| c.is_alphabetic()));
        whole.then_some(Self { text })
    }

    /// [`Words::new`] for words the caller holds as plain text, such as a
    /// picture's stand-in words; they are copied into the buffer that wipes
    /// itself.
    pub fn from_text(text: &str) -> Option<Self> {
        Self::new(Zeroizing::new(text.to_owned()))
    }

    /// Each word, first to last.
    pub fn each(&self) -> impl Iterator<Item = &str> {
        self.text.split(' ')
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Words(<{WORD_COUNT} redacted>)")
    }
}

/// New words and what confirming them needs.
#[derive(Debug)]
pub struct Prepared {
    pub request_id: String,
    pub recovery_key_id: String,
    /// The vault keeps the words only if they are confirmed before this.
    pub expires_at_ms: i64,
    pub words: Words,
    /// The key the person's other computers agree on, never the one just made.
    /// None when they have none or disagree, or the vault doesn't know yet.
    pub fleet_recovery_key_id: Option<String>,
}

/// Why an operation on the recovery key didn't answer as asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The vault refused, with its code and, for a declined check, why.
    Refused {
        code: String,
        transient: bool,
        reason: Option<String>,
        retry_after_ms: Option<u64>,
    },
    /// The daemon refused the route before the vault saw the request.
    Route(String),
    /// The request never reached the vault.
    NotSent,
    /// The request may have reached the vault, but no answer came back.
    Lost,
    /// An answer came that this app can't read.
    Unreadable,
}

impl Failure {
    pub fn from_call(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) => Self::Route(refusal.code.clone()),
            other if super::maybe_sent(other) => Self::Lost,
            _ => Self::NotSent,
        }
    }

    /// The vault's or the route's refusal code, if it refused.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } | Self::Route(code) => Some(code),
            Self::NotSent | Self::Lost | Self::Unreadable => None,
        }
    }

    pub fn computer_check(&self) -> Option<super::vault_cards::ConfirmationRefusal> {
        let Self::Refused {
            code,
            reason,
            retry_after_ms,
            ..
        } = self
        else {
            return None;
        };
        super::vault_cards::ConfirmationRefusal::computer_check(
            code,
            reason.as_deref()?,
            *retry_after_ms,
        )
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    result: T,
}

#[derive(Deserialize)]
struct MaybeRefused {
    // A successful answer carries no `error`.
    #[serde(default)]
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    code: String,
    // A refusal without a class still refuses by its code; only a transient
    // one changes how it is worded.
    #[serde(default)]
    class: Option<String>,
    // Only a declined or unavailable check says why.
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    retry_after_ms: Option<u64>,
}

/// The answer `reply` carries, once neither the call nor the vault refused.
fn answered<'a>(reply: Result<&'a [u8], &CallError>) -> Result<&'a [u8], Failure> {
    let body = reply.map_err(Failure::from_call)?;
    let envelope: Envelope<MaybeRefused> =
        serde_json::from_slice(body).map_err(|_| Failure::Unreadable)?;
    match envelope.result.error {
        Some(refusal) => Err(Failure::Refused {
            transient: refusal.class.as_deref() == Some("transient"),
            code: refusal.code,
            reason: refusal.reason,
            retry_after_ms: refusal.retry_after_ms,
        }),
        None => Ok(body),
    }
}

/// `recovery.status`'s answer.
pub fn decode_status(reply: Result<&[u8], &CallError>) -> Result<Status, Failure> {
    let body = answered(reply)?;
    serde_json::from_slice::<Envelope<Status>>(body)
        .map(|envelope| envelope.result)
        .map_err(|_| Failure::Unreadable)
}

/// `recovery.key_change_discard`'s answer: the state after the change was
/// thrown away.
pub fn decode_discard(reply: Result<&[u8], &CallError>) -> Result<Status, Failure> {
    decode_status(reply)
}

/// `recovery.key_create_confirm`'s answer: the id of the key now kept.
pub fn decode_confirm(reply: Result<&[u8], &CallError>) -> Result<String, Failure> {
    confirmed_id(reply)
}

/// `recovery.lock_confirm`'s answer: the id of the key now accepted.
pub fn decode_lock_confirm(reply: Result<&[u8], &CallError>) -> Result<String, Failure> {
    confirmed_id(reply)
}

fn confirmed_id(reply: Result<&[u8], &CallError>) -> Result<String, Failure> {
    #[derive(Deserialize)]
    struct Kept {
        recovery_key_id: String,
    }
    let body = answered(reply)?;
    serde_json::from_slice::<Envelope<Kept>>(body)
        .map(|envelope| envelope.result.recovery_key_id)
        .map_err(|_| Failure::Unreadable)
}

/// `recovery.key_create_prepare`'s answer. It takes the answer's bytes and
/// wipes them once read, whatever they held.
pub fn decode_prepare(reply: Result<Vec<u8>, CallError>) -> Result<Prepared, Failure> {
    #[derive(Deserialize)]
    struct Answer<'a> {
        request_id: String,
        recovery_key_id: String,
        expires_at_ms: i64,
        // Borrowed from the answer's bytes, which are wiped below, so the
        // words are copied once, into the buffer that wipes itself.
        #[serde(borrow)]
        words: Cow<'a, str>,
        // Older vaults never send it. One this app can't read is no reason to
        // refuse the person a key.
        #[serde(default)]
        fleet_recovery_key_id: Option<serde_json::Value>,
    }
    let body = match reply {
        Ok(body) => Zeroizing::new(body),
        Err(error) => return Err(Failure::from_call(&error)),
    };
    answered(Ok(&body))?;
    let answer: Envelope<Answer> =
        serde_json::from_slice(&body).map_err(|_| Failure::Unreadable)?;
    let Answer {
        request_id,
        recovery_key_id,
        expires_at_ms,
        words,
        fleet_recovery_key_id,
    } = answer.result;
    let fleet_recovery_key_id = fleet_recovery_key_id
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .filter(|id| passkey::key_id(id))
        .map(str::to_owned);
    let words = Words::new(Zeroizing::new(words.into_owned())).ok_or(Failure::Unreadable)?;
    Ok(Prepared {
        request_id,
        recovery_key_id,
        expires_at_ms,
        words,
        fleet_recovery_key_id,
    })
}

#[cfg(test)]
mod tests;
