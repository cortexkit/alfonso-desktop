//! Made-up chats, each from a seed: messages that ask and answer every
//! question there is, handed in as an app gets them. The newest come first,
//! older pages at any moment, records and names before or after the messages
//! that need them, replies word by word, and their stored copies in pieces.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use super::super::threads::Member;
use super::*;
use crate::rows::steps::tests::made_up::Numbers;
use crate::transcript::Announced;

/// What one change does. What it does it to comes from its own seed, so a
/// change means the same when the ones before it are left out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Newest,
    OlderPage,
    /// An older page of the conversation alone.
    OlderWords,
    /// A message is stored again with other parts.
    Changed,
    /// The end of the chat is written anew.
    Rewritten,
    LetGo,
    /// A message goes from, comes to or moves in the middle.
    Gone,
    PutIn,
    Moved,
    /// The records of a message, or what came with a call, arrive or change.
    Record,
    CameWith,
    /// A whole new page, which also says whether turns said anything.
    Page,
    Name,
    Standing,
    Recipient,
    Mark,
    /// Something of these changes, and the app doesn't know what.
    Outside,
    Words,
    Step,
    /// The reply being written is stored as far as it is complete.
    Stored,
    /// It turns out which stored message a reply is.
    Named,
    NextReply,
    Dropped,
    Reveal,
    Turn,
    Settings,
    /// Messages are named that didn't change.
    Naming,
    Everything,
    /// Two changes in one update.
    Both,
}

const DOES: [Doing; 47] = [
    Doing::Newest,
    Doing::Newest,
    Doing::Newest,
    Doing::Newest,
    Doing::Newest,
    Doing::Newest,
    Doing::OlderPage,
    Doing::OlderPage,
    Doing::OlderPage,
    Doing::OlderPage,
    Doing::OlderWords,
    Doing::Changed,
    Doing::Changed,
    Doing::Rewritten,
    Doing::LetGo,
    Doing::Gone,
    Doing::PutIn,
    Doing::Moved,
    Doing::Record,
    Doing::Record,
    Doing::Record,
    Doing::CameWith,
    Doing::CameWith,
    Doing::Page,
    Doing::Name,
    Doing::Standing,
    Doing::Standing,
    Doing::Recipient,
    Doing::Mark,
    Doing::Outside,
    Doing::Words,
    Doing::Words,
    Doing::Words,
    Doing::Step,
    Doing::Step,
    Doing::Step,
    Doing::Stored,
    Doing::Stored,
    Doing::Named,
    Doing::NextReply,
    Doing::Dropped,
    Doing::Reveal,
    Doing::Turn,
    Doing::Settings,
    Doing::Naming,
    Doing::Everything,
    Doing::Both,
];

type Op = (Doing, u64);

// Few of each, so that they are asked for, told twice and quoted by several.
const AGENTS: [&str; 3] = ["agent-1", "agent-2", "agent-3"];
const PEERS: [&str; 3] = ["pm_1", "pm_2", "pm_3"];
const ROOMS: [&str; 2] = ["rm_a", "rm_b"];
const ASKS: [&str; 3] = ["ask_1", "ask_2", "ask_3"];
const QUESTIONS: [&str; 2] = ["Ship it?", "Which one?"];
/// The most parts a message has.
const PARTS: usize = 5;

fn room_names(of: &mut Numbers) -> String {
    let name = of.pick(&["fleet", "ops", "help"]);
    format!("## Room posts\n##{name} ({})\nBEN: hello", of.pick(&ROOMS))
}

fn wake_item(of: &mut Numbers) -> WakeItem {
    let named = of.chance(30).then_some("Clio");
    match of.below(10) {
        0..2 => {
            let from = (*of.pick(&AGENTS), named);
            let id = (*of.pick(&PEERS)).into();
            let from = of.chance(80).then_some(from);
            arrived(WakeRefs::PeerMessage { id }, from)
        }
        2..5 => posted(of.pick(&ROOMS)),
        5..9 => {
            let words = of.pick(&["Yes", "No"]);
            let mut item = answer(of.pick(&ASKS), of.pick(&QUESTIONS), words);
            if let WakeRefs::AskAnswer {
                by_person, answer, ..
            } = &mut item.refs
            {
                *by_person = of.chance(90);
                if of.chance(20) {
                    *answer = Answer::Form {
                        answered: 1,
                        total: 2,
                    };
                }
            }
            item
        }
        _ => arrived(
            WakeRefs::WorkResult {
                task: "task".into(),
                run: None,
                item: None,
            },
            None,
        ),
    }
}

