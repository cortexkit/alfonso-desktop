//! The note of a join to another main computer that is under way
//! (`main-computer.json`), so that Alfonso goes on with it after a restart.

use alfonso_core::panes::computers::main_computer::{NOTE_FILE, Note};

use super::App;

impl App {
    fn main_computer_path(&self) -> Option<std::path::PathBuf> {
        Some(self.appearance_path.as_ref()?.parent()?.join(NOTE_FILE))
    }

    /// The note the app kept, if there is one it can read.
    pub(crate) fn kept_main_computer(&self) -> Option<Note> {
        let bytes = std::fs::read(self.main_computer_path()?).ok()?;
        serde_json::from_slice::<Option<Note>>(&bytes).ok()?
    }

    /// Keeps `note`, or that there is none. A run that only looks keeps it
    /// unsaved, as it does the appearance.
    pub(crate) fn save_main_computer(&self, note: Option<&Note>) {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return;
        }
        let Some(path) = self.main_computer_path() else {
            return;
        };
        let Some(folder) = path.parent() else {
            return;
        };
        let bytes = serde_json::to_vec(&note).expect("the note serializes");
        if let Err(error) =
            std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, bytes))
        {
            alfonso_core::log_line!("could not save {}: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Options;

    /// The note survives a restart, and its end clears it. A window a script
    /// drives writes none.
    #[test]
    fn main_computer_note_is_kept_until_it_is_cleared() {
        let folder = std::env::temp_dir().join(format!("alfonso-main-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let note = Note {
            computer: "51c3".into(),
            name: Some("server".into()),
        };
        let script = App::with_config(Options::default(), Some(&folder), true);
        script.save_main_computer(Some(&note));
        let app = App::with_config(Options::default(), Some(&folder), false);
        assert_eq!(app.kept_main_computer(), None);
        app.save_main_computer(Some(&note));
        let next = App::with_config(Options::default(), Some(&folder), false);
        assert_eq!(next.kept_main_computer(), Some(note));
        next.save_main_computer(None);
        assert_eq!(app.kept_main_computer(), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
