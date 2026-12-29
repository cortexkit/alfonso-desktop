//! Where the unsent drafts stand on disk: the drafts file, and beside it a
//! folder with the files of the messages on their way and of those that aren't
//! sent yet, each once, named by
//! the SHA-256 of its bytes. Saving the drafts file then writes words alone.
//!
//! Every file is written beside its place and renamed into it, so a stop in
//! the middle leaves what stood there. A message's files are written before
//! the drafts file that names them, and one that nothing names anymore is
//! removed only after that.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Drafts, FILE};
use crate::saved_copies::write_private;
use crate::wire::outbox::is_sha256;
use crate::wire::upload::sha256;

/// The folder's name, beside the drafts file.
pub const FOLDER: &str = "drafts-files";

/// The drafts file of one configuration folder. It has one writer at a time.
pub struct Store {
    config: PathBuf,
    /// The files known to stand in the folder, by the bytes they were
    /// written or read as: the same allocation is never hashed or written
    /// twice.
    written: Vec<(Arc<[u8]>, String)>,
    /// What the drafts file named when the folder was last tidied. None
    /// before that.
    tidied: Option<BTreeSet<String>>,
    /// The drafts file couldn't be read: what it named isn't known, so
    /// nothing is removed from the folder.
    unread: bool,
}

impl Store {
    /// The store in `config`, and the drafts it holds, or why its file
    /// couldn't be read. A file of a message that can't be read, or that
    /// holds something else, is missing from its message.
    pub fn open(config: &Path) -> (Self, Result<Drafts, String>) {
        let mut store = Self {
            config: config.to_owned(),
            written: Vec::new(),
            tidied: None,
            unread: false,
        };
        let read = match std::fs::read_to_string(store.file()) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Drafts::default()),
            Err(error) => Err(error.to_string()),
            Ok(text) => Drafts::decode(&text).map_err(|error| error.to_string()),
        };
        let read = read.map(|mut drafts| {
            store.find_files(&mut drafts);
            drafts
        });
        store.unread = read.is_err();
        (store, read)
    }

    pub fn file(&self) -> PathBuf {
        self.config.join(FILE)
    }

    fn folder(&self) -> PathBuf {
        self.config.join(FOLDER)
    }

    fn find_files(&mut self, drafts: &mut Drafts) {
        for file in drafts.files_mut().filter(|file| file.is_missing()) {
            let Some(name) = file.sha256().map(str::to_owned) else {
                continue;
            };
            let held = self.written.iter().find(|(_, held)| *held == name);
            let bytes = held.map(|(bytes, _)| bytes.clone()).or_else(|| {
                let bytes = std::fs::read(self.folder().join(&name)).ok()?;
                (sha256(&bytes) == name).then(|| Arc::from(bytes))
            });
            match bytes {
                Some(bytes) => {
                    self.written.push((bytes.clone(), name));
                    file.found(bytes);
                }
                None => crate::log_line!("drafts: a message's file {name} is gone"),
            }
        }
    }

    /// Makes the drafts file hold `drafts`. What it held before stays when
    /// this fails.
    pub fn save(&mut self, mut drafts: Drafts) -> Result<(), String> {
        let folder = self.folder();
        let mut named = BTreeSet::new();
        for file in drafts.files_mut() {
            if !file.is_missing() {
                let bytes = file.bytes();
                let held = self
                    .written
                    .iter()
                    .find(|(held, _)| Arc::ptr_eq(held, bytes));
                let name = match held {
                    Some((_, name)) => name.clone(),
                    None => {
                        let name = sha256(bytes);
                        write_private(&folder, &name, bytes).map_err(|error| error.to_string())?;
                        self.written.push((bytes.clone(), name.clone()));
                        name
                    }
                };
                file.stands_in(name);
            }
            named.extend(file.sha256().map(str::to_owned));
        }
        drafts.write(&self.file())?;
        self.written.retain(|(_, name)| named.contains(name));
        self.tidy(named);
        Ok(())
    }

    /// Removes from the folder what the drafts file just saved doesn't name,
    /// and the folder once it is empty.
    fn tidy(&mut self, named: BTreeSet<String>) {
        if self.unread || self.tidied.as_ref() == Some(&named) {
            return;
        }
        let folder = self.folder();
        let Ok(entries) = std::fs::read_dir(&folder) else {
            self.tidied = Some(named);
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // A name with more around it is one whose writing was cut off.
            let whole = name.trim_start_matches('.').trim_end_matches(".new");
            if is_sha256(whole)
                && !named.contains(name)
                && let Err(error) = std::fs::remove_file(entry.path())
            {
                crate::log_line!("drafts: {name} could not be removed: {error}");
            }
        }
        if named.is_empty() {
            // It stays when something else is in it.
            let _ = std::fs::remove_dir(&folder);
        }
        self.tidied = Some(named);
    }
}

#[cfg(test)]
mod tests;
