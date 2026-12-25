//! The ordered display feed as the person reads it: Chat Views'
//! `phone-reader-ordered-v6` samples, and cases built from frames shaped
//! like them, replayed through the watch's numbering, the transcript, the
//! reveal and the window's chat, read back as the chat's rows in order,
//! while the reply reveals and at rest.

use super::*;
use crate::chat::items::{Entry, Item, Trailing};
use alfonso_core::wire::{
    residence::Activity,
    transcript::{
        Admitted, LastRun, Message, Page, Readable, UNMATCHED_GRACE, Update, WatchSeq, display,
        page,
    },
};
use serde_json::{Value, json};

#[path = "chat_order_tests/arrival.rs"]
mod arrival;
#[path = "chat_order_tests/declared.rs"]
mod declared;
#[path = "chat_order_tests/named_calls.rs"]
mod named_calls;
#[path = "chat_order_tests/plain.rs"]
mod plain;

#[test]
fn normal_words_stay_in_chat_before_and_after_the_turn_report() {
    for level in Level::ALL {
        for final_text in [true, false] {
            for (method, saved_extra, end_first) in [
                ("text", false, true),
                ("text", true, true),
                ("text", false, false),
                ("text", true, false),
                ("unknown", false, true),
                ("unknown", true, false),
                ("say", false, true),
            ] {
                let mut r = Reading::new();
                r.app.set_chat_level(crate::state::FIRST, 2, Some(level));
                r.watch(&notices("anthropic")[..1]);
                let mut frame = json!({"kind":"display","messageID":"m","partType":"text","order":0,"chunk":"Visible words. "});
                let mut saved = json!({"messageId":"m","ordinal":2,"role":"assistant","parts":[{"type":"text","order":0,"text":if saved_extra {"Visible words. Saved suffix."}else{"Visible words. "}}]});
                if method != "unknown" {
                    frame["replyMethod"] = json!(method);
                    saved["replyMethod"] = json!(method);
                }
                r.watch(&[numbered(
                    2,
                    json!([{"kind":"block","messageID":"m","order":0,"blockKind":"text"},frame]),
                )]);
                let mut seen = vec![("live", r.drawn())];
                if end_first {
                    r.watch(&[numbered(4, json!([{"kind":"display_end"}]))]);
                    seen.push(("end", r.drawn()));
                }
                let saved = rows(json!([saved]));
                assert_eq!(saved.len(), 1);
                r.update(Update::Turns(saved));
                r.poll();
                seen.push(("saved", r.drawn()));
                r.rest();
                seen.push(("settled", r.drawn()));
                if !end_first {
                    r.watch(&[numbered(4, json!([{"kind":"display_end"}]))]);
                    seen.push(("end", r.drawn()));
                }
                assert_eq!(
                    r.app.data.transcripts.of(&r.key).unwrap().turn_said("m"),
                    None
                );
                if method == "unknown" {
                    let chat = r.app.data.transcripts.of(&r.key).unwrap();
                    r.update(chat.speech_report_for_test("m", !final_text));
                    assert_eq!(
                        r.app.data.transcripts.of(&r.key).unwrap().turn_said("m"),
                        Some(!final_text)
                    );
                } else {
                    use alfonso_core::wire::transcript::TurnEnd;
                    let chat = r.app.data.transcripts.of(&r.key).unwrap();
                    assert_eq!(chat.turn_end("m"), TurnEnd::Unknown);
                    r.update(chat.report_for_probe("m", None, final_text));
                    assert_eq!(
                        r.app.data.transcripts.of(&r.key).unwrap().turn_end("m"),
                        if final_text {
                            TurnEnd::Ended
                        } else {
                            TurnEnd::NotEnded
                        }
                    );
                }
                r.rest();
                seen.push(("reported", r.drawn()));
                let saved_words = if saved_extra {
                    "words Visible words. Saved suffix."
                } else {
                    "words Visible words."
                };
                if method == "text" {
                    for (stage, rows) in &seen {
                        assert!(
                            rows == &["words Visible words."] || rows == &[saved_words],
                            "{level:?} {stage} {seen:?}"
                        );
                    }
                    assert_eq!(r.drawn(), [saved_words]);
                } else if matches!(level, Level::Conversation | Level::Activity) {
                    assert!(
                        seen[..seen.len() - 1]
                            .iter()
                            .all(|(_, rows)| rows.is_empty()),
                        "unconfirmed text appeared: {level:?} {seen:?}"
                    );
                    if method == "say" {
                        assert!(
                            seen.iter().all(|(_, rows)| rows.is_empty()),
                            "{level:?} {seen:?}"
                        );
                    } else if final_text {
                        assert_eq!(r.drawn(), [saved_words]);
                    } else {
                        assert!(r.drawn().is_empty());
                    }
                }
            }
        }
    }
}

const QUESTION: &str = r#"{"result": {"messages": [
    {"messageId": "question", "ordinal": 1, "role": "user", "parts": [{"type": "text", "text": "Which order?"}]}
]}}"#;

/// A sample of `phone-reader-ordered-v6`, by its file name.
fn sample(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/fixtures/phone-reader-ordered-v6/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The watch notices a case's samples recorded, in order.
fn notices(case: &str) -> Vec<Vec<u8>> {
    (2..10)
        .map(|n| format!("{case}-0{n}-watch-notice.json"))
        .take_while(|name| {
            std::path::Path::new(&format!(
                "{}/fixtures/phone-reader-ordered-v6/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .exists()
        })
        .map(|name| sample(&name))
        .collect()
}

/// The stored messages of a case's page.
fn stored(name: &str) -> Vec<Message> {
    page(&sample(name)).unwrap().messages
}

/// The harness a case's watch was recorded on, as its request names it.
fn harness_of(case: &str) -> String {
    let request: Value = serde_json::from_slice(&sample(&format!(
        "{case}-01-session.display_watch.request.json"
    )))
    .unwrap();
    request["params"]["harness"].as_str().unwrap().to_owned()
}

/// A case's stored page, as a page read hands it to the transcript.
fn page_of(case: &str) -> Page {
    let read = page(&sample(&format!("{case}-page.json"))).unwrap();
    assert!(!read.messages.is_empty(), "{case}: the page holds no rows");
    read
}

/// Messages read from `rows`, as a page carries them.
fn rows(rows: Value) -> Vec<Message> {
    page(json!({"result": {"messages": rows}}).to_string().as_bytes())
        .unwrap()
        .messages
}

/// A notice of `frames`, numbered from `from` in the recordings' ring.
fn numbered(from: u64, frames: Value) -> Vec<u8> {
    let frames: Vec<Value> = frames
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(n, frame)| json!({"seq": from + n as u64, "frame": frame}))
        .collect();
    let last = from + frames.len() as u64 - 1;
    json!({"seq": last, "ring": "@RING@", "frames": frames})
        .to_string()
        .into_bytes()
}

/// Each notice of `body` split into notices of one frame each, so every
/// prefix of the stream can be read.
fn one_by_one(body: &[u8]) -> Vec<Vec<u8>> {
    let notice: Value = serde_json::from_slice(body).unwrap();
    match notice.get("frames").and_then(Value::as_array) {
        Some(frames) => frames
            .iter()
            .map(|one| {
                let mut split = json!({"seq": one["seq"], "ring": notice["ring"], "frames": [one]});
                if let Some(mode) = notice.get("mode") {
                    split["mode"] = mode.clone();
                }
                split.to_string().into_bytes()
            })
            .collect(),
        None => vec![body.to_vec()],
    }
}

/// What a row says, for comparing orders: the words of a passage, a
/// `say` message or a reply; a call, and whether it runs; a message card
/// and its words; the person's words.
fn labels(items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Work { entries, .. } => out.extend(entries.iter().map(entry_label)),
            Item::Said(said) | Item::Reply(said) => out.push(format!("words {}", said.markdown)),
            Item::Commentary { text, .. } => out.push(format!("words {text}")),
            Item::Message(card) => out.push(format!("card {}", card.text)),
            Item::Arrivals(block) => {
                out.extend(block.rows.iter().map(|row| format!("arrival {}", row.text)))
            }
            Item::User(user) => out.push(format!("user {}", user.text)),
            Item::Line(_) => {}
            other => out.push(format!("{other:?}").chars().take(20).collect()),
        }
    }
    out
}

/// What one piece of work says, as [`labels`] words it.
fn entry_label(entry: &Entry) -> String {
    match entry {
        Entry::Call(call) => match call.trailing {
            Some(Trailing::Running { .. }) => "call running".to_string(),
            _ => "call".to_string(),
        },
        Entry::Reasoning(thought) => format!("thinking {}", thought.text),
        _ => "work".into(),
    }
}

/// Whether `later` shows what `earlier` showed, at the same places: each
/// row the same or grown, a call the same call whether or not it still
/// runs, and nothing new above what showed.
fn grows_in_place(earlier: &[String], later: &[String]) -> bool {
    earlier.len() <= later.len()
        && earlier.iter().zip(later).all(|(was, now)| {
            was == now
                || (was.starts_with("call") && now.starts_with("call"))
                || (was.split_once(' ').map(|(kind, _)| kind)
                    == now.split_once(' ').map(|(kind, _)| kind)
                    && now.starts_with(was.as_str()))
        })
}

/// A window showing one Alfonso's chat, at a clock the test moves.
struct Reading {
    app: App,
    agent: String,
    key: Key,
    now: Instant,
    seq: WatchSeq,
    /// What the chat showed after each poll, in order, each change once.
    seen: Vec<Vec<String>>,
}

impl Reading {
    fn new() -> Self {
        Self::on("broca")
    }

    /// A window showing the chat of a session on `harness`, the runner a
    /// recording was made on.
    fn on(harness: &str) -> Self {
        let mut app = App::with_config(
            Options {
                sample: true,
                ..Options::default()
            },
            None,
            true,
        );
        let agent = app.model.agents[0].id.clone();
        let key: Key = (harness.into(), "alfonso:head".into());
        app.data.residences.rows.insert(agent.clone(), serde_json::from_value(json!({
            "agentId": agent, "activity": "busy", "residence": {"harness": key.0, "session": key.1, "state": "active"}
        })).unwrap());
        app.show_alone(agent.clone());
        app.chats.remove(&agent);
        *app.opens_at = Level::Everything;
        let mut reading = Self {
            app,
            agent,
            key,
            now: Instant::now(),
            seq: WatchSeq::default(),
            seen: Vec::new(),
        };
        let question: Page = page(QUESTION.as_bytes()).unwrap();
        reading.update(Update::Page(question));
        reading.update(Update::Readable(Readable::Ready));
        reading.update(Update::Activity(Activity::Busy));
        reading.rest();
        reading.seen.clear();
        reading
    }

    fn update(&mut self, update: Update) {
        self.app.data.transcripts.apply_test(&self.key, update);
        let transcripts = &mut self.app.data.transcripts;
        while let Some(asked) = transcripts.begin_wakes(&self.key, self.now) {
            transcripts.apply_wakes(&self.key, &asked, Ok(Default::default()), self.now);
        }
    }

    /// A watch notice, numbered as the watch reads it. Whether the watch
    /// would start over.
    fn notice(&mut self, body: &[u8]) -> bool {
        let Admitted { notice, recover } = self.seq.admit(display(body).unwrap());
        if let Some(notice) = notice {
            self.update(Update::Display(notice));
        }
        self.poll();
        recover
    }

    /// Every notice, each followed by the chat coming to rest.
    fn watch(&mut self, notices: &[Vec<u8>]) {
        for body in notices {
            assert!(!self.notice(body), "the watch started over");
            self.rest();
        }
    }

    /// A watch opened again: its numbers start afresh.
    fn reopen(&mut self) {
        self.seq = WatchSeq::default();
    }

    /// One poll of the window, a frame's time after the last.
    fn poll(&mut self) {
        self.now += Duration::from_millis(16);
        let shown = self.app.shown_chats(crate::state::FIRST);
        let waiting = HashSet::new();
        self.app
            .fill_chats_at(&shown, &waiting, Some(self.now), false);
        // The shared transcript doesn't own keyboard selection. Rebuild the
        // pane's actual keyboard stops after each poll, as the window does.
        self.app.sync_chat_panes(crate::state::FIRST);
        let now = self.shows();
        if self.seen.last() != Some(&now) {
            self.seen.push(now);
        }
    }

    /// Polls until the reveal has shown all it can.
    fn rest(&mut self) {
        for _ in 0..300 {
            self.poll();
        }
    }

