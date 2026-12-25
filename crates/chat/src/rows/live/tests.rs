//! Stored chats and replies being written, as the items they make.

use super::checked::{assert_splits, items, text_reply, writing};
use super::*;
use crate::transcript::page;

/// A call block at `order`, holding `call`, the display stream's latest
/// word on how its call runs.
fn call_block(order: u64, call: LiveCall) -> Block {
    let mut block = Block::passage(order, BlockKind::Tool, "");
    block.call_id = Some(call.call_id.clone());
    block.tool = Some(call.tool.clone());
    block.call = Some(call);
    block
}

/// A record a module other than the shell one wrote is that module's
/// notice, not a command that "Ended".
#[test]
fn a_record_that_is_not_about_a_command_is_its_modules_notice() {
    let record = |sender: &str, view: &str, data: Value| NoticeRecord {
        sender: sender.into(),
        view: view.into(),
        key: None,
        data,
    };
    let delivered: Arc<str> = Arc::from("The module finished.\n\nIts second paragraph.");
    let notice = Builder::recorded(
        &record(
            "example-notifier",
            "nv1:example-notifier:field:1",
            serde_json::json!({ "text": "The shorter module record." }),
        ),
        None,
        Some(&delivered),
        "00:00".into(),
        "n".into(),
    );
    assert!(matches!(notice.from, Party::Mark(Mark::Notice, None)));
    assert_eq!(
        notice.subject.as_deref(),
        Some(sender("example-notifier").as_str())
    );
    assert_eq!(notice.text, "The module finished.");
    assert!(notice.ended.is_none());

    let command = Builder::recorded(
        &record(
            "aft",
            "nv1:aft:bash_finished:1",
            serde_json::json!({
                "kind": "finished", "status": "failed", "task_id": "bash-marker",
                "command": "check-markers --ridge west", "exit_code": 1,
                "description": "Check the ridge markers", "duration_ms": 180000,
            }),
        ),
        None,
        None,
        "00:00".into(),
        "c".into(),
    );
    assert!(matches!(command.from, Party::Mark(Mark::Command, None)));
    assert_eq!(command.subject.as_deref(), Some("Ended"));
    assert!(command.text.starts_with("Check the ridge markers"));
    assert!(command.ended.is_some());
}

#[test]
fn every_cut_matches_the_whole_build_on_recorded_chats() {
    let fixtures: &[&[u8]] = &[
        include_bytes!("../../../../../fixtures/phone-reader-say-v3/01-newest-page.json"),
        include_bytes!(
            "../../../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
        ),
        include_bytes!("../../../../../fixtures/phone-reader-say-diff-v1/01-newest-page.json"),
        include_bytes!("../../../../../fixtures/phone-reader-say-diff-v2/01-newest-page.json"),
        include_bytes!("../../../../../fixtures/phone-reader-send-held-v1/06-page-taken.json"),
        include_bytes!("../../../../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json"),
        include_bytes!("../../../../../fixtures/phone-reader-runner-entry-v1/01-newest-page.json"),
        include_bytes!("../../../../../fixtures/phone-reader-host-frames-v2/01-newest-page.json"),
        include_bytes!(
            "../../../../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json"
        ),
    ];
    for bytes in fixtures {
        let page = page(bytes).unwrap();
        let marked = page.messages.iter().any(|m| m.model_fallback.is_some());
        let items = with(&page.messages, &[], false);
        // Only a chat with replies another model wrote has their notes.
        assert_eq!(!fallback_notes(&items).is_empty(), marked);
    }
    with(&recorded_failures(), &[], false);

    use crate::{
        notices,
        transcript::{Readable, Transcripts, Update},
        wake,
    };
    let key = ("opencode2".into(), "ses_aft_notice_samples".into());
    let now = std::time::Instant::now();
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    chats.apply_test(
        &key,
        Update::Page(
            page(include_bytes!(
                "../../../../../fixtures/phone-reader-wake-notice-record-v2/01-page.json"
            ))
            .unwrap(),
        ),
    );
    let asked = chats.begin_wakes(&key, now).unwrap();
    chats.apply_wakes(
        &key,
        &asked,
        wake::decode_records(include_bytes!(
            "../../../../../fixtures/phone-reader-wake-notice-record-v2/02-wake-records.json"
        ))
        .map_err(wake::ReadError::Failed),
        now,
    );
    chats.apply_notices(
        &key,
        &["ck_one".into()],
        notices::decode(include_bytes!(
            "../../../../../fixtures/phone-reader-wake-notice-record-v2/04-notices-riding.json"
        )),
    );
    let transcript = chats.of(&key).unwrap();
    assert_splits(
        &Held {
            zone: crate::clock::Zone::Utc,
            now: 0,
            messages: &transcript.messages,
            wakes: &transcript.wakes,
            notice_records: &transcript.notice_records,
            rode: &transcript.notices,
            writing: &[],
            standing: &|_, _| (Standing::Checking, None),
            recipient: &|_, _| None,
            live: false,
        },
        "Fonso",
        &|_| None,
    );
}

#[test]
fn finishing_two_different_replies_leaves_the_kept_prefix_unchanged() {
    let stored = messages(TURN);
    let held = Held {
        zone: crate::clock::Zone::Utc,
        now: 0,
        messages: &stored,
        wakes: &HashMap::new(),
        notice_records: &HashMap::new(),
        rode: &HashMap::new(),
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    fn for_chat<'a>(held: &'a Held<'a>, identity: &'a Identity<'a>) -> Projection<'a> {
        Projection {
            held,
            simple: &[],
            identity,
            name_of: &|_| None,
            ask_cards: true,
            chat: None,
            marks: None,
            says: false,
            newest: None,
        }
    }
    let cut = stored.len();
    let identity = Identity::alfonso("Alma");
    let mut prefix = for_chat(&held, &identity).prefix(cut);
    let before = prefix.clone();
    let replies = [
        text_reply("next", "A reply", false),
        Live::of_blocks(
            "next",
            vec![Block::passage(0, BlockKind::Reasoning, "Still thinking")],
            false,
        ),
    ];
    let writing = replies
        .each_ref()
        .map(|reply| [super::tests::writing(reply, None, None)]);
    let mut outputs = Vec::new();
    for writing in &writing {
        let held = Held { writing, ..held };
        outputs.push(for_chat(&held, &identity).finish(&mut prefix, cut));
        assert_eq!(prefix, before, "finishing must not touch the kept prefix");
    }
    assert_ne!(outputs[0], outputs[1]);
}

fn messages(json: &str) -> Vec<Message> {
    page(json.as_bytes()).expect("the page reads").messages
}

// An answer, then a notice the host handed to the turn that was still
// open (`deliveredAs: steer`), then more work and a second answer.
const ANSWER_THEN_ARRIVAL: &str = r#"{"result": {"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user", "createdAtMs": 1000,
         "parts": [{"type": "text", "text": "Which build?"}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "createdAtMs": 2000, "parts": [
            {"type": "text", "text": "**Build 12.** It is installed."}]},
        {"messageId": "m3", "ordinal": 3, "role": "user", "createdAtMs": 3000,
         "notice": {"deliveredAs": "steer", "sender": "prefrontal"},
         "parts": [{"type": "text", "text": "Inbox: 1 notice"}]},
        {"messageId": "m4", "ordinal": 4, "role": "assistant", "createdAtMs": 4000, "parts": [
            {"type": "tool", "tool": "read", "input": {"path": "/tmp/app.log"},
             "startedAtMs": 4000, "finishedAtMs": 4012, "status": "completed"},
            {"type": "text", "text": "Answered the worker."}]}
    ]}}"#;

