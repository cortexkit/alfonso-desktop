//! Local, non-executable copies of documents supplied by the daemon.

use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopyState {
    #[default]
    Missing,
    Equal,
    Changed(Option<SystemTime>),
    Unreadable,
}

impl CopyState {
    pub fn changed(self) -> bool {
        matches!(self, Self::Changed(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyChoice {
    Working,
    Original,
}

#[derive(Debug)]
pub struct SavedFile {
    pub path: PathBuf,
    pub source: CopyFile,
}

/// The immutable original identifies a local copy even after another app edits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyFile {
    path: PathBuf,
    size: Option<u64>,
    digest: String,
}

impl CopyFile {
    pub fn new(path: PathBuf, size: Option<u64>, digest: &str) -> Self {
        Self {
            path,
            size,
            digest: digest.to_ascii_lowercase(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn state(&self) -> Result<CopyState, String> {
        self.state_at(&self.path)
    }

    pub fn existing(&self, choice: CopyChoice) -> Result<Option<SavedFile>, String> {
        let (path, exists) = self.target(choice)?;
        Ok(exists.then(|| SavedFile {
            path,
            source: self.clone(),
        }))
    }

    fn state_at(&self, path: &Path) -> Result<CopyState, String> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(CopyState::Missing);
            }
            Err(error) => return Err(io_error(error)),
        };
        let changed = CopyState::Changed(metadata.modified().ok());
        if !metadata.is_file()
            || metadata.len() > MAX_BYTES
            || self.size.is_some_and(|size| metadata.len() != size)
        {
            return Ok(changed);
        }
        // Editors can deny reads while holding the file open. An unreadable
        // copy still belongs to the person; its bytes are just unknown.
        match matches_existing(path, &self.digest) {
            Ok(true) => Ok(CopyState::Equal),
            Ok(false) => Ok(changed),
            Err(_) => Ok(CopyState::Unreadable),
        }
    }

    /// Returns either the existing path to use or the free path to publish into.
    fn target(&self, choice: CopyChoice) -> Result<(PathBuf, bool), String> {
        match self.state()? {
            CopyState::Missing => return Ok((self.path.clone(), false)),
            CopyState::Equal => return Ok((self.path.clone(), true)),
            CopyState::Changed(_) | CopyState::Unreadable if choice == CopyChoice::Working => {
                return Ok((self.path.clone(), true));
            }
            _ => {}
        }
        let folder = self.path.parent().ok_or("The download has no folder.")?;
        let stem = self
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("file");
        let extension = self.path.extension().and_then(|name| name.to_str());
        let extension = extension.map_or_else(String::new, |ext| format!(".{ext}"));
        let name = |index| match index {
            1 => format!("{stem} (original){extension}"),
            _ => format!("{stem} (original {index}){extension}"),
        };
        // A person can delete an earlier copy. Check later copies too before
        // filling the gap with another copy of the same original.
        let mut occupied = Vec::new();
        let first = name(1);
        let prefix = format!("{stem} (original ");
        let suffix = format!("){extension}");
        for entry in fs::read_dir(folder).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let file = entry.file_name();
            let Some(file) = file.to_str() else { continue };
            let index = if file == first {
                1
            } else if let Some(number) = file
                .strip_prefix(&prefix)
                .and_then(|end| end.strip_suffix(&suffix))
                && let Ok(index @ 2..) = number.parse::<u64>()
                && file == name(index)
            {
                index
            } else {
                continue;
            };
            occupied.push(index);
        }
        occupied.sort_unstable();
        for index in occupied {
            let path = folder.join(name(index));
            if self.state_at(&path)? == CopyState::Equal {
                return Ok((path, true));
            }
        }
        // Inspect the candidate even if its directory entry was not spelled
        // identically: Windows and macOS can match names ignoring case.
        for index in 1.. {
            let path = folder.join(name(index));
            match self.state_at(&path)? {
                CopyState::Missing => return Ok((path, false)),
                CopyState::Equal => return Ok((path, true)),
                _ => {}
            }
        }
        unreachable!("there are more available names than files")
    }

    /// Reuse an existing copy, or reserve a private staging file for the download.
    pub fn begin(&self, choice: CopyChoice) -> Result<(PathBuf, Option<Download>), String> {
        let size = self.size.ok_or(NOT_INTACT)?;
        check_size(size)?;
        if self.digest.len() != 64 || !self.digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(NOT_INTACT.into());
        }
        let (target, exists) = self.target(choice)?;
        if exists {
            return Ok((target, None));
        }
        let download = Download::stage(self.clone(), choice, target.clone(), size)?;
        Ok((target, Some(download)))
    }
}

/// A private staging file; only a complete, verified download is published.
pub struct Download {
    target: PathBuf,
    source: CopyFile,
    choice: CopyChoice,
    temporary: Option<PathBuf>,
    file: Option<fs::File>,
    hash: Sha256,
    size: u64,
    written: u64,
}

impl Download {
    fn stage(
        source: CopyFile,
        choice: CopyChoice,
        target: PathBuf,
        size: u64,
    ) -> Result<Self, String> {
        let folder = target.parent().ok_or("The download has no folder.")?;
        fs::create_dir_all(folder).map_err(io_error)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let (temporary, file) = loop {
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let temporary = folder.join(format!(".download-{}-{id}", std::process::id()));
            let mut options = fs::OpenOptions::new();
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
        Ok(Self {
            target,
            source,
            choice,
            temporary: Some(temporary),
            file: Some(file),
            hash: Sha256::new(),
            size,
            written: 0,
        })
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

    pub fn finish(mut self) -> Result<PathBuf, String> {
        if self.written != self.size
            || format!("{:x}", self.hash.clone().finalize()) != self.source.digest
        {
            return Err(NOT_INTACT.into());
        }
        self.file
            .take()
            .expect("unfinished download")
            .sync_all()
            .map_err(io_error)?;
        let temporary = self.temporary.as_ref().expect("unfinished download");
        mark_download(temporary).map_err(io_error)?;
        loop {
            match publish(temporary, &self.target) {
                Ok(renamed) => {
                    if renamed {
                        self.temporary = None;
                    }
                    return Ok(self.target.clone());
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    // A copy may have appeared while the download was in flight.
                    // Resolve again without ever removing the existing name.
                    let (target, exists) = self.source.target(self.choice)?;
                    if exists {
                        return Ok(target);
                    }
                    self.target = target;
                }
                Err(error) => return Err(io_error(error)),
            }
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.file.take();
        if let Some(temporary) = &self.temporary {
            let _ = fs::remove_file(temporary);
        }
    }
}

fn matches_existing(path: &Path, digest: &str) -> std::io::Result<bool> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(false);
    }
    let mut file = file.take(MAX_BYTES + 1);
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()).eq_ignore_ascii_case(digest))
}

