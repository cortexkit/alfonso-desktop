//! How much one change costs: how many messages are made again, and how many
//! blocks of the reply being written, never how long it takes. The numbers
//! must be the same however long the chat is.

use super::*;

/// How many messages the chats have.
const SIZES: [usize; 2] = [100, 10_000];

/// Messages made, blocks made, and parts that are new, changed or gone.
type Count = (usize, usize, usize);

struct Case {
    bench: Bench,
    /// Checked against the chat made from the top, which goes over it whole.
    checked: bool,
}

/// `count` messages: the person's, what an agent sent, the Fonso's calls and
/// its answers to both. `from` numbers them.
fn messages(from: usize, count: usize) -> Vec<Message> {
    let call = |n: usize, c: usize| {
        json!({"type": "tool", "tool": "read", "input": {"path": "a.rs"},
            "callId": format!("c{c}"), "callKey": format!("key-{n}-{c}"),
            "schemaPin": "view", "partKey": "p1", "startedAtMs": 1, "finishedAtMs": 2})
    };
    (from..from + count)
        .map(|n| {
            let id = format!("m{n}");
            let mut message = match n % 5 {
                0 => person(&id, "Go"),
                1 => own(&id, json!((0..4).map(|c| call(n, c)).collect::<Vec<_>>())),
                2 => message(&id, "tool", json!([]), json!({})),
                3 => {
                    let quoted = json!({"messageId": format!("m{}", n - 3),
                        "quote": "Go", "verified": true});
                    own(
                        &id,
                        json!([{"type": "message", "text": "Done.", "replyTo": quoted}]),
                    )
                }
                _ => {
                    let input = json!({"message": "Hi", "agent_id": "agent-1"});
                    own(
                        &id,
                        json!([{"type": "tool", "tool": "peer_send", "input": input,
                            "callId": "s", "callKey": format!("key-{n}"),
                            "startedAtMs": 1, "finishedAtMs": 2}]),
                    )
                }
            };
            message.ordinal = Some(n as u64);
            message
        })
        .collect()
}

/// The first number of a chat's messages, with room for older ones.
const FIRST: usize = 1_000;

impl Case {
    fn new(size: usize) -> Self {
        let mut case = Self {
            bench: Bench::new(Chat::new()),
            checked: size <= 1_000,
        };
        case.bench.turns(messages(FIRST, size));
        case.bench.chat.live = true;
        case.update();
        case
    }

    fn update(&mut self) -> Count {
        let bench = &mut self.bench;
        let touched = if self.checked {
            bench.update().unwrap()
        } else {
            let changes = bench.chat.held.take_changes();
            assert!(!changes.all || bench.making.parts().iter().count() == 0);
            let making = &mut bench.making;
            bench.chat.seen(|seen| making.update(seen, &changes))
        };
        assert_eq!(bench.making.lost, 0);
        (touched.messages, touched.blocks, touched.parts())
    }

    fn asked(&mut self, kind: Kind, of: &str) -> Count {
        let making = &mut self.bench.making;
        let touched = self.bench.chat.seen(|seen| making.heard(seen, kind, &[of]));
        (touched.messages, touched.blocks, touched.parts())
    }

    fn comes(&mut self, message: Message) -> Count {
        self.bench.turns([message]);
        self.update()
    }

    fn writes(&mut self, blocks: Vec<Block>) -> Count {
        let mut live = Live::of_blocks("reply", blocks, false);
        live.epoch = 1;
        self.bench.chat.held.live = Some(live);
        self.update()
    }
}

/// Holds what `change` costs in a chat of either size to `limit`.
fn holds(name: &str, limit: Count, change: impl Fn(&mut Case) -> Count) {
    for size in SIZES {
        let count = change(&mut Case::new(size));
        assert_eq!(
            count, limit,
            "{name} in a chat of {size} messages: (messages, blocks, parts)"
        );
    }
}

fn passage(order: u64, words: &str) -> Block {
    let mut block = Block::passage(order, BlockKind::Text, words);
    block.reply_method = ReplyMethod::Text;
    block
}

