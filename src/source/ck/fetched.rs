//! The `ck` that Alfonso Setup runs for a first install. It doesn't come with
//! the download: it's the current one, fetched from CortexKit's signed release
//! list when the person starts the install, into a folder that only they can
//! write to. The same one opens Alfonso at the end. The folder goes with the
//! last that uses it, or with the program.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use cortexkit_ck_fetch::{FetchError, FetchErrorClass, fetch_ck};

/// The one this process fetched. A second try uses it again.
static HERE: Mutex<Option<Arc<Fetched>>> = Mutex::new(None);

/// How the names of these folders begin.
const FOLDER: &str = "ck-";
/// What an earlier Alfonso Setup couldn't remove, because its install was
/// still at work, is removed by one that starts this much later.
const LEFT: Duration = Duration::from_secs(24 * 60 * 60);

pub(in crate::source) struct Fetched {
    /// On Windows it keeps the program from being replaced, so it has to
    /// live at least until the program runs.
    ck: cortexkit_ck_fetch::Fetched,
    folder: PathBuf,
}

impl Fetched {
    /// What starts it. It tells `ck` where the archive is that it came in,
    /// so that `ck` needn't download the same one again.
    pub(in crate::source) fn command(&self, args: Vec<String>) -> tokio::process::Command {
        let mut command = tokio::process::Command::from(self.ck.command());
        super::quietly(command.args(args));
        command
    }

    pub(in crate::source) fn path(&self) -> String {
        self.ck.program.display().to_string()
    }
}

impl Drop for Fetched {
    fn drop(&mut self) {
        // The handle on the program is given up after this body, so on
        // Windows the folder may stay: [`forget`] and the next start see to it.
        remove(&self.folder);
    }
}

/// Why there is no `ck`.
pub(in crate::source) enum NotFetched {
    /// The line `ck` itself would have written about it.
    Refused(String),
    Cancelled,
}

/// The `ck` this process has fetched already, if any.
pub(in crate::source) fn here() -> Option<Arc<Fetched>> {
    HERE.lock().unwrap().clone()
}

/// Fetches the current `ck`. It blocks for as long as the download takes, and
/// ends soon after `cancelled` is set.
pub(in crate::source) fn fetch(
    mut on_download: impl FnMut(u64, u64),
    cancelled: &AtomicBool,
) -> Result<Arc<Fetched>, NotFetched> {
    if let Some(here) = here() {
        return Ok(here);
    }
    let folder = match own_folder() {
        Ok(folder) => folder,
        Err(error) => {
            alfonso_core::log_line!("setup: no folder to download to: {error}");
            let class = match error.kind() {
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                    FetchErrorClass::NoSpace
                }
                _ => FetchErrorClass::CannotWrite,
            };
            let error = FetchError::new(class, error.to_string());
            return Err(NotFetched::Refused(error.stream_line()));
        }
    };
    match fetch_ck(&folder, &mut on_download, &|| {
        cancelled.load(Ordering::Relaxed)
    }) {
        Ok(ck) => {
            alfonso_core::log_line!("setup: fetched ck {}", ck.version);
            let fetched = Arc::new(Fetched { ck, folder });
            *HERE.lock().unwrap() = Some(fetched.clone());
            Ok(fetched)
        }
        Err(error) => {
            remove(&folder);
            if error.class() == FetchErrorClass::Cancelled {
                return Err(NotFetched::Cancelled);
            }
            let line = error.stream_line();
            alfonso_core::log_line!("setup: couldn't fetch ck: {}", line.trim_end());
            Err(NotFetched::Refused(line))
        }
    }
}

/// The process ends: removes what it fetched, unless an install that goes on
/// without the window still runs from there.
pub(crate) fn forget() {
    let here = HERE.lock().unwrap().take();
    if let Some(folder) = here.and_then(|fetched| {
        let folder = fetched.folder.clone();
        Arc::into_inner(fetched).map(|_| folder)
    }) {
        remove(&folder);
    }
}

/// An empty folder that only the person can write to.
fn own_folder() -> io::Result<PathBuf> {
    let caches = dirs::cache_dir().ok_or(io::ErrorKind::NotFound)?;
    let home = caches.join(alfonso_core::instance::SETUP_NAME);
    std::fs::create_dir_all(&home)?;
    clear(&home, SystemTime::now());
    for at in 0..100 {
        let folder = home.join(format!("{FOLDER}{}-{at}", std::process::id()));
        match subc_os::create_private_directory_exclusive(&folder) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| folder),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Removes what earlier runs left in `home`.
fn clear(home: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(home) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(FOLDER));
        let old = entry
            .metadata()
            .and_then(|found| found.modified())
            .is_ok_and(|made| now.duration_since(made).is_ok_and(|age| age >= LEFT));
        if ours && old {
            remove(&entry.path());
        }
    }
}

fn remove(folder: &Path) {
    if let Err(error) = std::fs::remove_dir_all(folder)
        && error.kind() != io::ErrorKind::NotFound
    {
        alfonso_core::log_line!("setup: left {}: {error}", folder.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_folders_of_its_own_are_cleared() {
        let home = std::env::temp_dir().join(format!("alfonso-fetched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for name in ["ck-1-0", "Licenses"] {
            std::fs::create_dir_all(home.join(name)).unwrap();
        }
        std::fs::write(home.join("ck-1-0").join("ck"), "a program").unwrap();
        let now = SystemTime::now();
        clear(&home, now);
        assert!(
            home.join("ck-1-0").exists(),
            "an install may still run there"
        );
        clear(&home, now + LEFT + Duration::from_secs(60));
        assert!(!home.join("ck-1-0").exists());
        assert!(home.join("Licenses").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// From the real list. Each release runs it on every system, as the last
    /// proof that a person who opens Alfonso Setup gets a `ck` that starts.
    #[test]
    #[ignore = "needs the internet and loads the current ck"]
    fn the_released_ck_arrives_whole_and_starts() {
        let mut steps = Vec::new();
        let here = AtomicBool::new(false);
        let fetched = match fetch(|done, total| steps.push((done, total)), &here) {
            Ok(fetched) => fetched,
            Err(NotFetched::Cancelled) => panic!("nobody cancelled it"),
            Err(NotFetched::Refused(line)) => panic!("{line}"),
        };
        let (done, total) = *steps.last().expect("it said how far it is");
        assert!(total > 0 && done == total, "{done} of {total}");
        let answer = fetched.ck.command().arg("--version").output().unwrap();
        let said = String::from_utf8_lossy(&answer.stdout).into_owned();
        assert!(said.contains(&fetched.ck.version), "{said}");
        let folder = fetched.folder.clone();
        drop(fetched);
        forget();
        assert!(!folder.exists(), "nothing of it stays");
    }
}
