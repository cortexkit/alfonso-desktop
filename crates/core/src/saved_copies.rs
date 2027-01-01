//! The app's own files across a change of version, so that going back to an
//! older one loses nothing.
//!
//! `version.json` keeps which version ran last and when it first ran. At
//! the first start of a newer version, before it reads anything, the app's
//! files are copied to `before/<old version>/`; one copy is kept, the
//! newest. At every start, a file the running version can't read is moved
//! aside (`views.json` to `views.unreadable.json`) and that version's own
//! copy takes its place, if there is one. A file it can read is used as it
//! is, so nothing written since the update disappears.
//!
//! The pairing store and the approval key are no part of this. Both keep
//! counters whose numbers must never repeat, and an old copy put back would
//! count from an old number again.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::panes::settings::updates::Notes;
use crate::versions::numbers;

/// The file that keeps which version ran last.
pub const VERSION_FILE: &str = "version.json";
/// The folder of the copies, one folder to a version.
pub const COPIES: &str = "before";
/// How long "Updated to 0.1.1" stays on the status bar at most.
const NEWS_FOR_MS: i64 = 24 * 60 * 60 * 1000;

/// A copy being made. It gets its version's name once it is whole.
const MAKING: &str = ".new";
/// Before the version's name, the copy a new one is taking the place of.
const REPLACED: &str = ".old-";

/// One of the app's own files, and whether this version can read `bytes`
/// as that file's contents.
#[derive(Clone, Copy)]
pub struct SavedFile {
    pub name: &'static str,
    pub reads: fn(bytes: &[u8]) -> bool,
}

/// How long after a copy opened itself again the next one doesn't.
const REOPENED_LATELY_MS: i64 = 10 * 60 * 1000;

/// How long what a copy noted of its windows counts for the next one. Opening
/// again takes seconds. Later it is the person who opened Alfonso.
const WINDOWS_LEFT_FOR_MS: i64 = 90 * 1000;

/// How the windows of a copy stood as it closed by itself to be opened again.
/// The person may have been in another program meanwhile, and the next copy
/// mustn't come in front of that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsLeft {
    at_ms: i64,
    /// The person was in one of them.
    pub active: bool,
    /// Which were minimized, by their place among the saved windows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minimized: Vec<usize>,
}

/// What `version.json` holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The version that ran last.
    pub version: String,
    /// When that version first ran, in milliseconds since the epoch.
    pub first_ran_at_ms: i64,
    /// Whether nothing is left to say about the update to it. A file
    /// without this member says nothing, the quieter of the two.
    #[serde(default = "nothing_to_say")]
    seen: bool,
    /// The release notes of versions a report named before they were
    /// installed. Afterwards no report names them. A file without this
    /// member has none.
    #[serde(default)]
    notes: Vec<KeptNotes>,
    /// When a copy last closed to have itself opened again, without a press.
    /// A file without this member tells of none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reopened_at_ms: Option<i64>,
    /// What that copy noted of its windows, until the next one has read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    windows_left: Option<WindowsLeft>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct KeptNotes {
    version: String,
    url: String,
}

fn nothing_to_say() -> bool {
    true
}

/// What the status bar says after an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    pub version: String,
    /// The release notes the report linked to while the version waited.
    pub notes: Option<Notes>,
}

impl Record {
    fn new(version: &str, now: i64, seen: bool) -> Self {
        Self {
            version: version.to_owned(),
            first_ran_at_ms: now,
            seen,
            notes: Vec::new(),
            reopened_at_ms: None,
            windows_left: None,
        }
    }

    /// Whether a copy closed to have itself opened again a short time before
    /// `now`, or after it where the computer's clock was set back.
    pub fn reopened_lately(&self, now: i64) -> bool {
        self.reopened_at_ms.is_some_and(|at| {
            (-REOPENED_LATELY_MS..REOPENED_LATELY_MS).contains(&now.saturating_sub(at))
        })
    }

    /// This copy is about to do so.
    pub fn reopens(&mut self, now: i64) {
        self.reopened_at_ms = Some(now);
    }

    /// This copy closes by itself at `now`, with its windows as they stand.
    pub fn leaves(&mut self, now: i64, active: bool, minimized: Vec<usize>) {
        self.windows_left = Some(WindowsLeft {
            at_ms: now,
            active,
            minimized,
        });
    }

    /// What the copy before noted of its windows, where this one opened in its
    /// place a short time after.
    pub fn windows_left(&self, now: i64) -> Option<&WindowsLeft> {
        let left = self.windows_left.as_ref()?;
        (0..=WINDOWS_LEFT_FOR_MS)
            .contains(&now.saturating_sub(left.at_ms))
            .then_some(left)
    }

    /// Lets go of that note, whatever its age: it counts for one start. Returns
    /// whether there was one.
    pub fn forget_windows_left(&mut self) -> bool {
        self.windows_left.take().is_some()
    }