// A whole answer was once drawn as a grey aside with its Markdown marks
// showing: a worker's question had arrived as the answer ended, and the
// host handed it to the same turn.
#[test]
fn an_answer_stays_an_answer_when_something_arrives_right_after_it() {
    let stored = messages(ANSWER_THEN_ARRIVAL);
    let excerpt = r#"WREN → FINCH got `{"state":"ready"}`. Which keys?"#;
    let record = WakeRecord {
        items: vec![WakeItem {
            refs: WakeRefs::PeerMessage { id: "pm_1".into() },
            from: None,
            to: None,
            at: 3000,
            excerpt: excerpt.into(),
        }],
        omitted_items: None,
        notice_record: None,
    };
    let wakes = HashMap::from([("m3".to_string(), Some(record))]);
    let (records, rode) = (HashMap::new(), HashMap::new());
    let held = Held {
        zone: crate::clock::Zone::Utc,
        now: 0,
        messages: &stored,
        wakes: &wakes,
        notice_records: &records,
        rode: &rode,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    let items = items(&held, "Alma", &|_| None);
    assert_eq!(
        kinds(&items),
        ["user", "said", "arrivals", "work", "said"],
        "the first answer is not words to nobody"
    );
    let Item::Arrivals(arrivals) = &items[2] else {
        panic!()
    };
    assert_eq!(arrivals.rows.len(), 1);
    assert_eq!(arrivals.rows[0].text, excerpt);
    assert_eq!(
        arrivals.delivery,
        Some(Delivery::Arrived("00:00".into())),
        "it woke nothing"
    );
}

fn of(messages: &[Message], live: bool) -> Vec<Item> {
    with(messages, &[], live)
}

fn with(messages: &[Message], writing: &[Writing], live: bool) -> Vec<Item> {
    let none = HashMap::new();
    let (records, rode) = (HashMap::new(), HashMap::new());
    let held = Held {
        zone: crate::clock::Zone::Utc,
        now: 0,
        messages,
        wakes: &none,
        notice_records: &records,
        rode: &rode,
        writing,
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live,
    };
    items(&held, "Alma", &|_| None)
}

#[test]
fn a_recorded_final_text_before_thinking_is_an_answer_on_both_page_formats() {
    use crate::chat_levels::Level;
    use crate::rows::{What, rows};
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-chat-arrival-v1");
    for suffix in ["page", "page-ordered"] {
        let file = std::fs::read_to_string(folder.join(format!("final-text-first-{suffix}.json")))
            .unwrap();
        let stored = messages(&file);
        assert_eq!(stored.len(), 2);
        for live in [true, false] {
            let items = of(&stored, live);
            for level in Level::ALL {
                let visible = rows(&items, &level.view(), &HashMap::new(), live);
                let mut lines = Vec::new();
                for row in &visible {
                    match &row.what {
                        What::Item(Item::Said(said) | Item::Reply(said)) => {
                            lines.push(said.markdown.as_str())
                        }
                        What::Stretch { open: true, .. } => lines.push("open work"),
                        What::Block(entries) => {
                            for e in entries {
                                let Entry::Reasoning(r) = e else {
                                    panic!("unexpected work")
                                };
                                lines.push(r.text.as_str());
                            }
                        }
                        What::Item(Item::User(_) | Item::Line(_)) | What::End | What::Now(_) => {}
                        _ => panic!("unexpected row on {suffix} at {level:?}"),
                    }
                }
                let mut expected = vec!["Answer text."];
                if level == Level::Work {
                    expected.push("open work");
                }
                if matches!(level, Level::Work | Level::Everything) {
                    expected.push("Consider the task.");
                }
                assert_eq!(lines, expected, "{suffix} {level:?}, live={live}");
            }
        }
    }
}

#[test]
fn thinking_after_the_answer_does_not_make_it_an_aside_but_a_call_does() {
    use crate::chat_levels::Level;
    use crate::rows::{What, rows};
    for calls in [true, false] {
        let mut parts = vec![
            serde_json::json!({"type":"text", "text":"It worked.", "order":0}),
            serde_json::json!({"type":"reasoning", "text":"Checking.", "order":1}),
        ];
        if calls {
            parts.push(serde_json::json!({"type":"tool","order":2,"tool":"read","callId":"lookup","input":{},"finishedAtMs":1000}));
        }
        let stored=messages(&serde_json::json!({"result":{"messages":[{"messageId":"m", "role":"assistant", "ordinal":1, "parts":parts}]}}).to_string());
        let items = of(&stored, false);
        let drawn = rows(&items, &Level::Conversation.view(), &HashMap::new(), false);
        let answers: Vec<_> = drawn
            .iter()
            .filter_map(|row| match &row.what {
                What::Item(Item::Said(said) | Item::Reply(said)) => Some(said.markdown.as_str()),
                _ => None,
            })
            .collect();
        if calls {
            assert!(matches!(items.first(), Some(Item::Commentary { .. })));
            assert!(answers.is_empty());
        } else {
            assert_eq!(answers, ["It worked."]);
        }
    }
}

fn kinds(items: &[Item]) -> Vec<&'static str> {
    items
        .iter()
        .map(|item| match item {
            Item::User(_) => "user",
            Item::Said(_) => "said",
            Item::Reply(_) => "reply",
            Item::Commentary { .. } => "commentary",
            Item::Work { .. } => "work",
            Item::Arrivals(_) => "arrivals",
            Item::Message(_) => "message",
            Item::Ask(_) => "ask",
            Item::AskReply(_) => "ask reply",
            Item::Changes(_) => "changes",
            Item::Media { .. } => "media",
            Item::Line(_) => "line",
            Item::Prompt(_) => "prompt",
            Item::HandOff { .. } => "hand-off",
            Item::Caption { .. } => "caption",
        })
        .collect()
}

