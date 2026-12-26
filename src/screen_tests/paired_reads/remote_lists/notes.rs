//! The person's first notes on a document that came with a question of a
//! paired computer: their review is looked for there, and opened there.

use alfonso_core::wire::reviews::{Kind, Subject};

use super::*;
use crate::panes::document::notes::{change_drafts, with_answer};
use crate::state::FIRST;

const WORDS: &str = "Read this first.";

/// Whether `asked` looks for a document's review.
fn looks(asked: &crate::source::reach::fake::Asked) -> bool {
    asked.method == "review.list" && asked.params.get("subject").is_some()
}

/// The samples of what a paired computer answers (`fed-app-reads-v1`) hold no
/// `review.list`. Agent Coordination confirmed on 25 December 2026 that it
/// answers this to another computer's Alfonso, too, with the same reply as at
/// home, which `review-list-v1` records.
#[test]
fn first_notes_on_a_paired_questions_document_go_to_that_computer() {
    let agent = focus_agent();
    let asks = asks_of(&agent, "w-");
    let (mut w, workshop, _) = two_computers(&asks, &asks_of(&agent, "s-"));
    let list = include_str!("../../../../fixtures/review-list-v1/first-page.json");
    let mut list = json_of(list)["reply"].take();
    list["reviews"] = json!([]);
    list["nextCursor"] = Value::Null;
    let created = include_str!("../../../../fixtures/fed-app-reads-v1/review.create.json");
    workshop
        .reply("review.list", bytes(&json!({ "result": list })))
        .reply("review.create", bytes(&fed(created, &agent, "art_plan")));
    // Notes go only while the app has its own client, too.
    let live = w.rt.state.live.as_ref().expect("a connection");
    let _daemon = w.here.serve_all_here(live);
    let ask = ids(&asks)[0].clone();
    w.until("the question that Workshop lists", |rt| {
        rt.state.data.asks.computer_of(&ask) == Some(Some(WORKSHOP))
    });

    let subject = Subject::Artifact {
        artifact: "art_plan".into(),
        ask: ask.clone(),
        sha256: "a".repeat(64),
    };
    let state = &w.rt.state;
    let computer = state.data.reviews_computer(&subject);
    assert_eq!(computer.as_deref(), Some(WORKSHOP));
    let key = state.drafts.notes_key_of(&subject, computer.as_deref());
    let pressed = key.clone();
    w.rt.update(move |s, _| {
        assert!(change_drafts(s, FIRST, &pressed, &subject, |notes| {
            let id = notes.add(Kind::Comment, None);
            notes.edit(&id, Some(WORDS.into()), None)
        }));
        let carries = s.drafts.notes(&pressed).unwrap().waiting();
        with_answer::start(s, FIRST, &pressed, carries);
    });
    w.until("Workshop's receipt for the notes", |rt| {
        rt.state.drafts.notes(&key).is_none()
    });

    let there: Vec<_> = workshop
        .asked()
        .into_iter()
        .filter(|asked| looks(asked) || asked.method == "review.create")
        .collect();
    let methods: Vec<_> = there.iter().map(|asked| asked.method.as_str()).collect();
    assert_eq!(methods, ["review.list", "review.create"]);
    assert_eq!(there[0].params["subject"]["ask"], ask.as_str());
    assert_eq!(there[1].params["notes"][0]["text"], WORDS);
    let here = w.here.asked();
    assert!(
        here.iter()
            .all(|asked| !looks(asked) && asked.method != "review.create"),
        "this computer has neither the question nor its review"
    );
}
