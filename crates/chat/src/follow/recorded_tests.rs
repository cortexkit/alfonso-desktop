//! Whole chats, event by event, as Chat Views recorded them
//! (`fixtures/phone-reader-events-v2`), played into [`Follow`] and the held
//! chat together. What each chat must hold at the end was written down from
//! reading its list, not from what came out.
//!
//! The requests in the lists were sent by another app, which asks at other
//! moments and for other things. So a request of ours is answered with the
//! next stream of the list that is its method's, and that stream's events
//! come in the list's order. A stream nobody here asks for is left out.

use super::tests::{Bench, call, watch};
use super::*;
use crate::transcript::{
    Before, Block, BlockKind, Live as Reply, Message, OlderRequest, Part, Phase, State, Transcript,
    Transcripts, page,
};
use std::{collections::HashMap, time::Instant};
use subc_protocol::ErrorBody;

struct Line {
    at: Millis,
    stream: u64,
    what: What,
}

enum What {
    Request { method: String, params: Value },
    Reply(Vec<u8>),
    Notice(Vec<u8>),
    Error(ErrorBody),
    End,
    Cancel,
}

fn lines(name: &str) -> Vec<Line> {
    let path = format!(
        "{}/../../fixtures/phone-reader-events-v2/{name}.jsonl",
        env!("CARGO_MANIFEST_DIR")
    );
    let read = |line: &str| {
        let line: Value = serde_json::from_str(line).unwrap();
        let bytes = |value: &Value| serde_json::to_vec(value).unwrap();
        let what = if let Some(request) = line.get("request") {
            What::Request {
                method: request["method"].as_str().unwrap().into(),
                params: request["params"].clone(),
            }
        } else if let Some(reply) = line.get("reply") {
            What::Reply(bytes(reply))
        } else if let Some(notice) = line.get("notice") {
            What::Notice(bytes(notice))
        } else if let Some(error) = line.get("error") {
            What::Error(serde_json::from_value(error.clone()).unwrap())
        } else if line.get("end").is_some() {
            What::End
        } else {
            assert!(line.get("cancel").is_some(), "an event of no known kind");
            What::Cancel
        };
        Line {
            at: line["at"].as_u64().unwrap(),
            stream: line["stream"].as_u64().unwrap(),
            what,
        }
    };
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines: Vec<Line> = text.lines().map(read).collect();
    // The other app leaves at the end of each list. What the chat holds
    // while it is still open is what counts here.
    while matches!(lines.last().unwrap().what, What::Cancel) {
        lines.pop();
    }
    lines
}

/// What of ours a stream of the list answers.
enum Asked {
    Page(RequestId),
    Watch(WatchId),
    Older(OlderRequest),
}

struct Player {
    key: Key,
    bench: Bench,
    chats: Transcripts,
    streams: HashMap<u64, Asked>,
    /// The streams of the list that answered a request of ours.
    used: Vec<u64>,
}

fn key_of(params: &Value) -> Key {
    let text = |name: &str| params[name].as_str().unwrap().to_owned();
    (text("harness"), text("session"))
}

fn play(name: &str) -> Player {
    play_lines(lines(name))
}

fn play_lines(lines: Vec<Line>) -> Player {
    let key = lines
        .iter()
        .find_map(|line| match &line.what {
            What::Request { params, .. } => Some(key_of(params)),
            _ => None,
        })
        .unwrap();
    let mut player = Player {
        bench: Bench::new(key.clone(), None),
        key,
        chats: Transcripts::default(),
        streams: HashMap::new(),
        used: Vec::new(),
    };
    player.open(None);
    for (at, line) in lines.iter().enumerate() {
        player.bench.now = player.bench.now.max(line.at);
        if let What::Request { method, params } = &line.what {
            // Whether a stream that answers us still has something to say.
            let more = lines[at + 1..]
                .iter()
                .any(|line| player.streams.contains_key(&line.stream));
            player.request(line.stream, method, params, more);
        } else {
            player.event(line);
        }
    }
    player
}

impl Player {
    /// Opens the chat, as the app does with what it holds of it.
    fn open(&mut self, resume: Option<Held>) {
        let now = self.bench.now;
        self.bench = Bench::new(self.key.clone(), resume);
        self.bench.now = now;
        self.streams.clear();
        self.give(Event::Shown(true));
        self.give(Event::Readable(Readable::Ready));
    }