    /// What is left to say about the update to the running version.
    pub fn news(&self, now: i64) -> Option<News> {
        let ran = now.saturating_sub(self.first_ran_at_ms);
        (!self.seen && (-NEWS_FOR_MS..NEWS_FOR_MS).contains(&ran)).then(|| News {
            version: self.version.clone(),
            notes: self
                .notes
                .iter()
                .find(|kept| kept.version == self.version)
                .and_then(|kept| Notes::from_url(&kept.url)),
        })
    }

    /// The person pressed or closed what was said about the update.
    pub fn close_news(&mut self) {
        self.seen = true;
    }

    /// Keeps the release notes of `offered`, a version the report lists as
    /// an update, beside those of the version that waits and of the one
    /// that runs; any other version's go. Returns whether that changed
    /// anything.
    pub fn keep_notes(&mut self, offered: Option<(&str, &Notes)>, waiting: Option<&str>) -> bool {
        let mut notes: Vec<_> = self
            .notes
            .iter()
            .filter(|kept| {
                let version = kept.version.as_str();
                version == self.version
                    || waiting == Some(version)
                    || offered.is_some_and(|(offered, _)| offered == version)
            })
            .cloned()
            .collect();
        if let Some((version, link)) = offered {
            let url = link.url().to_owned();
            match notes.iter_mut().find(|kept| kept.version == version) {
                Some(kept) => kept.url = url,
                None => notes.push(KeptNotes {
                    version: version.to_owned(),
                    url,
                }),
            }
        }
        let changed = notes != self.notes;
        self.notes = notes;
        changed
    }

    /// Writes `version.json` into the app's folder.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        write_private(folder, VERSION_FILE, &serde_json::to_vec_pretty(self)?)
    }
}

/// Whether `version` was released after `than`. A build on the way to a release
/// is neither: it leaves the released version's copy as it is.
fn newer(version: &str, than: &str) -> bool {
    numbers(version)
        .zip(numbers(than))
        .is_some_and(|(version, than)| version > than)
}

/// The app starts as `version`: keeps the copy a newer version needs, puts
/// this version's own copy in place of each of `files` it can't read, and
/// returns what `version.json` now holds. Call it before anything reads
/// the files. A step that fails is logged and the app starts all the same.
pub fn start(folder: &Path, version: &str, now: i64, files: &[SavedFile]) -> Record {
    recover(folder);
    let held = read_record(folder);
    let record = match &held {
        Some(held) if held.version == version => held.clone(),
        Some(held) if newer(version, &held.version) => {
            if let Err(error) = copy(folder, &held.version, files) {
                crate::log_line!(
                    "the app's files could not be copied before {version} reads them: {error}"
                );
            }
            Record {
                notes: held.notes.clone(),
                reopened_at_ms: held.reopened_at_ms,
                windows_left: held.windows_left.clone(),
                ..Record::new(version, now, false)
            }
        }
        // Going back is no news, and the older version's own copy, made
        // when it was left, must stay.
        Some(held) => Record {
            notes: held.notes.clone(),
            reopened_at_ms: held.reopened_at_ms,
            windows_left: held.windows_left.clone(),
            ..Record::new(version, now, true)
        },
        // The first start ever, or files from before this record existed:
        // the version that wrote them has no name to keep a copy under.
        None => Record::new(version, now, true),
    };
    if held.as_ref() != Some(&record)
        && let Err(error) = record.write(folder)
    {
        crate::log_line!("could not save {VERSION_FILE}: {error}");
    }
    for file in files {
        if let Err(error) = replace_unreadable(folder, version, file) {
            crate::log_line!("{} could not be put back: {error}", file.name);
        }
    }
    record
}

fn read_record(folder: &Path) -> Option<Record> {
    let bytes = match fs::read(folder.join(VERSION_FILE)) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                crate::log_line!("could not open {VERSION_FILE}: {error}");
            }
            return None;
        }
    };
    serde_json::from_slice(&bytes)
        .inspect_err(|error| crate::log_line!("could not read {VERSION_FILE}: {error}"))
        .ok()
}

/// Finishes or undoes a copy the app was stopped in the middle of, so that
/// either the old copy or the new one is there.
fn recover(folder: &Path) {
    let before = folder.join(COPIES);
    if !is_folder(&before) {
        return;
    }
    let mended = (|| {
        remove(&before.join(MAKING))?;
        for entry in fs::read_dir(&before)? {
            let name = entry?.file_name();
            let Some(version) = name.to_str().and_then(|name| name.strip_prefix(REPLACED)) else {
                continue;
            };
            let (held, own) = (before.join(&name), before.join(version));
            if exists(&own) {
                remove(&held)?;
            } else {
                fs::rename(held, own)?;
            }
        }
        io::Result::Ok(())
    })();
    if let Err(error) = mended {
        crate::log_line!("an unfinished copy of the app's files is still there: {error}");
    }
}

