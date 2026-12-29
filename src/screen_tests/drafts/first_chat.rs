//! An empty chat can have no session yet, or a session with no runner.
//! Use a real draft file, but collect sends instead of going online.

use super::*;
use alfonso_core::model::Source;
use alfonso_core::wire::transcript::Readable;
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
    session_named(s, agent, "first-session", readable);
}

fn session_named(s: &mut App, agent: &str, session: &str, readable: Readable) {
    let row = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness":"opencode2", "session":session, "state":"active"}
    }))
    .unwrap();
    // Only then is it known that the session has no runner.
    s.data.hold_no_open_session(agent);
    s.data.residences.rows.insert(agent.to_owned(), row);
    // A chat without a runner has no list yet: nobody can say how it stands.
    let chat = ("opencode2".into(), session.into());
    if readable == Readable::Ready {
        let page = crate::chat::served::page(&[]);
        crate::chat::scenes::hold_page(s, &chat, &page);
    }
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
    assert!(top_of(&rt, "This chat hasn’t started yet.").is_some());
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

/// The Fonso gets another session, which no runner has yet, between the drawing
/// of Send and its press. A chat that was read once stays readable without its
/// runner, so only a new session's chat can wait for one.
#[test]
fn a_runner_lost_before_the_drawn_button_acts_does_not_consume_the_draft() {
    const NEXT: &str = "second-session";
    let folder = Config::new();
    let (mut rt, agent) = first(&folder);
    rt.update(|s, _| session(s, &agent, Readable::Ready));
    settle(&mut rt, 3);
    type_words(&mut rt, &chat_box(), WORDS);
    settle(&mut rt, 2);
    send(&rt, false);
    rt.update(|s, tx| {
        let shown = s.data.chat_at(&agent);
        session_named(s, &agent, NEXT, Readable::Unrecorded);
        assert!(!s.chat_send_bound(&agent, true, ("send", 2), (false, &shown), tx, |_, _| {}));
    });
    settle(&mut rt, 2);
    untouched(&rt, &agent);
    send(&rt, true);
    rt.update(|s, _| session_named(s, &agent, NEXT, Readable::Ready));
    settle(&mut rt, 3);
    untouched(&rt, &agent);
    focus(&mut rt, &chat_box());
    physical_return(&mut rt);
    let sent = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, WORDS);
    assert_eq!(sent[0].session, NEXT);
}
