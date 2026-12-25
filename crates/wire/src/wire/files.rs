//! Reading a file on this computer, for the reader a file link opens, through
//! Prefrontal's `operator.file_read` and `operator.file_read_range`.
//!
//! The first page reports the size and SHA-256 of the whole file. The rest
//! comes in raw ranges, or in pages of at most [`PAGE`] bytes if the service
//! doesn't offer ranges. The bytes put together must match the first page's
//! digest. A file that changes while it is read is
//! read once more from the start; one that changes again is reported as
//! changing rather than shown half old, half new. The app stops after the
//! first page if the file exceeds its preview limit.
//!
//! Up to [`HELD`] files read are kept, within [`HELD_BYTES`]. Opening one of
//! them again sends its digest as `ifUnchangedSha256`, and Prefrontal answers
//! `unchanged` without the bytes when the file is the same.
//!
//! Prefrontal refuses credential and signing files (`path_denied`) and files
//! over 64 MiB. The contract is `test-vectors/operator-file-read-v1` in
//! Prefrontal's repository (CortexKit's prefrontal), pinned at the tag
//! `operator-file-read-vectors-v1.1`.

use std::{collections::VecDeque, sync::Arc};

use base64::Engine as _;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

use super::artifacts::MAX_BYTES;

mod ranges;

/// The most one `operator.file_read` returns.
const PAGE: u64 = 32 * 1024;

/// How many files are kept to be shown again.
const HELD: usize = 6;
const HELD_BYTES: usize = HELD * MAX_BYTES as usize;

/// A file as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub sha256: String,
    pub bytes: Arc<Vec<u8>>,
}

/// Why a file can't be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Missing,
    NotAFile,
    /// Prefrontal keeps credential and signing files from the app.
    Denied,
    /// Larger than the preview limit, with its size; or over Prefrontal's own
    /// limit, when Prefrontal's refusal names no size.
    TooLarge(Option<u64>),
    /// Both reads failed their checks: the file changed while it was read,
    /// or Prefrontal's pages didn't fit together.
    KeptChanging,
    /// Any other refusal or failure, in words.
    Other(String),
}

impl Failure {
    /// The failure in words for the person.
    pub fn words(&self) -> String {
        match self {
            Failure::Missing => "The file isn\u{2019}t there anymore.".into(),
            Failure::NotAFile => "This isn\u{2019}t a file.".into(),
            Failure::Denied => "This computer doesn\u{2019}t let the app open this file.".into(),
            Failure::TooLarge(Some(size)) => {
                format!(
                    "This file is {}, too large to show here.",
                    super::artifacts::size(*size)
                )
            }
            Failure::TooLarge(None) => {
                "This file is larger than 64 MB, too large to show here.".into()
            }
            Failure::KeptChanging => "The file kept changing while it was read. Try again.".into(),
            Failure::Other(reason) => reason.clone(),
        }
    }
}

/// The files read most recently, oldest first.
#[derive(Default)]
pub struct Held {
    files: VecDeque<File>,
}

impl Held {
    /// The file at `path`, if it is one of those held.
    pub fn get(&self, path: &str) -> Option<File> {
        self.files.iter().find(|file| file.path == path).cloned()
    }

    /// Keeps `file` as the newest held, dropping the oldest past either bound.
    pub fn keep(&mut self, file: File) {
        self.files.retain(|held| held.path != file.path);
        self.files.push_back(file);
        let mut size: usize = self.files.iter().map(|file| file.bytes.len()).sum();
        while self.files.len() > HELD || size > HELD_BYTES {
            size -= self.files.pop_front().unwrap().bytes.len();
        }
    }
}

/// One page of `operator.file_read`, or Prefrontal saying the file is
/// unchanged.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    /// Present on an `unchanged` reply, which carries no bytes.
    #[serde(default)]
    unchanged: bool,
    size: u64,
    sha256: String,
    /// Absent on an `unchanged` reply.
    bytes_b64: Option<String>,
    offset: Option<u64>,
    next_offset: Option<u64>,
    eof: Option<bool>,
}

fn params(path: &str, offset: u64, length: u64, unchanged_if: Option<&str>) -> Value {
    let mut params = serde_json::json!({ "maxBytes": length, "offset": offset, "path": path });
    if let Some(sha256) = unchanged_if {
        params["ifUnchangedSha256"] = Value::from(sha256);
    }
    params
}