/// A reply of so many calls, and words after them.
fn reply(calls: u64, words: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = (0..calls)
        .map(|order| {
            let mut block = Block::passage(order, BlockKind::Tool, "");
            block.tool = Some("read".into());
            block.call_id = Some(format!("call-{order}"));
            block.call = Some(LiveCall {
                message_id: "reply".into(),
                order: Some(order),
                call_id: format!("call-{order}"),
                tool: "read".into(),
                input: Some(r#"{"path":"b.rs"}"#.into()),
                phase: Phase::Answered,
                started_at_ms: Some(1),
                finished_at_ms: Some(2),
                output_bytes: None,
                is_error: false,
                unanswered: None,
                call_key: Some(format!("key-r-{order}")),
                schema_pin: Some("view".into()),
                ran_ms: None,
                received: Some(Instant::now()),
            });
            block
        })
        .collect();
    blocks.push(passage(calls, words));
    blocks
}

/// The stored copy of [`reply`].
fn copy(calls: u64, words: &str) -> Message {
    let mut parts: Vec<Value> = (0..calls)
        .map(|order| {
            json!({"type": "tool", "tool": "read", "input": {"path": "b.rs"},
                "callId": format!("call-{order}"), "callKey": format!("key-r-{order}"),
                "schemaPin": "view", "startedAtMs": 1, "finishedAtMs": 2, "order": order})
        })
        .collect();
    parts.push(json!({"type": "text", "text": words, "order": calls}));
    message(
        "reply",
        "assistant",
        json!(parts),
        json!({"replyMethod": "text"}),
    )
}

const REPLIES: [u64; 2] = [5, 400];

#[test]
fn one_more_word_makes_one_block() {
    for calls in REPLIES {
        holds("one more word", (0, 1, 1), |case| {
            case.writes(reply(calls, "One"));
            case.writes(reply(calls, "One more"))
        });
        // A new frame of a call that says nothing new makes nothing.
        holds("the same again", (0, 0, 0), |case| {
            case.writes(reply(calls, "One"));
            case.writes(reply(calls, "One"))
        });
    }
}

#[test]
fn a_stored_message_makes_itself() {
    let call = json!([{"type": "tool", "tool": "read", "callKey": "k", "callId": "c",
        "input": {"path": "a.rs"}, "finishedAtMs": 1}]);
    holds("the person's message", (1, 0, 1), |case| {
        case.comes(person("new", "And this?"))
    });
    // It is the newest one now, and the one before has no call that runs.
    holds("the Fonso's message", (1, 0, 1), |case| {
        case.comes(own("new", call.clone()))
    });
    // The reply's last words are still the last, below the message.
    holds("a message above the reply", (1, 0, 1), |case| {
        case.writes(reply(5, "One"));
        case.comes(person("new", "And this?"))
    });
}

#[test]
fn a_reply_that_gives_way_to_its_copy_makes_one_message() {
    for calls in REPLIES {
        // The words have a time now. The calls are what they were.
        holds("stored whole", (1, 0, 1), |case| {
            case.writes(reply(calls, "One more"));
            case.comes(copy(calls, "One more"))
        });
    }
}

#[test]
fn an_answer_from_outside_makes_who_asked() {
    holds("a standing", (1, 0, 1), |case| {
        let ask = json!([{"type": "tool", "tool": "ask", "callKey": "k", "callId": "c",
            "input": {"question": "Ship it?"}, "finishedAtMs": 1}]);
        case.comes(own("ask", ask));
        let open = (Standing::Open, Some("ask_1".into()));
        case.bench.chat.app.asks.insert("k".into(), open);
        case.asked(Kind::Standing, "k")
    });
    holds("a mark", (1, 0, 4), |case| {
        let id = format!("m{}", FIRST + 1);
        let chat = &mut case.bench.chat;
        chat.app.marks(&chat.held, &id, true, 5);
        case.asked(Kind::Mark, &id)
    });
    // Every fifth message names this one.
    for size in SIZES {
        let mut case = Case::new(size);
        let names = &mut case.bench.chat.app.names;
        names.insert("agent-1".into(), "Ada".into());
        let count = case.asked(Kind::Name, "agent-1");
        assert_eq!(count, (size / 5, 0, size / 5));
    }
}

#[test]
fn an_answer_to_an_old_ask_makes_itself() {
    // Its old card becomes a line, and the full one stands where the answer
    // arrived. The old card's message isn't made again, only laid out.
    holds("an answer to an old ask", (1, 0, 2), |case| {
        let ask = json!([{"type": "tool", "tool": "ask", "callKey": "k", "callId": "c",
            "input": {"question": "Ship it?"}, "finishedAtMs": 1}]);
        let mut old = own("ask", ask);
        old.ordinal = Some(FIRST as u64 - 1);
        case.bench.older([old]);
        case.update();
        let record = wake(vec![answer("ask_1", "Ship it?", "Yes")]);
        case.bench.chat.held.wakes.insert("w".into(), Some(record));
        case.comes(woken("w"))
    });
}

#[test]
fn an_older_page_makes_its_messages_and_who_asked_what_it_answers() {
    // 40 of 50 show something, ten of them four calls. The last shows its
    // quote no more, though the message it quotes came with the page.
    holds("an older page", (50, 0, 70), |case| {
        case.bench.older(messages(FIRST - 50, 50));
        case.update()
    });
    holds(
        "a page that names an old post's room",
        (51, 0, 71),
        |case| {
            let record = wake(vec![posted("rm_a")]);
            case.bench.chat.held.wakes.insert("w".into(), Some(record));
            let mut post = woken("w");
            post.ordinal = Some(FIRST as u64 - 1);
            case.bench.older([post]);
            case.update();
            let mut page = messages(FIRST - 51, 50);
            let parts = json!([{"type": "injected", "text": "##fleet (rm_a)\nBEN: hello"}]);
            let marks = json!({"notice": {"sender": "prefrontal"}});
            page[4] = message("names", "user", parts, marks);
            page[4].ordinal = Some(FIRST as u64 - 47);
            case.bench.older(page);
            case.update()
        },
    );
}

#[test]
fn a_turns_end_makes_what_could_still_run() {
    // Its last words are said now. That is found without making them again.
    holds("words", (0, 0, 1), |case| {
        case.writes(reply(5, "One"));
        case.bench.chat.live = false;
        case.update()
    });
    holds("a call with no end", (1, 0, 1), |case| {
        let call = json!([{"type": "tool", "tool": "read", "callKey": "k", "callId": "c",
            "input": {"path": "a.rs"}, "startedAtMs": 1}]);
        case.comes(own("new", call));
        case.bench.chat.live = false;
        case.update()
    });
}
