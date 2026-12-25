use super::*;
use alfonso_core::wire::{
    asks, notices,
    residence::Activity,
    tool_display,
    transcript::{
        Announced, Before, BlockKind, Display, Frame, Message, Page, Readable, ReplyMethod, Update,
        page,
    },
};

const BASE: &str = r#"{"messages":[
    {"messageId":"question","ordinal":10,"role":"user","parts":[{"type":"text","text":"Is the build ready?"}]},
    {"messageId":"ask-call","ordinal":11,"role":"assistant","parts":[{"type":"tool","tool":"ask","callKey":"ck_ask_open","input":{"question":"Which build?"},"finishedAtMs":2},
        {"type":"tool","tool":"read","callKey":"ck_read","input":{"path":"build.log"},"finishedAtMs":3}]},
    {"messageId":"checking","ordinal":12,"role":"assistant","parts":[{"type":"text","text":"sent"}]},
    {"messageId":"more","ordinal":13,"role":"user","parts":[{"type":"text","text":"The newest one."}]},
    {"messageId":"work","ordinal":14,"role":"assistant","parts":[{"type":"tool","tool":"read","input":{"path":"version.txt"},"startedAtMs":4}]}
]}"#;

const SAY: &[u8] = include_bytes!("../fixtures/phone-reader-say-v3/01-newest-page.json");

