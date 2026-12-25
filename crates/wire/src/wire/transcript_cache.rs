//! Chats saved to disk, so after a restart a chat opens at once with the
//! messages it last held, and reads on from the claim it held: the reader
//! sends only what changed since. The Alfonso iOS app keeps its chats the
//! same way.
//!
//! Each chat is one file in the cache folder, named by a digest of its
//! session. A chat is saved within [`FLUSH_EVERY`] of its messages or claim
//! changing, and every changed chat is saved again when the app quits. At
//! start, the [`KEPT`] chats saved last are read back as kept chats
//! ([`super::Transcripts::release`]): nothing shows them yet, and none reads its session
//! until a pane does. Older files are deleted.
//!
//! A saved file is only a cache. One this build cannot read is skipped, and
//! a chat the reader no longer vouches for is read again from its newest
//! page, as any kept chat is.
//!
//! A quick session's chat ([`QuickChatKey`]) is saved apart from every
//! other chat: in its own folder inside the cache folder ([`quick_dir`]),
//! named by a digest of the computer that owns it and its runner, harness
//! and session ([`quick_file_name`]). Two computers' sessions with the same
//! harness and session id, and an ordinary chat read by that pair, so never
//! share a file, and none is ever read back into another's store.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use alfonso_chat::transcript::{KEPT, saved};
use sha2::{Digest as _, Sha256};

use super::{Key, Transcripts};
use crate::wire::quick_chat::{QuickChatKey, QuickTranscripts};

pub use saved::{FORMAT, Saved, restore, restore_quick};

/// How often changed chats are saved.
pub const FLUSH_EVERY: Duration = Duration::from_secs(60);

/// The file name and contents of each changed chat, as
/// [`saved::take_changed`] takes them.
pub fn take_changed(all: &mut Transcripts) -> Vec<(String, Vec<u8>)> {
    saved::take_changed(all)
        .into_iter()
        .map(|(key, bytes)| (file_name(&key), bytes))
        .collect()
}

/// [`take_changed`] for quick sessions' chats: each changed chat's file
/// name in [`quick_dir`] and its contents.
pub fn take_changed_quick(all: &mut QuickTranscripts) -> Vec<(String, Vec<u8>)> {
    saved::take_changed_quick(all)
        .into_iter()
        .map(|(key, bytes)| (quick_file_name(&key), bytes))
        .collect()
}

/// Writes each chat's file in `dir`; a failure is logged.
pub fn write_all(dir: &Path, writes: Vec<(String, Vec<u8>)>) {
    if let Err(error) = std::fs::create_dir_all(dir) {
        log_line!("chat cache: {}: {error}", dir.display());
        return;
    }
    for (name, bytes) in writes {
        // Written whole beside it, then moved over it, so a file is never
        // read half written.
        let path = dir.join(&name);
        let partial = dir.join(format!("{name}.partial"));
        if let Err(error) =
            std::fs::write(&partial, bytes).and_then(|()| std::fs::rename(&partial, &path))
        {
            log_line!("chat cache: {}: {error}", path.display());
        }
    }
}

/// The file a chat is saved in: a digest of its harness and session, so any
/// session id makes a safe file name.
fn file_name((harness, session): &Key) -> String {
    let digest = Sha256::digest(format!("{harness}\n{session}"));
    format!("{}.json", hex::encode(&digest[..16]))
}

/// The folder quick sessions' chats are saved in, inside the cache folder
/// `dir` of every other chat. [`read_saved`] reads only the files of the
/// folder it is given, so neither folder's chats are read with the other's.
pub fn quick_dir(dir: &Path) -> PathBuf {
    dir.join("quick")
}

/// The file a quick session's chat is saved in: a digest of the computer
/// that owns it and its runner, harness and session. It starts from a word
/// no ordinary chat's digest does, so it can never name an ordinary chat's
/// file either.
pub fn quick_file_name(key: &QuickChatKey) -> String {
    let digest = Sha256::digest(format!(
        "quick\n{}\n{}\n{}\n{}",
        key.computer(),
        key.runner(),
        key.harness(),
        key.session()
    ));
    format!("{}.json", hex::encode(&digest[..16]))
}

/// Deletes the saved copy of `key`'s chat from `quick`, the folder
/// [`quick_dir`] names. A chat never saved has nothing to delete; any
/// other failure is logged.
pub fn remove_quick(quick: &Path, key: &QuickChatKey) {
    let path = quick.join(quick_file_name(key));
    if let Err(error) = std::fs::remove_file(&path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log_line!("chat cache: {}: {error}", path.display());
    }
}

