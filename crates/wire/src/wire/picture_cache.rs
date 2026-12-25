//! Small copies of stored pictures, saved to disk, so after a restart a page
//! that shows one has its size and the picture without reading it again. A
//! stored file never changes under its id, so a saved copy never goes stale.
//!
//! Each picture is one file in the app's cache folder, named by a digest of
//! its artifact id: a line of JSON with the id, the picture's own size and a
//! digest of what follows, then the small copy, a PNG. A file is written
//! whole beside its place and moved there, only this user can read it, and
//! its time says when it was last used.
//!
//! The folder holds at most [`MOST_BYTES`] and nothing unused for longer
//! than [`KEEP_FOR`]. It is only a cache: a file that is missing, damaged or
//! of another format counts as not saved, and a damaged one is deleted.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// How many bytes of small copies the folder holds. One takes from a few
/// kilobytes for a screenshot of text to about a megabyte for a photo, so
/// this is the pictures of some hundred asks.
pub const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// How long a copy nobody used stays.
pub const KEEP_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The largest file read or written. The small copies the app makes, at most
/// 720 by 540 pixels, take no more than 1.6 MB before they are compressed.
const LARGEST: u64 = 4 * 1024 * 1024;
/// The longest first line read, so a damaged file isn't read whole for one.
const LONGEST_LINE: u64 = 4096;
/// The folder is brought back within its bounds each time this much was
/// written, and when it is first read.
const TIDY_EVERY: u64 = 8 * 1024 * 1024;

const FORMAT: u32 = 1;
const EXTENSION: &str = "picture";

/// A stored picture's small copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Small {
    pub png: Arc<[u8]>,
    /// The stored picture's own upright width and height in pixels.
    pub size: (u32, u32),
}

/// The first line of a saved file.
#[derive(Serialize, Deserialize)]
struct Head {
    format: u32,
    id: String,
    width: u32,
    height: u32,
    sha256: String,
}

impl Head {
    fn size(&self) -> Option<(u32, u32)> {
        (self.format == FORMAT && self.width > 0 && self.height > 0)
            .then_some((self.width, self.height))
    }
}

/// The folder the copies are saved in. Every call reads or writes files, so
/// none may be made on the window's thread.
#[derive(Clone, Debug)]
pub struct Folder {
    dir: PathBuf,
    most: u64,
    /// What was written since the folder was last tidied.
    written: Arc<AtomicU64>,
}

impl Folder {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_most(dir, MOST_BYTES)
    }

    /// [`Folder::new`] with another bound than [`MOST_BYTES`].
    pub fn with_most(dir: PathBuf, most: u64) -> Self {
        Self {
            dir,
            most,
            written: Arc::default(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The size of every saved picture by artifact id, once the folder is
    /// within its bounds.
    pub fn sizes(&self) -> Vec<(String, (u32, u32))> {
        self.tidy(SystemTime::now());
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| is_picture(&entry.path()))
            .filter_map(|entry| {
                let (head, _) = open(&entry.path())?;
                let size = head.size()?;
                Some((head.id, size))
            })
            .collect()
    }

    /// The small copy saved for artifact `id`, which counts as used now.
    pub fn read(&self, id: &str) -> Option<Small> {
        let path = self.path(id);
        let small = read_file(&path, id);
        match &small {
            Some(_) => {
                // A copy whose time can't be set is only let go sooner.
                let _ = File::options()
                    .append(true)
                    .open(&path)
                    .and_then(|file| file.set_modified(SystemTime::now()));
            }
            // Damaged, or not there at all.
            None => {
                let _ = fs::remove_file(&path);
            }
        }
        small
    }

    /// Saves the small copy of artifact `id`.
    pub fn write(&self, id: &str, small: &Small) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&Head {
            format: FORMAT,
            id: id.to_owned(),
            width: small.size.0,
            height: small.size.1,
            sha256: hex::encode(Sha256::digest(&small.png)),
        })?;
        bytes.push(b'\n');
        bytes.extend_from_slice(&small.png);
        if bytes.len() as u64 > LARGEST {
            return Ok(());
        }
        make_folder(&self.dir)?;
        replace(&self.path(id), &bytes)?;
        let written = self
            .written
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        if written + bytes.len() as u64 >= TIDY_EVERY.min(self.most) {
            self.tidy(SystemTime::now());
        }
        Ok(())
    }

    /// Any id makes a safe file name this way.
    fn path(&self, id: &str) -> PathBuf {
        let digest = Sha256::digest(id);
        self.dir
            .join(format!("{}.{EXTENSION}", hex::encode(&digest[..16])))
    }

    /// Deletes what was not used for [`KEEP_FOR`] before `now`, then the
    /// copies used longest ago until the rest are within the bound.
    fn tidy(&self, now: SystemTime) {
        self.written.store(0, Ordering::Relaxed);
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let about = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((about.modified().ok()?, about.len(), entry.path()))
            })
            .collect();
        files.sort();
        let mut held: u64 = files.iter().map(|(_, length, _)| length).sum();
        for (used, length, path) in files {
            let old = now
                .duration_since(used)
                .is_ok_and(|unused| unused > KEEP_FOR);
            if (old || held > self.most) && fs::remove_file(path).is_ok() {
                held -= length;
            }
        }
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == EXTENSION)
}

/// The first line of the file at `path`, and the rest still to be read.
fn open(path: &Path) -> Option<(Head, BufReader<File>)> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > LARGEST {
        return None;
    }
    let mut rest = BufReader::new(file);
    let mut line = Vec::new();
    rest.by_ref()
        .take(LONGEST_LINE)
        .read_until(b'\n', &mut line)
        .ok()?;
    Some((serde_json::from_slice(&line).ok()?, rest))
}

