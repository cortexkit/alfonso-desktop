//! Replay the two Chat Views watches independently. A final screenshot can't
//! detect a message disappearing between a step being saved and its tools
//! finishing, or the same calls moving twice and ending in the right order.

use super::*;
use crate::source::connection::testing::LinkControl;
use alfonso_core::wire::transcript::{self, Held, Readable, Update, WatchSeq};
use serde_json::{Value, json};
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
    watch: WatchSeq,
    held: Option<Held>,
    pictures: gpu::Pictures,
}

impl Replay {
    pub(super) fn new(harness: &str, runner: &str, session: &str, page: &[u8]) -> Self {
        Self::start(harness, runner, session, Some(page), HEIGHT)
    }

    /// Whether words that arrived still have to appear, at the pace of the
    /// real clock.
    pub(super) fn words_appear(&self) -> bool {
        let state = &self.rt.state;
        let live = state.data.transcripts.of(&self.key);
        let live = live.and_then(|transcript| transcript.live.as_ref());
        let reveal = state.chats[&state.model.agents[0].id].reveal().0;
        reveal
            .zip(live)
            .is_some_and(|(reveal, live)| reveal.of(live) && reveal.running(live))
    }

    /// A chat only now put on screen, whose newest page is still being read.
    pub(super) fn opening(harness: &str, runner: &str, session: &str) -> Self {
        Self::start(harness, runner, session, None, HEIGHT)
    }

    /// In a window so low that a few rows fill the chat, so that whatever
    /// arrives has something to push.
    pub(super) fn low(harness: &str, runner: &str, session: &str, page: &[u8]) -> Self {
        Self::start(harness, runner, session, Some(page), 460)
    }

