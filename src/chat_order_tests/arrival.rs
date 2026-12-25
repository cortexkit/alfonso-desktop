//! Chat Views' `phone-reader-chat-arrival-v3`: OpenAI Chat replies stored in
//! the order their pieces started streaming, read with the turn facts that
//! name the row ending each turn (`turnEnds`) and say the turn sent no `say`
//! message (`turnSaid`). The replies record no reply method, so those facts
//! alone make the turn's final text its answer. It must show as the answer
//! once, at every chat level and on both page formats, whether the chat
//! opens on the stored page or watched the reply arrive first.

use super::{Activity, Item, Level, Reading, Update, Value, entry_label, page};
use crate::chat::rows::What;
use alfonso_core::wire::transcript::{Page, TurnEnd};

const ANSWER: &str = "answer Answer text.";
const ASIDE: &str = "aside Answer text.";
const THINKING: &str = "thinking Consider the task.";

/// Each case with what it shows at the Work and Everything levels, the
/// person's question aside. Conversation and Activity show the answer
/// alone. The first step's text is followed by a call, so it is an aside;
/// the text of the row that ends the turn is the answer.
const CASES: [(&str, &[&str], &[&str]); 5] = [
    (
        "text-first",
        &["stretch", ASIDE, THINKING, ANSWER],
        &[ASIDE, THINKING, "call", ANSWER],
    ),
    (
        "reasoning-first",
        &["stretch", THINKING, ASIDE, ANSWER],
        &[THINKING, ASIDE, "call", ANSWER],
    ),
    ("call-only", &[ANSWER], &["call", ANSWER]),
    (
        "call-before-text",
        &[ASIDE, ANSWER],
        &[ASIDE, "call", ANSWER],
    ),
    (
        "final-text-first",
        &[ANSWER, "stretch", THINKING],
        &[ANSWER, THINKING],
    ),
];

fn sample(set: &str, name: &str) -> Vec<u8> {
    let path = format!(
        "{}/fixtures/phone-reader-chat-arrival-{set}/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The watch notices a case recorded, in order.
fn notices(case: &str) -> Vec<Vec<u8>> {
    let folder = format!(
        "{}/fixtures/phone-reader-chat-arrival-v3",
        env!("CARGO_MANIFEST_DIR")
    );
    (2..10)
        .map(|n| format!("{case}-0{n}-watch-notice.json"))
        .take_while(|name| std::path::Path::new(&folder).join(name).exists())
        .map(|name| sample("v3", &name))
        .collect()
}

/// What the pane draws, row by row, telling an answer from an aside, the
/// person's words aside.
fn shown(reading: &Reading) -> Vec<String> {
    let mut out = Vec::new();
    for row in reading.pane().drawn_rows() {
        let item = match &row.what {
            What::Item(item) => &**item,
            What::Entry(entry) => {
                out.push(entry_label(entry));
                continue;
            }
            What::Line { .. } => {
                out.push("stretch".into());
                continue;
            }
            What::Now(_) | What::End => continue,
        };
        match item {
            Item::Said(said) | Item::Reply(said) => out.push(format!("answer {}", said.markdown)),
            Item::Commentary { text, .. } => out.push(format!("aside {text}")),
            Item::User(_) | Item::Line(_) => {}
            other => out.push(format!("{other:?}").chars().take(20).collect()),
        }
    }
    out
}

/// The ids and words of every answer the chat holds, whatever its level
/// draws.
fn answers(reading: &Reading) -> Vec<(String, String)> {
    reading.app.chats[&reading.agent]
        .projected()
        .0
        .iter()
        .filter_map(|item| match item {
            Item::Said(said) | Item::Reply(said) => Some((said.id.clone(), said.markdown.clone())),
            _ => None,
        })
        .collect()
}

/// A chat at `level` that read `stored` after watching `watched`, at rest
/// with its run over.
fn read(level: Level, watched: &[Vec<u8>], stored: &Page) -> Reading {
    let mut reading = Reading::new();
    reading
        .app
        .set_chat_level(crate::state::FIRST, 2, Some(level));
    reading.watch(watched);
    reading.update(Update::Page(stored.clone()));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    reading
}

#[test]
fn every_arrival_order_shows_the_final_text_as_the_answer_at_every_level() {
    for (case, work, everything) in CASES {
        let body: Value =
            serde_json::from_slice(&sample("v3", &format!("{case}-page-ordered.json"))).unwrap();
        let [end] = body["result"]["turnEnds"].as_array().unwrap().as_slice() else {
            panic!("{case}: one turn")
        };
        let end = end.as_str().unwrap();
        assert_eq!(
            body["result"]["turnSaid"],
            serde_json::json!({ (end): false }),
            "{case}"
        );
        for suffix in ["page", "page-ordered"] {
            let request: Value =
                serde_json::from_slice(&sample("v3", &format!("{case}-{suffix}.request.json")))
                    .unwrap();
            assert_eq!(request["params"]["harness"], "broca", "{case}");
            assert_eq!(request["params"]["acceptTurnEnds"], true, "{case}");
            assert_eq!(request["params"]["acceptTurnSaid"], true, "{case}");
            let stored = page(&sample("v3", &format!("{case}-{suffix}.json"))).unwrap();
            assert!(
                stored.unreadable.is_empty(),
                "{case}: {:?}",
                stored.unreadable
            );
            for level in Level::ALL {
                let expected = match level {
                    Level::Conversation | Level::Activity => &[ANSWER][..],
                    Level::Work => work,
                    Level::Everything => everything,
                };
                for watched in [Vec::new(), notices(case)] {
                    let at = format!("{case} {suffix} {level:?} watched={}", !watched.is_empty());
                    let reading = read(level, &watched, &stored);
                    let chat = reading.app.data.transcripts.of(&reading.key).unwrap();
                    assert_eq!(chat.turn_said(end), Some(false), "{at}");
                    assert_eq!(chat.turn_end(end), TurnEnd::Ended, "{at}");
                    assert_eq!(shown(&reading), expected, "{at}");
                    // One answer, from the row that ends the turn.
                    let [(id, words)] = answers(&reading)
                        .try_into()
                        .unwrap_or_else(|all| panic!("{at}: expected one answer, held {all:?}"));
                    assert!(id.starts_with(&format!("{end}:")), "{at}: {id}");
                    assert_eq!(words, "Answer text.", "{at}");
                }
            }
        }
    }
}

/// v2's pages hold the same rows without the turn facts. Without them the
/// recorded replies have no answer: the facts are what decide it.
#[test]
fn without_the_turn_facts_the_same_rows_have_no_answer() {
    for (case, ..) in CASES {
        let name = format!("{case}-page-ordered.json");
        let with = page(&sample("v3", &name)).unwrap();
        let without = page(&sample("v2", &name)).unwrap();
        assert_eq!(with.messages, without.messages, "{case}");
        for level in Level::ALL {
            let reading = read(level, &[], &without);
            assert!(answers(&reading).is_empty(), "{case} {level:?}");
            let reading = read(level, &[], &with);
            assert_eq!(answers(&reading).len(), 1, "{case} {level:?}");
        }
    }
}
