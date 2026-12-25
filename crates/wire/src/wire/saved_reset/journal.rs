//! Keeps the ids of saved-reset requests that have no definite answer yet.
//!
//! Insula uses a request id at most once. If the person retries, sending an
//! open id finds out what happened to the earlier request without spending
//! a second reset.
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{SavedResets, Settled, new_id};

type Ids = HashMap<String, String>;

/// The file of open reset ids.
#[derive(Clone)]
pub struct ResetFiles {
    path: PathBuf,
}

/// The id already written for a saved-reset request.
pub struct ResetRequest {
    id: String,
}

impl ResetRequest {
    /// The request id to send, already written to disk.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl ResetFiles {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Reuse an open id if there is one or make a new id. The id must be on
    /// disk before the request can be sent.
    pub fn id_to_send(&self, key: &str, attempts: &mut SavedResets) -> Option<ResetRequest> {
        match self.prepare(key) {
            Ok(request) => Some(request),
            Err(error) => {
                attempts.could_not_save(key, &error);
                None
            }
        }
    }

    fn prepare(&self, key: &str) -> Result<ResetRequest, String> {
        let mut open = read(&self.path)?;
        let id = open.entry(key.into()).or_insert_with(new_id).clone();
        write(&self.path, &open)?;
        Ok(ResetRequest { id })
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

    fn close(&self, key: &str, sent: ResetRequest) -> Result<(), String> {
        let mut open = read(&self.path)?;
        if open.get(key) == Some(&sent.id) {
            open.remove(key);
            write(&self.path, &open)?;
        }
        Ok(())
    }
}

/// The file is a map of open ids, which may be under an `open` field in an
/// existing file. Only open ids matter when a person retries a request.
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
    let temporary = path.with_extension(new_id());
    let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map_err(|error| error.to_string())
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
