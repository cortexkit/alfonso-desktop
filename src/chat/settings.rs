//! Stores the window's chat-level preferences.

use std::path::{Path, PathBuf};

use super::levels::Levels;

#[derive(Default)]
pub(crate) struct File {
    path: Option<PathBuf>,
    /// Writes the file; the app's own, which its quit waits for.
    pub(crate) saves: crate::snapshot_writer::Saves,
}

impl File {
    pub fn open(config: Option<&Path>) -> (Self, Levels) {
        let path = config.map(|dir| dir.join("chat-levels.json"));
        let levels = path.as_deref().map_or_else(Levels::default, |path| {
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
        let file = Self {
            path,
            ..Self::default()
        };
        (file, levels)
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