const TURN: &str = r#"{"result": {"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user", "createdAtMs": 1000,
         "parts": [{"type": "text", "text": "> The build is installed.\nWhich build?"}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "createdAtMs": 2000, "parts": [
            {"type": "reasoning", "text": "The newest one."},
            {"type": "text", "text": "Reading the log now."},
            {"type": "tool", "tool": "read", "input": {"path": "/tmp/app.log"},
             "startedAtMs": 2000, "finishedAtMs": 2012, "status": "completed"},
            {"type": "tool", "tool": "peer_send", "input": {"agent": "Milo", "message": "Alma \u2192 Milo: **which** build ran?"},
             "startedAtMs": 2100, "finishedAtMs": 2110, "status": "completed"},
            {"type": "tool", "tool": "bash", "input": {"command": "false"},
             "startedAtMs": 2200, "finishedAtMs": 2300, "isError": true},
            {"type": "text", "text": "Build 12."}]}
    ]}}"#;

// One turn of an Alfonso with no `say` tool: the words it goes on
// working after are to nobody, and the words that end its turn are its
// answer.
#[test]
fn a_turn_is_the_persons_words_work_and_the_answer() {
    let items = of(&messages(TURN), false);
    assert_eq!(
        kinds(&items),
        [
            "user",
            "work",
            "commentary",
            "work",
            "message",
            "work",
            "said"
        ]
    );
    let Item::User(user) = &items[0] else {
        panic!()
    };
    assert_eq!(user.quote.as_deref(), Some("The build is installed."));
    assert_eq!(user.text, "Which build?");
    let Item::Work { entries, .. } = &items[3] else {
        panic!()
    };
    let Entry::Call(read) = &entries[0] else {
        panic!()
    };
    assert_eq!(
        (read.title.as_str(), read.took.as_str()),
        ("app.log", "12 ms")
    );
    let Item::Message(sent) = &items[4] else {
        panic!()
    };
    assert_eq!(sent.text, "Alma → Milo: **which** build ran?");
    // The page holds no reply for the call, so the card names only whom
    // the message went to.
    assert_eq!(
        sent.reading.opens,
        opens::Opens::Sent {
            to: "Milo".into(),
            message: None
        }
    );
    assert_eq!(
        sent.to,
        Some(Party::Alfonso {
            name: "Milo".into(),
            id: None
        })
    );
    let Item::Work { entries, .. } = &items[5] else {
        panic!()
    };
    let Entry::Call(failed) = &entries[0] else {
        panic!()
    };
    assert!(failed.failed);
    assert_eq!(
        failed.trailing,
        Some(Trailing::Text(Note::new("Failed", Tone::Danger)))
    );
}

// A sent message's card opens the conversation at the message when the
// page holds the send's reply, which names its id. A send that was
// refused reached nobody, so its card opens only its own words.
#[test]
fn a_sent_message_knows_its_id_from_the_reply_and_a_refused_one_opens_its_words() {
    let page = r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "assistant", "createdAtMs": 2000, "parts": [
                {"type": "tool", "tool": "peer_send", "input": {"agent": "Milo", "message": "Which build ran?"},
                 "content": "queued pmid=pm_0123456789abcdef", "status": "completed"},
                {"type": "tool", "tool": "peer_send", "input": {"agent": "Milo", "message": "And when?"},
                 "content": "no Fonso has that name", "isError": true},
                {"type": "text", "text": "Asked."}]}
        ]}}"#;
    let items = of(&messages(page), false);
    let sent: Vec<&Arrival> = items
        .iter()
        .filter_map(|item| match item {
            Item::Message(sent) => Some(sent),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0].reading.opens,
        opens::Opens::Sent {
            to: "Milo".into(),
            message: Some("pm_0123456789abcdef".into())
        }
    );
    assert_eq!(sent[1].reading.opens, opens::Opens::Words);
}

// While the Alfonso works, the text its chat ends on is a reply still
// being written, and a call with no end in its newest message runs.
#[test]
fn what_the_chat_ends_on_while_the_alfonso_works_is_still_going() {
    let page = r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [
                {"type": "tool", "tool": "bash", "input": {"command": "sleep 60", "description": "Wait a minute"}, "startedAtMs": 5000}]}
        ]}}"#;
    let running = of(&messages(page), true);
    let Item::Work { entries, .. } = &running[0] else {
        panic!()
    };
    let Entry::Call(call) = &entries[0] else {
        panic!()
    };
    assert_eq!(call.trailing, Some(Trailing::Running { elapsed: None }));
    assert_eq!(
        call.doing.as_ref().map(|doing| doing.words.as_str()),
        Some("Wait a minute")
    );
    // The same call in a chat whose Alfonso doesn't work never ended,
    // and doesn't run.
    let stopped = of(&messages(page), false);
    let Item::Work { entries, .. } = &stopped[0] else {
        panic!()
    };
    let Entry::Call(call) = &entries[0] else {
        panic!()
    };
    assert_eq!(call.trailing, None);

    let writing = r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [{"type": "text", "text": "The first thing is"}]}
        ]}}"#;
    assert_eq!(kinds(&of(&messages(writing), true)), ["reply"]);
    assert_eq!(kinds(&of(&messages(writing), false)), ["said"]);
}

