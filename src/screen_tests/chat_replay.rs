//! Plays what a chat's list says of a step, one thing after the other. A final
//! screenshot can't detect a message disappearing between a step being saved and its
//! tools finishing, or the same calls moving twice and ending in the right order.

use super::*;
use crate::source::connection::testing::LinkControl;
use alfonso_core::wire::transcript;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Instant;

mod pixels;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 960;
const FINISHED: [u64; 4] = [1034, 21535, 3147, 1028];
const QUESTION: &str = "Is the test machine ready?";
const REPLY: &str = "You’re right. I will check the machine first.";
const LABELS: [&str; 4] = [
    "Closed the ask",
    "Resuming the test machine",
    "Reading the configuration",
    "Read the board",
];

pub(super) struct Replay {
    pub(super) rt: Runtime<App>,
    key: transcript::Key,
    _link: LinkControl,
    /// The step that is being written: its name and its blocks by their numbers.
    step: (String, BTreeMap<u64, Value>),
    pictures: gpu::Pictures,
}

impl Replay {
    pub(super) fn new(harness: &str, runner: &str, session: &str, page: &[u8]) -> Self {
        Self::start(harness, runner, session, page, HEIGHT)
    }

    /// In a window so low that a few rows fill the chat, so that whatever
    /// arrives has something to push.
    pub(super) fn low(harness: &str, runner: &str, session: &str, page: &[u8]) -> Self {
        Self::start(harness, runner, session, page, 460)
    }

    fn start(harness: &str, runner: &str, session: &str, page: &[u8], height: u32) -> Self {
        let pictures = gpu::Pictures::sized(WIDTH, height);
        let mut rt = window_of((WIDTH as f32, height as f32));
        // Every row that is kept is built again and compared.
        rt.verify_memos(rune::memo::MemoVerifyMode::STRICT);
        let agent = rt.state.model.agents[0].id.clone();
        let (live, link) = LinkControl::start();
        let key = (harness.to_owned(), session.to_owned());
        let page = crate::chat::scenes::reply(page);
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            s.data.residences.rows.insert(
                agent.clone(),
                serde_json::from_value(json!({
                    "agentId":agent,"activity":"busy",
                    "residence":{"harness":harness,"session":session,"state":"active"}
                }))
                .unwrap(),
            );
            s.data
                .runners
                .answered(key.clone(), Ok(Some(runner.into())), None, Instant::now());
            s.data.hold_chat_page(&key, &page);
            s.chat_pick(s.windows.first_id(), &agent, Level::Everything);
            *s.live = Some(live);
        });
        // What a chat shows is compared here, and not how it gets there.
        quiet_motion(&mut rt);
        settle(&mut rt, 8);
        Self {
            rt,
            key,
            _link: link,
            step: Default::default(),
            pictures,
        }
    }

    /// Lets the rows move as they do in a window, for a test that follows
    /// them.
    pub(super) fn moving(mut self) -> Self {
        crate::chat::pane::ARRIVALS_GLIDE.set(true);
        self.rt.set_system_reduced_motion(false);
        settle(&mut self.rt, 4);
        self
    }

    /// The runner writes on, by its own events: a block begins, words come, a call
    /// runs or has ended. The list then has the whole step as far as it is written.
    pub(super) fn display(&mut self, frames: &[Value]) {
        for frame in frames {
            let (name, blocks) = &mut self.step;
            if let Some(message) = frame["messageID"].as_str()
                && name != message
            {
                (*name, *blocks) = (message.to_owned(), BTreeMap::new());
            }
            let order = frame["order"].as_u64().unwrap_or_default();
            match frame["kind"].as_str().expect("an event has its kind") {
                // The step is sent again from its start.
                "display_gap" => blocks.clear(),
                // A call has nothing to show before it runs.
                "block" if frame["blockKind"] == "tool" => {}
                "block" => {
                    let block = json!({"type": frame["blockKind"], "order": order, "text": ""});
                    blocks.entry(order).or_insert(block);
                }
                "display" => {
                    let block = blocks.get_mut(&order).expect("its block began");
                    let words = format!(
                        "{}{}",
                        block["text"].as_str().unwrap(),
                        frame["chunk"].as_str().unwrap()
                    );
                    block["text"] = words.into();
                }
                "tool" => {
                    let mut block = frame.clone();
                    block["type"] = "tool".into();
                    block["arguments"] = frame["input"].to_string().into();
                    blocks.insert(order, block);
                }
                other => panic!("no event of a runner is a {other}"),
            }
        }
        let (name, blocks) = &self.step;
        if name.is_empty() {
            return;
        }
        let row = json!({
            "messageId": name, "role": "assistant", "parts": blocks.values().collect::<Vec<_>>(),
        });
        self.writes(&row);
    }

    /// The Fonso begins to work, or rests.
    pub(super) fn works(&mut self, works: bool) {
        self.rt.update(|s, _| s.data.chat_works(&self.key, works));
    }

    /// The list has this of the step that is being written.
    pub(super) fn writes(&mut self, row: &Value) {
        self.rt.update(|s, _| s.data.chat_writes(&self.key, row));
    }

    /// These steps are stored, in this form.
    pub(super) fn stores(&mut self, rows: &[Value]) {
        let page = json!({"messages": rows}).to_string();
        let messages = transcript::page_messages(page.as_bytes());
        self.rt
            .update(|s, _| s.data.chat_stores(&self.key, &messages));
    }
}

