//! A chat whose rows don't fill its pane goes on reading older history
//! until they do or the chat's start is reached, the way the person met it:
//! a chat pane at Everything on one Alfonso, put to Conversation, then the
//! group turned to another Alfonso whose newest messages are all work.
//!
//! That Alfonso speaks with `say`, so at Conversation its older history is
//! read from Occipital's Simple view, the conversation without the work.
//! The replies are Occipital's, recorded in
//! `fixtures/phone-reader-simple-v5/`: a page of words (`01`), a read that
//! went back twelve hundred messages and found none to show (`02`), and the
//! chat's first message, at its start (`03`).

use std::time::Instant;

use alfonso_core::{
    model::Source,
    wire::{
        residence::Residence,
        transcript::{self, Before, Message, Page, Readable, State, Transcript, Update},
    },
};
use serde_json::json;

use super::*;

type ChatKey = transcript::Key;

const PANE: u64 = 2;
const VIEWPORT: &str = "chat-2";
/// The chat's first message, which only the last recorded read brings.
const FIRST_WORDS: &str = "Is the release ready?";
/// The message of the first recorded read that holds the Alfonso's `say`.
const NEWEST_SAY: &str = "m1707";
const SIMPLE: [&[u8]; 3] = [
    include_bytes!("../../fixtures/phone-reader-simple-v5/01-newest-page.json"),
    include_bytes!("../../fixtures/phone-reader-simple-v5/02-older-past-the-bound.json"),
    include_bytes!("../../fixtures/phone-reader-simple-v5/03-older-to-the-start.json"),
];
/// The ordinal of the oldest message the second Alfonso's newest page
/// holds: every recorded Simple row is older.
const OLDEST_HELD: u64 = 1712;

/// Messages `from` through `through` of an Alfonso working by itself: each
/// a finished call and no words.
fn work(from: u64, through: u64) -> Vec<Message> {
    (from..=through)
        .map(|at| {
            serde_json::from_value(json!({
                "messageId": format!("w{at}"), "ordinal": at, "role": "assistant",
                "parts": [{"type": "tool", "tool": "read", "status": "completed"}],
            }))
            .unwrap()
        })
        .collect()
}

fn words() -> Vec<Message> {
    [(1, "user", "Morning."), (2, "assistant", "Morning to you.")]
        .into_iter()
        .map(|(at, role, text)| {
            serde_json::from_value(json!({
                "messageId": format!("a{at}"), "ordinal": at, "role": role,
                "parts": [{"type": "text", "text": text}],
            }))
            .unwrap()
        })
        .collect()
}

fn held(messages: Vec<Message>, older: Option<Before>) -> Transcript {
    let mut chat = Transcript::default();
    chat.messages = messages;
    chat.state = State::Live;
    chat.readable = Readable::Ready;
    chat.older = older;
    chat
}

