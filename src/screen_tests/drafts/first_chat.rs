//! An empty chat can have no session yet, or a session with no runner.
//! Use a real draft file, but collect sends instead of going online.

use super::*;
use alfonso_core::model::Source;
use alfonso_core::wire::transcript::{Readable, State, Transcript};
use rune::{KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

use crate::screen_tests::physical_return;

const WORDS: &str = "Please check the new project.";

fn first(folder: &Config) -> (Runtime<App>, String) {
    let mut rt = folder.window(false);
    let agent = agents(&rt).remove(0);
    show_chat(&mut rt, &agent);
    rt.update(|s, _| {
        s.model.source = Source::Live;
        s.chats.remove(&agent);
        s.chat_composers.remove(&agent);
        s.data.residences.rows.remove(&agent);
        s.chat_sends = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    (rt, agent)
}

fn session(s: &mut App, agent: &str, readable: Readable) {
    let row = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness":"opencode2", "session":"first-session", "state":"active"}
    }))
    .unwrap();
    s.data.residences.rows.insert(agent.to_owned(), row);
    let mut chat = Transcript::default();
    chat.readable = readable;
    chat.state = if readable == Readable::Ready {
        State::Empty(None)
    } else {
        State::Loading
    };
    s.data
        .transcripts
        .hold_for_test(("opencode2".into(), "first-session".into()), chat);
}

fn send(rt: &Runtime<App>, disabled: bool) -> [f32; 4] {
    let button = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("send"))
        .expect("the first message has a Send control");
    assert_eq!(button.disabled, disabled);
    assert_eq!(button.focusable, !disabled);
    button.rect
}

/// Return with the platform's shortcut key held, pressed and released on
/// the person's keyboard. A key with its physical code acts at once, so
/// whatever stops it is the chat's own rule; a key without one would
/// first wait for the computer's check.
fn physical_shortcut_return(rt: &mut Runtime<App>) {
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods,
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Enter,
                mods,
            },
            None,
        );
        rt.frame(0.);
    }
}

fn untouched(rt: &Runtime<App>, agent: &str) {
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    assert!(rt.state.chat_send_operations.is_empty());
    assert!(rt.state.data.outbox.for_agent(agent).next().is_none());
    assert_eq!(rt.state.composer(agent).unwrap().draft.message(), WORDS);
}

#[test]
fn a_first_draft_survives_no_session_and_no_runner_until_a_fresh_send() {
    let folder = Config::new();
    let (mut rt, agent) = first(&folder);
    type_words(&mut rt, &chat_box(), WORDS);
    physical_return(&mut rt);
    pass(&mut rt, 0.55);
    untouched(&rt, &agent);
    assert_eq!(folder.contents()[&agent], WORDS);
    drop(rt);

    let (mut rt, reopened) = first(&folder);
    assert_eq!(agent, reopened);
    rt.update(|s, _| session(s, &agent, Readable::Unrecorded));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Waiting for a runner to start this chat.").is_some());
    assert!(top_of(&rt, "Reading the chat…").is_none());
    let button = send(&rt, true);
    super::super::click(&mut rt, button);
    focus(&mut rt, &chat_box());
    physical_return(&mut rt);
    physical_shortcut_return(&mut rt);
    untouched(&rt, &agent);
    rt.update(|s, _| session(s, &agent, Readable::Ready));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "No messages yet.").is_some());
    untouched(&rt, &agent);
    let button = send(&rt, false);
    super::super::click(&mut rt, button);
    settle(&mut rt, 2);
    let sent = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, WORDS);
    assert_eq!(sent[0].session, "first-session");
    assert_eq!(sent[0].harness, "opencode2");
}

#[test]
fn a_runner_lost_before_the_drawn_button_acts_does_not_consume_the_draft() {
    let folder = Config::new();
    let (mut rt, agent) = first(&folder);
    rt.update(|s, _| session(s, &agent, Readable::Ready));
    settle(&mut rt, 3);
    type_words(&mut rt, &chat_box(), WORDS);
    settle(&mut rt, 2);
    send(&rt, false);
    rt.update(|s, tx| {
        let shown = s.data.chat_at(&agent);
        session(s, &agent, Readable::Unrecorded);
        assert!(!s.chat_send_bound(&agent, true, ("send", 2), (false, &shown), tx, |_, _| {}));
    });
    settle(&mut rt, 2);
    untouched(&rt, &agent);
    send(&rt, true);
    rt.update(|s, _| session(s, &agent, Readable::Ready));
    settle(&mut rt, 3);
    untouched(&rt, &agent);
    focus(&mut rt, &chat_box());
    physical_return(&mut rt);
    let sent = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, WORDS);
}
