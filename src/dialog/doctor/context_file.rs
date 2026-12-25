use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::doctor::{FromContext, from_file};

use crate::instance::Run;

/// The check and the talk can both read the same file until the dialog closes.
pub(super) struct ContextFile(PathBuf);

impl ContextFile {
    pub(super) fn for_open(
        run: Run,
        cache: impl FnOnce() -> Option<PathBuf>,
        context: Option<FromContext<'_>>,
    ) -> Option<Self> {
        run.desktop(|| {
            let Some(cache) = cache() else {
                if context.is_some() {
                    alfonso_core::log_line!("doctor: no cache folder for the refusal context");
                }
                return None;
            };
            match Self::prepare(&cache.join("Alfonso").join("doctor"), context) {
                Ok(file) => file,
                Err(error) => {
                    alfonso_core::log_line!(
                        "doctor: could not prepare the refusal context: {error}"
                    );
                    None
                }
            }
        })
        .flatten()
    }

    fn prepare(folder: &Path, context: Option<FromContext<'_>>) -> io::Result<Option<Self>> {
        fs::create_dir_all(folder.parent().expect("doctor cache has a parent"))?;
        // Owner-only where the system has modes. On Windows the cache folder
        // is inside the person's profile, which other accounts can't read.
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = DirBuilder::new();
        match builder.create(folder) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        let metadata = fs::symlink_metadata(folder)?;
        if !metadata.is_dir() {
            return Err(io::Error::other("the doctor cache is not a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::other("the doctor cache is not private"));
            }
        }
        // Everything in the folder is a leftover: only this app writes here,
        // one copy of the app runs for a person (it holds a lock), and the
        // one doctor it can have open removes its own file when it closes.
        // What remains was left by a crash, so opening a doctor empties it.
        for entry in fs::read_dir(folder)? {
            fs::remove_file(entry?.path())?;
        }
        context
            .map(|context| Self::write(folder, context))
            .transpose()
    }

    fn write(folder: &Path, context: FromContext<'_>) -> io::Result<Self> {
        static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
        let n = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("from-{}-{n}.json", std::process::id()));
        if path.to_str().is_none() {
            return Err(io::Error::other("the doctor cache path is not UTF-8"));
        }
        let bytes = from_file(context).map_err(|err| io::Error::other(format!("{err:?}")))?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        let owned = Self(path);
        let written = file.write_all(&bytes.json);
        drop(file);
        written?;
        Ok(owned)
    }

    pub(super) fn path(&self) -> &str {
        self.0.to_str().expect("UTF-8 checked before writing")
    }
}

impl Drop for ContextFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