fn wake_record(of: &mut Numbers) -> WakeRecord {
    wake((0..1 + of.below(2)).map(|_| wake_item(of)).collect())
}

fn notice_record(of: &mut Numbers) -> NoticeRecord {
    let hand_off = of.chance(50);
    NoticeRecord {
        sender: if hand_off { "callosum" } else { "aft" }.into(),
        view: if hand_off {
            "nv1:callosum:hand_off:1".into()
        } else {
            "nv1:aft:bash_finished:1".into()
        },
        key: None,
        data: json!({"said": "Call me back", "description": "The tests",
            "exit_code": of.below(2)}),
    }
}

fn riding(of: &mut Numbers) -> Vec<Rode> {
    (0..of.below(3))
        .map(|_| {
            let text = if of.chance(50) {
                room_names(of)
            } else {
                "The time is 12:00.".into()
            };
            let mut one = rode(&text, of.chance(60).then(|| wake_record(of)));
            one.notice_record = of.chance(15).then(|| notice_record(of));
            one
        })
        .collect()
}

/// A message in the user's place.
fn received(id: &str, of: &mut Numbers) -> Message {
    let text = of.below(1000).to_string();
    let part = |text: &str| json!([{"type": "text", "text": text}]);
    let injected = |text: &str| json!([{"type": "injected", "text": text}]);
    let how = *of.pick(&["idle_start", "steer", "tool_result"]);
    let notice = json!({"notice": {"sender": "prefrontal", "deliveredAs": how}});
    match of.below(100) {
        0..35 => {
            let quote = if of.chance(20) { "> before\n" } else { "" };
            person(id, &format!("{quote}{text}"))
        }
        35..60 => message(id, "user", injected(&room_names(of)), notice),
        60..75 => {
            let text = format!("Inbox\n\n{}\n## Peer messages\nmore", room_names(of));
            message(id, "user", injected(&text), notice)
        }
        75..82 => {
            let marks = json!({"handOff": true, "sentBy": {"module": "callosum"}});
            let parts = if of.chance(50) {
                part(&text)
            } else {
                injected(&room_names(of))
            };
            message(id, "user", parts, marks)
        }
        82..88 => {
            let marks = json!({"speaksFor": {"agentId": of.pick(&AGENTS)}});
            message(id, "user", part(&text), marks)
        }
        88..94 => {
            let text = format!("{CLARIFICATION}\nUser request: \"{text}\"");
            message(id, "user", injected(&text), notice)
        }
        94..97 => {
            let parts = json!([{"type": "file", "mime": "image/png", "sha256": text}]);
            message(id, "user", parts, json!({}))
        }
        _ => message(id, "system", part(&text), json!({})),
    }
}

/// The parts of one of the Alfonso's messages. `quotes` are messages it can
/// answer.
/// The keys of its calls begin with `id`: no two calls of a chat have one.
fn parts(id: &str, quotes: &[String], of: &mut Numbers) -> Vec<Value> {
    let calls = ["call-a", "call-b", "call-c"];
    (0..of.below(PARTS))
        .map(|n| {
            let text = format!("{} words of it", of.below(1000));
            match of.below(100) {
                0..15 => json!({"type": "text", "text": text}),
                15..25 => json!({"type": "reasoning", "text": text, "partKey": "p2"}),
                25..50 => {
                    let reply = (!quotes.is_empty() && of.chance(80)).then(|| {
                        // The newest are quoted the most.
                        let last = quotes.len() - 1 - of.below(quotes.len().min(3));
                        json!({"messageId": quotes[last], "quote": "you said",
                            "verified": of.chance(90)})
                    });
                    let link = json!([{"kind": "link", "url": "https://example.com"}]);
                    json!({"type": "message", "text": text, "replyTo": reply,
                        "callId": of.pick(&calls),
                        "media": if of.chance(20) { link } else { json!([]) }})
                }
                _ => {
                    let (tool, input) = match of.below(100) {
                        0..35 => ("read", json!({"path": format!("{n}.rs")})),
                        35..65 => ("ask", json!({"question": of.pick(&QUESTIONS)})),
                        65..75 => {
                            let id = of.pick(&ASKS);
                            ("ask", json!({"action": "append", "id": id, "text": text}))
                        }
                        75..90 => {
                            let id = of.pick(&PEERS);
                            ("peer_send", json!({"message": text, "reply_to_pmid": id}))
                        }
                        90..95 => {
                            let id = of.pick(&AGENTS);
                            ("peer_send", json!({"message": text, "agent_id": id}))
                        }
                        _ => ("bash", json!({"command": "ls"})),
                    };
                    let mut part = json!({"type": "tool", "tool": tool, "input": input,
                        "callId": of.pick(&calls), "callKey": format!("{id}-{n}"),
                        "schemaPin": "view", "partKey": "p1", "startedAtMs": 1000});
                    if of.chance(70) {
                        part["finishedAtMs"] = json!(5000);
                    }
                    if of.chance(10) {
                        part["isError"] = json!(true);
                    }
                    part
                }
            }
        })
        .collect()
}