/// Publish without replacing a name. The bool says whether the staging name moved.
fn publish(from: &Path, to: &Path) -> std::io::Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let old = CString::new(from.as_os_str().as_bytes())?;
        let new = CString::new(to.as_os_str().as_bytes())?;
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                old.as_ptr(),
                libc::AT_FDCWD,
                new.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        #[cfg(target_os = "macos")]
        let result = unsafe { libc::renamex_np(old.as_ptr(), new.as_ptr(), libc::RENAME_EXCL) };
        if result == 0 {
            return Ok(true);
        }
        let error = std::io::Error::last_os_error();
        if !matches!(
            error.raw_os_error(),
            Some(libc::ENOSYS | libc::EINVAL | libc::ENOTSUP)
        ) {
            return Err(error);
        }
    }
    #[cfg(windows)]
    {
        // Unlike std::fs::rename, MoveFileW never replaces an existing name.
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileW(from: *const u16, to: *const u16) -> i32;
        }
        let old: Vec<_> = from.as_os_str().encode_wide().chain([0]).collect();
        let new: Vec<_> = to.as_os_str().encode_wide().chain([0]).collect();
        if unsafe { MoveFileW(old.as_ptr(), new.as_ptr()) } != 0 {
            return Ok(true);
        }
        Err(std::io::Error::last_os_error())
    }
    #[cfg(not(windows))]
    // Older filesystems may not support exclusive rename. A hard link also
    // publishes the complete file at once, and cannot replace another name.
    fs::hard_link(from, to).map(|()| false)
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

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn write_copy(source: &CopyFile, choice: CopyChoice) -> PathBuf {
        let (path, download) = source.begin(choice).unwrap();
        if let Some(mut download) = download {
            download.push(b"hello").unwrap();
            return download.finish().unwrap();
        }
        path
    }

    #[test]
    fn working_copy_survives_an_edit_before_begin_and_an_edit_before_finish() {
        let folder = test_folder("working");
        let primary = folder.join("Plan.md");
        let source = CopyFile::new(primary.clone(), Some(5), HELLO);
        let (_, mut download) = source.begin(CopyChoice::Working).unwrap();
        fs::write(&primary, b"notes").unwrap();
        let mut download = download.take().unwrap();
        download.push(b"hello").unwrap();
        assert_eq!(download.finish().unwrap(), primary);
        let modified = fs::metadata(&primary).unwrap().modified().unwrap();
        assert_eq!(source.state().unwrap(), CopyState::Changed(Some(modified)));
        let (path, download) = source.begin(CopyChoice::Working).unwrap();
        assert!(download.is_none());
        assert_eq!(path, primary);
        assert_eq!(fs::read(&primary).unwrap(), b"notes");
        assert_eq!(
            fs::metadata(&primary).unwrap().modified().unwrap(),
            modified
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn original_copies_get_free_names_and_are_reused_without_rewriting() {
        let folder = test_folder("original-names");
        let primary = folder.join("Plan.md");
        fs::write(&primary, b"notes").unwrap();
        let source = CopyFile::new(primary.clone(), Some(5), HELLO);
        let first = folder.join("Plan (original).md");
        let second = folder.join("Plan (original 2).md");
        let third = folder.join("Plan (original 3).md");
        assert_eq!(write_copy(&source, CopyChoice::Original), first);
        fs::write(&first, b"first edit").unwrap();
        assert_eq!(write_copy(&source, CopyChoice::Original), second);
        fs::write(&second, b"second edit").unwrap();
        assert_eq!(write_copy(&source, CopyChoice::Original), third);
        assert_eq!(fs::read(&third).unwrap(), b"hello");
        fs::remove_file(&first).unwrap();
        let (same, download) = source.begin(CopyChoice::Original).unwrap();
        assert_eq!(same, third, "reuse an unchanged original even after a gap");
        assert!(download.is_none());
        assert!(!first.exists());
        assert_eq!(fs::read(&primary).unwrap(), b"notes");
        assert_eq!(fs::read(&second).unwrap(), b"second edit");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn cut_off_download_is_not_a_copy_and_a_removed_copy_can_be_restored() {
        let folder = test_folder("interrupted");
        let path = folder.join("Plan.md");
        let source = CopyFile::new(path.clone(), Some(5), HELLO);
        assert_eq!(write_copy(&source, CopyChoice::Working), path);
        fs::remove_file(&path).unwrap();
        let mut interrupted = source.begin(CopyChoice::Working).unwrap().1.unwrap();
        interrupted.push(b"he").unwrap();
        drop(interrupted.file.take());
        let abandoned = interrupted.temporary.take().unwrap();
        drop(interrupted);
        assert!(!path.exists());
        assert_eq!(write_copy(&source, CopyChoice::Working), path);
        assert_eq!(fs::read(&path).unwrap(), b"hello");
        assert_eq!(fs::read(&abandoned).unwrap(), b"he");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn folder_at_the_working_copy_path_is_left_alone() {
        let folder = test_folder("folder");
        let path = folder.join("Plan.md");
        fs::create_dir(&path).unwrap();
        let source = CopyFile::new(path.clone(), Some(5), HELLO);
        assert_eq!(write_copy(&source, CopyChoice::Working), path);
        assert_eq!(
            write_copy(&source, CopyChoice::Original),
            folder.join("Plan (original).md")
        );
        assert!(path.is_dir());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symlink_at_the_working_copy_path_is_left_alone() {
        let folder = test_folder("symlink");
        let path = folder.join("Plan.md");
        std::os::unix::fs::symlink("moved", &path).unwrap();
        let source = CopyFile::new(path.clone(), Some(5), HELLO);
        assert_eq!(write_copy(&source, CopyChoice::Working), path);
        assert_eq!(
            write_copy(&source, CopyChoice::Original),
            folder.join("Plan (original).md")
        );
        assert_eq!(fs::read_link(path).unwrap(), Path::new("moved"));
        fs::remove_dir_all(folder).unwrap();
    }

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
        assert_eq!(
            write_copy(
                &CopyFile::new(path.into(), Some(5), HELLO),
                CopyChoice::Working
            ),
            path
        );
    }
}