    fn start(harness: &str, runner: &str, session: &str, page: Option<&[u8]>, height: u32) -> Self {
        let pictures = gpu::Pictures::sized(WIDTH, height);
        let mut rt = window_of((WIDTH as f32, height as f32));
        let agent = rt.state.model.agents[0].id.clone();
        if page.is_none() {
            // The window's sample chat would stand there meanwhile.
            rt.update(|s, _| {
                s.chats.remove(&agent);
            });
        }
        let (live, link) = LinkControl::start();
        let key = (harness.to_owned(), session.to_owned());
        let page = page.map(|page| transcript::page(page).unwrap());
        let held = page.as_ref().map(|page| {
            assert!(page.unreadable.is_empty());
            Held::replay_from(page)
        });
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
            s.data.transcripts.acquire(&key, page.is_none());
            if let Some(page) = page {
                s.data.transcripts.apply_test(&key, Update::Page(page));
                let held = Update::Held(held.clone());
                s.data.transcripts.apply_test(&key, held);
            }
            s.data
                .transcripts
                .apply_test(&key, Update::Readable(Readable::Ready));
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
            watch: WatchSeq::default(),
            held,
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

    pub(super) fn page(&mut self, body: &[u8]) {
        let page = transcript::page(body).unwrap();
        let held = Held::replay_from(&page);
        self.held = Some(held.clone());
        self.rt.update(|s, _| {
            let chats = &mut s.data.transcripts;
            for update in [Update::Page(page), Update::Held(Some(held))] {
                chats.apply_test(&self.key, update);
            }
            // A page waits until it is known what woke the Fonso for each
            // message. Nothing did here.
            let now = Instant::now();
            while let Some(asked) = chats.begin_wakes(&self.key, now) {
                chats.apply_wakes(&self.key, &asked, Ok(Default::default()), now);
            }
        });
    }

    pub(super) fn display(&mut self, body: &[u8]) {
        let delivery = self.watch.receive(body).unwrap();
        assert!(!delivery.recover);
        let update = Update::Display(delivery.notice.expect("display notice"));
        self.rt
            .update(|s, _| s.data.transcripts.apply_test(&self.key, update));
    }

    pub(super) fn history(&mut self, body: &[u8]) {
        let batch = self.held.as_mut().unwrap().replay_notice(body);
        assert!(!batch.is_empty());
        self.rt.update(|s, _| {
            for update in batch {
                s.data.transcripts.apply_test(&self.key, update);
            }
        });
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

fn step(include_message: bool, complete: bool) -> Value {
    let mut parts = vec![];
    if include_message {
        let mut message = json!({"type":"message","text":REPLY,"callId":"s","callKey":"step:s","partIndex":0,"partKey":"0"});
        if !complete {
            message["pending"] = true.into();
        }
        parts.push(message);
    }
    for (i, (tool, input)) in tools().into_iter().enumerate() {
        let mut part = json!({"type":"tool","callId":format!("c{i}"),"callKey":format!("step:c{i}"),"tool":tool,"partIndex":i+1,"partKey":(i+1).to_string(),"arguments":input.to_string(),"input":input,"startedAtMs":1000});
        if complete {
            part["finishedAtMs"] = json!(FINISHED[i]);
            part["outputBytes"] = json!(48);
        }
        parts.push(part);
    }
    json!({"messageId":"step","ordinal":2,"role":"assistant","replyMethod":"say","parts":parts,"createdAtMs":1000,"completedAtMs":1000})
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Tape {
    harness: String,
    runner: String,
    session: String,
    page: Value,
    anchors: Vec<pixels::Anchor>,
    events: Vec<Event>,
}

#[derive(serde::Deserialize)]
struct Event {
    name: String,
    /// By the last frame for this notice the first `shown` anchors must be
    /// present. Otherwise a window that only paints the final result passes.
    shown: usize,
    #[serde(flatten)]
    source: Feed,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Feed {
    Display(Value),
    Transcript(Value),
}

fn run(tape: Tape, out: Option<std::path::PathBuf>) -> Vec<String> {
    let mut replay = Replay::new(
        &tape.harness,
        &tape.runner,
        &tape.session,
        &serde_json::to_vec(&tape.page).unwrap(),
    );
    assert!(!tape.events.is_empty());
    assert_eq!(tape.events.last().unwrap().shown, tape.anchors.len());
    let mut check = pixels::Check::new(tape.anchors, out);
    for (index, event) in tape.events.into_iter().enumerate() {
        match event.source {
            Feed::Display(body) => replay.display(&serde_json::to_vec(&body).unwrap()),
            Feed::Transcript(body) => replay.history(&serde_json::to_vec(&body).unwrap()),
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

/// A separate input file lets exact Chat Views recordings run through
/// the same assertions without committing private chat history.
#[test]
#[ignore = "requires a synthetic Chat Views recording in CHAT_REPLAY"]
fn recording() {
    let path = std::env::var_os("CHAT_REPLAY").expect("CHAT_REPLAY");
    let tape = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let failures = run(tape, Some("out/recording".into()));
    assert!(failures.is_empty(), "{failures:#?}");
}

fn sample(include_message: bool) -> Tape {
    let page = json!({"result":{"messages":[{"messageId":"question","ordinal":1,"role":"user","parts":[{"type":"text","text":QUESTION}]}],"activity":"busy","version":"v1"}});
    let mut notices = vec![
        ("start", json!({"seq":1,"frame":{"kind":"display_gap"}})),
        (
            "live",
            json!({"seq":2,"frames":[{"seq":2,"frame":{"kind":"display","sessionID":"sample","messageID":"step","partType":"message","callId":"s","callKey":"step:s","chunk":REPLY}}]}),
        ),
    ];
    for (i, (tool, input)) in tools().into_iter().enumerate() {
        let seq = i + 3;
        notices.push(("call",json!({"seq":seq,"frames":[{"seq":seq,"frame":{
            "kind":"tool","sessionID":"sample","messageID":"step","callId":format!("c{i}"),
            "callKey":format!("step:c{i}"),"phase":"running","tool":tool,"input":input,"startedAtMs":1000
        }}]})));
    }
    notices.push((
        "saved",
        json!({"claim":"matched","vouchedFromMessageId":"question","newTurns":[step(include_message,false)]}),
    ));
    // Board and the short command finish before the long command. A row
    // already drawn in call order must not switch to completion order.
    for (n, i) in [3, 0, 2, 1].into_iter().enumerate() {
        let (tool, input) = tools()[i].clone();
        let seq = n + 7;
        notices.push((
            "finish",
            json!({"seq":seq,"frames":[{"seq":seq,"frame":{
                "kind":"tool","sessionID":"sample","messageID":"step","callId":format!("c{i}"),
                "callKey":format!("step:c{i}"),"phase":"answered","tool":tool,"input":input,
                "startedAtMs":1000,"finishedAtMs":FINISHED[i],"outputBytes":48
            }}]}),
        ));
    }
    notices.push((
        "results",
        json!({"claim":"diverged","resync":{"messages":[step(true,true)]}}),
    ));
    notices.push((
        "end",
        json!({"seq":11,"frames":[{"seq":11,"frame":{"kind":"display_end"}}]}),
    ));
    let events = notices
        .into_iter()
        .enumerate()
        .map(|(i, (name, body))| Event {
            name: name.into(),
            shown: (i + 1).min(6),
            source: if body.get("claim").is_some() {
                Feed::Transcript(body)
            } else {
                Feed::Display(body)
            },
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
        harness: "broca".into(),
        runner: "broca".into(),
        session: "sample".into(),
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
    let mut events = vec![tape.events.remove(0)];
    let mut rest = REPLY;
    for (n, chunk) in ["You’re right.", " I will check", " the machine first."]
        .into_iter()
        .enumerate()
    {
        rest = rest.strip_prefix(chunk).unwrap();
        let seq = n + 2;
        events.push(Event{name:"words".into(),shown:2,source:Feed::Display(json!({
            "seq":seq,"frames":[{"seq":seq,"frame":{"kind":"display","sessionID":"sample",
            "messageID":"step","partType":"message","callId":"s","callKey":"step:s","chunk":chunk}}]
        }))});
    }
    assert!(rest.is_empty());
    events.push(Event {
        name: "save".into(),
        shown: 2,
        source: Feed::Transcript(json!({
            "claim":"matched","vouchedFromMessageId":"question","newTurns":[{
                "messageId":"step","ordinal":2,"role":"assistant","replyMethod":"say",
                "parts":[{"type":"message","callId":"s","callKey":"step:s","text":REPLY}]
            }]
        })),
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

#[test]
fn swapping_two_parallel_calls_is_visible_even_when_their_text_survives() {
    let mut tape = sample(true);
    let Feed::Transcript(saved) = &mut tape
        .events
        .iter_mut()
        .find(|e| e.name == "saved")
        .unwrap()
        .source
    else {
        unreachable!()
    };
    saved["newTurns"][0]["parts"]
        .as_array_mut()
        .unwrap()
        .swap(2, 3);
    let errors = run(tape, None);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("saved.") && e.contains("out of order")),
        "{errors:?}"
    );
}
