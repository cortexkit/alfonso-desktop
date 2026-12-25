//! Agent Coordination's checked Dismiss samples (`ask-dismiss-checked-v1`):
//! the request the app builds for each, and every reply read the way the app
//! reads a live one.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::*;

const FOLDER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/ask-dismiss-checked-v1"
);

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FOLDER}/{name}")).unwrap()
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The set is its producer's bytes: `SHA256SUMS` lists every JSON sample,
/// each matches, and the manifest is the one the provenance note names.
#[test]
fn the_pinned_samples_are_the_producers_bytes() {
    let sums = String::from_utf8(bytes("SHA256SUMS")).unwrap();
    let mut listed = BTreeSet::new();
    for line in sums.lines() {
        let (sum, name) = line.split_once("  ").expect("'<sum>  <name>'");
        assert_eq!(hex::encode(Sha256::digest(bytes(name))), sum, "{name}");
        listed.insert(name.to_owned());
    }
    let held: BTreeSet<_> = std::fs::read_dir(FOLDER)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "README.md" | "PROVENANCE.md"))
        .collect();
    assert_eq!(held, listed);
    assert_eq!(listed.len(), 10);
    assert_eq!(
        hex::encode(Sha256::digest(bytes("SHA256SUMS"))),
        "34bc85e79d1240ff7e2ff953be8d8782295bf4749109777841be670b94b22cac",
        "the SHA256SUMS PROVENANCE.md names"
    );
}

/// Each Dismiss the samples record goes as the app builds it: the checked
/// operation with the revision shown. The app sends no note with a Dismiss,
/// so the samples' `resolution` is the one member it leaves out.
#[test]
fn a_dismiss_names_the_revision_shown_on_the_checked_operation() {
    for (name, revision) in [
        ("dismiss-never-edited-at-1.json", 1),
        ("dismiss-revised-at-2.json", 2),
        ("dismiss-stale-refused.json", 1),
    ] {
        let exchange = sample(name);
        let request = &exchange["request"];
        assert_eq!(
            request["method"],
            Op::CoreAskDismissChecked.name(),
            "{name}"
        );
        let mut sent = request["params"].clone();
        assert!(sent["resolution"].is_string(), "{name}");
        sent.as_object_mut().unwrap().remove("resolution");
        let id = sent["requestID"].as_str().unwrap();
        let at = sent["at"].as_i64().unwrap();
        assert_eq!(checked_dismiss_params(id, revision, at), sent, "{name}");
    }
}

/// A Dismiss taken at the revision shown is taken, and the question it
/// carries back reads as dismissed with the note the sample gave.
#[test]
fn a_dismiss_at_the_current_revision_is_taken() {
    for (name, note) in [
        ("dismiss-never-edited-at-1.json", "Ran it by hand."),
        ("dismiss-revised-at-2.json", "Not needed."),
    ] {
        let exchange = sample(name);
        let reply = body(&exchange["reply"]);
        assert_eq!(
            send_outcome(Op::CoreAskDismissChecked, Ok(reply)),
            Ok(None),
            "{name}"
        );
        let question = serde_json::json!({"result": exchange["reply"]["result"]["request"]});
        let (_, closing) = closed(&body(&question)).unwrap().expect("a question");
        assert_eq!(
            closing,
            Closing::Dismissed {
                at: 2000,
                note: Some(note.into())
            },
            "{name}"
        );
    }
}

/// A stale revision is refused as revised: the question stays open, and
/// the one it carries back is at revision 2, as the read after it says.
#[test]
fn a_stale_dismiss_is_refused_as_revised_and_the_question_stays_open() {
    let exchange = sample("dismiss-stale-refused.json");
    let refused = send_outcome(Op::CoreAskDismissChecked, Ok(body(&exchange["reply"])))
        .expect_err("a stale Dismiss is refused");
    assert!(refused.revised && refused.answered);
    assert!(!refused.closed && !refused.maybe_sent && !refused.needs_update);
    assert_eq!(
        refused.reason,
        "This question was updated. Please look at it again."
    );
    // An answer refused for the same reason says the same.
    let answer = send_outcome(Op::CoreAskAnswer, Ok(body(&exchange["reply"]))).unwrap_err();
    assert!(answer.revised);
    assert_eq!(answer.reason, refused.reason);
    let current = row(exchange["reply"]["result"]["request"].clone()).unwrap();
    assert_eq!(current.revision, 2);
    assert!(!current.settled);
    let read = sample("read-after-stale.json");
    assert_eq!(read["request"]["method"], Op::CoreAskGet.name());
    let after = row(read["reply"]["result"].clone()).unwrap();
    assert_eq!(after.revision, 2);
    assert_eq!(after.ask.q, current.ask.q);
    assert!(closed(&body(&read["reply"])).is_err(), "it closed");
}