fn opening(says: bool) -> (Runtime<App>, String, ChatKey) {
    let mut rt = window_of((1200., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let key = ("broca".to_owned(), "conversation-head".to_owned());
    let (shown, read_key) = (agent.clone(), key.clone());
    rt.update(move |s, _| {
        s.show_alone(shown.clone());
        s.model.source = Source::Live;
        s.set_chat_level(crate::state::FIRST, PANE, Some(Level::Conversation));
        let home = serde_json::from_value(json!({
            "agentId": shown, "activity": "idle", "pendingAskCount": 0,
            "residence": {"harness": read_key.0, "session": read_key.1, "state": "active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(shown, home);
        s.data.transcripts.acquire(&read_key, true);
        let read = s.data.attachment_details.begin(&read_key, None);
        let details = if says {
            br#"{"result":{"messageTool":"say"}}"#.as_slice()
        } else {
            br#"{"result":{}}"#.as_slice()
        };
        s.data
            .apply_chat_details(&read_key, &read, transcript::chat_details(details));
        s.set_retention_clock(Instant::now());
    });
    (rt, agent, key)
}

fn conversation_page(from: u64, to: u64, before: u64) -> Page {
    let messages: Vec<_> = (from..=to)
        .map(|ordinal| {
            let words = format!("Conversation row {ordinal}");
            let (role, part) = if ordinal % 2 == 0 {
                ("user", json!({"type":"text", "text":words}))
            } else {
                (
                    "assistant",
                    json!({"type":"message", "level":"chat", "text":words,
                    "callId":format!("say-{ordinal}")}),
                )
            };
            json!({"messageId":format!("c{ordinal}"),"ordinal":ordinal,"role":role,"parts":[part]})
        })
        .collect();
    transcript::page(
        &serde_json::to_vec(&json!({"result": {
            "messages": messages, "nextBeforeOrdinal": before,
        }}))
        .unwrap(),
    )
    .unwrap()
}

/// Activity and messages arrive separately. The new turn can start before
/// the person's new message is in the transcript. The last visible answer
/// may have been followed by housekeeping and a hidden “sent”.
#[test]
fn conversation_starts_thinking_before_the_new_message_arrives() {
    use alfonso_core::wire::outbox::{SendState, Sent};
    use alfonso_core::wire::residence::Activity;
    const OLD: &str = "Stamping old outputs…";
    const READY: &str = "Thinking…";
    let (mut rt, agent, key) = opening(true);
    let old = transcript::page(
        br#"{"result":{"messages":[
        {"messageId":"answer","ordinal":1,"role":"assistant","parts":[
            {"type":"message","level":"chat","callId":"s","text":"All done."},
            {"type":"tool","tool":"ctx_reduce","input":{"drop":"2"},"status":"completed"}]},
        {"messageId":"end","ordinal":2,"role":"assistant","parts":[{"type":"text","text":"","closingRemoved":true}]}
    ]}}"#,
    )
    .unwrap();
    rt.update(|s, _| {
        land(s, &key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(old));
            held.apply_test(&key, Update::Activity(Activity::Idle));
        })
    });
    wait(&mut rt, "the previous answer", |rt| {
        top_of(rt, "All done.").is_some()
    });
    rt.update(|s, _| {
        let mut sent = Sent::for_test("One more check.", SendState::Taken);
        sent.agent = agent;
        (sent.harness, sent.session) = key.clone();
        sent.at = s.model.now;
        s.data.outbox.sent.push(sent);
    });
    wait(&mut rt, "the outgoing bubble", |rt| {
        top_of(rt, "One more check.").is_some()
    });
    assert!(top_of(&rt, OLD).is_none() && top_of(&rt, READY).is_none());
    let change = |rt: &mut Runtime<App>, update| {
        rt.update(|s, _| land(s, &key, |held| held.apply_test(&key, update)));
    };
    change(&mut rt, Update::Activity(Activity::Busy));
    wait(&mut rt, "the first working line", |rt| {
        top_of(rt, READY).is_some() || top_of(rt, OLD).is_some()
    });
    assert!(
        top_of(&rt, OLD).is_none(),
        "the new turn reused Stamping old outputs…"
    );
    assert!(top_of(&rt, READY).is_some());
    let next = transcript::page(br#"{"result":{"messages":[
        {"messageId":"new","ordinal":3,"role":"user","parts":[{"type":"text","text":"One more check."}]},
        {"messageId":"work","ordinal":4,"role":"assistant","parts":[
            {"type":"tool","tool":"bash","input":{"description":"Check the build"},"startedAtMs":20},
            {"type":"tool","tool":"ctx_reduce","input":{"drop":"3"},"finishedAtMs":25}]}
    ]}}"#).unwrap();
    change(&mut rt, Update::Turns(next.messages));
    // The rows hold a call that still runs, but only the chat's reader says
    // which call runs now: until it does, the Alfonso is thinking, and the
    // rows' own words for their newest call never stand in.
    wait(&mut rt, "the turn's messages", |rt| {
        rt.state
            .data
            .transcripts
            .of(&key)
            .is_some_and(|chat| chat.messages.len() == 4)
    });
    settle(&mut rt, 4);
    assert!(top_of(&rt, "Check the build…").is_none());
    assert!(top_of(&rt, OLD).is_none() && top_of(&rt, READY).is_some());
    change(
        &mut rt,
        Update::Running(Some(transcript::Running {
            call_key: "call-check".into(),
            tool: "bash".into(),
            pin: None,
            started_at_ms: Some(20),
        })),
    );
    wait(&mut rt, "the still-running call the reader names", |rt| {
        top_of(rt, "Using bash…").is_some()
    });
    assert!(top_of(&rt, OLD).is_none() && top_of(&rt, READY).is_none());
}

