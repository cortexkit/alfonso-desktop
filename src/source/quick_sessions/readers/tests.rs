//! Which of the marks a chat's follow brings count as a turn that ended.

use alfonso_core::wire::residence::Activity;
use alfonso_core::wire::transcript::{Key, Transcripts, Update, page};
use serde_json::json;

use super::turns::Turns;

/// A chat and what its follow has said of its turns.
struct Follow {
    all: Transcripts,
    turns: Turns,
    claim: u64,
    /// When the next update comes, in milliseconds.
    now: i64,
}

fn key() -> Key {
    ("opencode2".into(), "chat".into())
}

/// Messages `from` to `through` as a page has them, with the ends it gives.
fn rows(from: u64, through: u64, ends: &[&str]) -> alfonso_core::wire::transcript::Page {
    let messages: Vec<_> = (from..=through)
        .map(|at| {
            json!({
                "messageId": format!("m{at}"), "ordinal": at,
                "role": if at % 2 == 1 { "user" } else { "assistant" },
                "parts": [{"type": "text", "text": "Words."}],
            })
        })
        .collect();
    let body = json!({"result": {
        "messages": messages, "version": "v1", "turnEnds": ends,
        "nextBeforeOrdinal": from,
    }});
    page(&serde_json::to_vec(&body).unwrap()).unwrap()
}

impl Follow {
    fn new() -> Self {
        let mut all = Transcripts::default();
        all.acquire(&key(), false);
        Self {
            all,
            turns: Turns::default(),
            claim: 1,
            now: 0,
        }
    }

    /// The follow brings `update`, and the look after it says whether a turn
    /// ended.
    fn takes(&mut self, update: Update) -> bool {
        let held = self.all.of(&key());
        self.turns.arriving(self.claim, &update, self.now, held);
        self.all.apply_update_at(&key(), 0, update, self.now);
        let now = std::time::Instant::now();
        while let Some(asked) = self.all.begin_wakes(&key(), now) {
            self.all
                .apply_wakes(&key(), &asked, Ok(Default::default()), now);
        }
        self.looks()
    }

    fn looks(&mut self) -> bool {
        self.turns
            .ended_since(self.claim, self.all.of(&key()).unwrap())
    }

    /// The reader marks message `id` as its turn's end.
    fn marks(&mut self, id: &str) -> bool {
        let update = self
            .all
            .of(&key())
            .unwrap()
            .report_for_probe(id, None, true);
        self.takes(update)
    }

    /// The first read of the chat, with `ends` marked.
    fn reads(&mut self, through: u64, ends: &[&str]) {
        assert!(!self.takes(Update::Page(rows(1, through, ends))));
        assert!(!self.takes(Update::Held(None)));
    }
}

#[test]
fn a_message_held_and_then_marked_is_one_turn_that_ended() {
    let mut chat = Follow::new();
    chat.reads(2, &["m2"]);
    assert!(!chat.looks(), "an end the first read brought is no news");
    // A turn goes on: the person's words, an answer stored in the middle of
    // it, and whether the session is busy.
    assert!(!chat.takes(Update::Activity(Activity::Busy)));
    let stored = rows(3, 4, &[]).messages;
    assert!(!chat.takes(Update::Turns(stored)));
    assert!(!chat.takes(Update::Activity(Activity::Idle)));
    // Its mark comes with no change to the message itself.
    assert!(chat.marks("m4"));
    assert!(!chat.looks(), "it ended once");
    assert!(!chat.marks("m4"), "the same mark again");
}

#[test]
fn an_end_that_comes_with_an_older_page_is_no_news() {
    let mut chat = Follow::new();
    assert!(!chat.takes(Update::Page(rows(5, 6, &["m6"]))));
    assert!(!chat.takes(Update::Held(None)));
    assert!(!chat.takes(Update::Older(rows(1, 4, &["m2", "m4"]))));
    assert!(!chat.looks());
    assert!(chat.all.of(&key()).unwrap().messages.len() == 6);
}

#[test]
fn what_ended_while_the_chat_was_not_read_is_no_news_and_what_ends_after_is() {
    let mut chat = Follow::new();
    chat.reads(4, &["m2"]);
    // Read again after a while, under another claim: the first answer says
    // what the session is doing and that the turn is over.
    chat.claim = 2;
    assert!(!chat.looks());
    chat.now = 60_000;
    assert!(!chat.takes(Update::Activity(Activity::Idle)));
    chat.now += 3;
    assert!(!chat.marks("m4"), "the read again already asks once");
    assert!(!chat.looks());
    // The next turn is news.
    chat.now += 20;
    assert!(!chat.takes(Update::Turns(rows(5, 6, &[]).messages)));
    assert!(chat.marks("m6"));
}

/// A chat in which nothing happened meanwhile is answered with facts alone,
/// so the first history that comes, much later, is the next turn's.
#[test]
fn the_first_turn_after_a_read_again_that_found_nothing_new_counts() {
    let mut chat = Follow::new();
    chat.reads(4, &["m2", "m4"]);
    chat.claim = 2;
    chat.now = 60_000;
    assert!(!chat.takes(Update::Activity(Activity::Idle)));
    chat.now += 30_000;
    let update = {
        let held = chat.all.of(&key()).unwrap();
        held.report_for_probe("m3", None, true)
    };
    assert!(chat.takes(update));
}
