use std::{
    cell::{Cell, RefCell},
    future::ready,
    path::PathBuf,
    time::Duration,
};

use base64::Engine as _;
use sha2::{Digest as _, Sha256};
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::files::{File, PAGE, read_with_ranges};

const PATH: &str = "/files/picture.png";

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn page(params: Value, data: &[u8], sha256: &str) -> Result<Vec<u8>, CallError> {
    assert_eq!(params["path"], PATH);
    let offset = params["offset"].as_u64().unwrap() as usize;
    let count = PAGE as usize;
    assert_eq!(
        params["maxBytes"],
        if offset == 0 {
            count
        } else {
            count.min(data.len() - offset)
        }
    );
    let end = (offset + count).min(data.len());
    let bytes = base64::engine::general_purpose::STANDARD.encode(&data[offset..end]);
    Ok(json!({"result": {
        "bytesB64": bytes, "size": data.len(), "sha256": sha256,
        "offset": offset, "nextOffset": end, "eof": end == data.len(),
    }})
    .to_string()
    .into_bytes())
}

fn vector_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/operator-file-read-v1")
}

fn vector(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(vector_dir().join(format!("{name}.json"))).unwrap())
        .unwrap()
}

fn refusal(vector: &Value) -> CallError {
    assert_eq!(
        vector["frame"],
        json!({"type": "error", "flags": 2, "binary": false})
    );
    CallError::Module(serde_json::from_value(vector["reply"].clone()).unwrap())
}

fn body(vector: &Value) -> Vec<u8> {
    assert_eq!(
        vector["frame"],
        json!({"type": "response", "flags": 3, "binary": true})
    );
    let bytes = std::fs::read(vector_dir().join(vector["body"]["file"].as_str().unwrap())).unwrap();
    assert_eq!(vector["body"]["size"], bytes.len());
    assert_eq!(vector["body"]["sha256"], digest(&bytes));
    bytes
}

#[tokio::test]
async fn recorded_raw_ranges_and_refusals() {
    let mut assembled = Vec::new();
    for (name, offset, length) in [
        ("range-first-piece", 0, 16384),
        ("range-second-piece", 16384, 16384),
        ("range-last-short-piece", 32768, 16384),
        ("range-end-of-file", 32781, 1048576),
    ] {
        let captured = vector(name);
        let expected = &captured["request"];
        let path = expected["params"]["path"].as_str().unwrap();
        let sha = expected["params"]["sha256"].as_str().unwrap();
        let (_, _, sent) = request(Op::CoreFileReadRange, &params(path, offset, length, sha));
        let sent: Value = serde_json::from_slice(&sent).unwrap();
        assert_eq!(sent["method"], expected["method"]);
        assert_eq!(sent["params"], expected["params"]);
        assert_eq!(assembled.len(), offset);
        assembled.extend(body(&captured));
    }
    let whole = vector("range-first-piece")["request"]["params"]["sha256"].clone();
    assert_eq!(whole, digest(&assembled));
    let raw = vector("range-last-short-piece");
    let read = read_with_ranges(
        PATH,
        None,
        |request| ready(page(request, &assembled, whole.as_str().unwrap())),
        |sent| {
            assert_eq!(sent, params(PATH, 32768, 13, whole.as_str().unwrap()));
            ready(Ok(Reply::Bytes(body(&raw))))
        },
    )
    .await
    .unwrap();
    assert_eq!(*read.bytes, assembled);

    for (name, expected) in [
        ("caller-not-phone", None),
        ("file-changed", None),
        ("file-missing", Some(Failure::Missing)),
        ("file-too-large", Some(Failure::TooLarge(None))),
        ("not-a-regular-file", Some(Failure::NotAFile)),
        ("path-denied", Some(Failure::Denied)),
        ("path-not-absolute", None),
        ("range-invalid", None),
        ("range-too-large", None),
        ("unknown-field", None),
        ("zero-length", None),
    ] {
        let captured = vector(&format!("range-refusal-{name}"));
        let mut bytes = vec![0];
        let result = rest(PATH, 2, "digest", &mut bytes, &|_| {
            ready(Err(refusal(&captured)))
        })
        .await;
        match (name, expected, result) {
            ("file-changed", _, Ok(Rest::Changed)) | (_, None, Err(Failure::Other(_))) => {}
            (_, Some(expected), Err(found)) => assert_eq!(found, expected),
            _ => panic!("wrong outcome for {name}"),
        }
    }
}

#[tokio::test]
async fn eight_mib_uses_nine_requests_and_puts_mixed_up_replies_in_order() {
    let data: Vec<u8> = (0..8 * PIECE).map(|i| (i % 251) as u8).collect();
    let sha = digest(&data);
    let legacy_pages = Cell::new(0);
    let legacy = read_with_ranges(
        PATH,
        None,
        |request| {
            legacy_pages.set(legacy_pages.get() + 1);
            ready(page(request, &data, &sha))
        },
        |_| ready(Ok(Reply::Unavailable)),
    )
    .await
    .unwrap();
    assert_eq!(*legacy.bytes, data);
    assert_eq!(legacy_pages.get(), 256);

    let (active, peak, pages) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let done = RefCell::new(Vec::new());
    let release_first = tokio::sync::Notify::new();
    let new = read_with_ranges(
        PATH,
        None,
        |request| {
            pages.set(pages.get() + 1);
            ready(page(request, &data, &sha))
        },
        |request| {
            let (data, sha, done, release) = (&data, &sha, &done, &release_first);
            let (active, peak) = (&active, &peak);
            async move {
                let offset = request["offset"].as_u64().unwrap() as usize;
                let length = request["length"].as_u64().unwrap() as usize;
                assert_eq!(
                    request,
                    params(PATH, offset, PIECE.min(data.len() - offset), sha)
                );
                assert_eq!((offset - PAGE as usize) % PIECE, 0);
                active.set(active.get() + 1);
                peak.set(peak.get().max(active.get()));
                if offset == PAGE as usize {
                    release.notified().await;
                } else {
                    tokio::task::yield_now().await;
                }
                done.borrow_mut().push(offset);
                active.set(active.get() - 1);
                if offset == PAGE as usize + 3 * PIECE {
                    release.notify_one();
                }
                Ok(Reply::Bytes(data[offset..offset + length].to_vec()))
            }
        },
    );
    let new = tokio::time::timeout(Duration::from_secs(5), new)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*new.bytes, data);
    let done = done.into_inner();
    assert_ne!(done[0], PAGE as usize);
    assert_eq!(peak.get(), 4);
    assert_eq!((pages.get(), done.len()), (1, 8));
    println!(
        "8 MiB: {} page requests before, {} page + {} raw requests after",
        legacy_pages.get(),
        pages.get(),
        done.len()
    );
}