#[test]
fn a_conversation_fills_its_first_screen_from_the_two_newest_reads() {
    let (mut rt, agent, key) = opening(true);
    settle(&mut rt, 4);
    let mut first = None;
    rt.update(|s, _| first = s.take_simple_read());
    let (read, asked) = first.expect("Simple newest must be out before the full page answers");
    assert_eq!(read, key);
    assert!(
        asked.is_newest(),
        "the first Simple read is from the newest end"
    );

    let full = conversation_page(100, 101, 100);
    rt.update(|s, _| {
        land(s, &key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(full));
        })
    });
    wait(&mut rt, "the two full-page rows", |rt| {
        top_of(rt, "Conversation row 100").is_some() && top_of(rt, "Conversation row 101").is_some()
    });

    let simple = conversation_page(60, 101, 59);
    rt.update(|s, _| land(s, &key, |held| held.apply_simple(&key, &asked, Ok(simple))));
    wait(
        &mut rt,
        "the conversation filling the pane from both pages",
        |rt| {
            top_of(rt, "Conversation row 95").is_some()
                && top_of(rt, "Conversation row 101").is_some()
                && rt
                    .state
                    .chat_reader(crate::state::FIRST, PANE, &agent)
                    .is_some_and(|reader| {
                        let seen = reader.in_sight();
                        seen.start > 0 && seen.end == reader.row_keys().len()
                    })
        },
    );
    settle(&mut rt, 12);
    rt.update(|s, _| {
        assert!(
            s.take_simple_read().is_none(),
            "a full first screen must not read another Simple page at rest"
        )
    });
}

#[test]
fn imported_history_waits_for_the_latest_page_with_the_message_box_in_place() {
    let (mut rt, agent, key) = opening(false);
    let loading = "Loading chat history…";
    let first = "Which herbs grow well on a north-facing sill?";
    let last = "How often should I water the mint?";
    let partial = include_bytes!(
        "../../fixtures/phone-reader-history-intake-v1/02-newest-page-intake-running.json"
    );
    let done = include_bytes!(
        "../../fixtures/phone-reader-history-intake-v1/03-newest-page-intake-done.json"
    );
    let show = |rt: &mut Runtime<App>, body: &[u8]| {
        rt.update(|s, _| {
            land(s, &key, |held| {
                held.apply_test(&key, Update::Readable(Readable::Ready));
                held.apply_test(&key, Update::Page(transcript::page(body).unwrap()));
            });
        });
    };
    show(&mut rt, partial);
    assert!(rt.state.data.transcripts.of(&key).unwrap().intake);
    wait(&mut rt, "the incomplete history notice", |rt| {
        top_of(rt, loading).is_some()
    });
    assert!(rt.state.chat_look(&agent).unwrap().loading_history);
    assert!(
        top_of(
            &rt,
            "The latest messages will appear here when loading finishes."
        )
        .is_some()
    );
    assert!(top_of(&rt, first).is_none());
    let buttons = rect_of(&rt, "composer-buttons").expect("message box while loading");
    show(&mut rt, done);
    wait(&mut rt, "the newly indexed messages", |rt| {
        top_of(rt, last).is_some()
    });
    assert!(top_of(&rt, loading).is_none());
    assert!(top_of(&rt, first).is_some());
    assert_eq!(rect_of(&rt, "composer-buttons").unwrap()[1], buttons[1]);
}

