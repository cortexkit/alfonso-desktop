//! Find a destination among the immediate entries of a folder the person picked.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, DirEntry};
use std::path::{Component, Path};

use alfonso_core::panes::import049::folder_name;

pub(crate) type Matches = std::io::Result<Vec<(String, String)>>;

/// A filesystem lookup, rather than a case fold in the app, decides what a
/// name matches. Keep the listed spelling, but compare the resolved folders
/// so two old names (including links) can't claim the same destination.
pub(crate) fn find(parent: &Path, old: Vec<String>) -> Matches {
    let entries = fs::read_dir(parent)?.collect::<std::io::Result<Vec<_>>>()?;
    let mut found = BTreeMap::new();
    for path in old {
        let leaf = folder_name(&path);
        let mut components = Path::new(&leaf).components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            continue;
        }
        let lookup = parent.join(&leaf);
        let Some(name) = listed_name(&lookup, &entries) else {
            continue;
        };
        let named = parent.join(name);
        let Some(identity) = directory_id(&named) else {
            continue;
        };
        let Ok(named) = named.into_os_string().into_string() else {
            continue;
        };
        found
            .entry(identity)
            .and_modify(|one| *one = None)
            .or_insert(Some((path, named)));
    }
    Ok(found.into_values().flatten().collect())
}

#[cfg(unix)]
fn listed_name(lookup: &Path, entries: &[DirEntry]) -> Option<OsString> {
    use std::os::unix::fs::{DirEntryExt, MetadataExt};

    let name = lookup.file_name()?;
    let inode = fs::symlink_metadata(lookup).ok()?.ino();
    if entries.iter().any(|entry| entry.file_name() == name) {
        return Some(name.to_owned());
    }
    let mut matching = entries.iter().filter(|entry| entry.ino() == inode);
    let one = matching.next()?;
    matching.next().is_none().then(|| one.file_name())
}

#[cfg(unix)]
fn directory_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    let metadata = fs::metadata(path).ok()?;
    metadata.is_dir().then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn listed_name(lookup: &Path, entries: &[DirEntry]) -> Option<OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    use windows::core::PCWSTR;

    if lookup.file_name()?.to_str()?.contains(['*', '?']) {
        return None;
    }
    let wide: Vec<_> = lookup.as_os_str().encode_wide().chain([0]).collect();
    let mut data = WIN32_FIND_DATAW::default();
    // Both buffers live through the call; the handle is only for this one entry.
    let handle = unsafe { FindFirstFileW(PCWSTR(wide.as_ptr()), &mut data) }.ok()?;
    let _ = unsafe { FindClose(handle) };
    let end = data.cFileName.iter().position(|ch| *ch == 0)?;
    let name = OsString::from_wide(&data.cFileName[..end]);
    if !entries.iter().any(|entry| entry.file_name() == name) {
        return None;
    }
    let (id, _) = windows_id(lookup, true)?;
    let (listed, _) = windows_id(&lookup.with_file_name(&name), true)?;
    (id == listed).then_some(name)
}

#[cfg(windows)]
fn windows_id(path: &Path, link_itself: bool) -> Option<((u32, u32, u32), bool)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };

    let mut flags = FILE_FLAG_BACKUP_SEMANTICS.0;
    if link_itself {
        flags |= FILE_FLAG_OPEN_REPARSE_POINT.0;
    }
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(flags)
        .open(path)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The Rust file owns the handle and keeps it open while Win32 reads its identity.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    Some((
        (
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ),
        info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
    ))
}

#[cfg(windows)]
fn directory_id(path: &Path) -> Option<(u32, u32, u32)> {
    let (id, is_dir) = windows_id(path, false)?;
    is_dir.then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "alfonso-find-folders-{}",
                alfonso_core::wire::outbox::new_id()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn match_old(&self, paths: &[&str]) -> Matches {
            find(&self.0, paths.iter().map(|one| (*one).into()).collect())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn find_folders_matches_only_direct_directories() {
        let parent = Scratch::new();
        fs::create_dir_all(parent.0.join("orders/nested")).unwrap();
        fs::write(parent.0.join("receipt"), []).unwrap();
        let matches = parent
            .match_old(&["/old/orders", "/old/nested", "/old/receipt", "/old/missing"])
            .unwrap();
        assert_eq!(
            matches,
            vec![(
                "/old/orders".into(),
                parent.0.join("orders").to_str().unwrap().into()
            )]
        );
        assert!(parent.match_old(&["/old/none"]).unwrap().is_empty());
    }

    #[test]
    fn find_folders_leaves_equal_names_open() {
        let parent = Scratch::new();
        fs::create_dir(parent.0.join("orders")).unwrap();
        assert!(
            parent
                .match_old(&["/one/orders", "/two/orders"])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn find_folders_does_not_apply_partial_choices_for_an_unreadable_parent() {
        let parent = Scratch::new();
        let file = parent.0.join("receipt");
        fs::write(&file, []).unwrap();
        assert!(find(&file, vec!["/old/orders".into()]).is_err());
    }

    #[test]
    fn find_folders_uses_volume_comparison_and_the_listed_spelling_for_a_link() {
        let parent = Scratch::new();
        let real = parent.0.join("Orders");
        let link = parent.0.join("Kitchen");
        fs::create_dir(&real).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&real, &link).unwrap();
        let spelling = if parent.0.join("kitchen").is_dir() {
            "kitchen"
        } else {
            "Kitchen"
        };
        #[cfg(windows)]
        assert_eq!(
            spelling, "kitchen",
            "the build machine should use a case-insensitive test directory"
        );
        let old = format!("/old/{spelling}");
        assert_eq!(
            parent.match_old(&[&old]).unwrap(),
            vec![(old.clone(), link.to_str().unwrap().into())]
        );
        assert!(
            parent
                .match_old(&[&old, "/other/Orders"])
                .unwrap()
                .is_empty()
        );
    }
}