    fn pane(&self) -> &PaneChat {
        self.app
            .chat_reader(crate::state::FIRST, 2, &self.agent)
            .unwrap()
    }

    fn pick_call(&mut self, target: &str) {
        let last = self
            .pane()
            .last_stop(|kind| matches!(kind, alfonso_core::panes::chat_ring::Kind::Call { .. }));
        assert_eq!(last, Some(target), "not a keyboard stop in the chat pane");
        self.app
            .pick_chat_ring(crate::state::FIRST, 2, &self.agent, Some(target.to_owned()));
        assert_eq!(self.pane().ringed(), Some(target));
    }

    /// What the chat shows now, row by row, the person's question aside.
    fn shows(&self) -> Vec<String> {
        let items = self.app.chats[&self.agent].projected().0;
        labels(items)
            .into_iter()
            .filter(|label| label != "user Which order?")
            .collect()
    }

    /// What the pane draws now, row by row, labelled as [`labels`] labels
    /// items, the person's question aside: the rows the list lays out, not
    /// the items they are made from.
    fn drawn(&self) -> Vec<String> {
        use crate::chat::rows::What;
        let mut out = Vec::new();
        for row in self.pane().drawn_rows() {
            match &row.what {
                What::Item(item) => out.extend(labels(std::slice::from_ref(&**item))),
                What::Entry(entry) => out.push(entry_label(entry)),
                What::Line { .. } => out.push("stretch".into()),
                What::Now(_) | What::End => {}
            }
        }
        out.retain(|label| label != "user Which order?");
        out
    }

    /// Whether every change the chat showed kept what showed before at its
    /// place.
    fn grew_in_place(&self) -> bool {
        self.seen
            .windows(2)
            .all(|pair| grows_in_place(&pair[0], &pair[1]))
    }
}

/// What a fresh chat holding only `messages` shows.
fn stored_view(messages: Vec<Message>) -> Vec<String> {
    let mut reading = Reading::new();
    reading.update(Update::Turns(messages));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    reading.shows()
}

#[test]
fn the_recorded_final_answer_survives_the_end_frame_and_saving() {
    let read = |file: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures/phone-reader-chat-arrival-v1")
                .join(format!("final-text-first-{file}.json")),
        )
        .unwrap()
    };
    // The ordering recording predates turnSaid. Keep its exact messages and supply the
    // separate end-of-turn report from the current reader.
    let mut stored = page(&read("page-ordered")).unwrap();
    let id = &stored.messages[1].message_id;
    stored.turn_said = page(
        json!({"result":{"messages":[],"turnSaid":{(id):false}}})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
    .turn_said;
    let notice = read("03-watch-notice");
    let mut normal: Value = serde_json::from_slice(&notice).unwrap();
    normal["frames"][1]["frame"]["replyMethod"] = json!("text");
    let frames = one_by_one(&serde_json::to_vec(&normal).unwrap());
    assert_eq!(frames.len(), 5);
    for level in Level::ALL {
        // The original recording carries no method. The tool-free text
        // only becomes a chat message once the stored turn confirms it.
        let mut legacy = Reading::new();
        legacy
            .app
            .set_chat_level(crate::state::FIRST, 2, Some(level));
        legacy.watch(&[read("02-watch-notice"), notice.clone()]);
        if matches!(level, Level::Conversation | Level::Activity) {
            assert!(legacy.drawn().is_empty(), "{level:?}: {:?}", legacy.drawn());
        } else {
            assert!(legacy.drawn().contains(&"words Answer text.".to_owned()));
        }
        legacy.update(Update::Page(stored.clone()));
        legacy.rest();
        assert_eq!(
            legacy
                .drawn()
                .iter()
                .filter(|row| row.as_str() == "words Answer text.")
                .count(),
            1
        );
        let mut reading = Reading::new();
        reading
            .app
            .set_chat_level(crate::state::FIRST, 2, Some(level));
        reading.watch(&[read("02-watch-notice")]);
        reading.watch(&frames[..4]);
        // The text is complete once the next block opens, even though
        // the thought's last word still waits for the end of the stream.
        assert_eq!(
            reading.drawn().first().map(String::as_str),
            Some("words Answer text.")
        );
        reading.watch(&frames[4..]);
        let mut expected = vec!["words Answer text."];
        if level == Level::Work {
            expected.push("stretch");
        }
        if matches!(level, Level::Work | Level::Everything) {
            expected.push("thinking Consider the task.");
        }
        assert_eq!(reading.drawn(), expected, "before storage at {level:?}");
        reading.update(Update::Page(stored.clone()));
        for idle in [false, true] {
            if idle {
                reading.update(Update::Activity(Activity::Idle));
            }
            reading.poll();
            let mut rows = reading.drawn();
            rows.retain(|row| row != "user Please do the work.");
            assert_eq!(rows, expected, "after storage at {level:?}, idle={idle}");
        }
    }
}

#[test]
fn conversation_keeps_an_answer_followed_only_by_thinking_live_and_on_save() {
    let mut reading = Reading::new();
    reading
        .app
        .set_chat_level(crate::state::FIRST, 2, Some(Level::Conversation));
    assert!(!reading.notice(&notices("anthropic")[0]));
    // Finish both words in the stream so the reveal needn't wait for
    // a later block or the saved page to supply the word boundary.
    reading.watch(&[numbered(
        2,
        json!([
            {"kind":"block","messageID":"m","order":0,"blockKind":"text"},
            {"kind":"display","messageID":"m","order":0,"partType":"text","replyMethod":"text","chunk":"It worked. "}
        ]),
    )]);
    assert_eq!(reading.drawn(), ["words It worked."]);
    reading.watch(&[numbered(
        4,
        json!([
            {"kind":"block","messageID":"m","order":1,"blockKind":"reasoning"},
            {"kind":"display","messageID":"m","order":1,"partType":"reasoning","chunk":"Checking. "}
        ]),
    )]);
    // When no pane shows live reasoning, the shared projection omits it.
    // Check that it reached the transcript, not the Conversation pane.
    let transcript = reading.app.data.transcripts.of(&reading.key).unwrap();
    let live = transcript.live.as_ref().expect("the reply is still live");
    assert_eq!(live.block(1).unwrap().text.trim(), "Checking.");
    assert_eq!(reading.drawn(), ["words It worked."], "while thinking");
    reading.watch(&[numbered(6, json!([{"kind":"display_end"}]))]);
    assert_eq!(reading.drawn(), ["words It worked."], "before storage");
    reading.update(Update::Turns(rows(
        json!([{"messageId":"m","ordinal":2,"role":"assistant","replyMethod":"text","parts":[
            {"type":"text","order":0,"text":"It worked."},
            {"type":"reasoning","order":1,"text":"Checking."}
        ]}]),
    )));
    // The row already names its method. A turnSaid report is only for
    // older history and cannot confirm this message.
    let chat = reading.app.data.transcripts.of(&reading.key).unwrap();
    assert_eq!(chat.turn_said("m"), None);
    assert_eq!(
        chat.turn_end("m"),
        alfonso_core::wire::transcript::TurnEnd::Unknown
    );
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    assert_eq!(reading.shows(), ["words It worked.", "thinking Checking."]);
    assert_eq!(reading.drawn(), ["words It worked."], "after storage");
}

/// Recorded replies from three providers: reasoning, then text, then a
/// call, each announced before its words. The words reveal in order, the
/// call waits for them, and the stored page takes each place over without
/// a row moving or showing twice. Encrypted reasoning with no summary is
/// a hole that holds nothing back.
#[test]
fn recorded_replies_reveal_in_order_and_hand_over_in_place() {
    let full = [
        "thinking Weighing the order.",
        "words Checking the order.",
        "call",
    ];
    for (case, at_rest) in [
        ("anthropic", &full[..]),
        ("gemini", &full[..]),
        ("openai-responses", &full[..]),
        ("openai-responses-no-summary", &full[1..]),
    ] {
        let mut reading = Reading::new();
        reading.watch(&notices(case));
        assert_eq!(reading.shows(), at_rest, "{case} at rest");
        assert!(reading.grew_in_place(), "{case}: {:?}", reading.seen);
        let page = stored(&format!("{case}-page.json"));
        reading.update(Update::Turns(page.clone()));
        reading.rest();
        assert_eq!(reading.shows(), at_rest, "{case} stored");
        assert!(reading.grew_in_place(), "{case}: {:?}", reading.seen);
        assert_eq!(stored_view(page), at_rest, "{case} as stored");
    }
}

#[test]
fn a_normal_passage_before_a_call_is_a_message_at_every_level() {
    let mut frames = notices("anthropic");
    let mut stamped = 0;
    for frame in &mut frames {
        let mut batch: Value = serde_json::from_slice(frame).unwrap();
        if let Some(entries) = batch["frames"].as_array_mut() {
            for entry in entries {
                if entry["frame"]["partType"] == "text" {
                    entry["frame"]["replyMethod"] = json!("text");
                    stamped += 1;
                }
            }
        }
        *frame = serde_json::to_vec(&batch).unwrap();
    }
    assert!(stamped > 0);
    let mut step = stored("anthropic-page.json");
    assert_eq!(step.len(), 1);
    step[0].reply_method = alfonso_core::wire::transcript::ReplyMethod::Text;
    for level in Level::ALL {
        let mut reading = Reading::new();
        reading
            .app
            .set_chat_level(crate::state::FIRST, 2, Some(level));
        reading.watch(&frames);
        for saved in [false, true] {
            if saved {
                reading.update(Update::Turns(step.clone()));
                reading.rest();
            }
            let rows = reading.drawn();
            assert_eq!(
                rows.iter()
                    .filter(|row| row.as_str() == "words Checking the order.")
                    .count(),
                1,
                "{level:?} saved={saved}: {rows:?}"
            );
            if level == Level::Conversation {
                assert_eq!(rows, ["words Checking the order."]);
            }
        }
    }
}

/// A saved step can arrive ahead of its live frames. A single poll between
/// them is enough to put it on screen: it must never vanish and retype.
#[test]
fn a_stored_step_already_on_screen_never_rewinds_on_its_live_frames() {
    let mut reading = Reading::new();
    let events = notices("anthropic");
    assert!(!reading.notice(&events[0]));
    reading.update(Update::Turns(stored("anthropic-page.json")));
    reading.poll();
    let shown = reading.shows();
    assert_eq!(
        shown,
        [
            "thinking Weighing the order.",
            "words Checking the order.",
            "call"
        ]
    );
    assert!(!reading.notice(&events[1]));
    assert_eq!(reading.shows(), shown);
}