fn failure(error: &CallError) -> Failure {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "file_missing" => Failure::Missing,
            "not_a_regular_file" => Failure::NotAFile,
            "path_denied" => Failure::Denied,
            // Prefrontal names no size: the file is over its own limit.
            "file_too_large" => Failure::TooLarge(None),
            "path_not_absolute" => {
                Failure::Other("The link doesn\u{2019}t name a whole path.".into())
            }
            _ => Failure::Other(super::read_refusal(
                "prefrontal",
                "this file",
                &refusal.code,
                &refusal.message,
                false,
                None,
            )),
        },
        other => Failure::Other(super::out_of_reach("prefrontal", other)),
    }
}

/// The outcome of one pass over a file.
enum Pass {
    Read(File),
    /// The pages disagreed or didn't fit together, or the bytes didn't match
    /// the digest: most likely the file changed while it was read.
    Changed,
}

/// Reads `path` once from the start. `held` is a copy kept from before,
/// whose digest asks Prefrontal to answer `unchanged` instead.
async fn pass<F, R>(
    path: &str,
    held: Option<&File>,
    call: &mut impl FnMut(Value) -> F,
    range: &impl Fn(Value) -> R,
) -> Result<Pass, Failure>
where
    F: Future<Output = Result<Vec<u8>, CallError>>,
    R: Future<Output = Result<ranges::Reply, CallError>>,
{
    let limit = crate::wire::preview::preview_limit(path, None, None);
    let mut bytes = Vec::new();
    let mut digest: Option<(u64, String)> = None;
    let mut offset = 0;
    loop {
        let condition = if offset == 0 {
            held.map(|file| file.sha256.as_str())
        } else {
            None
        };
        let length = digest
            .as_ref()
            .map_or(PAGE, |(size, _)| PAGE.min(size - offset));
        let reply = call(params(path, offset, length, condition))
            .await
            .map_err(|error| failure(&error))?;
        let page: Page = super::decode(&reply).map_err(|error| {
            Failure::Other(format!(
                "{}\u{2019}s answer could not be read: {error}",
                crate::module_names::PREFRONTAL,
            ))
        })?;
        if let Some((size, sha256)) = &digest
            && (*size != page.size || *sha256 != page.sha256)
        {
            return Ok(Pass::Changed);
        }
        if page.size > limit {
            return Err(Failure::TooLarge(Some(page.size)));
        }
        if page.unchanged {
            return match held {
                Some(file)
                    if condition == Some(page.sha256.as_str())
                        && file.path == path
                        && file.bytes.len() as u64 == page.size
                        && page.bytes_b64.is_none()
                        && page.offset.is_none()
                        && page.next_offset.is_none()
                        && page.eof.is_none() =>
                {
                    Ok(Pass::Read(file.clone()))
                }
                _ => Ok(Pass::Changed),
            };
        }
        let (Some(body), Some(eof)) = (page.bytes_b64, page.eof) else {
            return Ok(Pass::Changed);
        };
        let most = length.min(page.size - offset);
        if page.offset != Some(offset) || body.len() as u64 > most.div_ceil(3) * 4 {
            return Ok(Pass::Changed);
        }
        let chunk = base64::engine::general_purpose::STANDARD
            .decode(body)
            .map_err(|error| {
                Failure::Other(format!(
                    "{} sent bytes this app cannot read: {error}",
                    crate::module_names::PREFRONTAL,
                ))
            })?;
        let next = offset + chunk.len() as u64;
        if chunk.len() as u64 > most
            || eof != (next == page.size)
            || page.next_offset.is_some_and(|reported| reported != next)
            || (!eof && (next == offset || page.next_offset.is_none()))
        {
            return Ok(Pass::Changed);
        }
        if digest.is_none() {
            bytes.reserve_exact(page.size as usize);
            digest = Some((page.size, page.sha256));
        }
        bytes.extend_from_slice(&chunk);
        if eof {
            break;
        }
        if offset == 0 {
            let (size, sha256) = digest.as_ref().unwrap();
            match ranges::rest(path, *size, sha256, &mut bytes, range).await? {
                ranges::Rest::Complete => break,
                ranges::Rest::Changed => return Ok(Pass::Changed),
                // Keep the first page when an older service refuses raw ranges.
                ranges::Rest::Unavailable => bytes.truncate(next as usize),
            }
        }
        offset = next;
    }
    let Some((size, sha256)) = digest else {
        return Ok(Pass::Changed);
    };
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if bytes.len() as u64 != size || actual != sha256 {
        return Ok(Pass::Changed);
    }
    Ok(Pass::Read(File {
        path: path.to_string(),
        sha256,
        bytes: Arc::new(bytes),
    }))
}

