use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::future::ready;

async fn read_fixture(
    address: &Address,
    preview: Option<(&str, Option<&str>)>,
    size: u64,
    mime: &str,
) -> (ReadContent, u64) {
    // Hash and serve the synthetic contents one range at a time.
    let data = vec![b'%'; RANGE as usize];
    let mut sha = Sha256::new();
    for offset in (0..size).step_by(data.len()) {
        sha.update(&data[..RANGE.min(size - offset) as usize]);
    }
    let stat = json!({"result": {
        "artifactId": address.artifact_id(), "mime": mime, "sealed": true,
        "sha256": format!("{:x}", sha.finalize()), "size": size,
    }});
    let mut stats = 0;
    let mut ranges = 0;
    let purpose = preview.map_or(Purpose::Ordinary, |(name, declared)| {
        Purpose::Preview(name, declared)
    });
    let read = read_at_with(address, purpose, |op, params| {
        assert_eq!(params.get("requestID"), address.params().get("requestID"));
        assert_eq!(params.get("artifactId"), address.params().get("artifactId"));
        assert_eq!(params.get("index"), address.params().get("index"));
        ready(Ok(match op {
            Op::CoreArtifactStat => {
                stats += 1;
                serde_json::to_vec(&stat).unwrap()
            }
            Op::CoreArtifactRange => {
                let offset = ranges * 1_048_576;
                let length = 1_048_576.min(size - offset);
                assert_eq!(params["offset"], offset);
                assert_eq!(params["length"], length);
                ranges += 1;
                data[..length as usize].to_vec()
            }
            _ => panic!("unexpected call {op:?}"),
        }))
    })
    .await
    .unwrap();
    assert_eq!(stats, 1);
    (read, ranges)
}

#[tokio::test]
async fn pdf_preview_reads_and_caches_the_reported_ask_size() {
    let address = Address::Attachment {
        ask: "ask_pdf".into(),
        index: 1,
        artifact: "immutable_pdf".into(),
    };
    let size = 10_918_882;
    let (read, ranges) = read_fixture(
        &address,
        Some(("Notes", None)),
        size,
        " Application/PDF ; version=1.7",
    )
    .await;
    assert_eq!(ranges, 11, "the ask's 10,918,882-byte PDF must be read");
    let mut cache = ContentCache::default();
    assert!(cache.remember(&read, None));
    let Content::Bytes { mime, bytes, .. } = read.into_content() else {
        panic!("the preview should have bytes");
    };
    assert_eq!(mime, "application/pdf");
    assert_eq!(bytes.len() as u64, size);
    let Some((
        Content::Bytes {
            bytes: reopened, ..
        },
        _,
    )) = cache.open(address.artifact_id())
    else {
        panic!("the verified PDF must reopen from the cache");
    };
    assert!(Arc::ptr_eq(&bytes, &reopened));
}

#[tokio::test]
async fn pdf_preview_reads_an_earlier_ask_version_at_the_renderer_limit() {
    let address = Address::AskArtifact {
        ask: "ask_pdf".into(),
        artifact: "earlier_pdf".into(),
    };
    let size = 32 * 1024 * 1024;
    let generic = " Application/Octet-Stream ; x=y";
    let preview = Some(("No extension", Some("APPLICATION/PDF; version=1.7")));
    let (read, ranges) = read_fixture(&address, preview, size, generic).await;
    assert_eq!(ranges, 32);
    assert!(read.verified());
    assert!(
        matches!(read.into_content(), Content::Bytes { mime, bytes, .. }
        if mime == "application/octet-stream" && bytes.len() as u64 == size)
    );

    let (read, ranges) = read_fixture(&address, preview, size + 1, generic).await;
    assert_eq!(ranges, 0);
    assert!(
        matches!(read.into_content(), Content::TooLarge { size: actual, limit, preview: true }
        if actual == size + 1 && limit == size)
    );
}