/// A steer following a stored reply cannot pass its still-revealing parts.
#[test]
fn a_steer_cannot_pass_a_still_revealing_stored_step() {
    let mut reading = Reading::new();
    for event in &notices("anthropic")[..2] {
        assert!(!reading.notice(event));
    }
    reading.update(Update::Turns(stored("anthropic-page.json")));
    reading.update(Update::Turns(rows(
        json!([{"messageId":"steer","ordinal":3,
        "role":"user","parts":[{"type":"text","text":"Then stop."}]}]),
    )));
    reading.poll();
    reading.rest();
    assert_eq!(
        reading.shows(),
        [
            "thinking Weighing the order.",
            "words Checking the order.",
            "call",
            "user Then stop."
        ]
    );
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

#[test]
fn a_same_message_reset_forgets_the_old_released_places() {
    let mut reading = Reading::new();
    assert!(!reading.notice(&notices("five-blocks")[0]));
    let text = json!({"kind":"block","messageID":"m","order":0,"blockKind":"text"});
    let call = |id: &str| json!({"kind":"block","messageID":"m","order":1,"blockKind":"tool","tool":"read","callId":id});
    reading.watch(&[numbered(2,json!([text, {"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"Old "}, call("first")]))]);
    assert_eq!(reading.shows().len(), 2);
    assert!(!reading.notice(&numbered(
        5,
        json!([{"kind":"display_gap"},text,call("second")])
    )));
    assert!(
        reading.shows().is_empty(),
        "the new passage is still empty: {:?}",
        reading.shows()
    );
    reading.watch(&[numbered(
        8,
        json!([{"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"Checking"}]),
    )]);
    assert_eq!(reading.shows(), ["words Checking", "call"]);
}

#[test]
fn a_same_message_snapshot_shows_its_complete_prefix_without_typing_it_again() {
    let mut reading = Reading::new();
    assert!(!reading.notice(&notices("five-blocks")[0]));
    reading.watch(&[numbered(
        2,
        json!([
            {"kind":"block","messageID":"m","order":0,"blockKind":"text"},
            {"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"ans"}
        ]),
    )]);
    reading.reopen();
    assert!(
        !reading.notice(
            json!({"seq":6,"frame":{"kind":"display_gap"},"blocks":[
                {"messageID":"m","order":0,"blockKind":"text","text":"answer"},
                {"messageID":"m","order":1,"blockKind":"tool","tool":"read","callId":"next"}
            ]})
            .to_string()
            .as_bytes()
        )
    );
    assert_eq!(reading.shows(), ["words answer", "call"]);
}

#[test]
fn a_literal_bracket_in_a_finished_passage_never_hides_the_call_after_it() {
    let mut reading = Reading::new();
    assert!(!reading.notice(&notices("five-blocks")[0]));
    reading.watch(&[numbered(2,json!([
        {"kind":"block","messageID":"m","order":0,"blockKind":"text"},
        {"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"Checking the range [0, 5) now."},
        {"kind":"block","messageID":"m","order":1,"blockKind":"tool","tool":"read","callId":"next"},
        {"kind":"tool","messageID":"m","order":1,"tool":"read","callId":"next","phase":"running","startedAtMs":990,"asOfMs":1100}
    ]))]);
    assert_eq!(
        reading.shows(),
        ["words Checking the range [0, 5) now.", "call running"]
    );
}

#[test]
fn a_live_call_does_not_run_on_after_the_session_goes_idle() {
    let mut reading = Reading::new();
    reading.watch(&notices("say-before-streaming-call"));
    assert_eq!(reading.shows(), ["words On it.", "call running"]);
    reading.update(Update::Activity(Activity::Idle));
    reading.poll();
    assert_eq!(reading.shows(), ["words On it.", "call"]);
}

/// A chat at rest asks for the wakes that hand a reply over to its saved
/// copy in other words: the reveal the copy finds under way finishes on
/// those wakes alone, the copy takes the reply's place as it does, and
/// nothing more is asked for.
#[test]
fn a_quiet_chat_requests_the_wake_that_hands_over_rewritten_words() {
    let mut reading = Reading::new();
    assert!(!reading.notice(&notices("five-blocks")[0]));
    reading.now = Instant::now();
    assert!(!reading.notice(&numbered(
        2,
        json!([
            {"kind":"block","messageID":"m","order":0,"blockKind":"text"},
            {"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"Done now"},
            {"kind":"display_end"}
        ])
    )));
    for _ in 0..20 {
        if !reading.drawn().is_empty() {
            break;
        }
        reading.poll();
    }
    let begun = reading.drawn();
    assert!(
        only_live_words(std::slice::from_ref(&begun), "Done now")
            && !begun.is_empty()
            && begun != ["words Done now"],
        "the reveal was not under way: {begun:?}"
    );
    reading.update(Update::Turns(rows(
        json!([{"messageId":"m","ordinal":2,"role":"assistant",
        "parts":[{"type":"text","order":0,"text":"Done."}]}]),
    )));
    reading.update(Update::Activity(Activity::Idle));
    let from = reading.now;
    // A reveal that has an end drains what is left within 150 ms.
    let (drew, at) = follow_wakes(
        &mut reading,
        from,
        &["words Done."],
        Duration::from_millis(400),
    );
    assert!(drew.len() > 1, "handed over before any wake: {drew:?}");
    assert_eq!(wake(&mut reading, at + Duration::from_millis(16)), None);
}

/// A tool and its surrounding passages have the same keyboard targets
/// before and after the saved page arrives, even when the first part was
/// never displayed. Equal words alone would not detect a replaced row.
#[test]
fn the_picked_call_and_expanded_thought_survive_the_saved_page() {
    for case in ["anthropic", "openai-responses-no-summary"] {
        let mut reading = Reading::new();
        reading.watch(&notices(case));
        let ids = |reading: &Reading| {
            let mut keys = Vec::new();
            for item in reading.app.chats[&reading.agent].projected().0 {
                match item {
                    Item::Work { entries, .. } => {
                        for entry in entries {
                            match entry {
                                Entry::Call(call) => keys.push(("tool", call.id.clone())),
                                Entry::Reasoning(part) => keys.push(("thought", part.id.clone())),
                                _ => {}
                            }
                        }
                    }
                    Item::Said(_) | Item::Reply(_) | Item::Commentary { .. } => {
                        keys.push(("words", item.id().to_owned()))
                    }
                    _ => {}
                }
            }
            keys
        };
        let live = ids(&reading);
        let kinds: Vec<_> = live.iter().map(|(kind, _)| *kind).collect();
        if case == "anthropic" {
            assert_eq!(kinds, ["thought", "words", "tool"]);
        } else {
            assert_eq!(kinds, ["words", "tool"]);
        }
        let call = format!("row-{}", live.last().unwrap().1);
        reading.pick_call(&call);
        if case == "anthropic" {
            reading
                .app
                .edit_chat_reader(crate::state::FIRST, 2, &reading.agent, |chat| {
                    chat.toggle_thinking(&live[0].1);
                });
            assert!(reading.pane().fold_choice(&live[0].1).is_some());
        }
        assert_eq!(reading.pane().ringed(), Some(call.as_str()));
        reading.update(Update::Turns(stored(&format!("{case}-page.json"))));
        reading.poll();
        let saved = ids(&reading);
        let chat = reading.pane();
        assert_eq!(
            saved, live,
            "{case}: the saved page replaced visible targets"
        );
        assert_eq!(chat.ringed(), Some(call.as_str()));
        if case == "anthropic" {
            assert!(chat.fold_choice(&saved[0].1).is_some());
        }
    }
}

/// A reply whose host leaves its blocks unordered (OpenAI Chat, recorded)
/// shows nothing live, and its call's
/// frames change nothing of the stored copy, whichever arrives first.
#[test]
fn an_unordered_reply_shows_only_once_stored() {
    let page = stored("openai-chat-unordered-page.json");
    let at_rest = stored_view(page.clone());
    assert_eq!(
        at_rest,
        [
            "thinking Weighing the order.",
            "words Checking the order.",
            "call"
        ]
    );
    let mut reading = Reading::new();
    reading.watch(&notices("openai-chat-unordered"));
    assert!(reading.shows().is_empty(), "{:?}", reading.shows());
    reading.update(Update::Turns(page.clone()));
    reading.rest();
    assert_eq!(reading.shows(), at_rest);
    let mut reading = Reading::new();
    reading.update(Update::Turns(page));
    reading.rest();
    reading.watch(&notices("openai-chat-unordered"));
    assert_eq!(reading.shows(), at_rest);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// A watch attaching mid-step: the text announced before its words holds
/// back the call after it until they come, and a baseline taken then shows
/// the same rows, its words at once.
#[test]
fn an_attach_holds_the_call_behind_the_text_announced_before_it() {
    let attach = notices("attach");
    let mut reading = Reading::new();
    reading.watch(&attach[..2]);
    assert_eq!(reading.shows(), ["thinking thinking"]);
    reading.watch(&attach[2..]);
    let whole = ["thinking thinking", "words answer", "call"];
    assert_eq!(reading.shows(), whole);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
    let read: Value = serde_json::from_slice(&sample("attach-baseline.json")).unwrap();
    let mut reading = Reading::new();
    reading.notice(read["result"].to_string().as_bytes());
    assert_eq!(
        reading.shows(),
        whole,
        "the baseline's words were paced again"
    );
}

/// A call announced, then a `say` whose words arrive whole: at every point
/// of the stream the message stays below the call. The recording's call is
/// a `peer_send` whose input the stream never carries, which draws nothing
/// until the stored reply brings its card; read as an ordinary call, it
/// still shows where the message goes.
#[test]
fn a_one_chunk_say_stays_below_the_call_before_it_at_every_prefix() {
    let mut recorded = Reading::new();
    for body in notices("call-before-one-chunk-say") {
        for frame in one_by_one(&body) {
            recorded.notice(&frame);
            recorded.rest();
        }
    }
    assert_eq!(
        recorded.shows(),
        ["words Sent."],
        "the message drew a row first"
    );
    let mut reading = Reading::new();
    for body in notices("call-before-one-chunk-say") {
        let body = String::from_utf8(body.to_vec())
            .unwrap()
            .replace("\"tool\":\"peer_send\"", "\"tool\":\"bash\"")
            .replace("\"tool\": \"peer_send\"", "\"tool\": \"bash\"");
        for frame in one_by_one(body.as_bytes()) {
            reading.notice(&frame);
            reading.rest();
        }
    }
    assert_eq!(reading.shows(), ["call", "words Sent."]);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
    assert!(
        reading
            .seen
            .iter()
            .all(|shown| shown.first().is_none_or(|first| first.starts_with("call"))),
        "the message showed above the call: {:?}",
        reading.seen
    );
}

/// A `say` whose words go on after the next call is announced stays
/// above the call, its late words joining it in place.
#[test]
fn a_say_streaming_around_a_call_stays_above_it() {
    let mut reading = Reading::new();
    for body in notices("say-before-streaming-call") {
        for frame in one_by_one(&body) {
            reading.notice(&frame);
            reading.rest();
        }
    }
    assert_eq!(reading.shows(), ["words On it.", "call running"]);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// Text, two calls, reasoning and text in one step: two separate passages
/// of text around the calls, the reasoning after the calls. The last
/// passage holds nothing back while it is announced and empty, and shows
/// at its own place once its words come.
#[test]
fn five_blocks_show_in_their_order_and_reasoning_after_the_calls() {
    let five = notices("five-blocks");
    let mut reading = Reading::new();
    reading.watch(&five[..2]);
    assert_eq!(
        reading.shows(),
        ["words Before", "call", "call", "thinking Thinking"]
    );
    reading.watch(&five[2..]);
    reading.notice(&numbered(10, json!([{"kind": "display_end"}])));
    reading.rest();
    assert_eq!(
        reading.shows(),
        [
            "words Before",
            "call",
            "call",
            "thinking Thinking",
            "words After"
        ]
    );
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// Notices delivered twice add nothing twice.
#[test]
fn a_notice_delivered_twice_shows_once() {
    let five = notices("five-blocks");
    let mut reading = Reading::new();
    reading.watch(&five);
    let once = reading.shows();
    for body in &five[1..] {
        reading.notice(body);
    }
    reading.rest();
    assert_eq!(reading.shows(), once);
}

/// Counting two call rows is not enough: the second can finish first. Read
/// their actual file names on both sides of the handover to the saved copy.
#[test]
fn two_reads_finishing_in_reverse_order_keep_their_own_names_and_places() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    let calls = |reading: &Reading| {
        let mut titles = Vec::new();
        for item in reading.app.chats[&reading.agent].projected().0 {
            if let Item::Work { entries, .. } = item {
                for entry in entries {
                    if let Entry::Call(call) = entry {
                        titles.push(call.title.clone());
                    }
                }
            }
        }
        titles
    };
    let announced = |order: u64, id: &str| {
        json!({
            "kind":"block", "messageID":"m8", "order":order, "blockKind":"tool", "tool":"read", "callId":id
        })
    };
    let ended = |order: u64, id: &str, path: &str| {
        json!({
            "kind":"tool", "messageID":"m8", "order":order, "tool":"read", "callId":id,
            "phase":"answered", "startedAtMs":990, "finishedAtMs":1000, "input":{"path":path}
        })
    };
    reading.watch(&[numbered(
        2,
        json!([
            announced(0, "z"),
            announced(1, "a"),
            ended(1, "a", "/tmp/second.log")
        ]),
    )]);
    let partial = calls(&reading);
    assert_eq!(partial.len(), 2);
    assert_eq!(partial[1], "second.log");
    reading.watch(&[numbered(
        5,
        json!([ended(0,"z","/tmp/first.log"), {"kind":"display_end"}]),
    )]);
    let expected = ["first.log", "second.log"];
    assert_eq!(calls(&reading), expected);
    reading.update(Update::Turns(rows(json!([{"messageId":"m8","ordinal":2,"role":"assistant","parts":[
        {"type":"tool","order":0,"tool":"read","callId":"z","input":{"path":"/tmp/first.log"},"finishedAtMs":1000},
        {"type":"tool","order":1,"tool":"read","callId":"a","input":{"path":"/tmp/second.log"},"finishedAtMs":1000}
    ]}]))));
    reading.rest();
    assert_eq!(calls(&reading), expected);
}

/// A parallel batch can finish in a different order than it was written.
/// Compare actual pane titles, not just five indistinguishable call rows.
#[test]
fn four_reads_and_housekeeping_keep_their_places_as_each_answer_arrives() {
    use crate::chat::rows::What;
    let names = [
        "01-baseline-mid-call.json",
        "02-calls-answered-and-a-gap.json",
        "draw.rs",
        "transcript.rs",
        "Stamp old outputs",
    ];
    let titles = |reading: &Reading| {
        let mut titles = Vec::new();
        for row in reading.pane().drawn_rows() {
            if let What::Entry(entry) = &row.what
                && let Entry::Call(call) = &**entry
            {
                titles.push(call.title.clone());
            }
        }
        titles
    };
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    let mut blocks = Vec::new();
    let mut starts = Vec::new();
    let mut parts = Vec::new();
    let mut next = 2;
    for (order, name) in names.iter().enumerate() {
        let id = format!("call-{}", 5 - order);
        let (tool, input) = if order == 4 {
            ("ctx_reduce", json!({"drop":"1,2,3,4"}))
        } else {
            ("read", json!({"path":name}))
        };
        let mut block =
            json!({"messageID":"m8", "order":order, "blockKind":"tool", "tool":tool, "callId":id});
        block["kind"] = json!("block");
        let call = json!({"phase":"running", "startedAtMs":990, "asOfMs":995, "input":input});
        let mut start = call.clone();
        start["kind"] = json!("tool");
        for key in ["messageID", "order", "tool", "callId"] {
            start[key] = block[key].clone();
        }
        assert!(!reading.notice(&numbered(next, json!([block]))));
        next += 1;
        starts.push(start);
        block.as_object_mut().unwrap().remove("kind");
        block["call"] = call;
        blocks.push(block);
        parts.push(
            json!({"type":"tool","order":order, "tool":tool, "callId":id, "input":input,
            "startedAtMs":990, "finishedAtMs":1100, "status":"completed"}),
        );
    }
    // The runner assigns positions before dispatch. The four reads and
    // the call marking old outputs for removal then start out of order.
    let arrival = [3, 0, 2, 4, 1];
    for (n, &order) in arrival.iter().enumerate() {
        assert!(!reading.notice(&numbered(next, json!([starts[order]]))));
        next += 1;
        let shown = titles(&reading);
        assert_eq!(shown.len(), names.len());
        for &known in &arrival[..=n] {
            assert_eq!(shown[known], names[known]);
        }
    }
    for (n, order) in [3, 0, 2, 4, 1].into_iter().enumerate() {
        let mut answer = parts[order].clone();
        answer["kind"] = json!("tool");
        answer["messageID"] = json!("m8");
        answer["phase"] = json!("answered");
        blocks[order]["call"] = answer.clone();
        assert!(!reading.notice(&numbered(next, json!([answer]))));
        next += 1;
        assert_eq!(titles(&reading), names, "after answer {order}");
        assert_eq!(
            reading
                .drawn()
                .iter()
                .filter(|s| *s == "call running")
                .count(),
            4 - n
        );
        if n == 2 {
            reading.reopen();
            let baseline =
                json!({"seq":1,"ring":"@RING@","frame":{"kind":"display_gap"},"blocks":blocks});
            assert!(!reading.notice(baseline.to_string().as_bytes()));
            assert_eq!(titles(&reading), names, "after reopening");
            next = 2;
        }
    }
    reading.update(Update::Turns(rows(
        json!([{"messageId":"m8","ordinal":2,"role":"assistant","parts":parts}]),
    )));
    reading.update(Update::Activity(Activity::Idle));
    reading.poll();
    assert_eq!(titles(&reading), names, "first frame of the stored reply");
    reading.rest();
    assert_eq!(titles(&reading), names, "settled");
}

/// A call frame replayed before its block's announcement shows at the
/// block's place, running.
#[test]
fn a_call_replayed_before_its_block_shows_at_its_place() {
    let mut reading = Reading::new();
    reading.watch(&notices("replayed-call-before-its-block"));
    assert_eq!(reading.shows(), ["call running"]);
    // Built here: the service put these two in order in its recording.
    let mut reading = Reading::new();
    reading.watch(&notices("replayed-call-before-its-block")[..1]);
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "tool", "messageID": "m8", "order": 1, "callId": "c1", "tool": "bash",
                "phase": "running", "startedAtMs": 1794400001000_u64, "asOfMs": 1794208800000_u64},
            {"kind": "block", "messageID": "m8", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m8", "order": 0, "partType": "text", "chunk": "First "}
        ]),
    ));
    reading.rest();
    assert_eq!(
        reading.shows(),
        ["words First"],
        "the call took a place before its block"
    );
    reading.notice(&numbered(
        5,
        json!([{"kind": "block", "messageID": "m8", "order": 1, "blockKind": "tool",
            "callId": "c1", "tool": "bash"}]),
    ));
    reading.rest();
    assert_eq!(reading.shows(), ["words First", "call running"]);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// A call announced before its tool is known shows nothing; as a `say`
/// it shows its words; withdrawn, its place shows nothing again.
#[test]
fn a_say_announced_as_a_call_shows_then_goes_when_withdrawn() {
    let mut reading = Reading::new();
    let mut seen = Vec::new();
    for body in notices("say-announced-as-call") {
        for frame in one_by_one(&body) {
            reading.notice(&frame);
            reading.rest();
            seen.push(reading.shows());
        }
    }
    assert_eq!(
        seen,
        [vec![], vec![], vec![], vec!["words Hi".to_string()], vec![]]
    );
    // A frozen message keeps its words.
    let mut reading = Reading::new();
    reading.watch(&notices("say-announced-as-call")[..1]);
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m8", "order": 0, "blockKind": "message", "callId": "s1", "tool": "say"},
            {"kind": "display", "messageID": "m8", "order": 0, "partType": "message", "callId": "s1", "chunk": "Kept"},
            {"kind": "message", "messageID": "m8", "order": 0, "callId": "s1", "frozen": true},
            {"kind": "display", "messageID": "m8", "order": 0, "partType": "message", "callId": "s1", "chunk": " lost"}
        ]),
    ));
    reading.rest();
    assert_eq!(reading.shows(), ["words Kept"]);
}

/// A reset drops what the runner didn't store, the call it never stored
/// included, and the reply's text shows fresh at its new place.
#[test]
fn a_reset_drops_the_omitted_call_and_shows_the_fresh_text() {
    let mut reading = Reading::new();
    reading.watch(&notices("reset"));
    assert_eq!(reading.shows(), ["words final answer"]);
    // Lost frames: the gap drops what the stream showed.
    let mut reading = Reading::new();
    reading.watch(&notices("gap"));
    assert!(reading.shows().is_empty(), "{:?}", reading.shows());
}

/// A reply being written with a call running, opened again: its baseline
/// places the card and the message in their own order, either way round,
/// as the stored copy does.
#[test]
fn reopening_with_a_call_running_keeps_each_order() {
    let peer = json!({"phase": "running", "startedAtMs": 1000, "asOfMs": 1500,
        "input": {"agent": "TWO", "message": "Card"}});
    let call = |order: u64| {
        json!({"messageID": "m1", "order": order, "blockKind": "tool",
        "callId": "c1", "tool": "peer_send", "call": peer})
    };
    let say = |order: u64| {
        json!({"messageID": "m1", "order": order, "blockKind": "message",
        "callId": "c2", "tool": "say", "text": "Reply"})
    };
    let stored_call = |order: u64| {
        json!({"type": "tool", "tool": "peer_send", "callId": "c1",
        "order": order, "input": {"agent": "TWO", "message": "Card"}, "startedAtMs": 1000,
        "finishedAtMs": 1500, "status": "completed"})
    };
    let stored_say =
        |order: u64| json!({"type": "message", "callId": "c2", "text": "Reply", "order": order});
    for (blocks, parts, order) in [
        (
            json!([call(0), say(1)]),
            json!([stored_call(0), stored_say(1)]),
            ["card Card", "words Reply"],
        ),
        (
            json!([say(0), call(1)]),
            json!([stored_say(0), stored_call(1)]),
            ["words Reply", "card Card"],
        ),
    ] {
        let copy =
            rows(json!([{"messageId": "m1", "ordinal": 2, "role": "assistant", "parts": parts}]));
        assert_eq!(stored_view(copy.clone()), order);
        let mut reading = Reading::new();
        reading.reopen();
        reading.notice(
            json!({"seq": 2, "frame": {"kind": "display_gap"}, "blocks": blocks})
                .to_string()
                .as_bytes(),
        );
        reading.rest();
        assert_eq!(reading.shows(), order);
        reading.update(Update::Turns(copy));
        reading.rest();
        assert_eq!(reading.shows(), order);
        assert!(reading.grew_in_place(), "{:?}", reading.seen);
    }
}

/// The frames of a step that reads, sends a card, thinks and writes
/// again, within one message or across two: the card stays between the
/// read and the thought, and the two passages of text stay apart.
#[test]
fn a_card_stays_between_the_read_and_the_thought_in_one_step_or_two() {
    let read = |m: &str, order: u64| {
        json!([
            {"kind": "block", "messageID": m, "order": order, "blockKind": "tool", "callId": "c0", "tool": "read"},
            {"kind": "tool", "messageID": m, "order": order, "callId": "c0", "tool": "read", "phase": "answered",
                "input": {"path": "/tmp/test.log"}, "startedAtMs": 990, "finishedAtMs": 999}
        ])
    };
    let card = |m: &str, order: u64| {
        json!([
            {"kind": "block", "messageID": m, "order": order, "blockKind": "tool", "callId": "c1", "tool": "peer_send"},
            {"kind": "tool", "messageID": m, "order": order, "callId": "c1", "tool": "peer_send", "phase": "answered",
                "input": {"agent": "TWO", "message": "Card"}, "startedAtMs": 1000, "finishedAtMs": 1500}
        ])
    };
    let words = |m: &str, order: u64, kind: &str, text: &str| {
        json!([
            {"kind": "block", "messageID": m, "order": order, "blockKind": kind},
            {"kind": "display", "messageID": m, "order": order, "partType": kind, "chunk": text}
        ])
    };
    let joined = |parts: Vec<Value>| -> Value {
        Value::Array(
            parts
                .into_iter()
                .flat_map(|p| p.as_array().unwrap().clone())
                .collect(),
        )
    };
    let end = json!([{"kind": "display_end"}]);
    let expected = [
        "words Before",
        "call",
        "card Card",
        "thinking Thinking",
        "words After",
    ];
    let one_step = joined(vec![
        words("m1", 0, "text", "Before"),
        read("m1", 1),
        card("m1", 2),
        words("m1", 3, "reasoning", "Thinking"),
        words("m1", 4, "text", "After"),
        end.clone(),
    ]);
    let two_steps = joined(vec![
        words("m1", 0, "text", "Before"),
        read("m1", 1),
        card("m2", 0),
        words("m2", 1, "reasoning", "Thinking"),
        words("m2", 2, "text", "After"),
        end,
    ]);
    for (label, frames) in [("one step", one_step), ("two steps", two_steps)] {
        let mut reading = Reading::new();
        reading.watch(&notices("five-blocks")[..1]);
        reading.notice(&numbered(2, frames));
        reading.rest();
        assert_eq!(reading.shows(), expected, "{label}");
        assert!(reading.grew_in_place(), "{label}: {:?}", reading.seen);
    }
}

/// The five parts are in one step. Reopening while the read is running
/// must not move either passage, the card or the thought. Only the read's
/// running state changes when the step is saved.
#[test]
fn five_parts_survive_reopening_mid_call_and_the_handover() {
    let mut reading = Reading::new();
    let blocks = json!([
        {"messageID":"m1", "order":0, "blockKind":"text", "text":"Before"},
        {"messageID":"m1", "order":1, "blockKind":"tool", "tool":"read", "callId":"c0",
         "call":{"phase":"running", "startedAtMs":990, "asOfMs":1100, "input":{"path":"/tmp/test.log"}}},
        {"messageID":"m1", "order":2, "blockKind":"tool", "tool":"peer_send", "callId":"c1",
         "call":{"phase":"answered", "startedAtMs":995, "finishedAtMs":1000, "input":{"agent":"TWO", "message":"Card"}}},
        {"messageID":"m1", "order":3, "blockKind":"reasoning", "text":"Thinking"},
        {"messageID":"m1", "order":4, "blockKind":"text", "text":"After"}
    ]);
    let baseline =
        |seq: u64| json!({"seq":seq,"frame":{"kind":"display_gap"},"blocks":blocks}).to_string();
    let mut expected = [
        "words Before",
        "call running",
        "card Card",
        "thinking Thinking",
        "words After",
    ];
    assert!(!reading.notice(baseline(20).as_bytes()));
    reading.rest();
    assert_eq!(reading.shows(), expected, "before reopening");
    reading.reopen();
    assert!(!reading.notice(baseline(1).as_bytes()));
    assert_eq!(reading.shows(), expected, "first frame after reopening");
    reading.update(Update::Turns(rows(json!([{"messageId":"m1","role":"assistant","ordinal":2,"parts":[
        {"type":"text","order":0,"text":"Before"},
        {"type":"tool","order":1,"callId":"c0","tool":"read","input":{"path":"/tmp/test.log"},"startedAtMs":990,"finishedAtMs":1200,"status":"completed"},
        {"type":"tool","order":2,"callId":"c1","tool":"peer_send","input":{"agent":"TWO","message":"Card"},"startedAtMs":995,"finishedAtMs":1000,"status":"completed"},
        {"type":"reasoning","order":3,"text":"Thinking"},
        {"type":"text","order":4,"text":"After"}
    ]}]))));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    expected[1] = "call";
    assert_eq!(reading.shows(), expected, "stored");
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// The person's message accepted between two steps stays between them
/// while the second reveals, after the watch is opened again, and once the
/// second is stored.
#[test]
fn a_message_between_two_replies_stays_between_them() {
    let anthropic = notices("anthropic");
    let mut reading = Reading::new();
    reading.watch(&anthropic[..2]);
    reading.update(Update::Turns(stored("anthropic-page.json")));
    reading.update(Update::Turns(rows(
        json!([{"messageId": "steer", "ordinal": 3,
        "role": "user", "parts": [{"type": "text", "text": "Then stop."}]}]),
    )));
    reading.rest();
    reading.notice(&numbered(
        9,
        json!([
            {"kind": "block", "messageID": "g@GENERATION@.17", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "g@GENERATION@.17", "order": 0, "partType": "text",
                "chunk": "Stopping after this step."},
            {"kind": "display_end"}
        ]),
    ));
    reading.rest();
    let expected = [
        "thinking Weighing the order.",
        "words Checking the order.",
        "call",
        "user Then stop.",
        "words Stopping after this step.",
    ];
    assert_eq!(reading.shows(), expected);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
    // The watch opens again on the second reply.
    reading.reopen();
    reading.notice(
        json!({"seq": 1, "frame": {"kind": "display_end"}, "blocks": [
            {"messageID": "g@GENERATION@.17", "order": 0, "blockKind": "text",
                "text": "Stopping after this step."}
        ]})
        .to_string()
        .as_bytes(),
    );
    reading.rest();
    assert_eq!(reading.shows(), expected, "opened again");
    reading.update(Update::Turns(rows(json!([{"messageId": "g@GENERATION@.17", "ordinal": 4,
        "role": "assistant", "parts": [{"type": "text", "text": "Stopping after this step.", "order": 0}]}]))));
    reading.rest();
    assert_eq!(reading.shows(), expected, "stored");
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

/// A stored call still running takes the stream's later frames: its row
/// stops running when the stream says the call ended, and a running frame
/// replayed after that changes nothing.
#[test]
fn a_stored_call_takes_its_later_frames_and_never_runs_again() {
    let mut page = stored("anthropic-page.json");
    let alfonso_core::wire::transcript::Part::Tool { finished_at_ms, .. } = &mut page[0].parts[2]
    else {
        panic!("a call")
    };
    *finished_at_ms = None;
    let mut reading = Reading::new();
    reading.update(Update::Turns(page));
    reading.rest();
    let frame = |seq: u64, phase: &str| {
        numbered(
            seq,
            json!([{"kind": "tool", "messageID": "g@GENERATION@.6", "order": 2,
                "callId": "toolu_sample", "tool": "work", "phase": phase,
                "startedAtMs": 1797137084087_u64, "asOfMs": 1797137084090_u64}]),
        )
    };
    // The baseline establishes where the numbered updates start.
    assert!(!reading.notice(&notices("anthropic")[0]));
    reading.notice(&frame(2, "running"));
    reading.rest();
    assert_eq!(reading.shows()[2], "call running");
    reading.notice(&frame(3, "answered"));
    reading.notice(&frame(4, "running"));
    reading.rest();
    assert_eq!(
        reading.shows(),
        [
            "thinking Weighing the order.",
            "words Checking the order.",
            "call"
        ]
    );
}

/// A file the reply carries and a call's result have no rows of their
/// own, live or stored, and hold back nothing after them.
#[test]
fn a_file_and_a_calls_result_hold_back_nothing() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m1", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m1", "order": 0, "partType": "text", "chunk": "First."},
            {"kind": "block", "messageID": "m1", "order": 1, "blockKind": "file"},
            {"kind": "block", "messageID": "m1", "order": 2, "blockKind": "tool", "callId": "c1", "tool": "bash"},
            {"kind": "tool", "messageID": "m1", "order": 2, "callId": "c1", "tool": "bash", "phase": "running",
                "input": {"command": "ls"}, "startedAtMs": 1000},
            {"kind": "block", "messageID": "m1", "order": 3, "blockKind": "tool_result", "callId": "c1"},
            {"kind": "block", "messageID": "m1", "order": 4, "blockKind": "text"},
            {"kind": "display", "messageID": "m1", "order": 4, "partType": "text", "chunk": "Then."},
            {"kind": "display_end"}
        ]),
    ));
    reading.rest();
    assert_eq!(
        reading.shows(),
        ["words First.", "call running", "words Then."]
    );
    let copy = rows(
        json!([{"messageId": "m1", "ordinal": 2, "role": "assistant", "parts": [
            {"type": "text", "text": "First.", "order": 0},
            {"type": "file", "filename": "plan.png", "mime": "image/png", "byteCount": 10, "order": 1},
            {"type": "tool", "tool": "bash", "callId": "c1", "order": 2, "input": {"command": "ls"},
                "startedAtMs": 1000, "finishedAtMs": 1200},
            {"type": "text", "text": "Then.", "order": 4}
        ]}]),
    );
    reading.update(Update::Turns(copy.clone()));
    reading.rest();
    assert_eq!(reading.shows(), ["words First.", "call", "words Then."]);
    assert_eq!(stored_view(copy), ["words First.", "call", "words Then."]);
}

/// The ids of the rows the chat shows now.
fn ids(reading: &Reading) -> Vec<String> {
    reading.app.chats[&reading.agent]
        .projected()
        .0
        .iter()
        .flat_map(|item| match item {
            Item::Work { entries, .. } => {
                entries.iter().map(|entry| entry.id().to_string()).collect()
            }
            other => vec![other.id().to_string()],
        })
        .collect()
}

/// The chat polled at `at`, and how long until it next asks to be.
fn wake(reading: &mut Reading, at: Instant) -> Option<Duration> {
    reading.now = at;
    let shown = reading.app.shown_chats(crate::state::FIRST);
    let (_, due) = reading
        .app
        .fill_chats_at(&shown, &HashSet::new(), Some(at), false);
    reading.app.sync_chat_panes(crate::state::FIRST);
    due
}

/// Follows only the wakes the chat asks for, from `from`, until the pane
/// draws `until`: each change the pane drew on the way, in order, and
/// when it drew `until`. Fails if the chat stops asking for a wake first,
/// or takes longer than `within`.
fn follow_wakes(
    reading: &mut Reading,
    from: Instant,
    until: &[&str],
    within: Duration,
) -> (Vec<Vec<String>>, Instant) {
    let mut at = from;
    let mut drew: Vec<Vec<String>> = Vec::new();
    loop {
        let due = wake(reading, at);
        let now = reading.drawn();
        if drew.last() != Some(&now) {
            drew.push(now.clone());
        }
        if now == until {
            return (drew, at);
        }
        let due = due.unwrap_or_else(|| panic!("no wake asked for; drew {drew:?}"));
        // A wake due at once comes with the next frame.
        at += due.max(Duration::from_millis(1));
        assert!(at - from <= within, "not drawn within {within:?}: {drew:?}");
    }
}

/// Whether every row drawn in `drew` shows a start of `words` and nothing
/// else, or nothing at all yet.
fn only_live_words(drew: &[Vec<String>], words: &str) -> bool {
    drew.iter().all(|rows| match &rows[..] {
        [] => true,
        [one] => one
            .strip_prefix("words ")
            .is_some_and(|shown| words.starts_with(shown.trim_end())),
        _ => false,
    })
}

/// A call the stream shows running runs on screen only while the
/// session's calls can run: not while its run is paused, nor once the
/// session is out of a turn.
#[test]
fn a_live_call_runs_on_screen_only_while_its_session_can_run_it() {
    let run = |state: &str| LastRun {
        run_id: "r1".into(),
        state: state.into(),
        ..LastRun::default()
    };
    let mut reading = Reading::new();
    reading.watch(&notices("say-before-streaming-call"));
    assert_eq!(reading.shows(), ["words On it.", "call running"]);
    reading.update(Update::Run(run("paused")));
    reading.rest();
    assert_eq!(reading.shows(), ["words On it.", "call"], "paused");
    reading.update(Update::Run(run("active")));
    reading.rest();
    assert_eq!(reading.shows(), ["words On it.", "call running"], "resumed");
    reading.update(Update::Run(run("ended")));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    assert_eq!(reading.shows(), ["words On it.", "call"], "idle");
}

/// A finished reply whose stored copy holds other words hands over as
/// soon as the next reply begins and the copy is there: a finished reply
/// shows whole, so nothing is left to reveal, and the copy has no wait of
/// its own, so the chat asks for no wake.
#[test]
fn a_finished_reply_hands_over_to_other_stored_words_without_a_wait() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.now = Instant::now();
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "a", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "a", "order": 0, "partType": "text", "chunk": "First words."},
            {"kind": "display_end"}
        ]),
    ));
    reading.update(Update::Turns(rows(json!([{"messageId": "a", "ordinal": 2,
        "role": "assistant", "parts": [{"type": "text", "order": 0, "text": "First, other words."}]}]))));
    reading.notice(&numbered(
        5,
        json!([{"kind": "block", "messageID": "b", "order": 0, "blockKind": "text"}]),
    ));
    let next = reading.now + Duration::from_millis(16);
    let due = wake(&mut reading, next);
    assert_eq!(reading.drawn(), ["words First, other words."]);
    assert_eq!(due, None, "asked to be woken again");
}

