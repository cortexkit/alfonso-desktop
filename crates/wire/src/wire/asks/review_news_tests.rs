//! A question's document with the person's notes on it, as the service
//! recorded it from the first note to the replaced document.

use serde_json::{Value, json};

use super::{Pending, pending, row};
use crate::model::Attached;

/// The recording marks what differs from run to run in angle brackets. Its
/// clock times become numbers here, in the order in which they happened.
fn with_times(value: &mut Value) {
    match value {
        Value::String(words) => {
            let at = match &**words {
                "<revised-at>" => 30,
                "<served-at>" => 40,
                "<notice-at>" => 50,
                "<second-notice-at>" => 60,
                _ => return,
            };
            *value = json!(at);
        }
        Value::Array(all) => all.iter_mut().for_each(with_times),
        Value::Object(members) => members.values_mut().for_each(with_times),
        _ => {}
    }
}

/// The question as the list and as its own read give it.
fn both(file: &str) -> [Pending; 2] {
    let mut file: Value = serde_json::from_str(file).unwrap();
    with_times(&mut file);
    let list = json!({ "result": file["list"]["reply"] }).to_string();
    let (mut listed, unreadable) = pending(list.as_bytes()).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(listed.len(), 1);
    let read = row(file["get"]["reply"].take()).unwrap();
    [listed.remove(0), read]
}

/// The document's version now, and the ones it replaced.
fn versions(asked: &Pending) -> (&str, Vec<&str>) {
    let [file] = &*asked.ask.attachments else {
        panic!("one document");
    };
    let Attached::File {
        artifact, earlier, ..
    } = &file.what
    else {
        panic!("a file");
    };
    let earlier = earlier.iter().map(|version| &*version.artifact);
    (artifact, earlier.collect())
}

#[test]
fn a_documents_notes_are_read_from_the_first_note_to_the_replaced_document() {
    const FIRST: &str = "<original-artifact>";
    const SECOND: &str = "<revised-artifact>";
    let now = (FIRST, vec![]);
    let replaced = (SECOND, vec![FIRST]);
    // When its Fonso answered, which notice was sent last with what it tells
    // of (answers, a changed document), and the document's versions.
    for (file, reviewed, answered_at, notice, document) in [
        (
            fixture!("ask-review-news-v1/before-review.json"),
            false,
            None,
            None,
            &now,
        ),
        (
            fixture!("ask-review-news-v1/open-notes.json"),
            true,
            None,
            None,
            &now,
        ),
        (
            fixture!("ask-review-news-v1/after-replies.json"),
            true,
            Some(40),
            None,
            &now,
        ),
        (
            fixture!("ask-review-news-v1/after-notice.json"),
            true,
            Some(40),
            Some((1, true, false)),
            &now,
        ),
        (
            fixture!("ask-review-news-v1/changed-document.json"),
            true,
            Some(40),
            Some((1, true, false)),
            &replaced,
        ),
        (
            fixture!("ask-review-news-v1/after-changed-notice.json"),
            true,
            Some(40),
            Some((2, false, true)),
            &replaced,
        ),
    ] {
        for asked in both(file) {
            let reviews = &asked.ask.reviews;
            assert_eq!(reviews.len(), usize::from(reviewed));
            for review in reviews {
                assert_eq!(review.artifact.as_deref(), Some(FIRST));
                assert_eq!(review.answered_at, answered_at);
            }
            let told = asked
                .review_notice
                .map(|notice| (notice.seq, notice.answered, notice.changed));
            assert_eq!(told, notice);
            assert_eq!(&versions(&asked), document);
        }
    }
}