/// A question never edited has no `revision` member, in the list and in a
/// read, and is at revision 1.
#[test]
fn a_question_never_edited_is_at_revision_one() {
    let list = sample("never-edited-list.json");
    let rows = &list["reply"]["result"];
    assert!(rows[0].get("revision").is_none());
    let (listed, unreadable) = pending(&body(&list["reply"])).unwrap();
    assert!(unreadable.is_empty());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].revision, 1);
    let read = sample("never-edited-read.json");
    assert!(read["reply"]["result"].get("revision").is_none());
    let question = row(read["reply"]["result"].clone()).unwrap();
    assert_eq!(question.revision, 1);
    assert_eq!(question.ask.id, listed[0].ask.id);
}

/// A Dismiss without a usable revision is refused as an invalid request:
/// nothing was dismissed, the question stays open, and nothing reads it as
/// an older computer.
#[test]
fn a_dismiss_without_a_usable_revision_is_refused() {
    for name in [
        "refused-missing.json",
        "refused-null.json",
        "refused-zero.json",
    ] {
        let exchange = sample(name);
        assert_eq!(
            exchange["request"]["method"],
            Op::CoreAskDismissChecked.name()
        );
        let error = serde_json::from_value(exchange["reply"].clone()).unwrap();
        let refused = send_outcome(Op::CoreAskDismissChecked, Err(CallError::Module(error)))
            .expect_err("refused");
        assert!(
            !refused.closed && !refused.revised && !refused.needs_update,
            "{name}"
        );
        assert!(refused.answered && !refused.maybe_sent, "{name}");
    }
}

/// The ordinary answer beside them names the revision it answers and its
/// photos in order, as the app builds it.
#[test]
fn an_answer_with_photos_names_its_revision() {
    let exchange = sample("answer-two-photos-expected-revision.json");
    let params = &exchange["request"]["params"];
    let photos =
        [("<photo-1>", "first.png"), ("<photo-2>", "second.jpg")].map(|(id, name)| PhotoUpload {
            attachment_id: id.into(),
            filename: name.into(),
        });
    let built = with_photos(
        checked_answer_params("ask-photos", "Here are the photos.", 1, 2000),
        &photos,
    );
    assert_eq!(&built, params);
    assert_eq!(
        send_outcome(Op::CoreAskAnswer, Ok(body(&exchange["reply"]))),
        Ok(None)
    );
}

/// A computer whose Agent Coordination predates the checked Dismiss refuses
/// it as unknown: the refusal says it needs an update and that the question
/// stays open, and nothing in it asks for another try.
#[test]
fn an_older_computer_refuses_the_checked_dismiss_as_needing_an_update() {
    for code in ["unknown_method", "method_not_found"] {
        let error = serde_json::from_value(serde_json::json!({
            "code": code, "message": "unknown method ask.resolve_user_ask_checked"
        }))
        .unwrap();
        let refused = send_outcome(Op::CoreAskDismissChecked, Err(CallError::Module(error)))
            .expect_err("refused");
        assert!(refused.needs_update, "{code}");
        assert!(refused.answered && !refused.maybe_sent && !refused.closed);
        assert_eq!(
            refused.reason,
            "This computer needs an update before it can dismiss this question safely. The \
             question stays open."
        );
    }
    assert_eq!(
        dismiss_needs_update(Some("Shed")),
        "Shed needs an update before it can dismiss this question safely. The question stays \
         open."
    );
    // Only the checked Dismiss reads an unknown method this way.
    let error = serde_json::from_value(serde_json::json!({
        "code": "unknown_method", "message": "unknown method"
    }))
    .unwrap();
    let other = send_outcome(Op::CoreAskAnswer, Err(CallError::Module(error))).unwrap_err();
    assert!(!other.needs_update);
}