/// A saved reply shorter than the words the stream showed, with no end
/// from the stream, takes their place on a wake the chat asks for as the
/// reveal of those words finishes: no extra live word stays drawn past the
/// reveal, and the chat asks for no wake after. Words or an end the stream
/// sends late never bring the live words back.
#[test]
fn a_shorter_saved_reply_takes_over_as_its_reveal_finishes_and_stays() {
    let words = "Done now, and a few words more";
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.now = Instant::now();
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": words}
        ]),
    ));
    // The words have begun to show when the copy arrives.
    for _ in 0..4 {
        reading.poll();
    }
    let begun = reading.drawn();
    assert!(
        only_live_words(std::slice::from_ref(&begun), words) && !begun.is_empty(),
        "{begun:?}"
    );
    reading.update(Update::Turns(rows(json!([{"messageId": "m", "ordinal": 2,
        "role": "assistant", "parts": [{"type": "text", "order": 0, "text": "Done."}]}]))));
    // The reveal never goes slower than 30 characters a second, and asks
    // to be woken at most 200 ms ahead: the copy stands by then.
    let within = Duration::from_secs_f32(words.len() as f32 / 30.) + Duration::from_millis(200);
    let from = reading.now;
    let (drew, at) = follow_wakes(&mut reading, from, &["words Done."], within);
    let (_, before) = drew.split_last().unwrap();
    assert!(only_live_words(before, words), "{drew:?}");
    assert!(
        !before.is_empty(),
        "the copy took words still revealing: {drew:?}"
    );
    assert_eq!(
        wake(&mut reading, at + Duration::from_millis(16)),
        None,
        "asked to be woken again"
    );
    assert!(!reading.notice(&numbered(
        4,
        json!([{"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": " And late words."}]),
    )));
    assert_eq!(reading.drawn(), ["words Done."], "late words showed");
    assert!(!reading.notice(&numbered(5, json!([{"kind": "display_end"}]))));
    reading.rest();
    assert_eq!(
        reading.drawn(),
        ["words Done."],
        "a late end brought words back"
    );
}