// The display stream is ahead of the chat's messages. A reply it holds
// shows in the place of its stored message, so its words show once; one
// the chat holds nothing of follows the messages. The stored copy stands
// for the reply, and its calls run for as long as the stream says.
#[test]
fn a_reply_being_written_stands_in_the_chat() {
    let stored = messages(
        r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user", "parts": [{"type": "text", "text": "Which build?"}]},
            {"messageId": "m2", "ordinal": 2, "role": "assistant", "parts": [
                {"type": "reasoning", "text": "The newest one.", "order": 0},
                {"type": "text", "text": "Reading the log first.", "order": 1},
                {"type": "tool", "tool": "read", "callId": "c1", "input": {"path": "/tmp/app.log"}, "order": 2}
            ]}
        ]}}"#,
    );
    let call = LiveCall {
        message_id: "m2".into(),
        order: Some(2),
        call_id: "c1".into(),
        tool: "read".into(),
        input: Some(r#"{"path": "/tmp/app.log"}"#.into()),
        phase: Phase::Running,
        started_at_ms: Some(5_000),
        finished_at_ms: None,
        output_bytes: None,
        is_error: false,
        unanswered: None,
        call_key: None,
        schema_pin: None,
        ran_ms: None,
        received: None,
    };
    let reply = Live::of_blocks(
        "m2",
        vec![
            Block::passage(0, BlockKind::Reasoning, "The newest one."),
            Block::passage(1, BlockKind::Text, "Reading the log now."),
            call_block(2, call),
        ],
        false,
    );
    let in_place = [writing(&reply, Some(&stored[1]), None)];
    let items = with(&stored, &in_place, true);
    // The words came before the call, so the Alfonso went on working
    // after them: they are to nobody.
    assert_eq!(kinds(&items), ["user", "work", "commentary", "work"]);
    let Item::Commentary { text, .. } = &items[2] else {
        panic!()
    };
    assert_eq!(
        text, "Reading the log first.",
        "the copy's words, which stand for the stream's"
    );
    let Item::Work { entries, .. } = &items[3] else {
        panic!()
    };
    let Entry::Call(read) = &entries[0] else {
        panic!()
    };
    assert_eq!(read.title, "app.log");
    assert_eq!(read.trailing, Some(Trailing::Running { elapsed: None }));

    // With no stored message of its own, it follows the messages, and
    // words with no call after them are a reply still being written.
    let answered = messages(
        r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user", "parts": [{"type": "text", "text": "Which build?"}]},
            {"messageId": "m2", "ordinal": 2, "role": "assistant", "parts": [{"type": "text", "text": "Reading", "order": 1}]}
        ]}}"#,
    );
    let alone = text_reply("m3", "Build 12", false);
    let after = [writing(&alone, None, None)];
    let items = with(&answered, &after, true);
    assert_eq!(kinds(&items), ["user", "said", "reply"]);
    let Item::Reply(reply) = &items[2] else {
        panic!()
    };
    assert_eq!(reply.markdown, "Build 12");
}

// The reply being written shows as far as its pacing has come, and a
// call shows once the words written before it have, as if it waited in
// one line with them.
#[test]
fn a_reply_being_written_shows_as_far_as_its_pacing_has_come() {
    let stored = messages(
        r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user", "parts": [{"type": "text", "text": "Which build?"}]}
        ]}}"#,
    );
    let words = "Reading the log now.";
    let call = LiveCall {
        message_id: "m2".into(),
        order: Some(1),
        call_id: "c1".into(),
        tool: "read".into(),
        input: Some(r#"{"path": "/tmp/app.log"}"#.into()),
        phase: Phase::Running,
        started_at_ms: Some(5_000),
        finished_at_ms: None,
        output_bytes: None,
        is_error: false,
        unanswered: None,
        call_key: None,
        schema_pin: None,
        ran_ms: None,
        received: None,
    };
    // The first two words had come when the window began to show the
    // reply, so they show; the rest wait for the clock.
    let mut text = Block::passage(0, BlockKind::Text, words);
    text.before_watch = "Reading the ".len();
    let reply = Live::of_blocks("m2", vec![text, call_block(1, call)], false);
    let part = Reveal::caught_up(&reply, false, None);
    let paced = [writing(&reply, None, Some(&part))];
    let items = with(&stored, &paced, true);
    assert_eq!(kinds(&items), ["user", "reply"], "the call waits");
    let Item::Reply(said) = &items[1] else {
        panic!()
    };
    assert_eq!(said.markdown, "Reading the");

    // With every word shown, the call shows after them.
    let whole = Reveal::caught_up(&reply, true, None);
    let paced = [writing(&reply, None, Some(&whole))];
    let items = with(&stored, &paced, true);
    assert_eq!(kinds(&items), ["user", "commentary", "work"]);

    // The pacing of another reply says nothing of this one, which then
    // shows whole.
    let other = Reveal::caught_up(&text_reply("m9", "", false), true, None);
    let paced = [writing(&reply, None, Some(&other))];
    let items = with(&stored, &paced, true);
    assert_eq!(kinds(&items), ["user", "commentary", "work"]);
}

