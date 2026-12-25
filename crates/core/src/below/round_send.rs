//! Tests of `crate::wire` that need a page: its words, rows or controls.

use crate::drafts::Drafts;
use crate::drafts::Saved;
use crate::drafts::notes_key;
use crate::wire::notes::Last;
use crate::wire::notes::Notes;
use crate::wire::reviews::MarkState;
use crate::wire::reviews::Subject;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;

const REVIEW: &str = "<review-id>";

fn sample(name: &str) -> Value {
    let text = match name {
        "notes-only" => fixture!("reviews-round-send-v1/notes-only.json"),
        "replies-only" => fixture!("reviews-round-send-v1/replies-only.json"),
        "states-only" => fixture!("reviews-round-send-v1/states-only.json"),
        "replies-and-states" => fixture!("reviews-round-send-v1/replies-and-states.json"),
        "mixed" => fixture!("reviews-round-send-v1/mixed.json"),
        "repeat" => fixture!("reviews-round-send-v1/repeat.json"),
        "refused-reply" => fixture!("reviews-round-send-v1/refused-reply.json"),
        "refused-state" => fixture!("reviews-round-send-v1/refused-state.json"),
        other => panic!("no sample {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn subject() -> Subject {
    Subject::File {
        path: "<project-root>/plan.md".into(),
        sha256: "b".repeat(64),
        agent: "<head-agent-id>".into(),
    }
}

fn kind(word: &str) -> crate::wire::reviews::Kind {
    use crate::wire::reviews::Kind;
    match word {
        "comment" => Kind::Comment,
        "question" => Kind::Question,
        _ => Kind::Change,
    }
}

fn state(word: &str) -> MarkState {
    match word {
        "done" => MarkState::Done,
        "wont_fix" => MarkState::WontFix,
        _ => MarkState::Open,
    }
}

fn items<'a>(params: &'a Value, part: &str) -> impl Iterator<Item = &'a Value> {
    params[part].as_array().into_iter().flatten()
}

/// The person's drafts as the sample's request has them, written through
/// the same calls the panes make: each new note, each reply, each mark.
fn written(params: &Value) -> (Notes, Vec<String>) {
    let mut notes = Notes::new(subject());
    let mut drafts = Vec::new();
    for note in items(params, "notes") {
        let id = notes.add(kind(note["kind"].as_str().unwrap()), None);
        assert!(notes.edit(&id, note["text"].as_str().map(str::to_string), None));
        drafts.push(id);
    }
    for reply in items(params, "replies") {
        let (note, text) = (reply["note"].as_str().unwrap(), reply["text"].as_str());
        assert!(notes.reply(REVIEW, note, text.unwrap(), 1).is_some());
    }
    for mark in items(params, "states") {
        let reason = mark["reason"].as_str().map(str::to_string);
        let note = mark["note"].as_str().unwrap();
        assert!(notes.mark(REVIEW, note, state(mark["state"].as_str().unwrap()), reason));
    }
    (notes, drafts)
}

#[test]
fn drafts_and_a_round_on_its_way_survive_a_restart() {
    let (mut notes, _) = written(&sample("mixed")["request"]["params"]);
    let round = notes.round_to_send(Some(REVIEW), "mixed").unwrap();
    let key = notes_key(&subject(), None);
    let file = BTreeMap::from([(key.as_str(), Saved::Notes(Box::new(notes.clone())))]);
    let text = serde_json::to_string_pretty(&file).unwrap();
    let mut back = Drafts::decode(&text).unwrap().notes.remove(&key).unwrap();
    assert_eq!(back, notes);
    assert_eq!(
        back.round_to_send(None, "after-restart"),
        Some(round),
        "the kept round is sent again with its send id"
    );
}

#[test]
fn notes_saved_by_an_older_build_still_load() {
    let older = json!({
        "notes/file:/p/plan.md": {
            "subject": { "File": { "path": "/p/plan.md", "sha256": "a", "agent": "agent_1" } },
            "drafts": [{
                "client_id": "d1", "kind": "Comment", "passage": null,
                "text": "Good overview.", "replacement": null
            }],
            "next": 2,
            "round": {
                "opens": false,
                "params": { "notes": [], "review": "rv_1", "sendId": "s", "version": "a" },
                "carries": ["d1"]
            },
            "last": { "Sent": { "notes": 1, "review": "rv_1" } }
        }
    });
    let text = older.to_string();
    let read = Drafts::decode(&text).unwrap();
    let notes = &read.notes["notes/file/here/agent_1//p/plan.md"];
    assert_eq!(notes.drafts[0].text, "Good overview.");
    assert!(notes.replies.is_empty() && notes.marks.is_empty());
    assert_eq!(notes.round.as_ref().unwrap().carries, ["d1"]);
    assert_eq!(
        notes.last,
        Some(Last::Sent {
            notes: 1,
            review: "rv_1".into(),
            replies: 0,
            marks: 0,
            at: None,
        })
    );
    // Written again, it has the same shape an older build reads.
    let again = serde_json::to_value(Saved::Notes(Box::new(notes.clone()))).unwrap();
    assert_eq!(again, older["notes/file:/p/plan.md"]);
}