/// A saved copy that arrives while the reply's words are still revealing
/// waits for them: they go on showing, growing in place, until the reveal
/// has shown them all, and only then does the copy take their place.
#[test]
fn a_saved_copy_waits_for_the_words_still_revealing() {
    let words = "Checking each of the five places in their order now";
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.now = Instant::now();
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": words}
        ]),
    ));
    for _ in 0..5 {
        reading.poll();
    }
    let early = reading.drawn();
    assert!(
        only_live_words(std::slice::from_ref(&early), words) && !early.is_empty(),
        "{early:?}"
    );
    reading.update(Update::Turns(rows(json!([{"messageId": "m", "ordinal": 2,
        "role": "assistant", "parts": [{"type": "text", "order": 0, "text": "Checked."}]}]))));
    let mut drew = vec![early];
    for _ in 0..120 {
        reading.poll();
        let now = reading.drawn();
        if now == ["words Checked."] {
            break;
        }
        if drew.last() != Some(&now) {
            drew.push(now);
        }
    }
    assert_eq!(reading.drawn(), ["words Checked."]);
    assert!(only_live_words(&drew, words), "{drew:?}");
    assert!(
        drew.len() > 1,
        "the copy took the place of words still revealing: {drew:?}"
    );
    assert!(
        drew.windows(2)
            .all(|pair| pair[1][0].len() > pair[0][0].len()),
        "{drew:?}"
    );
}