// A runner can show a call before its input. A card that the input
// decides waits for it, drawing nothing meanwhile: an `ask` dismissal
// never shows as a question for a moment, a message never shows with
// nobody to send it to, and neither shows first as a row of work.
#[test]
fn a_card_waits_for_the_input_that_decides_it() {
    let stored = |parts: &str| {
        messages(&format!(
            r#"{{"result": {{"messages": [
                {{"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [{parts}]}}
            ]}}}}"#
        ))
    };
    // Running, with no input yet: nothing at all.
    for tool in ["ask", "peer_send"] {
        let running = stored(&format!(
            r#"{{"type": "tool", "tool": "{tool}", "callKey": "k1", "startedAtMs": 1}}"#
        ));
        assert!(
            kinds(&of(&running, true)).is_empty(),
            "{tool} drew something before its input"
        );
        // Ended with no readable input: the call's row, as a fallback.
        let ended = stored(&format!(
            r#"{{"type": "tool", "tool": "{tool}", "callKey": "k1", "startedAtMs": 1, "finishedAtMs": 2}}"#
        ));
        assert_eq!(kinds(&of(&ended, true)), ["work"], "{tool} with no input");
    }
    // Once the input is held, the same calls are cards or rows by it.
    let asked = stored(
        r#"{"type": "tool", "tool": "ask", "callKey": "k1", "input": {"question": "Ship it?"}, "startedAtMs": 1}"#,
    );
    assert_eq!(kinds(&of(&asked, true)), ["ask"]);
    let dismissed = stored(
        r#"{"type": "tool", "tool": "ask", "callKey": "k1", "input": {"action": "dismiss", "id": "ask_1"}, "startedAtMs": 1, "finishedAtMs": 2}"#,
    );
    assert_eq!(kinds(&of(&dismissed, true)), ["work"]);
    let sent = stored(
        r#"{"type": "tool", "tool": "peer_send", "input": {"agent": "Milo", "message": "Which build?"}, "startedAtMs": 1}"#,
    );
    assert_eq!(kinds(&of(&sent, true)), ["message"]);
    // A message with no `agent` names its recipient from its agent id
    // (the window's name for it, else the id), and a message to a
    // session outside the registry names no Alfonso.
    let to = |input: &str| {
        let items = of(
            &stored(&format!(
                r#"{{"type": "tool", "tool": "peer_send", "input": {input}, "startedAtMs": 1}}"#
            )),
            true,
        );
        let Some(Item::Message(sent)) = items.first() else {
            panic!("no message card for {input}")
        };
        match &sent.to {
            Some(Party::Alfonso { name, .. }) => name.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        to(r#"{"agent_id": "agent_0123456789abcdef", "message": "Close the hatch."}"#),
        "agent_0123456789abcdef"
    );
    assert_eq!(
        to(r#"{"external": {"session_id": "ses_outside"}, "message": "Close the hatch."}"#),
        "Another session"
    );

    // On the display stream, an `ask` whose input is still being written
    // is no question yet, even with its question's first words, and
    // draws nothing until its input is whole.
    let call = LiveCall {
        message_id: "m2".into(),
        order: Some(0),
        call_id: "c1".into(),
        tool: "ask".into(),
        input: Some(r#"{"question": "Ship"#.into()),
        phase: Phase::Running,
        started_at_ms: Some(5_000),
        finished_at_ms: None,
        output_bytes: None,
        is_error: false,
        unanswered: None,
        call_key: None,
        schema_pin: None,
        ran_ms: None,
        received: None,
    };
    let reply = Live::of_blocks("m2", vec![call_block(0, call)], false);
    let streamed = [writing(&reply, None, None)];
    assert!(kinds(&with(&[], &streamed, true)).is_empty());
}

// Two calls run side by side and the first one's result brings a message.
// Its card comes after the second call, whose row was there first, and
// before a call that began only once the message had come.
#[test]
fn what_came_with_a_result_never_pushes_down_a_call_that_was_there() {
    let stored = messages(
        r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [
                {"type": "tool", "tool": "read", "callKey": "k1", "input": {"path": "a"}, "startedAtMs": 1000, "finishedAtMs": 5000},
                {"type": "tool", "tool": "read", "callKey": "k2", "input": {"path": "b"}, "startedAtMs": 2000, "finishedAtMs": 9000},
                {"type": "tool", "tool": "read", "callKey": "k3", "input": {"path": "c"}, "startedAtMs": 6000, "finishedAtMs": 7000}]}
        ]}}"#,
    );
    let none = HashMap::new();
    let records = HashMap::new();
    let brought = |pm: &str, at| crate::notices::Notice {
        sender: "prefrontal".into(),
        text: "WREN → FINCH hello".into(),
        wake: Some(WakeRecord {
            items: vec![WakeItem {
                refs: WakeRefs::PeerMessage { id: pm.into() },
                from: None,
                to: None,
                at,
                excerpt: "WREN → FINCH hello".into(),
            }],
            omitted_items: None,
            notice_record: None,
        }),
        notice_record: None,
        delivered_as: None,
        speaks_for: None,
    };
    let rode = HashMap::from([
        ("k1".to_string(), vec![brought("pm_1", 4000)]),
        ("k2".to_string(), vec![brought("pm_2", 8000)]),
    ]);
    let held = Held {
        zone: crate::clock::Zone::Utc,
        now: 0,
        messages: &stored,
        wakes: &none,
        notice_records: &records,
        rode: &rode,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    let items = items(&held, "Alma", &|_| None);
    let shown: Vec<String> = items
        .iter()
        .map(|item| match item {
            Item::Work { entries, .. } => {
                entries.iter().map(|e| e.id()).collect::<Vec<_>>().join(" ")
            }
            other => other.id().to_owned(),
        })
        .collect();
    let id = |n: usize| match &items[0] {
        Item::Work { entries, .. } => entries[n].id().to_owned(),
        _ => panic!("{shown:?}"),
    };
    assert_eq!(shown.len(), 4, "{shown:?}");
    assert_eq!(shown[1], format!("{}:rode", id(0)));
    assert_eq!(shown[3], format!("{}:rode", id(1)));
}

// An ask card says how its ask stands, from the ask itself. A call the
// tool turned away filed nothing and draws no card, so a question the
// Alfonso had to ask twice shows once.
#[test]
fn an_ask_card_says_how_its_ask_stands() {
    let stored = messages(
        r#"{"result": {"messages": [
            {"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [
                {"type": "tool", "tool": "ask", "callKey": "k1", "input": {"question": "Ship it?"}, "startedAtMs": 1, "finishedAtMs": 2},
                {"type": "tool", "tool": "ask", "callKey": "k2", "input": {"question": "Ship it?"}, "startedAtMs": 3, "finishedAtMs": 4},
                {"type": "tool", "tool": "ask", "callKey": "k3", "input": {"question": "Which name?"}, "startedAtMs": 5, "finishedAtMs": 6},
                {"type": "tool", "tool": "ask", "callKey": "k4", "input": {"question": "Later?"}, "startedAtMs": 7, "finishedAtMs": 8}]}
        ]}}"#,
    );
    let none = HashMap::new();
    let (records, rode) = (HashMap::new(), HashMap::new());
    let standing = |call: &str, _failed: bool| match call {
        "k1" => (Standing::NotFiled, None),
        "k2" => (Standing::Open, Some("ask_2".to_string())),
        "k3" => (
            Standing::Ended(Ended::Closed {
                closing: Closing::Answered {
                    at: 9,
                    delivered: true,
                },
                answer: Some("Settings".into()),
                options: vec!["Settings".into(), "Preferences".into()],
                form: false,
            }),
            Some("ask_3".to_string()),
        ),
        _ => (Standing::Checking, None),
    };
    let held = Held {
        zone: crate::clock::Zone::Utc,
        now: 0,
        messages: &stored,
        wakes: &none,
        notice_records: &records,
        rode: &rode,
        writing: &[],
        standing: &standing,
        recipient: &|_, _| None,
        live: false,
    };
    let items = items(&held, "Alma", &|_| None);
    assert_eq!(kinds(&items), ["work", "ask", "ask", "ask"]);
    let Item::Work { entries, .. } = &items[0] else {
        panic!()
    };
    let Entry::Call(turned_away) = &entries[0] else {
        panic!()
    };
    assert_eq!(
        turned_away.trailing,
        Some(Trailing::Text(Note::new("Not filed", Tone::Muted)))
    );
    let cards: Vec<&AskCard> = items
        .iter()
        .filter_map(|item| match item {
            Item::Ask(card) => Some(card),
            _ => None,
        })
        .collect();
    assert_eq!(
        (cards[0].open, cards[0].stands.as_str()),
        (Some(true), "Waiting for your answer")
    );
    assert_eq!(cards[1].open, Some(false));
    assert_eq!(cards[1].answers, [(None, "Settings".to_string())]);
    assert_eq!((cards[2].open, cards[2].stands.as_str()), (None, "Asked"));
    // A press opens the ask by the ask's own id, never by the card's
    // place in the chat, and a card whose ask isn't known opens nothing.
    let opens = |card: &AskCard| {
        card.opens.as_ref().map(|opens| {
            (
                opens.ask.clone(),
                opens.outcome.clone(),
                opens.answer.clone(),
                opens.closed_at,
            )
        })
    };
    assert_ne!(
        cards[0].id, "ask_2",
        "the card's id is its place in the chat"
    );
    assert_eq!(
        opens(cards[0]),
        Some(("ask_2".into(), "answered".into(), None, 0))
    );
    assert_eq!(
        opens(cards[1]),
        Some((
            "ask_3".into(),
            "answered".into(),
            Some("Settings".into()),
            9
        ))
    );
    assert_eq!(opens(cards[2]), None);
}

