//! The copies of chats' lists on this computer's disk, by which a chat stands
//! at once when it is first shown after a start.
//!
//! Each chat has one file, named by a digest of its key. Its first line says
//! whose copy it is ([`Head`]), the rest is what the list's own crate wrote.
//! A copy is only a help: one that is broken, of another version or of
//! something else is removed with a line in the log, and the chat is read as
//! if there had been none.
//!
//! Everything here reads and writes files, so it runs on the one thread of a
//! [`Shelf`], never the window's. The jobs run in the order they were given,
//! so a chat that is left and shown again reads what was just written.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, SystemTime};

use alfonso_chat::list::shared::Held;
use alfonso_core::log_line;
use alfonso_core::wire::transcript::Key;
use alfonso_core::wire::upload::sha256;
use serde::{Deserialize, Serialize};

/// How much of a chat is kept: its newest entries, at most so many and so
/// many bytes.
pub(super) const ENTRIES: usize = 200;
pub(super) const BYTES: usize = 512 * 1024;
/// A file longer than this is no copy of ours: the entries' own bytes are
/// counted above, their frame and the first line are not.
const LONGEST: u64 = 4 * BYTES as u64;
/// How much all copies take together.
const ROOM: u64 = 200 * 1024 * 1024;
/// A copy nobody wrote or read for this long is removed. Nothing tells the app
/// of a quick session that was deleted from another device while it was closed,
/// and that one's copy would stay for ever otherwise.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The form of the first line and of what follows it.
const FORM: u32 = 1;
const ENDING: &str = ".chat";
/// Earlier versions of the app kept chats here in a form that nothing reads any
/// more, some of them in a folder of their own.
const EARLIER: &str = ".json";
const EARLIER_FOLDER: &str = "quick";
const PART: &str = ".part";

/// A file's first line.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Head {
    form: u32,
    harness: String,
    session: String,
    #[serde(flatten)]
    owner: Owner,
}

/// Whose chat it is, for the day the Fonso is gone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Owner {
    /// The Fonso, when one is known to own the chat.
    pub(super) fonso: Option<String>,
    /// The chat was read from a paired computer. Whether its Fonso still
    /// exists can't be said while that computer is away.
    pub(super) paired: bool,
}

/// The folder of the copies.
pub(super) struct Folder {
    path: PathBuf,
    room: u64,
}

impl Folder {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path, room: ROOM }
    }

    fn file(&self, chat: &Key) -> PathBuf {
        let name = sha256(format!("{}\n{}", chat.0, chat.1).as_bytes());
        self.path.join(name + ENDING)
    }

    /// What the copy of `chat` holds, if there is one of this version. Reading it
    /// counts as use, which keeps it for longer.
    pub(super) fn read(&self, chat: &Key, now: SystemTime) -> Option<Held> {
        let path = self.file(chat);
        let copy = match open(&path) {
            Ok((head, copy)) if (&head.harness, &head.session) == (&chat.0, &chat.1) => copy,
            Ok(_) => return let_go(&path, "it is another chat’s"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => return let_go(&path, &error.to_string()),
        };
        let Some(held) = Held::from_kept(&copy) else {
            return let_go(&path, "it isn’t in this version’s form");
        };
        if let Err(error) = used(&path, now) {
            log_line!("chat copy: {}: {error}", path.display());
        }
        Some(held)
    }

    /// Puts `copy` in the place of the last one, whole or not at all.
    pub(super) fn write(&self, chat: &Key, owner: Owner, copy: &[u8], now: SystemTime) {
        let path = self.file(chat);
        let head = Head {
            form: FORM,
            harness: chat.0.clone(),
            session: chat.1.clone(),
            owner,
        };
        if let Err(error) = self.replace(&path, &head, copy, now) {
            log_line!("chat copy: couldn't write {}: {error}", path.display());
            return;
        }
        self.make_room();
    }

    fn replace(&self, path: &Path, head: &Head, copy: &[u8], now: SystemTime) -> io::Result<()> {
        make_folder(&self.path)?;
        let part = path.with_extension(PART.trim_start_matches('.'));
        // One left by a run that ended while it wrote.
        let _ = fs::remove_file(&part);
        let written = (|| {
            let mut file = for_this_user().write(true).create_new(true).open(&part)?;
            serde_json::to_writer(&mut file, head)?;
            file.write_all(b"\n")?;
            file.write_all(copy)?;
            file.set_modified(now)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&part, path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&part);
        }
        written
    }

    /// Removes the copy of a chat that no longer exists or that no app may
    /// read.
    pub(super) fn remove(&self, chat: &Key) {
        remove(&self.file(chat));
    }

    /// Once after a start, before anything else: keeps other users out of a folder
    /// that an earlier version made, and removes what that version left in it.
    fn prepare(&self) {
        if !self.path.is_dir() {
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let own = fs::Permissions::from_mode(0o700);
            if let Err(error) = fs::set_permissions(&self.path, own) {
                log_line!("chat copies: {}: {error}", self.path.display());
            }
        }
        let quick = self.path.join(EARLIER_FOLDER);
        for folder in [&self.path, &quick] {
            for path in named_here(folder, 32, EARLIER) {
                remove(&path);
            }
        }
        // It stays when something else lies in it.
        let _ = fs::remove_dir(quick);
    }

    /// Removes the copies of chats that were read from paired computers.
    pub(super) fn remove_paired(&self) {
        for path in self.files(ENDING) {
            let head = File::open(&path).and_then(|file| head(&mut BufReader::new(file)));
            if head.is_ok_and(|head| head.owner.paired) {
                remove(&path);
            }
        }
    }

    /// Once after a start, when the whole fleet is known: removes the copies
    /// of chats whose Fonso isn't in `fonsos`, those nobody used for a long
    /// time, and those that can't be read.
    pub(super) fn sweep(&self, fonsos: &HashSet<String>, now: SystemTime) {
        for path in self.files(PART) {
            remove(&path);
        }
        for path in self.files(ENDING) {
            let head = match File::open(&path).and_then(|file| head(&mut BufReader::new(file))) {
                Ok(head) => head,
                Err(error) => {
                    let_go(&path, &error.to_string());
                    continue;
                }
            };
            let Owner { fonso, paired } = &head.owner;
            let gone = !paired && fonso.as_ref().is_some_and(|fonso| !fonsos.contains(fonso));
            let unused = last_used(&path)
                .is_some_and(|used| now.duration_since(used).is_ok_and(|age| age > KEPT_FOR));
            if gone || unused {
                remove(&path);
            }
        }
        self.make_room();
    }

    /// Removes the copies unused for longest until the others have room.
    fn make_room(&self) {
        let mut files: Vec<(SystemTime, u64, PathBuf)> = self
            .files(ENDING)
            .into_iter()
            .filter_map(|path| {
                let file = path.metadata().ok()?;
                Some((file.modified().ok()?, file.len(), path))
            })
            .collect();
        let mut taken: u64 = files.iter().map(|(_, bytes, _)| bytes).sum();
        files.sort();
        for (_, bytes, path) in files {
            if taken <= self.room {
                return;
            }
            remove(&path);
            taken -= bytes;
        }
    }

    /// The files here that this module named, by their ending.
    fn files(&self, ending: &str) -> Vec<PathBuf> {
        named_here(&self.path, 64, ending)
    }
}