/// A saved reply that holds less than the stream showed stands for all of
/// it: a passage it doesn't hold at all goes once its words have shown,
/// with no end from the stream, and a saved reply with no parts takes
/// every live word away the same way.
#[test]
fn a_passage_the_saved_reply_does_not_hold_goes_without_an_end() {
    let first = json!({"type": "text", "order": 0, "text": "First part."});
    for (parts, rest) in [
        (json!([first]), &["words First part."][..]),
        (json!([]), &[][..]),
    ] {
        let mut reading = Reading::new();
        reading.watch(&notices("five-blocks")[..1]);
        reading.now = Instant::now();
        reading.notice(&numbered(
            2,
            json!([
                {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
                {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "First part."},
                {"kind": "block", "messageID": "m", "order": 1, "blockKind": "text"},
                {"kind": "display", "messageID": "m", "order": 1, "partType": "text", "chunk": "Then a second part, which goes on for a while"}
            ]),
        ));
        // The copy arrives while the second passage is revealing.
        for _ in 0..60 {
            if reading.drawn().iter().any(|row| row.contains("Then")) {
                break;
            }
            reading.poll();
        }
        let begun = reading.drawn();
        assert!(
            begun
                .iter()
                .any(|row| row.contains("Then") && !row.contains("a while")),
            "{begun:?}"
        );
        let copy =
            rows(json!([{"messageId": "m", "ordinal": 2, "role": "assistant", "parts": parts}]));
        assert_eq!(copy.len(), 1, "the saved reply was not read");
        reading.update(Update::Turns(copy));
        let from = reading.now;
        let (drew, at) = follow_wakes(&mut reading, from, rest, Duration::from_secs(2));
        assert!(
            drew.len() > 1,
            "{rest:?}: the copy took words still revealing"
        );
        assert_eq!(
            wake(&mut reading, at + Duration::from_millis(16)),
            None,
            "{rest:?}: asked to be woken again"
        );
        reading.rest();
        assert_eq!(reading.drawn(), rest);
    }
}

/// A complete reply with no saved copy yet stays drawn while the turn goes
/// on, however long that takes: only its copy, or the end of the turn,
/// takes it away.
#[test]
fn a_reply_waiting_for_its_saved_copy_stays_while_the_turn_goes_on() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    let origin = Instant::now();
    reading.now = origin;
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "w", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "w", "order": 0, "partType": "text", "chunk": "Still mine."},
            {"kind": "display_end"}
        ]),
    ));
    // A second on, the reply has shown whole and nothing waits.
    let first = origin + Duration::from_secs(1);
    assert_eq!(wake(&mut reading, first), None);
    assert_eq!(reading.drawn(), ["words Still mine."]);
    wake(&mut reading, first + UNMATCHED_GRACE * 2);
    assert_eq!(reading.drawn(), ["words Still mine."]);
}

/// A complete reply no copy holds, once the session is out of a turn,
/// asks to be woken exactly when its let-go wait ends, and goes then.
#[test]
fn an_unstored_reply_wakes_exactly_to_be_let_go() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    // One origin for every time below, taken before the reply is marked
    // complete, so the stream's clock and the chat's agree.
    let origin = Instant::now();
    reading.now = origin;
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "u", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "u", "order": 0, "partType": "text", "chunk": "Lost words."},
            {"kind": "display_end"}
        ]),
    ));
    reading.update(Update::Activity(Activity::Idle));
    // A second on, the reply has shown whole and only the let-go waits.
    let first = origin + Duration::from_secs(1);
    let due = wake(&mut reading, first).expect("a wake for the let-go");
    let waited = UNMATCHED_GRACE - Duration::from_secs(1);
    assert!(
        due > waited && due < waited + Duration::from_millis(500),
        "{due:?}"
    );
    wake(&mut reading, first + due - Duration::from_millis(1));
    assert_eq!(reading.shows(), ["words Lost words."], "let go early");
    let after = wake(&mut reading, first + due);
    assert!(reading.shows().is_empty(), "{:?}", reading.shows());
    assert_eq!(after, None, "asked to be woken again");
}

/// Out of a turn, with no end from the stream, a stored copy holding
/// exactly the reply's last passage finishes it: its last word shows, the
/// copy takes its place, and the chat asks for no more wakes.
#[test]
fn a_stored_last_passage_finishes_the_reply_out_of_a_turn() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "Done now"}
        ]),
    ));
    reading.rest();
    assert_eq!(
        reading.shows(),
        ["words Done"],
        "the last word showed before its end"
    );
    reading.update(Update::Turns(rows(json!([{"messageId": "m", "ordinal": 2,
        "role": "assistant", "parts": [{"type": "text", "order": 0, "text": "Done now"}]}]))));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    assert_eq!(reading.shows(), ["words Done now"]);
    // Both versions use the same keyboard target. Check the handover
    // separately: no live passage should still stand in for the saved one.
    assert_eq!(ids(&reading), ["question:0", "m:o0"]);
    let transcript = reading.app.data.transcripts.of(&reading.key).unwrap();
    let chat = &reading.app.chats[&reading.agent];
    let copy = transcript
        .messages
        .iter()
        .find(|row| row.message_id == "m")
        .unwrap();
    assert!(
        writing_of(
            transcript,
            chat.stored_history.as_ref().unwrap(),
            chat.reveal().0,
            Some(copy),
            false,
            reading.now
        )
        .is_empty(),
        "the copy did not take its place"
    );
    let now = reading.now;
    assert_eq!(wake(&mut reading, now + Duration::from_millis(16)), None);
}

/// Stop the recording on the frame that changes only the message id.
/// Checking only after the next frame would miss a blank frame here.
#[test]
fn a_pi_rename_does_not_restart_the_words_already_shown() {
    let mut reading = Reading::on(&harness_of("pi"));
    let stream: Vec<_> = notices("pi").iter().flat_map(|n| one_by_one(n)).collect();
    assert_eq!(stream.len(), 7);
    reading.watch(&stream[..5]);
    let before = reading.shows();
    assert_eq!(before.first().unwrap(), "words Ordered reply");
    assert!(!reading.notice(&stream[5]));
    assert_eq!(reading.shows(), before, "only the id changed");
    assert!(!reading.notice(&stream[6]));
    reading.rest();
    assert_eq!(reading.shows(), ["words Ordered reply", "call running"]);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
}

#[test]
fn a_pi_reply_keeps_its_row_identity_until_the_running_call_arrives() {
    let mut reading = Reading::on(&harness_of("pi"));
    let stream: Vec<_> = notices("pi").iter().flat_map(|n| one_by_one(n)).collect();
    reading.watch(&stream[..5]);
    let before = ids(&reading);
    assert_eq!(reading.shows(), ["words Ordered reply", "call"]);
    let target = format!("row-{}", before.last().unwrap());
    reading.pick_call(&target);
    reading.watch(&stream[5..]);
    assert_eq!(reading.shows(), ["words Ordered reply", "call running"]);
    assert_eq!(ids(&reading), before);
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
    let (_, origins) = reading.app.chats[&reading.agent].projected();
    assert_eq!(origins[before.last().unwrap()], "bdac2b21");
}

/// A separate history read can name the stored id before the live feed
/// does. Keep the call selected in either order, even after it finishes.
#[test]
fn a_pi_call_stays_selected_when_the_page_or_the_stream_names_it_first() {
    let stream: Vec<_> = notices("pi").iter().flat_map(|n| one_by_one(n)).collect();
    assert_eq!(stream.len(), 7);
    // The recorded page was read while the selected call still ran. Finish
    // that same call on it, as the next page read holds it, so the test
    // also covers the selection surviving the call's end.
    let mut body: Value = serde_json::from_slice(&sample("pi-page.json")).unwrap();
    assert_eq!(body["result"]["liveIDs"][0]["messageID"], "bdac2b21");
    let call = &mut body["result"]["messages"][1]["parts"][2];
    assert_eq!(call["callId"], "call_ordered");
    assert!(call.get("finishedAtMs").is_none());
    call["finishedAtMs"] = json!(1797168318900_u64);
    let copy = page(body.to_string().as_bytes()).unwrap();
    for boundary in [5, 6, 7] {
        let mut reading = Reading::on(&harness_of("pi"));
        reading.watch(&stream[..5]);
        let before = ids(&reading);
        let target = format!("row-{}", before.last().unwrap());
        reading.pick_call(&target);
        reading.watch(&stream[5..boundary]);
        reading.update(Update::Page(copy.clone()));
        reading.poll();
        assert_eq!(
            reading.pane().ringed(),
            Some(target.as_str()),
            "after frame {boundary}"
        );
        reading.watch(&stream[boundary..]);
        reading.rest();
        assert_eq!(reading.shows(), [ASKED, "words Ordered reply", "call"]);
        // The page holds its own question in place of this chat's; every
        // row of the reply keeps its id.
        let after = ids(&reading);
        assert_eq!(after.len(), before.len());
        assert_eq!(after[1..], before[1..]);
        assert_eq!(reading.pane().ringed(), Some(target.as_str()));
        let (_, origins) = reading.app.chats[&reading.agent].projected();
        assert_eq!(origins[before.last().unwrap()], "bdac2b21");
    }
}

/// A provider can finish a passage without writing any words. OpenCode 2
/// does that before a real read. A known, empty position is not a gap.
#[test]
fn opencode2_can_show_a_running_call_after_a_known_empty_passage() {
    let mut reading = Reading::on(&harness_of("opencode2"));
    let baseline =
        include_bytes!("../fixtures/phone-reader-ordered-v6/opencode2-02-watch-notice.json");
    let next = include_bytes!("../fixtures/phone-reader-ordered-v6/opencode2-03-watch-notice.json");
    let mut next: Value = serde_json::from_slice(next).unwrap();
    // Stop the recording just before the answer, while the call is running.
    next["frames"].as_array_mut().unwrap().truncate(5);
    next["seq"] = json!(6);
    assert_eq!(next["frames"][4]["frame"]["phase"], "running");
    reading.watch(&[baseline.to_vec(), serde_json::to_vec(&next).unwrap()]);
    assert_eq!(reading.shows(), ["words Ordered reply", "call running"]);
}

#[test]
fn a_running_call_after_an_empty_block_keeps_its_target_when_the_words_arrive() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.watch(&[numbered(2, json!([
        {"kind":"block","messageID":"m","order":0,"blockKind":"text"},
        {"kind":"block","messageID":"m","order":1,"blockKind":"tool","tool":"read","callId":"next"},
        {"kind":"tool","messageID":"m","order":1,"tool":"read","callId":"next","phase":"running","startedAtMs":990,"asOfMs":1100}
    ]))]);
    assert_eq!(reading.shows(), ["call running"]);
    let before = ids(&reading);
    let target = format!("row-{}", before.last().unwrap());
    reading.pick_call(&target);
    reading.watch(&[numbered(
        5,
        json!([
            {"kind":"display","messageID":"m","order":0,"partType":"text","chunk":"Before"}
        ]),
    )]);
    assert_eq!(reading.shows(), ["words Before", "call running"]);
    assert_eq!(ids(&reading).last(), before.last());
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
}