fn read_file(path: &Path, id: &str) -> Option<Small> {
    let (head, rest) = open(path)?;
    let size = head.size()?;
    let mut png = Vec::new();
    rest.take(LARGEST).read_to_end(&mut png).ok()?;
    let whole = head.id == id && hex::encode(Sha256::digest(&png)) == head.sha256;
    whole.then(|| Small {
        png: png.into(),
        size,
    })
}

/// Makes the folder, which only this user can open. On Windows it takes the
/// permissions of the user's own cache folder around it.
fn make_folder(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Writes `bytes` to `path` whole, readable by this user alone: to a file of
/// its own beside it first, since two threads may save the same picture.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let partial = path.with_extension(format!(
        "{}-{}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let written = options
        .open(&partial)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| fs::rename(&partial, path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, which goes with it.
    struct Root(PathBuf);

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder() -> (Root, Folder) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "alfonso-pictures-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let folder = Folder::new(root.join("Alfonso").join("pictures"));
        (Root(root), folder)
    }

    fn small(fill: u8, bytes: usize) -> Small {
        Small {
            png: vec![fill; bytes].into(),
            size: (1200, 800),
        }
    }

    fn used(folder: &Folder, id: &str, ago: Duration) {
        let file = File::options().append(true).open(folder.path(id)).unwrap();
        file.set_modified(SystemTime::now() - ago).unwrap();
    }

    #[test]
    fn a_saved_picture_comes_back_with_its_size() {
        let (_root, folder) = folder();
        assert_eq!(folder.read("art_1"), None);
        assert!(folder.sizes().is_empty(), "no folder is an empty one");
        folder.write("art_1", &small(7, 30)).unwrap();
        folder.write("../art 2", &small(8, 30)).unwrap();
        let again = Folder::new(folder.dir().to_owned());
        let mut sizes = again.sizes();
        sizes.sort();
        assert_eq!(
            sizes,
            [
                ("../art 2".to_owned(), (1200, 800)),
                ("art_1".to_owned(), (1200, 800))
            ]
        );
        assert_eq!(again.read("art_1"), Some(small(7, 30)));
        assert_eq!(again.read("../art 2"), Some(small(8, 30)));
        assert_eq!(fs::read_dir(folder.dir()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_read_the_saved_pictures() {
        use std::os::unix::fs::PermissionsExt as _;
        let (_root, folder) = folder();
        folder.write("art_1", &small(7, 30)).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(folder.dir()), 0o700);
        assert_eq!(mode(&folder.path("art_1")), 0o600);
    }

    #[test]
    fn a_damaged_picture_counts_as_not_saved_and_goes() {
        let (_root, folder) = folder();
        folder.write("whole", &small(1, 30)).unwrap();
        let whole = fs::read(folder.path("whole")).unwrap();
        let mut flipped = whole.clone();
        *flipped.last_mut().unwrap() ^= 1;
        let newer = String::from_utf8(whole.clone())
            .unwrap()
            .replace("\"format\":1", "\"format\":2");
        for (what, bytes) in [
            ("empty", Vec::new()),
            ("cut short", whole[..whole.len() - 4].to_vec()),
            ("cut in the first line", whole[..20].to_vec()),
            ("a byte changed", flipped),
            ("no picture", b"not one of these files".to_vec()),
            ("another format", newer.into_bytes()),
        ] {
            fs::write(folder.path("whole"), bytes).unwrap();
            assert_eq!(folder.read("whole"), None, "{what}");
            assert!(!folder.path("whole").exists(), "{what} stays");
        }
        // A file under the name of another id is that id's picture, not ours.
        fs::write(folder.path("other"), &whole).unwrap();
        assert_eq!(folder.read("other"), None);
        // The whole one is still taken after all that.
        fs::write(folder.path("whole"), &whole).unwrap();
        assert_eq!(folder.read("whole"), Some(small(1, 30)));
    }

    #[test]
    fn the_folder_lets_go_of_old_pictures_and_then_of_those_used_longest_ago() {
        let (_root, folder) = folder();
        let hours = |count: u64| Duration::from_secs(count * 60 * 60);
        for id in ["old", "first", "second", "third"] {
            folder.write(id, &small(1, 600)).unwrap();
        }
        used(&folder, "old", KEEP_FOR + hours(1));
        used(&folder, "first", hours(3));
        used(&folder, "second", hours(2));
        used(&folder, "third", hours(1));
        assert_eq!(folder.sizes().len(), 3, "the old one goes by its age");
        assert!(!folder.path("old").exists());
        // Reading it is using it.
        folder.read("first").unwrap();
        let one = fs::metadata(folder.path("first")).unwrap().len();
        let bounded = Folder::with_most(folder.dir().to_owned(), 2 * one);
        assert_eq!(bounded.sizes().len(), 2);
        assert!(!folder.path("second").exists());
        // Writing keeps to the bound as well.
        bounded.write("fourth", &small(1, 600)).unwrap();
        bounded.write("fifth", &small(1, 600)).unwrap();
        bounded.write("sixth", &small(1, 600)).unwrap();
        let held: u64 = fs::read_dir(folder.dir())
            .unwrap()
            .map(|entry| entry.unwrap().metadata().unwrap().len())
            .sum();
        assert!(
            held <= 3 * one,
            "{held} bytes held for a bound of {}",
            2 * one
        );
    }
}