/// `parts` in a stored message, each at its place where the reply was
/// streamed `ordered`.
fn stored(id: &str, parts: &[Value], ordered: bool, of: &mut Numbers) -> Message {
    let mut parts = parts.to_vec();
    if ordered {
        for (at, part) in parts.iter_mut().enumerate() {
            part["order"] = json!(at * 2);
        }
    }
    let mut more = json!({});
    if let Some(method) = of.pick(&[Some("say"), Some("text"), Some("text"), None]) {
        more["replyMethod"] = json!(method);
    }
    if of.chance(25) {
        more["modelFallback"] = json!({"requested": "one", "answered": "other"});
    }
    if of.chance(8) {
        more["error"] = json!({"name": "APIError", "message": "Too many"});
    }
    message(id, "assistant", json!(parts), more)
}

/// A reply being written: all it will hold, and how far it is.
struct Script {
    /// The id it streams under, and the one it is stored under.
    id: String,
    stored: String,
    parts: Vec<Value>,
    ordered: bool,
    method: crate::transcript::ReplyMethod,
    /// How many parts have begun, and how many eighths of the last show.
    begun: usize,
    share: usize,
    /// The seed of what its stored copy has beside the parts.
    seed: u64,
    known: bool,
}

impl Script {
    fn blocks(&self) -> Vec<Block> {
        let parts = self.parts.iter().take(self.begun).enumerate();
        parts
            .map(|(at, part)| {
                let text = |key: &str| part[key].as_str().map(str::to_owned);
                let last = at + 1 == self.begun;
                let share = if last { self.share } else { 8 };
                let kind = match part["type"].as_str() {
                    Some("text") => BlockKind::Text,
                    Some("reasoning") => BlockKind::Reasoning,
                    Some("message") => BlockKind::Message,
                    _ => BlockKind::Tool,
                };
                let order = at as u64 * 2;
                if kind != BlockKind::Tool {
                    let whole = text("text").unwrap_or_default();
                    let shown = &whole[..whole.len() * share / 8];
                    let mut block = Block::passage(order, kind, shown);
                    block.reply_method = self.method;
                    return block;
                }
                let mut block = Block::announced(&Announced {
                    message_id: self.id.clone(),
                    order,
                    kind,
                    call_id: text("callId"),
                    tool: text("tool"),
                });
                let input = part["input"].to_string();
                block.call = (share > 1).then(|| LiveCall {
                    message_id: self.id.clone(),
                    order: Some(order),
                    call_id: text("callId").unwrap_or_default(),
                    tool: text("tool").unwrap_or_default(),
                    input: Some(input[..input.len() * share.min(4) / 4].to_owned()),
                    phase: if share == 8 && part.get("finishedAtMs").is_some() {
                        Phase::Answered
                    } else {
                        Phase::Running
                    },
                    started_at_ms: Some(1000),
                    finished_at_ms: (share == 8).then_some(5000),
                    output_bytes: Some(share as u64),
                    is_error: false,
                    unanswered: None,
                    call_key: text("callKey"),
                    schema_pin: text("schemaPin"),
                    ran_ms: Some(share as u64),
                    received: None,
                });
                block
            })
            .collect()
    }

    fn complete(&self) -> bool {
        self.begun == self.parts.len() && self.share == 8
    }

    fn live(&self) -> Live {
        let id = if self.known { &self.stored } else { &self.id };
        let mut live = Live::of_blocks(id, self.blocks(), self.complete());
        live.plain = !self.ordered;
        live
    }
}

struct Play {
    bench: Bench,
    script: Option<Script>,
    now: Instant,
    /// Numbers for the next message at the end, and for the next before the
    /// first.
    next: u64,
    first: u64,
}

impl Play {
    fn new(seed: u64) -> Self {
        let of = &mut Numbers(seed);
        let mut chat = Chat::new();
        for agent in AGENTS {
            if of.chance(50) {
                chat.app.names.insert(agent.into(), agent.to_uppercase());
            }
        }
        chat.ask_cards = of.chance(90);
        chat.prompts = of.chance(10);
        chat.conversation = of.chance(20);
        chat.live = of.chance(50);
        Self {
            bench: Bench::new(chat),
            script: None,
            now: Instant::now(),
            next: 1_000_000,
            first: 1_000_000,
        }
    }

