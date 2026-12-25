use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Op;
use super::notes::{Item, Last, Notes};
use super::reviews::{MarkState, NotSent, Subject, round_refusal, sent};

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

/// A sample's bare reply as it arrives on the wire, in `{"result": …}`.
fn body(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": reply })).unwrap()
}

fn subject() -> Subject {
    Subject::File {
        path: "<project-root>/plan.md".into(),
        sha256: "b".repeat(64),
        agent: "<head-agent-id>".into(),
    }
}

fn kind(word: &str) -> super::reviews::Kind {
    use super::reviews::Kind;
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

/// The sample's request, with each new note named by the draft that wrote
/// it: Prefrontal's recording named its notes by its own client ids.
fn recorded(params: &Value, drafts: &[String]) -> Value {
    let mut params = params.clone();
    for (note, id) in params
        .get_mut("notes")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .zip(drafts)
    {
        note["clientNoteId"] = Value::String(id.clone());
    }
    params
}

fn refusal(name: &str) -> NotSent {
    let error = CallError::Module(serde_json::from_value(sample(name)["error"].clone()).unwrap());
    round_refusal(Op::CoreReviewRound, &error)
}

#[test]
fn every_round_shape_is_sent_as_prefrontal_recorded_it() {
    for name in [
        "notes-only",
        "replies-only",
        "states-only",
        "replies-and-states",
        "mixed",
        "refused-reply",
    ] {
        let request = &sample(name)["request"];
        assert_eq!(request["method"], Op::CoreReviewRound.name(), "{name}");
        let params = &request["params"];
        let (mut notes, drafts) = written(params);
        let send_id = params["sendId"].as_str().unwrap();
        let round = notes.round_to_send(Some(REVIEW), send_id).unwrap();
        assert_eq!(round.op(), Op::CoreReviewRound, "{name}");
        assert_eq!(round.params, recorded(params, &drafts), "{name}");
        assert_eq!(round.carries, drafts, "{name}");
        assert_eq!(
            round.replies.len(),
            items(params, "replies").count(),
            "{name}"
        );
        let marked: Vec<&str> = items(params, "states")
            .map(|mark| mark["note"].as_str().unwrap())
            .collect();
        assert_eq!(round.marks, marked, "{name}: marks go in the order made");
    }
}

#[test]
fn every_answer_decodes_with_its_receipts_and_the_review_as_it_stands() {
    let answer = |name: &str| sent(&body(&sample(name)["reply"])).unwrap();
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    let notes = answer("notes-only");
    assert_eq!(notes.review, REVIEW);
    assert_eq!(notes.notes["c2"], "n2");
    assert_eq!(notes.round, Some(2));
    assert!(notes.replies.is_empty() && notes.states.is_empty());

    let replies = answer("replies-only");
    assert_eq!(replies.replies, pairs(&[("n1", "r1")]));
    assert_eq!(replies.round, None, "a reply alone opens no round");

    let states = answer("states-only");
    assert_eq!(states.states, pairs(&[("n2", "done")]));
    assert_eq!(states.round, None);

    let both = answer("replies-and-states");
    assert_eq!(both.replies, pairs(&[("n2", "r2")]));
    assert_eq!(both.states, pairs(&[("n2", "open")]));

    let mixed = answer("mixed");
    assert_eq!(mixed.notes["c3"], "n3");
    assert_eq!(mixed.replies, pairs(&[("n1", "r3")]));
    assert_eq!(mixed.states, pairs(&[("n1", "done"), ("n2", "wont_fix")]));
    assert_eq!(mixed.round, Some(3));
    assert!(!mixed.replayed);
    let detail = mixed.detail.as_deref().expect("the review after the send");
    let order: Vec<(&str, &str)> = detail
        .notes
        .iter()
        .map(|note| (note.id.as_str(), note.state.as_str()))
        .collect();
    assert_eq!(
        order,
        [("n1", "done"), ("n2", "wont_fix"), ("n3", "open")],
        "the notes keep Prefrontal's order"
    );
    assert_eq!(detail.notes[0].replies.len(), 2);

    let repeat = answer("repeat");
    assert!(repeat.replayed, "the same send id is answered as sent");
    assert_eq!(
        (repeat.notes, repeat.replies, repeat.states, repeat.round),
        (mixed.notes, mixed.replies, mixed.states, mixed.round),
        "with the first send's receipts"
    );
}

#[test]
fn a_refused_item_is_named_and_nothing_of_the_round_is_lost() {
    // A reply to a note that is gone, at index 0 of the replies.
    let NotSent::RefusedItem {
        part, index, code, ..
    } = refusal("refused-reply")
    else {
        panic!("the refusal names its item");
    };
    assert_eq!(
        (part.as_str(), index, code.as_str()),
        ("replies", 0, "note_not_found")
    );

    let (mut notes, _) = written(&sample("refused-reply")["request"]["params"]);
    let before = notes.clone();
    let round = notes.round_to_send(Some(REVIEW), "refused-reply").unwrap();
    notes.sent(Err(refusal("refused-reply")), 5);
    let reply = round.replies[0].clone();
    assert_eq!(
        notes.last,
        Some(Last::RefusedItem(Item::Removed(reply.clone())))
    );
    assert!(notes.round.is_none(), "the rest of the round stays unsent");
    assert_eq!(
        (&notes.drafts, &notes.replies, &notes.marks),
        (&before.drafts, &before.replies, &before.marks),
        "every draft is kept"
    );
    // Deleting the reply clears its refusal, and the next send is a new one.
    assert!(notes.remove_reply(&reply));
    assert_eq!(notes.last, None);
    let next = notes.round_to_send(Some(REVIEW), "later").unwrap();
    assert_eq!(next.params["sendId"], "later");
    assert!(next.params.get("replies").is_none());

    // A state Prefrontal won't take, at index 1 of the states: the mark on
    // the second note marked.
    let (mut notes, _) = written(&sample("mixed")["request"]["params"]);
    notes.round_to_send(Some(REVIEW), "refused-state").unwrap();
    notes.sent(Err(refusal("refused-state")), 5);
    assert_eq!(notes.last, Some(Last::RefusedItem(Item::Mark("n2".into()))));
    assert_eq!(notes.marks.len(), 2);
    assert!(
        notes.unmark(REVIEW, "n2"),
        "Undo takes the refused mark back"
    );
    assert_eq!(notes.last, None);
}

#[test]
fn other_item_refusals_read_as_any_refusal() {
    let (mut notes, _) = written(&sample("mixed")["request"]["params"]);
    for (part, code) in [("notes", "too_large"), ("replies", "too_large")] {
        notes.round_to_send(Some(REVIEW), "send").unwrap();
        notes.sent(
            Err(NotSent::RefusedItem {
                part: part.into(),
                index: 0,
                code: code.into(),
                reason: "Too long.".into(),
            }),
            5,
        );
        assert_eq!(
            notes.last,
            Some(Last::Refused("Too long.".into())),
            "{part}"
        );
    }
}

#[test]
fn a_round_keeps_its_send_id_until_it_settles() {
    let (mut notes, drafts) = written(&sample("mixed")["request"]["params"]);
    let first = notes.round_to_send(Some(REVIEW), "mixed").unwrap();
    notes.sent(Err(NotSent::Unknown("timed out".into())), 5);
    // What may have landed can't change: not the note, the reply or a mark.
    let reply = first.replies[0].clone();
    assert!(!notes.edit(&drafts[0], Some("Changed".into()), None));
    assert!(!notes.edit_reply(&reply, "Changed"));
    assert!(!notes.remove_reply(&reply));
    assert!(!notes.unmark(REVIEW, "n1"));
    assert!(!notes.mark(REVIEW, "n1", MarkState::WontFix, Some("No".into())));
    assert_eq!(notes.round_to_send(Some(REVIEW), "later"), Some(first));
    notes.sent(Ok(sent(&body(&sample("repeat")["reply"])).unwrap()), 7);
    assert!(notes.drafts.is_empty() && notes.replies.is_empty() && notes.marks.is_empty());
    assert!(notes.is_empty());
    assert_eq!(
        notes.last,
        Some(Last::Sent {
            notes: 1,
            review: REVIEW.into(),
            replies: 1,
            marks: 2,
            at: Some(7),
        })
    );
}

#[test]
fn a_mark_can_be_taken_back_or_changed_before_the_send() {
    let mut notes = Notes::new(subject());
    assert!(notes.mark(REVIEW, "n2", MarkState::WontFix, Some("Not now.".into())));
    assert!(notes.mark(REVIEW, "n2", MarkState::Done, None));
    assert_eq!(notes.marks.len(), 1, "one mark per note");
    assert_eq!(notes.mark_on(REVIEW, "n2").unwrap().reason, None);
    assert!(notes.unmark(REVIEW, "n2"));
    assert!(notes.is_empty(), "Undo leaves nothing to send");
    assert_eq!(notes.round_to_send(Some(REVIEW), "send"), None);
    // Replies and marks go to the review they were written on. One on
    // another review waits beside them for a round of its own.
    assert!(notes.reply(REVIEW, "n1", "  Why?  ", 1).is_some());
    assert_eq!(notes.replies[0].text, "Why?");
    assert!(notes.reply("<other-review>", "n9", "Hm", 1).is_some());
    assert!(notes.mark("<other-review>", "n9", MarkState::Done, None));
    let round = notes.round_to_send(Some(REVIEW), "send").unwrap();
    assert_eq!((round.replies.len(), round.marks.len()), (1, 0));
    assert!(
        notes.reply(REVIEW, "n1", "   ", 1).is_none(),
        "an empty reply"
    );
}