#[test]
fn a_conversation_without_the_message_tool_sends_no_simple_newest_read() {
    let (mut rt, _, key) = opening(false);
    settle(&mut rt, 4);
    rt.update(|s, _| {
        assert!(
            s.take_simple_read().is_none(),
            "a Fonso without the message tool must not read Simple while loading"
        )
    });
    rt.update(|s, _| {
        land(s, &key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(
                &key,
                Update::Page(Page {
                    messages: words(),
                    turn_said: transcript::page(
                        br#"{"result":{"messages":[],"turnSaid":{"a2":false}}}"#,
                    )
                    .unwrap()
                    .turn_said,
                    ..conversation_page(100, 101, 100)
                }),
            );
        })
    });
    wait(
        &mut rt,
        "the full page for the Fonso without the message tool",
        |rt| top_of(rt, "Morning to you.").is_some(),
    );
    settle(&mut rt, 4);
    rt.update(|s, _| {
        assert!(
            s.take_simple_read().is_none(),
            "a Fonso without the message tool must not read Simple after loading"
        )
    });
}

/// The window after the person's steps: the first Alfonso's chat pane put
/// from Everything to Conversation, then its group turned to the second,
/// whose newest page holds only work. With `says`, the second speaks with
/// `say`, as its session's details tell. Returns the second Alfonso and
/// its chat.
fn turned_to_the_second(says: bool) -> (Runtime<App>, String, ChatKey) {
    let mut rt = window_of((1200., 1400.));
    let order = crate::rail::order(&rt.state.model, None);
    let (first, second) = (order[0].id.clone(), order[1].id.clone());
    let keys: [ChatKey; 2] = [
        ("broca".into(), "first-head".into()),
        ("broca".into(), "second-head".into()),
    ];
    let shown = first.clone();
    let (setup_keys, setup_second) = (keys.clone(), second.clone());
    rt.update(move |s, _| {
        s.show_alone(shown.clone());
        s.model.source = Source::Live;
        let chats = [
            (shown, held(words(), None)),
            (
                setup_second,
                held(
                    work(OLDEST_HELD, OLDEST_HELD + 87),
                    Some(Before::Ordinal(OLDEST_HELD)),
                ),
            ),
        ];
        for ((agent, chat), key) in chats.into_iter().zip(setup_keys.clone()) {
            let home: Residence = serde_json::from_value(json!({
                "agentId": agent, "activity": "idle", "pendingAskCount": 0,
                "residence": {"harness": key.0, "session": key.1, "state": "active"},
            }))
            .unwrap();
            s.data.residences.rows.insert(agent, home);
            s.data.transcripts.hold_for_test(key, chat);
        }
        if says {
            let key = &setup_keys[1];
            let read = s.data.attachment_details.begin(key, None);
            let details = transcript::chat_details(br#"{"result":{"messageTool":"say"}}"#);
            s.data.apply_chat_details(key, &read, details);
        }
        s.set_retention_clock(Instant::now());
    });
    settle(&mut rt, 4);
    for level in [Level::Everything, Level::Conversation] {
        rt.update(move |s, _| s.set_chat_level(crate::state::FIRST, PANE, Some(level)));
        settle(&mut rt, 3);
    }
    let next = second.clone();
    rt.update(move |s, tx| s.show_alfonso(&next, tx));
    let [_, key] = keys;
    wait(&mut rt, "the pane showing the second Fonso", |rt| {
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &second)
            .is_some_and(|reader| reader.level == Level::Conversation)
            && rt
                .state
                .held_chat(&second)
                .is_some_and(|chat| chat.says() == says)
    });
    (rt, second, key)
}