/// Copies the app's files to `before/<old>/`, in place of any copy there,
/// and lets every other version's copy go. `old` is three numbers, so it
/// names a folder and nothing else.
fn copy(folder: &Path, old: &str, files: &[SavedFile]) -> io::Result<()> {
    let before = folder.join(COPIES);
    if !exists(&before) {
        make_folder(&before)?;
    } else if !is_folder(&before) {
        return Err(io::Error::other(format!("{COPIES} is not a folder")));
    }
    let making = before.join(MAKING);
    make_folder(&making)?;
    for file in files {
        let from = folder.join(file.name);
        // A link's target lies outside the app's folder and is not the
        // app's to copy.
        if is_file(&from) {
            let mut out = create_private(&making.join(file.name))?;
            io::copy(&mut File::open(&from)?, &mut out)?;
            out.sync_all()?;
        } else if exists(&from) {
            crate::log_line!("{} is not an ordinary file, so it wasn't copied", file.name);
        }
    }
    sync_folder(&making)?;
    let own = before.join(old);
    let replaced = before.join(format!("{REPLACED}{old}"));
    if exists(&own) {
        fs::rename(&own, &replaced)?;
    }
    fs::rename(&making, &own)?;
    sync_folder(&before)?;
    for entry in fs::read_dir(&before)? {
        let entry = entry?;
        if entry.file_name() != old {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// Moves `file` aside when this version can't read it, and puts this
/// version's own copy in its place if there is one it can read.
fn replace_unreadable(folder: &Path, version: &str, file: &SavedFile) -> io::Result<()> {
    let path = folder.join(file.name);
    let bytes = match fs::read(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        // Not a question of what is in it.
        bytes => bytes?,
    };
    if (file.reads)(&bytes) {
        return Ok(());
    }
    let aside = path.with_extension("unreadable.json");
    fs::rename(&path, &aside)?;
    crate::log_line!(
        "{} could not be read by this version; kept as {}",
        path.display(),
        aside.display()
    );
    let own = folder.join(COPIES).join(version);
    // The version of a development build could be anything.
    if numbers(version).is_none() || !is_folder(&folder.join(COPIES)) || !is_folder(&own) {
        return Ok(());
    }
    let own = own.join(file.name);
    if !is_file(&own) {
        return Ok(());
    }
    let bytes = fs::read(own)?;
    if (file.reads)(&bytes) {
        write_private(folder, file.name, &bytes)?;
        crate::log_line!("{} is {version}'s own copy again", file.name);
    }
    Ok(())
}

/// Whether anything is at `path`, a link that leads nowhere included.
fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn is_file(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|at| at.is_file())
}

fn is_folder(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|at| at.is_dir())
}

/// Removes whatever is at `path`; a link goes, not what it leads to.
fn remove(path: &Path) -> io::Result<()> {
    let at = match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        at => at?,
    };
    if at.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Makes a folder only this user can open. On Windows it takes the
/// permissions of the user's own configuration folder around it.
fn make_folder(path: &Path) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Makes a new file only this user can read, as [`make_folder`] does.
fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

/// Windows has no way to flush a folder through its own handle.
fn sync_folder(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Writes `bytes` beside `name` in `folder` and renames them into its place,
/// so the file is never there half written: a crash or a full disk leaves
/// the one before. Only one write of a file may run at a time.
pub fn write_private(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let making: PathBuf = folder.join(format!(".{name}.new"));
    remove(&making)?;
    let result = create_private(&making)
        .and_then(|mut out| {
            out.write_all(bytes)?;
            out.sync_all()
        })
        .and_then(|()| fs::rename(&making, folder.join(name)));
    if result.is_err() {
        let _ = remove(&making);
    }
    result
}

/// Writes `bytes` as `path`, a place the person picked. They are written
/// beside it under a name of their own and renamed into its place, so a full
/// disk leaves an earlier file there as it was, and no half of the new one.
/// Unlike [`write_private`] it makes no folder: one that is gone may have been
/// on a drive that was pulled out.
pub fn write_picked(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::other("no folder to write into"))?;
    let making = folder.join(format!(
        ".alfonso-{}.partial",
        crate::wire::outbox::new_id()
    ));
    let mut out = create_private(&making)?;
    let written = out.write_all(bytes).and_then(|()| out.sync_all());
    drop(out);
    let written = written.and_then(|()| fs::rename(&making, path));
    match &written {
        // Not every disk can flush a folder, and the file itself is flushed.
        Ok(()) => drop(sync_folder(folder)),
        Err(_) => drop(fs::remove_file(&making)),
    }
    written
}

#[cfg(test)]
#[path = "saved_copies_tests.rs"]
mod tests;