    fn give(&mut self, event: Event) {
        self.bench.give(event);
        for update in self.bench.updates.drain(..) {
            self.chats.apply_test(&self.key, update);
        }
        self.look_up_wakes();
    }

    /// The chat holds a user's message back until it knows whether that is
    /// what woke the agent. No list has a user's message that did.
    fn look_up_wakes(&mut self) {
        let now = Instant::now();
        while let Some(asked) = self.chats.begin_wakes(&self.key, now) {
            let none = Ok(crate::wake::Records::default());
            self.chats.apply_wakes(&self.key, &asked, none, now);
        }
    }

    fn request(&mut self, stream: u64, method: &str, params: &Value, more: bool) {
        let key = key_of(params);
        if key != self.key {
            // The Fonso's chat is another session now.
            self.key = key;
            self.open(None);
        }
        if let Some(ordinal) = params.get("beforeOrdinal") {
            let asked = self.chats.older_request(&self.key).expect("an older page");
            assert_eq!(asked.before, Before::Ordinal(ordinal.as_u64().unwrap()));
            self.chats.begin_older(&self.key);
            self.streams.insert(stream, Asked::Older(asked));
            self.used.push(stream);
            return;
        }
        if self.ours(method).is_none() {
            self.let_pauses_run_out(method);
        }
        if self.ours(method).is_none() {
            if method == super::Asked::Page.name() && !more {
                // Nothing more comes for the chat as it is open here, so it is
                // opened again: with a claim where the other app made one.
                let claim = params.get("claim").is_some();
                let held = self.chat().held_copy().cloned().filter(|_| claim);
                self.open(held);
            } else if method == Watched::Display.name() {
                // The person left and came back.
                self.give(Event::Shown(false));
                self.give(Event::Shown(true));
            }
        }
        if let Some(ours) = self.ours(method) {
            if let Asked::Watch(id) = ours {
                self.give(Event::Opened(id));
            }
            self.streams.insert(stream, ours);
            self.used.push(stream);
        }
    }

    /// A request of ours for `method` that no stream answers yet.
    fn ours(&self, method: &str) -> Option<Asked> {
        let answered = |asked: &Request| {
            self.streams.values().any(|ours| match ours {
                Asked::Page(id) => call(asked) == Some(*id),
                Asked::Watch(id) => watch(asked) == Some(*id),
                Asked::Older(_) => false,
            })
        };
        self.bench.open.iter().find_map(|asked| match asked {
            asked if answered(asked) => None,
            Request::Call { id, what, .. } => (what.name() == method).then_some(Asked::Page(*id)),
            Request::Watch { id, what, .. } => (what.name() == method).then_some(Asked::Watch(*id)),
        })
    }

    fn let_pauses_run_out(&mut self, method: &str) {
        while self.ours(method).is_none()
            && let Some(due) = self.bench.wake_at
        {
            self.bench.now = self.bench.now.max(due);
            self.give(Event::Tick);
        }
    }

    fn event(&mut self, line: &Line) {
        let event = match (self.streams.get(&line.stream), &line.what) {
            (None, _) => return,
            (Some(Asked::Older(asked)), what) => {
                let result = match what {
                    What::Reply(bytes) => page(bytes),
                    What::Error(error) => Err(error.message.clone()),
                    _ => panic!("a page has one answer"),
                };
                let asked = asked.clone();
                self.chats.apply_older(&self.key, &asked, result);
                self.look_up_wakes();
                return;
            }
            (Some(Asked::Page(id)), What::Reply(bytes)) => Event::Reply(*id, Ok(bytes.clone())),
            (Some(Asked::Page(id)), What::Error(error)) => {
                Event::Reply(*id, Err(Refusal::Module(error.clone())))
            }
            (Some(Asked::Watch(id)), What::Notice(bytes)) => Event::Notice(*id, bytes.clone()),
            (Some(Asked::Watch(id)), What::Error(error)) => {
                Event::Ended(*id, Err(Refusal::Module(error.clone())))
            }
            (Some(Asked::Watch(id)), What::End) => Event::Ended(*id, Ok(())),
            // A chat let go keeps its transcript's watch, and closes the live
            // ones. One closed already stays so.
            (Some(Asked::Watch(id)), What::Cancel) => {
                if !self.bench.open.iter().any(|open| {
                    matches!(open, Request::Watch { id: open, what: Watched::Display, .. } if open == id)
                }) {
                    return;
                }
                Event::Shown(false)
            }
            _ => panic!("an answer of another kind"),
        };
        self.give(event);
    }

