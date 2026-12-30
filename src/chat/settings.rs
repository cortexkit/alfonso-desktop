//! Stores the window's chat-level preferences.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::levels::Levels;

#[cfg(test)]
mod tests;

/// Which changed defaults the saved levels have taken over already. It stands
/// beside the levels, because Alfonso 0.2.2 and older leave out a levels file
/// with a member they don't know, and a person may go back to one.
pub(crate) const TAKEN_OVER_FILE: &str = "chat-levels-taken-over.json";

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct TakenOver {
    /// Work notes stand where they were written. Without the member nothing
    /// was taken over yet. Afterwards a person may group them again, and that
    /// choice has to outlast the next start.
    #[serde(default)]
    work_notes: bool,
}

#[derive(Default)]
pub(crate) struct File {
    path: Option<PathBuf>,
    /// Set until it is on disk that this start took a new default over: whether
    /// that changed the levels.
    taken_over: Option<bool>,
    /// Writes the file; the app's own, which its quit waits for.
    pub(crate) saves: crate::snapshot_writer::Saves,
}

impl File {
    pub fn open(config: Option<&Path>) -> (Self, Levels) {
        let path = config.map(|dir| dir.join("chat-levels.json"));
        let mut levels = path.as_deref().map_or_else(Levels::default, |path| {
            match std::fs::read_to_string(path) {
                Ok(text) => Levels::from_text(&text),
                Err(error) => {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        alfonso_core::log_line!("could not open {}: {error}", path.display());
                    }
                    Levels::default()
                }
            }
        });
        let before = config
            .and_then(|dir| std::fs::read(dir.join(TAKEN_OVER_FILE)).ok())
            .and_then(|bytes| serde_json::from_slice::<TakenOver>(&bytes).ok())
            .unwrap_or_default();
        let file = Self {
            path,
            taken_over: (!before.work_notes).then(|| levels.notes_stay_in_place()),
            ..Self::default()
        };
        (file, levels)
    }

    /// Writes down what [`File::open`] took over, also when it changed nothing:
    /// a level that is saved later was chosen with the new default.
    pub fn keep_taken_over(&mut self, levels: &Levels, looks_only: bool) {
        let Some(changed) = self.taken_over.take().filter(|_| !looks_only) else {
            return;
        };
        if changed {
            self.save(levels, false);
        }
        if let Some(path) = &self.path {
            let now = TakenOver { work_notes: true };
            let bytes = serde_json::to_vec(&now).expect("a flag serializes");
            self.saves
                .save(&path.with_file_name(TAKEN_OVER_FILE), bytes);
        }
    }

    pub fn save(&self, levels: &Levels, looks_only: bool) {
        if looks_only {
            return;
        }
        let Some(path) = &self.path else { return };
        let text = levels.to_text().expect("chat levels serialize");
        self.saves.save(path, text.into());
    }
}
