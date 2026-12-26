//! What a chat reads of its older history so that its pane is full, and when it
//! stops, and what stands in it before its first messages are there.

use alfonso_core::{model::Source, wire::transcript};
use serde_json::{Value, json};

use super::*;
use crate::chat::served::Served;

type ChatKey = transcript::Key;

const PANE: u64 = 2;
const VIEWPORT: &str = "chat-2";

fn opening() -> (Runtime<App>, String, ChatKey) {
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
    });
    (rt, agent, key)
}

/// Activity and messages arrive separately. The new turn can start before
/// the person's new message is in the transcript. The last visible answer
/// may have been followed by housekeeping and a hidden “sent”.
#[test]
fn conversation_starts_thinking_before_the_new_message_arrives() {
    use alfonso_core::wire::outbox::{SendState, Sent};
    const OLD: &str = "Stamping old outputs…";
    const READY: &str = "Thinking…";
    let (mut rt, agent, key) = opening();
    let old = json!({"activity": "idle", "messages": [
        {"messageId": "answer", "ordinal": 1, "role": "assistant", "parts": [
            {"type": "message", "level": "chat", "callId": "s", "text": "All done."},
            {"type": "tool", "tool": "ctx_reduce", "input": {"drop": "2"}, "status": "completed"}]},
        {"messageId": "end", "ordinal": 2, "role": "assistant",
            "parts": [{"type": "text", "text": "", "closingRemoved": true}]}
    ]});
    let mut chat = None;
    rt.update(|s, _| chat = Some(Served::new(s, &agent, &key, &old)));
    let mut chat = chat.unwrap();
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
    rt.update(|s, _| chat.stands(s, json!({"activity": {"state": "busy"}})));
    wait(&mut rt, "the first working line", |rt| {
        top_of(rt, READY).is_some() || top_of(rt, OLD).is_some()
    });
    assert!(
        top_of(&rt, OLD).is_none(),
        "the new turn reused Stamping old outputs…"
    );
    assert!(top_of(&rt, READY).is_some());
    let next = [
        json!({"messageId": "new", "ordinal": 3, "role": "user",
            "parts": [{"type": "text", "text": "One more check."}]}),
        json!({"messageId": "work", "ordinal": 4, "role": "assistant", "parts": [
            {"type": "tool", "tool": "bash", "input": {"description": "Check the build"},
                "startedAtMs": 20},
            {"type": "tool", "tool": "ctx_reduce", "input": {"drop": "3"}, "finishedAtMs": 25}]}),
    ];
    // The rows hold a call that still runs, but only the chat says which call runs
    // now: until it does, the Fonso is thinking, and the rows' own words for their
    // newest call never stand in.
    rt.update(|s, _| chat.stores(s, &next));
    settle(&mut rt, 4);
    assert!(top_of(&rt, "Check the build…").is_none());
    assert!(top_of(&rt, OLD).is_none() && top_of(&rt, READY).is_some());
    let running = json!({"callKey": "call-check", "tool": "bash", "startedAtMs": 20});
    rt.update(|s, _| chat.stands(s, json!({"running": running})));
    settle(&mut rt, 6);
    wait(&mut rt, "the still-running call the reader names", |rt| {
        top_of(rt, "Using bash…").is_some()
    });
    assert!(top_of(&rt, OLD).is_none() && top_of(&rt, READY).is_none());
}

#[test]
fn imported_history_waits_for_the_latest_page_with_the_message_box_in_place() {
    let (mut rt, agent, key) = opening();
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
        let page = crate::chat::scenes::reply(body);
        rt.update(|s, _| s.data.hold_chat_page(&key, &page));
    };
    show(&mut rt, partial);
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