    fn chat(&self) -> &Transcript {
        self.chats.of(&self.key).unwrap()
    }

    /// Checks what the chat shows: its stored messages, and the live replies
    /// whose stored copy doesn't stand for them yet.
    fn holds(&self, messages: &[(&str, &[&str])], live: &[(&str, &[&str])], running: &[&str]) {
        let chat = self.chat();
        let now = Instant::now();
        let have: Vec<(&str, Vec<String>)> = chat
            .messages
            .iter()
            .map(|message| (message.message_id.as_str(), stored(message)))
            .collect();
        assert_same(&have, messages, "stored messages");
        let shown: Vec<&Reply> = chat
            .finished
            .iter()
            .chain(&chat.live)
            .filter(|reply| {
                !reply.landed(&chat.messages, chat.calls_run())
                    && !reply.unmatched(&chat.messages, chat.in_turn(), now)
            })
            .collect();
        let words: Vec<(&str, Vec<String>)> = shown
            .iter()
            .map(|reply| (reply.message_id.as_str(), written(reply)))
            .filter(|(_, words)| !words.is_empty())
            .collect();
        assert_same(&words, live, "live words");
        let calls: Vec<&str> = shown
            .iter()
            .flat_map(|reply| reply.calls())
            .filter(|call| call.phase == Phase::Running)
            .map(|call| call.tool.as_str())
            .collect();
        assert_eq!(calls, running, "running calls");
    }

    /// The streams of the list that answered us, which says that the player
    /// played what it was meant to.
    fn played(&self, streams: &[u64]) {
        assert_eq!(self.used, streams, "played other streams");
    }

    fn queued(&self) -> Vec<(&str, &str, bool)> {
        self.chat()
            .queued
            .iter()
            .map(|send| {
                (
                    send.client_message_id.as_str(),
                    send.state.as_str(),
                    send.held(),
                )
            })
            .collect()
    }
}

fn assert_same(have: &[(&str, Vec<String>)], want: &[(&str, &[&str])], what: &str) {
    let want: Vec<(&str, Vec<String>)> = want
        .iter()
        .map(|(id, parts)| (*id, parts.iter().map(|part| (*part).to_owned()).collect()))
        .collect();
    assert_eq!(have, want, "{what}");
}

fn stored(message: &Message) -> Vec<String> {
    message
        .parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => text.clone(),
            Part::Reasoning { text, .. } => format!("thinks: {text}"),
            Part::Message(said) => format!("says: {}", said.text),
            Part::Tool {
                tool,
                is_error,
                output_bytes,
                ..
            } => match (is_error, output_bytes) {
                (Some(true), _) => format!("{tool} failed"),
                (_, Some(bytes)) => format!("{tool} gave {bytes} bytes"),
                _ => format!("{tool} runs"),
            },
            other => panic!("no list has {other:?}"),
        })
        .collect()
}

fn written(reply: &Reply) -> Vec<String> {
    let words = |block: &Block| match block.kind {
        BlockKind::Reasoning => format!("thinks: {}", block.text),
        BlockKind::Message => format!("says: {}", block.text),
        _ => block.text.clone(),
    };
    reply
        .blocks
        .iter()
        .filter(|block| !block.withdrawn && !block.text.is_empty())
        .map(words)
        .collect()
}

const ASKED: [(&str, &[&str]); 3] = [
    ("m1", &["Are the logs clean?"]),
    ("m2", &["I'll look."]),
    ("m3", &["Please check the last hour, too."]),
];

const FOUR_CHECKS: [(&str, &[&str]); 6] = [
    ("m1", &["Run the four checks."]),
    ("m2", &["Starting."]),
    (
        "m3",
        &[
            "Checking.",
            "says: Four checks are running now. I'll report when they finish.",
            "ask gave 2 bytes",
            "bash gave 2 bytes",
            "bash gave 2 bytes",
            "board gave 2 bytes",
        ],
    ),
    ("m4", &[]),
    ("m5", &["say failed"]),
    ("m6", &[]),
];

const OLD: [(&str, &[&str]); 5] = [
    ("old-a", &["old-a"]),
    ("old-b", &["old-b"]),
    ("m20", &["m20"]),
    ("m21", &["m21"]),
    ("m22", &["m22"]),
];