#[test]
fn a_message_preview_keeps_the_words_before_every_colon() {
    for words in [
        r#"FINCH → WREN thanks; keeping the generic `{"outcome":"cancelled"}`."#,
        "FINCH → WREN: check at 10:30.",
        "UTC → CET is one hour: 12:00 becomes 13:00.",
        "Done: it works.",
        "Keep `x ** 2`.",
    ] {
        assert_eq!(preview(words), words);
    }
    assert_eq!(
        preview("FINCH → WREN: the **diff**\nis back"),
        "FINCH → WREN: the **diff** is back"
    );
}

#[test]
fn a_background_commands_notice_is_one_line() {
    assert_eq!(
        background("[BACKGROUND BASH COMPLETED]\n- task bash-12 (failed)\n    more").as_deref(),
        Some("A background command ended (failed)")
    );
    assert_eq!(background("Now: 12:00Z"), None);
}

const ANSWER: &str =
    "The page passed all 12 checks on `test`. The order list still waits on your answer.";

/// The person's question and the Alfonso's turn, which says "The build
/// is ready." with `say` when `says`, then ends with `text`, if any.
fn turn(text: Option<&str>, says: bool) -> Vec<Message> {
    let mut parts = Vec::new();
    if says {
        parts.push(serde_json::json!(
            {"type": "message", "callId": "c1", "text": "The build is ready."}
        ));
    }
    if let Some(text) = text {
        parts.push(serde_json::json!({"type": "text", "text": text}));
    }
    let recorded = serde_json::json!({"result": {"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user", "createdAtMs": 1000,
         "parts": [{"type": "text", "text": "Which build?"}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "createdAtMs": 2000,
         "parts": parts}
    ]}});
    messages(&recorded.to_string())
}

/// The Alfonso's own words among `items`, as the chat shows them and as
/// Copy and Quote take them.
fn own_words(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Commentary { text, .. } => Some(text.as_str()),
            Item::Said(said) | Item::Reply(said) => Some(said.markdown.as_str()),
            _ => None,
        })
        .collect()
}

// Chat Views has already decided what closes a reply. In particular,
// m7 and m15 contain the literal word before a call and m9 is a real
// message. Neither is a closing line, even in a chat that uses say.
#[test]
fn closing_lines_are_decided_by_chat_views_on_both_page_formats() {
    let recorded = |name: &str| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-closing-word-v1");
        messages(&std::fs::read_to_string(root.join(name)).unwrap())
    };
    let first = recorded("01-page-with-word.json");
    let simple = recorded("02-simple-page-with-word.json");
    let plain = recorded("03-page-without-word.json");
    let after = recorded("08-page-after-the-run.json");
    assert_eq!(
        [first.len(), simple.len(), plain.len(), after.len()],
        [12, 4, 12, 16]
    );
    for live in [false, true] {
        let visible = of(&first, live);
        let expected = [
            "The build passes now.",
            "I sent it to the team.",
            "sent",
            "sent",
            "The notes are read.",
        ];
        assert_eq!(own_words(&visible), expected);
        assert_eq!(
            own_words(&of(&simple, live)),
            ["The build passes now.", "sent"]
        );
        let visible = of(&plain, live);
        let prose = own_words(&visible);
        assert_eq!(prose.len(), 6);
        assert_eq!(prose[1], "Sent.");
        assert!(prose[5].starts_with("The notes are read."));
        assert!(prose[5].ends_with(" sent"));
        let visible = of(&after, live);
        let words = own_words(&visible);
        assert_eq!(&words[..5], &expected);
        assert_eq!(
            &words[5..],
            ["The gate is green.", "Sending the logs now.", "sent"]
        );
    }
}

#[test]
fn closing_lines_at_a_watch_boundary_match_the_served_live_text() {
    use crate::transcript::{Readable, Transcripts, Update, display};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-closing-word-v1");
    let mut chats = Transcripts::default();
    let key = ("broca".to_owned(), "alfonso:head".to_owned());
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let history = turn(None, true);
    for (index, expected) in [
        (2, None),
        (3, Some("")),
        (4, Some("The gate is green.")),
        (5, Some("")),
        (6, Some("")),
        (7, Some("sent")),
    ] {
        let bytes =
            std::fs::read(root.join(format!("05-ordered-{index:02}-watch-notice.json"))).unwrap();
        chats.apply_test(&key, Update::Display(display(&bytes).unwrap()));
        let reply = chats.of(&key).unwrap().live.as_ref();
        assert_eq!(
            reply.map(|r| r
                .blocks
                .iter()
                .find(|block| block.kind == BlockKind::Text)
                .unwrap()
                .text
                .trim()),
            expected,
            "frame {index}"
        );
        if matches!(index, 5 | 6) {
            let previous = chats.of(&key).unwrap().finished.last().unwrap();
            let words = if index == 5 {
                "The gate is green."
            } else {
                "Sending the logs now."
            };
            assert_eq!(
                own_words(&with(&history, &[writing(previous, None, None)], true)),
                ["The build is ready.", words]
            );
        }
        if let Some(reply) = reply {
            let writing = [writing(reply, None, None)];
            let items = with(&history, &writing, true);
            let mut words = vec!["The build is ready."];
            words.extend(expected.filter(|t| !t.is_empty()));
            assert_eq!(own_words(&items), words, "frame {index}");
        }
    }
    let baseline: Value = serde_json::from_slice(
        &std::fs::read(root.join("07-ordered-baseline-holding.json")).unwrap(),
    )
    .unwrap();
    let latest = display(&serde_json::to_vec(&baseline["result"]).unwrap()).unwrap();
    let mut fresh = Transcripts::default();
    fresh.apply_test(&key, Update::Readable(Readable::Ready));
    fresh.apply_test(&key, Update::Display(latest));
    assert_eq!(
        fresh.of(&key).unwrap().live.as_ref().unwrap().blocks[1]
            .text
            .trim(),
        "The gate is green."
    );
}