    fn held(&mut self) -> &mut Transcript {
        &mut self.bench.chat.held
    }

    /// A message with what stands beside it, some of which comes later.
    ///
    /// The records of one that is held are written into the transcript, which
    /// can only say so if the message itself becomes another one.
    fn some_message(&mut self, id: &str, ordinal: u64, of: &mut Numbers) -> Message {
        let held = &self.bench.chat.held;
        let mut all = held.simple.messages.iter().chain(&held.messages);
        self.bench.written_into |= all.any(|held| held.message_id == id);
        let mut message = if of.chance(50) {
            received(id, of)
        } else if of.chance(4) {
            message(id, "tool", json!([]), json!({}))
        } else {
            let held = &self.bench.chat.held;
            let theirs = held.messages.iter().filter(|held| held.role == Role::User);
            let theirs: Vec<String> = theirs.map(|held| held.message_id.clone()).collect();
            let parts = parts(id, &theirs, of);
            let ordered = of.chance(60);
            stored(id, &parts, ordered, of)
        };
        message.ordinal = Some(ordinal);
        if message.marks.notice.is_some() && of.chance(60) {
            self.record(id, of);
        }
        if message.marks.hand_off {
            // What another message under this id brought isn't its own.
            self.held().wakes.remove(id);
            let record = of.chance(50).then(|| notice_record(of));
            self.held().notice_records.insert(id.into(), record);
        }
        message
    }

    /// The key of a call the chat holds, or of one it doesn't.
    fn call_key(&mut self, of: &mut Numbers) -> String {
        let held = &self.bench.chat.held.messages;
        let held = held.iter().flat_map(|held| &held.parts);
        let written = self.script.iter().flat_map(|script| &script.parts);
        let mut keys: Vec<String> = held
            .filter_map(|part| match part {
                Part::Tool { call_key, .. } => call_key.clone(),
                _ => None,
            })
            .chain(written.filter_map(|part| part["callKey"].as_str().map(str::to_owned)))
            .collect();
        keys.push("no-call".into());
        // The newest are asked about the most.
        let from_end = if of.chance(50) {
            keys.len()
        } else {
            4.min(keys.len())
        };
        let at = keys.len() - 1 - of.below(from_end);
        keys.swap_remove(at)
    }

    fn record(&mut self, id: &str, of: &mut Numbers) {
        let own = of.chance(12).then(|| notice_record(of));
        self.held().notice_records.insert(id.into(), own);
        let mut woke = of.chance(90).then(|| wake_record(of));
        // A call module's hand-off brings no answer to an ask.
        let mut held = self.held().messages.iter();
        if held.any(|held| held.message_id == id && held.marks.hand_off)
            && let Some(woke) = &mut woke
        {
            let answers = |item: &WakeItem| matches!(item.refs, WakeRefs::AskAnswer { .. });
            woke.items.retain(|item| !answers(item));
        }
        self.held().wakes.insert(id.into(), woke);
    }

    /// A new page with these messages, which says of some whether their turn
    /// said anything.
    fn replace(&mut self, messages: Vec<Message>, said: Value) {
        let body = json!({"result": {"messages": [], "turnSaid": said}});
        let mut page = page(&serde_json::to_vec(&body).unwrap()).unwrap();
        page.messages = messages;
        self.held().apply_alone(Update::Page(page));
    }

    fn at_the_end(&mut self, of: &mut Numbers) -> Message {
        self.next += 1;
        let (id, ordinal) = (format!("m{}", self.next), self.next);
        self.some_message(&id, ordinal, of)
    }

    /// A message to change: any one, but most often a new one.
    fn one(&mut self, of: &mut Numbers) -> Option<usize> {
        let count = self.held().messages.len();
        let from_end = if of.chance(50) { count } else { 4.min(count) };
        let back = 1 + of.below(from_end);
        count.checked_sub(back)
    }

    /// Puts the reply being written into the chat as far as it is.
    fn write(&mut self) {
        let held = self.held().live.as_ref();
        let (id, epoch) = held.map_or((None, 0), |live| {
            (Some(live.message_id.clone()), live.epoch)
        });
        if let Some(script) = &mut self.script {
            // A call it shares with a stored message can have told whose
            // reply it is.
            if let Some(id) = id.filter(|id| *id != script.id) {
                script.stored = id;
                script.known = true;
            }
            let mut live = script.live();
            live.epoch = epoch;
            self.held().live = Some(live);
        }
        self.pace(30);
    }