/// Synthetic counterparts of calls in a single parallel step. Tool inputs
/// are display data: this window has no connection to a real runner.
fn tools() -> [(&'static str, Value); 4] {
    [
        ("ask", json!({"action":"dismiss","id":"demo"})),
        ("bash", json!({"description":LABELS[1],"command":"example"})),
        ("bash", json!({"description":LABELS[2],"command":"example"})),
        ("board", json!({"verb":"show"})),
    ]
}

/// The step as it is stored, with the calls that have `ended`, by their places.
fn step(include_message: bool, ended: &[usize]) -> Value {
    let mut parts = vec![];
    if include_message {
        let mut message = json!({"type":"message","text":REPLY,"callId":"s","callKey":"step:s","partIndex":0,"partKey":"0"});
        if ended.len() < tools().len() {
            message["pending"] = true.into();
        }
        parts.push(message);
    }
    for (i, (tool, input)) in tools().into_iter().enumerate() {
        let mut part = json!({"type":"tool","callId":format!("c{i}"),"callKey":format!("step:c{i}"),"tool":tool,"partIndex":i+1,"partKey":(i+1).to_string(),"arguments":input.to_string(),"input":input,"startedAtMs":1000});
        if ended.contains(&i) {
            part["finishedAtMs"] = json!(FINISHED[i]);
            part["outputBytes"] = json!(48);
        }
        parts.push(part);
    }
    json!({"messageId":"step","ordinal":2,"role":"assistant","replyMethod":"say","parts":parts,"createdAtMs":1000,"completedAtMs":1000})
}

struct Tape {
    page: Value,
    anchors: Vec<pixels::Anchor>,
    events: Vec<Event>,
}

struct Event {
    name: String,
    /// By the last frame after it the first `shown` anchors must be present.
    /// Otherwise a window that only paints the final result passes.
    shown: usize,
    source: Feed,
}

enum Feed {
    Writes(Value),
    Stores(Value),
}

impl Tape {
    fn opened(&self) -> Replay {
        let page = self.page.to_string();
        Replay::new("broca", "broca", "sample", page.as_bytes())
    }
}

fn run(tape: Tape, out: Option<std::path::PathBuf>) -> Vec<String> {
    let mut replay = tape.opened();
    assert!(!tape.events.is_empty());
    assert_eq!(tape.events.last().unwrap().shown, tape.anchors.len());
    let mut check = pixels::Check::new(tape.anchors, out);
    for (index, event) in tape.events.into_iter().enumerate() {
        match event.source {
            Feed::Writes(row) => replay.writes(&row),
            Feed::Stores(row) => replay.stores(&[row]),
        }
        // Inspect the first paint, the next layout and two quiet frames. Do
        // not wait for the desired text: that would miss a one-frame hole.
        for n in 0..4 {
            replay.rt.frame(1. / 60.);
            let pixels = replay.pictures.capture(&mut replay.rt);
            check.observe(
                &format!("{index}:{}.{n}", event.name),
                &replay.rt.elements(),
                pixels,
                if n == 3 { event.shown } else { 0 },
            );
        }
    }
    check.finish()
}

/// A step with a message and four calls side by side. It is stored while the calls
/// run. Where `include_message` is false, that copy lacks the message.
fn sample(include_message: bool) -> Tape {
    let page = json!({"result":{"messages":[{"messageId":"question","ordinal":1,"role":"user","parts":[{"type":"text","text":QUESTION}]}],"activity":"busy","version":"v1"}});
    let parts = step(true, &[])["parts"].as_array().unwrap().clone();
    let written = |many: usize| {
        json!({"messageId": "step", "role": "assistant", "replyMethod": "say",
            "parts": parts[..many]})
    };
    let mut events = vec![("live", Feed::Writes(written(1)))];
    events.extend((2..=parts.len()).map(|many| ("call", Feed::Writes(written(many)))));
    events.push(("saved", Feed::Stores(step(include_message, &[]))));
    // Board and the short command finish before the long command. A row
    // already drawn in call order must not switch to completion order.
    let order = [3, 0, 2, 1];
    for ended in 1..order.len() {
        let stored = step(include_message, &order[..ended]);
        events.push(("finish", Feed::Stores(stored)));
    }
    events.push(("results", Feed::Stores(step(true, &order))));
    events.push(("end", Feed::Stores(step(true, &order))));
    let events = events.into_iter().enumerate();
    let events = events
        .map(|(i, (name, source))| Event {
            name: name.into(),
            shown: (i + 2).min(6),
            source,
        })
        .collect();
    let mut anchors = vec![
        pixels::Anchor::Text(QUESTION.into()),
        pixels::Anchor::Text(REPLY.into()),
    ];
    anchors.extend(
        LABELS
            .iter()
            .enumerate()
            .map(|(i, title)| pixels::Anchor::Call {
                message: "step".into(),
                id: format!("c{i}"),
                title: (*title).into(),
            }),
    );
    Tape {
        page,
        anchors,
        events,
    }
}

#[test]
fn parallel_handoff() {
    let failures = run(
        sample(true),
        std::env::var_os("CHAT_FRAMES").map(Into::into),
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn words_append_without_repainting_earlier_words() {
    let mut tape = sample(true);
    tape.anchors[1] = pixels::Anchor::Growing(REPLY.into());
    let mut events = Vec::new();
    let step = |words: &str| {
        json!({"messageId": "step", "role": "assistant", "replyMethod": "say", "parts": [
            {"type": "message", "callId": "s", "callKey": "step:s", "text": words}]})
    };
    let mut words = String::new();
    for chunk in ["You’re right.", " I will check", " the machine first."] {
        words.push_str(chunk);
        events.push(Event {
            name: "words".into(),
            shown: 2,
            source: Feed::Writes(step(&words)),
        });
    }
    assert_eq!(words, REPLY);
    let mut saved = step(REPLY);
    saved["ordinal"] = 2.into();
    events.push(Event {
        name: "save".into(),
        shown: 2,
        source: Feed::Stores(saved),
    });
    tape.anchors.truncate(2);
    tape.events = events;
    let errors = run(tape, None);
    assert!(errors.is_empty(), "{errors:?}");
}

/// A control with the same final picture as the good feed. The intermediate
/// copy omits the message and a later rewrite restores it.
#[test]
fn a_missing_message_cannot_hide_behind_a_correct_final_picture() {
    let errors = run(
        sample(false),
        std::env::var_os("CHAT_BROKEN").map(Into::into),
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("saved.") && e.contains(&format!("lost {REPLY}"))),
        "{errors:?}"
    );
    assert!(
        !errors.iter().any(|e| e.contains("end.0: lost")),
        "the final message never returned"
    );
}