#[tokio::test]
async fn pdf_preview_leaves_other_types_and_background_reads_at_eight_mib() {
    let address = Address::Artifact("artifact".into());
    let limit = 8 * 1024 * 1024;
    let preview = Some(("report.txt", None));
    let (read, ranges) = read_fixture(&address, preview, limit, "text/plain").await;
    assert_eq!(ranges, 8);
    assert!(read.verified());
    for (preview, mime) in [
        (preview, "application/pdf-extra"),
        (Some(("picture.png", None)), "application/pdf"),
        (
            Some(("report.PDF", Some("application/pdf"))),
            "IMAGE/PNG; x=y",
        ),
        (
            Some(("No extension", Some("application/pdf"))),
            "text/plain",
        ),
        (None, "application/pdf"),
    ] {
        let (read, ranges) = read_fixture(&address, preview, limit + 1, mime).await;
        assert_eq!(ranges, 0, "{preview:?}, {mime}");
        assert!(
            matches!(read.into_content(), Content::TooLarge { size, limit: actual, .. }
            if size == limit + 1 && actual == limit)
        );
    }
    let (read, ranges) = read_fixture(
        &address,
        Some(("report.PDF", None)),
        limit + 1,
        "application/octet-stream",
    )
    .await;
    assert_eq!(ranges, 9);
    assert!(read.verified());
}

#[tokio::test]
async fn pdf_preview_rejects_bad_ranges_and_does_not_cache_an_unproved_attachment() {
    let address = Address::Attachment {
        ask: "ask_pdf".into(),
        index: 0,
        artifact: "right".into(),
    };
    let mut cache = ContentCache::default();
    for (id, chunk, failure, ranges_wanted) in [
        (
            Some("other"),
            &b"abc"[..],
            Some("A newer version of this file exists."),
            0,
        ),
        (
            Some("right"),
            &b"abcd"[..],
            Some("The file changed on its way to the app. Try again."),
            1,
        ),
        (
            Some("right"),
            &b"abd"[..],
            Some("The file changed on its way to the app. Try again."),
            1,
        ),
        (None, &b"abc"[..], None, 1),
    ] {
        let mut ranges = 0;
        let read = read_at_with(&address, Purpose::Preview("Notes.pdf", None), |op, _| {
            ready(Ok(match op {
                Op::CoreArtifactStat => serde_json::to_vec(&json!({"result": {
                    "artifactId": id, "mime": "application/pdf", "sealed": true,
                    "sha256": format!("{:x}", Sha256::digest(b"abc")), "size": 3,
                }}))
                .unwrap(),
                Op::CoreArtifactRange => {
                    ranges += 1;
                    chunk.to_vec()
                }
                _ => panic!("unexpected call {op:?}"),
            }))
        })
        .await;
        if let Some(reason) = failure {
            assert_eq!(read.unwrap_err().reason, reason);
        } else {
            let read = read.unwrap();
            assert!(!read.verified());
            assert!(!cache.remember(&read, None));
        }
        assert_eq!(ranges, ranges_wanted);
    }
}

#[test]
fn pdf_preview_can_read_a_file_prefetch_declined() {
    let mut artifacts = Artifacts::default();
    let id = String::from("ahead");
    artifacts.begin_ahead(&id);
    artifacts.showing_content(std::slice::from_ref(&id));
    let now = Instant::now();
    artifacts.set_content(
        id.clone(),
        Content::Failed {
            reason: "An earlier read failed".into(),
            at: now - REREAD,
        },
    );
    artifacts.finish_ahead(
        id.clone(),
        Ok(Content::TooLarge {
            size: 10_918_882,
            limit: MAX_BYTES,
            preview: false,
        }
        .into()),
        ReadSpan {
            sent: now,
            received: now,
        },
    );
    assert!(!artifacts.reading_ahead(&id));
    assert!(
        artifacts.preview_due(&id),
        "the open reader must still get a read"
    );
}

#[test]
fn pdf_preview_can_read_a_review_version_a_comparison_declined() {
    let mut artifacts = Artifacts::default();
    let id = String::from("review-copy");
    artifacts.showing_content(std::slice::from_ref(&id));
    let refused = |preview| Content::TooLarge {
        size: 10_918_882,
        limit: MAX_BYTES,
        preview,
    };
    artifacts.set_content(id.clone(), refused(false));
    assert!(!artifacts.content_due(&id));
    assert!(
        artifacts.preview_due(&id),
        "opening the PDF must still read it"
    );
    artifacts.set_content(id.clone(), refused(true));
    assert!(
        !artifacts.preview_due(&id),
        "a preview refusal must not keep retrying"
    );
}
