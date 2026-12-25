//! Publish one settings file without disturbing its previous contents on failure.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub fn write(
    dir: &Path,
    name: &str,
    write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    // Buffer the document first. The JSON formatter writes each token
    // separately, which would take hundreds of writes even for a small file.
    let mut bytes = Vec::new();
    write(&mut bytes)?;
    std::fs::create_dir_all(dir)?;
    let (path, mut out) = loop {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".{name}.{}.{serial}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(out) => break (path, out),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    // Keep the old file readable until the entire replacement can be published.
    let result = out.write_all(&bytes);
    drop(out);
    let result = result.and_then(|()| std::fs::rename(&path, dir.join(name)));
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}
