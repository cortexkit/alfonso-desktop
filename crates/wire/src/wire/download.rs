//! Local, non-executable copies of documents supplied by the daemon.

use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
pub const TOO_LARGE: &str = "This file is too large to open from here.";
pub const NOT_INTACT: &str = "The file didn’t arrive intact. Try again.";

pub fn check_size(size: u64) -> Result<(), String> {
    if size > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    Ok(())
}

/// A private staging file; only a complete, verified download is published.
pub struct Download {
    target: PathBuf,
    temporary: PathBuf,
    file: Option<std::fs::File>,
    hash: Sha256,
    digest: String,
    size: u64,
    written: u64,
}

impl Download {
    /// Reuse a matching copy without rewriting it. No folder is created for an oversized file.
    pub fn begin(target: &Path, size: u64, digest: &str) -> Result<Option<Self>, String> {
        check_size(size)?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(NOT_INTACT.into());
        }
        if matches_existing(target, size, digest)? {
            mark_download(target).map_err(io_error)?;
            return Ok(None);
        }
        let folder = target.parent().ok_or("The download has no folder.")?;
        std::fs::create_dir_all(folder).map_err(io_error)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let (temporary, file) = loop {
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let temporary = folder.join(format!(".download-{}-{id}", std::process::id()));
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&temporary) {
                Ok(file) => break (temporary, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io_error(error)),
            }
        };
        Ok(Some(Self {
            target: target.into(),
            temporary,
            file: Some(file),
            hash: Sha256::new(),
            digest: digest.to_ascii_lowercase(),
            size,
            written: 0,
        }))
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.written + bytes.len() as u64 > self.size {
            return Err(NOT_INTACT.into());
        }
        self.file
            .as_mut()
            .expect("unfinished download")
            .write_all(bytes)
            .map_err(io_error)?;
        self.hash.update(bytes);
        self.written += bytes.len() as u64;
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        if self.written != self.size || format!("{:x}", self.hash.clone().finalize()) != self.digest
        {
            return Err(NOT_INTACT.into());
        }
        self.file
            .take()
            .expect("unfinished download")
            .sync_all()
            .map_err(io_error)?;
        mark_download(&self.temporary).map_err(io_error)?;
        // Windows cannot rename over a file; only remove a stale copy after verification.
        #[cfg(windows)]
        if self.target.exists() {
            std::fs::remove_file(&self.target).map_err(io_error)?;
        }
        std::fs::rename(&self.temporary, &self.target).map_err(io_error)
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.file.take();
        let _ = std::fs::remove_file(&self.temporary);
    }
}

fn matches_existing(path: &Path, size: u64, digest: &str) -> Result<bool, String> {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Ok(false);
    };
    if !metadata.is_file() || metadata.len() != size {
        return Ok(false);
    }
    let mut file = std::fs::File::open(path).map_err(io_error)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(io_error)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()).eq_ignore_ascii_case(digest))
}

fn io_error(error: std::io::Error) -> String {
    format!("The local copy could not be saved: {error}")
}

/// Mark daemon content as a download before making it available to another app.
pub fn mark_download(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644))?;
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        unsafe extern "C" {
            fn setxattr(
                path: *const std::ffi::c_char,
                name: *const std::ffi::c_char,
                value: *const std::ffi::c_void,
                size: usize,
                position: u32,
                options: i32,
            ) -> i32;
        }
        let path = CString::new(path.as_os_str().as_bytes())?;
        let value = b"0081;00000000;Alfonso;";
        // Gatekeeper must still check executable content even if its mode is changed later.
        if unsafe {
            setxattr(
                path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                0,
            )
        } != 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(target_os = "windows")]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let zone = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        // Writing the Windows download marker also changes the file's modification time.
        if std::fs::read(&stream).ok().as_deref() != Some(zone.as_slice()) {
            std::fs::write(stream, zone)?;
        }
    }
    Ok(())
}

