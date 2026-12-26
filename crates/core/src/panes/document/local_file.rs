//! A reader file's original path or a checked cache copy.

use std::path::{Path, PathBuf};

use crate::history::Document;
use crate::wire::{
    artifacts::{self, Address},
    conn::Conn,
    download,
};

/// Finds the original path or makes a verified local copy before a file action.
/// For stored files, only Copy path may prefer the original path over the stored bytes.
/// `stored` reaches the computer that listed a stored file, and `conn` the
/// chat a chat's file is in.
pub async fn prepare_local_file(
    document: Document,
    copying_path: bool,
    attachment_address: Option<Address>,
    cache: Option<&Path>,
    stored: Option<Conn>,
    conn: Option<Conn>,
) -> Result<PathBuf, String> {
    if let Document::File { path, .. } = document {
        return Ok(path.into());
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
    match document {
        Document::File { .. } | Document::Elsewhere { .. } | Document::Changes { .. } => {
            unreachable!()
        }
        Document::Artifact { id } => {
            let consumer = consumer()?;
            let described = artifacts::fetch_described(&consumer, &id).await?;
            if copying_path && let Some(path) = described.source_path {
                return Ok(path.into());
            }
            artifacts::save_file(
                consumer,
                &Address::Artifact(id.clone()),
                &cache()?.join(component(&id)?),
                &described.title,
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
            )
            .await
        }
        Document::Held {
            name, mime, bytes, ..
        } => cache_copy(cache()?, &name, &mime, &bytes),
    }
}

/// Writes held bytes to the same verified cache whether the person copies
/// a path from the reader or pastes an image without a file into a room.
pub fn cache_copy(cache: &Path, name: &str, mime: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use sha2::Digest as _;
    download::check_size(bytes.len() as u64)?;
    let digest = format!("{:x}", sha2::Sha256::digest(bytes));
    let path = cache.join(&digest).join(download::file_name(name, mime));
    if let Some(mut copy) = download::Download::begin(&path, bytes.len() as u64, &digest)? {
        for chunk in bytes.chunks(1024 * 1024) {
            copy.push(chunk)?;
        }
        copy.finish()?;
    }
    Ok(path)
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