    fn pace(&mut self, ms: u64) {
        // The replies were written into the transcript. An update that does
        // nothing has it look at them.
        self.held().apply_alone(Update::NoticesNamed(Vec::new()));
        self.now += Duration::from_millis(ms);
        let chat = &mut self.bench.chat;
        if let (Some(reveal), Some(live)) = (&mut chat.reveal, &chat.held.live) {
            let copy = live.stored_copy(&chat.held.messages);
            if !reveal.of(live) {
                *reveal = Reveal::new(&live.message_id);
                reveal.epoch = live.epoch;
            }
            reveal.observe(live, copy, self.now);
            reveal.step(live, self.now);
            reveal.release(live, copy, chat.live);
        }
    }

    fn begin(&mut self, of: &mut Numbers) {
        self.next += 1;
        let id = format!("r{}", self.next);
        let renamed = of.chance(30);
        let mut parts = parts(&id, &[], of);
        parts.extend(super::made_up::parts(&format!("{id}-more"), &[], of));
        parts.push(json!({"type": "text", "text": "The last words of it"}));
        self.script = Some(Script {
            stored: if renamed {
                format!("s{id}")
            } else {
                id.clone()
            },
            id,
            parts,
            ordered: of.chance(75),
            method: *of.pick(&[ReplyMethod::Text, ReplyMethod::Text, ReplyMethod::Say]),
            begun: 1,
            share: 1,
            seed: of.next(),
            known: false,
        });
        self.held().live = None;
        self.write();
    }

    /// Learns the stored id of the reply being written.
    fn name_reply(&mut self) {
        if let Some(script) = &mut self.script
            && script.id != script.stored
            && !script.known
        {
            script.known = true;
            let id = LiveId {
                live_id: script.id.clone(),
                message_id: script.stored.clone(),
            };
            self.held().apply_alone(Update::LiveIds(vec![id]));
        }
    }