/// A standalone message from the recording's module appears as a notice
/// before the reply, not as the person's question or part of a tool result.
const ASKED: &str = "arrival Write a short reply and call the echo tool.";
const ASKED_IN_GAP: &str = "arrival Write a reply during an event-stream gap.";

/// The ids of the call rows the chat shows now, in order.
fn call_ids(reading: &Reading) -> Vec<String> {
    let mut out = Vec::new();
    for item in reading.app.chats[&reading.agent].projected().0 {
        if let Item::Work { entries, .. } = item {
            for entry in entries {
                if let Entry::Call(call) = entry {
                    out.push(call.id.clone());
                }
            }
        }
    }
    out
}

/// Picks the one call the chat shows, as the person would with the keys,
/// and returns its keyboard target.
fn pick_the_call(reading: &mut Reading) -> String {
    let calls = call_ids(reading);
    assert_eq!(calls.len(), 1, "{:?}", reading.shows());
    let target = format!("row-{}", calls[0]);
    reading.pick_call(&target);
    target
}

/// Claude Code's recorded reply: an empty passage, its words and its call,
/// the call running when the reply is stored. The stored page takes each
/// place over with the same rows and the picked call. Once the call
/// returns, Claude Code stores the reply again without its empty first
/// passage, its words and call keeping orders 1 and 2: nothing moves, the
/// call is the same row, and the next reply follows.
#[test]
fn claude_code_reply_and_its_shortened_rewrite_keep_the_rows_and_the_picked_call() {
    let mut reading = Reading::on(&harness_of("claude-code"));
    assert_eq!(reading.key.0, "claude-code");
    reading.watch(&notices("claude-code"));
    assert_eq!(reading.shows(), ["words Ordered reply", "call running"]);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
    let live = ids(&reading);
    let target = pick_the_call(&mut reading);
    reading.update(Update::Page(page_of("claude-code")));
    reading.rest();
    assert_eq!(
        reading.shows(),
        [ASKED, "words Ordered reply", "call running"]
    );
    assert_eq!(ids(&reading)[1..], live[1..], "the stored page");
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
    let rewrite = page_of("claude-code-after-rewrite");
    let reply = rewrite
        .messages
        .iter()
        .find(|row| row.message_id == "msg_conformance_4")
        .unwrap();
    assert!(reply.part_at(0).is_none() && reply.part_at(1).is_some() && reply.part_at(2).is_some());
    reading.update(Update::Page(rewrite.clone()));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    let at_rest = [ASKED, "words Ordered reply", "call", "words All done"];
    assert_eq!(reading.shows(), at_rest);
    let after = ids(&reading);
    assert_eq!(after[1..3], live[1..], "the rewrite moved a row");
    assert_eq!(call_ids(&reading).len(), 1);
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
    assert_eq!(stored_view(rewrite.messages), at_rest, "as stored");
}

/// Claude Code's stored page read before its live frames: the frames
/// replayed after it add no row and never show the call twice.
#[test]
fn claude_code_page_before_its_frames_shows_each_row_once() {
    let mut reading = Reading::on(&harness_of("claude-code"));
    reading.update(Update::Page(page_of("claude-code")));
    reading.rest();
    let stored = ids(&reading);
    assert_eq!(reading.shows()[..2], [ASKED, "words Ordered reply"]);
    reading.watch(&notices("claude-code"));
    assert_eq!(
        reading.shows(),
        [ASKED, "words Ordered reply", "call running"]
    );
    assert_eq!(ids(&reading), stored, "the frames added or replaced a row");
    assert_eq!(call_ids(&reading).len(), 1);
}

/// OpenCode 2's recorded reply, every stored part carrying its order: the
/// page takes each place over with the same rows, and the picked call
/// stays picked.
#[test]
fn opencode2_reply_hands_over_to_its_page_with_the_picked_call() {
    let mut reading = Reading::on(&harness_of("opencode2"));
    assert_eq!(reading.key.0, "opencode2");
    reading.watch(&notices("opencode2"));
    // The recording sends no end, so the reply's last word waits for it.
    let live_rows = ["words Ordered reply", "call", "words All"];
    assert_eq!(reading.shows(), live_rows);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);
    let live = ids(&reading);
    let target = pick_the_call(&mut reading);
    let stored = page_of("opencode2");
    reading.update(Update::Page(stored.clone()));
    reading.rest();
    let at_rest = [ASKED, "words Ordered reply", "call", "words All done"];
    assert_eq!(reading.shows(), at_rest);
    assert_eq!(ids(&reading)[1..], live[1..], "the stored page");
    assert_eq!(call_ids(&reading).len(), 1);
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
    assert_eq!(stored_view(stored.messages), at_rest, "as stored");
}

/// A reply the runner can't give orders: its first block was announced as
/// reasoning but stored as empty text, so the stored row carries no order.
/// On each runner the stored row replaces the reply's live rows whole,
/// its call found by its id: one call row, the picked one, and the next
/// reply, ordered as usual, follows. Claude Code's live words for the next
/// reply were lost, so nothing of either shows until the page.
#[test]
fn an_unrepairable_reply_is_replaced_whole_by_its_stored_row() {
    let at_rest = [ASKED, "words Mislabelled reply", "call", "words All done"];
    // Every case is checked before a lost selection fails the test, so one
    // run names each runner whose selection is lost.
    let mut lost = Vec::new();
    for (case, live_rows) in [
        (
            "opencode2-unrepairable",
            &["words Mislabelled reply", "call", "words All done"][..],
        ),
        (
            "pi-unrepairable",
            &["words Mislabelled reply", "call", "words All done"][..],
        ),
        ("claude-code-unrepairable", &[][..]),
    ] {
        let mut reading = Reading::on(&harness_of(case));
        reading.watch(&notices(case));
        assert_eq!(reading.shows(), live_rows, "{case} live");
        let picked = (!live_rows.is_empty()).then(|| pick_the_call(&mut reading));
        let stored = page_of(case);
        reading.update(Update::Page(stored.clone()));
        reading.rest();
        assert_eq!(reading.shows(), at_rest, "{case} stored");
        let calls = call_ids(&reading);
        assert_eq!(calls.len(), 1, "{case}");
        if let Some(target) = picked
            && reading.pane().ringed() != Some(target.as_str())
        {
            lost.push(format!(
                "{case}: picked {target}, now {:?}, the call row is {}",
                reading.pane().ringed(),
                calls[0]
            ));
        }
        assert_eq!(stored_view(stored.messages), at_rest, "{case} as stored");
    }
    assert!(lost.is_empty(), "the picked call was lost: {lost:#?}");
}

fn ordered_v7(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/fixtures/phone-reader-ordered-v7/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn drawn_calls(reading: &Reading) -> Vec<&crate::chat::items::Call> {
    use crate::chat::rows::What;
    reading
        .pane()
        .drawn_rows()
        .filter_map(|row| match &row.what {
            What::Entry(entry) => Some(&**entry),
            _ => None,
        })
        .filter_map(|entry| match entry {
            Entry::Call(call) => Some(call),
            _ => None,
        })
        .collect()
}

/// A tool frame with or without a live order still names the same call on
/// the saved reply. Its resend after a gap must not add another card, and
/// the next reply's lost live words must show once its saved page arrives.
#[test]
fn claude_code_unrepairable_handover_draws_the_same_call_and_final_reply_in_v6_and_v7() {
    let case = "claude-code-unrepairable";
    for (version, load, order) in [
        (6, sample as fn(&str) -> Vec<u8>, None),
        (7, ordered_v7, Some(2)),
    ] {
        let context = |page_first| format!("v{version}, page before gap: {page_first}");
        let stream: Vec<_> = (2..=4)
            .flat_map(|n| one_by_one(&load(&format!("{case}-0{n}-watch-notice.json"))))
            .collect();
        assert_eq!(stream.len(), 9);
        let saved = page(&load(&format!("{case}-page.json"))).unwrap();
        for i in [5, 8] {
            let body: Value = serde_json::from_slice(&stream[i]).unwrap();
            let frame = &body["frames"][0]["frame"];
            assert_eq!(frame["kind"], "tool");
            assert_eq!(frame.get("order"), order.map(Value::from).as_ref());
        }
        for page_first in [true, false] {
            let mut reading = Reading::on("claude-code");
            let context = context(page_first);
            let expected_id = ("msg_conformance_7", "call_unrepairable");
            let assert_call = |reading: &Reading, running| {
                let calls = drawn_calls(reading);
                assert_eq!(calls.len(), 1, "{context}");
                assert_eq!(
                    crate::chat::call_row::parse(&calls[0].id),
                    Some(expected_id),
                    "{context}"
                );
                assert_eq!(
                    matches!(calls[0].trailing, Some(Trailing::Running { .. })),
                    running,
                    "{context}"
                );
            };
            reading.watch(&stream[..7]);
            assert_eq!(
                reading.drawn(),
                ["words Mislabelled reply", "call running"],
                "{context}"
            );
            assert_call(&reading, true);
            if page_first {
                reading.update(Update::Page(saved.clone()));
                reading.rest();
                assert_call(&reading, false);
            }
            for frame in &stream[7..] {
                reading.watch(std::slice::from_ref(frame));
                if page_first {
                    assert_call(&reading, false);
                } else {
                    assert!(
                        reading.drawn().is_empty(),
                        "{context}: the gap kept an unsaved row"
                    );
                }
            }
            if !page_first {
                reading.update(Update::Page(saved.clone()));
            }
            reading.update(Update::Activity(Activity::Idle));
            reading.rest();
            assert_eq!(
                reading.drawn(),
                [ASKED, "words Mislabelled reply", "call", "words All done"],
                "{context}"
            );
            assert_call(&reading, false);
        }
    }
}

/// The Pi runner gives a live reply a different id when it saves it. The
/// page can name that id before or after the watch reports the change. The
/// recorded end time must win over the running tool frame in either order.
#[test]
fn pi_v7_finished_page_hands_over_across_the_rekey_and_running_frame() {
    use alfonso_core::wire::transcript::Part;

    let stream: Vec<_> = (2..=3)
        .flat_map(|n| one_by_one(&ordered_v7(&format!("pi-0{n}-watch-notice.json"))))
        .collect();
    assert_eq!(stream.len(), 7);
    let saved = page(&ordered_v7("pi-page.json")).unwrap();
    let live_id = "live-35c6718e-6cd3-493d-a916-c9e645d33fa5";
    let stored_id = "0810dc5a";
    assert_eq!(saved.live_ids.len(), 1);
    assert_eq!(
        (
            saved.live_ids[0].live_id.as_str(),
            saved.live_ids[0].message_id.as_str()
        ),
        (live_id, stored_id)
    );
    let reply = saved
        .messages
        .iter()
        .find(|row| row.message_id == stored_id)
        .unwrap();
    let (_, part) = reply.part_at(2).unwrap();
    assert!(
        matches!(part, Part::Tool { call_id: Some(id), started_at_ms: Some(1_797_259_122_280),
        finished_at_ms: Some(1_797_259_122_304), .. } if id.as_ref() == "call_ordered")
    );

    for boundary in [5, 6, 7] {
        let mut reading = Reading::on("pi");
        reading.watch(&stream[..5]);
        let call = crate::chat::call_row::id(live_id, "call_ordered");
        let target = format!("row-{call}");
        reading.pick_call(&target);
        reading.watch(&stream[5..boundary]);
        reading.update(Update::Page(saved.clone()));
        reading.poll();
        assert_eq!(
            reading.pane().ringed(),
            Some(target.as_str()),
            "after frame {boundary}"
        );
        reading.watch(&stream[boundary..]);
        reading.rest();
        assert_eq!(
            reading.drawn(),
            [ASKED, "words Ordered reply", "call"],
            "after frame {boundary}"
        );
        let calls = drawn_calls(&reading);
        assert_eq!(calls.len(), 1, "after frame {boundary}");
        assert_eq!(calls[0].id, call);
        assert_eq!(calls[0].end, 1_797_259_122_304);
        assert_eq!(reading.pane().ringed(), Some(target.as_str()));
        let (_, origins) = reading.app.chats[&reading.agent].projected();
        assert_eq!(origins[&call], stored_id);
    }
}

/// A reply the runner can't order, its two calls apart on the stream with
/// the first one's result between them, stored with an empty passage first
/// and its calls the other way round, beside a later message reusing the
/// picked call's id: each call keeps its row through the handover, the
/// other message's call has a row of its own, and the picked call stays
/// picked.
#[test]
fn each_call_keeps_its_row_when_an_unordered_copy_stores_them_in_another_order() {
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.watch(&[numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "Two reads."},
            {"kind": "block", "messageID": "m", "order": 1, "blockKind": "tool", "tool": "read", "callId": "first"},
            {"kind": "tool", "messageID": "m", "order": 1, "tool": "read", "callId": "first",
                "phase": "answered", "startedAtMs": 990, "finishedAtMs": 1000, "asOfMs": 1100},
            {"kind": "block", "messageID": "m", "order": 2, "blockKind": "tool_result", "callId": "first"},
            {"kind": "block", "messageID": "m", "order": 3, "blockKind": "tool", "tool": "read", "callId": "second"},
            {"kind": "tool", "messageID": "m", "order": 3, "tool": "read", "callId": "second",
                "phase": "running", "startedAtMs": 1010, "asOfMs": 1100}
        ]),
    )]);
    assert_eq!(
        reading.shows(),
        ["words Two reads.", "call", "call running"]
    );
    let live = call_ids(&reading);
    let target = format!("row-{}", live[1]);
    reading.pick_call(&target);
    let copy = rows(json!([
        {"messageId": "m", "ordinal": 2, "role": "assistant", "parts": [
            {"type": "text", "text": ""},
            {"type": "text", "text": "Two reads."},
            {"type": "tool", "tool": "read", "callId": "second", "status": "completed",
                "startedAtMs": 1010, "finishedAtMs": 1200},
            {"type": "tool", "tool": "read", "callId": "first", "status": "completed",
                "startedAtMs": 990, "finishedAtMs": 1000}
        ]},
        {"messageId": "n", "ordinal": 3, "role": "assistant", "parts": [
            {"type": "tool", "tool": "read", "callId": "second", "status": "completed",
                "startedAtMs": 1300, "finishedAtMs": 1400}
        ]}
    ]));
    assert_eq!(
        copy[0].placement(),
        alfonso_core::wire::transcript::Placement::Unordered
    );
    reading.update(Update::Turns(copy));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    assert_eq!(
        reading.shows(),
        ["words Two reads.", "call", "call", "call"]
    );
    assert_eq!(
        call_ids(&reading),
        [
            live[1].clone(),
            live[0].clone(),
            crate::chat::call_row::id("n", "second")
        ],
        "a call's row changed at the handover"
    );
    assert_eq!(reading.pane().ringed(), Some(target.as_str()));
}