/// The chats saved last, newest first, at most [`KEPT`]; older files are
/// deleted. A file of another format, or one that can't be read, is deleted
/// too, the second with a log line.
pub fn read_saved(dir: &Path) -> Vec<Saved> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, old) in files.iter().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
    files
        .iter()
        .take(KEPT)
        .filter_map(|(_, path)| {
            let read = std::fs::read(path).map_err(|error| error.to_string());
            match read.and_then(|bytes| saved::read(&bytes)) {
                Ok(Some(saved)) => Some(saved),
                // A chat of another format, or one this app can't read, can
                // never be used, so it is removed rather than skipped again
                // at every start. The chat is read fresh when it shows.
                Ok(None) => {
                    let _ = std::fs::remove_file(path);
                    None
                }
                Err(error) => {
                    log_line!("chat cache: removed {}: {error}", path.display());
                    let _ = std::fs::remove_file(path);
                    None
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_saved_with_a_host_are_read_fresh() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/scratch/host-old-cache-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for host in ["core", "occipital"] {
            std::fs::write(dir.join(format!("{host}.json")), format!(
                r#"{{"format":9,"harness":"opencode","session":"s","host":"{host}","held":null,"older":null,"messages":[]}}"#
            )).unwrap();
        }
        assert!(read_saved(&dir).is_empty());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn wake_old_saved_chats_are_read_fresh() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/scratch/wake-old-cache-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("before-wakes.json");
        std::fs::write(&old, br#"{"format":3,"harness":"opencode2","session":"s","host":"occipital","held":null,"older":null,"messages":[]}"#).unwrap();
        assert!(read_saved(&dir).is_empty());
        assert!(!old.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A chat saved before replies kept their rich UI stamp would restore its
    /// stamped replies as plain text: reopening it from its claim (the
    /// messages it already holds) brings only newer messages.
    /// A chat saved before failed replies kept their error would show those
    /// replies as nothing at all: reopening it from its claim brings only
    /// newer messages.
    #[test]
    fn chats_saved_without_reply_errors_are_read_fresh() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/scratch/error-old-cache-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("before-errors.json");
        std::fs::write(&old, br#"{"format":6,"harness":"opencode","session":"s","host":"core","held":null,"older":null,"messages":[]}"#).unwrap();
        assert!(read_saved(&dir).is_empty());
        assert!(!old.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chats_saved_without_model_fallback_are_read_fresh() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/scratch/fallback-old-cache-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("before-fallback.json");
        std::fs::write(&old, br#"{"format":7,"harness":"broca","session":"s","host":"occipital","held":null,"older":null,"messages":[]}"#).unwrap();
        assert!(read_saved(&dir).is_empty());
        assert!(!old.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chats_saved_without_rich_ui_stamps_are_read_fresh() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/scratch/rich-old-cache-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("before-rich-ui.json");
        std::fs::write(&old, br#"{"format":5,"harness":"opencode2","session":"s","host":"occipital","held":null,"older":null,"messages":[]}"#).unwrap();
        assert!(read_saved(&dir).is_empty());
        assert!(!old.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A chat saved before the switch to Occipital, or one this app can't
    /// read, is removed when read back, so it isn't skipped again at every
    /// start; a chat of the current format stays.
    #[test]
    fn an_unusable_saved_chat_is_removed() {
        let dir = std::env::temp_dir().join(format!("alfonso-chats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("current.json");
        let chat = serde_json::json!({
            "format": FORMAT, "harness": "opencode", "session": "ses_saved",
            "held": null, "older": null,
            "messages": [{"id": "m1", "ordinal": 1, "role": "assistant", "parts": []}],
        });
        std::fs::write(&current, serde_json::to_vec(&chat).unwrap()).unwrap();
        // One names Thalamus's reader, which no longer reads; one is of the
        // old format but would read.
        let unreadable = dir.join("unreadable.json");
        std::fs::write(
            &unreadable,
            r#"{"format":1,"harness":"broca","session":"s","host":"thalamus","held":null,"older":null,"messages":[]}"#,
        )
        .unwrap();
        let old = dir.join("old.json");
        std::fs::write(
            &old,
            r#"{"format":1,"harness":"opencode","session":"s","host":"core","held":null,"older":null,"messages":[]}"#,
        )
        .unwrap();
        let saved = read_saved(&dir);
        assert_eq!(saved.len(), 1, "the current chat wasn't read back");
        assert!(current.exists(), "the current chat was removed");
        assert!(!unreadable.exists(), "the unreadable chat is still there");
        assert!(!old.exists(), "the old-format chat is still there");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