/// Reads `path` through `call`, reading it once more from the start if it
/// changed on the way. Pure of the app, so tests drive it with recorded
/// replies.
async fn read_with_ranges<F, R>(
    path: &str,
    held: Option<File>,
    mut call: impl FnMut(Value) -> F,
    range: impl Fn(Value) -> R,
) -> Result<File, Failure>
where
    F: Future<Output = Result<Vec<u8>, CallError>>,
    R: Future<Output = Result<ranges::Reply, CallError>>,
{
    if let Pass::Read(file) = pass(path, held.as_ref(), &mut call, &range).await? {
        return Ok(file);
    }
    // A second pass sends no digest: a copy that may be stale can't answer.
    match pass(path, None, &mut call, &range).await? {
        Pass::Read(file) => Ok(file),
        Pass::Changed => Err(Failure::KeptChanging),
    }
}

/// Reads `path` from Prefrontal; `held` is the copy held of it, if any, which
/// Prefrontal may answer is unchanged. A failure is logged.
pub async fn fetch(
    consumer: Arc<SubcConsumer>,
    path: &str,
    held: Option<File>,
) -> Result<File, Failure> {
    let result = read_with_ranges(
        path,
        held,
        |params| {
            let consumer = &consumer;
            let (target, identity, body) = request(Op::CoreFileRead, &params);
            super::call(consumer, target, identity, body, call_options())
        },
        |params| ranges::call(&consumer, params),
    )
    .await;
    if let Err(failure) = &result {
        log_line!("files: {path}: {}", failure.words());
    }
    result
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    async fn read_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
        path: &str,
        held: Option<File>,
        call: impl FnMut(Value) -> F,
    ) -> Result<File, Failure> {
        read_with_ranges(path, held, call, |_| {
            std::future::ready(Ok(ranges::Reply::Unavailable))
        })
        .await
    }

    fn vector(name: &str) -> Value {
        let text = match name {
            "read-small" => fixture!("operator-file-read-v1/read-small.json"),
            "read-paged-1" => {
                fixture!("operator-file-read-v1/read-paged-1.json")
            }
            "read-paged-2" => {
                fixture!("operator-file-read-v1/read-paged-2.json")
            }
            "read-unchanged" => {
                fixture!("operator-file-read-v1/read-unchanged.json")
            }
            "read-changed" => {
                fixture!("operator-file-read-v1/read-changed.json")
            }
            "refusal-file-missing" => {
                fixture!("operator-file-read-v1/refusal-file-missing.json")
            }
            "refusal-path-denied" => {
                fixture!("operator-file-read-v1/refusal-path-denied.json")
            }
            "refusal-not-a-regular-file" => {
                fixture!("operator-file-read-v1/refusal-not-a-regular-file.json")
            }
            "refusal-file-too-large" => {
                fixture!("operator-file-read-v1/refusal-file-too-large.json")
            }
            other => panic!("no vector {other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// The reply Prefrontal recorded for `name`: its bytes, or its refusal as
    /// the client delivers one.
    fn reply(name: &str) -> Result<Vec<u8>, CallError> {
        let text = vector(name)["reply"].as_str().unwrap().to_string();
        let value: Value = serde_json::from_str(&text).unwrap();
        match value.get("error") {
            Some(error) => Err(CallError::Module(subc_protocol::ErrorBody::new(
                error["code"].as_str().unwrap(),
                error["message"].as_str().unwrap(),
            ))),
            None => Ok(text.into_bytes()),
        }
    }

    /// Reads `path`, answering each request with the next of `replies` and
    /// recording the requests.
    fn read(
        path: &str,
        held: Option<File>,
        replies: Vec<Result<Vec<u8>, CallError>>,
    ) -> (Result<File, Failure>, Vec<Value>) {
        let mut replies: VecDeque<_> = replies.into();
        let mut sent = Vec::new();
        let result = futures_executor(read_with(path, held, |params| {
            sent.push(params);
            std::future::ready(
                replies
                    .pop_front()
                    .expect("a request with no recorded reply"),
            )
        }));
        (result, sent)
    }

    fn futures_executor<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn a_file_is_read_page_by_page_and_checked_against_its_digest() {
        // `paged.bin` is 32781 bytes, byte n being n % 251.
        let expected: Vec<u8> = (0..32781u32).map(|n| (n % 251) as u8).collect();
        let (file, sent) = read(
            "/tmp/paged.bin",
            None,
            vec![reply("read-paged-1"), reply("read-paged-2")],
        );
        let file = file.unwrap();
        assert_eq!(*file.bytes, expected);
        // The second request starts where Prefrontal said the first page ended.
        assert_eq!(
            sent[1]["offset"],
            vector("read-paged-2")["request"]["params"]["offset"]
        );
        assert_eq!(sent[0]["maxBytes"], 32768);
        assert_eq!(sent[0].get("ifUnchangedSha256"), None);
    }

    #[test]
    fn a_held_file_is_asked_about_by_its_digest_and_kept_when_unchanged() {
        let (small, _) = read("/tmp/small.txt", None, vec![reply("read-small")]);
        let small = small.unwrap();
        assert_eq!(*small.bytes, b"abc");
        let (again, sent) = read(
            "/tmp/small.txt",
            Some(small.clone()),
            vec![reply("read-unchanged")],
        );
        assert_eq!(again.unwrap(), small);
        assert_eq!(
            sent[0]["ifUnchangedSha256"],
            vector("read-unchanged")["request"]["params"]["ifUnchangedSha256"]
        );
        // A stale digest gets the bytes as they are now.
        let stale = File {
            sha256: "0".repeat(64),
            ..small
        };
        let (changed, _) = read("/tmp/small.txt", Some(stale), vec![reply("read-changed")]);
        assert_eq!(*changed.unwrap().bytes, b"abc");
    }

    #[test]
    fn a_file_that_changes_while_read_is_read_again_then_given_up_on() {
        let page = |sha: &str,
                    offset: u64,
                    next: u64,
                    eof: bool,
                    bytes: &[u8]|
         -> Result<Vec<u8>, CallError> {
            let body = serde_json::json!({ "result": {
                "bytesB64": base64::engine::general_purpose::STANDARD.encode(bytes),
                "eof": eof, "nextOffset": next, "offset": offset, "sha256": sha, "size": 6,
            }});
            Ok(serde_json::to_vec(&body).unwrap())
        };
        let whole = format!("{:x}", Sha256::digest(b"abcdef"));
        // The digest changes between the pages, then a whole read agrees.
        let (file, sent) = read(
            "/tmp/f",
            None,
            vec![
                page(&whole, 0, 3, false, b"abc"),
                page(&"1".repeat(64), 3, 6, true, b"xyz"),
                page(&whole, 0, 3, false, b"abc"),
                page(&whole, 3, 6, true, b"def"),
            ],
        );
        assert_eq!(*file.unwrap().bytes, b"abcdef");
        assert_eq!(
            sent[2]["offset"], 0,
            "the second pass starts from the start"
        );
        // Bytes that don't match the digest twice are given up on.
        let (file, _) = read(
            "/tmp/f",
            None,
            vec![
                page(&whole, 0, 6, true, b"abcxyz"),
                page(&whole, 0, 6, true, b"abcxyz"),
            ],
        );
        assert_eq!(file, Err(Failure::KeptChanging));
    }

    #[test]
    fn each_refusal_reads_in_words() {
        for (name, failure) in [
            ("refusal-file-missing", Failure::Missing),
            ("refusal-path-denied", Failure::Denied),
            ("refusal-not-a-regular-file", Failure::NotAFile),
        ] {
            assert_eq!(read("/tmp/x", None, vec![reply(name)]).0, Err(failure));
        }
        // Prefrontal's own limit names no size, so none is made up.
        assert_eq!(
            read("/tmp/x", None, vec![reply("refusal-file-too-large")]).0,
            Err(Failure::TooLarge(None))
        );
        // A file over the app's own limit stops after the first page.
        let large = serde_json::json!({ "result": {
            "bytesB64": "", "eof": false, "nextOffset": 32768, "offset": 0, "sha256": "0".repeat(64), "size": MAX_BYTES + 1,
        }});
        let (file, sent) = read(
            "/tmp/x",
            None,
            vec![Ok(serde_json::to_vec(&large).unwrap())],
        );
        assert_eq!(
            (file, sent.len()),
            (Err(Failure::TooLarge(Some(MAX_BYTES + 1))), 1)
        );
    }

    #[test]
    fn pdf_preview_of_a_local_file_reads_past_eight_mib_and_reuses_verified_bytes() {
        let path = "C:/Documents/notes.PdF";
        let size = 8 * 1024 * 1024 + 1;
        let data = vec![b'%'; size];
        let sha256 = format!("{:x}", Sha256::digest(&data));
        let full = base64::engine::general_purpose::STANDARD.encode(&data[..32768]);
        let last = base64::engine::general_purpose::STANDARD.encode(b"%");
        let mut pages = 0;
        let file = futures_executor(read_with(path, None, |params| {
            let offset = pages * 32768;
            let length = 32768.min(size - offset);
            let next = offset + length;
            assert_eq!(params["offset"], offset);
            assert_eq!(params["maxBytes"], length);
            assert_eq!(params["path"], path);
            pages += 1;
            let reply = serde_json::json!({"result": {
                "size": size, "sha256": sha256, "offset": offset, "nextOffset": next,
                "bytesB64": if length == 1 { &last } else { &full }, "eof": next == size,
            }});
            std::future::ready(Ok(serde_json::to_vec(&reply).unwrap()))
        }));
        assert_eq!(pages, 257, "a local PDF must not stop at the old limit");
        let file = file.unwrap();
        assert_eq!(*file.bytes, data);
        let unchanged =
            serde_json::json!({"result": {"size": size, "sha256": sha256, "unchanged": true}});
        let (again, sent) = read(
            path,
            Some(file.clone()),
            vec![Ok(unchanged.to_string().into_bytes())],
        );
        assert_eq!(sent[0]["ifUnchangedSha256"], sha256);
        assert!(Arc::ptr_eq(&again.unwrap().bytes, &file.bytes));

        let over = 32 * 1024 * 1024 + 1;
        let oversized = serde_json::json!({"result": {"size": over, "sha256": sha256}});
        let (file, sent) = read(path, None, vec![Ok(oversized.to_string().into_bytes())]);
        assert_eq!(file, Err(Failure::TooLarge(Some(over))));
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn pdf_preview_restarts_before_using_a_malformed_page_or_unchanged_reply() {
        let path = "/local/document.pdf";
        let sha256 = format!("{:x}", Sha256::digest(b"abc"));
        let good = serde_json::json!({"result": {
            "size": 3, "sha256": sha256, "bytesB64": "YWJj", "offset": 0,
            "nextOffset": 3, "eof": true,
        }});
        let first = serde_json::json!({"result": {
            "size": 3, "sha256": sha256, "bytesB64": "YQ==", "offset": 0,
            "nextOffset": 1, "eof": false,
        }});
        let reply = |body: &Value| Ok(body.to_string().into_bytes());
        let held = read(path, None, vec![reply(&good)]).0.unwrap();
        for bad in [
            // Same digest, but no conditional was sent on the second page.
            serde_json::json!({"result": {"size": 3, "sha256": sha256, "unchanged": true}}),
            serde_json::json!({"result": {
                "size": 3, "sha256": sha256, "bytesB64": "YmNk", "offset": 1,
                "nextOffset": 4, "eof": false,
            }}),
            serde_json::json!({"result": {
                "size": 40 * 1024 * 1024, "sha256": sha256, "bytesB64": "YmM=", "offset": 1,
                "nextOffset": 3, "eof": true,
            }}),
        ] {
            let (file, sent) = read(
                path,
                Some(held.clone()),
                vec![reply(&first), reply(&bad), reply(&good)],
            );
            assert_eq!(
                sent.iter()
                    .map(|p| p["offset"].as_u64().unwrap())
                    .collect::<Vec<_>>(),
                [0, 1, 0]
            );
            assert!(sent[1].get("ifUnchangedSha256").is_none());
            assert!(sent[2].get("ifUnchangedSha256").is_none());
            assert_eq!(*file.unwrap().bytes, b"abc");
        }
        let wrong_size =
            serde_json::json!({"result": {"size": 2, "sha256": sha256, "unchanged": true}});
        let (file, sent) = read(path, Some(held), vec![reply(&wrong_size), reply(&good)]);
        assert_eq!(*file.unwrap().bytes, b"abc");
        assert_eq!(sent.len(), 2);
    }

    #[test]
    fn pdf_preview_local_cache_keeps_only_the_old_total_byte_budget() {
        let mut held = Held::default();
        let bytes = Arc::new(vec![b'%'; 32 * 1024 * 1024]);
        for path in ["/first.pdf", "/second.pdf"] {
            held.keep(File {
                path: path.into(),
                sha256: String::new(),
                bytes: bytes.clone(),
            });
        }
        assert!(held.get("/first.pdf").is_none());
        assert!(Arc::ptr_eq(&held.get("/second.pdf").unwrap().bytes, &bytes));
    }
}