/// A reply whose live words were lost: after the gap nothing of it shows
/// live, and its stored row, read before or after the frames, shows it
/// whole. The gap never takes a stored row away.
#[test]
fn a_reply_whose_live_words_were_lost_shows_once_stored() {
    let at_rest = [ASKED_IN_GAP, "words Recovered at storage"];
    for case in ["opencode2-gap", "pi-gap", "claude-code-gap"] {
        let mut reading = Reading::on(&harness_of(case));
        reading.watch(&notices(case));
        assert!(reading.shows().is_empty(), "{case}: {:?}", reading.shows());
        reading.update(Update::Page(page_of(case)));
        reading.rest();
        assert_eq!(reading.shows(), at_rest, "{case} stored");
        let mut reading = Reading::on(&harness_of(case));
        reading.update(Update::Page(page_of(case)));
        reading.rest();
        assert_eq!(reading.shows(), at_rest, "{case} page first");
        reading.watch(&notices(case));
        assert_eq!(reading.shows(), at_rest, "{case}: the gap took the page");
        assert_eq!(stored_view(page_of(case).messages), at_rest, "{case}");
    }
}

/// Claude Code sends the stored reply's call again after the gap. When the
/// page already holds the call ended, the call never shows running, before
/// the gap or after it. When the page was read while the call still ran,
/// the call sent again shows running on the stored row, and the page that
/// ends it ends it on screen, one call row throughout.
#[test]
fn claude_codes_call_sent_again_after_the_gap_follows_its_stored_row() {
    let case = "claude-code-unrepairable";
    let at_rest = [ASKED, "words Mislabelled reply", "call", "words All done"];
    let mut reading = Reading::on(&harness_of(case));
    reading.update(Update::Page(page_of(case)));
    reading.rest();
    assert_eq!(reading.shows(), at_rest);
    reading.watch(&notices(case));
    assert_eq!(reading.shows(), at_rest);
    assert!(
        reading
            .seen
            .iter()
            .flatten()
            .all(|row| row != "call running"),
        "an ended call ran again: {:?}",
        reading.seen
    );
    assert_eq!(call_ids(&reading).len(), 1);

    let mut body: Value = serde_json::from_slice(&sample(&format!("{case}-page.json"))).unwrap();
    let call = &mut body["result"]["messages"][1]["parts"][1];
    assert_eq!(call["callId"], "call_unrepairable");
    call.as_object_mut()
        .unwrap()
        .remove("finishedAtMs")
        .unwrap();
    let running = page(body.to_string().as_bytes()).unwrap();
    let mut reading = Reading::on(&harness_of(case));
    reading.update(Update::Page(running));
    reading.rest();
    let calls = call_ids(&reading);
    reading.watch(&notices(case));
    assert_eq!(
        reading.shows(),
        [
            ASKED,
            "words Mislabelled reply",
            "call running",
            "words All done"
        ]
    );
    assert_eq!(call_ids(&reading), calls);
    reading.update(Update::Page(page_of(case)));
    reading.rest();
    assert_eq!(reading.shows(), at_rest);
    assert_eq!(call_ids(&reading), calls);
}

/// The runner records both models when Claude Opus 5.5 refuses and Claude
/// Opus 4.8 answers instead.
fn fallback() -> Value {
    json!({"requested": "claude-opus-5-5", "answered": "claude-opus-4-8",
        "by": "provider", "cause": "refused_here"})
}

/// The notes under replies another model wrote that the chat shows now,
/// each with the id of the row above it.
fn fallback_notes(reading: &Reading) -> Vec<(String, String)> {
    let items = reading.app.chats[&reading.agent].projected().0;
    items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| match item {
            Item::Line(line) if line.models.is_some() => {
                Some((line.id.clone(), items[at - 1].id().to_owned()))
            }
            _ => None,
        })
        .collect()
}

/// A message's note waits while its last words still reveal from the
/// stream, and while they may still grow in the turn: put under its first
/// passage, it would move once the second stood as saved. Once the turn
/// ends there is one note, under the last passage, the same as a chat
/// holding only the saved message shows.
#[test]
fn a_fallback_note_waits_below_words_still_revealing_and_then_comes_once() {
    let first = "The western ridge.";
    let second = "It stands forty metres above the eastern one, by the survey of last spring.";
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.now = Instant::now();
    reading.notice(&numbered(
        2,
        json!([
            {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": first},
            {"kind": "block", "messageID": "m", "order": 1, "blockKind": "text"},
            {"kind": "display", "messageID": "m", "order": 1, "partType": "text", "chunk": second}
        ]),
    ));
    let whole_first = format!("words {first}");
    for _ in 0..300 {
        let shows = reading.shows();
        if shows.len() == 2 && shows[0] == whole_first {
            break;
        }
        reading.poll();
    }
    let begun = reading.shows();
    assert!(
        begun.len() == 2 && begun[0] == whole_first && begun[1] != format!("words {second}"),
        "the second passage is still revealing: {begun:?}"
    );
    let saved = rows(json!([{"messageId": "m", "ordinal": 2, "role": "assistant",
        "modelFallback": fallback(), "parts": [
            {"type": "text", "order": 0, "text": first},
            {"type": "text", "order": 1, "text": second}]}]));
    reading.update(Update::Turns(saved.clone()));
    let mut polls = 0;
    while reading.shows() != [whole_first.clone(), format!("words {second}")] {
        reading.poll();
        assert!(
            fallback_notes(&reading).is_empty(),
            "a note while the words reveal: {:?}",
            reading.shows()
        );
        polls += 1;
        assert!(polls < 300, "never revealed: {:?}", reading.shows());
    }
    assert!(
        polls > 1,
        "the copy took the place of words still revealing"
    );
    reading.rest();
    assert!(
        fallback_notes(&reading).is_empty(),
        "a note under words the turn may still change"
    );
    reading.confirm_text("m");
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    let note = vec![("m:fallback".to_string(), "m:o1".to_string())];
    assert_eq!(fallback_notes(&reading), note);
    assert!(reading.grew_in_place(), "{:?}", reading.seen);

    let mut replayed = Reading::new();
    replayed.update(Update::Turns(saved));
    replayed.confirm_text("m");
    replayed.update(Update::Activity(Activity::Idle));
    replayed.rest();
    assert_eq!(fallback_notes(&replayed), note, "as saved");
}

/// A reply Pi streams under a `live_id` and renames when it stores it keeps
/// its row's key, and its note takes the same name: one note, under it.
#[test]
fn a_renamed_reply_has_one_fallback_note_under_the_name_it_streamed_under() {
    let words = "The western ridge is higher.";
    let mut reading = Reading::new();
    reading.watch(&notices("five-blocks")[..1]);
    reading.watch(&[numbered(
        2,
        json!([
            {"kind": "block", "messageID": "live-ridge", "order": 0, "blockKind": "text"},
            {"kind": "display", "messageID": "live-ridge", "order": 0, "partType": "text", "chunk": words}
        ]),
    )]);
    let streamed = ids(&reading);
    assert_eq!(streamed.last().map(String::as_str), Some("live-ridge:o0"));
    reading.watch(&[numbered(
        4,
        json!([{"kind": "rekey", "liveID": "live-ridge", "messageID": "m-ridge"}]),
    )]);
    assert_eq!(ids(&reading), streamed, "only the id changed");
    assert!(fallback_notes(&reading).is_empty());
    let copy = page(
        json!({"result": {"messages": [{"messageId": "m-ridge", "ordinal": 2, "role": "assistant",
            "modelFallback": fallback(), "parts": [
                {"type": "text", "order": 0, "partIndex": 0, "partKey": "0", "text": words}]}],
            "turnSaid": {"m-ridge": false},
            "liveIDs": [{"liveID": "live-ridge", "messageID": "m-ridge"}]}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    reading.update(Update::Page(copy));
    reading.watch(&[numbered(5, json!([{"kind": "display_end"}]))]);
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    assert_eq!(reading.shows(), [format!("words {words}")]);
    assert_eq!(
        fallback_notes(&reading),
        [(
            "live-ridge:fallback".to_string(),
            "live-ridge:o0".to_string()
        )]
    );
    let (_, origins) = reading.app.chats[&reading.agent].projected();
    assert_eq!(origins["live-ridge:fallback"], "m-ridge");
}

impl Reading {
    fn confirm_text(&mut self, id: &str) {
        let chat = self.app.data.transcripts.of(&self.key).unwrap();
        self.update(chat.speech_report_for_test(id, false));
        assert_eq!(
            self.app
                .data
                .transcripts
                .of(&self.key)
                .unwrap()
                .turn_said(id),
            Some(false)
        );
    }
}

/// Pi's recorded reply goes on from its words to a call, so it holds no
/// reply the person reads: marked as another model's, it shows exactly as
/// unmarked, with no note standing on its own.
#[test]
fn a_recorded_reply_whose_words_go_on_to_a_call_has_no_fallback_note() {
    let stream: Vec<_> = notices("pi").iter().flat_map(|n| one_by_one(n)).collect();
    assert_eq!(stream.len(), 7);
    let replay = |marked: bool| {
        let mut reading = Reading::on(&harness_of("pi"));
        reading.watch(&stream);
        assert_eq!(reading.shows(), ["words Ordered reply", "call running"]);
        let mut body: Value = serde_json::from_slice(&sample("pi-page.json")).unwrap();
        let reply = &mut body["result"]["messages"][1];
        assert_eq!(reply["role"], "assistant");
        assert_eq!(reply["parts"][2]["callId"], "call_ordered");
        // The recorded page still has the call running. Let it finish so
        // the comparison covers the final placement of the note as well.
        reply["parts"][2]["finishedAtMs"] = json!(1797168318900_u64);
        if marked {
            reply["modelFallback"] = fallback();
        }
        let saved = page(body.to_string().as_bytes()).unwrap();
        assert_eq!(saved.messages[1].model_fallback.is_some(), marked);
        reading.update(Update::Page(saved));
        reading.update(Update::Activity(Activity::Idle));
        reading.rest();
        (reading.shows(), ids(&reading), fallback_notes(&reading))
    };
    let (shows, ids, notes) = replay(true);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(shows.iter().any(|row| row == "call"), "{shows:?}");
    assert_eq!((shows, ids, notes), replay(false));
}
