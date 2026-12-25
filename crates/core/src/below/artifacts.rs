//! Tests of `crate::wire::artifacts` that need a page: its words, rows or controls.

use crate::wire::artifacts::*;
use serde_json::Value;

fn vector(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A vector's reply as the daemon delivers it: the artifact vectors keep
/// the encoded wire body as a string, and a bare reply is wrapped in
/// `{"result": ...}`.
fn wire_body(vector: &Value) -> Vec<u8> {
    match &vector["reply"] {
        Value::String(text) => text.as_bytes().to_vec(),
        bare => serde_json::to_vec(&serde_json::json!({ "result": bare })).unwrap(),
    }
}

#[test]
fn a_standalone_attachment_review_opens_as_markdown() {
    use crate::panes::reader::{self, ReviewDocument, Shown};
    use crate::wire::reviews;

    let mut list = vector(fixture!("reviews-v1/list-by-artifact-ask.json"));
    let item = &mut list["reply"]["reviews"][0];
    // The vector masks timestamps. Use a title with no extension to
    // make sure the type comes from the subject, not the name.
    item["updatedAtMs"] = 100.into();
    item["title"] = "Design notes".into();
    let (page, unreadable) = decode_review_list(&wire_body(&list)).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(
        page.reviews[0].subject,
        Subject::Artifact {
            artifact: "<artifact-1>".into(),
            mime: Some("text/markdown".into()),
            byte_count: Some(47628),
        }
    );
    let rows = rows(Vec::new(), page.reviews, &[]);
    let row = &rows[0];
    assert!(row.artifact.is_none());
    let detail = vector(fixture!("reviews-v1/artifact-get.json"));
    let mut held = reviews::Reviews::default();
    held.apply_read(row.id.clone(), reviews::decode_detail(&wire_body(&detail)));
    let view = reader::review(
        row,
        held.by_id.get(&row.id),
        &Default::default(),
        &Default::default(),
        Default::default(),
        100,
        crate::clock::Zone::Utc,
    )
    .unwrap();
    let ReviewDocument::Stored {
        artifact,
        kind,
        title,
    } = view.document
    else {
        panic!("the review should open its stored copy");
    };
    assert_eq!(artifact, "<artifact-1>");
    assert_eq!(
        reader::content::<()>(kind, &title, "text/markdown", b"# Design notes", |_| None),
        Shown::Markdown("# Design notes")
    );
}