    fn change(&mut self, does: Doing, of: &mut Numbers) {
        match does {
            Doing::Newest => {
                let new = self.at_the_end(of);
                self.bench.turns([new]);
            }
            Doing::OlderPage => {
                let count = 1 + of.below(5) as u64;
                self.first -= count;
                let from = self.first;
                let page: Vec<Message> = (from..from + count)
                    .map(|n| self.some_message(&format!("m{n}"), n, of))
                    .collect();
                // The ones it says are older than all held.
                self.bench.older(page);
            }
            Doing::OlderWords => {
                self.first -= 3;
                let from = self.first;
                let mut page = served(&[]);
                page.messages = (from..from + 3)
                    .map(|n| self.some_message(&format!("m{n}"), n, of))
                    .collect();
                self.held().apply_alone(Update::SimpleOlder(page));
            }
            Doing::Changed => {
                if let Some(at) = self.one(of) {
                    let held = &self.held().messages[at];
                    let (id, ordinal) = (held.message_id.clone(), held.ordinal);
                    let new = self.some_message(&id, ordinal.unwrap_or(1), of);
                    self.bench.turns([new]);
                }
            }
            Doing::Rewritten => {
                let count = self.held().messages.len();
                let from = count - of.below(4).min(count);
                let mut rest: Vec<Message> = self.held().messages[from..].to_vec();
                if !rest.is_empty() && of.chance(50) {
                    let at = of.below(rest.len());
                    let id = rest[at].message_id.clone();
                    let ordinal = rest[at].ordinal.unwrap_or(1);
                    rest[at] = self.some_message(&id, ordinal, of);
                }
                if of.chance(50) {
                    rest.pop();
                }
                rest.push(self.at_the_end(of));
                self.held().apply_alone(Update::Rewritten(rest));
            }
            Doing::LetGo => {
                let mut kept = self.held().messages.clone();
                let gone: Vec<Message> = kept.drain(..of.below(kept.len() + 1)).collect();
                for message in gone {
                    self.held().wakes.remove(&message.message_id);
                    self.held().notice_records.remove(&message.message_id);
                }
                if let Some(first) = kept.first() {
                    self.first = first.ordinal.unwrap_or(self.first);
                }
                self.replace(kept, Value::Null);
            }
            Doing::Gone => {
                if let Some(at) = self.one(of) {
                    let mut messages = self.held().messages.clone();
                    messages.remove(at);
                    self.replace(messages, Value::Null);
                }
            }
            Doing::PutIn => {
                let new = self.at_the_end(of);
                let mut messages = self.held().messages.clone();
                messages.insert(of.below(messages.len() + 1), new);
                self.replace(messages, Value::Null);
            }
            Doing::Moved => {
                if let Some(at) = self.one(of) {
                    let mut messages = self.held().messages.clone();
                    let moved = messages.remove(at);
                    messages.insert(of.below(messages.len() + 1), moved);
                    self.replace(messages, Value::Null);
                }
            }
            Doing::Record => {
                self.bench.written_into = true;
                let theirs: Vec<String> = self
                    .held()
                    .messages
                    .iter()
                    .filter(|message| message.role == Role::User)
                    .map(|message| message.message_id.clone())
                    .collect();
                if !theirs.is_empty() {
                    let id = theirs[of.below(theirs.len())].clone();
                    if of.chance(85) {
                        self.record(&id, of);
                    } else {
                        self.held().wakes.remove(&id);
                    }
                }
            }
            Doing::CameWith => {
                self.bench.written_into = true;
                let call = self.call_key(of);
                if of.chance(85) {
                    self.held().notices.insert(call, riding(of));
                } else {
                    self.held().notices.remove(&call);
                }
            }
            Doing::Page => {
                let messages = self.held().messages.clone();
                let mut said = serde_json::Map::new();
                for message in &messages {
                    if of.chance(60) {
                        said.insert(message.message_id.clone(), json!(of.chance(50)));
                    }
                }
                self.replace(messages, Value::Object(said));
            }
            Doing::Words | Doing::Step => {
                if self.script.as_ref().is_none_or(Script::complete) {
                    if let Some(live) = self.held().live.take() {
                        self.held().finished.push(live);
                    }
                    return self.begin(of);
                }
                if let Some(script) = &mut self.script {
                    if does == Doing::Words && script.share < 8 {
                        script.share += 1;
                    } else if script.begun < script.parts.len() {
                        script.begun += 1;
                        script.share = 1 + of.below(8);
                    } else {
                        script.share = 8;
                    }
                }
                self.write();
            }
            Doing::Stored => {
                let Some(script) = &self.script else { return };
                let whole = script.begun - usize::from(script.share < 8);
                let count = whole - of.below(3).min(whole);
                let parts = script.parts[..count].to_vec();
                let (ordered, seed) = (script.ordered, script.seed);
                let mut copy = stored(&script.stored, &parts, ordered, &mut Numbers(seed));
                self.next += 1;
                copy.ordinal = Some(self.next);
                // Its real id can be known before, with, or after it.
                if of.chance(70) {
                    self.name_reply();
                }
                self.bench.turns([copy]);
                self.pace(30);
            }
            Doing::Named => {
                self.name_reply();
                self.pace(10);
            }
            Doing::NextReply => {
                if let Some(live) = self.held().live.take() {
                    self.held().finished.push(live);
                }
                self.begin(of);
            }
            Doing::Dropped => {
                self.script = None;
                self.held().live = None;
                if of.chance(50) {
                    self.held().finished.clear();
                }
                self.pace(10);
            }
            Doing::Reveal => {
                if self.bench.chat.reveal.is_some() && of.chance(40) {
                    self.bench.chat.reveal = None;
                } else if self.bench.chat.reveal.is_some() {
                    self.pace(400);
                } else if let Some(live) = &self.bench.chat.held.live {
                    self.bench.chat.reveal = Some(Reveal::new(&live.message_id));
                    self.pace(100);
                }
            }
            Doing::Turn => self.bench.chat.live = !self.bench.chat.live,
            Doing::Settings => {
                let chat = &mut self.bench.chat;
                match of.below(6) {
                    0 | 1 => chat.conversation = !chat.conversation,
                    2 => chat.now += DAY,
                    3 => chat.details_say = !chat.details_say,
                    4 => chat.ask_cards = !chat.ask_cards,
                    _ => chat.speaker.push('a'),
                }
            }
            Doing::Name
            | Doing::Standing
            | Doing::Recipient
            | Doing::Mark
            | Doing::Outside
            | Doing::Naming
            | Doing::Everything
            | Doing::Both => {}
        }
    }