fn with<'a>(
    first: &[(&'a str, &'a [&'a str])],
    then: &[(&'a str, &'a [&'a str])],
) -> Vec<(&'a str, &'a [&'a str])> {
    [first, then].concat()
}

/// The words sent from the step are a message, and the ones refused later a
/// failed call. All four tools have ended.
#[test]
fn message_before_its_tools_end() {
    let end = play("message-before-its-tools-end");
    end.played(&[1, 2, 3]);
    end.holds(&FOUR_CHECKS, &[], &[]);
    assert_eq!(end.chat().last_run.as_ref().unwrap().state, "completed");
}

/// The stored rows learn each tool's end on their own, and end as the same
/// chat.
#[test]
fn each_tool_ends_by_itself() {
    let end = play("each-tool-ends-by-itself");
    end.played(&[1, 2, 3]);
    end.holds(&FOUR_CHECKS, &[], &[]);
}

/// Every live step gives way to its stored message, whose id is another. The
/// pages name the live ids of the steps with words, and a step that was only
/// a call is told by that call. An older Chat Views names none, so there
/// every step is told by its call.
#[test]
fn pi_renames_a_live_step() {
    let named = lines("pi-renames-a-live-step");
    let mut unnamed = lines("pi-renames-a-live-step");
    let mut taken = 0;
    for line in &mut unnamed {
        if let What::Reply(body) = &mut line.what {
            let mut reply: Value = serde_json::from_slice(body).unwrap();
            let page = reply["result"].as_object_mut().unwrap();
            taken += usize::from(page.remove("liveIDs").is_some());
            *body = serde_json::to_vec(&reply).unwrap();
        }
    }
    assert!(taken > 0, "the pages name live ids");
    for lines in [named, unnamed] {
        let end = play_lines(lines);
        end.played(&[1, 2, 5]);
        end.holds(
            &[
                ("u1", &["Check the plan, then run the tests."]),
                (
                    "a1",
                    &["thinks: Reading the plan first.", "read gave 13 bytes"],
                ),
                ("t1", &[]),
                ("a3", &["Now the tests.", "bash gave 15 bytes"]),
                ("t3", &[]),
                ("a5", &["bash gave 5 bytes"]),
                ("t5", &[]),
            ],
            &[],
            &[],
        );
    }
}

/// The sent message stays through the gap, the unfinished one goes.
#[test]
fn live_feed_reopened() {
    let end = play("live-feed-reopened");
    end.played(&[1]);
    end.holds(
        &[],
        &[("m8", &["says: Tests passed."]), ("m9", &["says: Done."])],
        &[],
    );
}

/// The claim is confirmed twice, asked again once, replaced, and refused for
/// good at last. The rows stay the same five, under the new version.
#[test]
fn history_rewritten_during_a_claim() {
    let end = play("history-rewritten-during-a-claim");
    end.played(&[1, 2, 3, 4, 5, 6]);
    end.holds(&OLD, &[], &[]);
    let claim = end.chat().held_copy().unwrap().claim();
    assert_eq!(claim["heldVersion"], "history:9:incarnation:inc-a");
}

/// Two messages were delivered to the runner's queue, the third was given up.
#[test]
fn messages_wait_for_the_runner() {
    let end = play("messages-wait-for-the-runner");
    end.played(&[2, 4, 6, 8, 9]);
    end.holds(&OLD, &[], &[]);
    assert_eq!(
        end.queued(),
        [
            ("c-first", "queued", false),
            ("c-second", "queued", false),
            ("c-steer", "unsent", false),
        ]
    );
}

/// "last hour " came twice, from the closed watch and in the new one's first
/// notice, and shows once.
#[test]
fn late_piece_of_an_old_watch() {
    let end = play("late-piece-of-an-old-watch");
    end.played(&[1, 2, 3]);
    end.holds(
        &ASKED,
        &[("m4", &["The logs of the last hour are clean."])],
        &[],
    );
}

#[test]
fn chat_left_and_opened_again() {
    let end = play("chat-left-and-opened-again");
    end.played(&[1, 2, 3, 4, 5, 6]);
    let answer: &[&str] = &["The logs of the last hour are clean."];
    end.holds(&with(&ASKED, &[("m4", answer)]), &[], &[]);
}

/// "The logs are " was never stored and never goes on, so it must go.
#[test]
fn runner_restarts_during_a_reply() {
    let end = play("runner-restarts-during-a-reply");
    end.played(&[1, 2, 3, 4, 6, 7, 8]);
    let answer: &[&str] = &["All clean, both hours."];
    end.holds(&with(&ASKED, &[("m5", answer)]), &[], &[]);
    assert_eq!(end.queued(), [("c-during-restart", "queued", false)]);
    assert_eq!(end.chat().state, State::Live, "the failed page is over");
}

#[test]
fn harness_writes_on_through_a_restart() {
    let end = play("harness-writes-on-through-a-restart");
    end.played(&[1, 2, 3, 4, 5, 6]);
    let answer: &[&str] = &["The logs are clean, both hours."];
    end.holds(&with(&ASKED, &[("m4", answer)]), &[], &[]);
}

/// The chat goes on in the new session. The old one keeps its messages and
/// says that it is no longer kept.
#[test]
fn fonso_switches_its_harness() {
    let mut end = play("fonso-switches-its-harness");
    end.played(&[1, 2, 3, 5, 6, 7, 8]);
    let next: &[&str] = &["Thanks. Clean them up."];
    end.holds(&with(&ASKED, &[("m4", next)]), &[("m5", &["Done."])], &[]);
    assert_eq!(end.queued(), [("c-during-switch", "queued", false)]);
    end.key = ("broca".into(), "alfonso:head".into());
    end.holds(&ASKED, &[], &[]);
    assert_eq!(
        end.chat().state,
        State::Failed("This chat is no longer kept.".into())
    );
}

fn numbered(texts: &[String]) -> Vec<(String, Vec<&str>)> {
    texts
        .iter()
        .enumerate()
        .map(|(at, text)| (format!("m{}", at + 1), vec![text.as_str()]))
        .collect()
}

/// The chat holds "Message 1." to "Message 12.", but for `corrected`.
fn holds_twelve(end: &Player, corrected: &[u64], live: &[(&str, &[&str])]) {
    let texts: Vec<String> = (1..=12)
        .map(|n| match corrected.contains(&n) {
            true => format!("Message {n}, corrected."),
            false => format!("Message {n}."),
        })
        .collect();
    let rows = numbered(&texts);
    let rows: Vec<(&str, &[&str])> = rows
        .iter()
        .map(|(id, parts)| (id.as_str(), parts.as_slice()))
        .collect();
    end.holds(&rows, live, &[]);
    assert_eq!(end.chat().older, None, "the chat's start is held");
    assert!(!end.chat().reading_older);
}

#[test]
fn older_page_during_a_reply() {
    let end = play("older-page-during-a-reply");
    end.played(&[1, 2, 3]);
    holds_twelve(&end, &[], &[("m13", &["One moment, I'm looking at it."])]);
}

/// The failed older page takes nothing away.
#[test]
fn older_page_crosses_a_rewrite() {
    let end = play("older-page-crosses-a-rewrite");
    end.played(&[1, 2, 3, 4]);
    holds_twelve(&end, &[4, 10], &[]);
}

/// The older page brings the message as it was before the correction, which
/// must not come back.
#[test]
fn older_page_overtaken() {
    let end = play("older-page-overtaken");
    end.played(&[1, 2, 3, 4]);
    holds_twelve(&end, &[4], &[]);
}

#[test]
fn newest_page_of_hidden_work() {
    let end = play("newest-page-of-hidden-work");
    end.played(&[1, 2, 3, 4, 5]);
    let read: &[&str] = &["read gave 2 bytes"];
    let mut rows: Vec<(String, &[&str])> = vec![
        ("m1".into(), &["Are the logs clean?"]),
        ("m2".into(), &["I'll look."]),
    ];
    for n in (3..=15).step_by(2) {
        rows.push((format!("m{n}"), read));
        rows.push((format!("m{}", n + 1), &[]));
    }
    let rows: Vec<(&str, &[&str])> = rows
        .iter()
        .map(|(id, parts)| (id.as_str(), *parts))
        .collect();
    end.holds(&rows, &[], &[]);
    assert_eq!(end.chat().older, None);
}

/// Two calls named `call_0` are two calls: each message has its own answer.
#[test]
fn call_id_used_again() {
    let end = play("call-id-used-again");
    end.played(&[1, 2, 3, 4]);
    let rows: [(&str, &[&str]); 4] = [
        ("m4", &["Reading logs/17.txt.", "read gave 5 bytes"]),
        ("m5", &[]),
        ("m6", &["Reading logs/18.txt.", "read gave 5 bytes"]),
        ("m7", &[]),
    ];
    end.holds(&with(&ASKED, &rows), &[], &[]);
}