fn read(result: &str) -> Page {
    page(format!(r#"{{"result":{result}}}"#).as_bytes()).unwrap()
}

fn reply(text: &str) -> Update {
    reply_to("stream", text)
}

/// The announcement of block `order` of message `id`, as `kind`, of
/// `call`'s `tool` for a call.
fn block(id: &str, order: u64, kind: BlockKind, call: Option<&str>, tool: Option<&str>) -> Frame {
    Frame::Block(Box::new(Announced {
        message_id: id.into(),
        order,
        kind,
        call_id: call.map(Into::into),
        tool: tool.map(Into::into),
    }))
}

/// More of the text block at order 0 of message `id`, announced again
/// with it: announcing a block again leaves it where it is.
fn reply_to(id: &str, text: &str) -> Update {
    words_with_method(id, text, ReplyMethod::Unknown)
}

fn words_with_method(id: &str, text: &str, reply_method: ReplyMethod) -> Update {
    Update::Display(Display::frames(vec![
        block(id, 0, BlockKind::Text, None, None),
        Frame::Text {
            message_id: id.into(),
            order: Some(0),
            reasoning: false,
            chunk: text.into(),
            rich_ui: None,
            reply_method,
        },
    ]))
}

fn stored_reply(text: &str) -> Message {
    let message = serde_json::json!({
        "messageId": "stream", "ordinal": 15, "role": "assistant",
        "parts": [{"type": "text", "text": text}]
    });
    read(&serde_json::json!({"messages": [message]}).to_string())
        .messages
        .remove(0)
}

struct Reading {
    app: App,
    agent: String,
    key: Key,
    now: Instant,
    waiting: HashSet<String>,
}

impl Reading {
    fn new(page: Page, now: Instant) -> Self {
        Self::on(page, now, "broca", "tail-test")
    }

    fn on(page: Page, now: Instant, runner: &str, session: &str) -> Self {
        chat::pane::Opens::all_at_once();
        let mut app = App::with_config(
            Options {
                sample: true,
                ..Options::default()
            },
            None,
            true,
        );
        let agent = app.model.agents[0].id.clone();
        let key: Key = (runner.into(), session.into());
        app.data.residences.rows.insert(agent.clone(), serde_json::from_value(serde_json::json!({
            "agentId":agent, "activity":"idle", "residence": {"harness":key.0,"session":key.1,"state":"active"}
        })).unwrap());
        app.show_alone(agent.clone());
        app.chats.remove(&agent);
        *app.opens_at = Level::Everything;
        let mut reading = Self {
            app,
            agent,
            key,
            now,
            waiting: HashSet::new(),
        };
        reading.update(Update::Page(page));
        reading.update(Update::Readable(Readable::Ready));
        reading.update(Update::Activity(Activity::Busy));
        assert_eq!(reading.app.shown_chats(crate::state::FIRST).len(), 1);
        reading
    }

    fn update(&mut self, update: Update) {
        self.app.data.transcripts.apply_test(&self.key, update);
        self.release_wakes();
    }

    fn release_wakes(&mut self) {
        let transcripts = &mut self.app.data.transcripts;
        while let Some(asked) = transcripts.begin_wakes(&self.key, self.now) {
            transcripts.apply_wakes(&self.key, &asked, Ok(Default::default()), self.now);
        }
    }

    fn poll(&mut self, whole: bool) -> (bool, usize) {
        chat::live::take_stored_visits();
        let shown = self.app.shown_chats(crate::state::FIRST);
        let (built, _) = self
            .app
            .fill_chats_at(&shown, &self.waiting, Some(self.now), whole);
        (built, chat::live::take_stored_visits())
    }

    fn chat(&self) -> &Chat {
        &self.app.chats[&self.agent]
    }
}

#[test]
fn declared_history_compatibility() {
    use crate::chat::{
        items::{Entry, Trailing},
        rows::What,
    };
    let rows = |r: &Reading| {
        let mut words = Vec::new();
        for row in r
            .app
            .chat_reader(crate::state::FIRST, 2, &r.agent)
            .unwrap()
            .drawn_rows()
        {
            let item = match &row.what {
                What::Item(item) => &**item,
                What::Entry(entry) => {
                    let Entry::Call(call) = &**entry else {
                        panic!("unexpected work")
                    };
                    assert!(!matches!(call.trailing, Some(Trailing::Running { .. })));
                    words.push("call".to_owned());
                    continue;
                }
                What::Now(_) | What::End => continue,
                other => panic!("unexpected content: {other:?}"),
            };
            match item {
                Item::Said(said) | Item::Reply(said) => {
                    words.push(format!("words {}", said.markdown))
                }
                Item::Commentary { text, .. } => words.push(format!("aside {text}")),
                Item::Arrivals(block) => {
                    let [row] = block.rows.as_slice() else {
                        panic!("expected one standalone notice")
                    };
                    assert!(matches!(
                        row.from,
                        crate::chat::items::Party::Mark(crate::chat::items::Mark::Notice, _)
                    ));
                    words.push(format!("notice {}", row.text));
                }
                Item::User(user) => words.push(format!("user {}", user.text)),
                Item::Line(_) => {}
                other => panic!("unexpected content: {other:?}"),
            }
        }
        words
    };
    for (n, runner) in [(1, "opencode2"), (3, "pi"), (5, "claude-code")] {
        for (offset, person) in [(0, false), (1, true), (1, false)] {
            let suffix = if offset == 0 { "" } else { "-history" };
            let base = format!(
                "{}/fixtures/phone-reader-ordered-declared-v2/0{}-{runner}{suffix}-page",
                env!("CARGO_MANIFEST_DIR"),
                n + offset
            );
            let mut read = page(&std::fs::read(format!("{base}.json")).unwrap()).unwrap();
            if person {
                assert_eq!(
                    read.messages[1].marks.sent_by.take().unwrap().module,
                    "conformance-owner"
                );
            }
            assert!(read.unreadable.is_empty());
            assert_eq!(read.messages.len(), if offset == 0 { 1 } else { 3 });
            let mut r = Reading::on(read, Instant::now(), runner, "alfonso:head");
            if offset == 1 {
                // These recordings cover order and sender, not delivery.
                // The watch confirms both turns without resending either.
                for at in [0, 2] {
                    let chat = r.app.data.transcripts.of(&r.key).unwrap();
                    r.update(chat.speech_report_for_test(&chat.messages[at].message_id, false));
                }
            }
            r.update(Update::Activity(Activity::Idle));
            r.poll(false);
            r.app.sync_chat_panes(crate::state::FIRST);
            let actual = rows(&r);
            if offset == 0 {
                assert_eq!(actual, ["aside Ordered reply", "call"]);
            } else {
                assert_eq!(
                    actual,
                    [
                        "words Reply from moved history.",
                        if person {
                            "user Write a new reply."
                        } else {
                            "notice Write a new reply."
                        },
                        "words Reply from the live turn."
                    ],
                    "{runner}, person: {person}"
                );
            }
        }
    }
}

struct Comparison {
    tail: Reading,
    whole: Reading,
}

/// A saved reply may be the first message on the page. Neither its input
/// nor its text names the recipient. The call record alone names both the
/// recipient and the message the conversation should open at.
#[test]
fn a_recorded_peer_reply_gains_its_avatar_and_target_without_the_incoming_message() {
    use crate::chat::items::Party;
    use alfonso_core::panes::opens::Opens;
    const RECIPIENT: &str = "agent_a1a1a1a1a1a1a1a1";
    let saved = page(include_bytes!(
        "../fixtures/phone-reader-peer-send-record-v3/01-page.json"
    ))
    .unwrap();
    assert_eq!(saved.messages.len(), 1);
    let reply = alfonso_core::wire::ask_calls::unaddressed_reply(&saved.messages[0].parts[0])
        .expect("the stored reply needs its recipient record")
        .to_owned();
    assert_eq!(reply, "ck_peer");
    let mut reading = Reading::new(saved, Instant::now());
    let peer = reading
        .app
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id != reading.agent)
        .unwrap();
    peer.id = RECIPIENT.into();
    let name = peer.name.clone();
    let card = |r: &Reading| {
        r.chat()
            .projected()
            .0
            .iter()
            .find_map(|item| match item {
                Item::Message(message) if message.text == "Thanks, that works." => {
                    Some(message.clone())
                }
                _ => None,
            })
            .expect("the sent reply remains visible")
    };
    reading.poll(false);
    let before = card(&reading);
    assert!(!matches!(
        before.to,
        Some(Party::Alfonso { id: Some(_), .. })
    ));
    let calls = &mut reading.app.data.ask_calls;
    let request = calls
        .request_with_replies(&reading.key, &[], &[&reply], reading.now)
        .unwrap();
    calls.begin(&request);
    let records = tool_display::records(include_bytes!(
        "../fixtures/phone-reader-peer-send-record-v3/05-records.json"
    ))
    .unwrap();
    assert!(calls.apply(&request, Ok(records), reading.now).is_none());
    *reading.app.data.asks_read += 1;
    reading.poll(false);
    let after = card(&reading);
    assert_eq!(after.id, before.id, "the same card gains the recipient");
    assert_eq!(
        after.to,
        Some(Party::Alfonso {
            name: name.clone(),
            id: Some(RECIPIENT.into())
        })
    );
    assert_eq!(
        after.reading.opens,
        Opens::Sent {
            to: name,
            message: Some("pm_2222222222222222".into())
        }
    );
}

impl Comparison {
    fn new(page: Page) -> Self {
        let now = Instant::now();
        Self {
            tail: Reading::new(page.clone(), now),
            whole: Reading::new(page, now),
        }
    }

    fn both(&mut self, action: impl Fn(&mut Reading)) {
        action(&mut self.tail);
        action(&mut self.whole);
    }

    #[track_caller]
    fn poll(&mut self, built: bool, visits: usize) {
        assert_eq!(
            self.tail.poll(false),
            (built, visits),
            "stored messages processed"
        );
        assert_eq!(self.whole.poll(true).0, built);
        assert_eq!(self.tail.chat().projected(), self.whole.chat().projected());
    }
}

#[test]
fn twenty_stream_steps_process_only_the_tail_and_match_a_whole_build() {
    let mut chats = Comparison::new(read(BASE));
    chats.poll(true, 5);
    let revealed = chats.tail.chat().reveal().1;
    for _ in 0..20 {
        chats.both(|reading| {
            reading.now += Duration::from_millis(160);
            reading.update(reply("The latest build is almost ready. "));
        });
        // Only the last stored assistant message, with a running call.
        chats.poll(true, 1);
    }
    assert!(chats.tail.chat().reveal().1 >= revealed + 19);
    chats.poll(false, 0);
}

#[test]
fn stored_messages_older_pages_notices_ask_answers_and_the_joined_view_rebuild_the_prefix() {
    let mut newest = read(BASE);
    newest.before = Some(Before::Ordinal(10));
    let mut chats = Comparison::new(newest);
    chats.poll(true, 5);
    // Replacing the newest message has the same length and the same cut.
    // Only the transcript's content revision says its stored input changed.
    chats.both(|reading| {
        let mut row = read(BASE).messages.remove(0);
        row.parts[0] = alfonso_core::wire::transcript::Part::Text("Which build is running?".into());
        reading.update(Update::Turns(vec![row]));
    });
    chats.poll(true, 5);
    chats.both(|reading| reading.update(Update::Turns(vec![stored_reply("Ready.")])));
    chats.poll(true, 6);

    chats.both(|reading| {
        let transcripts = &mut reading.app.data.transcripts;
        let asked = transcripts.older_request(&reading.key).unwrap();
        transcripts.begin_older(&reading.key);
        let older = read(r#"{"messages":[{"messageId":"older","ordinal":9,"role":"assistant","parts":[{"type":"text","text":"An older reply."}]}]}"#);
        transcripts.apply_older(&reading.key, &asked, Ok(Page { before: Some(Before::Ordinal(9)), ..older }));
        reading.release_wakes();
    });
    chats.poll(true, 7);

    chats.both(|reading| reading.app.data.transcripts.apply_notices(&reading.key, &["ck_read".into()], notices::decode(br#"{"result":{"calls":{"ck_read":[{"sender":"magic-context","text":"A notice for the earlier call."}]}}}"#)));
    chats.poll(true, 7);

    const ASK: &str = "ask_1111111111111111";
    chats.both(|reading| *reading.app.data.asks_read += 1);
    chats.poll(true, 7);
    chats.both(|reading| {
        let calls = &mut reading.app.data.ask_calls;
        let request = calls
            .request(&reading.key, &["ck_ask_open"], reading.now)
            .unwrap();
        calls.apply(
            &request,
            Ok(tool_display::records(include_bytes!(
                "../fixtures/phone-reader-simple-v1/13-ask-records.json"
            ))
            .unwrap()),
            reading.now,
        );
        reading.waiting.insert(ASK.into());
    });
    chats.poll(true, 7);
    assert!(
        chats
            .tail
            .chat()
            .projected()
            .0
            .iter()
            .any(|item| matches!(item, Item::Ask(card) if card.open == Some(true)))
    );
    chats.both(|reading| {
        reading.waiting.remove(ASK);
        let exchange: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../fixtures/ask-closed-v1/answered-option.json"
        ))
        .unwrap();
        let read = asks::closed(&serde_json::to_vec(&exchange["reply"]).unwrap());
        reading
            .app
            .data
            .ask_calls
            .apply_ending(ASK, read, reading.now);
    });
    chats.poll(true, 7);
    assert!(chats.tail.chat().projected().0.iter().any(|item| matches!(item, Item::Ask(card) if card.open == Some(false) && !card.answers.is_empty())));

    let older_say = || {
        let mut messages = page(SAY).unwrap().messages;
        for (at, message) in messages.iter_mut().enumerate() {
            message.ordinal = None;
            message.message_id = format!("simple-{at}");
        }
        Page {
            messages,
            ..page(SAY).unwrap()
        }
    };
    let simple_len = older_say().messages.len();
    chats.both(|reading| {
        let transcripts = &mut reading.app.data.transcripts;
        let asked = transcripts.simple_request(&reading.key).unwrap();
        transcripts.begin_simple(&reading.key);
        transcripts.apply_simple(&reading.key, &asked, Ok(older_say()));
        reading.release_wakes();
    });
    chats.poll(true, 7);
    chats.both(|reading| {
        reading
            .app
            .chats
            .get_mut(&reading.agent)
            .unwrap()
            .pick(Level::Conversation)
    });
    chats.poll(true, 7 + simple_len);
    chats.both(|reading| {
        reading
            .app
            .chats
            .get_mut(&reading.agent)
            .unwrap()
            .pick(Level::Activity)
    });
    chats.poll(true, 7);
}

#[test]
fn live_say_rebuilds_the_prefix_only_when_it_starts() {
    for method in [ReplyMethod::Text, ReplyMethod::Say, ReplyMethod::Unknown] {
        check_live_say(method);
    }
}

fn check_live_say(method: ReplyMethod) {
    let mut chats = Comparison::new(read(BASE));
    chats.both(|reading| {
        let chat = reading.app.data.transcripts.of(&reading.key).unwrap();
        reading.update(chat.speech_report_for_test("checking", false));
    });
    let as_answer = |reading: &Reading| {
        reading
            .chat()
            .projected()
            .0
            .iter()
            .any(|item| matches!(item, Item::Said(said) if said.markdown == "sent"))
    };
    chats.poll(true, 5);
    assert!(as_answer(&chats.tail));
    chats.both(|reading| reading.update(words_with_method("stream", "Writing ", method)));
    chats.poll(true, 1);
    // At 30 characters per second the first eight characters need more
    // than one clock step. A wake before the word is due builds nothing.
    chats.both(|reading| reading.now += Duration::from_millis(160));
    chats.poll(false, 0);
    chats.both(|reading| {
        let live = reading
            .app
            .data
            .transcripts
            .of(&reading.key)
            .unwrap()
            .live
            .as_ref()
            .unwrap();
        let wait = reading
            .chat()
            .reveal()
            .0
            .unwrap()
            .due_in(live)
            .expect("first word queued");
        reading.now += wait + Duration::from_millis(1);
    });
    chats.poll(true, 1);
    // A later say must not reclassify a text-mode passage. Plain words are
    // commentary in say mode. Without an explicit reply method they stay
    // commentary until the turn report identifies them as an answer.
    let check_words = |reading: &Reading| {
        let items = reading.chat().projected().0;
        let answer = items.iter().any(|item| {
            matches!(item,
            Item::Reply(said) | Item::Said(said) if said.markdown == "Writing")
        });
        let note = items.iter().any(|item| {
            matches!(item,
            Item::Commentary { text, .. } if text == "Writing")
        });
        assert_eq!(answer, method == ReplyMethod::Text, "{method:?}");
        assert_eq!(note, method != ReplyMethod::Text, "{method:?}");
    };
    check_words(&chats.tail);
    chats.both(|reading| {
        reading.update(Update::Display(Display::frames(vec![
            block(
                "stream",
                1,
                BlockKind::Message,
                Some("say-call"),
                Some("say"),
            ),
            Frame::Say {
                message_id: "stream".into(),
                order: Some(1),
                call_id: "say-call".into(),
                call_key: None,
                chunk: "The build is ready.".into(),
                rich_ui: None,
                reply_method: Default::default(),
            },
        ])))
    });
    chats.poll(true, 5);
    assert!(
        as_answer(&chats.tail),
        "a later say cannot change the confirmed earlier turn"
    );
    check_words(&chats.tail);
    chats.both(|reading| reading.update(words_with_method("stream", "some more. ", method)));
    chats.poll(true, 1);
    // What was streamed stays when its stream ends, so nothing before it is
    // built again.
    chats.both(|reading| reading.update(Update::Unwatched));
    chats.poll(true, 1);
    assert!(as_answer(&chats.tail));
    chats.poll(false, 0);
}

/// A reply streamed for an earlier stored message stands in that
/// message's place while a call its copy saved still runs there. That
/// moves the cut, where the part of the chat kept from the last build
/// ends, back to that message with no change to the stored content. It
/// stays there when the stream ends, as what was streamed does. Words alone
/// never keep an earlier message's place: its copy stands for them as soon as
/// they have shown.
#[test]
fn replacing_an_earlier_message_moves_the_cut_without_a_content_change() {
    use alfonso_core::wire::transcript::{LiveCall, Phase};
    let mut page = read(BASE);
    page.messages[2] = read(r#"{"messages":[{"messageId":"checking","ordinal":12,"role":"assistant","parts":[{"type":"tool","tool":"read","callId":"c9","order":0,"input":{"path":"build.log"},"startedAtMs":5}]}]}"#).messages.remove(0);
    let call = |phase: Phase, now: Instant| {
        Frame::Tool(Box::new(LiveCall {
            message_id: "checking".into(),
            order: Some(0),
            call_id: "c9".into(),
            tool: "read".into(),
            input: None,
            phase,
            started_at_ms: Some(5),
            finished_at_ms: None,
            output_bytes: None,
            is_error: false,
            unanswered: None,
            call_key: None,
            schema_pin: None,
            ran_ms: None,
            received: Some(now),
        }))
    };
    let mut chats = Comparison::new(page);
    chats.poll(true, 5);
    chats.both(|reading| {
        reading.update(Update::Display(Display::frames(vec![
            block("checking", 0, BlockKind::Tool, Some("c9"), Some("read")),
            call(Phase::Running, reading.now),
        ])))
    });
    chats.poll(true, 5);
    chats.both(|reading| {
        reading.now += Duration::from_millis(160);
        reading.update(Update::Display(Display::frames(vec![call(
            Phase::Answered,
            reading.now,
        )])));
    });
    chats.poll(true, 3);
    chats.both(|reading| reading.update(Update::Unwatched));
    chats.poll(true, 3);
}

/// The keys of the notes under replies another model wrote, as the chat
/// shows them, each with the key of the row above it.
fn fallback_notes(reading: &Reading) -> Vec<(String, String)> {
    let items = reading.chat().projected().0;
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

// A note under an earlier reply another model wrote is made with the part
// of the chat that is kept between makings: while a reply streams, only the
// newest message is made again, the chat matches one made whole each time,
// and at rest nothing is made again.
#[test]
fn a_fallback_note_in_the_kept_part_streams_like_a_whole_build() {
    let marked = r#"{"turnSaid":{"answer":false},"messages":[
        {"messageId":"question","ordinal":10,"role":"user","parts":[{"type":"text","text":"Which build?"}]},
        {"messageId":"answer","ordinal":11,"role":"assistant","parts":[{"type":"text","text":"The one from this morning."}],
         "modelFallback":{"requested":"claude-opus-5-5","answered":"claude-opus-4-8","by":"provider","category":"cyber","cause":"round"}},
        {"messageId":"more","ordinal":12,"role":"user","parts":[{"type":"text","text":"Is it ready?"}]},
        {"messageId":"work","ordinal":13,"role":"assistant","parts":[{"type":"tool","tool":"read","input":{"path":"version.txt"},"startedAtMs":4}]}
    ]}"#;
    let mut chats = Comparison::new(read(marked));
    chats.poll(true, 4);
    let note = vec![("answer:fallback".to_string(), "answer:0".to_string())];
    assert_eq!(fallback_notes(&chats.tail), note);
    for _ in 0..20 {
        chats.both(|reading| {
            reading.now += Duration::from_millis(160);
            reading.update(reply("The build is almost ready. "));
        });
        // Only the newest stored message, with its running call.
        chats.poll(true, 1);
        assert_eq!(fallback_notes(&chats.tail), note);
    }
    chats.poll(false, 0);
    chats.poll(false, 0);
    assert_eq!(fallback_notes(&chats.tail), note);
}

#[test]
fn changing_a_read_only_speaker_rebuilds_the_prefix() {
    let mut page = read(BASE);
    page.messages[2].parts = read(r#"{"messages":[{"messageId":"peer","role":"assistant","parts":[{"type":"tool","tool":"peer_send","input":{"agent":"Build","message":"Check it"}}]}]}"#).messages.remove(0).parts;
    let mut reading = Reading::new(page, Instant::now());
    for speaker in ["First label", "Renamed step"] {
        let subject = Subject::Step {
            key: "step-chat".into(),
            agent: reading.agent.clone(),
            label: speaker.into(),
        };
        chat::live::take_stored_visits();
        assert!(
            reading
                .app
                .fill_chats_at(
                    &[(subject, reading.key.clone())],
                    &reading.waiting,
                    Some(reading.now),
                    false
                )
                .0
        );
        assert_eq!(chat::live::take_stored_visits(), 5);
        let items = reading.app.chats["step-chat"].projected().0;
        assert!(items.iter().any(|item| matches!(item, Item::Message(message)
            if matches!(&message.from, chat::items::Party::Alfonso { name, .. } if name == speaker))));
    }
}

#[test]
fn streamed_reply_matches_a_whole_build_at_every_poll_of_the_handover() {
    let mut chats = Comparison::new(read(BASE));
    let copy_shown = |reading: &Reading| {
        reading
            .chat()
            .projected()
            .0
            .iter()
            .any(|item| item.id() == "stream:o0")
    };
    let text = "The build is finally ready to ship. ";
    chats.poll(true, 5);
    chats.both(|reading| reading.update(reply(text)));
    chats.poll(true, 1);
    chats.both(|reading| reading.now += Duration::from_millis(90));
    chats.poll(true, 1);
    assert!(copy_shown(&chats.tail));

    chats.both(|reading| {
        reading.update(Update::Display(Display::frames(vec![Frame::End])));
        reading.update(Update::Turns(vec![stored_reply(text)]));
        let chat = reading.app.data.transcripts.of(&reading.key).unwrap();
        reading.update(chat.speech_report_for_test("stream", false));
    });
    chats.poll(true, 6);
    assert!(
        copy_shown(&chats.tail),
        "the stored copy jumped ahead of the reveal"
    );
    chats.both(|reading| reading.now += Duration::from_millis(160));
    chats.poll(true, 1);
    assert!(
        !copy_shown(&chats.tail),
        "the stored copy did not take over"
    );
    assert!(chats.tail.chat().projected().0.iter().any(|item| {
        matches!(item, Item::Said(said) | Item::Reply(said) if said.markdown == text.trim())
    }));
    chats.poll(false, 0);
}

#[test]
fn a_call_still_being_written_names_its_file_before_its_input_ends() {
    use alfonso_core::wire::transcript::{LiveCall, Phase};
    let mut reading = Reading::new(read(BASE), Instant::now());
    reading.poll(false);
    reading.update(Update::Display(Display::frames(vec![
        block("stream", 0, BlockKind::Tool, Some("c1"), Some("read")),
        Frame::Tool(Box::new(LiveCall {
            message_id: "stream".into(),
            order: Some(0),
            call_id: "c1".into(),
            tool: "read".into(),
            input: Some(r#"{"filePath":"/repo/src/main.rs","offs"#.into()),
            phase: Phase::Running,
            started_at_ms: None,
            finished_at_ms: None,
            output_bytes: None,
            is_error: false,
            unanswered: None,
            call_key: None,
            schema_pin: None,
            ran_ms: None,
            received: Some(reading.now),
        })),
    ])));
    reading.poll(false);
    let titles: Vec<String> = reading
        .chat()
        .projected()
        .0
        .iter()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| match entry {
            chat::items::Entry::Call(call) if call.id == chat::call_row::id("stream", "c1") => {
                Some(call.title.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        ["main.rs"],
        "the streamed call names the file it reads"
    );
}

#[test]
fn a_command_still_being_written_says_so_until_its_description_comes() {
    use alfonso_core::wire::transcript::{LiveCall, Phase};
    let doing = |input: &str| {
        let mut reading = Reading::new(read(BASE), Instant::now());
        reading.poll(false);
        reading.update(Update::Display(Display::frames(vec![
            block("stream", 0, BlockKind::Tool, Some("c1"), Some("bash")),
            Frame::Tool(Box::new(LiveCall {
                message_id: "stream".into(),
                order: Some(0),
                call_id: "c1".into(),
                tool: "bash".into(),
                input: Some(input.into()),
                phase: Phase::Running,
                started_at_ms: None,
                finished_at_ms: None,
                output_bytes: None,
                is_error: false,
                unanswered: None,
                call_key: None,
                schema_pin: None,
                ran_ms: None,
                received: Some(reading.now),
            })),
        ])));
        reading.poll(false);
        reading
            .chat()
            .projected()
            .0
            .iter()
            .filter_map(|item| match item {
                Item::Work { entries, .. } => Some(entries),
                _ => None,
            })
            .flatten()
            .find_map(|entry| match entry {
                chat::items::Entry::Call(call) if call.id == chat::call_row::id("stream", "c1") => {
                    call.doing.as_ref().map(|doing| doing.words.clone())
                }
                _ => None,
            })
    };
    assert_eq!(
        doing(r#"{"command":"cargo te"#).as_deref(),
        Some("Writing a command\u{2026}"),
        "a command half written says it is being written"
    );
    assert_eq!(
        doing(r#"{"command":"cargo test","description":"Run the te"#).as_deref(),
        Some("Run the te"),
        "the description shows as soon as it starts"
    );
    assert_eq!(
        doing(r#"{"command":"cargo test"}"#).as_deref(),
        Some("cargo test"),
        "a whole command with no description shows the command"
    );
}

#[test]
fn a_chat_not_on_screen_is_not_projected() {
    let mut reading = Reading::new(read(BASE), Instant::now());
    assert_eq!(reading.poll(false), (true, 5));
    let mark = reading.chat().made_from();
    reading
        .app
        .show_pane_alone(reading.agent.clone(), views::Component::Alfonso);
    assert!(reading.app.shown_chats(crate::state::FIRST).is_empty());
    reading.update(reply("This arrived while the chat was hidden. "));
    assert_eq!(reading.poll(false), (false, 0));
    assert_eq!(reading.chat().made_from(), mark);
    reading.app.show_alone(reading.agent.clone());
    assert_eq!(reading.poll(false), (true, 1));
}

#[test]
#[ignore = "prints a timing comparison; run in release mode"]
fn measure_chat_tail_over_two_hundred_stream_steps() {
    let recorded = page(SAY).unwrap();
    let messages: Vec<_> = recorded
        .messages
        .iter()
        .cycle()
        .take(2_000)
        .enumerate()
        .map(|(at, row)| Message {
            message_id: format!("saved-{at}"),
            ordinal: Some(at as u64),
            ..row.clone()
        })
        .collect();
    const STEPS: u32 = 200;
    let measure = |whole| {
        let mut reading = Reading::new(
            Page {
                messages: messages.clone(),
                ..recorded.clone()
            },
            Instant::now(),
        );
        let shown = reading.app.shown_chats(crate::state::FIRST);
        reading
            .app
            .fill_chats_at(&shown, &reading.waiting, Some(reading.now), whole);
        let mut total = Duration::ZERO;
        for _ in 0..STEPS {
            reading.now += Duration::from_millis(160);
            reading.update(reply(
                "The latest build is ready to ship. Here are the changes. ",
            ));
            let start = Instant::now();
            std::hint::black_box(reading.app.fill_chats_at(
                &shown,
                &reading.waiting,
                Some(reading.now),
                whole,
            ));
            total += start.elapsed();
        }
        total / STEPS
    };
    let whole = measure(true);
    let tail = measure(false);
    println!(
        "{} stored messages ({}/page), {STEPS} polls: whole {:.2} µs/step; tail {:.2} µs/step",
        messages.len(),
        recorded.messages.len(),
        whole.as_secs_f64() * 1e6,
        tail.as_secs_f64() * 1e6
    );
}