/// The files in `folder` whose name is a digest of so many digits and `ending`.
fn named_here(folder: &Path, digits: usize, ending: &str) -> Vec<PathBuf> {
    let Ok(files) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let is_ours = |path: &PathBuf| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.and_then(|name| name.strip_suffix(ending))
            .is_some_and(|name| {
                name.len() == digits && name.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    };
    let paths = files.flatten().map(|file| file.path());
    paths.filter(is_ours).collect()
}

/// A file's first line and the copy after it.
fn open(path: &Path) -> io::Result<(Head, Vec<u8>)> {
    let file = File::open(path)?;
    if file.metadata()?.len() > LONGEST {
        return Err(broken("it is too long"));
    }
    let mut file = BufReader::new(file);
    let head = head(&mut file)?;
    let mut copy = Vec::new();
    file.take(LONGEST).read_to_end(&mut copy)?;
    Ok((head, copy))
}

fn head(file: &mut impl BufRead) -> io::Result<Head> {
    let mut line = Vec::new();
    file.take(LONGEST).read_until(b'\n', &mut line)?;
    let head: Head = serde_json::from_slice(&line)?;
    if head.form != FORM {
        return Err(broken("it is in another version’s form"));
    }
    Ok(head)
}

fn broken(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn last_used(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

fn used(path: &Path, now: SystemTime) -> io::Result<()> {
    OpenOptions::new().write(true).open(path)?.set_modified(now)
}

fn let_go(path: &Path, why: &str) -> Option<Held> {
    log_line!("chat copy: removed {}: {why}", path.display());
    remove(path);
    None
}

fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        log_line!("chat copy: couldn't remove {}: {error}", path.display());
    }
}

/// Opens a file only this user can read. On Windows the user's own cache
/// folder already sees to that.
fn for_this_user() -> OpenOptions {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

fn make_folder(path: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(path)
}

type Job = Box<dyn FnOnce(&Folder) + Send>;

/// The folder with its thread, which ends with it.
pub(super) struct Shelf {
    path: PathBuf,
    jobs: Sender<Job>,
}

impl Shelf {
    pub(super) fn open(path: PathBuf) -> Self {
        let (jobs, given) = channel::<Job>();
        let folder = Folder::new(path.clone());
        let started = std::thread::Builder::new()
            .name("alfonso-chat-copies".into())
            .spawn(move || {
                folder.prepare();
                for job in given {
                    job(&folder);
                }
            });
        if let Err(error) = started {
            log_line!("chat copies: no thread to read them on: {error}");
        }
        Self { path, jobs }
    }

    pub(super) fn is_at(&self, path: &Path) -> bool {
        self.path == path
    }

    /// Whether the job will run: it won't when the thread is gone.
    pub(super) fn give(&self, job: impl FnOnce(&Folder) + Send + 'static) -> bool {
        self.jobs.send(Box::new(job)).is_ok()
    }

    /// Where the copy of `chat` lies, once everything given so far is done.
    #[cfg(test)]
    pub(super) fn file(&self, chat: &Key) -> PathBuf {
        self.wait();
        Folder::new(self.path.clone()).file(chat)
    }

    /// Waits until everything given so far is done.
    #[cfg(test)]
    pub(super) fn wait(&self) {
        let (done, wait) = channel();
        assert!(self.give(move |_| done.send(()).unwrap()));
        wait.recv().unwrap();
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
