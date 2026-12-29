//! Keeps the ids of saved-reset requests that have no definite answer yet.
//!
//! An unanswered id is only safe to reuse for a limited time. Keep its first
//! submission time beside it, and keep expired ids until the limits are read.
use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{SavedResets, Settled, new_id};

const RETRY_MS: i64 = 24 * 60 * 60 * 1000;
type Ids = HashMap<String, Entry>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
enum Entry {
    Timed(Record),
    Legacy(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    #[serde(default, deserialize_with = "read_time")]
    first_pressed_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    refresh_required: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

fn read_time<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<i64>, D::Error> {
    Ok(serde_json::Value::deserialize(input)?.as_i64())
}

impl Entry {
    fn record(self) -> Record {
        match self {
            Self::Timed(record) => record,
            Self::Legacy(id) => Record {
                id,
                first_pressed_ms: None,
                refresh_required: true,
            },
        }
    }
}

/// The file of open reset ids.
#[derive(Clone)]
pub struct ResetFiles {
    path: PathBuf,
}

/// What a gated press may do, after reading and updating the journal.
pub enum PreparedReset {
    Send(ResetRequest),
    Refresh(ResetRequest),
}

/// A journal entry as it stood when the press was handled.
#[derive(Debug)]
pub struct ResetRequest {
    record: Record,
    earliest_read_ms: Option<i64>,
}

impl ResetRequest {
    /// The request id to send, already written to disk.
    pub fn id(&self) -> &str {
        &self.record.id
    }

    /// An expired request with a known time cannot be retired by a reading
    /// from before it was submitted. An invalid or future time sets no limit.
    pub(super) fn earliest_read_ms(&self) -> Option<i64> {
        self.earliest_read_ms
    }
}

impl ResetFiles {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// A valid open id can go again; an expired one only permits a read. A
    /// new id and its first submission time must be on disk before sending.
    pub fn prepare(
        &self,
        key: &str,
        pressed_ms: i64,
        attempts: &mut SavedResets,
    ) -> Option<PreparedReset> {
        match self.prepare_inner(key, pressed_ms) {
            Ok(request) => Some(request),
            Err(error) => {
                attempts.could_not_save(key, &error);
                None
            }
        }
    }

    fn prepare_inner(&self, key: &str, pressed_ms: i64) -> Result<PreparedReset, String> {
        let mut open = read(&self.path)?;
        let mut record = if let Some(entry) = open.get(key) {
            entry.clone().record()
        } else {
            if pressed_ms <= 0 {
                return Err("the clock doesn’t give a valid time".into());
            }
            Record {
                id: new_id(),
                first_pressed_ms: Some(pressed_ms),
                refresh_required: false,
            }
        };
        // Once expiry is noticed, changing the clock back must not make an
        // expired id eligible again, including after a restart.
        let age_ms = record
            .first_pressed_ms
            .filter(|&first| first > 0)
            .map(|first| pressed_ms.saturating_sub(first));
        record.refresh_required |= !age_ms.is_some_and(|age| (0..RETRY_MS).contains(&age));
        open.insert(key.to_owned(), Entry::Timed(record.clone()));
        write(&self.path, &open)?;
        let request = ResetRequest {
            earliest_read_ms: record
                .first_pressed_ms
                .filter(|_| age_ms.is_some_and(|age| age >= RETRY_MS)),
            record,
        };
        Ok(if request.record.refresh_required {
            PreparedReset::Refresh(request)
        } else {
            PreparedReset::Send(request)
        })
    }

    /// A definite reply closes the id so the next attempt doesn't reuse it.
    pub fn settle(
        &self,
        attempts: &mut SavedResets,
        key: String,
        sent: ResetRequest,
        settled: Settled,
    ) {
        log_line!("saved resets: {key}: {}", settled.text);
        if !settled.keep_id
            && let Err(error) = self.close(&key, sent)
        {
            log_line!("saved resets: could not forget the settled request id: {error}");
        }
        attempts.record_settled(key, settled);
    }

    /// Retires just the expired entry the fresh read was started for.
    pub(super) fn retire(&self, key: &str, expired: ResetRequest) -> bool {
        expired.record.refresh_required
            && self.close(key, expired).unwrap_or_else(|error| {
                log_line!("saved resets: could not retire the expired request id: {error}");
                false
            })
    }

    fn close(&self, key: &str, sent: ResetRequest) -> Result<bool, String> {
        let mut open = read(&self.path)?;
        if open.get(key) != Some(&Entry::Timed(sent.record)) {
            return Ok(false);
        }
        open.remove(key);
        write(&self.path, &open)?;
        Ok(true)
    }
}

/// The file is a map of open entries. One older format wrapped it in `open`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Journal { open: Ids },
    Open(Ids),
}

fn write(path: &Path, open: &Ids) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(open).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    // Keep the last good ids if replacing the file fails halfway through.
    replace(path, &path.with_extension(new_id()), &bytes).map_err(|error| error.to_string())
}

fn replace(path: &Path, temporary: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(temporary, path));
    // Only clean up a temporary file this write created.
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

/// Whether this version can read `bytes` as the file of open ids.
pub fn reads(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Stored>(bytes).is_ok()
}

fn read(path: &Path) -> Result<Ids, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Stored>(&bytes)
            .map(|stored| match stored {
                Stored::Journal { open } | Stored::Open(open) => open,
            })
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Ids::new()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