#[test]
fn a_live_text_step_does_not_inherit_the_previous_turns_say_method() {
    let asked = turn(None, true);
    let mut live = text_reply("m3", "A new answer.", false);
    live.blocks[0].reply_method = ReplyMethod::Text;
    let items = with(&asked, &[writing(&live, None, None)], true);
    assert!(
        matches!(items.last(),Some(Item::Reply(said)) if said.markdown=="A new answer."),
        "{:?}",
        kinds(&items)
    );
}

#[test]
fn a_live_say_step_marks_its_plain_words_before_the_call_arrives() {
    let asked = turn(None, false);
    let mut live = text_reply("m3", "Checking now.", false);
    live.blocks[0].reply_method = ReplyMethod::Say;
    let items = with(&asked, &[writing(&live, None, None)], true);
    assert!(
        matches!(items.last(),Some(Item::Commentary{text,..}) if text=="Checking now."),
        "{:?}",
        kinds(&items)
    );
}

#[test]
fn live_words_that_chat_views_released_stay_visible_during_reveal() {
    let asked = turn(None, true);
    for text in [
        "Se",
        "sent",
        "I sent it.",
        "Message sent",
        "Sent the build.",
        "Matched src/*.rs\n\nsent",
        ANSWER,
    ] {
        let live = text_reply("m3", text, false);
        let shown = Reveal::caught_up(&live, true, None);
        for reveal in [None, Some(&shown)] {
            let writing = [writing(&live, None, reveal)];
            let items = with(&asked, &writing, true);
            let words = own_words(&items);
            assert_eq!(words.len(), 2, "{text:?}");
            assert_eq!(words[0], "The build is ready.");
            assert!(words[1].starts_with(text), "{words:?}");
        }
    }
    for text in [
        "sent",
        "Sent.",
        "Done.\n\nsent",
        "The gate is green.",
        ANSWER,
    ] {
        let stored = turn(Some(text), true);
        let live = text_reply("m2", text, true);
        let copy = stored.iter().find(|m| m.message_id == "m2");
        let writing = [writing(&live, copy, None)];
        assert_eq!(
            own_words(&with(&stored, &writing, true)).last(),
            Some(&text)
        );
        assert_eq!(own_words(&of(&stored, true)).last(), Some(&text));
    }
}

const FALLBACK_PAGE: &[u8] =
    include_bytes!("../../../../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json");

/// The notes another model answered among `items`: each one's key and
/// words.
fn fallback_notes(items: &[Item]) -> Vec<(&str, &str)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Line(line) if line.models.is_some() => {
                assert_eq!(line.tone, LineTone::Model, "{}", line.id);
                assert!(line.said.is_none() && line.actions.is_empty());
                Some((line.id.as_str(), line.text.as_str()))
            }
            _ => None,
        })
        .collect()
}

// Occipital's recorded replies another model wrote: one note under each,
// in the app's words, naming each model by its stored id until the
// window draws it with the names it holds.
#[test]
fn each_reply_another_model_wrote_has_one_note_under_it() {
    let marked = page(FALLBACK_PAGE).unwrap().messages;
    let items = of(&marked, false);
    assert_eq!(
        kinds(&items),
        [
            "said", "line", "said", "line", "said", "line", "said", "line"
        ]
    );
    for (n, pair) in items.chunks(2).enumerate() {
        assert_eq!(pair[0].id(), format!("m-reply-{}:0", n + 1));
    }
    assert_eq!(
        fallback_notes(&items),
        [
            (
                "m-reply-1:fallback",
                "claude-opus-4-8 answered after claude-opus-5-5 refused this request on cybersecurity grounds."
            ),
            (
                "m-reply-2:fallback",
                "claude-opus-4-8 answered after claude-opus-5-5 refused an earlier request on cybersecurity grounds."
            ),
            (
                "m-reply-3:fallback",
                "Answered by claude-opus-4-8 instead of claude-opus-5-5."
            ),
            (
                "m-reply-4:fallback",
                "claude-opus-4-8 answered after claude-opus-5-5 refused this request."
            ),
        ]
    );
    let (replayed, origins) = recorded_items(&marked, "Alma", 0, Zone::Utc);
    assert_eq!(replayed, items, "a saved chat replays the same notes");
    assert_eq!(origins["m-reply-2:fallback"], "m-reply-2");

    // The same messages without the mark make the same items, less the
    // notes.
    let mut plain = marked.clone();
    for message in &mut plain {
        message.model_fallback = None;
    }
    let without: Vec<Item> = items
        .iter()
        .filter(|item| !matches!(item, Item::Line(_)))
        .cloned()
        .collect();
    assert_eq!(of(&plain, false), without);
}

/// A message another model answered, as Occipital serves it, with
/// `parts`.
fn answered_by_another(id: &str, ordinal: u64, parts: Value) -> Value {
    serde_json::json!({"messageId": id, "ordinal": ordinal, "role": "assistant",
            "createdAtMs": 2000 + ordinal, "parts": parts,
            "modelFallback": {"requested": "claude-opus-5-5", "answered": "claude-opus-4-8",
                "by": "provider", "cause": "refused_here"}})
}

fn chat_of(rows: Vec<Value>) -> Vec<Message> {
    messages(&serde_json::json!({"result": {"messages": rows}}).to_string())
}