    /// Another answer of the app, and whom or what it is about.
    fn learn(&mut self, kind: Kind, of: &mut Numbers) -> String {
        let call = self.call_key(of);
        let chat = &mut self.bench.chat;
        match kind {
            Kind::Name => {
                let agent = of.pick(&AGENTS).to_string();
                if of.chance(80) {
                    let name = of.pick(&["Ada", "Ben"]).to_string();
                    chat.app.names.insert(agent.clone(), name);
                } else {
                    chat.app.names.remove(&agent);
                }
                agent
            }
            Kind::Standing => {
                let ask = of.pick(&ASKS).to_string();
                let ended = |answer: Option<&str>| {
                    Standing::Ended(Ended::Closed {
                        closing: Closing::Answered {
                            at: 7,
                            delivered: true,
                        },
                        answer: answer.map(str::to_owned),
                        options: Vec::new(),
                        form: false,
                    })
                };
                let state = match of.below(10) {
                    0..4 => (Standing::Open, Some(ask)),
                    4 => (Standing::Checking, Some(ask)),
                    5..7 => (ended(Some("Yes, all")), Some(ask)),
                    7 => (ended(None), Some(ask)),
                    8 => (Standing::NotFiled, None),
                    _ => (Standing::Checking, None),
                };
                chat.app.asks.insert(call.clone(), state);
                call
            }
            Kind::Recipient => {
                let found = Recipient {
                    agent: of.pick(&AGENTS).to_string(),
                    message: of.chance(50).then(|| "pm_9".into()),
                };
                chat.app.recipients.insert(call.clone(), found);
                call
            }
            Kind::Mark => {
                let Some(at) = self.one(of) else {
                    return String::new();
                };
                let chat = &mut self.bench.chat;
                let id = chat.held.messages[at].message_id.clone();
                let (dropped, tokens) = (of.chance(50), of.below(3) as u64);
                chat.app.marks(&chat.held, &id, dropped, tokens);
                id
            }
        }
    }

    fn play(&mut self, (does, seed): Op) -> Result<(), String> {
        let of = &mut Numbers(seed);
        let kind = match does {
            Doing::Name => Some(Kind::Name),
            Doing::Standing => Some(Kind::Standing),
            Doing::Recipient => Some(Kind::Recipient),
            Doing::Mark => Some(Kind::Mark),
            _ => None,
        };
        if let Some(kind) = kind {
            let about = self.learn(kind, of);
            self.bench.heard(kind, &[&about, "nobody asks for this"])?;
            return Ok(());
        }
        match does {
            Doing::Outside => {
                for kind in Kind::ALL {
                    self.learn(kind, of);
                }
                self.bench.ask_again(&Kind::ALL)?;
            }
            Doing::Both => {
                for _ in 0..2 {
                    let does = *of.pick(&DOES);
                    self.change(does, of);
                }
                self.bench.update()?;
            }
            Doing::Naming => {
                let held = &self.bench.chat.held.messages;
                let named: Vec<String> = held
                    .iter()
                    .filter(|_| of.chance(30))
                    .map(|message| message.message_id.clone())
                    .chain(["never-heard-of".to_owned()])
                    .collect();
                self.bench.update_naming(named)?;
            }
            Doing::Everything => {
                let changes = Changed {
                    all: true,
                    ..Changed::default()
                };
                let making = &mut self.bench.making;
                let touched = self.bench.chat.seen(|seen| making.update(seen, &changes));
                self.bench.check(&touched)?;
            }
            does => {
                self.change(does, of);
                self.bench.update()?;
            }
        }
        self.bench.note_what_it_holds();
        // Nothing is left to do after a change.
        let touched = self.bench.update()?;
        if !touched.is_empty() || touched.messages + touched.blocks > 0 {
            return Err(format!("a second look found more: {touched:?}"));
        }
        Ok(())
    }
}

/// What the made-up chats held, by name, so that none of them stops holding
/// a question without anyone knowing.
static HELD: Mutex<BTreeSet<&str>> = Mutex::new(BTreeSet::new());

const EVERY_QUESTION: [&str; 16] = [
    "a card found by words alone",
    "a line for an ask asked above",
    "a note under another model's words",
    "a quote that says nothing",
    "a quote that shows",
    "a reply in its message's place",
    "a room named above",
    "a room named twice",
    "a sender told above",
    "a sender told twice",
    "an added entry with its ask",
    "an answer in its ask's card",
    "live words in a message's place",
    "older words above the messages",
    "the newest message's open call",
    "words that may go on",
];