fn wait(rt: &mut Runtime<App>, expected: &str, found: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if found(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(found(rt), "did not reach {expected}");
}

/// Lands a read's answer in `key`'s chat as the connection would. Rows
/// that an Alfonso was woken for wait on a read of what woke it before
/// they show; that read is answered here with nothing found.
fn land(s: &mut App, key: &ChatKey, apply: impl FnOnce(&mut transcript::Transcripts)) {
    let now = Instant::now();
    s.data.update_transcript(key, |held| {
        apply(held);
        while let Some(asked) = held.begin_wakes(key, now) {
            held.apply_wakes(key, &asked, Ok(Default::default()), now);
        }
    });
}

/// Draws frames for up to a second and a half, answering each read of
/// `key`'s Simple history with the next recorded reply, until `done`.
/// Returns how many reads were answered. A read past the recorded replies
/// fails the test: there is nothing before the chat's start.
fn read_back(rt: &mut Runtime<App>, key: &ChatKey, done: impl Fn(&Runtime<App>) -> bool) -> usize {
    let mut answered = 0;
    for _ in 0..90 {
        if done(rt) {
            break;
        }
        rt.update(|s, _| {
            let Some((read, asked)) = s.take_simple_read() else {
                return;
            };
            assert_eq!(&read, key, "a read of another chat");
            let reply = SIMPLE
                .get(answered)
                .unwrap_or_else(|| panic!("read {} asked past the chat's start", answered + 1));
            let page = transcript::page(reply).unwrap();
            answered += 1;
            land(s, key, |held| held.apply_simple(key, &asked, Ok(page)));
        });
        rt.frame(1. / 60.);
    }
    answered
}

// The second Alfonso's newest page shows nothing at Conversation. A read
// that went back twelve hundred messages and found nothing to show must not
// leave the pane, which has nothing to scroll, waiting for a scroll up it
// can't make: the reads go on to the chat's first words.
#[test]
fn a_conversation_that_doesnt_fill_its_pane_reads_on_past_a_read_that_found_nothing() {
    let (mut rt, second, key) = turned_to_the_second(true);
    let answered = read_back(&mut rt, &key, |rt| top_of(rt, FIRST_WORDS).is_some());
    assert!(
        top_of(&rt, FIRST_WORDS).is_some(),
        "the pane stopped reading before the chat's first words, after {answered} of {} reads",
        SIMPLE.len()
    );
    // The first read's words stand between the first message and the work.
    let rows = rt
        .state
        .chat_reader(crate::state::FIRST, PANE, &second)
        .unwrap()
        .row_keys();
    assert!(
        rows.iter().any(|row| row.starts_with(NEWEST_SAY)),
        "{rows:?}"
    );
}

// At the chat's start nothing older is asked for, whatever the person does.
#[test]
fn simple_reads_stop_at_the_chats_start() {
    let (mut rt, _, key) = turned_to_the_second(true);
    let answered = read_back(&mut rt, &key, |rt| top_of(rt, FIRST_WORDS).is_some());
    assert_eq!(answered, SIMPLE.len());
    assert!(rt.state.data.transcripts.of(&key).unwrap().simple.at_start);
    turn_upwards(&mut rt);
    // `read_back` fails the test on a read past the recorded replies.
    assert_eq!(read_back(&mut rt, &key, |_| false), 0);
}

/// A turn of the wheel upwards over the chat, as the window hears one.
fn turn_upwards(rt: &mut Runtime<App>) {
    let [x, y, w, h] = rect_of(rt, VIEWPORT).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
}

/// A Conversation that includes messages sent to other agents needs full
/// history, but hundreds of calls can be invisible. Staying at the newest
/// words must not page straight back into history we just let go of.
#[test]
fn an_idle_sparse_chat_does_not_read_back_its_own_cuts() {
    use alfonso_core::chat_levels::Kind;
    use std::time::Duration;
    let (mut rt, agent, key) = opening(true);
    let start = Instant::now();
    rt.update(|s, _| {
        let mut detail = Level::Conversation.view();
        detail.kind_mut(Kind::Sent).show = true;
        s.chat_levels.set(Level::Conversation, detail);
        s.set_retention_clock(start);
        let mut newest = conversation_page(9999, 10000, 9901);
        let mut messages = work(9901, 9998);
        messages.append(&mut newest.messages);
        newest.messages = messages;
        land(s, &key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(newest));
        });
    });
    let mut before = Vec::new();
    for frame in 0..55 {
        rt.frame(1. / 60.);
        rt.update(|s, _| {
            if frame == 22 {
                assert_eq!(s.retention_position(VIEWPORT), Some(true));
                assert!(s.data.transcripts.needs_cut(&key), "reads: {before:?}");
                assert!(!s.all_chat_panes_show_no_work(&agent));
                assert!(!s.data.transcripts.of(&key).unwrap().reading_older);
                s.set_retention_clock(start + Duration::from_secs(61));
            }
            if let Some(asked) = s.pop_retention_read() {
                let Some(Before::Ordinal(end)) = s.data.transcripts.of(&key).unwrap().older else {
                    panic!("expected a numbered page");
                };
                before.push(end);
                let mut page = transcript::page(br#"{"result":{"messages":[]}}"#).unwrap();
                page.messages = work(end - 100, end - 1);
                page.before = Some(Before::Ordinal(end - 100));
                land(s, &key, |held| held.apply_older(&key, &asked, Ok(page)));
            }
        });
    }
    assert!(top_of(&rt, "Conversation row 10000").is_some());
    assert_eq!(before, [9901, 9801, 9701, 9601, 9501, 9401, 9301, 9201]);
    assert_eq!(
        rt.state.data.transcripts.of(&key).unwrap().messages.len(),
        300
    );
    turn_upwards(&mut rt);
    wait(&mut rt, "an explicit scroll asks for history again", |rt| {
        rt.state.data.transcripts.of(&key).unwrap().reading_older
    });
    rt.update(|s, _| {
        assert!(s.pop_retention_read().is_some());
        assert_eq!(
            s.data.transcripts.of(&key).unwrap().older,
            Some(Before::Ordinal(9701))
        );
    });
}

