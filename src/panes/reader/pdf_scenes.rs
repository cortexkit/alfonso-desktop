//! Sample pictures of a PDF in the Artifacts reader: one standing alone
//! under the reader's heading, the same under a long name, and a review's
//! notes under the stored copy of the PDF they are on. The scripted renderer
//! draws the pages (`crate::panes::pdf::transport`); no program runs.

use std::sync::Arc;

use alfonso_core::wire::artifacts::{Address, Content};
use alfonso_core::wire::reviews::{Document, Round, Snapshot, Subject};

use crate::panes::document::pdf_scenes::{self as samples, State};
use crate::state::App;

/// The stored PDF the reader shows standing alone.
pub(crate) const ARTIFACT: &str = "art_pdf_walkthrough";
/// Its name in the list and the reader's heading.
pub(crate) const TITLE: &str = "Planting walkthrough.pdf";
/// A name long enough to wrap in the heading beside Open PDF.
pub(crate) const LONG_TITLE: &str = "Planting walkthrough for the north and south beds, with the watering rota, the seed order and every bed's soil test from this spring.pdf";
/// The sample review, whose stored copy the review scene makes a PDF.
pub(crate) const REVIEW: &str = "rv_documents_newer";
/// The stored copy of the PDF the review's rounds were made on.
pub(crate) const COPY: &str = "<snapshot-pdf>";
/// The reviewed file's path.
pub(crate) const PATH: &str = "docs/planting-walkthrough.pdf";
/// The review's name in the list and the reader's heading: the reviewed
/// file's.
const REVIEW_TITLE: &str = "planting-walkthrough.pdf";
/// The samples' bytes. The scripted renderer reads none of them.
const BYTES: &[u8] = b"%PDF-1.7 the bytes of the sample walkthrough";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("reader-pdf", |s| alone(s, TITLE)),
    ("reader-pdf-long-name", |s| alone(s, LONG_TITLE)),
    ("reader-pdf-review", review),
];

/// Holds `BYTES` as the read of the stored file `artifact`, of type `mime`.
pub(crate) fn hold(s: &mut App, artifact: &str, mime: &str) {
    s.data.artifacts.set_content(
        Address::Artifact(artifact.to_owned()).key(),
        Content::Bytes {
            mime: mime.to_owned(),
            bytes: Arc::new(BYTES.to_vec()),
            sealed: true,
            at: std::time::Instant::now(),
        },
    );
}

/// A row of the Artifacts list for the stored file `artifact`, named
/// `title`, of type `mime`.
pub(crate) fn record(artifact: &str, title: &str, mime: &str) -> serde_json::Value {
    serde_json::json!({
        "artifact_id": artifact, "title": title, "mime": mime,
        "byte_count": BYTES.len(), "sealed": true, "kind": "file",
        "created_at": 1_800_000_000_000_i64,
    })
}

/// The Artifacts place with the reader on a stored PDF named `title`.
fn alone(s: &mut App, title: &str) {
    s.pdf.install(samples::renderer(State::Page));
    let key = crate::place_pages(s, vec![record(ARTIFACT, title, "application/pdf")]);
    hold(s, ARTIFACT, "application/pdf");
    s.windows.scene_mut().panes.artifacts.pick(&key, ARTIFACT);
    s.show_view_keyed("Artifacts");
}

/// The Artifacts place with the reader on the sample review, made a review
/// of a PDF: one round, on a stored copy of the PDF, with the sample's
/// notes on it.
pub(crate) fn review(s: &mut App) {
    s.pdf.install(samples::renderer(State::Page));
    crate::reader_scene(s, REVIEW);
    hold(s, COPY, "application/pdf");
    let key = crate::panes::artifacts::place_key(s, crate::state::SCENE);
    if let Some(row) = s
        .data
        .artifacts
        .by_agent
        .get_mut(&key)
        .and_then(|listing| listing.rows.iter_mut().find(|row| row.id == REVIEW))
    {
        std::sync::Arc::make_mut(row).title = REVIEW_TITLE.into();
    }
    let agent = s
        .model
        .agents
        .first()
        .map(|agent| agent.id.clone())
        .unwrap_or_default();
    let detail = s
        .data
        .reviews
        .by_id
        .get_mut(REVIEW)
        .and_then(|held| held.detail.as_mut())
        .expect("the sample review's read");
    detail.document = Document::File { path: PATH.into() };
    detail.subject = Some(Subject::File {
        path: PATH.into(),
        sha256: "b".repeat(64),
        agent,
    });
    detail.rounds = vec![Round {
        number: 1,
        version: Some("b".repeat(64)),
        snapshot: Snapshot::Stored {
            artifact: COPY.into(),
            size: BYTES.len() as u64,
        },
    }];
    for note in &mut detail.notes {
        note.round = 1;
    }
}
