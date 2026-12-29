//! A reader file's original path or a checked cache copy.

use std::path::{Path, PathBuf};

use super::FileCommand;
use crate::history::Document;
use crate::wire::{
    artifacts::{self, Address, OriginalFile},
    conn::Conn,
    download::{self, CopyChoice, CopyFile, SavedFile},
};

pub struct LocalFile {
    pub path: PathBuf,
    pub source: Option<CopyFile>,
}

impl From<SavedFile> for LocalFile {
    fn from(file: SavedFile) -> Self {
        Self {
            path: file.path,
            source: Some(file.source),
        }
    }
}

impl LocalFile {
    fn on_disk(path: String) -> Self {
        Self {
            path: path.into(),
            source: None,
        }
    }
}

/// Finds the local path needed by a file command, saving a verified copy if needed.
/// Only Copy path may prefer a stored file's path in the project.
/// `stored` reaches the computer that listed a stored file, and `conn` the
/// chat a chat's file is in.
pub async fn prepare_local_file(
    document: Document,
    command: FileCommand,
    attachment_address: Option<Address>,
    cache: Option<&Path>,
    stored: Option<Conn>,
    conn: Option<Conn>,
) -> Result<LocalFile, String> {
    if let Document::File { path, .. } = document {
        return Ok(LocalFile::on_disk(path));
    }
    if let Document::Elsewhere { .. } = document {
        return Err("This file is on another computer.".into());
    }
    let document = match document {
        Document::Changes { media } => match media.artifact {
            Some(id) => Document::Artifact { id },
            None => return Err("These changes have no stored diff.".into()),
        },
        document => document,
    };
    let consumer = || {
        stored
            .clone()
            .ok_or_else(|| crate::wire::reconnect::THERE_IS_NO_LINK.to_string())
    };
    let cache = || cache.ok_or_else(|| "A local copy cannot be saved here.".to_string());
    let choice = command.copy_choice();
    let file = match document {
        Document::File { .. } | Document::Elsewhere { .. } | Document::Changes { .. } => {
            unreachable!()
        }
        Document::Artifact { id } => {
            let consumer = consumer()?;
            let described = artifacts::fetch_described(&consumer, &id).await?;
            if command.copies_path()
                && let Some(path) = described.source_path
            {
                return Ok(LocalFile::on_disk(path));
            }
            artifacts::save_file(
                consumer,
                &Address::Artifact(id.clone()),
                &cache()?.join(component(&id)?),
                &described.title,
                choice,
            )
            .await
        }
        Document::Attachment {
            artifact, title, ..
        } => {
            artifacts::save_file(
                consumer()?,
                &attachment_address
                    .ok_or_else(|| "The attached file has no address.".to_string())?,
                &cache()?.join(component(&artifact)?),
                &title,
                choice,
            )
            .await
        }
        Document::ChatFile {
            chat, sha256, name, ..
        } => {
            let conn = conn.ok_or_else(|| crate::wire::reconnect::THERE_IS_NO_LINK.to_string())?;
            crate::wire::media::save_file(
                &conn,
                &chat,
                &sha256,
                &cache()?.join(component(&sha256)?),
                &name,
                choice,
            )
            .await
        }
        Document::Held {
            name, mime, bytes, ..
        } => save_held(held_source(cache()?, &name, &mime, &bytes), choice, &bytes),
    }?;
    Ok(file.into())
}

/// Finds the working copy from the original's identity without making one.
pub fn local_copy_source(
    document: &Document,
    cache: &Path,
    title: &str,
    stored: Option<&OriginalFile>,
    chat_mime: Option<&str>,
) -> Option<CopyFile> {
    let (id, name, mime, size, digest) = match document {
        Document::ChatFile {
            sha256, name, mime, ..
        } => (
            sha256,
            name.as_str(),
            chat_mime.or(mime.as_deref()).unwrap_or_default(),
            None,
            sha256.as_str(),
        ),
        Document::Held {
            name, mime, bytes, ..
        } => return Some(held_source(cache, name, mime, bytes)),
        Document::Artifact { id } | Document::Attachment { artifact: id, .. } => {
            let stored = stored?;
            (
                id,
                title,
                stored.mime.as_str(),
                Some(stored.size),
                stored.digest.as_str(),
            )
        }
        Document::Changes { media } => {
            let stored = stored?;
            (
                media.artifact.as_ref()?,
                title,
                stored.mime.as_str(),
                Some(stored.size),
                stored.digest.as_str(),
            )
        }
        Document::File { .. } | Document::Elsewhere { .. } => return None,
    };
    let path = cache
        .join(component(id).ok()?)
        .join(download::file_name(name, mime));
    Some(CopyFile::new(path, size, digest))
}

/// Pasting an image must send the bytes just pasted, not a local edit to them.
pub fn cache_copy(cache: &Path, name: &str, mime: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    save_held(
        held_source(cache, name, mime, bytes),
        CopyChoice::Original,
        bytes,
    )
    .map(|file| file.path)
}

fn held_source(cache: &Path, name: &str, mime: &str, bytes: &[u8]) -> CopyFile {
    use sha2::Digest as _;
    let digest = format!("{:x}", sha2::Sha256::digest(bytes));
    let path = cache.join(&digest).join(download::file_name(name, mime));
    CopyFile::new(path, Some(bytes.len() as u64), &digest)
}

fn save_held(source: CopyFile, choice: CopyChoice, bytes: &[u8]) -> Result<SavedFile, String> {
    let (path, copy) = source.begin(choice)?;
    let path = if let Some(mut copy) = copy {
        for chunk in bytes.chunks(1024 * 1024) {
            copy.push(chunk)?;
        }
        copy.finish()?
    } else {
        path
    };
    Ok(SavedFile { path, source })
}

fn component(id: &str) -> Result<&str, String> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err("The document has no safe place for a local copy.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn held_file_actions_keep_the_edit_and_open_an_unchanged_sibling() {
        let cache = std::env::temp_dir().join(format!("alfonso-held-edits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let bytes = b"original words";
        let document = Document::Held {
            known: None,
            name: "Plan.md".into(),
            mime: "text/markdown".into(),
            bytes: std::sync::Arc::from(bytes.as_slice()),
        };
        let prepare =
            |command| prepare_local_file(document.clone(), command, None, Some(&cache), None, None);
        let primary = prepare(FileCommand::OpenInDefaultApp).await.unwrap().path;
        std::fs::write(&primary, b"my new words").unwrap();
        for action in [
            FileCommand::OpenIn,
            FileCommand::OpenInDefaultApp,
            FileCommand::ShowInFolder,
            FileCommand::CopyPath,
        ] {
            let file = prepare(action).await.unwrap();
            assert_eq!(file.path, primary);
            assert_eq!(std::fs::read(&file.path).unwrap(), b"my new words");
        }
        let original = prepare(FileCommand::OpenOriginal).await.unwrap().path;
        assert_eq!(original, primary.with_file_name("Plan (original).md"));
        assert_eq!(std::fs::read(&original).unwrap(), bytes);
        assert_eq!(
            cache_copy(&cache, "Plan.md", "text/markdown", bytes).unwrap(),
            original
        );
        assert_eq!(std::fs::read(&primary).unwrap(), b"my new words");
        std::fs::remove_dir_all(cache).unwrap();
    }
}