// Several replies in one message get one note, under the last the person
// reads; a message whose words all went on to more work gets none, as
// does a message no other model answered.
#[test]
fn one_note_a_message_under_the_last_reply_the_person_reads() {
    let user = |id: &str, ordinal: u64, text: &str| {
        serde_json::json!({"messageId": id, "ordinal": ordinal, "role": "user",
                "createdAtMs": 2000 + ordinal, "parts": [{"type": "text", "text": text}]})
    };
    let read = serde_json::json!({"type": "tool", "tool": "read",
            "input": {"path": "/tmp/survey.csv"}, "startedAtMs": 2000, "finishedAtMs": 2010,
            "status": "completed"});
    let plain = chat_of(vec![
        user("q1", 1, "Which ridge is higher?"),
        answered_by_another(
            "a",
            2,
            serde_json::json!([
                {"type": "text", "text": "Reading the survey."},
                read,
                {"type": "text", "text": "The western ridge."},
                {"type": "text", "text": "It is 40 m higher."}
            ]),
        ),
        user("q2", 3, "And the eastern one?"),
        answered_by_another(
            "b",
            4,
            serde_json::json!([{"type": "text", "text": "Checking it."}, read]),
        ),
        serde_json::json!({"messageId": "c", "ordinal": 5, "role": "assistant",
                "createdAtMs": 2005, "parts": [{"type": "text", "text": "It is lower."}]}),
    ]);
    let items = of(&plain, false);
    assert_eq!(
        kinds(&items),
        [
            "user",
            "commentary",
            "work",
            "said",
            "said",
            "line",
            "user",
            "commentary",
            "work",
            "said"
        ]
    );
    assert_eq!(items[4].id(), "a:3");
    assert_eq!(
        fallback_notes(&items),
        [(
            "a:fallback",
            "claude-opus-4-8 answered after claude-opus-5-5 refused this request."
        )]
    );

    // Through `say`, the note goes under the last message and what it
    // sends, and never under commentary. Chat Views passes literal text
    // through when the runner does not declare a closing word.
    let says = chat_of(vec![
        user("q1", 1, "Send me the map."),
        answered_by_another(
            "s",
            2,
            serde_json::json!([
                {"type": "message", "callId": "c1", "text": "The survey is in."},
                {"type": "text", "text": "Attaching the map."},
                {"type": "message", "callId": "c2", "text": "Here is the map.",
                 "media": [{"kind": "link", "title": "Ridge map",
                            "url": "https://example.com/ridge"}]},
                {"type": "text", "text": "sent"}
            ]),
        ),
    ]);
    let items = of(&says, false);
    assert_eq!(
        kinds(&items),
        [
            "user",
            "said",
            "commentary",
            "said",
            "media",
            "line",
            "commentary"
        ]
    );
    assert!(matches!(&items[6], Item::Commentary { text, .. } if text == "sent"));
    assert_eq!(fallback_notes(&items).len(), 1);
    assert_eq!(items[5].id(), "s:fallback");
}

// While the Alfonso works, its newest words may still grow or turn out
// to be words to nobody, so their note waits for the turn to end.
#[test]
fn a_note_waits_for_the_turn_to_end_under_the_newest_words() {
    let stored = chat_of(vec![answered_by_another(
        "m",
        1,
        serde_json::json!([{"type": "text", "text": "The western ridge is higher."}]),
    )]);
    assert_eq!(kinds(&of(&stored, true)), ["reply"]);
    assert_eq!(kinds(&of(&stored, false)), ["said", "line"]);
}

/// A history of `count` turns, each answered by another model: one
/// answer; two answers in one message; or words that went on to a call,
/// which hold no reply the person reads. With `marked` false the same
/// history, no model named.
fn many_answered(count: u64, marked: bool) -> Vec<Message> {
    let mut rows = Vec::new();
    for n in 0..count {
        rows.push(
            serde_json::json!({"messageId": format!("q{n}"), "ordinal": 2 * n + 1,
                "role": "user", "createdAtMs": 2000 + 2 * n + 1,
                "parts": [{"type": "text", "text": format!("Which ridge, {n}?")}]}),
        );
        let parts = match n % 3 {
            0 => serde_json::json!([{"type": "text", "text": format!("Ridge {n}.")}]),
            1 => serde_json::json!([
                {"type": "text", "text": format!("Ridge {n}.")},
                {"type": "text", "text": format!("It is {n} m high.")}
            ]),
            _ => serde_json::json!([
                {"type": "text", "text": format!("Checking {n}.")},
                {"type": "tool", "tool": "read", "input": {"path": "/tmp/survey.csv"},
                 "startedAtMs": 2000, "finishedAtMs": 2010, "status": "completed"}
            ]),
        };
        let mut reply = answered_by_another(&format!("a{n}"), 2 * n + 2, parts);
        if !marked {
            reply.as_object_mut().unwrap().remove("modelFallback");
        }
        rows.push(reply);
    }
    chat_of(rows)
}

// A long history with a note under most turns gets all of them in one
// pass: every row moves at most once, where putting each note in on its
// own would move every row after it once per note. Each note stands under
// its message's last answer, and nothing else moves. A shorter one gets
// the same notes when the chat is made in two parts, the earlier part
// kept from before, at any message.
#[test]
fn many_fallback_notes_go_in_with_each_row_moved_at_most_once() {
    let count = 600;
    NOTE_MOVES.replace(0);
    let (items, origins) = recorded_items(&many_answered(count, true), "Alma", 0, Zone::Utc);
    let moves = NOTE_MOVES.replace(0);
    let notes = fallback_notes(&items);
    let expected: Vec<(String, String)> = (0..count)
        .filter(|n| n % 3 != 2)
        .map(|n| {
            let last = if n % 3 == 1 { 1 } else { 0 };
            (format!("a{n}:fallback"), format!("a{n}:{last}"))
        })
        .collect();
    let placed: Vec<(String, String)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| matches!(item, Item::Line(line) if line.models.is_some()))
        .map(|(at, item)| (item.id().to_owned(), items[at - 1].id().to_owned()))
        .collect();
    assert_eq!(placed, expected);
    assert_eq!(notes.len(), 400);
    assert_eq!(origins["a301:fallback"], "a301");
    let rows = items.len() - notes.len();
    assert!(
        moves <= rows,
        "{moves} row moves for {} notes over {rows} rows",
        notes.len()
    );
    let without: Vec<Item> = items
        .into_iter()
        .filter(|item| !matches!(item, Item::Line(_)))
        .collect();
    let (plain, _) = recorded_items(&many_answered(count, false), "Alma", 0, Zone::Utc);
    assert_eq!(without, plain);
    assert_eq!(NOTE_MOVES.replace(0), 0, "no note moves no row");

    // One note at the chat's end moves nothing; with every cut of a
    // shorter history, the kept part and the rest make the same notes.
    let (one, _) = recorded_items(&many_answered(1, true), "Alma", 0, Zone::Utc);
    assert_eq!(kinds(&one), ["user", "said", "line"]);
    assert_eq!(NOTE_MOVES.replace(0), 0);
    assert_eq!(
        fallback_notes(&of(&many_answered(12, true), false)).len(),
        8
    );
}

/// Replies that failed, as Occipital stored them.
fn recorded_failures() -> Vec<Message> {
    // The recording holds the bare answer; `page` reads the reply
    // envelope that carries it through the daemon.
    let bare: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/phone-reader/opencode-failed-assistant.json"
    ))
    .unwrap();
    let bytes = serde_json::to_vec(&serde_json::json!({ "result": bare })).unwrap();
    let mut messages = page(&bytes).unwrap().messages;
    messages.sort_by_key(|message| message.ordinal);
    messages
}
