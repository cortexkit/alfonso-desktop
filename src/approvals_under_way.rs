//! The app's file of approvals whose second write isn't over yet
//! (`alfonso_core::approvals_under_way`, which says what is in it and why):
//! where it is written, and the step that brings each approval back once its
//! card is listed again after a start.

use std::path::{Path, PathBuf};

use alfonso_core::approvals_under_way::{FILE, Store, UnderWay, Written};

use crate::shown::Shown;
use crate::snapshot_writer::{Saves, before_a_send};
use crate::state::App;

/// The entries and which lists of cards were last looked through for them.
/// The default keeps nothing.
#[derive(Default)]
pub(crate) struct State {
    under_way: UnderWay,
    seen: Option<u64>,
}

struct SavedFile {
    saves: Saves,
    path: PathBuf,
}

impl Store for SavedFile {
    fn save(&self, bytes: Vec<u8>) {
        self.saves.save(&self.path, bytes);
    }

    fn written(&self) -> Written {
        Box::pin(before_a_send(self.saves.queued(&self.path)))
    }
}

impl State {
    /// Reads the file in `folder`, once.
    pub(crate) fn open(folder: &Path, saves: &Saves, now: i64) -> Self {
        let path = folder.join(FILE);
        let read = match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                alfonso_core::log_line!("{} could not be read: {error}", path.display());
                None
            }
        };
        let store = Box::new(SavedFile {
            saves: saves.clone(),
            path,
        });
        Self {
            under_way: UnderWay::open(read.as_deref(), now, store),
            seen: None,
        }
    }

    /// Has the rules of all three routes keep what they send here, and go on
    /// with what was read.
    pub(crate) fn hand_to(self, s: &mut App) {
        s.data.approval_keys.keep_grants_in(self.under_way.clone());
        s.panes.ask_dialog.keep_grants_in(self.under_way.clone());
        s.approvals_under_way = self;
    }
}

/// Looks whether a changed list holds the card of an approval that the app's
/// last run left unfinished, before anything of that list is drawn: a card
/// must never offer Decline while the vault may hold its grant. An unfinished
/// approval of a permission card is brought back by that card's own driver
/// (`source::approval_key`), which knows the connection and the key. Returns
/// whether any came back.
pub(crate) fn poll(s: &mut App) -> bool {
    let version = Shown::version(&s.data.approvals);
    if s.approvals_under_way.seen == Some(version) {
        return false;
    }
    s.approvals_under_way.seen = Some(version);
    let now = s.app_clock_ms();
    let approvals = &s.data.approvals;
    s.approvals_under_way
        .under_way
        .prune(|computer| approvals.clock_on(computer).their_time(now));
    crate::panes::ask_dialog::take_back(s)
}

#[cfg(test)]
pub(crate) mod folder {
    //! A folder of a test, in which one app leaves what the next one finds.

    use super::*;

    pub(crate) struct Folder(PathBuf);

    impl Folder {
        pub(crate) fn new(test: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("alfonso-under-way-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        /// Has a window keep its approvals here, and take in what is kept,
        /// as an app that starts does.
        pub(crate) fn starts(&self) -> impl FnOnce(&mut App) + 'static + use<> {
            let folder = self.0.clone();
            move |s| {
                let (saves, now) = (s.saves.clone(), s.app_clock_ms());
                State::open(&folder, &saves, now).hand_to(s);
            }
        }

        pub(crate) fn entries(&self) -> Vec<serde_json::Value> {
            match std::fs::read(self.0.join(FILE)) {
                Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
                Err(_) => Vec::new(),
            }
        }

        /// The one entry's stage; none without an entry.
        pub(crate) fn stage(&self) -> Option<String> {
            let entries = self.entries();
            assert!(entries.len() < 2);
            Some(entries.first()?["stage"].as_str()?.to_owned())
        }

        pub(crate) fn plant(&self, entries: &[serde_json::Value]) {
            std::fs::write(self.0.join(FILE), serde_json::to_vec(entries).unwrap()).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