/// Keep a useful extension while making a title safe on every supported filesystem.
pub fn file_name(title: &str, mime: &str) -> String {
    let mut name: String = title
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    name = name
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .to_owned();
    if name.is_empty() {
        name = "Document".into();
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.strip_prefix("COM").is_some_and(is_reserved_number)
        || stem.strip_prefix("LPT").is_some_and(is_reserved_number)
    {
        name.insert(0, '_');
    }
    if !name.contains('.')
        && let Some(extension) = mime_extension(mime)
    {
        name.push('.');
        name.push_str(extension);
    }
    if name.len() > 120 {
        let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_owned());
        // An unusually long suffix is not a useful extension; keep room for the title.
        let suffix = extension
            .filter(|ext| ext.len() < 32)
            .map(|ext| format!(".{ext}"))
            .unwrap_or_default();
        let mut end = 120 - suffix.len();
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name.push_str(&suffix);
    }
    name
}

fn is_reserved_number(value: &str) -> bool {
    matches!(
        value,
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
    )
}

fn mime_extension(mime: &str) -> Option<&'static str> {
    Some(
        match mime
            .split(';')
            .next()
            .unwrap_or(mime)
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "text/markdown" | "text/x-markdown" => "md",
            "text/plain" => "txt",
            "text/html" => "html",
            "text/css" => "css",
            "text/csv" => "csv",
            "application/pdf" => "pdf",
            "application/json" => "json",
            "application/xml" | "text/xml" => "xml",
            "application/zip" => "zip",
            "application/javascript" | "text/javascript" => "js",
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/svg+xml" => "svg",
            "image/tiff" => "tiff",
            "image/bmp" => "bmp",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
            "audio/mpeg" => "mp3",
            "video/mp4" => "mp4",
            _ => return None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_file_names_are_portable_and_keep_extensions() {
        for (title, mime, expected) in [
            ("../x", "", "_x"),
            ("CON.txt", "", "_CON.txt"),
            ("lpt9", "", "_lpt9"),
            ("notes", "text/markdown", "notes.md"),
            (".hidden.pdf", "", "hidden.pdf"),
            ("a\\b:c\n?.txt", "", "a_b_c__.txt"),
            ("...", "text/plain", "Document.txt"),
            ("photo", "image/jpeg", "photo.jpg"),
        ] {
            assert_eq!(file_name(title, mime), expected);
        }
        let title = format!("{}.pdf", "é".repeat(150));
        let name = file_name(&title, "application/pdf");
        assert!(name.len() <= 120);
        assert!(name.ends_with(".pdf"));
    }

    #[cfg(unix)]
    #[test]
    fn reader_file_copy_is_not_executable() {
        use std::os::unix::fs::PermissionsExt;
        let folder = test_folder("mode");
        let path = folder.join("download.sh");
        std::fs::write(&path, b"echo hello").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        mark_download(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reader_file_copy_has_quarantine() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        unsafe extern "C" {
            fn getxattr(
                path: *const std::ffi::c_char,
                name: *const std::ffi::c_char,
                value: *mut std::ffi::c_void,
                size: usize,
                position: u32,
                options: i32,
            ) -> isize;
        }
        let folder = test_folder("quarantine");
        let path = folder.join("download");
        write_test_download(&path);
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        assert!(
            unsafe {
                getxattr(
                    path.as_ptr(),
                    c"com.apple.quarantine".as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                )
            } > 0
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn reader_file_copy_has_mark_of_the_web() {
        let folder = test_folder("zone");
        let path = folder.join("download");
        write_test_download(&path);
        let mut stream = path.into_os_string();
        stream.push(":Zone.Identifier");
        assert_eq!(
            std::fs::read(stream).unwrap(),
            b"[ZoneTransfer]\r\nZoneId=3\r\n"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn test_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("alfonso-download-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn write_test_download(path: &Path) {
        let mut download = Download::begin(
            path,
            5,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
        )
        .unwrap()
        .unwrap();
        download.push(b"hello").unwrap();
        download.finish().unwrap();
    }
}
