use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{CHUNK_BYTES, Error, body, call_error, operation};
use crate::{
    gate::Operation,
    wire::{Op, call_options, conn::Conn},
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chunk {
    /// Hex on the wire. Checked before any bytes are returned to the caller.
    pub bytes: String,
    pub total_size: u64,
    pub sha256: String,
}

pub fn read_params(archive: &str, offset: u64, length: usize) -> Result<Value, Error> {
    if length > CHUNK_BYTES {
        return Err(Error::InvalidBytes);
    }
    Ok(json!({"archiveId": archive, "offset": offset, "length": length}))
}

/// No file is kept until the declared size and SHA-256 both match. Dropping
/// the future cancels the download without any writes to the daemon or disk.
pub async fn save_copy(conn: &Conn, archive: &str) -> Result<Vec<u8>, Error> {
    save_copy_reporting(conn, archive, |_, _| {}).await
}

pub const SAVE_COPY: &str = "Save a copy…";

pub fn save_copy_operation(archive: &str) -> Operation {
    Operation {
        kind: "archive.save_copy",
        target: archive.into(),
        choice: SAVE_COPY.into(),
    }
}

/// Report the checked chunk boundaries without handing out unverified bytes.
pub async fn save_copy_reporting(
    conn: &Conn,
    archive: &str,
    progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>, Error> {
    save_copy_using(archive, |op, params| send(conn, op, params), progress).await
}

pub async fn save_copy_using<Reply>(
    archive: &str,
    mut send: impl FnMut(Op, Value) -> Reply,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>, Error>
where
    Reply: Future<Output = Result<Vec<u8>, Error>>,
{
    let mut bytes = Vec::new();
    let mut expected = None;
    let mut digest = Sha256::new();
    loop {
        let offset = bytes.len() as u64;
        let chunk: Chunk =
            body(&send(Op::ArchiveRead, read_params(archive, offset, CHUNK_BYTES)?).await?)?;
        let hash: [u8; 32] = hex::decode(chunk.sha256)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(Error::InvalidBytes)?;
        if *expected.get_or_insert((chunk.total_size, hash)) != (chunk.total_size, hash)
            || chunk.bytes.len() > CHUNK_BYTES * 2
        {
            return Err(Error::InvalidBytes);
        }
        let piece = hex::decode(chunk.bytes).map_err(|_| Error::InvalidBytes)?;
        let end = offset + piece.len() as u64;
        if end > chunk.total_size || (piece.is_empty() && end != chunk.total_size) {
            return Err(Error::InvalidBytes);
        }
        digest.update(&piece);
        bytes
            .try_reserve(piece.len())
            .map_err(|_| Error::InvalidBytes)?;
        bytes.extend(piece);
        if end == chunk.total_size {
            let actual: [u8; 32] = digest.finalize().into();
            return if actual == hash {
                progress(end, chunk.total_size);
                Ok(bytes)
            } else {
                Err(Error::InvalidBytes)
            };
        }
        progress(end, chunk.total_size);
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub upload_id: String,
}

#[derive(Debug, Deserialize)]
pub struct Appended {
    pub landed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadState {
    Open,
    Publishing,
    Committed,
}

#[derive(Debug, Deserialize)]
pub struct UploadStatus {
    pub landed: u64,
    pub size: u64,
    pub state: UploadState,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub archive_id: String,
}

pub fn import_begin_params(caller_key: &str, size: u64) -> Value {
    json!({"callerKey": caller_key, "size": size})
}

pub fn import_append_params(upload: &str, offset: u64, bytes: &[u8]) -> Result<Value, Error> {
    if bytes.len() > CHUNK_BYTES {
        return Err(Error::InvalidBytes);
    }
    Ok(json!({"uploadId": upload, "offset": offset, "bytes": hex::encode(bytes)}))
}

pub fn import_status_params(upload: &str) -> Value {
    json!({"uploadId": upload})
}

pub fn import_commit_params(upload: &str, sha256: &str) -> Value {
    json!({"uploadId": upload, "sha256": sha256})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportPress {
    First,
    Resume,
}

/// One import authorizes all chunks of these bytes, not any other file.
/// The caller keeps the same bytes and caller key for an explicit new try.
pub fn import_operation(caller_key: &str, bytes: &[u8]) -> Operation {
    operation(Op::ArchiveImportBegin, caller_key, &digest(bytes))
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn send(conn: &Conn, op: Op, params: Value) -> Result<Vec<u8>, Error> {
    conn.call(op, &params, call_options())
        .await
        .map_err(call_error)
}

/// An already-gated import press. A lost append can only be followed by a
/// read; if that does not prove the append landed, return without resending.
/// Dropping the future leaves any staged bytes for an explicit resume.
pub async fn import(
    conn: &Conn,
    caller_key: &str,
    bytes: &[u8],
    press: ImportPress,
) -> Result<Imported, Error> {
    let conn = conn.clone();
    import_with(caller_key, bytes, press, move |op, params| {
        let conn = conn.clone();
        async move { send(&conn, op, params).await }
    })
    .await
}

async fn landed(
    send: &impl AsyncFn(Op, Value) -> Result<Vec<u8>, Error>,
    upload: &str,
    size: u64,
) -> Result<u64, Error> {
    let status: UploadStatus =
        body(&send(Op::ArchiveImportStatus, import_status_params(upload)).await?)?;
    if status.size != size
        || status.landed > size
        || (status.state != UploadState::Open && status.landed != size)
    {
        return Err(Error::InvalidBytes);
    }
    Ok(status.landed)
}

pub(super) async fn import_with(
    caller_key: &str,
    bytes: &[u8],
    press: ImportPress,
    send: impl AsyncFn(Op, Value) -> Result<Vec<u8>, Error>,
) -> Result<Imported, Error> {
    let size = bytes.len() as u64;
    let upload: Upload = body(
        &send(
            Op::ArchiveImportBegin,
            import_begin_params(caller_key, size),
        )
        .await?,
    )?;
    let upload = upload.upload_id;
    let mut offset = match press {
        ImportPress::First => 0,
        ImportPress::Resume => landed(&send, &upload, size).await?,
    };
    while offset < size {
        let end = offset + (size - offset).min(CHUNK_BYTES as u64);
        let params = import_append_params(&upload, offset, &bytes[offset as usize..end as usize])?;
        let appended = send(Op::ArchiveImportAppend, params)
            .await
            .and_then(|bytes| body::<Appended>(&bytes));
        match appended {
            Ok(answer) if answer.landed == end => {}
            Ok(_) => return Err(Error::InvalidBytes),
            Err(error) if error.may_have_landed() => {
                if landed(&send, &upload, size).await? != end {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
        offset = end;
    }
    body(
        &send(
            Op::ArchiveImportCommit,
            import_commit_params(&upload, &digest(bytes)),
        )
        .await?,
    )
}