#[tokio::test]
async fn an_old_service_is_asked_once_across_reads() {
    let data = vec![b'a'; 2 * PIECE];
    let sha = digest(&data);
    let support = Support::new();
    let probes = Cell::new(0);
    let pages = Cell::new(0);
    for _ in 0..2 {
        let result = read_with_ranges(
            PATH,
            None,
            |request| {
                pages.set(pages.get() + 1);
                ready(page(request, &data, &sha))
            },
            |_| {
                support.ask(async {
                    probes.set(probes.get() + 1);
                    tokio::task::yield_now().await;
                    Err(CallError::Module(ErrorBody::new(
                        "unknown_method",
                        "No such call",
                    )))
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(*result.bytes, data);
    }
    assert_eq!((probes.get(), pages.get()), (1, 128));
}

#[tokio::test]
async fn a_raw_change_between_pieces_restarts_once_without_the_cache_condition() {
    let first = vec![b'a'; 2 * PIECE];
    let second = vec![b'b'; 2 * PIECE];
    let cached = File {
        path: PATH.into(),
        sha256: digest(b"cached"),
        bytes: Arc::new(b"cached".to_vec()),
    };
    let changed = vector("range-refusal-file-changed");
    let (old_sha, new_sha) = (digest(&first), digest(&second));
    for changes_twice in [false, true] {
        let pages = Cell::new(0);
        let result = read_with_ranges(
            PATH,
            Some(cached.clone()),
            |request| {
                let previous = pages.replace(pages.get() + 1);
                assert_eq!(request["offset"], 0);
                if previous == 0 {
                    assert_eq!(request["ifUnchangedSha256"], cached.sha256);
                    ready(page(request, &first, &old_sha))
                } else {
                    assert!(request.get("ifUnchangedSha256").is_none());
                    ready(page(request, &second, &new_sha))
                }
            },
            |request| {
                let offset = request["offset"].as_u64().unwrap() as usize;
                let length = request["length"].as_u64().unwrap() as usize;
                let old = pages.get() == 1;
                assert_eq!(
                    request["sha256"],
                    if old { &old_sha } else { &new_sha }.as_str()
                );
                ready(if offset > PAGE as usize && (old || changes_twice) {
                    Err(refusal(&changed))
                } else {
                    let data = if old { &first } else { &second };
                    Ok(Reply::Bytes(data[offset..offset + length].to_vec()))
                })
            },
        )
        .await;
        assert_eq!(pages.get(), 2);
        if changes_twice {
            assert_eq!(result, Err(Failure::KeptChanging));
        } else {
            assert_eq!(*result.unwrap().bytes, second);
        }
    }
}

#[tokio::test]
async fn a_lost_piece_is_not_published_or_treated_as_an_old_service() {
    let data = vec![1; 2 * PIECE];
    let sha = digest(&data);
    let support = Support::new();
    let result = read_with_ranges(
        PATH,
        None,
        |params| {
            assert_eq!(params["offset"], 0);
            ready(page(params, &data, &sha))
        },
        |params| {
            support.ask(async move {
                if params["offset"] == PAGE {
                    Ok(Reply::Bytes(vec![1; PIECE]))
                } else {
                    Err(CallError::OutcomeUnknown(
                        std::io::Error::other("reply lost").into(),
                    ))
                }
            })
        },
    )
    .await;
    assert!(matches!(result, Err(Failure::Other(_))));
    assert!(matches!(*support.0.lock().await, Offer::Supported));
}

#[tokio::test]
async fn raw_bytes_still_need_the_whole_digest_and_preview_limit() {
    let data = vec![1; PAGE as usize + 3];
    let sha = digest(&data);
    for unframed in [false, true] {
        let pages = Cell::new(0);
        let wrong = read_with_ranges(
            PATH,
            None,
            |params| {
                pages.set(pages.get() + 1);
                ready(page(params, &data, &sha))
            },
            |_| {
                ready(Ok(if unframed {
                    Reply::Unframed
                } else {
                    Reply::Bytes(vec![2; 3])
                }))
            },
        )
        .await;
        assert_eq!(wrong, Err(Failure::KeptChanging));
        assert_eq!(pages.get(), 2);
    }
    let size = 8 * PIECE + 1;
    let over = read_with_ranges(
        PATH,
        None,
        |_| {
            ready(Ok(json!({"result": {"size": size, "sha256": sha}})
                .to_string()
                .into_bytes()))
        },
        |_| async { panic!("a preview over the limit must not ask for raw bytes") },
    )
    .await;
    assert_eq!(over, Err(Failure::TooLarge(Some(size as u64))));
}