/// Answers each read of an older page of `key`'s chat with ten more
/// messages of work, until a second passes with none asked. Returns how
/// many were answered; `oldest` is where the next page ends.
fn read_pages_of_work(rt: &mut Runtime<App>, key: &ChatKey, oldest: &mut u64) -> usize {
    let mut answered = 0;
    let mut quiet = 0;
    while quiet < 60 {
        let mut asked = false;
        rt.update(|s, _| {
            let Some(read) = s.pop_retention_read() else {
                return;
            };
            asked = true;
            let from = *oldest - 10;
            let page = Page {
                messages: work(from, *oldest - 1),
                before: Some(Before::Ordinal(from)),
                ..transcript::page(br#"{"result":{"messages":[]}}"#).unwrap()
            };
            *oldest = from;
            land(s, key, |held| held.apply_older(key, &read, Ok(page)));
        });
        if asked {
            answered += 1;
            quiet = 0;
        } else {
            quiet += 1;
        }
        assert!(
            answered <= 20,
            "the reads of pages that add no row never stop"
        );
        rt.frame(1. / 60.);
    }
    answered
}

// An Alfonso that doesn't speak with `say` reads whole pages at every level.
// Pages of work add no row at Conversation, so after a few such reads the
// pane stops asking. Its rows don't fill it, so there is nothing to scroll;
// a turn of the wheel upwards, or a key that goes up, asks again.
#[test]
fn a_pane_that_cant_scroll_reads_older_pages_again_after_a_turn_upwards() {
    let (mut rt, second, key) = turned_to_the_second(false);
    let mut oldest = OLDEST_HELD;
    let first = read_pages_of_work(&mut rt, &key, &mut oldest);
    assert!(first > 0, "no page was read");
    turn_upwards(&mut rt);
    assert_eq!(
        read_pages_of_work(&mut rt, &key, &mut oldest),
        first,
        "the wheel upwards asked again"
    );
    rt.update(|_, tx| tx.focus(pane_key(PANE), false));
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::PageUp,
        mods: Mods::default(),
    });
    assert_eq!(
        read_pages_of_work(&mut rt, &key, &mut oldest),
        first,
        "Page Up asked again"
    );
    assert!(
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &second)
            .is_some()
    );
}