impl Bench {
    fn note_what_it_holds(&self) {
        let making = &self.making;
        let mut held: Vec<&str> = Vec::new();
        let mut note = |holds: bool, what: &'static str| {
            if holds {
                held.push(what);
            }
        };
        let (named, twice) = making.rooms.uses();
        note(named, "a room named above");
        note(twice, "a room named twice");
        let (told, twice) = making.senders.uses();
        note(told, "a sender told above");
        note(twice, "a sender told twice");
        note(making.last_words.is_some(), "words that may go on");
        let writing = self.chat.writing();
        let in_place = |one: &Writing| one.in_place_of.is_some();
        note(
            writing.iter().any(in_place),
            "a reply in its message's place",
        );
        note(
            writing.iter().any(|one| {
                let mut pieces = one.pieces.list.iter();
                in_place(one) && pieces.any(|piece| matches!(piece, Piece::Live { .. }))
            }),
            "live words in a message's place",
        );
        let older = !self.chat.older().is_empty() && !self.chat.held.messages.is_empty();
        note(older, "older words above the messages");
        for piece in making.pieces.values() {
            for unit in piece.units.values() {
                let quotes = unit.told.quotes.iter();
                for (nth, _) in quotes {
                    let shown = &unit.slots[*nth as usize].shown;
                    let shows = matches!(shown, Some(crate::rows::steps::Thing::Item(item))
                        if matches!(&**item, Item::Said(said) if said.quote.is_some()));
                    note(shows, "a quote that shows");
                    note(!shows, "a quote that says nothing");
                }
                for (nth, member) in &unit.told.members {
                    let shown = &unit.slots[*nth as usize].shown;
                    let item = match shown {
                        Some(crate::rows::steps::Thing::Item(item)) => Some(&**item),
                        _ => None,
                    };
                    match (member, item) {
                        (Member::Card { ask, .. }, Some(Item::Ask(card))) => {
                            note(card.stub, "a line for an ask asked above");
                            let found = ask.is_none() && card.wake_words.is_some();
                            note(found, "a card found by words alone");
                        }
                        (Member::Answer(_), None) => note(true, "an answer in its ask's card"),
                        (Member::Added { .. }, Some(Item::AskReply(reply))) => {
                            note(reply.earlier.is_some(), "an added entry with its ask");
                        }
                        _ => {}
                    }
                }
            }
        }
        for item in self.shown() {
            note(
                matches!(&item, Item::Line(line) if line.models.is_some()),
                "a note under another model's words",
            );
        }
        let running = making.parts().iter().any(|part| {
            matches!(&part.what, crate::rows::steps::Thing::Entry(entry)
                if matches!(&**entry, Entry::Call(call) if call.doing.is_some()))
        });
        note(
            running && writing.is_empty(),
            "the newest message's open call",
        );
        HELD.lock().unwrap().extend(held);
    }
}

fn ops(of: &mut Numbers) -> Vec<Op> {
    (0..10 + of.below(30))
        .map(|_| (*of.pick(&DOES), of.next()))
        .collect()
}

/// Plays a chat and says what went wrong, a panic too.
fn play(seed: u64, ops: &[Op]) -> Result<(), String> {
    let mut at = 0;
    catch_unwind(AssertUnwindSafe(|| {
        let mut play = Play::new(seed);
        for op in ops {
            play.play(*op)
                .map_err(|error| format!("change {at}: {error}"))?;
            at += 1;
        }
        Ok(())
    }))
    .unwrap_or_else(|panic| {
        let words = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        Err(format!("change {at} panicked: {}", words.unwrap_or("?")))
    })
}

/// Leaves out changes for as long as the chat still goes wrong.
fn shortest(seed: u64, mut ops: Vec<Op>) -> Vec<Op> {
    let mut at = 0;
    while at < ops.len() {
        let mut fewer = ops.clone();
        fewer.remove(at);
        if play(seed, &fewer).is_err() {
            ops = fewer;
            at = 0;
        } else {
            at += 1;
        }
    }
    ops
}

const CHATS: u64 = 1_500;

#[test]
fn made_up_chats_have_the_parts_made_from_the_top_after_every_change() {
    let chats = std::env::var("CHATS").ok().and_then(|n| n.parse().ok());
    let chats: u64 = chats.unwrap_or(CHATS);
    let threads = 6;
    std::thread::scope(|scope| {
        for first in 0..threads {
            scope.spawn(move || {
                for seed in (first..chats).step_by(threads as usize) {
                    let ops = ops(&mut Numbers(!seed));
                    if play(seed, &ops).is_err() {
                        let ops = shortest(seed, ops);
                        let error = play(seed, &ops).unwrap_err();
                        panic!("seed {seed}, a shortest list that fails: {ops:x?}\n{error}");
                    }
                }
            });
        }
    });
    assert_eq!(
        HELD.lock().unwrap().iter().copied().collect::<Vec<_>>(),
        EVERY_QUESTION
    );
}