fn wait(rt: &mut Runtime<App>, expected: &str, found: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if found(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(found(rt), "did not reach {expected}");
}

/// The first message of the chats below.
const FIRST_WORDS: &str = "Is the release ready?";

fn said(at: u64, role: &str, text: &str) -> Value {
    json!({"messageId": format!("c{at}"), "ordinal": at, "role": role, "replyMethod": "text",
        "parts": [{"type": "text", "text": text}]})
}

/// Messages `from` through `through` of a Fonso working by itself: each a
/// finished call and no words.
fn work(from: u64, through: u64) -> impl Iterator<Item = Value> {
    (from..=through).map(|at| {
        json!({"messageId": format!("w{at}"), "ordinal": at, "role": "assistant",
            "parts": [{"type": "tool", "tool": "read", "callId": format!("r{at}"),
                "startedAtMs": 10, "finishedAtMs": 20}]})
    })
}

/// A chat pane at Conversation on a chat of `rows`, of which the window holds
/// the last sixty.
fn sparse(rows: &[Value]) -> (Runtime<App>, Served) {
    let mut rt = window_of((1200., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let chat = ("broca".to_owned(), "sparse".to_owned());
    let mut served = None;
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        s.set_chat_level(crate::state::FIRST, PANE, Some(Level::Conversation));
        let page = crate::chat::served::page(rows);
        served = Some(Served::ending(s, &agent, &chat, &page, 60));
    });
    (rt, served.unwrap())
}

/// Answers the chat's reads until a second passes with none asked, and returns
/// how many there were.
fn read_on(rt: &mut Runtime<App>, served: &Served) -> usize {
    let (mut answered, mut quiet) = (0, 0);
    while quiet < 60 {
        let mut asked = false;
        rt.update(|s, _| asked = served.answers(s));
        answered += usize::from(asked);
        quiet = if asked { 0 } else { quiet + 1 };
        assert!(answered <= 20, "the reads never stop");
        rt.frame(1. / 60.);
    }
    answered
}

fn turn_upwards(rt: &mut Runtime<App>) {
    let [x, y, w, h] = rect_of(rt, VIEWPORT).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
}

/// The newest messages of a chat show nothing at Conversation. A pane that isn't
/// full can't be scrolled, so it reads on by itself to the chat's first words. At
/// the chat's start nothing older is asked for, whatever the person does.
#[test]
fn a_conversation_that_doesnt_fill_its_pane_reads_on_to_the_chats_start() {
    let mut rows = vec![
        said(1, "user", FIRST_WORDS),
        said(2, "assistant", "Nearly."),
    ];
    rows.extend(work(3, 300));
    let (mut rt, served) = sparse(&rows);
    let answered = read_on(&mut rt, &served);
    assert!(answered > 0);
    assert!(
        top_of(&rt, FIRST_WORDS).is_some(),
        "it stopped after {answered} reads"
    );
    turn_upwards(&mut rt);
    assert_eq!(read_on(&mut rt, &served), 0);
}

/// A full pane reads a little ahead and then rests.
#[test]
fn a_conversation_that_fills_its_pane_reads_no_further_than_ahead() {
    let rows: Vec<Value> = (1..=600)
        .map(|at| said(at, "assistant", &format!("Conversation row {at}")))
        .collect();
    let (mut rt, served) = sparse(&rows);
    let answered = read_on(&mut rt, &served);
    assert!(answered <= 1, "{answered} reads");
    assert!(top_of(&rt, "Conversation row 600").is_some());
}

/// A Conversation that shows the messages to other Fonsos, too, needs the whole
/// history, in which hundreds of calls can be hidden. It reads on through them
/// and comes to rest, with the newest words where they were.
#[test]
fn a_conversation_that_needs_the_whole_history_comes_to_rest_in_a_sparse_chat() {
    use alfonso_core::chat_levels::Kind;
    let mut rows = vec![said(1, "user", FIRST_WORDS)];
    rows.extend(work(2, 599));
    rows.push(said(600, "assistant", "The newest words."));
    let (mut rt, served) = sparse(&rows);
    rt.update(|s, _| {
        let mut detail = Level::Conversation.view();
        detail.kind_mut(Kind::Sent).show = true;
        s.chat_levels.set(Level::Conversation, detail);
    });
    let answered = read_on(&mut rt, &served);
    assert!(top_of(&rt, "The newest words.").is_some());
    assert!(
        top_of(&rt, FIRST_WORDS).is_some(),
        "it stopped after {answered} reads"
    );
    assert_eq!(read_on(&mut rt, &served), 0);
}
